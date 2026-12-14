use crate::security::{Privacy, ok};
use anyhow::{Context, Result, ensure};
use std::{
    ffi::OsStr,
    fs::{File, OpenOptions},
    io,
    os::windows::{
        ffi::OsStrExt,
        fs::OpenOptionsExt,
        io::{AsRawHandle, FromRawHandle},
    },
    path::{Component, Path, PathBuf, Prefix},
    ptr::{null, null_mut},
};
use windows_sys::{
    Wdk::{Foundation::OBJECT_ATTRIBUTES, Storage::FileSystem as nt},
    Win32::{Foundation::*, Storage::FileSystem::*, System::IO::IO_STATUS_BLOCK},
};

#[derive(Clone, Copy)]
pub enum Mode {
    Directory,
    PinnedDirectory,
    Root,
    CreateRoot,
    CreateContainer,
    RetireRoot,
    ExistingRoot,
    Journal,
    New,
    Read,
    Watch,
    Retire,
    Application,
    Remediate,
}

fn leaf(name: &OsStr) -> Result<()> {
    let s = name.to_str().context("Invalid UTF-16")?;
    ensure!(
        !s.is_empty()
            && s != "."
            && s != ".."
            && !s.ends_with([' ', '.'])
            && !s.contains(['\\', '/', ':', '\0', '*', '?', '<', '>', '|', '"'])
            && !s.chars().any(char::is_control),
        "Invalid path segment"
    );
    Ok(())
}
pub fn info(file: &File) -> Result<BY_HANDLE_FILE_INFORMATION> {
    let mut data = BY_HANDLE_FILE_INFORMATION::default();
    // SAFETY: file is borrowed and data is the API's exact output type.
    ok(unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut data) })?;
    Ok(data)
}
pub fn id(file: &File) -> Result<u64> {
    let data = info(file)?;
    ensure!(data.nNumberOfLinks == 1, "Multiple links to a private file");
    Ok((u64::from(data.nFileIndexHigh) << 32) | u64::from(data.nFileIndexLow))
}
fn final_path(file: &File, flags: u32) -> Result<String> {
    let mut buf = vec![0u16; 32768];
    // SAFETY: buffer length in WCHARs matches allocation.
    let len = unsafe {
        GetFinalPathNameByHandleW(
            file.as_raw_handle(),
            buf.as_mut_ptr(),
            buf.len() as u32,
            flags,
        )
    } as usize;
    ensure!(len > 0 && len < buf.len(), "Cannot resolve final file name");
    Ok(String::from_utf16(&buf[..len])?)
}

