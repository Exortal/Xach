//! Update checks are confined to the per-user installer location.
use ed25519_dalek::{Signature, VerifyingKey};
use sha2::{Digest, Sha256};
use std::{
    env, fs,
    io::{self, Read, Write},
    os::windows::{fs::OpenOptionsExt, process::CommandExt},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::mpsc::{self, Receiver, RecvTimeoutError, Sender},
    time::Duration,
};
use winreg::{RegKey, enums::HKEY_CURRENT_USER};

const RELEASES: &str = "https://github.com/Exortal/Xach/releases";
const PUBLIC: &str = include_str!("../update.pub");
const LIMIT: u64 = 64 * 1024 * 1024;
const DAY: Duration = Duration::from_secs(86400);
const PREFS: &str = r"Software\Xach";
const AUTO: &str = "AutomaticUpdates";

fn version(s: &str) -> Option<[u16; 3]> {
    let mut parts = s.split('.');
    let mut out = [0; 3];
    for value in &mut out {
        let part = parts.next()?;
        *value = part.parse().ok()?;
        if value.to_string() != part {
            return None;
        }
    }
    parts.next().is_none().then_some(out)
}

struct Manifest<'a> {
    release: &'a str,
    hash: [u8; 32],
}

fn authenticate<'a>(data: &'a [u8], key: &VerifyingKey) -> Option<Manifest<'a>> {
    let (message, signature) = std::str::from_utf8(data)
        .ok()?
        .strip_suffix('\n')?
        .split_once('\n')?;
    let signature = Signature::from_slice(&hex::decode(signature).ok()?).ok()?;
    key.verify_strict(message.as_bytes(), &signature).ok()?;
    let (release, digest) = message
        .strip_prefix("Xach-Windows-x64-v1 ")?
        .split_once(' ')?;
    version(release)?;
    let hash = hex::decode(digest).ok()?.try_into().ok()?;
    Some(Manifest { release, hash })
}

fn fetch(url: &str, limit: u64) -> io::Result<Vec<u8>> {
    // Ignore user curl configuration. Only follow HTTPS redirects to release storage.
    let windows = env::var_os("SystemRoot").ok_or(io::ErrorKind::NotFound)?;
    let mut child = Command::new(PathBuf::from(windows).join(r"System32\curl.exe"))
        .args([
            "-q",
            "--fail",
            "--silent",
            "--location",
            "--max-redirs",
            "5",
            "--proto",
            "=https",
            "--proto-redir",
            "=https",
            "--connect-timeout",
            "12",
            "--max-time",
            "180",
            "--max-filesize",
            &limit.to_string(),
            url,
        ])
        .creation_flags(0x08000000) // CREATE_NO_WINDOW
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    let mut bytes = Vec::new();
    let read = child
        .stdout
        .take()
        .ok_or(io::ErrorKind::BrokenPipe)?
        .take(limit + 1)
        .read_to_end(&mut bytes);
    if read.is_err() || bytes.len() as u64 > limit {
        let _ = child.kill();
    }
    if !child.wait()?.success() || read? as u64 > limit {
        return Err(io::Error::other("download failed"));
    }
    Ok(bytes)
}

struct Setup {
    release: String,
    path: PathBuf,
    hash: [u8; 32],
}

impl Setup {
    fn launch(&self) -> io::Result<()> {
        // Deny writes and deletion from the final hash check through CreateProcess.
        let mut lock = fs::File::options()
            .read(true)
            .share_mode(1)
            .open(&self.path)?;
        let mut hash = Sha256::new();
        if io::copy(&mut (&mut lock).take(LIMIT + 1), &mut hash)? > LIMIT
            || hash.finalize()[..] != self.hash
        {
            return Err(io::ErrorKind::InvalidData.into());
        }
        Command::new(&self.path)
            .args(["/SILENT", "/NORESTART", "/SP-", "/XACHUPDATE=1"])
            .spawn()?;
        Ok(())
    }
}

