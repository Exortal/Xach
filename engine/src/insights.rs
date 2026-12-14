use crate::{Change, Event, Snapshot, Status, journal};

pub struct Health {
    pub armed: usize,
    pub eligible: usize,
    pub unknown_browsers: usize,
    pub history_percent: u64,
}

impl Health {
    pub fn limited(&self) -> bool {
        self.eligible == 0 || self.armed < self.eligible || self.unknown_browsers > 0
    }
}

pub struct Incident<'a> {
    pub alert: &'a Event,
    pub responses: Vec<&'a Event>,
    pub status: &'static str,
    pub guidance: &'static str,
}

impl Snapshot {
    pub fn health(&self) -> Health {
        Health {
            armed: self
                .slots
                .iter()
                .filter(|s| s.status == Status::Armed)
                .count(),
            eligible: self
                .slots
                .iter()
                .filter(|s| s.status != Status::Registered)
                .count(),
            unknown_browsers: self
                .browsers
                .iter()
                .filter(|b| b.installed.is_none())
                .count(),
            history_percent: self.journal_bytes.min(journal::MAX) * 100 / journal::MAX,
        }
    }

    pub fn incident(&self, id: u64) -> Option<Incident<'_>> {
        let alert = self
            .events
            .iter()
            .find(|e| e.seq == id && matches!(e.change, Change::Alert))?;
        let responses: Vec<_> = self
            .events
            .iter()
            .rev()
            .filter(|e| e.original_alert() == Some(id))
            .collect();
        let (status, guidance) = if responses
            .iter()
            .any(|e| matches!(e.change, Change::Resolved(_)))
        {
            (
                "Reviewed",
                "Check the recorded outcome below. Run a Windows Security scan if the activity was unexpected.",
            )
        } else if self.frozen == Some(id) && self.quarantine_at.is_some() {
            (
                "Awaiting automatic quarantine",
                "Check the app and its location. If you do nothing, Xach will try to stop the app, save an encrypted copy and remove the original.",
            )
        } else if self.frozen == Some(id) {
            (
                "Temporarily frozen",
                "The pause ends automatically. Check the program before deciding whether to keep or remove it.",
            )
        } else if self.can_review_holder(alert) {
            (
                "Awaiting review",
                "Check the program and its location. Only trust programs you recognize and expected to open this decoy.",
            )
        } else {
            (
                "Awaiting review",
                "There is no current holder to act on. If this was unexpected, run a Windows Security scan.",
            )
        };
        Some(Incident {
            alert,
            responses,
            status,
            guidance,
        })
    }
}

impl Incident<'_> {
    pub const LIMIT: &'static str = "Opening a decoy does not establish that real data was stolen.";

    /// Use only fixed descriptions and counts. Even error messages can include private paths.
    pub fn summary(&self) -> String {
        let holder = if self.alert.reader.is_some() {
            "Observed"
        } else {
            "Unknown"
        };
        let issues = self
            .responses
            .iter()
            .filter(|e| matches!(e.change, Change::Issue))
            .count();
        format!(
            "Xach · Decoy access · {}\nFile holder · {holder}\nRecent response records · {}\nResponse issues · {issues}\n{}",
            self.status,
            self.responses.len(),
            Self::LIMIT
        )
    }
}
