//! Links that already exist: what they are, copying them as links, and making
//! them lead somewhere else.

use crate::links::{
    check_target_dir, create_link, create_platform_link, create_with_free_name, creation_error,
    LinkError, LinkKind,
};
use crate::reparse::{self, ReparseTarget};
use crate::state::{link_is_dir, source_is_dir, PickedSource};
use std::fmt;
use std::fs;
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExistingLink {
    /// A file with more than one name. Every name is listed, this one included.
    HardLink { names: Vec<PathBuf> },
    Symbolic {
        target: PathBuf,
        relative: bool,
        is_dir: bool,
    },
    Junction { target: PathBuf },
    VolumeMountPoint { volume: PathBuf },
}

impl fmt::Display for ExistingLink {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        const SHOWN: usize = 20;
        match self {
            Self::HardLink { names } => {
                write!(f, "Hard link: this file has {} names", names.len())?;
                for name in names.iter().take(SHOWN) {
                    write!(f, "\n{}", name.display())?;
                }
                if names.len() > SHOWN {
                    write!(f, "\nand {} more", names.len() - SHOWN)?;
                }
                Ok(())
            }
            Self::Symbolic {
                target, relative, ..
            } => {
                let form = if *relative { "relative" } else { "absolute" };
                write!(f, "Symbolic link ({form}) to\n{}", target.display())
            }
            Self::Junction { target } => write!(f, "Junction to\n{}", target.display()),
            Self::VolumeMountPoint { volume } => {
                write!(f, "Volume mountpoint for\n{}", volume.display())
            }
        }
    }
}

/// A quick check for menus. It opens the item once and never follows it.
pub fn is_link(path: &Path) -> bool {
    match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.file_type().is_symlink() => true,
        Ok(metadata) if metadata.is_file() => {
            platform::hard_link_count(path).is_ok_and(|count| count > 1)
        }
        _ => false,
    }
}

/// Describes a link without following it. `None` means it is not a link.
pub fn inspect_link(path: &Path) -> Result<Option<ExistingLink>, LinkError> {
    inspect(path).map_err(|error| read_failed(path, error))
}

fn inspect(path: &Path) -> io::Result<Option<ExistingLink>> {
    let metadata = fs::symlink_metadata(path)?;
    if metadata.file_type().is_symlink() {
        let parsed = reparse::parse(&platform::read_reparse_point(path)?);
        return Ok(parsed.map(|target| match target {
            ReparseTarget::Symbolic { target, relative } => ExistingLink::Symbolic {
                target: platform::path_from(&target),
                relative,
                is_dir: link_is_dir(&metadata),
            },
            ReparseTarget::Junction { target } => ExistingLink::Junction {
                target: platform::path_from(&target),
            },
            ReparseTarget::VolumeMountPoint { volume } => ExistingLink::VolumeMountPoint {
                volume: platform::path_from(&volume),
            },
        }));
    }
    if metadata.is_file() && platform::hard_link_count(path)? > 1 {
        let names = platform::hard_link_names(path)?;
        return Ok(Some(ExistingLink::HardLink { names }));
    }
    Ok(None)
}

/// Copies the link itself into `target_dir`; the copy leads to the same place.
///
/// A relative symbolic link gets a new relative target, because the old text
/// would lead elsewhere from the new folder.
pub fn copy_link(source: &Path, target_dir: &Path) -> Result<PathBuf, LinkError> {
    check_target_dir(target_dir)?;
    let link = inspect_link(source)?.ok_or_else(|| LinkError::NotALink(source.to_path_buf()))?;
    match link {
        ExistingLink::HardLink { .. } => {
            let source = PickedSource {
                path: source.to_path_buf(),
                is_dir: false,
            };
            create_link(LinkKind::HardLink, &source, target_dir)
        }
        ExistingLink::Symbolic {
            target,
            relative,
            is_dir,
        } => {
            let target = if relative {
                retarget(source, &target, target_dir)?
            } else {
                target
            };
            create_with_free_name(target_dir, source, is_dir, |destination| {
                platform::create_symlink(&target, is_dir, destination)
                    .map_err(|error| creation_error(LinkKind::Symbolic, source, destination, error))
            })
        }
        ExistingLink::Junction { .. } => {
            // The stored data is written back unchanged, so this also works for
            // a junction whose target is missing at the moment.
            let data = platform::read_reparse_point(source)
                .map_err(|error| read_failed(source, error))?;
            create_with_free_name(target_dir, source, true, |destination| {
                platform::create_junction(&data, destination)
                    .map_err(|error| creation_error(LinkKind::Junction, source, destination, error))
            })
        }
        ExistingLink::VolumeMountPoint { .. } => {
            Err(LinkError::MountPointUnsupported(source.to_path_buf()))
        }
    }
}

