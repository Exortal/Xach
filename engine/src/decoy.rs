use crate::{
    browser::{Artifact, Browser},
    vault::{self, Mode, Vault},
};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::{
    fs::File,
    io::{Read, Write},
};
use winreg::{RegKey, enums::*};

#[derive(Debug, Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Kind {
    Accounts,
    Session,
    Wallet,
    Firefox,
    Brave,
    Exodus,
    Notes,
    Recovery,
    Discord,
    Facebook,
    Instagram,
    Logins,
    Cookies,
    Tokens,
    WalletExport,
    BraveLogin,
    BraveCookies,
    BraveSession,
    Browser(Browser, Artifact),
    Test,
    HomeNotes,
    DesktopNotes,
    BackupCodes,
}
pub const CATALOG: [Kind; 16] = [
    Kind::HomeNotes,
    Kind::DesktopNotes,
    Kind::Recovery,
    Kind::Notes,
    Kind::BackupCodes,
    Kind::WalletExport,
    Kind::Logins,
    Kind::Cookies,
    Kind::Discord,
    Kind::Facebook,
    Kind::Instagram,
    Kind::Tokens,
    Kind::Accounts,
    Kind::Session,
    Kind::Wallet,
    Kind::Exodus,
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Site {
    Home,
    Documents,
    Desktop,
    Downloads,
    Roaming,
    Brave,
    Browser(Browser),
}

impl Kind {
    pub fn browser(self) -> Option<Browser> {
        match self {
            Self::BraveLogin | Self::BraveCookies | Self::BraveSession => Some(Browser::Brave),
            Self::Browser(b, _) => Some(b),
            _ => None,
        }
    }
    pub(crate) fn site(self) -> Option<Site> {
        Some(match self {
            Self::HomeNotes => Site::Home,
            Self::Notes | Self::BackupCodes | Self::WalletExport => Site::Documents,
            Self::Recovery | Self::DesktopNotes => Site::Desktop,
            Self::Logins | Self::Cookies => Site::Downloads,
            Self::Discord | Self::Facebook | Self::Instagram | Self::Tokens => Site::Roaming,
            Self::BraveLogin | Self::BraveCookies | Self::BraveSession => Site::Brave,
            Self::Browser(b, _) => b.site(),
            _ => return None,
        })
    }
    pub fn location_label(self) -> &'static str {
        match self.site() {
            Some(Site::Home) => "Home folder",
            Some(Site::Desktop) => "Desktop",
            Some(Site::Documents) => "Documents",
            Some(Site::Downloads) => "Downloads",
            Some(Site::Roaming) => "Roaming app data",
            Some(Site::Brave | Site::Browser(_)) => "Browser profiles",
            None => "Xach private storage",
        }
    }
    pub const BROWSER_EXPLANATION: &'static str = "Xach watches fake sign-in files in a separate folder. It leaves active profiles and browser settings alone. When you install a browser, Xach replaces its full decoy with a separate decoy profile.";
    pub fn explanation(self) -> &'static str {
        match self {
            Self::BraveLogin | Self::BraveCookies | Self::BraveSession | Self::Browser(..) => {
                Self::BROWSER_EXPLANATION
            }
            Self::Notes | Self::HomeNotes | Self::DesktopNotes => {
                "A fake password note. No real passwords are collected."
            }
            Self::Recovery | Self::BackupCodes => {
                "Dummy backup codes that cannot unlock an account."
            }
            Self::Discord | Self::Facebook | Self::Instagram | Self::Tokens => {
                "An invented sign-in token in a private export folder. It cannot sign anyone in."
            }
            Self::Wallet | Self::WalletExport | Self::Exodus => {
                "An empty wallet backup with no keys or funds."
            }
            Self::Accounts | Self::Logins => "A saved-login export for a fictional account.",
            Self::Cookies => "A fake cookie export for an invalid website.",
            Self::Session => "An offline example of saved sign-in data.",
            Self::Firefox | Self::Brave => {
                "A private mock login file used only when the browser is not registered."
            }
            Self::Test => "A temporary file used to check that monitoring works.",
        }
    }
    pub fn label(self) -> String {
        match self {
            Self::Accounts => "Account export",
            Self::Session => "Session archive",
            Self::Wallet => "Wallet backup",
            Self::Firefox => "Firefox profile",
            Self::Brave => "Brave backup",
            Self::Notes => "Credential notes",
            Self::HomeNotes => "Password list",
            Self::DesktopNotes => "Sign-in notes",
            Self::BackupCodes => "Backup codes",
            Self::Recovery => "Recovery codes",
            Self::Discord => "Discord token",
            Self::Facebook => "Facebook session",
            Self::Instagram => "Instagram session",
            Self::Logins => "Saved logins",
            Self::Cookies => "Cookie export",
            Self::Tokens => "App tokens",
            Self::WalletExport => "Wallet export",
            Self::BraveLogin => "Brave · Logins",
            Self::BraveCookies => "Brave · Cookies",
            Self::BraveSession => "Brave · Session",
            Self::Browser(b, a) => {
                return format!(
                    "{} · {}",
                    b.name(),
                    match a {
                        Artifact::Login => "Logins",
                        Artifact::Cookies => "Cookies",
                        Artifact::Session => "Session",
                    }
                );
            }
            Self::Exodus => "Exodus wallet",
            Self::Test => "Local self-test",
        }
        .to_owned()
    }
    fn app(self) -> Option<&'static str> {
        match self {
            Self::Firefox => Some("firefox.exe"),
            Self::Brave | Self::BraveLogin | Self::BraveCookies | Self::BraveSession => {
                Some("brave.exe")
            }
            Self::Exodus => Some("Exodus.exe"),
            _ => None,
        }
    }
    pub fn registered(self) -> Result<bool> {
        let Some(exe) = self.app() else {
            return Ok(false);
        };
        let key = format!(r"Software\Microsoft\Windows\CurrentVersion\App Paths\{exe}");
        for hive in [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE] {
            for view in [KEY_WOW64_32KEY, KEY_WOW64_64KEY] {
                match RegKey::predef(hive).open_subkey_with_flags(&key, KEY_QUERY_VALUE | view) {
                    Ok(entry) => {
                        let path: String = entry
                            .get_value("")
                            .context("Incomplete application registration")?;
                        verify_registration(&path, exe)
                            .context("Registration could not be verified. Decoy withheld")?;
                        return Ok(true);
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
                    Err(e) => return Err(e.into()),
                }
            }
        }
        Ok(false)
    }
}
pub(crate) fn verify_registration(path: &str, expected: &str) -> Result<()> {
    let path = path.trim();
    let path = path
        .strip_prefix('"')
        .and_then(|s| s.strip_suffix('"'))
        .unwrap_or(path);
    ensure!(!path.contains('\0'), "Invalid application path");
    let image = vault::application(std::path::Path::new(path), expected)?;
    ensure!(
        matches!(crate::process::verify_image(path, &image), Ok(Some(org)) if expected_publisher(expected, &org)),
        "Application publisher unavailable or untrusted"
    );
    Ok(())
}
fn expected_publisher(exe: &str, org: &str) -> bool {
    let publisher = match exe {
        "firefox.exe" => "Mozilla Corporation",
        "brave.exe" => "Brave Software, Inc.",
        "chrome.exe" => "Google LLC",
        "msedge.exe" => "Microsoft Corporation",
        "opera.exe" | "launcher.exe" => "Opera Norway AS",
        "vivaldi.exe" => "Vivaldi Technologies AS",
        "browser.exe" => {
            return ["Yandex", "Yandex LLC"]
                .iter()
                .any(|p| org.eq_ignore_ascii_case(p));
        }
        "waterfox.exe" => {
            return ["Waterfox Limited", "BrowserWorks Ltd", "Waterfox Ltd"]
                .iter()
                .any(|p| org.eq_ignore_ascii_case(p));
        }
        "Exodus.exe" => "Exodus Movement, Inc.",
        _ => return false,
    };
    org.eq_ignore_ascii_case(publisher)
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Bait {
    pub kind: Kind,
    nonce: [u8; 16],
    pub id: u64,
}
impl Bait {
    fn token(&self) -> String {
        blake3::hash(&self.nonce).to_hex()[..32].to_string()
    }
    pub fn name(&self) -> String {
        let (base, ext) = match self.kind {
            Kind::BraveLogin | Kind::Browser(_, Artifact::Login) => return "Login Data".into(),
            Kind::BraveCookies | Kind::Browser(_, Artifact::Cookies) => return "Cookies".into(),
            Kind::BraveSession | Kind::Browser(_, Artifact::Session) => {
                return "Current Session".into();
            }
            Kind::Notes => ("Passwords", "txt"),
            Kind::HomeNotes => ("Password list", "txt"),
            Kind::DesktopNotes => ("Sign-in notes", "txt"),
            Kind::BackupCodes => ("Backup codes", "txt"),
            Kind::Recovery => ("Recovery codes", "txt"),
            Kind::Discord => ("Discord tokens", "json"),
            Kind::Facebook => ("Facebook session", "json"),
            Kind::Instagram => ("Instagram session", "json"),
            Kind::Logins => ("Saved logins", "csv"),
            Kind::Cookies => ("Cookies", "txt"),
            Kind::Tokens => ("Tokens", "json"),
            Kind::WalletExport => ("Wallet backup", "json"),
            Kind::Accounts => ("Accounts", "csv"),
            Kind::Session => ("Session", "json"),
            Kind::Wallet => ("Wallet", "bak"),
            Kind::Firefox => ("logins", "json"),
            Kind::Brave => ("Login Data", "backup"),
            Kind::Exodus => ("vault", "json"),
            Kind::Test => ("Probe", "tmp"),
        };
        format!("{base}-{}.{ext}", &self.token()[..12])
    }
    fn body(&self) -> Vec<u8> {
        let tag = self.token();
        match self.kind {
            Kind::Notes | Kind::HomeNotes | Kind::DesktopNotes =>
                format!("local-{tag}@example.invalid\r\nPassword: invalid-{tag}\r\n"),
            Kind::Recovery | Kind::BackupCodes => format!("Backup codes\r\ninvalid-{tag}\r\n"),
            Kind::Discord | Kind::Facebook | Kind::Instagram | Kind::Tokens =>
                format!(r#"{{"label":"{}","token":"invalid-{tag}"}}"#, self.kind.label()),
            Kind::Cookies | Kind::BraveCookies | Kind::Browser(_,Artifact::Cookies) =>
                format!("example.invalid\tFALSE\t/\tTRUE\t0\tsession\tinvalid-{tag}\r\n"),
            Kind::Accounts | Kind::Logins => format!(
                "url,username,password\r\nhttps://example.invalid,local-{tag}@example.invalid,invalid-{tag}\r\n"
            ),
            Kind::Session | Kind::BraveSession | Kind::Browser(_,Artifact::Session) => format!(
                r#"{{"origin":"https://example.invalid","session":"invalid-{tag}"}}"#
            ),
            Kind::Firefox | Kind::Brave | Kind::BraveLogin | Kind::Browser(_,Artifact::Login) => format!(
                r#"{{"logins":[{{"hostname":"https://example.invalid","id":"{tag}"}}]}}"#
            ),
            Kind::Wallet | Kind::Exodus | Kind::WalletExport => format!(
                r#"{{"network":"offline","watchOnly":true,"label":"{tag}"}}"#
            ),
            Kind::Test => tag,
        }.into_bytes()
    }
    pub fn create(v: &Vault, kind: Kind) -> Result<Self> {
        let mut nonce = [0; 16];
        getrandom::fill(&mut nonce)
            .map_err(|e| anyhow::anyhow!("Random source unavailable: {e}"))?;
        let mut b = Self { kind, nonce, id: 0 };
        let mut file = v.open(&b.name(), Mode::New)?;
        b.id = vault::id(&file)?;
        file.write_all(&b.body())?;
        file.sync_all()?;
        Ok(b)
    }
    pub fn verified(&self, v: &Vault, mode: Mode) -> Result<File> {
        let mut f = v.open(&self.name(), mode)?;
        ensure!(vault::id(&f)? == self.id, "Decoy replaced");
        let mut data = Vec::new();
        (&mut f).take(4096).read_to_end(&mut data)?;
        ensure!(data == self.body(), "Decoy changed");
        Ok(f)
    }
    pub fn retire(&self, v: &Vault) -> Result<()> {
        vault::remove(self.verified(v, Mode::Retire)?)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn require_expected_publisher() {
        assert!(expected_publisher("firefox.exe", "Mozilla Corporation"));
        assert!(expected_publisher("brave.exe", "BRAVE SOFTWARE, INC."));
        assert!(expected_publisher("Exodus.exe", "Exodus Movement, Inc."));
        assert!(!expected_publisher(
            "firefox.exe",
            "Mozilla Corporation Ltd"
        ));
        assert!(!expected_publisher("brave.exe", "Mozilla Corporation"));
        assert!(!expected_publisher("other.exe", "Mozilla Corporation"));
    }
    #[test]
    #[ignore = "requires a locally installed, Authenticode-signed Microsoft Edge"]
    fn signed_image_from_another_publisher_is_withheld() -> Result<()> {
        let t = tempfile::tempdir()?;
        let source = std::path::PathBuf::from(
            std::env::var_os("ProgramFiles(x86)").context("Program Files")?,
        )
        .join(r"Microsoft\Edge\Application\msedge.exe");
        let path = t.path().join("firefox.exe");
        std::fs::copy(source, &path)?;
        let name = path.to_str().context("Test path")?;
        let image = vault::application(&path, "firefox.exe")?;
        assert_eq!(
            crate::process::verify_image(name, &image),
            Ok(Some("Microsoft Corporation".into()))
        );
        assert!(verify_registration(name, "firefox.exe").is_err());
        Ok(())
    }
    #[test]
    fn reject_stale_or_untrusted_registration() -> Result<()> {
        let t = tempfile::tempdir()?;
        let path = t.path().join("firefox.exe");
        let name = path.to_str().context("Test path")?;
        assert!(verify_registration(name, "firefox.exe").is_err());
        std::fs::write(&path, b"invalid image")?;
        assert!(verify_registration(name, "firefox.exe").is_err());
        assert!(vault::application(&path, "brave.exe").is_err());
        assert!(vault::application(&path, "firefox.exe").is_ok());
        Ok(())
    }
    #[test]
    fn preserve_changed_or_locked_files() -> Result<()> {
        let t = tempfile::tempdir()?;
        let v = Vault::at(t.path())?;
        let b = Bait::create(&v, Kind::Wallet)?;
        let hold = b.verified(&v, Mode::Read)?;
        assert!(b.retire(&v).is_err());
        drop(hold);
        std::fs::write(v.path.join(b.name()), "unrelated")?;
        assert!(b.retire(&v).is_err());
        assert_eq!(std::fs::read(v.path.join(b.name()))?, b"unrelated");
        Ok(())
    }
}
