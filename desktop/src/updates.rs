//! Update checks are confined to the per-user installer location.
use ed25519_dalek::{Signature, VerifyingKey};
use eframe::egui::{self, Context};
use sha2::{Digest, Sha256};
use std::{
    env, fs,
    io::{self, Read, Write},
    os::windows::{fs::OpenOptionsExt, process::CommandExt},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::mpsc::{self, Receiver, RecvTimeoutError, SyncSender},
    time::{Duration, Instant},
};
use winreg::{RegKey, enums::HKEY_CURRENT_USER};

const RELEASES: &str = "https://github.com/Exortal/Xach/releases";
const PUBLIC: &str = include_str!("../update.pub");
const LIMIT: u64 = 64 * 1024 * 1024;
const INTERVAL: Duration = Duration::from_secs(6 * 3600);
const RETRY: Duration = Duration::from_secs(15 * 60);
const COUNTDOWN: f64 = 8.;
const TRAY_DELAY: Duration = Duration::from_secs(3);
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
            if limit == LIMIT { "180" } else { "20" },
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
    attempted: bool,
}

impl Setup {
    fn verified_file(&self) -> io::Result<fs::File> {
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
        Ok(lock)
    }

    fn launch(&self, hidden: bool) -> io::Result<()> {
        // Deny writes and deletion from the final hash check through CreateProcess.
        let _lock = self.verified_file()?;
        // If Setup is cancelled or fails, the old version must not repeatedly
        // exit on every launch. Only a deliberate retry can run this digest again.
        save(&self.path.with_file_name("attempted"), &self.hash)?;
        let mut command = Command::new(&self.path);
        command.args(["/SILENT", "/NORESTART", "/SP-", "/XACHUPDATE=1"]);
        if !hidden {
            command.arg("/XACHOPEN=1");
        }
        command.spawn()?;
        Ok(())
    }
}

fn save(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut file =
        tempfile::NamedTempFile::new_in(path.parent().ok_or(io::ErrorKind::InvalidInput)?)?;
    file.write_all(bytes)?;
    file.persist(path).map_err(|e| e.error)?;
    Ok(())
}

fn read_small(path: &Path) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    fs::File::open(path)?.take(513).read_to_end(&mut bytes)?;
    Ok(bytes)
}

fn check(current: &str, cache: &Path) -> io::Result<Option<Setup>> {
    let invalid = io::ErrorKind::InvalidData;
    let key = hex::decode(PUBLIC.trim()).map_err(|_| invalid)?;
    let key = VerifyingKey::from_bytes(key.as_slice().try_into().map_err(|_| invalid)?)
        .map_err(|_| invalid)?;
    check_with(current, cache, &key, fetch)
}

fn check_with(
    current: &str,
    cache: &Path,
    key: &VerifyingKey,
    download: impl Fn(&str, u64) -> io::Result<Vec<u8>>,
) -> io::Result<Option<Setup>> {
    let invalid = io::ErrorKind::InvalidData;
    let feed = cache.join("update.txt");
    let online = download(&format!("{RELEASES}/latest/download/update.txt"), 512);
    // A full exit can interrupt the handoff. Only reuse a signed, newer
    // release with matching bytes. Never treat a stale cache as a fresh check.
    let fresh = online.is_ok();
    let data = match online {
        Ok(data) => data,
        Err(_) => read_small(&feed).map_err(|_| io::ErrorKind::NotConnected)?,
    };
    let Manifest { release, hash } = authenticate(&data, key).ok_or(invalid)?;
    if version(release).ok_or(invalid)? <= version(current).ok_or(invalid)? {
        return if fresh {
            Ok(None)
        } else {
            Err(io::ErrorKind::NotConnected.into())
        };
    }
    let setup = Setup {
        release: release.into(),
        path: cache.join("Xach-Setup-x64.exe"),
        hash,
        attempted: read_small(&cache.join("attempted")).is_ok_and(|last| last == hash),
    };
    if setup.verified_file().is_err() {
        if !fresh {
            return Err(invalid.into());
        }
        let bytes = download(
            &format!("{RELEASES}/download/v{release}/Xach-Setup-x64.exe"),
            LIMIT,
        )?;
        if Sha256::digest(&bytes)[..] != hash {
            return Err(invalid.into());
        }
        fs::create_dir_all(cache)?;
        save(&setup.path, &bytes)?;
    }
    if fresh {
        save(&feed, &data)?;
    }
    Ok(Some(setup))
}