fn retarget(link: &Path, target: &Path, new_dir: &Path) -> Result<PathBuf, LinkError> {
    let old_dir = link.parent().unwrap_or_else(|| Path::new(""));
    let absolute = std::path::absolute(old_dir.join(target))
        .map_err(|error| read_failed(link, error))?;
    platform::relative_target(&absolute, new_dir)
        .ok_or_else(|| LinkError::RelativePathFailed(absolute, new_dir.to_path_buf()))
}

/// Makes `link` lead to `source`, keeping its kind and its place.
///
/// The new link is created beside the old one, then the two are swapped by
/// renaming. The old link is removed only after the new one is shown to lead to
/// `source`; until then every failure puts the old link back.
///
/// A file with a single name is not a link, so its content cannot be lost here.
pub fn replace_link(link: &Path, source: &Path) -> Result<(), LinkError> {
    let existing = inspect_link(link)?.ok_or_else(|| LinkError::NotALink(link.to_path_buf()))?;
    let (kind, is_dir) = match &existing {
        ExistingLink::HardLink { .. } => (LinkKind::HardLink, false),
        ExistingLink::Symbolic {
            relative: true,
            is_dir,
            ..
        } => (LinkKind::RelativeSymbolic, *is_dir),
        ExistingLink::Symbolic { is_dir, .. } => (LinkKind::Symbolic, *is_dir),
        ExistingLink::Junction { .. } => (LinkKind::Junction, true),
        ExistingLink::VolumeMountPoint { .. } => {
            return Err(LinkError::MountPointUnsupported(link.to_path_buf()))
        }
    };
    let wanted = platform::file_identity(source).map_err(|error| match error.kind() {
        ErrorKind::NotFound => LinkError::SourceMissing(source.to_path_buf()),
        _ => read_failed(source, error),
    })?;
    if source_is_dir(source).map_err(|error| read_failed(source, error))? != is_dir {
        return Err(LinkError::ReplacementKindMismatch(link.to_path_buf()));
    }
    // A link whose target is missing has no identity, and may be replaced.
    if platform::file_identity(link).is_ok_and(|current| current == wanted) {
        return Err(LinkError::AlreadyLinked(link.to_path_buf()));
    }

    let failed = |error| LinkError::ReplaceFailed {
        path: link.to_path_buf(),
        error,
    };
    let fresh = unused_name_beside(link).map_err(failed)?;
    let picked = PickedSource {
        path: source.to_path_buf(),
        is_dir,
    };
    create_platform_link(kind, &picked, &fresh)?;

    let swapped = unused_name_beside(link).and_then(|backup| {
        platform::rename_to_unused(link, &backup)?;
        Ok(backup)
    });
    let backup = match swapped {
        Ok(backup) => backup,
        Err(error) => {
            let _ = remove_link(&fresh, is_dir);
            return Err(failed(error));
        }
    };

    let checked = platform::rename_to_unused(&fresh, link).and_then(|()| {
        // The source may have been reached through the old link, so this has to
        // be checked with the new link in place.
        let result = check_swap(link, wanted, &backup, &existing);
        if result.is_err() {
            platform::rename_to_unused(link, &fresh)?;
        }
        result
    });
    if let Err(error) = checked {
        if platform::rename_to_unused(&backup, link).is_err() {
            return Err(LinkError::RollbackFailed {
                link: link.to_path_buf(),
                backup,
            });
        }
        let _ = remove_link(&fresh, is_dir);
        return Err(failed(error));
    }

    remove_link(&backup, is_dir).map_err(|_| LinkError::OldLinkLeft(backup))
}

fn check_swap(
    link: &Path,
    wanted: platform::FileIdentity,
    backup: &Path,
    existing: &ExistingLink,
) -> io::Result<()> {
    if platform::file_identity(link)? != wanted {
        return Err(io::Error::other("the new link does not lead to the source"));
    }
    // What is about to be removed must still be the link that was inspected, or
    // for a hard link, must still have another name that keeps the content.
    let removable = match existing {
        ExistingLink::HardLink { .. } => platform::hard_link_count(backup)? > 1,
        _ => inspect(backup)?.as_ref() == Some(existing),
    };
    if removable {
        Ok(())
    } else {
        Err(io::Error::other("the old link changed in the meantime"))
    }
}

/// Removes a link without touching what it leads to. For folders this is
/// `remove_dir`, which refuses a real folder that has content.
fn remove_link(path: &Path, is_dir: bool) -> io::Result<()> {
    if is_dir {
        fs::remove_dir(path)
    } else {
        fs::remove_file(path)
    }
}

