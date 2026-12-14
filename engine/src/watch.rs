use crate::{
    decoy::{Bait, Kind},
    security::{ok, own},
    vault::{self, Mode, Vault},
};
use anyhow::{Context, Result, ensure};
use std::{
    fs::File,
    io,
    os::windows::io::{AsRawHandle, OwnedHandle},
    ptr::{null, null_mut},
    thread,
};
use windows_sys::{
    Wdk::Storage::FileSystem::{FileProcessIdsUsingFileInformation, NtQueryInformationFile},
    Win32::{
        Foundation::*,
        System::{IO::*, Ioctl::*, Threading::*},
    },
};

// Only issue this call on synchronous handles. The output starts with a ULONG
// followed by pointer-aligned ULONG_PTR entries on both supported word sizes.
pub fn holders(file: &File) -> Result<Vec<u32>> {
    let mut data = [0usize; 257];
    let mut ios = IO_STATUS_BLOCK::default();
    // SAFETY: file uses synchronous I/O, both outputs live until return.
    let status = unsafe {
        NtQueryInformationFile(
            file.as_raw_handle(),
            &mut ios,
            data.as_mut_ptr().cast(),
            size_of_val(&data) as u32,
            FileProcessIdsUsingFileInformation,
        )
    };
    let n = data[0] as u32 as usize;
    ensure!(
        status == 0 && n < data.len() && ios.Information >= n * size_of::<usize>() + 4,
        "Cannot establish open handles"
    );
    Ok(data[1..1 + n]
        .iter()
        .filter_map(|&p| u32::try_from(p).ok())
        .filter(|&p| p != std::process::id())
        .collect())
}

