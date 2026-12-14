use crate::{
    browser::{self, Browser, BrowserStatus},
    decoy::{Bait, CATALOG, Kind, Site},
    journal::{Change, Event, Journal, ResponseMode, clean},
    process,
    vault::{Mode, Vault},
    watch::{Guard, probe},
};
use anyhow::{Context, Result, ensure};
use std::{
    collections::{HashMap, HashSet, VecDeque},
    os::windows::io::OwnedHandle,
    path::PathBuf,
    sync::{
        Arc, Mutex, Weak,
        mpsc::{self, Receiver, RecvTimeoutError, SyncSender},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Status {
    Armed,
    Paused,
    Registered,
    Retry(String),
}
#[derive(Clone, Debug)]
pub struct Slot {
    pub kind: Kind,
    pub folder: Option<String>,
    pub status: Status,
    pub file: Option<String>,
    pub observation: Option<u64>,
}
#[derive(Clone, Debug, Default)]
pub struct Snapshot {
    pub start_sequence: u64,
    pub enabled: bool,
    pub response_mode: ResponseMode,
    pub verified_images: Vec<u64>,
    pub path: String,
    pub slots: Vec<Slot>,
    pub browsers: Vec<BrowserStatus>,
    pub events: VecDeque<Event>,
    pub older_pending: usize,
    pub journal_bytes: u64,
    pub last_test: Option<(i64, bool)>,
    pub last_report: Option<(u64, crate::TestReport)>,
    pub frozen: Option<u64>,
    pub quarantine_at: Option<Instant>,
    pub release_at: Option<Instant>,
    pub trusted: usize,
    pub error: Option<String>,
}
impl Snapshot {
    /// Only a current-session alert for a still-unavailable decoy may be acted on.
    pub fn can_review_holder(&self, event: &Event) -> bool {
        self.enabled
            && event.seq > self.start_sequence
            && event.reader.is_some()
            && event.file.is_some()
            && self.slots.iter().any(|slot| {
                slot.file == event.file
                    && slot.observation == Some(event.seq)
                    && matches!(slot.status, Status::Retry(_))
            })
    }
    pub fn pending(&self) -> impl Iterator<Item = &Event> {
        let resolved: HashSet<_> = self
            .events
            .iter()
            .filter_map(|e| match e.change {
                Change::Resolved(id) => Some(id),
                _ => None,
            })
            .collect();
        self.events
            .iter()
            .filter(move |e| matches!(e.change, Change::Alert) && !resolved.contains(&e.seq))
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    AllowOnce,
    Trust,
    Freeze,
    Terminate,
    Quarantine,
    Delete,
}
#[derive(Clone, Copy, Debug)]
pub enum Command {
    Monitor(bool),
    SetResponseMode(ResponseMode),
    Test,
    Respond(u64, Action),
    Resume(u64),
    ClearTrust,
    Retry,
}

type Updates = Arc<Mutex<Option<Snapshot>>>;
fn publish(out: &Updates, snapshot: Snapshot, wake: &dyn Fn()) -> Result<()> {
    let previous = out
        .lock()
        .map_err(|_| anyhow::anyhow!("Update channel failed"))?
        .replace(snapshot);
    // A queued update has already scheduled a read of the latest snapshot.
    if previous.is_none() {
        wake();
    }
    Ok(())
}
pub struct Monitor {
    tx: Option<SyncSender<Command>>,
    updates: Updates,
    worker: Option<JoinHandle<()>>,
}
impl Monitor {
    pub fn start() -> Result<Self> {
        Self::start_with_wake(|| {})
    }
    /// Called on the monitor thread when an update becomes available.
    /// The callback should schedule a poll without blocking.
    pub fn start_with_wake(wake: impl Fn() + Send + 'static) -> Result<Self> {
        let dirs = directories::BaseDirs::new().context("Local application data unavailable")?;
        let base = dirs.data_local_dir().to_owned();
        let mut sites = HashMap::from([
            (Site::Home, dirs.home_dir().to_owned()),
            (Site::Roaming, dirs.data_dir().to_owned()),
        ]);
        for b in browser::ALL {
            let root = if b.roaming() { dirs.data_dir() } else { &base };
            sites.insert(b.site(), root.to_owned());
        }
        if let Some(user) = directories::UserDirs::new() {
            for (site, path) in [
                (Site::Desktop, user.desktop_dir()),
                (Site::Documents, user.document_dir()),
                (Site::Downloads, user.download_dir()),
            ] {
                if let Some(path) = path {
                    sites.insert(site, path.to_owned());
                }
            }
        }
        Self::spawn(base, Some(sites), wake)
    }
    /// Use an existing local directory. All files stay within its private ABA Watch child.
    pub fn start_at(base: PathBuf) -> Result<Self> {
        Self::spawn(base, None, || {})
    }
    fn spawn(
        base: PathBuf,
        sites: Option<HashMap<Site, PathBuf>>,
        wake: impl Fn() + Send + 'static,
    ) -> Result<Self> {
        let (tx, rx) = mpsc::sync_channel(16);
        let updates = Updates::default();
        let out = updates.clone();
        let worker = thread::Builder::new()
            .name("tripwires".into())
            .spawn(move || {
                let result = Engine::new(base).and_then(|mut e| {
                    e.sites = sites;
                    e.run(rx, &out, &wake)
                });
                if let Err(e) = result {
                    let _ = publish(
                        &out,
                        Snapshot {
                            error: Some(clean(&format!("{e:#}"))),
                            ..Default::default()
                        },
                        &wake,
                    );
                }
            })?;
        Ok(Self {
            tx: Some(tx),
            updates,
            worker: Some(worker),
        })
    }
    pub fn send(&self, cmd: Command) -> Result<()> {
        self.tx
            .as_ref()
            .context("Monitor closed")?
            .try_send(cmd)
            .context("Monitor busy or stopped")
    }
    pub fn poll(&self) -> Option<Snapshot> {
        let update = self.updates.lock().ok()?.take();
        if update.is_none() && self.worker.as_ref().is_some_and(|w| w.is_finished()) {
            return Some(Snapshot {
                error: Some("Monitor stopped".into()),
                ..Default::default()
            });
        }
        update
    }
}
impl Drop for Monitor {
    fn drop(&mut self) {
        self.tx.take();
        if let Some(w) = self.worker.take() {
            let _ = w.join();
        }
    }
}
const DECISION_TIME: Duration = Duration::from_secs(120);
const FREEZE_LIMIT: Duration = Duration::from_secs(30);

struct Lease {
    id: u64,
    quarantine_at: Option<Instant>,
    release_at: Instant,
    state: Weak<OwnedHandle>,
    release: mpsc::Sender<()>,
    timer: JoinHandle<()>,
}
impl Lease {
    fn start(id: u64, handle: OwnedHandle, timed: bool) -> Result<Self> {
        let now = Instant::now();
        let quarantine_at = timed.then_some(now + DECISION_TIME);
        // Give revalidation its own bounded window. A blocked monitor must
        // neither strand the app nor act automatically after release.
        let release_at = quarantine_at.unwrap_or(now) + FREEZE_LIMIT;
        let handle = Arc::new(handle);
        let state = Arc::downgrade(&handle);
        let (release, rx) = mpsc::channel();
        let timer = thread::Builder::new()
            .name("suspension-limit".into())
            .spawn(move || {
                let _ = rx.recv_timeout(release_at.saturating_duration_since(Instant::now()));
                drop(handle);
            })?;
        Ok(Self {
            id,
            quarantine_at,
            release_at,
            state,
            release,
            timer,
        })
    }
}
struct Engine {
    start_sequence: u64,
    local_root: PathBuf,
    vault: Vault,
    sites: Option<HashMap<Site, PathBuf>>,
    folders: HashMap<Site, Vault>,
    browsers: Vec<BrowserStatus>,
    log: Journal,
    guards: HashMap<Kind, Guard>,
    states: HashMap<Kind, Status>,
    observations: HashMap<Kind, u64>,
    images: HashMap<Kind, (u64, process::ImageId)>,
    trusted: HashSet<(u32, u64, Kind)>,
    frozen: Option<Lease>,
    retry: Instant,
    refresh: Instant,
}
impl Engine {
    fn new(base: PathBuf) -> Result<Self> {
        let vault = Vault::at(&base)?;
        let log = Journal::load(&vault)?;
        Ok(Self {
            start_sequence: log.history.front().map_or(0, |e| e.seq),
            local_root: base,
            vault,
            sites: None,
            folders: HashMap::new(),
            browsers: Vec::new(),
            log,
            guards: HashMap::new(),
            states: HashMap::new(),
            observations: HashMap::new(),
            images: HashMap::new(),
            trusted: HashSet::new(),
            frozen: None,
            retry: Instant::now(),
            refresh: Instant::now(),
        })
    }
    fn bait(&self, k: Kind) -> Option<Bait> {
        self.log.baits.iter().find(|b| b.kind == k).cloned()
    }
    fn location(&self, kind: Kind) -> Result<&Vault> {
        match kind.site() {
            None => Ok(&self.vault),
            Some(site) => self
                .folders
                .get(&site)
                .context("Private folder unavailable"),
        }
    }
    fn prepare(&mut self, kind: Kind) -> Result<()> {
        let Some(site) = kind.site() else {
            return Ok(());
        };
        if self.folders.contains_key(&site) {
            return Ok(());
        }
        let mut base = match &self.sites {
            None => &self.vault.path,
            Some(paths) => paths.get(&site).context("Windows folder unavailable")?,
        };
        let saved = self.log.folders.get(&site).copied();
        let browser_base;
        let mut full = false;
        if let Some(browser) = kind.browser() {
            full = match saved {
                Some(_) => self.log.full_decoys.contains(&site),
                None => !self.installation(browser)?,
            };
            browser_base = if saved.is_some() {
                browser
                    .parts()
                    .iter()
                    .fold(base.clone(), |p, part| p.join(part))
            } else {
                Vault::browser_root(base, browser.parts())?
            };
            base = &browser_base;
        }
        let (nonce, mode) = match saved {
            Some((nonce, _)) => (nonce, Mode::ExistingRoot),
            None => (
                getrandom::u64().map_err(|_| anyhow::anyhow!("Random source unavailable"))?,
                Mode::CreateRoot,
            ),
        };
        let prefix = match site {
            Site::Brave | Site::Browser(_) if full => "Profile Xach Offline",
            Site::Brave | Site::Browser(_) => "Profile Xach",
            Site::Roaming => "Account exports",
            Site::Home => "Personal backups",
            Site::Desktop => "Recovery",
            Site::Documents => "Backups",
            Site::Downloads => "Browser exports",
        };
        let folder = Vault::child(base, &format!("{prefix} {nonce:016x}"), mode)?;
        let identity = folder.identity()?;
        if let Some((_, original)) = saved {
            ensure!(identity == original, "Private folder replaced");
        } else {
            self.log.record(
                if full {
                    Change::FullDecoy(site, nonce, identity)
                } else {
                    Change::Folder(site, nonce, identity)
                },
                &format!("{prefix} folder created"),
                None,
                None,
            )?;
        }
        self.folders.insert(site, folder);
        Ok(())
    }
    fn installation(&self, browser: Browser) -> Result<bool> {
        self.browsers
            .iter()
            .find(|s| s.browser == browser)
            .and_then(|s| s.installed)
            .context("Browser detection unavailable")
    }

    fn scan_browsers(&mut self) -> Result<()> {
        // Explicit test roots never inspect or plant in the current user's browsers.
        let handler = self.sites.as_ref().and_then(|_| browser::default_handler());
        let default = handler.as_deref().and_then(browser::identify);
        self.browsers.clear();
        for b in browser::ALL {
            let detected = if self.sites.is_some() {
                b.installed(&self.local_root, handler.as_deref())
            } else {
                Ok(false)
            };
            self.sync_browser(b, default == Some(b), detected)?;
        }
        // Retire only verified loose backups from the previous catalog.
        for legacy in [Kind::Brave, Kind::Firefox] {
            if self.bait(legacy).is_some() {
                self.reconcile(legacy, Ok(true))?;
            }
        }
        Ok(())
    }

    fn sync_browser(&mut self, b: Browser, is_default: bool, detected: Result<bool>) -> Result<()> {
        self.browsers.retain(|s| s.browser != b);
        self.browsers.push(BrowserStatus {
            browser: b,
            installed: detected.as_ref().ok().copied(),
            is_default,
        });
        let ready = detected.and_then(|installed| {
            let site = b.site();
            if self.log.folders.contains_key(&site)
                && self.log.full_decoys.contains(&site) == installed
            {
                self.retire_profile(b)?;
            }
            Ok(installed)
        });
        for k in b.kinds() {
            match &ready {
                Ok(installed) => self.reconcile(k, Ok(*installed))?,
                Err(err) => self.fault(k, anyhow::anyhow!("{err:#}"))?,
            }
        }
        Ok(())
    }

    fn retire_profile(&mut self, b: Browser) -> Result<()> {
        let site = b.site();
        for k in b.kinds() {
            self.guards.remove(&k);
            self.observations.remove(&k);
        }
        let present = match self.prepare(b.kinds()[0]) {
            Ok(()) => true,
            Err(e) if crate::vault::missing(&e) => false,
            Err(e) => return Err(e),
        };
        // Lock and verify every surviving synthetic file before removing any.
        let mut files = Vec::new();
        for k in b.kinds() {
            if let Some(bait) = self.bait(k) {
                let file = if present {
                    match bait.verified(self.location(k)?, Mode::Retire) {
                        Ok(f) => Some(f),
                        Err(e) if crate::vault::missing(&e) => None,
                        Err(e) => return Err(e),
                    }
                } else {
                    None
                };
                files.push((bait, file));
            }
        }
        for (bait, file) in files {
            if let Some(file) = file {
                crate::vault::remove(file)?;
            }
            self.log.record(
                Change::Retired(bait.kind),
                &format!("{} retired", bait.kind.label()),
                Some(bait.name()),
                None,
            )?;
        }
        if let Some(folder) = self.folders.remove(&site)
            && let Err(e) = folder.remove_empty()
            && !e
                .downcast_ref::<std::io::Error>()
                .is_some_and(|io| io.kind() == std::io::ErrorKind::DirectoryNotEmpty)
        {
            return Err(e);
        }
        self.log.record(
            Change::Detached(site),
            &format!("{} decoy retired", b.name()),
            None,
            None,
        )?;
        Ok(())
    }

    fn snapshot(&self) -> Snapshot {
        let frozen = self.frozen.as_ref().map(|f| f.id);
        let (events, older_pending) = self.log.review_window(frozen);
        let slots = CATALOG
            .into_iter()
            .chain(self.browsers.iter().flat_map(|s| s.browser.kinds()))
            .map(|kind| Slot {
                kind,
                folder: self
                    .location(kind)
                    .ok()
                    .map(|v| clean(&v.path.to_string_lossy())),
                status: self.states.get(&kind).cloned().unwrap_or(Status::Paused),
                file: self.bait(kind).map(|b| b.name()),
                observation: self.observations.get(&kind).copied(),
            })
            .collect();
        Snapshot {
            browsers: self.browsers.clone(),
            start_sequence: self.start_sequence,
            slots,
            enabled: self.log.enabled,
            response_mode: self.log.response_mode,
            verified_images: self
                .images
                .iter()
                .filter_map(|(k, (seq, _))| (self.observations.get(k) == Some(seq)).then_some(*seq))
                .collect(),
            path: clean(&self.vault.path.to_string_lossy()),
            events,
            older_pending,
            journal_bytes: self.log.bytes,
            last_test: self.log.last_test,
            last_report: self.log.last_report.clone(),
            trusted: self.trusted.len(),
            frozen,
            quarantine_at: self.frozen.as_ref().and_then(|f| f.quarantine_at),
            release_at: self.frozen.as_ref().map(|f| f.release_at),
            error: None,
        }
    }
    fn fault(&mut self, k: Kind, e: anyhow::Error) -> Result<()> {
        self.guards.remove(&k);
        let why = clean(&format!("{e:#}"));
        let old = self.states.insert(k, Status::Retry(why.clone()));
        if !matches!(old, Some(Status::Retry(_))) {
            self.log.record(
                Change::Issue,
                &format!("{} unavailable · {why}", k.label()),
                self.bait(k).map(|b| b.name()),
                None,
            )?;
        }
        Ok(())
    }
    fn reconcile(&mut self, k: Kind, registered: Result<bool>) -> Result<()> {
        let installed = match registered {
            Ok(v) => v,
            Err(e) => return self.fault(k, e),
        };
        let mut bait = self.bait(k);
        if installed && k.browser().is_none() {
            self.observations.remove(&k);
            self.guards.remove(&k);
            if let Some(b) = bait {
                if let Err(e) = b.retire(&self.vault)
                    && !matches!(e.downcast_ref::<std::io::Error>(),Some(io) if io.kind()==std::io::ErrorKind::NotFound)
                {
                    return self.fault(k, e);
                }
                self.log.record(
                    Change::Retired(k),
                    &format!("{} retired · application registered", k.label()),
                    Some(b.name()),
                    None,
                )?;
            }
            self.states.insert(k, Status::Registered);
            return Ok(());
        }
        if !self.log.enabled {
            self.guards.remove(&k);
            self.states.insert(k, Status::Paused);
            return Ok(());
        }
        if self.guards.contains_key(&k) {
            return Ok(());
        }
        if let Err(err) = self.prepare(k) {
            return self.fault(k, err);
        }
        if bait.is_none() {
            let b = match Bait::create(self.location(k)?, k) {
                Ok(b) => b,
                Err(e) => return self.fault(k, e),
            };
            self.log.record(
                Change::Created(b.clone()),
                &format!("{} created", k.label()),
                Some(b.name()),
                None,
            )?;
            bait = Some(b);
        }
        let b = bait.context("Missing decoy")?;
        match Guard::arm(self.location(k)?, &b) {
            Ok(g) => {
                self.observations.remove(&k);
                self.guards.insert(k, g);
                self.states.insert(k, Status::Armed);
            }
            Err(e) if matches!(e.downcast_ref::<std::io::Error>(),Some(io) if io.kind()==std::io::ErrorKind::NotFound) =>
            {
                // Never reuse the missing name. A new random file will be
                // created with FILE_CREATE on the next reconciliation.
                self.log.record(
                    Change::Retired(k),
                    &format!("{} missing · retiring record", k.label()),
                    Some(b.name()),
                    None,
                )?;
                self.fault(k, e)?;
            }
            Err(e) => self.fault(k, e)?,
        }
        Ok(())
    }
    fn detect(&mut self) -> Result<bool> {
        let ready: Vec<_> = self
            .guards
            .iter()
            .filter_map(|(&kind, g)| match g.wait(0) {
                Ok(false) => None,
                result => Some((kind, result)),
            })
            .collect();
        if ready.is_empty() {
            return Ok(false);
        }
        for (k, _) in &ready {
            self.guards.remove(k);
        }
        for (k, result) in ready {
            if let Err(e) = result {
                self.fault(k, e)?;
                continue;
            }
            let b = self.bait(k).context("Untracked decoy")?;
            let reader = b
                .verified(self.location(k)?, Mode::Read)
                .and_then(|file| process::observe(&file))
                .ok();
            let trusted = reader
                .as_ref()
                .is_some_and(|r| self.trusted.contains(&(r.pid, r.started, k)));
            let title = if trusted {
                "Trusted holder observed"
            } else {
                "File access signaled"
            };
            let image = reader
                .as_ref()
                .filter(|_| !trusted)
                .and_then(|r| process::fingerprint(r).ok());
            let seq = self.log.record(
                if trusted { Change::Note } else { Change::Alert },
                &format!("{title} · {}", k.label()),
                Some(b.name()),
                reader,
            )?;
            self.observations.insert(k, seq);
            if let Some(image) = image {
                self.images.insert(k, (seq, image));
            }
            self.states
                .insert(k, Status::Retry("Waiting to rearm".into()));
            if !trusted
                && self.frozen.is_none()
                && self
                    .log
                    .history
                    .front()
                    .and_then(|event| event.reader.as_ref())
                    .is_some_and(process::Reader::control_candidate)
            {
                self.respond(seq, Action::Freeze, true)?;
                // respond also returns Ok when a refusal was successfully logged.
                if self.log.response_mode == ResponseMode::AutoQuarantine
                    && self.frozen.as_ref().is_some_and(|lease| lease.id == seq)
                {
                    self.respond(seq, Action::Quarantine, true)?;
                }
            }
            let registered = k
                .browser()
                .map_or_else(|| k.registered(), |browser| self.installation(browser));
            self.reconcile(k, registered)?;
        }
        Ok(true)
    }
    fn act(&mut self, id: u64, action: Action, automatic: bool) -> Result<()> {
        let view = self.snapshot();
        let event = view
            .pending()
            .find(|e| e.seq == id)
            .context("Alert already reviewed or expired")?;
        ensure!(
            view.frozen.is_none() || (view.frozen == Some(id) && action != Action::Freeze),
            "Resume the current process first"
        );
        if action == Action::AllowOnce {
            return Ok(());
        }
        let r = event.reader.as_ref().context("No single holder")?;
        ensure!(view.can_review_holder(event), "Holder observation expired");
        let b = self
            .log
            .baits
            .iter()
            .find(|b| {
                Some(b.name()) == event.file && self.observations.get(&b.kind) == Some(&event.seq)
            })
            .context("Decoy retired")?;
        ensure!(
            !self.guards.contains_key(&b.kind),
            "File already rearmed. Original holder gone"
        );
        let file = b.verified(self.location(b.kind)?, Mode::Read)?;
        match action {
            Action::Trust => {
                process::check(&file, r)?;
                self.trusted.insert((r.pid, r.started, b.kind));
            }
            Action::Freeze | Action::Terminate | Action::Quarantine | Action::Delete => {
                ensure!(self.log.enabled, "Monitoring paused");
                if action == Action::Terminate {
                    process::terminate(&file, r, None)?;
                } else if matches!(action, Action::Quarantine | Action::Delete) {
                    let &(_, image) = self
                        .images
                        .get(&b.kind)
                        .filter(|(seq, _)| *seq == id)
                        .context("No verified executable fingerprint for this alert")?;
                    let suspension = if automatic {
                        let lease = self
                            .frozen
                            .as_ref()
                            .filter(|f| f.id == id)
                            .context("Freeze ended")?;
                        Some(&lease.state)
                    } else {
                        None
                    };
                    process::remediate(
                        &file,
                        r,
                        image,
                        (action == Action::Quarantine).then_some((&self.vault, id)),
                        suspension,
                    )?;
                } else {
                    let timed = automatic
                        && view.response_mode == ResponseMode::TimedQuarantine
                        && view.verified_images.contains(&id);
                    self.frozen = Some(Lease::start(id, process::freeze(&file, r)?, timed)?);
                }
            }
            Action::AllowOnce => (),
        }
        Ok(())
    }
    fn tick_freeze(&mut self, now: Instant) -> Result<bool> {
        let Some(lease) = self.frozen.as_mut() else {
            return Ok(false);
        };
        let id = lease.id;
        if lease.timer.is_finished() || now >= lease.release_at {
            if lease.quarantine_at.is_some() {
                self.record_response(
                    id,
                    Change::Issue,
                    "Automatic quarantine skipped · freeze expired",
                )?;
            }
            self.resume()?;
            return Ok(true);
        }
        if lease.quarantine_at.is_some_and(|deadline| now >= deadline) {
            // A logged refusal also returns Ok. Consume the deadline first
            // so a failed attempt can never repeat or target another alert.
            lease.quarantine_at = None;
            self.respond(id, Action::Quarantine, true)?;
            return Ok(true);
        }
        Ok(false)
    }
    fn resume(&mut self) -> Result<()> {
        if let Some(lease) = self.frozen.take() {
            let id = lease.id;
            let _ = lease.release.send(());
            lease
                .timer
                .join()
                .map_err(|_| anyhow::anyhow!("Release timer interrupted"))?;
            self.record_response(id, Change::Action, "Freeze released")?;
        }
        Ok(())
    }
    fn record_response(&mut self, id: u64, change: Change, message: &str) -> Result<()> {
        let origin = self.log.alert(id);
        let file = origin.and_then(|e| e.file.clone());
        let reader = origin.and_then(|e| e.reader.clone());
        let source = origin.map_or("", |e| {
            e.detail
                .strip_prefix("File access signaled · ")
                .unwrap_or("")
        });
        let suffix = if source.is_empty() {
            String::new()
        } else {
            format!(" · {source}")
        };
        self.log.record_linked(
            change,
            &format!("{message} · event #{id}{suffix}"),
            file,
            reader,
            Some(id),
        )?;
        Ok(())
    }
    fn respond(&mut self, id: u64, action: Action, automatic: bool) -> Result<()> {
        let label = match action {
            Action::AllowOnce => "Allowed once",
            Action::Trust => "Trusted for this decoy until exit",
            Action::Freeze
                if automatic && self.log.response_mode == ResponseMode::TimedQuarantine =>
            {
                "Automatically frozen for up to 30 s · file unverified, no automatic quarantine"
            }
            Action::Freeze if automatic => "Automatically frozen for up to 30 s",
            Action::Freeze => "Frozen for up to 30 s",
            Action::Terminate => "Process terminated",
            Action::Quarantine if automatic => {
                "Automatically stopped the app and quarantined its file"
            }
            Action::Quarantine => "Process terminated and executable quarantined",
            Action::Delete => "Process terminated and executable deleted",
        };
        if matches!(
            action,
            Action::Terminate | Action::Quarantine | Action::Delete
        ) {
            let source = if automatic { "Automatic" } else { "Confirmed" };
            self.record_response(
                id,
                Change::Action,
                &format!("{source} request · {action:?}"),
            )?;
            if automatic
                && !self
                    .frozen
                    .as_ref()
                    .is_some_and(|lease| lease.id == id && !lease.timer.is_finished())
            {
                return self.record_response(
                    id,
                    Change::Issue,
                    "Automatic quarantine skipped · freeze ended",
                );
            }
        }
        if !automatic
            && action != Action::Freeze
            && let Some(lease) = self.frozen.as_mut().filter(|f| f.id == id)
        {
            lease.quarantine_at = None;
        }
        match self.act(id, action, automatic) {
            Ok(()) => {
                if action == Action::Freeze {
                    if self
                        .frozen
                        .as_ref()
                        .is_some_and(|f| f.quarantine_at.is_some())
                    {
                        return self.record_response(
                            id,
                            Change::Action,
                            "Automatically frozen · quarantine in 2 minutes unless you respond",
                        );
                    }
                    return self.record_response(id, Change::Action, label);
                }
                if self.frozen.as_ref().is_some_and(|lease| lease.id == id) {
                    self.resume()?;
                }
                self.record_response(id, Change::Resolved(id), label)
            }
            Err(e) => self.record_response(
                id,
                Change::Issue,
                &format!("Action incomplete · {action:?} · {e:#}"),
            ),
        }
    }
    fn command(&mut self, cmd: Command) -> Result<()> {
        match cmd {
            Command::Monitor(on) => {
                if !on {
                    self.resume()?;
                    self.observations.clear();
                    self.guards.clear();
                }
                self.log.record(
                    Change::Monitoring(on),
                    if on {
                        "Monitoring resumed"
                    } else {
                        "Monitoring paused"
                    },
                    None,
                    None,
                )?;
                self.refresh = Instant::now();
            }
            Command::SetResponseMode(mode) => {
                if mode != self.log.response_mode
                    && let Some(lease) = self.frozen.as_mut()
                    && lease.quarantine_at.take().is_some()
                {
                    let id = lease.id;
                    self.record_response(
                        id,
                        Change::Action,
                        "Timed quarantine canceled · policy changed",
                    )?;
                }
                self.log.record(
                    Change::ResponseMode(mode),
                    match mode {
                        ResponseMode::TimedQuarantine => {
                            "Auto-freeze and prompt · quarantine after 2 minutes"
                        }
                        ResponseMode::Prompt => "Auto-freeze enabled · ask before removal",
                        ResponseMode::AutoQuarantine => {
                            "Auto-freeze and automatic quarantine enabled"
                        }
                        ResponseMode::Manual => "Auto-freeze enabled · ask what to do",
                    },
                    None,
                    None,
                )?;
            }
            Command::Retry => {
                self.refresh = Instant::now();
                self.log
                    .record(Change::Action, "Recheck requested", None, None)?;
            }
            Command::Test => {
                self.log.record_test(probe(&self.vault))?;
            }
            Command::Respond(id, action) => self.respond(id, action, false)?,
            Command::Resume(id) => {
                if self.frozen.as_ref().is_some_and(|f| f.id == id) {
                    self.resume()?;
                }
            }
            Command::ClearTrust => {
                self.trusted.clear();
                self.log
                    .record(Change::Action, "Session trust cleared", None, None)?;
            }
        }
        Ok(())
    }
    fn run(&mut self, rx: Receiver<Command>, out: &Updates, wake: &dyn Fn()) -> Result<()> {
        let mut changed = true;
        loop {
            changed |= self.detect()?;
            let full = self.refresh <= Instant::now();
            if full || self.retry <= Instant::now() {
                for k in CATALOG {
                    if full || matches!(self.states.get(&k), Some(Status::Retry(_))) {
                        self.reconcile(k, k.registered())?;
                        changed = true;
                    }
                }
                if full {
                    self.scan_browsers()?;
                    self.refresh = Instant::now() + Duration::from_secs(30);
                } else {
                    for index in 0..self.browsers.len() {
                        let state = self.browsers[index];
                        if let Some(installed) = state.installed {
                            for kind in state.browser.kinds() {
                                if matches!(self.states.get(&kind), Some(Status::Retry(_)))
                                    && self.log.folders.contains_key(&state.browser.site())
                                    && self.log.full_decoys.contains(&state.browser.site())
                                        != installed
                                {
                                    self.reconcile(kind, Ok(installed))?;
                                    changed = true;
                                }
                            }
                        }
                    }
                }
                self.retry = Instant::now() + Duration::from_secs(1);
            }
            if changed {
                publish(out, self.snapshot(), wake)?;
                changed = false;
            }
            let wait = if self.guards.is_empty() && self.frozen.is_none() {
                self.retry
                    .min(self.refresh)
                    .saturating_duration_since(Instant::now())
            } else {
                Duration::from_millis(12)
            };
            match rx.recv_timeout(wait) {
                Ok(cmd) => {
                    self.command(cmd)?;
                    self.tick_freeze(Instant::now())?;
                    changed = true;
                }
                Err(RecvTimeoutError::Disconnected) => {
                    self.guards.clear();
                    self.resume()?;
                    return Ok(());
                }
                Err(RecvTimeoutError::Timeout) => changed |= self.tick_freeze(Instant::now())?,
            }
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn updates_wake_once_until_consumed() -> Result<()> {
        let updates = Updates::default();
        let calls = std::cell::Cell::new(0);
        let wake = || {
            assert!(updates.try_lock().is_ok_and(|slot| slot.is_some()));
            calls.set(calls.get() + 1);
        };
        publish(&updates, Snapshot::default(), &wake)?;
        publish(
            &updates,
            Snapshot {
                trusted: 2,
                ..Default::default()
            },
            &wake,
        )?;
        assert_eq!(calls.get(), 1);
        let latest = updates.lock().ok().and_then(|mut slot| slot.take());
        assert_eq!(latest.map(|s| s.trusted), Some(2));
        publish(&updates, Snapshot::default(), &wake)?;
        assert_eq!(calls.get(), 2);
        Ok(())
    }

    #[test]
    fn isolated_brave_profile_and_restart() -> Result<()> {
        let t = tempfile::tempdir()?;
        let user_data = Browser::Brave
            .parts()
            .iter()
            .fold(t.path().to_owned(), |p, s| p.join(s));
        let active = user_data.join("Default");
        std::fs::create_dir_all(&active)?;
        std::fs::write(active.join("Login Data"), "preserve")?;
        let mut paths = HashMap::new();
        paths.insert(Site::Brave, t.path().to_owned());
        let mut e = Engine::new(t.path().into())?;
        e.sites = Some(paths.clone());
        e.sync_browser(
            Browser::Brave,
            false,
            Err(anyhow::anyhow!("Unknown registration")),
        )?;
        assert_eq!(std::fs::read_dir(&user_data)?.count(), 1);
        let kinds = [Kind::BraveLogin, Kind::BraveCookies, Kind::BraveSession];
        e.sync_browser(Browser::Brave, true, Ok(true))?;
        for k in kinds {
            assert_eq!(e.states[&k], Status::Armed);
        }
        let profile = e.location(Kind::BraveLogin)?.path.clone();
        assert_eq!(profile.parent(), Some(user_data.as_path()));
        assert_ne!(profile, active);
        let originals = e.log.baits.clone();
        drop(e);
        assert_eq!(std::fs::read_dir(&profile)?.count(), 3);
        let mut e = Engine::new(t.path().into())?;
        e.sites = Some(paths.clone());
        e.sync_browser(Browser::Brave, true, Ok(true))?;
        for k in kinds {
            assert_eq!(e.states[&k], Status::Armed);
        }
        assert_eq!(originals, e.log.baits);
        drop(e);
        std::fs::rename(&profile, user_data.join("old"))?;
        junction::create(&active, &profile)?;
        let mut e = Engine::new(t.path().into())?;
        e.sites = Some(paths);
        e.reconcile(Kind::BraveCookies, Ok(true))?;
        assert!(matches!(e.states[&Kind::BraveCookies], Status::Retry(_)));
        // Keep the junction intact but move it out of the replacement's way.
        std::fs::rename(&profile, user_data.join("redirect"))?;
        let name = profile
            .file_name()
            .and_then(|s| s.to_str())
            .context("No name")?;
        let _replacement = Vault::child(&user_data, name, Mode::CreateRoot)?;
        e.reconcile(Kind::BraveLogin, Ok(true))?;
        assert!(matches!(e.states[&Kind::BraveLogin], Status::Retry(_)));
        assert_eq!(std::fs::read_dir(&profile)?.count(), 0);
        assert_eq!(std::fs::read_dir(&active)?.count(), 1);
        assert_eq!(std::fs::read(active.join("Login Data"))?, b"preserve");
        Ok(())
    }

    #[test]
    fn browser_install_after_restart_and_uninstall() -> Result<()> {
        let t = tempfile::tempdir()?;
        let mut e = Engine::new(t.path().into())?;
        e.scan_browsers()?;
        assert_eq!(e.guards.len(), browser::ALL.len() * 3);
        let b = Browser::Firefox;
        let k = b.kinds()[0];
        let offline = e.location(k)?.path.clone();
        assert!(
            offline
                .parent()
                .is_some_and(|p| p.ends_with(r"Mozilla\Firefox\Profiles"))
        );
        let parent = offline.parent().context("Missing Profiles")?;
        let active = parent.join("default-release");
        std::fs::create_dir(&active)?;
        std::fs::write(active.join("Cookies"), "preserve")?;
        drop(e);
        let mut e = Engine::new(t.path().into())?;
        e.sync_browser(b, true, Ok(true))?;
        assert!(!offline.exists(), "{:?}", e.states);
        let secondary = e.location(k)?.path.clone();
        assert_ne!(secondary, offline);
        assert_eq!(secondary.parent(), Some(parent));
        assert!(e.snapshot().browsers[0].is_default);
        for kind in b.kinds() {
            assert_eq!(e.states[&kind], Status::Armed);
        }
        std::fs::write(secondary.join("other"), "unrelated")?;
        e.sync_browser(b, false, Ok(false))?;
        assert_eq!(std::fs::read(secondary.join("other"))?, b"unrelated");
        assert_eq!(std::fs::read_dir(&secondary)?.count(), 1);
        assert_eq!(std::fs::read(active.join("Cookies"))?, b"preserve");
        assert!(e.log.full_decoys.contains(&b.site()));
        Ok(())
    }

    #[test]
    fn browser_unsafe_parent_and_modified_file_are_preserved() -> Result<()> {
        let t = tempfile::tempdir()?;
        let mut e = Engine::new(t.path().into())?;
        let b = Browser::Chrome;
        let target = t.path().join("existing");
        std::fs::create_dir(&target)?;
        junction::create(&target, e.vault.path.join("Google"))?;
        e.sync_browser(b, false, Ok(false))?;
        assert!(matches!(e.states[&b.kinds()[0]], Status::Retry(_)));
        assert_eq!(std::fs::read_dir(&target)?.count(), 0);
        let b = Browser::Edge;
        e.sync_browser(b, false, Ok(false))?;
        let profile = e.location(b.kinds()[0])?.path.clone();
        e.guards.clear();
        std::fs::write(profile.join("Cookies"), "changed")?;
        e.sync_browser(b, true, Ok(true))?;
        assert!(matches!(e.states[&b.kinds()[0]], Status::Retry(_)));
        assert_eq!(std::fs::read(profile.join("Cookies"))?, b"changed");
        assert_eq!(std::fs::read_dir(profile)?.count(), 3);
        Ok(())
    }

    #[test]
    fn expanded_decoys_use_private_children() -> Result<()> {
        let t = tempfile::tempdir()?;
        let mut e = Engine::new(t.path().into())?;
        for k in CATALOG {
            if k.site().is_some() && k.site() != Some(Site::Brave) {
                e.reconcile(k, Ok(false))?;
                assert_eq!(e.states[&k], Status::Armed);
                assert_eq!(e.location(k)?.path.parent(), Some(e.vault.path.as_path()));
            }
        }
        assert_eq!(e.guards.len(), 12);
        assert_eq!(e.folders.len(), 5);
        Ok(())
    }
    #[test]
    fn personal_decoys_upgrade_and_signal_reads() -> Result<()> {
        let t = tempfile::tempdir()?;
        let home = t.path().join("Home");
        let desktop = home.join("Desktop");
        let docs = home.join("Documents");
        std::fs::create_dir_all(&desktop)?;
        std::fs::create_dir(&docs)?;
        let original = home.join("Password list.txt");
        std::fs::write(&original, "keep")?;
        let paths = HashMap::from([
            (Site::Home, home.clone()),
            (Site::Desktop, desktop.clone()),
            (Site::Documents, docs.clone()),
        ]);
        let start = || -> Result<Engine> {
            let mut e = Engine::new(t.path().into())?;
            e.sites = Some(paths.clone());
            Ok(e)
        };
        let mut e = start()?;
        e.reconcile(Kind::Notes, Ok(false))?;
        e.reconcile(Kind::Recovery, Ok(false))?;
        let old = e.log.folders.clone();
        let note = e.bait(Kind::Notes).context("Missing original note")?;
        drop(e);

        let additions = [
            (Kind::HomeNotes, home),
            (Kind::DesktopNotes, desktop),
            (Kind::BackupCodes, docs),
        ];
        let mut e = start()?;
        for (k, base) in &additions {
            e.reconcile(*k, Ok(false))?;
            assert_eq!(e.location(*k)?.path.parent(), Some(base.as_path()));
        }
        for (site, identity) in old {
            assert_eq!(e.log.folders[&site], identity);
        }
        note.verified(e.location(Kind::Notes)?, Mode::Read)?;
        let last = e.log.bytes;
        drop(e);

        let mut e = start()?;
        for (k, _) in additions {
            e.reconcile(k, Ok(false))?;
            assert_eq!(e.states[&k], Status::Armed);
            let file = e
                .location(k)?
                .path
                .join(e.bait(k).context("Missing file")?.name());
            let guard = e.guards.remove(&k).context("Missing guard")?;
            let reader = thread::spawn(move || std::fs::read_to_string(file));
            let signal = guard.wait(3000);
            drop(guard);
            let contents = reader
                .join()
                .map_err(|_| anyhow::anyhow!("Reader failed"))??;
            assert!(signal?, "No read signal for {k:?}");
            assert!(contents.contains("invalid-"));
        }
        assert_eq!(last, e.log.bytes);
        assert_eq!(std::fs::read(original)?, b"keep");
        Ok(())
    }

    #[test]
    fn changed_home_decoy_is_preserved_and_reported() -> Result<()> {
        let t = tempfile::tempdir()?;
        let mut e = Engine::new(t.path().into())?;
        let k = Kind::HomeNotes;
        e.reconcile(k, Ok(false))?;
        let path = e
            .location(k)?
            .path
            .join(e.bait(k).context("Missing file")?.name());
        drop(e);
        std::fs::write(&path, "changed")?;
        let mut e = Engine::new(t.path().into())?;
        e.reconcile(k, Ok(false))?;
        assert!(matches!(e.states[&k], Status::Retry(_)));
        assert!(!e.guards.contains_key(&k));
        assert_eq!(std::fs::read(&path)?, b"changed");
        assert_eq!(std::fs::read_dir(&e.location(k)?.path)?.count(), 1);
        Ok(())
    }

    #[test]
    fn missing_decoy_gets_a_new_identity() -> Result<()> {
        let t = tempfile::tempdir()?;
        let mut e = Engine::new(t.path().into())?;
        let k = Kind::Session;
        e.reconcile(k, Ok(false))?;
        let old = e.bait(k).context("Missing decoy")?;
        e.guards.clear();
        old.retire(&e.vault)?;
        e.reconcile(k, Ok(false))?;
        assert!(e.bait(k).is_none());
        e.reconcile(k, Ok(false))?;
        assert_ne!(old.name(), e.bait(k).context("Failed to restore")?.name());
        assert!(e.guards.contains_key(&k));
        Ok(())
    }
    #[test]
    fn registration_retires_only_owned_bait() -> Result<()> {
        let t = tempfile::tempdir()?;
        let mut e = Engine::new(t.path().into())?;
        e.reconcile(Kind::Firefox, Ok(false))?;
        let b = e.bait(Kind::Firefox).context("Missing bait")?;
        e.reconcile(Kind::Firefox, Ok(true))?;
        assert!(!e.vault.path.join(b.name()).exists());
        assert!(e.bait(Kind::Firefox).is_none());
        e.reconcile(Kind::Firefox, Ok(true))?;
        assert!(e.guards.is_empty());
        e.reconcile(Kind::Firefox, Ok(false))?;
        assert_ne!(e.bait(Kind::Firefox), Some(b));
        e.reconcile(Kind::Firefox, Err(anyhow::anyhow!("Access denied")))?;
        assert!(e.guards.is_empty());
        assert!(e.bait(Kind::Firefox).is_some());
        Ok(())
    }
    #[test]
    fn timed_quarantine_waits_and_refuses_only_once_if_revalidation_fails() -> Result<()> {
        let t = tempfile::tempdir()?;
        let mut e = Engine::new(t.path().into())?;
        let id = e.log.record(Change::Alert, "No holder", None, None)?;
        let lease = Lease::start(id, tempfile::tempfile()?.into(), true)?;
        let deadline = lease.quarantine_at.context("No decision timer")?;
        let release = lease.release_at;
        e.frozen = Some(lease);
        assert!(!e.tick_freeze(deadline - Duration::from_millis(1))?);
        assert!(e.tick_freeze(deadline)?);
        assert_eq!(e.snapshot().frozen, Some(id));
        assert_eq!(e.snapshot().quarantine_at, None);
        assert!(!e.tick_freeze(deadline + Duration::from_secs(1))?);
        assert!(e.tick_freeze(release)?);
        let view = e.snapshot();
        assert!(view.frozen.is_none());
        assert!(view.pending().any(|event| event.seq == id));
        assert_eq!(
            view.events
                .iter()
                .filter(|event| matches!(event.change, Change::Issue))
                .count(),
            1
        );
        assert_eq!(
            view.events
                .iter()
                .filter(|event| event.detail.starts_with("Automatic request"))
                .count(),
            1
        );
        Ok(())
    }
    #[test]
    fn expired_freeze_never_attempts_quarantine() -> Result<()> {
        let t = tempfile::tempdir()?;
        let mut e = Engine::new(t.path().into())?;
        let id = e.log.record(Change::Alert, "No holder", None, None)?;
        let lease = Lease::start(id, tempfile::tempfile()?.into(), true)?;
        let release = lease.release_at;
        e.frozen = Some(lease);
        assert!(e.tick_freeze(release)?);
        assert!(e.snapshot().frozen.is_none());
        assert!(
            e.log
                .history
                .iter()
                .any(|event| event.detail.contains("quarantine skipped"))
        );
        assert!(
            !e.log
                .history
                .iter()
                .any(|event| event.detail.starts_with("Automatic request"))
        );
        Ok(())
    }
    #[test]
    fn timed_freeze_honors_only_matching_decisions_and_cancels_on_policy_change() -> Result<()> {
        let t = tempfile::tempdir()?;
        let mut e = Engine::new(t.path().into())?;
        let other = e.log.record(Change::Alert, "Earlier alert", None, None)?;
        for decision in [
            Command::Resume as fn(u64) -> Command,
            |id| Command::Respond(id, Action::AllowOnce),
            |_| Command::Monitor(false),
            |_| Command::SetResponseMode(ResponseMode::Prompt),
        ] {
            let id = e.log.record(Change::Alert, "Test alert", None, None)?;
            let lease = Lease::start(id, tempfile::tempfile()?.into(), true)?;
            let deadline = lease.quarantine_at.context("No decision timer")?;
            e.frozen = Some(lease);
            e.command(Command::Resume(other))?;
            e.command(Command::Respond(other, Action::AllowOnce))?;
            assert_eq!(e.snapshot().quarantine_at, Some(deadline));
            e.command(decision(id))?;
            assert!(e.snapshot().quarantine_at.is_none());
            assert!(!e.tick_freeze(deadline)?);
            if e.log.response_mode == ResponseMode::Prompt {
                assert_eq!(e.snapshot().frozen, Some(id));
                e.resume()?;
            }
            assert!(e.snapshot().frozen.is_none());
            if !e.log.enabled {
                e.command(Command::Monitor(true))?;
            }
        }
        Ok(())
    }
    #[test]
    fn automatic_quarantine_requires_a_live_freeze() -> Result<()> {
        let t = tempfile::tempdir()?;
        let mut e = Engine::new(t.path().into())?;
        e.command(Command::SetResponseMode(ResponseMode::AutoQuarantine))?;
        let id = e.log.record(Change::Alert, "Unknown app", None, None)?;
        e.respond(id, Action::Freeze, true)?;
        assert!(e.snapshot().frozen.is_none());
        e.respond(id, Action::Quarantine, true)?;
        let state = e.snapshot();
        assert!(
            state
                .events
                .front()
                .is_some_and(|event| matches!(event.change, Change::Issue)
                    && event.detail.contains("quarantine skipped"))
        );
        assert!(state.pending().any(|event| event.seq == id));
        Ok(())
    }
    #[test]
    fn response_policy_persists() -> Result<()> {
        let t = tempfile::tempdir()?;
        let load = || Engine::new(t.path().into());
        let mut e = load()?;
        assert_eq!(e.snapshot().response_mode, ResponseMode::TimedQuarantine);
        for mode in [
            ResponseMode::AutoQuarantine,
            ResponseMode::Manual,
            ResponseMode::Prompt,
            ResponseMode::TimedQuarantine,
        ] {
            e.command(Command::SetResponseMode(mode))?;
            drop(e);
            e = load()?;
            assert_eq!(e.snapshot().response_mode, mode);
        }
        for (legacy, mode) in [
            (Change::Review(true), ResponseMode::Manual),
            (Change::Review(false), ResponseMode::Prompt),
            (Change::AutoFreeze, ResponseMode::Prompt),
        ] {
            e.log.record(legacy, "Legacy choice", None, None)?;
            drop(e);
            e = load()?;
            assert_eq!(e.snapshot().response_mode, mode);
        }
        Ok(())
    }
    #[test]
    fn unknown_reader_is_alert_only() -> Result<()> {
        let t = tempfile::tempdir()?;
        let mut e = Engine::new(t.path().into())?;
        let id = e.log.record(Change::Alert, "unattributed", None, None)?;
        for a in [
            Action::Trust,
            Action::Freeze,
            Action::Terminate,
            Action::Quarantine,
            Action::Delete,
        ] {
            assert!(e.act(id, a, false).is_err());
        }
        e.command(Command::Respond(id, Action::AllowOnce))?;
        assert!(e.snapshot().pending().next().is_none());
        assert!(e.act(id, Action::AllowOnce, false).is_err());
        Ok(())
    }
}