struct Worker {
    request: SyncSender<()>,
    results: Receiver<io::Result<Option<Setup>>>,
}

pub fn installed_root() -> Option<PathBuf> {
    let local = PathBuf::from(env::var_os("LOCALAPPDATA")?);
    (local.is_absolute()
        && env::current_exe()
            .ok()?
            .as_os_str()
            .eq_ignore_ascii_case(local.join(r"Programs\Xach\Xach.exe").as_os_str()))
    .then_some(local)
}

#[derive(Default)]
struct Offer {
    ready: Option<Setup>,
    on_open: bool,
    deadline: Option<f64>,
    hidden_at: Option<Instant>,
    deferred: Option<[u8; 32]>,
    install_now: bool,
}

impl Offer {
    fn take_request(&mut self, safe: bool, hidden: bool) -> Option<&mut Setup> {
        let requested = std::mem::take(&mut self.install_now);
        if !safe {
            self.deadline = None;
            return None;
        }
        let setup = self.ready.as_mut()?;
        let idle_in_tray = hidden
            && self.hidden_at.is_none_or(|t| t.elapsed() >= TRAY_DELAY)
            && !setup.attempted
            && self.deferred.is_none();
        (requested || idle_in_tray).then_some(setup)
    }
}

pub struct Updates {
    worker: Option<Worker>,
    cache: PathBuf,
    wake: std::sync::Arc<dyn Fn() + Send + Sync>,
    offer: Offer,
    status: String,
    checking: bool,
}

impl Updates {
    pub fn installed(
        ctx: &Context,
        frame: &impl raw_window_handle::HasWindowHandle,
    ) -> Option<Self> {
        let local = installed_root()?;
        let native = xach::dashboard_wake(frame);
        let ctx = ctx.clone();
        let mut updates = Self::new(local.join(r"Xach\Updates"), move || {
            native(false);
            ctx.request_repaint();
        });
        let prefs = RegKey::predef(HKEY_CURRENT_USER);
        let enabled = prefs
            .open_subkey(PREFS)
            .and_then(|k| k.get_value::<u32, _>(AUTO));
        match enabled {
            Ok(0) => (),
            Err(e) if e.kind() != io::ErrorKind::NotFound => {
                updates.status = "Cannot read update preference.".into();
            }
            _ => {
                updates.start();
                updates.offer.on_open = true;
            }
        }
        Some(updates)
    }

    fn new(cache: PathBuf, wake: impl Fn() + Send + Sync + 'static) -> Self {
        Self {
            worker: None,
            cache,
            wake: std::sync::Arc::new(wake),
            offer: Offer::default(),
            status: String::new(),
            checking: false,
        }
    }

    fn start(&mut self) {
        self.status = "Checking GitHub for updates…".into();
        self.checking = true;
        let (request, requests) = mpsc::sync_channel(1);
        let (send, results) = mpsc::channel();
        let cache = self.cache.clone();
        let wake = self.wake.clone();
        std::thread::spawn(move || {
            loop {
                let result = check(env!("CARGO_PKG_VERSION"), &cache);
                let delay = if result.is_err() { RETRY } else { INTERVAL };
                if send.send(result).is_err() {
                    return;
                }
                wake();
                if requests.recv_timeout(delay) == Err(RecvTimeoutError::Disconnected) {
                    return;
                }
            }
        });
        self.worker = Some(Worker { request, results });
    }

    fn stop(&mut self) {
        self.worker = None;
        self.offer = Offer::default();
        self.checking = false;
        self.status.clear();
    }

    fn request(&mut self) {
        if let Some(worker) = &self.worker
            && !self.checking
            && worker.request.try_send(()).is_ok()
        {
            self.checking = true;
            self.status = "Checking GitHub for updates…".into();
        }
    }

    pub fn reopen(&mut self) {
        if self.worker.is_some() {
            self.offer.on_open = true;
            self.offer.hidden_at = None;
            self.offer.deadline = None;
            self.offer.deferred = None;
            self.request();
        }
    }

