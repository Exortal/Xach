use anyhow::{Result, ensure};
use std::{
    ffi::c_void,
    io,
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
    ptr::{null, null_mut},
};
use windows_sys::Win32::{
    Foundation::*,
    Security::{Authorization::*, Cryptography::*, *},
    System::Threading::*,
};

pub(crate) fn ok(value: i32) -> io::Result<()> {
    if value == 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}
/// # Safety
/// Transfer exclusive ownership of a fresh CloseHandle handle, or an error sentinel.
pub(crate) unsafe fn own(h: HANDLE) -> io::Result<OwnedHandle> {
    if h.is_null() || h == INVALID_HANDLE_VALUE {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: callers transfer a freshly returned, non-pseudo CloseHandle handle.
    Ok(unsafe { OwnedHandle::from_raw_handle(h) })
}

struct Local(*mut c_void);
impl Drop for Local {
    fn drop(&mut self) {
        // SAFETY: this module stores only owned LocalAlloc outputs here.
        unsafe {
            LocalFree(self.0);
        }
    }
}

pub(crate) fn user(process: HANDLE) -> Result<String> {
    let mut token = null_mut();
    // SAFETY: process is borrowed for the call, output points to a HANDLE.
    ok(unsafe { OpenProcessToken(process, TOKEN_QUERY, &mut token) })?;
    // SAFETY: OpenProcessToken transferred a new handle on success.
    let token = unsafe { own(token) }?;
    let mut buffer = [0usize; 128];
    let mut len = 0;
    // SAFETY: usize array is aligned for TOKEN_USER and large enough for a SID.
    ok(unsafe {
        GetTokenInformation(
            token.as_raw_handle(),
            TokenUser,
            buffer.as_mut_ptr().cast(),
            size_of_val(&buffer) as u32,
            &mut len,
        )
    })?;
    let mut sid = null_mut();
    // SAFETY: successful TokenUser fills the SID in the still-live buffer.
    ok(unsafe {
        ConvertSidToStringSidW((*buffer.as_ptr().cast::<TOKEN_USER>()).User.Sid, &mut sid)
    })?;
    let _allocation = Local(sid.cast());
    // SAFETY: ConvertSidToStringSidW returns a terminated UTF16 string.
    let text = unsafe { windows_text(sid) };
    Ok(text)
}
unsafe fn windows_text(p: *const u16) -> String {
    let mut n = 0;
    // SAFETY: callers supply a live, null-terminated Windows string.
    unsafe {
        while *p.add(n) != 0 {
            n += 1
        }
        String::from_utf16_lossy(std::slice::from_raw_parts(p, n))
    }
}
pub(crate) fn current_user() -> Result<String> {
    // SAFETY: pseudo handle stays valid for this process and is never closed.
    user(unsafe { GetCurrentProcess() })
}
fn descriptor(sid: &str) -> Result<Local> {
    // Windows may otherwise choose the Administrators group as the owner.
    // Always create private objects with the same user SID we verify on open.
    let text: Vec<_> = format!("O:{sid}D:P(A;;FA;;;{sid})(A;;FA;;;SY)\0")
        .encode_utf16()
        .collect();
    let mut out = null_mut();
    // SAFETY: SDDL is terminated and out is writable.
    ok(unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            text.as_ptr(),
            SDDL_REVISION_1,
            &mut out,
            null_mut(),
        )
    })?;
    Ok(Local(out))
}
fn dacl(sd: PSECURITY_DESCRIPTOR) -> Result<String> {
    let mut s = null_mut();
    // SAFETY: both callers keep the descriptor alive until conversion completes.
    ok(unsafe {
        ConvertSecurityDescriptorToStringSecurityDescriptorW(
            sd,
            SDDL_REVISION_1,
            DACL_SECURITY_INFORMATION,
            &mut s,
            null_mut(),
        )
    })?;
    let _allocation = Local(s.cast());
    // SAFETY: Windows allocated a terminated string above.
    Ok(unsafe { windows_text(s) })
}
pub(crate) struct Privacy {
    descriptor: Local,
    expected: String,
    sid: String,
}
impl Privacy {
    pub fn descriptor(&self) -> *const SECURITY_DESCRIPTOR {
        self.descriptor.0.cast()
    }
    pub fn new() -> Result<Self> {
        let sid = current_user()?;
        let descriptor = descriptor(&sid)?;
        Ok(Self {
            expected: dacl(descriptor.0)?,
            descriptor,
            sid,
        })
    }
    pub fn verify(&self, h: HANDLE) -> Result<()> {
        let mut sd = null_mut();
        let mut owner = null_mut();
        // SAFETY: Windows allocates sd with a contained owner. Other outputs are optional.
        let status = unsafe {
            GetSecurityInfo(
                h,
                SE_FILE_OBJECT,
                OWNER_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION,
                &mut owner,
                null_mut(),
                null_mut(),
                null_mut(),
                &mut sd,
            )
        };
        if status != 0 {
            return Err(io::Error::from_raw_os_error(status as i32).into());
        }
        let _allocation = Local(sd);
        ensure!(
            !sd.is_null() && !owner.is_null(),
            "Missing owner or descriptor"
        );
        let mut s = null_mut();
        // SAFETY: owner is backed by sd which is retained above.
        ok(unsafe { ConvertSidToStringSidW(owner, &mut s) })?;
        let _sid = Local(s.cast());
        // SAFETY: s is a terminated SID allocated above.
        let owner = unsafe { windows_text(s) };
        ensure!(
            owner == self.sid && dacl(sd)? == self.expected,
            "Unexpected file owner or permissions"
        );
        Ok(())
    }
}

pub(crate) fn protect(input: &mut [u8], seal: bool) -> Result<Vec<u8>> {
    let data = CRYPT_INTEGER_BLOB {
        cbData: input.len().try_into()?,
        pbData: input.as_mut_ptr(),
    };
    let mut out = CRYPT_INTEGER_BLOB::default();
    // SAFETY: input lives through the synchronous call. DPAPI allocates out.
    ok(unsafe {
        if seal {
            CryptProtectData(
                &data,
                null(),
                null(),
                null_mut(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out,
            )
        } else {
            CryptUnprotectData(
                &data,
                null_mut(),
                null(),
                null_mut(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out,
            )
        }
    })?;
    let _allocation = Local(out.pbData.cast());
    ensure!(!out.pbData.is_null(), "Empty data protection result");
    // SAFETY: DPAPI returns cbData initialized bytes on success.
    Ok(unsafe { std::slice::from_raw_parts(out.pbData, out.cbData as usize) }.to_vec())
}
