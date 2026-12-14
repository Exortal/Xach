#![deny(unsafe_op_in_unsafe_fn)]
mod browser;
mod decoy;
mod insights;
mod journal;
mod process;
mod runtime;
mod security;
pub mod settings;
mod vault;
mod watch;
pub use browser::{Artifact, Browser, BrowserStatus};
pub use decoy::Kind;
pub use insights::{Health, Incident};
pub use journal::{Change, Event, ResponseMode, clean};
pub use process::Reader;
pub use runtime::{Action, Command, Monitor, Slot, Snapshot, Status};
pub use watch::{Check, TestReport};

/// Exercise the actual Windows guard without loading the journal or changing settings.
pub fn self_test() -> anyhow::Result<()> {
    let dirs = directories::BaseDirs::new()
        .ok_or_else(|| anyhow::anyhow!("Local application data unavailable"))?;
    let v = vault::Vault::at(dirs.data_local_dir())?;
    let report = watch::probe(&v);
    anyhow::ensure!(report.passed(), "Self-test failed · {report:?}");
    Ok(())
}