struct Buffers {
    ov: OVERLAPPED,
    input: REQUEST_OPLOCK_INPUT_BUFFER,
    output: REQUEST_OPLOCK_OUTPUT_BUFFER,
}
pub struct Guard {
    file: File,
    event: OwnedHandle,
    // Stable heap addresses. Access only via raw pointers until I/O completes.
    buffers: Box<std::cell::UnsafeCell<Buffers>>,
}
impl Guard {
    pub fn arm(v: &Vault, b: &Bait) -> Result<Self> {
        let pin = b.verified(v, Mode::Read)?;
        let file = v.open(&b.name(), Mode::Watch)?;
        ensure!(vault::id(&file)? == b.id, "Changed during arming");
        drop(pin);
        // SAFETY: manual reset event, unnamed, no external security attributes.
        let event = unsafe { own(CreateEventW(null(), 1, 0, null())) }?;
        let buffers = Box::new(std::cell::UnsafeCell::new(Buffers {
            ov: OVERLAPPED {
                hEvent: event.as_raw_handle(),
                ..Default::default()
            },
            input: REQUEST_OPLOCK_INPUT_BUFFER {
                StructureVersion: REQUEST_OPLOCK_CURRENT_VERSION as u16,
                StructureLength: size_of::<REQUEST_OPLOCK_INPUT_BUFFER>() as u16,
                RequestedOplockLevel: OPLOCK_LEVEL_CACHE_READ
                    | OPLOCK_LEVEL_CACHE_WRITE
                    | OPLOCK_LEVEL_CACHE_HANDLE,
                Flags: REQUEST_OPLOCK_INPUT_FLAG_REQUEST,
            },
            output: Default::default(),
        }));
        let p = buffers.get();
        // SAFETY: the owned overlapped file, event, and fixed buffer addresses
        // live until Drop cancels and drains the only outstanding request.
        let immediate = unsafe {
            DeviceIoControl(
                file.as_raw_handle(),
                FSCTL_REQUEST_OPLOCK,
                (&raw const (*p).input).cast(),
                size_of::<REQUEST_OPLOCK_INPUT_BUFFER>() as u32,
                (&raw mut (*p).output).cast(),
                size_of::<REQUEST_OPLOCK_OUTPUT_BUFFER>() as u32,
                null_mut(),
                &raw mut (*p).ov,
            )
        };
        if immediate != 0 {
            anyhow::bail!("Oplock not held")
        }
        let e = io::Error::last_os_error();
        if e.raw_os_error() != Some(ERROR_IO_PENDING as i32) {
            return Err(e.into());
        }
        Ok(Self {
            file,
            event,
            buffers,
        })
    }
    pub fn wait(&self, ms: u32) -> Result<bool> {
        // SAFETY: event remains live while self is borrowed.
        match unsafe { WaitForSingleObject(self.event.as_raw_handle(), ms) } {
            WAIT_TIMEOUT => Ok(false),
            WAIT_OBJECT_0 => {
                let mut count = 0;
                // SAFETY: the event corresponds only to this request.
                ok(unsafe {
                    GetOverlappedResult(
                        self.file.as_raw_handle(),
                        &raw const (*self.buffers.get()).ov,
                        &mut count,
                        1,
                    )
                })?;
                Ok(true)
            }
            _ => Err(io::Error::last_os_error().into()),
        }
    }
}
impl Drop for Guard {
    fn drop(&mut self) {
        // SAFETY: cancel may race completion. Always wait for final success
        // or failure before closing handles and freeing kernel-visible memory.
        unsafe {
            let ov = &raw const (*self.buffers.get()).ov;
            CancelIoEx(self.file.as_raw_handle(), ov);
            let mut count = 0;
            GetOverlappedResult(self.file.as_raw_handle(), ov, &mut count, 1);
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Check {
    #[default]
    Skipped,
    Passed,
    Failed(String),
}

impl Check {
    fn record<T>(&mut self, result: Result<T>) -> Option<T> {
        match result {
            Ok(value) => {
                *self = Self::Passed;
                Some(value)
            }
            Err(e) => {
                *self = Self::Failed(crate::clean(&format!("{e:#}")));
                None
            }
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct TestReport {
    pub create: Check,
    pub arm: Check,
    pub read: Check,
    pub detect: Check,
    pub cleanup: Check,
}

impl TestReport {
    pub fn checks(&self) -> [(&'static str, &Check); 5] {
        [
            ("Create a temporary decoy", &self.create),
            ("Start watching the decoy", &self.arm),
            ("Open and read the file locally", &self.read),
            ("Detect the file opening in Windows", &self.detect),
            ("Remove the temporary decoy", &self.cleanup),
        ]
    }

    pub fn passed(&self) -> bool {
        self.checks().iter().all(|(_, c)| **c == Check::Passed)
    }
}

pub fn probe(v: &Vault) -> TestReport {
    let mut report = TestReport::default();
    let Some(bait) = report.create.record(Bait::create(v, Kind::Test)) else {
        return report;
    };
    if let Some(guard) = report.arm.record(Guard::arm(v, &bait)) {
        check_read(v, &bait, guard, &mut report);
    }
    report.cleanup.record(bait.retire(v));
    report
}

fn check_read(v: &Vault, bait: &Bait, guard: Guard, report: &mut TestReport) {
    let start = || -> Result<thread::JoinHandle<Result<()>>> {
        let root = v.path.parent().context("Missing base")?.to_owned();
        let copy = bait.clone();
        let handle =
            thread::Builder::new()
                .name("local-read".into())
                .spawn(move || -> Result<()> {
                    let other = Vault::at(&root)?;
                    copy.verified(&other, Mode::Read)?;
                    Ok(())
                })?;
        Ok(handle)
    };
    let handle = match start() {
        Ok(handle) => handle,
        Err(e) => {
            report.read.record::<()>(Err(e));
            return;
        }
    };
    let triggered = guard.wait(3000);
    // Release the Windows lock before waiting for the reader to finish.
    drop(guard);
    report.read.record(
        handle
            .join()
            .unwrap_or_else(|_| Err(anyhow::anyhow!("Reader interrupted"))),
    );
    report.detect.record(triggered.and_then(|seen| {
        ensure!(
            seen,
            "Windows did not signal a file opening within 3 seconds"
        );
        Ok(())
    }));
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn real_read_and_cancel() -> Result<()> {
        let t = tempfile::tempdir()?;
        let v = Vault::at(t.path())?;
        let report = probe(&v);
        assert!(report.passed(), "{report:?}");
        let b = Bait::create(&v, Kind::Accounts)?;
        for _ in 0..10 {
            let g = Guard::arm(&v, &b)?;
            assert!(!g.wait(0)?);
            drop(g);
        }
        assert!(holders(&b.verified(&v, Mode::Read)?)?.is_empty());
        b.retire(&v)
    }
}
