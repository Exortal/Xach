use crate::{
    decoy::{Kind, Site, verify_registration},
    vault,
};
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use windows_sys::Win32::UI::Shell::{ASSOCF_IS_PROTOCOL, ASSOCSTR_EXECUTABLE, AssocQueryStringW};
use winreg::{RegKey, enums::*};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Artifact {
    Login,
    Cookies,
    Session,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Browser {
    Chrome,
    Edge,
    Brave,
    Firefox,
    Opera,
    OperaGx,
    Vivaldi,
    Yandex,
    Waterfox,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BrowserStatus {
    pub browser: Browser,
    pub installed: Option<bool>,
    pub is_default: bool,
}

pub(crate) const ALL: [Browser; 9] = [
    Browser::Chrome,
    Browser::Edge,
    Browser::Brave,
    Browser::Firefox,
    Browser::Opera,
    Browser::OperaGx,
    Browser::Vivaldi,
    Browser::Yandex,
    Browser::Waterfox,
];

impl Browser {
    pub fn name(self) -> &'static str {
        match self {
            Self::Chrome => "Google Chrome",
            Self::Edge => "Microsoft Edge",
            Self::Brave => "Brave",
            Self::Firefox => "Firefox",
            Self::Opera => "Opera",
            Self::OperaGx => "Opera GX",
            Self::Vivaldi => "Vivaldi",
            Self::Yandex => "Yandex Browser",
            Self::Waterfox => "Waterfox",
        }
    }
    pub(crate) fn site(self) -> Site {
        if self == Self::Brave {
            Site::Brave
        } else {
            Site::Browser(self)
        }
    }
    pub(crate) fn kinds(self) -> [Kind; 3] {
        // Preserve the serialized keys of already-armed Brave files.
        if self == Self::Brave {
            return [Kind::BraveLogin, Kind::BraveCookies, Kind::BraveSession];
        }
        [Artifact::Login, Artifact::Cookies, Artifact::Session].map(|a| Kind::Browser(self, a))
    }
    pub(crate) fn roaming(self) -> bool {
        matches!(
            self,
            Self::Firefox | Self::Opera | Self::OperaGx | Self::Waterfox
        )
    }
    pub(crate) fn parts(self) -> &'static [&'static str] {
        match self {
            Self::Chrome => &["Google", "Chrome", "User Data"],
            Self::Edge => &["Microsoft", "Edge", "User Data"],
            Self::Brave => &["BraveSoftware", "Brave-Browser", "User Data"],
            Self::Firefox => &["Mozilla", "Firefox", "Profiles"],
            Self::Opera => &["Opera Software", "Opera Stable"],
            Self::OperaGx => &["Opera Software", "Opera GX Stable"],
            Self::Vivaldi => &["Vivaldi", "User Data"],
            Self::Yandex => &["Yandex", "YandexBrowser", "User Data"],
            Self::Waterfox => &["Waterfox", "Profiles"],
        }
    }
    fn program(self) -> &'static str {
        match self {
            Self::Chrome => r"Google\Chrome\Application\chrome.exe",
            Self::Edge => r"Microsoft\Edge\Application\msedge.exe",
            Self::Brave => r"BraveSoftware\Brave-Browser\Application\brave.exe",
            Self::Firefox => r"Mozilla Firefox\firefox.exe",
            Self::Opera => r"Opera\opera.exe",
            Self::OperaGx => r"Opera GX\opera.exe",
            Self::Vivaldi => r"Vivaldi\Application\vivaldi.exe",
            Self::Yandex => r"Yandex\YandexBrowser\Application\browser.exe",
            Self::Waterfox => r"Waterfox\waterfox.exe",
        }
    }
    fn exe(self) -> &'static str {
        self.program().rsplit('\\').next().unwrap_or_default()
    }
    fn matches(self, path: &Path) -> bool {
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or_default();
        if matches!(self, Self::Opera | Self::OperaGx) {
            let has_folder = |folder: &str| {
                path.components()
                    .any(|part| part.as_os_str().eq_ignore_ascii_case(folder))
            };
            let gx = has_folder("Opera GX");
            return gx == (self == Self::OperaGx)
                && (name.eq_ignore_ascii_case("opera.exe")
                    || (name.eq_ignore_ascii_case("launcher.exe") && (gx || has_folder("Opera"))));
        }
        name.eq_ignore_ascii_case(self.exe())
    }
    pub(crate) fn installed(self, local: &Path, default: Option<&Path>) -> Result<bool> {
        let mut candidates = Vec::new();
        if let Some(path) = default.filter(|p| self.matches(p)) {
            candidates.push(path.to_owned());
        }
        let mut uncertain = None;
        let key = format!(
            r"Software\Microsoft\Windows\CurrentVersion\App Paths\{}",
            self.exe()
        );
        for hive in [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE] {
            for view in [KEY_WOW64_32KEY, KEY_WOW64_64KEY] {
                match RegKey::predef(hive).open_subkey_with_flags(&key, KEY_QUERY_VALUE | view) {
                    Ok(entry) => match entry.get_value::<String, _>("") {
                        Ok(path) => {
                            let path = PathBuf::from(path.trim().trim_matches('"'));
                            if self.matches(&path) {
                                candidates.push(path);
                            } else if !matches!(self, Self::Opera | Self::OperaGx) {
                                uncertain =
                                    Some(anyhow::anyhow!("Unexpected application registration"));
                            }
                        }
                        Err(e) => uncertain = Some(e.into()),
                    },
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
                    Err(e) => uncertain = Some(e.into()),
                }
            }
        }
        let registered = candidates.len();
        let roots = ["ProgramFiles", "ProgramFiles(x86)", "ProgramW6432"]
            .into_iter()
            .filter_map(std::env::var_os)
            .map(PathBuf::from)
            .chain([local.to_owned(), local.join("Programs")]);
        for root in roots {
            let path = root.join(self.program());
            if matches!(self, Self::Opera | Self::OperaGx) {
                candidates.push(path.with_file_name("launcher.exe"));
            }
            candidates.push(path);
        }
        for (index, path) in candidates.iter().enumerate() {
            let exe = if path
                .file_name()
                .is_some_and(|n| n.eq_ignore_ascii_case("launcher.exe"))
            {
                "launcher.exe"
            } else {
                self.exe()
            };
            match verify_registration(path.to_str().context("Invalid program path")?, exe) {
                Ok(()) => return Ok(true),
                Err(e) if index >= registered && vault::missing(&e) => (),
                Err(e) => uncertain = Some(e),
            }
        }
        match uncertain {
            Some(e) => Err(e.context("Browser installation could not be verified")),
            None => Ok(false),
        }
    }
}