fn open_at(dir: &File, name: &OsStr, mode: Mode, privacy: &Privacy) -> Result<File> {
    leaf(name)?;
    let mut wide: Vec<_> = name.encode_wide().collect();
    let bytes = (wide.len() * 2).try_into()?;
    let unicode = UNICODE_STRING {
        Length: bytes,
        MaximumLength: bytes,
        Buffer: wide.as_mut_ptr(),
    };
    let private = !matches!(
        mode,
        Mode::Directory
            | Mode::PinnedDirectory
            | Mode::Application
            | Mode::Remediate
            | Mode::CreateContainer
    );
    let attrs = OBJECT_ATTRIBUTES {
        Length: size_of::<OBJECT_ATTRIBUTES>() as u32,
        RootDirectory: dir.as_raw_handle(),
        ObjectName: &unicode,
        Attributes: OBJ_CASE_INSENSITIVE | OBJ_DONT_REPARSE,
        SecurityDescriptor: if private {
            privacy.descriptor()
        } else {
            null()
        },
        ..Default::default()
    };
    let read = FILE_GENERIC_READ;
    let write = read | FILE_GENERIC_WRITE;
    let (access, create, share) = match mode {
        Mode::Directory => (
            FILE_TRAVERSE | FILE_READ_ATTRIBUTES,
            nt::FILE_OPEN,
            FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
        ),
        Mode::PinnedDirectory | Mode::CreateContainer => (
            FILE_TRAVERSE | FILE_READ_ATTRIBUTES,
            if matches!(mode, Mode::CreateContainer) {
                nt::FILE_CREATE
            } else {
                nt::FILE_OPEN
            },
            FILE_SHARE_READ | FILE_SHARE_WRITE,
        ),
        Mode::RetireRoot => (
            FILE_TRAVERSE | FILE_READ_ATTRIBUTES | READ_CONTROL | DELETE,
            nt::FILE_OPEN,
            0,
        ),
        Mode::Root | Mode::CreateRoot | Mode::ExistingRoot => (
            FILE_TRAVERSE | FILE_READ_ATTRIBUTES | READ_CONTROL,
            match mode {
                Mode::CreateRoot => nt::FILE_CREATE,
                Mode::ExistingRoot => nt::FILE_OPEN,
                _ => nt::FILE_OPEN_IF,
            },
            FILE_SHARE_READ | FILE_SHARE_WRITE,
        ),
        Mode::Journal => (write, nt::FILE_OPEN_IF, 0),
        Mode::New => (write, nt::FILE_CREATE, 0),
        Mode::Read | Mode::Watch | Mode::Application => (read, nt::FILE_OPEN, FILE_SHARE_READ),
        Mode::Retire | Mode::Remediate => (read | DELETE, nt::FILE_OPEN, 0),
    };
    let kind = if matches!(
        mode,
        Mode::Root
            | Mode::CreateRoot
            | Mode::CreateContainer
            | Mode::RetireRoot
            | Mode::ExistingRoot
            | Mode::Directory
            | Mode::PinnedDirectory
    ) {
        nt::FILE_DIRECTORY_FILE
    } else {
        nt::FILE_NON_DIRECTORY_FILE
    };
    let sync = if matches!(mode, Mode::Watch) {
        0
    } else {
        nt::FILE_SYNCHRONOUS_IO_NONALERT
    };
    let mut ios = IO_STATUS_BLOCK::default();
    let mut handle = null_mut();
    // SAFETY: this single-component open borrows a live directory, counted name
    // and descriptor. No EA or allocation buffer. Both outputs are writable.
    let status = unsafe {
        nt::NtCreateFile(
            &mut handle,
            access | SYNCHRONIZE,
            &attrs,
            &mut ios,
            null(),
            FILE_ATTRIBUTE_NORMAL,
            share,
            create,
            kind | sync | nt::FILE_OPEN_REPARSE_POINT,
            null(),
            0,
        )
    };
    if status < 0 {
        // SAFETY: maps a scalar status to the corresponding Win32 code.
        return Err(
            io::Error::from_raw_os_error(unsafe { RtlNtStatusToDosError(status) } as i32).into(),
        );
    }
    // SAFETY: successful NtCreateFile transfers exactly one owned file handle.
    let file = unsafe { File::from_raw_handle(handle) };
    let metadata = info(&file)?;
    ensure!(
        metadata.dwFileAttributes & FILE_ATTRIBUTE_REPARSE_POINT == 0,
        "Reparse point blocked"
    );
    if private {
        privacy.verify(file.as_raw_handle())?;
    }
    if kind == nt::FILE_NON_DIRECTORY_FILE {
        id(&file)?;
    }
    // NtCreateFile reports FILE_CREATED (2) only for a new file. An existing
    // empty journal may be truncated or the result of an interrupted setup.
    if matches!(mode, Mode::Journal) && ios.Information != 2 {
        ensure!(
            file.metadata()?.len() > 0,
            "Empty history. Preserved for review"
        );
    }
    Ok(file)
}

pub struct Vault {
    dir: File,
    _parents: Vec<File>,
    privacy: Privacy,
    pub path: PathBuf,
    pub device: String,
}
fn local_directory(base: &Path, privacy: &Privacy) -> Result<(File, PathBuf, String)> {
    resolve_directory(base, privacy, None)
}

