use aba_engine::{Action, Change, Command, Kind, Monitor, ResponseMode, Snapshot, Status};
use anyhow::{Context, Result, ensure};
use std::{
    fs::File,
    io::{BufRead, BufReader, Read, Write},
    process::{Command as Launch, Stdio},
    thread,
    time::{Duration, Instant},
};

fn until(m: &Monitor, ready: impl Fn(&Snapshot) -> bool) -> Result<Snapshot> {
    until_timeout(m, Duration::from_secs(10), ready)
}
fn until_timeout(
    m: &Monitor,
    timeout: Duration,
    ready: impl Fn(&Snapshot) -> bool,
) -> Result<Snapshot> {
    let start = Instant::now();
    let mut last = None;
    while start.elapsed() < timeout {
        if let Some(s) = m.poll() {
            ensure!(s.error.is_none(), "Worker failure {:?}", s.error);
            if ready(&s) {
                return Ok(s);
            }
            last = Some(s);
        }
        thread::sleep(Duration::from_millis(20));
    }
    anyhow::bail!("Timeout. Last view {last:?}")
}
#[test]
fn read_fixture() -> Result<()> {
    if let Some(path) = std::env::var_os("ABA_INTEGRATION_READ") {
        let mut f = File::open(path)?;
        f.read_exact(&mut [0; 1])?;
        let mut second = None;
        let mut input = [0; 1];
        while std::io::stdin().read(&mut input)? == 1 {
            if input == *b"2"
                && let Some(path) = std::env::var_os("XACH_TEST_SECOND")
            {
                let mut other = File::open(path)?;
                other.read_exact(&mut [0; 1])?;
                second = Some(other);
            }
            println!("fixture-alive");
        }
        drop(second);
        drop(f);
    }
    Ok(())
}
// Requires Windows 11 and an unsigned test binary in the user's profile.
#[test]
#[ignore = "exercises live process controls against an owned test child"]
fn owned_child_response() -> Result<()> {
    let t = tempfile::tempdir()?;
    let m = Monitor::start_at(t.path().into())?;
    let initial = until(&m, |s| {
        s.slots
            .iter()
            .any(|b| b.kind == Kind::Accounts && b.status == Status::Armed)
    })?;
    let file = initial
        .slots
        .iter()
        .find(|b| b.kind == Kind::Accounts)
        .and_then(|b| b.file.as_ref())
        .context("Missing decoy")?;
    let exe = std::env::current_exe()?;
    let mut child = Launch::new(&exe)
        .args(["--exact", "read_fixture", "--nocapture"])
        .env(
            "ABA_INTEGRATION_READ",
            std::path::Path::new(&initial.path).join(file),
        )
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()?;
    let output = child.stdout.take().context("No output")?;
    let (tx, rx) = std::sync::mpsc::channel();
    let listener = thread::spawn(move || {
        for line in BufReader::new(output).lines().map_while(Result::ok) {
            if line.contains("fixture-alive") && tx.send(()).is_err() {
                break;
            }
        }
    });
    let state = until(&m, |s| s.pending().any(|e| e.file.as_ref() == Some(file)))?;
    let event = state
        .pending()
        .find(|e| e.file.as_ref() == Some(file))
        .context("Missing alert")?;
    let id = event.seq;
    let r = event.reader.as_ref().context("Missing live holder")?;
    assert_eq!(r.pid, child.id());
    assert_eq!(r.parent, Some(std::process::id()));
    assert_eq!(std::path::Path::new(&r.path), exe);
    assert!(child.try_wait()?.is_none());
    assert_eq!(state.response_mode, ResponseMode::TimedQuarantine);
    assert_eq!(state.frozen, Some(id));
    assert!(state.quarantine_at.is_some());
    m.send(Command::Resume(id))?;
    until(&m, |s| s.frozen.is_none())?;
    let input = child.stdin.as_mut().context("No input")?;
    input.write_all(b"A")?;
    rx.recv_timeout(Duration::from_secs(3))?;
    m.send(Command::Respond(id, Action::Freeze))?;
    let manual = until(&m, |s| s.frozen == Some(id))?;
    assert!(manual.quarantine_at.is_none());
    input.write_all(b"B")?;
    assert_eq!(
        rx.recv_timeout(Duration::from_millis(300)),
        Err(std::sync::mpsc::RecvTimeoutError::Timeout)
    );
    // With no user decision the independent timer must release the child.
    rx.recv_timeout(Duration::from_secs(35))?;
    until(&m, |s| {
        s.frozen.is_none() && s.pending().any(|e| e.seq == id)
    })?;
    assert!(child.try_wait()?.is_none());
    m.send(Command::Respond(id, Action::Terminate))?;
    until(&m, |s| {
        s.events
            .iter()
            .any(|e| matches!(e.change,Change::Resolved(n) if n==id))
    })?;
    let start = Instant::now();
    while child.try_wait()?.is_none() {
        ensure!(
            start.elapsed() < Duration::from_secs(3),
            "Child did not exit"
        );
        thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(child.wait()?.code(), Some(1));
    listener
        .join()
        .map_err(|_| anyhow::anyhow!("Child output failed"))?;
    Ok(())
}
#[test]
#[ignore = "Windows 11 only, operates exclusively on disposable copies of this test binary"]
fn owned_child_auto_response() -> Result<()> {
    for (mode, action) in [
        (ResponseMode::Prompt, Action::Quarantine),
        (ResponseMode::Manual, Action::Delete),
        (ResponseMode::AutoQuarantine, Action::Quarantine),
        (ResponseMode::TimedQuarantine, Action::Quarantine),
    ] {
        let temp = tempfile::tempdir()?;
        let exe = temp.path().join("fixture.exe");
        std::fs::copy(std::env::current_exe()?, &exe)?;
        let monitor = Monitor::start_at(temp.path().into())?;
        monitor.send(Command::SetResponseMode(mode))?;
        let initial = until(&monitor, |s| {
            s.response_mode == mode
                && s.slots
                    .iter()
                    .any(|b| b.kind == Kind::Accounts && b.status == Status::Armed)
        })?;
        let name = initial
            .slots
            .iter()
            .find(|b| b.kind == Kind::Accounts)
            .and_then(|b| b.file.as_ref())
            .context("Missing decoy")?;
        let root = std::path::Path::new(&initial.path);
        let mut child = Launch::new(&exe)
            .args(["--exact", "read_fixture", "--nocapture"])
            .env("ABA_INTEGRATION_READ", root.join(name))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()?;
        let frozen = until(&monitor, |s| {
            s.events.iter().any(|e| matches!(e.change, Change::Alert))
        })?;
        let event = frozen
            .events
            .iter()
            .find(|e| matches!(e.change, Change::Alert))
            .context("Missing event")?;
        let id = event.seq;
        let reader = event.reader.as_ref().context("Missing reader")?;
        ensure!(
            reader.pid == child.id() && std::path::Path::new(&reader.path) == exe,
            "Unexpected reader"
        );
        let result = if mode == ResponseMode::AutoQuarantine {
            // The decoy has already rearmed and cleared the live observation.
            assert!(!frozen.verified_images.contains(&id));
            assert!(
                frozen
                    .events
                    .iter()
                    .any(|e| e.detail.starts_with("Automatic request · Quarantine"))
            );
            assert!(
                frozen
                    .events
                    .iter()
                    .any(|e| e.detail.starts_with("Automatically frozen"))
            );
            frozen.clone()
        } else {
            ensure!(frozen.verified_images.contains(&id), "Image not verified");
            assert_eq!(frozen.frozen, Some(id));
            assert!(exe.try_exists()?);
            let timeout = if mode == ResponseMode::TimedQuarantine {
                let deadline = frozen.quarantine_at.context("Timer missing")?;
                assert!(
                    deadline.saturating_duration_since(Instant::now()) > Duration::from_secs(115)
                );
                // A resumed fixture would acknowledge this input before exiting.
                child
                    .stdin
                    .as_mut()
                    .context("Missing input")?
                    .write_all(b"A")?;
                Duration::from_secs(140)
            } else {
                assert!(frozen.quarantine_at.is_none());
                monitor.send(Command::Respond(id, action))?;
                Duration::from_secs(10)
            };
            until_timeout(&monitor, timeout, |s| {
                s.events.iter().any(|e| {
                    matches!(e.change,Change::Resolved(n) if n == id)
                        || e.detail.starts_with("Action incomplete")
                })
            })?
        };
        let latest = result
            .events
            .iter()
            .find(|e| matches!(e.change,Change::Resolved(n) if n == id))
            .with_context(|| format!("Response failed: {:?}", result.events.front()))?;
        assert_eq!(latest.reader, event.reader);
        assert_eq!(latest.file, event.file);
        assert!(latest.time >= event.time);
        assert!(result.frozen.is_none());
        assert_eq!(child.wait()?.code(), Some(1));
        if let Some(deadline) = frozen.quarantine_at {
            assert!(Instant::now() >= deadline);
            let mut output = String::new();
            child
                .stdout
                .take()
                .context("Missing output")?
                .read_to_string(&mut output)?;
            assert!(
                !output.contains("fixture-alive"),
                "Child resumed before quarantine"
            );
        }
        assert!(!exe.try_exists()?);
        assert_eq!(
            root.join(format!("quarantine-{id}.bin")).try_exists()?,
            action == Action::Quarantine
        );
    }
    Ok(())
}

#[test]
fn real_reader_and_restart() -> Result<()> {
    let t = tempfile::tempdir()?;
    let m = Monitor::start_at(t.path().into())?;
    let initial = until(&m, |s| {
        s.slots
            .iter()
            .any(|b| b.kind == Kind::Accounts && b.status == Status::Armed)
    })?;
    let file = initial
        .slots
        .iter()
        .find(|b| b.kind == Kind::Accounts)
        .and_then(|b| b.file.as_ref())
        .context("Missing decoy")?;
    let path = std::path::Path::new(&initial.path).join(file);
    let other = initial
        .slots
        .iter()
        .find(|b| b.kind == Kind::Session && b.status == Status::Armed)
        .and_then(|b| b.file.as_ref())
        .context("Missing second decoy")?;
    let mut child = Launch::new(std::env::current_exe()?)
        .args(["--exact", "read_fixture"])
        .env("ABA_INTEGRATION_READ", &path)
        .env(
            "XACH_TEST_SECOND",
            std::path::Path::new(&initial.path).join(other),
        )
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .spawn()?;
    let alert = until(&m, |s| s.pending().any(|e| e.file.as_ref() == Some(file)))?;
    let event = alert
        .pending()
        .find(|e| e.file.as_ref() == Some(file))
        .context("Missing alert")?;
    let id = event.seq;
    let reader = event.reader.as_ref().context("No live reader")?;
    assert_eq!(reader.pid, child.id());
    assert_eq!(reader.parent, Some(std::process::id()));
    m.send(Command::Respond(id, Action::Trust))?;
    let trusted = until(&m, |s| s.trusted == 1)?;
    let reviewed = trusted.incident(id).context("Missing incident")?;
    assert_eq!(reviewed.status, "Reviewed");
    assert!(
        reviewed
            .responses
            .iter()
            .any(|e| e.alert_id == Some(id) && matches!(e.change, Change::Resolved(_)))
    );
    child.stdin.as_mut().context("No input")?.write_all(b"2")?;
    let second = until(&m, |s| {
        s.pending().any(|e| {
            e.file.as_ref() == Some(other) && e.reader.as_ref().is_some_and(|r| r.pid == child.id())
        })
    })?;
    let second_id = second.pending().next().context("Missing second alert")?.seq;
    m.send(Command::Respond(second_id, Action::AllowOnce))?;
    until(&m, |s| s.pending().next().is_none())?;
    child.stdin.take();
    assert!(child.wait()?.success());
    until(&m, |s| {
        s.slots
            .iter()
            .any(|b| b.kind == Kind::Accounts && b.status == Status::Armed)
    })?;
    for _ in 0..30 {
        let _ = std::fs::read(&path)?;
    }
    until(&m, |s| s.pending().next().is_some())?;
    m.send(Command::Monitor(false))?;
    until(&m, |s| {
        !s.enabled && s.slots.iter().all(|b| b.status != Status::Armed)
    })?;
    drop(m);
    let m = Monitor::start_at(t.path().into())?;
    let saved = until(&m, |s| !s.enabled)?;
    assert_eq!(saved.trusted, 0);
    assert!(
        saved
            .events
            .iter()
            .any(|e| matches!(e.change,Change::Resolved(n) if n==id))
    );
    m.send(Command::Test)?;
    let tested = until(&m, |s| {
        s.events.iter().any(|e| matches!(e.change, Change::Test))
    })?;
    assert!(tested.last_report.as_ref().is_some_and(|(_, r)| r.passed()));
    assert!(!tested.enabled);
    drop(m);
    let m = Monitor::start_at(t.path().into())?;
    let restarted = until(&m, |s| s.last_report.is_some())?;
    assert_eq!(restarted.last_report, tested.last_report);
    Ok(())
}
