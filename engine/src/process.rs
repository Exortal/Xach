use crate::{
    journal::clean,
    security::{current_user, ok, own, user},
    vault::{self, ImageTarget, Mode, Vault},
    watch::holders,
};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::{
    fs::File,
    io::{Read, Write},
    os::windows::fs::MetadataExt,
    os::windows::io::{AsRawHandle, OwnedHandle},
    ptr::null_mut,
    sync::Weak,
};
use windows_sys::{
    Wdk::System::Threading::{NtQueryInformationProcess, ProcessBasicInformation},
    Win32::{
        Foundation::*,
        Security::{
            Cryptography::{CERT_NAME_ATTR_TYPE, CertGetNameStringW, szOID_ORGANIZATION_NAME},
            WinTrust::*,
        },
        System::{LibraryLoader::*, RemoteDesktop::ProcessIdToSessionId, Threading::*},
        UI::WindowsAndMessaging::*,
    },
};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Reader {
    pub pid: u32,
    pub parent: Option<u32>,
    pub path: String,
    pub signature: String,
    pub started: u64,
}

impl Reader {
    pub fn control_candidate(&self) -> bool {
        self.pid > 4
            && self.pid != std::process::id()
            && eligible(&self.path)
            && self.signature == "No embedded signature"
    }
}
fn open(pid: u32, rights: u32) -> Result<OwnedHandle> {
    // SAFETY: PID is a scalar. A successful, non-inheritable handle transfers to own.
    Ok(unsafe {
        own(OpenProcess(
            PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE | rights,
            0,
            pid,
        ))
    }?)
}
fn creation(handle: &OwnedHandle) -> Result<u64> {
    let mut times = [FILETIME::default(); 4];
    // SAFETY: all four outputs are distinct and valid until return.
    ok(unsafe {
        GetProcessTimes(
            handle.as_raw_handle(),
            &mut times[0],
            &mut times[1],
            &mut times[2],
            &mut times[3],
        )
    })?;
    Ok((u64::from(times[0].dwHighDateTime) << 32) | u64::from(times[0].dwLowDateTime))
}
fn image(handle: &OwnedHandle) -> Result<String> {
    let mut buf = vec![0u16; 32768];
    let mut len = buf.len() as u32;
    // SAFETY: len counts writable WCHARs. Success returns the initialized length.
    ok(unsafe {
        QueryFullProcessImageNameW(handle.as_raw_handle(), 0, buf.as_mut_ptr(), &mut len)
    })?;
    Ok(String::from_utf16(&buf[..len as usize])?)
}
fn signature(path: &str) -> String {
    if !path.to_ascii_lowercase().ends_with(".exe") || path.as_bytes().get(1..3) != Some(b":\\") {
        return "Unavailable".into();
    }
    let Some(name) = path.rsplit('\\').next() else {
        return "Unavailable".into();
    };
    let Ok(image) = crate::vault::application(std::path::Path::new(path), name) else {
        return "Unavailable".into();
    };
    match verify_image(path, &image) {
        Ok(Some(org)) => format!("Verified on disk · {}", clean(&org)),
        Ok(None) => "Verified on disk".into(),
        Err(TRUST_E_NOSIGNATURE) => "No embedded signature".into(),
        Err(e) => format!("Unverified (0x{e:08X})"),
    }
}
pub(crate) fn verify_image(path: &str, image: &File) -> Result<Option<String>, i32> {
    let wide: Vec<_> = path.encode_utf16().chain([0]).collect();
    let mut file = WINTRUST_FILE_INFO {
        cbStruct: size_of::<WINTRUST_FILE_INFO>() as u32,
        pcwszFilePath: wide.as_ptr(),
        hFile: image.as_raw_handle(),
        ..Default::default()
    };
    let mut data = WINTRUST_DATA {
        cbStruct: size_of::<WINTRUST_DATA>() as u32,
        dwUIChoice: WTD_UI_NONE,
        dwUnionChoice: WTD_CHOICE_FILE,
        Anonymous: WINTRUST_DATA_0 { pFile: &mut file },
        dwStateAction: WTD_STATEACTION_VERIFY,
        dwProvFlags: WTD_CACHE_ONLY_URL_RETRIEVAL | WTD_DISABLE_MD2_MD4,
        ..Default::default()
    };
    let mut policy = WINTRUST_ACTION_GENERIC_VERIFY_V2;
    // SAFETY: union tag matches the live file struct. All inputs live through
    // synchronous verification and state closure. UI is disabled.
    let status =
        unsafe { WinVerifyTrust(INVALID_HANDLE_VALUE, &mut policy, (&raw mut data).cast()) };
    let result = if status == 0 {
        // SAFETY: successful verification owns the state until CLOSE below.
        Ok(unsafe { signer_organization(&data) })
    } else {
        Err(status)
    };
    data.dwStateAction = WTD_STATEACTION_CLOSE;
    // SAFETY: same policy and data as VERIFY. Release even on failed verification.
    unsafe { WinVerifyTrust(INVALID_HANDLE_VALUE, &mut policy, (&raw mut data).cast()) };
    result
}
/// # Safety
/// The caller must retain a successful WinTrust verification until return.
unsafe fn signer_organization(data: &WINTRUST_DATA) -> Option<String> {
    if data.hWVTStateData.is_null() {
        return None;
    }
    let mut name = [0u16; 512];
    // SAFETY: every provider pointer is checked and borrowed from the live
    // verification state. Index zero selects the primary signer's leaf.
    // The OID is static and the buffer length is in UTF-16 code units.
    let len = unsafe {
        let provider = WTHelperProvDataFromStateData(data.hWVTStateData);
        if provider.is_null() {
            return None;
        }
        let signer = WTHelperGetProvSignerFromChain(provider, 0, 0, 0);
        if signer.is_null() {
            return None;
        }
        let leaf = WTHelperGetProvCertFromChain(signer, 0).as_ref()?;
        if leaf.pCert.is_null() {
            return None;
        }
        CertGetNameStringW(
            leaf.pCert,
            CERT_NAME_ATTR_TYPE,
            0,
            szOID_ORGANIZATION_NAME.cast(),
            name.as_mut_ptr(),
            name.len() as u32,
        )
    } as usize;
    if len <= 1 || len >= name.len() {
        return None;
    }
    String::from_utf16(&name[..len - 1]).ok()
}
fn inspect(pid: u32) -> Result<Reader> {
    let handle = open(pid, 0)?;
    let mut info = PROCESS_BASIC_INFORMATION::default();
    // SAFETY: class, buffer and byte count match. No returned pointers are followed.
    let status = unsafe {
        NtQueryInformationProcess(
            handle.as_raw_handle(),
            ProcessBasicInformation,
            (&raw mut info).cast(),
            size_of_val(&info) as u32,
            null_mut(),
        )
    };
    let parent = if status == 0 {
        u32::try_from(info.InheritedFromUniqueProcessId).ok()
    } else {
        None
    };
    let path = image(&handle)?;
    Ok(Reader {
        pid,
        parent,
        started: creation(&handle)?,
        signature: signature(&path),
        path: clean(&path),
    })
}
pub fn observe(file: &File) -> Result<Reader> {
    let pids = holders(file)?;
    let [pid] = pids.as_slice() else {
        anyhow::bail!("No single holder observed")
    };
    inspect(*pid)
}
fn session(pid: u32) -> Result<u32> {
    let mut out = 0;
    // SAFETY: the API writes one DWORD.
    ok(unsafe { ProcessIdToSessionId(pid, &mut out) })?;
    Ok(out)
}
unsafe extern "system" fn check_window(window: HWND, param: LPARAM) -> i32 {
    let mut owner = 0;
    // SAFETY: EnumWindows passes a borrowed window. param is a PID by value.
    if unsafe { GetWindowThreadProcessId(window, &mut owner) } == 0 || owner == param as u32 {
        0
    } else {
        1
    }
}
fn eligible(path: &str) -> bool {
    let path = path.to_ascii_lowercase();
    path.ends_with(".exe")
        && directories::BaseDirs::new().is_some_and(|dirs| {
            std::path::Path::new(&path)
                .starts_with(dirs.home_dir().to_string_lossy().to_ascii_lowercase())
        })
        && !path.contains('�')
        && ![
            "\\windows\\",
            "\\program files",
            "firefox",
            "chrome",
            "brave",
            "msedge",
            "opera",
            "vivaldi",
            "browser",
            "waterfox",
            "tor.exe",
            "chromium",
            "librewolf",
            "zen.exe",
            "webview",
            "explorer.exe",
            "aba-watch",
            "xach.exe",
        ]
        .iter()
        .any(|s| path.contains(s))
}
fn validate(file: &File, reader: &Reader, rights: u32) -> Result<OwnedHandle> {
    let pid = reader.pid;
    ensure!(pid > 4 && pid != std::process::id(), "Protected process");
    let h = open(pid, rights)?;
    ensure!(
        creation(&h)? == reader.started && image(&h)? == reader.path,
        "Process identity changed"
    );
    ensure!(
        user(h.as_raw_handle())? == current_user()?
            && session(pid)? == session(std::process::id())?,
        "Other account or session"
    );
    if rights != 0 {
        ensure!(
            !crate::browser::default_handler().is_some_and(|p| p
                .as_os_str()
                .eq_ignore_ascii_case(std::ffi::OsStr::new(&reader.path))),
            "Default browser protected"
        );
        ensure!(
            reader.control_candidate() && signature(&reader.path) == reader.signature,
            "Protected application or unverified identity"
        );
        let mut critical = 1;
        // SAFETY: process remains open. The output is a writable BOOL.
        ok(unsafe { IsProcessCritical(h.as_raw_handle(), &mut critical) })?;
        ensure!(critical == 0, "Critical process");
        ensure!(
            // SAFETY: callback receives PID by value. Fail closed on enumeration failure.
            unsafe { EnumWindows(Some(check_window), pid as isize) } != 0,
            "Window owner or desktop unavailable"
        );
    }
    ensure!(
        // SAFETY: process is opened with SYNCHRONIZE, timeout is nonblocking.
        unsafe { WaitForSingleObject(h.as_raw_handle(), 0) } == WAIT_TIMEOUT
            && holders(file)? == [pid],
        "Sole holder no longer present"
    );
    Ok(h)
}
pub fn check(file: &File, r: &Reader) -> Result<()> {
    validate(file, r, 0).map(drop)
}
pub fn terminate(file: &File, r: &Reader, suspension: Option<&Weak<OwnedHandle>>) -> Result<()> {
    let h = validate(file, r, PROCESS_TERMINATE)?;
    // Revalidation can take longer than the independent release timer.
    // Pin the live freeze across the stop, or refuse if it already expired.
    let _pin = suspension
        .map(|state| state.upgrade().context("Freeze ended during verification"))
        .transpose()?;
    // SAFETY: revalidated, pinned process handle. No PID lookup after validation.
    ok(unsafe { TerminateProcess(h.as_raw_handle(), 1) })?;
    // SAFETY: the synchronized handle remains open until the wait returns.
    let wait_result = unsafe { WaitForSingleObject(h.as_raw_handle(), 3000) };
    ensure!(
        wait_result == WAIT_OBJECT_0,
        "Termination requested, exit unconfirmed"
    );
    Ok(())
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct ImageId(u32, u64, u64, blake3::Hash);

fn identify(file: &File, started: u64) -> Result<(ImageId, Vec<u8>)> {
    let meta = file.metadata()?;
    ensure!(
        meta.creation_time() <= started && meta.last_write_time() <= started,
        "Executable changed since launch"
    );
    ensure!(
        (2..=32 * 1024 * 1024).contains(&meta.len()),
        "File response requires an executable up to 32 MiB"
    );
    let mut bytes = Vec::new();
    file.take(meta.len()).read_to_end(&mut bytes)?;
    ensure!(
        bytes.len() as u64 == meta.len() && bytes.starts_with(b"MZ"),
        "Executable unavailable"
    );
    Ok((
        ImageId(
            vault::info(file)?.dwVolumeSerialNumber,
            vault::id(file)?,
            meta.creation_time(),
            blake3::hash(&bytes),
        ),
        bytes,
    ))
}

pub(crate) fn fingerprint(r: &Reader) -> Result<ImageId> {
    ensure!(r.control_candidate(), "Protected application");
    let target = ImageTarget::open(r.path.as_ref(), false)?;
    Ok(identify(&target.file, r.started)?.0)
}

fn finish_file(
    path: &str,
    started: u64,
    expected: ImageId,
    backup: Option<(&Vault, u64)>,
) -> Result<()> {
    let target = ImageTarget::open(path.as_ref(), true)?;
    let (actual, mut bytes) = identify(&target.file, started)?;
    ensure!(actual == expected, "Executable replaced or modified");
    if let Some((vault, id)) = backup {
        let data = crate::security::protect(&mut bytes, true)?;
        let mut output = vault.open(&format!("quarantine-{id}.bin"), Mode::New)?;
        output.write_all(&data)?;
        output.sync_all()?;
    }
    vault::remove(target.file)
}

pub(crate) fn remediate(
    file: &File,
    r: &Reader,
    expected: ImageId,
    backup: Option<(&Vault, u64)>,
    suspension: Option<&Weak<OwnedHandle>>,
) -> Result<()> {
    let target = ImageTarget::open(r.path.as_ref(), false)?;
    ensure!(
        identify(&target.file, r.started)?.0 == expected,
        "Executable changed since alert"
    );
    terminate(file, r, suspension)?;
    // Windows requires the loaded image to exit before an exclusive DELETE
    // open. Hold the parent handles and verify identity again across that gap.
    drop(target.file);
    finish_file(&r.path, r.started, expected, backup)
        .context("Process terminated, file removal incomplete")
}

// Windows 11 state-change objects undo suspension on final handle close,
// including abnormal process exit. No fallback to an unowned suspend count.
pub fn freeze(file: &File, r: &Reader) -> Result<OwnedHandle> {
    type Create =
        unsafe extern "system" fn(*mut HANDLE, u32, *const std::ffi::c_void, HANDLE, u64) -> i32;
    type Change =
        unsafe extern "system" fn(HANDLE, HANDLE, u32, *mut std::ffi::c_void, usize, u64) -> i32;
    let h = validate(file, r, PROCESS_SUSPEND_RESUME | PROCESS_SET_INFORMATION)?;
    // SAFETY: ntdll is loaded for the process lifetime. Both optional exports
    // are checked for null and cast only to their respective NT system ABIs.
    let (create, change) = unsafe {
        let module = GetModuleHandleW(windows_sys::core::w!("ntdll.dll"));
        ensure!(!module.is_null(), "State changes unavailable");
        let a = GetProcAddress(module, c"NtCreateProcessStateChange".as_ptr().cast())
            .context("Freeze requires Windows 11")?;
        let b = GetProcAddress(module, c"NtChangeProcessState".as_ptr().cast())
            .context("Freeze requires Windows 11")?;
        (
            std::mem::transmute::<unsafe extern "system" fn() -> isize, Create>(a),
            std::mem::transmute::<unsafe extern "system" fn() -> isize, Change>(b),
        )
    };
    let mut state = null_mut();
    // SAFETY: unnamed non-inheritable object, valid process, zero reserved fields.
    let status = unsafe {
        create(
            &mut state,
            1, // PROCESS_STATE_CHANGE_STATE
            std::ptr::null(),
            h.as_raw_handle(),
            0,
        )
    };
    ensure!(status == 0, "State object refused (0x{status:08X})");
    // SAFETY: successful creation transferred a new handle, owned only here.
    let lease = unsafe { own(state) }?;
    // SAFETY: both handles stay live. State 0 is suspend and has no payload.
    let status = unsafe {
        change(
            lease.as_raw_handle(),
            h.as_raw_handle(),
            0,
            null_mut(),
            0,
            0,
        )
    };
    ensure!(status == 0, "Suspension refused (0x{status:08X})");
    Ok(lease)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn file_response_rejects_changes_and_links_and_seals_backup() -> Result<()> {
        let t = tempfile::tempdir_in(
            directories::BaseDirs::new()
                .context("No profile")?
                .home_dir(),
        )?;
        let vault = Vault::at(t.path())?;
        let path = t.path().join("fixture.exe");
        let name = path.to_str().context("Invalid path")?;
        std::fs::write(&path, b"MZ original")?;
        let original = identify(&File::open(&path)?, u64::MAX)?.0;
        std::fs::write(&path, b"MZ modified")?;
        assert!(finish_file(name, u64::MAX, original, None).is_err());
        assert_eq!(std::fs::read(&path)?, b"MZ modified");
        let current = identify(&File::open(&path)?, u64::MAX)?.0;
        let link = t.path().join("second.exe");
        std::fs::hard_link(&path, &link)?;
        assert!(finish_file(name, u64::MAX, current, None).is_err());
        assert!(path.try_exists()?);
        std::fs::remove_file(link)?;
        finish_file(name, u64::MAX, current, Some((&vault, 42)))?;
        assert!(!path.try_exists()?);
        let mut sealed = Vec::new();
        vault
            .open("quarantine-42.bin", Mode::Read)?
            .read_to_end(&mut sealed)?;
        assert_eq!(
            crate::security::protect(&mut sealed, false)?,
            b"MZ modified"
        );
        Ok(())
    }

    #[test]
    fn identity_and_protected_images() -> Result<()> {
        let r = inspect(std::process::id())?;
        assert!(r.started > 0 && r.parent.is_some() && !r.path.is_empty());
        for path in [
            r"C:\Users\a\Chrome.exe",
            r"C:\Windows\System32\svchost.exe",
            r"C:\Users\a\Brave\Application\x.exe",
            r"C:\Users\a\msedge.exe",
        ] {
            assert!(!eligible(path))
        }
        Ok(())
    }
}