fn unused_name_beside(link: &Path) -> io::Result<PathBuf> {
    let dir = link.parent().unwrap_or_else(|| Path::new(""));
    for number in 0..1000 {
        let path = dir.join(format!("lsenext-{}-{}.tmp", std::process::id(), number));
        match fs::symlink_metadata(&path) {
            Ok(_) => {}
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(path),
            Err(error) => return Err(error),
        }
    }
    Err(ErrorKind::AlreadyExists.into())
}

fn read_failed(path: &Path, error: io::Error) -> LinkError {
    LinkError::ReadFailed {
        path: path.to_path_buf(),
        error,
    }
}

#[cfg(windows)]
mod platform {
    pub(super) use crate::links::junction::create_from_buffer as create_junction;
    pub(super) use crate::links::relative_target;
    use crate::reparse::{to_verbatim, without_verbatim, MAXIMUM_REPARSE_DATA_BUFFER_SIZE};
    use std::ffi::OsString;
    use std::fs::{File, OpenOptions};
    use std::io;
    use std::os::windows::ffi::{OsStrExt, OsStringExt};
    use std::os::windows::fs::OpenOptionsExt;
    use std::os::windows::io::AsRawHandle;
    use std::path::{Path, PathBuf};
    use windows_sys::Win32::Foundation::{ERROR_HANDLE_EOF, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::Storage::FileSystem::{
        FileIdInfo, FindClose, FindFirstFileNameW, FindNextFileNameW, GetFileInformationByHandle,
        GetFileInformationByHandleEx, GetVolumePathNameW, MoveFileExW, BY_HANDLE_FILE_INFORMATION,
        FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, FILE_ID_INFO,
        FILE_READ_ATTRIBUTES,
    };
    use windows_sys::Win32::System::IO::DeviceIoControl;

    /// Volume serial number and 128-bit file ID. Equal means the same file.
    pub type FileIdentity = (u64, [u8; 16]);

    /// Longest path Windows accepts, in UTF-16 units with the terminator.
    const MAX_PATH_UNITS: usize = 32_768;

    pub fn path_from(units: &[u16]) -> PathBuf {
        PathBuf::from(OsString::from_wide(units))
    }

    fn wide(path: &Path) -> io::Result<Vec<u16>> {
        let absolute: Vec<u16> = std::path::absolute(path)?.as_os_str().encode_wide().collect();
        Ok(to_verbatim(&absolute).into_iter().chain(Some(0)).collect())
    }

    fn open(path: &Path, flags: u32) -> io::Result<File> {
        OpenOptions::new()
            .access_mode(FILE_READ_ATTRIBUTES)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | flags)
            .open(path)
    }

    pub fn create_symlink(target: &Path, is_dir: bool, destination: &Path) -> io::Result<()> {
        if is_dir {
            std::os::windows::fs::symlink_dir(target, destination)
        } else {
            std::os::windows::fs::symlink_file(target, destination)
        }
    }

    pub fn read_reparse_point(path: &Path) -> io::Result<Vec<u8>> {
        const FSCTL_GET_REPARSE_POINT: u32 = 0x000900A8;
        let file = open(path, FILE_FLAG_OPEN_REPARSE_POINT)?;
        let mut buffer = vec![0u8; MAXIMUM_REPARSE_DATA_BUFFER_SIZE];
        let mut returned = 0u32;
        // SAFETY: `file` keeps the handle open for the call. The output pointer
        // and length describe `buffer`, there is no input buffer, and the
        // handle is synchronous.
        let ok = unsafe {
            DeviceIoControl(
                file.as_raw_handle(),
                FSCTL_GET_REPARSE_POINT,
                std::ptr::null(),
                0,
                buffer.as_mut_ptr().cast(),
                buffer.len() as u32,
                &mut returned,
                std::ptr::null_mut(),
            )
        };
        if ok == 0 {
            return Err(io::Error::last_os_error());
        }
        buffer.truncate(returned as usize);
        Ok(buffer)
    }

    pub fn hard_link_count(path: &Path) -> io::Result<u32> {
        let file = open(path, FILE_FLAG_OPEN_REPARSE_POINT)?;
        // SAFETY: the structure is plain data for which zeroes are valid, and
        // the handle stays open for the call.
        unsafe {
            let mut info: BY_HANDLE_FILE_INFORMATION = std::mem::zeroed();
            if GetFileInformationByHandle(file.as_raw_handle(), &mut info) == 0 {
                return Err(io::Error::last_os_error());
            }
            Ok(info.nNumberOfLinks)
        }
    }