fn check(current: &str, cache: &Path) -> io::Result<Option<Setup>> {
    let invalid = io::ErrorKind::InvalidData;
    let key = hex::decode(PUBLIC.trim()).map_err(|_| invalid)?;
    let key = VerifyingKey::from_bytes(key.as_slice().try_into().map_err(|_| invalid)?)
        .map_err(|_| invalid)?;
    let data = fetch(&format!("{RELEASES}/latest/download/update.txt"), 512)?;
    let Manifest { release, hash } = authenticate(&data, &key).ok_or(invalid)?;
    if version(release).ok_or(invalid)? <= version(current).ok_or(invalid)? {
        return Ok(None);
    }
    let bytes = fetch(
        &format!("{RELEASES}/download/v{release}/Xach-Setup-x64.exe"),
        LIMIT,
    )?;
    if Sha256::digest(&bytes)[..] != hash {
        return Err(invalid.into());
    }
    fs::create_dir_all(cache)?;
    let path = cache.join("Xach-Setup-x64.exe");
    let mut file = tempfile::NamedTempFile::new_in(cache)?;
    file.write_all(&bytes)?;
    file.persist(&path).map_err(|e| e.error)?;
    Ok(Some(Setup {
        release: release.into(),
        path,
        hash,
    }))
}

struct Worker {
    _stop_on_drop: Sender<()>,
    results: Receiver<io::Result<Option<Setup>>>,
}

pub struct Updates {
    worker: Option<Worker>,
    cache: PathBuf,
    wake: std::sync::Arc<dyn Fn() + Send + Sync>,
    ready: Option<Setup>,
    status: String,
}

impl Updates {
    pub fn installed(
        ctx: &eframe::egui::Context,
        frame: &impl raw_window_handle::HasWindowHandle,
    ) -> Option<Self> {
        let local = PathBuf::from(env::var_os("LOCALAPPDATA")?);
        if !local.is_absolute()
            || !env::current_exe()
                .ok()?
                .as_os_str()
                .eq_ignore_ascii_case(local.join(r"Programs\Xach\Xach.exe").as_os_str())
        {
            return None;
        }
        let native = xach::dashboard_wake(frame);
        let ctx = ctx.clone();
        let mut updates = Self {
            worker: None,
            cache: local.join(r"Xach\Updates"),
            ready: None,
            status: String::new(),
            wake: std::sync::Arc::new(move || {
                native(false);
                ctx.request_repaint();
            }),
        };
        let prefs = RegKey::predef(HKEY_CURRENT_USER);
        let enabled = prefs
            .open_subkey(PREFS)
            .and_then(|k| k.get_value::<u32, _>(AUTO));
        match enabled {
            Ok(0) => (),
            Err(e) if e.kind() != io::ErrorKind::NotFound => {
                updates.status = "Cannot read update preference.".into();
            }
            _ => updates.start(),
        }
        Some(updates)
    }

    fn start(&mut self) {
        self.status = "Checking GitHub for updates…".into();
        let (stop, stopped) = mpsc::channel();
        let (send, results) = mpsc::channel();
        let cache = self.cache.clone();
        let wake = self.wake.clone();
        std::thread::spawn(move || {
            loop {
                let result = check(env!("CARGO_PKG_VERSION"), &cache);
                if send.send(result).is_err() {
                    return;
                }
                wake();
                if stopped.recv_timeout(DAY) != Err(RecvTimeoutError::Timeout) {
                    return;
                }
            }
        });
        self.worker = Some(Worker {
            _stop_on_drop: stop,
            results,
        });
    }