fn resolve_directory(
    base: &Path,
    privacy: &Privacy,
    mut pins: Option<&mut Vec<File>>,
) -> Result<(File, PathBuf, String)> {
    let mut parts = base.components();
    let Some(Component::Prefix(prefix)) = parts.next() else {
        anyhow::bail!("Local drive required")
    };
    let (Prefix::Disk(drive) | Prefix::VerbatimDisk(drive)) = prefix.kind() else {
        anyhow::bail!("Network paths are unsupported")
    };
    ensure!(
        parts.next() == Some(Component::RootDir),
        "Absolute path required"
    );
    let volume = format!("{}:\\", drive as char);
    let wide: Vec<_> = volume.encode_utf16().chain([0]).collect();
    // SAFETY: wide is a null-terminated drive root, live through this call.
    let kind = unsafe { GetDriveTypeW(wide.as_ptr()) };
    ensure!(kind == 3, "Fixed drive required");
    let mut expected = PathBuf::from(&volume);
    let mut dir = OpenOptions::new()
        .access_mode(FILE_TRAVERSE | FILE_READ_ATTRIBUTES)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
        .open(&volume)?;
    ensure!(
        info(&dir)?.dwFileAttributes & FILE_ATTRIBUTE_REPARSE_POINT == 0,
        "Redirected drive"
    );
    for component in parts {
        let Component::Normal(name) = component else {
            anyhow::bail!("Traversal blocked")
        };
        if let Some(parents) = pins.as_deref_mut() {
            let next = open_at(&dir, name, Mode::PinnedDirectory, privacy)?;
            parents.push(dir);
            dir = next;
        } else {
            dir = open_at(&dir, name, Mode::Directory, privacy)?;
        }
        expected.push(name);
    }
    let base_device = final_path(&dir, VOLUME_NAME_NT)?;
    ensure!(
        base_device.starts_with(r"\Device\HarddiskVolume")
            && final_path(&dir, VOLUME_NAME_DOS)?
                .strip_prefix(r"\\?\")
                .is_some_and(|p| p.eq_ignore_ascii_case(&expected.to_string_lossy())),
        "Unexpected parent folder"
    );
    Ok((dir, expected, base_device))
}

/// Resolve a registered image without following a redirect or executing it.
pub(crate) fn application(path: &Path, expected: &str) -> Result<File> {
    let name = path.file_name().context("Missing application name")?;
    ensure!(
        name.eq_ignore_ascii_case(OsStr::new(expected)),
        "Unexpected application name"
    );
    let privacy = Privacy::new()?;
    let (dir, _, device) = local_directory(
        path.parent().context("Application folder missing")?,
        &privacy,
    )?;
    let file = open_at(&dir, name, Mode::Application, &privacy)?;
    ensure!(
        final_path(&file, VOLUME_NAME_NT)?.eq_ignore_ascii_case(&format!(
            r"{}\{}",
            device.trim_end_matches('\\'),
            expected
        )),
        "Unexpected application path"
    );
    Ok(file)
}

/// Only accept a directly named, single-link executable below this user's
/// home. Keep every parent pinned through disposition, including after exit.
pub(crate) struct ImageTarget {
    _parents: Vec<File>,
    pub file: File,
}

impl ImageTarget {
    pub fn open(path: &Path, exclusive: bool) -> Result<Self> {
        let dirs = directories::BaseDirs::new().context("Profile unavailable")?;
        ensure!(
            path.starts_with(dirs.home_dir())
                && path
                    .extension()
                    .is_some_and(|x| x.eq_ignore_ascii_case("exe")),
            "Only executables under your profile are eligible"
        );
        let mut pins = Vec::new();
        let privacy = Privacy::new()?;
        let (dir, _, device) = resolve_directory(
            path.parent().context("Missing parent")?,
            &privacy,
            Some(&mut pins),
        )?;
        let name = path.file_name().context("Missing executable name")?;
        let file = open_at(
            &dir,
            name,
            if exclusive {
                Mode::Remediate
            } else {
                Mode::Application
            },
            &privacy,
        )?;
        pins.push(dir);
        ensure!(
            final_path(&file, VOLUME_NAME_NT)?
                == format!(r"{}\{}", device, name.to_str().context("Invalid filename")?),
            "Executable path changed"
        );
        Ok(Self {
            _parents: pins,
            file,
        })
    }
}

impl Vault {
    // Walk only fixed catalog components. Shared browser containers inherit
    // normal permissions. Only the random private child belongs to Xach.
    pub fn browser_root(base: &Path, parts: &[&str]) -> Result<PathBuf> {
        let privacy = Privacy::new()?;
        let mut pins = Vec::new();
        let (mut dir, mut path, _) = resolve_directory(base, &privacy, Some(&mut pins))?;
        for part in parts {
            let name = OsStr::new(part);
            let next = match open_at(&dir, name, Mode::PinnedDirectory, &privacy) {
                Err(err) if missing(&err) => open_at(&dir, name, Mode::CreateContainer, &privacy)?,
                result => result?,
            };
            pins.push(dir);
            dir = next;
            path.push(part);
            ensure!(
                final_path(&dir, VOLUME_NAME_DOS)?
                    .strip_prefix(r"\\?\")
                    .is_some_and(|p| p.eq_ignore_ascii_case(&path.to_string_lossy())),
                "Unexpected browser directory"
            );
        }
        Ok(path)
    }

    pub fn remove_empty(self) -> Result<()> {
        let identity = self.identity()?;
        let parent = self.path.parent().context("Invalid profile path")?;
        let name = self
            .path
            .file_name()
            .and_then(OsStr::to_str)
            .context("Invalid profile name")?;
        drop(self.dir);
        let target = Self::child(parent, name, Mode::RetireRoot)?;
        ensure!(target.identity()? == identity, "Profile replaced");
        // Windows refuses directory disposition if any other entries exist.
        dispose(target.dir)
    }

    pub fn at(base: &Path) -> Result<Self> {
        Self::child(base, "ABA Watch", Mode::Root)
    }

    pub fn child(base: &Path, folder: &str, mode: Mode) -> Result<Self> {
        let privacy = Privacy::new()?;
        let mut parents = Vec::new();
        let (parent, mut expected, base_device) =
            resolve_directory(base, &privacy, Some(&mut parents))?;
        expected.push(folder);
        let dir = open_at(&parent, OsStr::new(folder), mode, &privacy)
            .context("Private folder unavailable")?;
        parents.push(parent);
        let device = final_path(&dir, VOLUME_NAME_NT)?;
        let actual = final_path(&dir, VOLUME_NAME_DOS)?;
        ensure!(
            actual
                .strip_prefix(r"\\?\")
                .is_some_and(|p| p.eq_ignore_ascii_case(&expected.to_string_lossy()))
                && device == format!(r"{}\{folder}", base_device.trim_end_matches('\\')),
            "Unexpected storage location"
        );
        Ok(Self {
            dir,
            _parents: parents,
            privacy,
            path: expected,
            device,
        })
    }
    pub fn identity(&self) -> Result<(u32, u64)> {
        let data = info(&self.dir)?;
        Ok((
            data.dwVolumeSerialNumber,
            (u64::from(data.nFileIndexHigh) << 32) | u64::from(data.nFileIndexLow),
        ))
    }
    pub fn open(&self, name: &str, mode: Mode) -> Result<File> {
        ensure!(
            name.is_ascii()
                && name.len() <= 96
                && name
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || " ._-".contains(c))
                && !name.starts_with('.'),
            "Invalid private filename"
        );
        let file = open_at(&self.dir, OsStr::new(name), mode, &self.privacy)?;
        ensure!(
            final_path(&file, VOLUME_NAME_NT)? == format!("{}\\{}", self.device, name),
            "File identity mismatch"
        );
        Ok(file)
    }
}

pub fn missing(err: &anyhow::Error) -> bool {
    err.downcast_ref::<io::Error>()
        .is_some_and(|e| e.kind() == io::ErrorKind::NotFound)
}

pub fn remove(file: File) -> Result<()> {
    id(&file)?;
    dispose(file)
}
fn dispose(file: File) -> Result<()> {
    let data = FILE_DISPOSITION_INFO { DeleteFile: true };
    // SAFETY: an exclusive DELETE handle pins the validated object. The
    // disposition buffer is valid until this synchronous request returns.
    ok(unsafe {
        SetFileInformationByHandle(
            file.as_raw_handle(),
            FileDispositionInfo,
            (&data as *const FILE_DISPOSITION_INFO).cast(),
            size_of_val(&data) as u32,
        )
    })?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn boundaries_and_links() -> Result<()> {
        let t = tempfile::tempdir()?;
        let v = Vault::at(t.path())?;
        for name in [
            "", ".", "..", "..\\x", "X:x", "/abs", "foo.", "x ", "a/b", "a\0b",
        ] {
            assert!(v.open(name, Mode::New).is_err());
        }
        drop(v.open("good", Mode::New)?);
        assert!(v.open("good", Mode::New).is_err());
        std::fs::hard_link(v.path.join("good"), t.path().join("alias"))?;
        assert!(v.open("good", Mode::Retire).is_err());
        let link = t.path().join("redirect");
        junction::create(&v.path, &link)?;
        assert!(Vault::at(&link).is_err());
        junction::delete(&link)?;
        Ok(())
    }
    #[test]
    fn reject_inherited_permissions_and_symlink() -> Result<()> {
        let t = tempfile::tempdir()?;
        let root = t.path().join("ABA Watch");
        std::fs::create_dir(&root)?;
        assert!(Vault::at(t.path()).is_err());
        std::fs::remove_dir(&root)?;
        let v = Vault::at(t.path())?;
        let target = t.path().join("outside");
        std::fs::write(&target, "untouched")?;
        let link = v.path.join("redirect");
        match std::os::windows::fs::symlink_file(&target, &link) {
            Ok(()) => {
                for mode in [Mode::Read, Mode::New, Mode::Retire, Mode::Journal] {
                    assert!(v.open("redirect", mode).is_err());
                }
                assert_eq!(std::fs::read(&target)?, b"untouched");
            }
            Err(e) if e.raw_os_error() == Some(ERROR_PRIVILEGE_NOT_HELD as i32) => {
                eprintln!("Windows denied symlink creation. Junction test runs separately.");
            }
            Err(e) => return Err(e.into()),
        }
        Ok(())
    }
    #[test]
    fn pinned_handle_blocks_swap() -> Result<()> {
        let t = tempfile::tempdir()?;
        let v = Vault::at(t.path())?;
        drop(v.open("entry", Mode::New)?);
        let file = v.open("entry", Mode::Retire)?;
        assert!(std::fs::rename(v.path.join("entry"), v.path.join("moved")).is_err());
        remove(file)?;
        assert!(!v.path.join("entry").exists());
        Ok(())
    }
}