    pub fn hide(&mut self) {
        if self.worker.is_none() || self.offer.deferred.is_some() {
            return;
        }
        self.offer.deadline = None;
        // Let a quick close/reopen return to the dashboard before Setup takes
        // over. Windows may stop rendering the hidden window until we wake it.
        self.offer.hidden_at = Some(Instant::now());
        let wake = self.wake.clone();
        std::thread::spawn(move || {
            std::thread::sleep(TRAY_DELAY);
            wake();
        });
        if self.offer.ready.is_none() {
            self.request();
        }
    }

    pub fn controls(&mut self, ui: &mut egui::Ui, safe: bool) {
        ui.horizontal(|ui| {
            super::title(ui, "Updates");
            super::body(ui, concat!("Xach ", env!("CARGO_PKG_VERSION")));
        });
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
                self.stop();
            }
        }
        super::body(
            ui,
            "Xach checks when you open it and every six hours. Updates briefly pause monitoring and restart Xach.",
        );
        if self.worker.is_some() {
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(!self.checking, egui::Button::new("Check for updates"))
                    .clicked()
                {
                    self.offer.deferred = None;
                    self.request();
                }
                if self.offer.ready.is_some()
                    && self.offer.deferred.is_some()
                    && safe
                    && super::link(ui, "Update now")
                {
                    self.offer.install_now = true;
                }
            });
        }
        if !self.status.is_empty() {
            super::body(ui, &self.status);
        }
        if self.offer.ready.is_some() && !safe {
            super::body(
                ui,
                "Review pending alerts and wait for tests and freezes to end before updating.",
            );
        }
    }

    pub fn poll(&mut self) {
        let Some(worker) = &self.worker else { return };
        while let Ok(result) = worker.results.try_recv() {
            self.checking = false;
            match result {
                Ok(Some(setup)) => {
                    if self
                        .offer
                        .ready
                        .as_ref()
                        .is_none_or(|old| old.hash != setup.hash)
                    {
                        self.offer.deadline = None;
                    }
                    if self.offer.deferred != Some(setup.hash) {
                        self.offer.deferred = None;
                    }
                    self.status =
                        format!("Xach {} is verified and ready to install.", setup.release);
                    self.offer.ready = Some(setup);
                    continue;
                }
                Ok(None) => self.status = "Xach is up to date.".into(),
                Err(_) => {
                    self.status =
                        "Could not download or verify the update. Retrying in 15 minutes.".into()
                }
            }
            self.offer.ready = None;
            self.offer.on_open = false;
            self.offer.deadline = None;
        }
    }

    pub fn prompt(&mut self, ctx: &Context, safe: bool) {
        let offer = &mut self.offer;
        let Some(setup) = &offer.ready else { return };
        if !safe || self.checking || offer.deferred.is_some() {
            offer.deadline = None;
            return;
        }
        let description = if setup.attempted {
            "The last update didn’t finish. Try again?".into()
        } else if offer.on_open {
            let now = ctx.input(|i| i.time);
            let remaining = *offer.deadline.get_or_insert(now + COUNTDOWN) - now;
            ctx.request_repaint_after(Duration::from_millis(250));
            offer.install_now |= remaining <= 0.;
            let seconds = remaining.max(0.).ceil() as u32;
            let unit = if seconds == 1 { "second" } else { "seconds" };
            format!("Restarting Xach in {seconds} {unit}.")
        } else {
            "Restart Xach to finish updating.".into()
        };
        egui::Area::new(egui::Id::new("update-ready"))
            .order(egui::Order::Foreground)
            .movable(false)
            .anchor(egui::Align2::RIGHT_BOTTOM, [-18., -18.])
            .show(ctx, |ui| {
                let p = super::palette(ui);
                egui::Frame::popup(ui.style())
                    .fill(p.surface)
                    .stroke(egui::Stroke::new(1_f32, p.line))
                    .corner_radius(12)
                    .inner_margin(15)
                    .show(ui, |ui| {
                        ui.set_width(270.);
                        ui.label(
                            super::text(format!("Xach {} is ready", setup.release), 17., p.ink)
                                .strong(),
                        );
                        super::body(ui, &description);
                        ui.horizontal(|ui| {
                            if super::button(ui, "Update now", true) {
                                offer.install_now = true;
                            }
                            if super::button(ui, "Later", false) {
                                offer.install_now = false;
                                offer.on_open = false;
                                offer.deferred = Some(setup.hash);
                                offer.deadline = None;
                            }
                        });
                    });
            });
    }

    pub fn install(&mut self, safe: bool, hidden: bool) -> bool {
        if let Some(setup) = self.offer.take_request(safe && !self.checking, hidden) {
            if setup.launch(hidden).is_ok() {
                return true;
            }
            setup.attempted = true;
            self.status =
                "Could not start Setup. Check for updates to verify the installer again.".into();
        }
        false
    }
}

