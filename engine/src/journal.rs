use crate::{
    decoy::{Bait, Kind, Site},
    process::Reader,
    security::protect,
    vault::{Mode, Vault},
};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, VecDeque},
    fs::File,
    io::{Read, Write},
    time::{SystemTime, UNIX_EPOCH},
};
pub(crate) const MAX: u64 = 64 * 1024 * 1024;
const RECENT: usize = 256;
const EXTRA_ALERTS: usize = 128;
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ResponseMode {
    #[default]
    TimedQuarantine,
    Prompt,
    AutoQuarantine,
    Manual,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum Change {
    Folder(Site, u64, (u32, u64)),
    FullDecoy(Site, u64, (u32, u64)),
    Detached(Site),
    Created(Bait),
    Retired(Kind),
    Monitoring(bool),
    Review(bool),
    AutoFreeze,
    Alert,
    Test,
    Note,
    Action,
    Resolved(u64),
    Issue,
    ResponseMode(ResponseMode),
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Event {
    pub seq: u64,
    pub time: i64,
    pub change: Change,
    pub detail: String,
    pub file: Option<String>,
    pub reader: Option<Reader>,
    // Omit absent links so pre-upgrade records retain their exact authenticated bytes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub alert_id: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub report: Option<Box<crate::TestReport>>,
}
impl Event {
    pub fn original_alert(&self) -> Option<u64> {
        match self.change {
            Change::Resolved(id) => Some(id),
            _ => self.alert_id,
        }
    }
}
pub fn clean(s: &str) -> String {
    s.chars()
        .take(1024)
        .map(|c| {
            let hidden = matches!(c, '\u{061c}' | '\u{200b}'..='\u{200f}' |
            '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}');
            if c.is_control() || hidden { '�' } else { c }
        })
        .collect()
}
impl Event {
    fn sanitized(mut self) -> Self {
        self.detail = clean(&self.detail);
        self.file = self.file.map(|s| clean(&s));
        if let Some(r) = self.reader.as_mut() {
            r.path = clean(&r.path);
            r.signature = clean(&r.signature);
        }
        self
    }
}
pub struct Journal {
    file: File,
    key: [u8; 32],
    prev: [u8; 32],
    seq: u64,
    pub history: VecDeque<Event>,
    pending: BTreeMap<u64, Event>,
    pub bytes: u64,
    pub last_test: Option<(i64, bool)>,
    pub last_report: Option<(u64, crate::TestReport)>,
    pub baits: Vec<Bait>,
    pub folders: std::collections::HashMap<Site, (u64, (u32, u64))>,
    pub full_decoys: std::collections::HashSet<Site>,
    pub enabled: bool,
    pub response_mode: ResponseMode,
}
impl Journal {
    pub fn load(v: &Vault) -> Result<Self> {
        let mut file = v
            .open("history.jsonl", Mode::Journal)
            .context("History locked or unsafe. Check for another running instance")?;
        let size = file.metadata()?.len();
        ensure!(size <= MAX, "History exceeds safety limit");
        let mut raw = String::new();
        file.read_to_string(&mut raw)?;
        let mut lines = raw.lines();
        let mut key = [0; 32];
        if size == 0 {
            getrandom::fill(&mut key)
                .map_err(|e| anyhow::anyhow!("Random source unavailable: {e}"))?;
            writeln!(
                file,
                "{}",
                serde_json::to_string(&protect(&mut key, true)?)?
            )?;
            file.sync_all()?;
        } else {
            ensure!(
                raw.ends_with('\n'),
                "Incomplete journal. Preserved for review"
            );
            let mut sealed: Vec<u8> =
                serde_json::from_str(lines.next().context("Missing header")?)?;
            let data = protect(&mut sealed, false)?;
            ensure!(data.len() == 32, "Invalid journal key");
            key.copy_from_slice(&data);
        }
        let mut j = Self {
            bytes: file.metadata()?.len(),
            last_test: None,
            last_report: None,
            pending: BTreeMap::new(),
            file,
            key,
            prev: [0; 32],
            seq: 0,
            history: VecDeque::new(),
            baits: Vec::new(),
            folders: Default::default(),
            full_decoys: Default::default(),
            enabled: true,
            // Before timed quarantine, even an implicit default required confirmation.
            response_mode: ResponseMode::Prompt,
        };
        for line in lines {
            let (event, stored): (Event, String) = serde_json::from_str(line)?;
            let hash = j.digest(&event)?;
            ensure!(
                stored == hash.to_hex().as_str()
                    && event.seq == j.seq + 1
                    && line == serde_json::to_string(&(&event, &stored))?,
                "Journal integrity check failed"
            );
            j.apply(event.sanitized(), hash);
        }
        if size == 0 {
            j.record(
                Change::ResponseMode(ResponseMode::default()),
                "New installation · freeze and ask, then try quarantine after 2 minutes",
                None,
                None,
            )?;
        }
        Ok(j)
    }
    fn digest(&self, event: &Event) -> Result<blake3::Hash> {
        let mut h = blake3::Hasher::new_keyed(&self.key);
        h.update(&self.prev);
        h.update(&serde_json::to_vec(event)?);
        Ok(h.finalize())
    }
    fn apply(&mut self, event: Event, hash: blake3::Hash) {
        self.prev = *hash.as_bytes();
        self.seq = event.seq;
        match &event.change {
            Change::FullDecoy(site, nonce, identity) => {
                self.full_decoys.insert(*site);
                self.folders.insert(*site, (*nonce, *identity));
            }
            Change::Detached(site) => {
                self.full_decoys.remove(site);
                self.folders.remove(site);
            }
            Change::Folder(site, nonce, identity) => {
                self.folders.insert(*site, (*nonce, *identity));
            }
            Change::Created(b) => self.baits.push(b.clone()),
            Change::Retired(k) => self.baits.retain(|b| b.kind != *k),
            Change::Monitoring(on) => self.enabled = *on,
            Change::Test | Change::Issue
                if event.report.is_some()
                    || matches!(event.change, Change::Test)
                    || event.detail.starts_with("Self-test failed · ") =>
            {
                self.last_test = Some((event.time, matches!(event.change, Change::Test)));
                self.last_report = event
                    .report
                    .as_deref()
                    .map(|report| (event.seq, report.clone()));
            }
            Change::Alert => {
                self.pending.insert(event.seq, event.clone());
            }
            Change::Resolved(id) => {
                self.pending.remove(id);
            }
            // Older journals never imply consent to automatic removal.
            Change::Review(true) => self.response_mode = ResponseMode::Manual,
            Change::Review(false) | Change::AutoFreeze => self.response_mode = ResponseMode::Prompt,
            Change::ResponseMode(mode) => self.response_mode = *mode,
            _ => (),
        }
        self.history.push_front(event);
        self.history.truncate(RECENT);
    }
    pub fn alert(&self, id: u64) -> Option<&Event> {
        self.pending.get(&id)
    }
    // Limit the amount of data copied to the UI. Reviewing one brings the next
    // older alert into view. Always keep an active freeze accessible.
    pub fn review_window(&self, frozen: Option<u64>) -> (VecDeque<Event>, usize) {
        let mut events = self.history.clone();
        let oldest = events.back().map_or(0, |e| e.seq);
        let mut older = self.pending.range(..oldest).rev();
        events.extend(older.by_ref().take(EXTRA_ALERTS).map(|(_, e)| e.clone()));
        if let Some(event) = frozen.and_then(|id| self.alert(id))
            && events.back().is_some_and(|e| e.seq > event.seq)
        {
            events.push_back(event.clone());
        }
        let recent = self.pending.range(oldest..).count();
        let hidden = self.pending.len() - recent - (events.len() - self.history.len());
        (events, hidden)
    }
    pub fn record(
        &mut self,
        change: Change,
        detail: &str,
        file: Option<String>,
        reader: Option<Reader>,
    ) -> Result<u64> {
        self.record_linked(change, detail, file, reader, None)
    }
    pub fn record_linked(
        &mut self,
        change: Change,
        detail: &str,
        file: Option<String>,
        reader: Option<Reader>,
        alert_id: Option<u64>,
    ) -> Result<u64> {
        self.append(change, detail, file, reader, alert_id, None)
    }
    pub fn record_test(&mut self, report: crate::TestReport) -> Result<u64> {
        let (change, detail) = if report.passed() {
            (
                Change::Test,
                "Self-test passed · Xach detected the temporary file opening",
            )
        } else {
            (
                Change::Issue,
                "Self-test failed · Review the checks for details",
            )
        };
        self.append(change, detail, None, None, None, Some(Box::new(report)))
    }
    fn append(
        &mut self,
        change: Change,
        detail: &str,
        file: Option<String>,
        reader: Option<Reader>,
        alert_id: Option<u64>,
        report: Option<Box<crate::TestReport>>,
    ) -> Result<u64> {
        let event = Event {
            report,
            alert_id,
            seq: self.seq + 1,
            time: SystemTime::now()
                .duration_since(UNIX_EPOCH)?
                .as_millis()
                .try_into()?,
            change,
            detail: detail.to_owned(),
            file,
            reader,
        }
        .sanitized();
        let hash = self.digest(&event)?;
        let mut line = serde_json::to_vec(&(&event, hash.to_hex().as_str()))?;
        line.push(b'\n');
        let bytes = self.file.metadata()?.len() + line.len() as u64;
        ensure!(bytes <= MAX, "History full. Monitoring stopped");
        self.file.write_all(&line)?;
        self.file.sync_data()?;
        self.bytes = bytes;
        self.apply(event, hash);
        Ok(self.seq)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn failed_report_survives_restart_without_creating_an_alert() -> Result<()> {
        use crate::{Check, TestReport};
        let t = tempfile::tempdir()?;
        let v = Vault::at(t.path())?;
        let mut j = Journal::load(&v)?;
        j.record(Change::Test, "legacy result", None, None)?;
        let report = TestReport {
            create: Check::Passed,
            arm: Check::Failed("Unavailable".into()),
            cleanup: Check::Passed,
            ..TestReport::default()
        };
        let id = j.record_test(report.clone())?;
        drop(j);
        let j = Journal::load(&v)?;
        assert_eq!(j.last_report, Some((id, report)));
        assert!(matches!(j.last_test, Some((_, false))));
        assert!(j.pending.is_empty());
        Ok(())
    }
    #[test]
    fn restart_and_tamper() -> Result<()> {
        let t = tempfile::tempdir()?;
        let v = Vault::at(t.path())?;
        let mut j = Journal::load(&v)?;
        assert!(Journal::load(&v).is_err());
        j.record(Change::Monitoring(false), "paused", None, None)?;
        drop(j);
        assert!(!Journal::load(&v)?.enabled);
        let path = v.path.join("history.jsonl");
        let old = std::fs::read_to_string(&path)?;
        std::fs::write(path, old.replace("paused", "forged"))?;
        assert!(Journal::load(&v).is_err());
        Ok(())
    }
    #[test]
    fn control_characters() {
        assert_eq!(clean("a\n\u{202e}b"), "a��b");
    }
    #[test]
    fn preserve_incomplete_history() -> Result<()> {
        let t = tempfile::tempdir()?;
        let v = Vault::at(t.path())?;
        let path = v.path.join("history.jsonl");
        drop(Journal::load(&v)?);
        for bad in ["[1,2", ""] {
            std::fs::write(&path, bad)?;
            assert!(Journal::load(&v).is_err());
            assert_eq!(std::fs::read_to_string(&path)?, bad);
        }
        Ok(())
    }
    #[test]
    fn pending_survives_churn_and_resolution_survives_replay() -> Result<()> {
        let t = tempfile::tempdir()?;
        let v = Vault::at(t.path())?;
        let mut j = Journal::load(&v)?;
        let id = j.record(Change::Alert, "open", None, None)?;
        let legacy = serde_json::to_string(&j.history[0])?;
        assert!(!legacy.contains("alert_id"));
        j.record(Change::Test, "passed", None, None)?;
        for _ in 0..RECENT {
            j.record(Change::Note, "setup", None, None)?;
        }
        let bytes = j.bytes;
        drop(j);
        let mut j = Journal::load(&v)?;
        let (events, hidden) = j.review_window(None);
        assert_eq!(events.back().map(|e| e.seq), Some(id));
        assert_eq!(hidden, 0);
        assert_eq!(j.bytes, bytes);
        assert!(matches!(j.last_test, Some((_, true))));
        j.record_linked(Change::Resolved(id), "reviewed", None, None, Some(id))?;
        j.record(Change::Issue, "Self-test failed · test", None, None)?;
        drop(j);
        let j = Journal::load(&v)?;
        assert!(j.alert(id).is_none());
        assert_eq!(j.history[1].original_alert(), Some(id));
        assert!(matches!(j.last_test, Some((_, false))));
        assert_eq!(j.review_window(None).0.len(), RECENT);
        Ok(())
    }
    #[test]
    fn only_a_new_history_enables_timed_quarantine_by_default() -> Result<()> {
        let t = tempfile::tempdir()?;
        let v = Vault::at(t.path())?;
        for _ in 0..2 {
            let j = Journal::load(&v)?;
            assert_eq!(j.response_mode, ResponseMode::TimedQuarantine);
            assert_eq!(j.history.len(), 1);
        }
        // An older history may contain no explicit preference at all.
        let path = v.path.join("history.jsonl");
        let raw = std::fs::read_to_string(&path)?;
        let (header, _) = raw.split_once('\n').context("Missing history header")?;
        std::fs::write(path, format!("{header}\n"))?;
        let mut j = Journal::load(&v)?;
        assert_eq!(j.response_mode, ResponseMode::Prompt);
        j.record(Change::Note, "Existing installation", None, None)?;
        drop(j);
        assert_eq!(Journal::load(&v)?.response_mode, ResponseMode::Prompt);
        Ok(())
    }
    #[test]
    fn reviewing_backlog_keeps_active_freeze_visible() -> Result<()> {
        let t = tempfile::tempdir()?;
        let v = Vault::at(t.path())?;
        let mut j = Journal::load(&v)?;
        for _ in 0..(RECENT + EXTRA_ALERTS + 2) {
            j.record(Change::Alert, "open", None, None)?;
        }
        let first = *j.pending.keys().next().context("Missing pending alert")?;
        let (events, hidden) = j.review_window(Some(first));
        assert_eq!(events.back().map(|e| e.seq), Some(first));
        assert_eq!(hidden, 1);
        j.record(Change::Resolved(first), "reviewed", None, None)?;
        j.record(Change::Resolved(first + 2), "reviewed", None, None)?;
        let (events, hidden) = j.review_window(None);
        assert_eq!(hidden, 2);
        assert!(events.iter().all(|e| e.seq > first + 2));
        // Once setup activity fills the recent window, reviewing a visible
        // alert must bring the next oldest queued alert into view.
        for _ in 0..RECENT {
            j.record(Change::Note, "setup", None, None)?;
        }
        let (events, hidden) = j.review_window(None);
        let oldest = events.back().context("No queued alert")?.seq;
        j.record(Change::Resolved(oldest), "reviewed", None, None)?;
        let (events, remaining) = j.review_window(None);
        assert_eq!(remaining + 1, hidden);
        assert_eq!(events.back().map(|e| e.seq), Some(oldest - 1));
        Ok(())
    }
    #[test]
    fn bounded_history_replays_older_settings() -> Result<()> {
        let t = tempfile::tempdir()?;
        let v = Vault::at(t.path())?;
        let mut j = Journal::load(&v)?;
        j.record(Change::Monitoring(false), "paused", None, None)?;
        for _ in 0..257 {
            j.record(Change::Note, "test", None, None)?;
        }
        drop(j);
        let j = Journal::load(&v)?;
        assert!(!j.enabled);
        assert_eq!(j.history.len(), 256);
        assert_eq!(j.history[0].seq, 259);
        assert_eq!(j.history[255].seq, 4);
        Ok(())
    }
}