pub(crate) fn default_handler() -> Option<PathBuf> {
    for protocol in ["https", "http"] {
        let name: Vec<u16> = protocol.encode_utf16().chain([0]).collect();
        let mut output = vec![0u16; 32768];
        let mut len = output.len() as u32;
        // SAFETY: name is NUL-terminated, output holds len UTF-16 units,
        // and the shell only queries the association without launching it.
        let hr = unsafe {
            AssocQueryStringW(
                ASSOCF_IS_PROTOCOL,
                ASSOCSTR_EXECUTABLE,
                name.as_ptr(),
                std::ptr::null(),
                output.as_mut_ptr(),
                &mut len,
            )
        };
        if hr == 0
            && let Some(end) = output.iter().position(|&c| c == 0)
            && end > 0
            && let Ok(path) = String::from_utf16(&output[..end])
        {
            return Some(PathBuf::from(path));
        }
    }
    None
}

pub(crate) fn identify(path: &Path) -> Option<Browser> {
    ALL.into_iter().find(|b| b.matches(path))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn default_handler_matching() {
        for browser in ALL {
            let path = Path::new(r"C:\Programs").join(browser.program().to_ascii_uppercase());
            assert_eq!(identify(&path), Some(browser));
        }
        assert_eq!(identify(Path::new(r"C:\Programs\Other\launcher.exe")), None);
        assert_eq!(identify(Path::new(r"C:\Programs\chrome.exe.bak")), None);
        assert_eq!(
            identify(Path::new(r"C:\Programs\Opera\launcher.exe")),
            Some(Browser::Opera)
        );
        assert_eq!(
            identify(Path::new(r"C:\Programs\OPERA GX\launcher.exe")),
            Some(Browser::OperaGx)
        );
    }

    #[test]
    fn distinct_browser_folders_and_tripwires() {
        let mut roots = HashSet::new();
        let mut sites = HashSet::new();
        let mut kinds = HashSet::new();
        for browser in ALL {
            assert!(roots.insert((browser.roaming(), browser.parts())));
            assert!(sites.insert(browser.site()));
            for kind in browser.kinds() {
                assert!(kinds.insert(kind));
                assert_eq!(kind.browser(), Some(browser));
                assert_eq!(kind.site(), Some(browser.site()));
            }
        }
    }

    #[test]
    #[ignore = "read-only Windows check with a supported default and verifiable registrations"]
    fn windows_browser_discovery() -> Result<()> {
        let local = directories::BaseDirs::new().context("No local application data")?;
        let handler = default_handler().context("No registered web handler")?;
        let default = identify(&handler).context("Unsupported web handler")?;
        for browser in ALL {
            let installed = browser
                .installed(local.data_local_dir(), Some(&handler))
                .with_context(|| format!("Could not verify {}", browser.name()))?;
            if browser == default {
                assert!(installed, "Default browser verification failed");
            }
        }
        Ok(())
    }
}