#[cfg(test)]
impl Updates {
    pub(super) fn simulated() -> (Self, Receiver<()>, impl Fn(bool)) {
        let mut updates = Self::new(PathBuf::new(), || {});
        let (request, requests) = mpsc::sync_channel(1);
        let (send, results) = mpsc::channel();
        updates.worker = Some(Worker { request, results });
        let deliver = move |attempted| {
            assert!(
                send.send(Ok(Some(Setup {
                    release: "1.2.3".into(),
                    path: PathBuf::new(),
                    hash: [1; 32],
                    attempted,
                })))
                .is_ok()
            );
        };
        (updates, requests, deliver)
    }

    pub(super) fn requested(&mut self, hidden: bool) -> bool {
        self.offer.take_request(!self.checking, hidden).is_some()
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
    fn reopen_recovers_only_verified_newer_downloads() -> io::Result<()> {
        let cache = tempfile::tempdir()?;
        let root = cache.path();
        let signer = SigningKey::from_bytes(&[42; 32]);
        let key = signer.verifying_key();
        let payload = b"simulated installer";
        let hash = Sha256::digest(payload);
        let message = format!("Xach-Windows-x64-v1 1.2.3 {}", hex::encode(hash));
        let signature = hex::encode(signer.sign(message.as_bytes()).to_bytes());
        let feed = format!("{message}\n{signature}\n");
        let online = |url: &str, limit| {
            if limit == LIMIT {
                assert_eq!(
                    url,
                    format!("{RELEASES}/download/v1.2.3/Xach-Setup-x64.exe")
                );
                Ok(payload.to_vec())
            } else {
                assert_eq!(url, format!("{RELEASES}/latest/download/update.txt"));
                Ok(feed.as_bytes().to_vec())
            }
        };
        let offline = |_: &str, _| Err(io::ErrorKind::NotConnected.into());
        let setup = check_with("1.2.2", root, &key, online)?.ok_or(io::ErrorKind::NotFound)?;
        assert!(!setup.attempted);
        assert!(check_with("1.2.2", root, &key, offline)?.is_some());
        assert!(check_with("1.2.3", root, &key, offline).is_err());
        assert!(check_with("1.2.4", root, &key, online)?.is_none());
        save(&root.join("attempted"), &hash)?;
        assert!(check_with("1.2.2", root, &key, offline)?.is_some_and(|s| s.attempted));
        save(&setup.path, b"changed")?;
        assert!(check_with("1.2.2", root, &key, offline).is_err());
        assert!(check_with("1.2.2", root, &key, online)?.is_some());
        assert_eq!(fs::read(&setup.path)?, payload);
        assert!(check_with("1.2.2", root, &key, |_, _| Ok(b"invalid".to_vec())).is_err());
        save(
            &root.join("update.txt"),
            feed.replace("1.2.3", "2.0.0").as_bytes(),
        )?;
        assert!(check_with("1.2.2", root, &key, offline).is_err());
        Ok(())
    }

    #[test]
    fn tray_waits_for_reopen_and_respects_opt_out() {
        let (mut updates, requests, deliver) = Updates::simulated();
        deliver(false);
        updates.poll();
        updates.hide();
        assert!(!updates.requested(true));
        updates.offer.hidden_at = Some(Instant::now() - TRAY_DELAY);
        assert!(updates.offer.take_request(false, true).is_none());
        assert!(updates.requested(true));
        updates.stop();
        updates.reopen();
        assert!(requests.try_recv().is_err());
        assert!(!updates.requested(true));
        assert!(updates.offer.ready.is_none());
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
            attempted: false,
        };
        assert_eq!(
            setup.launch(false).err().map(|e| e.kind()),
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