    /// Follows links, so it identifies what `path` leads to.
    pub fn file_identity(path: &Path) -> io::Result<FileIdentity> {
        let file = open(path, 0)?;
        // SAFETY: as above, and the size passed is that of `info`.
        unsafe {
            let mut info: FILE_ID_INFO = std::mem::zeroed();
            let ok = GetFileInformationByHandleEx(
                file.as_raw_handle(),
                FileIdInfo,
                (&mut info as *mut FILE_ID_INFO).cast(),
                std::mem::size_of::<FILE_ID_INFO>() as u32,
            );
            if ok == 0 {
                return Err(io::Error::last_os_error());
            }
            Ok((info.VolumeSerialNumber, info.FileId.Identifier))
        }
    }

    /// Renames, and fails instead of overwriting when `to` exists.
    pub fn rename_to_unused(from: &Path, to: &Path) -> io::Result<()> {
        let (from, to) = (wide(from)?, wide(to)?);
        // SAFETY: both strings are NUL-terminated and outlive the call.
        if unsafe { MoveFileExW(from.as_ptr(), to.as_ptr(), 0) } == 0 {
            Err(io::Error::last_os_error())
        } else {
            Ok(())
        }
    }

    pub fn hard_link_names(path: &Path) -> io::Result<Vec<PathBuf>> {
        // Names come back relative to the root of the volume, so the path has to
        // be free of links and substituted drives first.
        let path = wide(&path.canonicalize()?)?;
        let mut root = vec![0u16; MAX_PATH_UNITS];
        // SAFETY: `path` is NUL-terminated and the length is that of `root`.
        if unsafe { GetVolumePathNameW(path.as_ptr(), root.as_mut_ptr(), root.len() as u32) } == 0 {
            return Err(io::Error::last_os_error());
        }
        root.truncate(root.iter().position(|&unit| unit == 0).unwrap_or(0));
        while root.last() == Some(&u16::from(b'\\')) {
            root.pop();
        }

        let mut names = Vec::new();
        let mut buffer = vec![0u16; MAX_PATH_UNITS];
        let mut add = |buffer: &[u16]| {
            let end = buffer.iter().position(|&unit| unit == 0).unwrap_or(buffer.len());
            names.push(path_from(&without_verbatim(&[&root, &buffer[..end]].concat())));
        };
        let mut length = buffer.len() as u32;
        // SAFETY: `path` is NUL-terminated, and `length` holds the capacity of
        // `buffer` before every call. The search handle is closed exactly once.
        unsafe {
            let search = FindFirstFileNameW(path.as_ptr(), 0, &mut length, buffer.as_mut_ptr());
            if search == INVALID_HANDLE_VALUE {
                return Err(io::Error::last_os_error());
            }
            add(&buffer);
            let result = loop {
                length = buffer.len() as u32;
                if FindNextFileNameW(search, &mut length, buffer.as_mut_ptr()) == 0 {
                    let error = io::Error::last_os_error();
                    break if error.raw_os_error() == Some(ERROR_HANDLE_EOF as i32) {
                        Ok(())
                    } else {
                        Err(error)
                    };
                }
                add(&buffer);
            };
            FindClose(search);
            result?;
        }
        Ok(names)
    }
}

#[cfg(not(windows))]
mod platform {
    use std::io;
    use std::path::{Path, PathBuf};

    pub type FileIdentity = (u64, [u8; 16]);

    fn unsupported<T>() -> io::Result<T> {
        Err(io::ErrorKind::Unsupported.into())
    }

    pub fn path_from(units: &[u16]) -> PathBuf {
        PathBuf::from(String::from_utf16_lossy(units))
    }
    pub fn create_symlink(_target: &Path, _is_dir: bool, _destination: &Path) -> io::Result<()> {
        unsupported()
    }
    pub fn create_junction(_data: &[u8], _destination: &Path) -> io::Result<()> {
        unsupported()
    }
    pub fn relative_target(_source: &Path, _link_dir: &Path) -> Option<PathBuf> {
        None
    }
    pub fn read_reparse_point(_path: &Path) -> io::Result<Vec<u8>> {
        unsupported()
    }
    pub fn hard_link_count(_path: &Path) -> io::Result<u32> {
        unsupported()
    }
    pub fn hard_link_names(_path: &Path) -> io::Result<Vec<PathBuf>> {
        unsupported()
    }
    pub fn file_identity(_path: &Path) -> io::Result<FileIdentity> {
        unsupported()
    }
    pub fn rename_to_unused(_from: &Path, _to: &Path) -> io::Result<()> {
        unsupported()
    }
}