    pub fn controls(&mut self, ui: &mut eframe::egui::Ui) {
        super::title(ui, "Updates");
        let mut enabled = self.worker.is_some();
        if ui
            .checkbox(&mut enabled, "Automatically update Xach from GitHub")
            .changed()
        {
            let saved = RegKey::predef(HKEY_CURRENT_USER)
                .create_subkey(PREFS)
                .and_then(|(k, _)| k.set_value(AUTO, &u32::from(enabled)));
            if saved.is_err() {
                self.status = "Could not save the update preference.".into();
            } else if enabled {
                self.start();
            } else {
                self.worker = None;
                self.ready = None;
                self.status.clear();
            }
        }
        super::body(
            ui,
            "Checks on launch and daily. Updates briefly stop monitoring and restart Xach in the tray after you close the dashboard and review alerts.",
        );
        if !self.status.is_empty() {
            super::body(ui, &self.status);
        }
    }

    pub fn poll(&mut self, idle: bool) -> bool {
        let Some(worker) = &self.worker else {
            return false;
        };
        while let Ok(result) = worker.results.try_recv() {
            self.ready = None;
            self.status = match result {
                Ok(Some(setup)) => {
                    let message =
                        format!("Xach {} is verified and ready to install.", setup.release);
                    self.ready = Some(setup);
                    message
                }
                Ok(None) => "Xach is up to date.".into(),
                Err(_) => {
                    "Update unavailable or verification failed. Xach will try again later.".into()
                }
            };
        }
        if idle && let Some(setup) = self.ready.take() {
            if setup.launch().is_ok() {
                return true;
            }
            self.status =
                "Could not start the verified installer. Xach will try again later.".into();
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ed25519_dalek::{Signer, SigningKey};

    #[test]
    fn only_canonical_numeric_releases() {
        assert!(version("0.1.10") > version("0.1.9"));
        for bad in [
            "1.0",
            "0.2.1/..",
            "01.0.2",
            "1.2.3.4",
            "99999.0.1",
            "0.2.0-rc",
        ] {
            assert!(version(bad).is_none());
        }
    }

    #[test]
    fn signature_binds_version_platform_and_checksum() {
        let test = SigningKey::from_bytes(&[42; 32]);
        let key = test.verifying_key();
        let digest = Sha256::digest(b"test payload");
        let msg = format!("Xach-Windows-x64-v1 1.2.3 {}", hex::encode(digest));
        let data = format!(
            "{msg}\n{}\n",
            hex::encode(test.sign(msg.as_bytes()).to_bytes())
        );
        assert_eq!(
            authenticate(data.as_bytes(), &key).map(|m| m.hash),
            Some(digest.into())
        );
        for fake in [
            data.replace("1.2.3", "2.0.0"),
            data.replace("x64", "x86"),
            data.replace(&hex::encode(digest), &"0".repeat(64)),
            format!("{data}junk\n"),
        ] {
            assert!(authenticate(fake.as_bytes(), &key).is_none());
        }
        assert!(
            authenticate(
                data.as_bytes(),
                &SigningKey::from_bytes(&[25; 32]).verifying_key()
            )
            .is_none()
        );
    }

    #[test]
    fn reject_changed_cached_file() -> io::Result<()> {
        let cache = tempfile::tempdir()?;
        let path = cache.path().join("changed");
        fs::write(&path, b"changed")?;
        let setup = Setup {
            release: "1.0.0".into(),
            path,
            hash: Sha256::digest(b"original").into(),
        };
        assert_eq!(
            setup.launch().err().map(|e| e.kind()),
            Some(io::ErrorKind::InvalidData)
        );
        Ok(())
    }

    #[test]
    #[ignore = "downloads the latest public installer without executing it"]
    fn published_feed() -> io::Result<()> {
        let cache = tempfile::tempdir()?;
        let setup = check("0.0.0", cache.path())?.ok_or(io::ErrorKind::NotFound)?;
        assert!(setup.path.is_file());
        assert!(check(&setup.release, cache.path())?.is_none());
        assert!(check("65535.0.0", cache.path())?.is_none());
        Ok(())
    }
}
