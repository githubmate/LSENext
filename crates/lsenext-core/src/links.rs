use crate::state::{source_is_dir, PickedSource};
use std::ffi::{OsStr, OsString};
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use thiserror::Error;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinkKind {
    Symbolic,
    RelativeSymbolic,
    Junction,
    HardLink,
}

impl LinkKind {
    pub const fn cli_name(&self) -> &'static str {
        match self {
            Self::Symbolic => "symbolic",
            Self::RelativeSymbolic => "relative-symbolic",
            Self::Junction => "junction",
            Self::HardLink => "hardlink",
        }
    }

    pub fn from_cli_name(name: &str) -> Option<Self> {
        match name {
            "symbolic" => Some(Self::Symbolic),
            "relative-symbolic" => Some(Self::RelativeSymbolic),
            "junction" => Some(Self::Junction),
            "hardlink" => Some(Self::HardLink),
            _ => None,
        }
    }

    pub const fn drop_subcommand(&self) -> &'static str {
        match self {
            Self::Symbolic => "drop-symlink",
            Self::RelativeSymbolic => "drop-relative-symlink",
            Self::Junction => "drop-junction",
            Self::HardLink => "drop-hardlink",
        }
    }

    pub fn from_drop_subcommand(name: &str) -> Option<Self> {
        match name {
            "drop-symlink" => Some(Self::Symbolic),
            "drop-relative-symlink" => Some(Self::RelativeSymbolic),
            "drop-junction" => Some(Self::Junction),
            "drop-hardlink" => Some(Self::HardLink),
            _ => None,
        }
    }

    pub const fn drop_title(&self) -> &'static str {
        match self {
            Self::Symbolic => "Drop Symbolic Link",
            Self::RelativeSymbolic => "Drop Relative Symbolic Link",
            Self::Junction => "Drop Directory Junction",
            Self::HardLink => "Drop Hard Link",
        }
    }

    pub const fn create_title(&self) -> &'static str {
        match self {
            Self::Symbolic => "Create Symbolic Links...",
            Self::RelativeSymbolic => "Create Relative Symbolic Links...",
            Self::Junction => "Create Directory Junctions...",
            Self::HardLink => "Create Hard Links...",
        }
    }

    pub fn supports_sources(&self, sources: &[PickedSource]) -> bool {
        match self {
            Self::Symbolic | Self::RelativeSymbolic => true,
            Self::Junction => !sources.is_empty() && sources.iter().all(|s| s.is_dir),
            Self::HardLink => !sources.is_empty() && sources.iter().all(|s| !s.is_dir),
        }
    }
}

#[derive(Debug, Error)]
pub enum LinkError {
    #[error("junctions can only target directories: {0}")]
    JunctionNeedsDirectory(PathBuf),
    #[error("hard links can only target files: {0}")]
    HardLinkNeedsFile(PathBuf),
    #[error("target directory does not exist: {0}")]
    MissingTargetDirectory(PathBuf),
    #[error("cannot access target directory {path}: {error}")]
    TargetInaccessible {
        path: PathBuf,
        #[source]
        error: std::io::Error,
    },
    #[error("the link source no longer exists: {0}")]
    SourceMissing(PathBuf),
    #[error("the link source changed between file and folder since it was picked: {0}")]
    SourceKindChanged(PathBuf),
    #[error("destination already exists: {0}")]
    DestinationExists(PathBuf),
    #[error("source path has no file name: {0}")]
    MissingFileName(PathBuf),
    #[error("hard links must stay on one drive: {0} and {1} are on different volumes")]
    CrossVolumeHardLink(PathBuf, PathBuf),
    #[error("this file already has the maximum number of hard links: {0}")]
    TooManyHardLinks(PathBuf),
    #[error("the file system at {0} does not support this kind of link")]
    UnsupportedFileSystem(PathBuf),
    #[error("failed to create link from {source} to {destination}: {error}")]
    CreateFailed {
        source: PathBuf,
        destination: PathBuf,
        #[source]
        error: std::io::Error,
    },
    #[error("cannot create relative link across different drives: from {0} to {1}")]
    RelativePathFailed(PathBuf, PathBuf),
    #[error("this is not a link: {0}")]
    NotALink(PathBuf),
    #[error("volume mountpoints cannot be copied or replaced yet: {0}")]
    MountPointUnsupported(PathBuf),
    #[error("cannot read {path}: {error}")]
    ReadFailed {
        path: PathBuf,
        #[source]
        error: std::io::Error,
    },
    #[error("the link already leads to the picked source: {0}")]
    AlreadyLinked(PathBuf),
    #[error("a link to a file can only be replaced with a file, and a link to a folder with a folder: {0}")]
    ReplacementKindMismatch(PathBuf),
    #[error("the link was not changed: {path}: {error}")]
    ReplaceFailed {
        path: PathBuf,
        #[source]
        error: std::io::Error,
    },
    #[error("replacing {link} failed and the original could not be put back; it is still at {backup}")]
    RollbackFailed { link: PathBuf, backup: PathBuf },
    #[error("the link was replaced, but the old link could not be removed: {0}")]
    OldLinkLeft(PathBuf),
}

pub fn is_elevation_required(error: &LinkError) -> bool {
    match error {
        LinkError::CreateFailed { error, .. }
        | LinkError::TargetInaccessible { error, .. }
        | LinkError::ReadFailed { error, .. }
        | LinkError::ReplaceFailed { error, .. } => {
            matches!(error.raw_os_error(), Some(5) | Some(1314))
        }
        _ => false,
    }
}

/// One source that could not be linked, with the reason.
#[derive(Debug)]
pub struct BatchFailure {
    pub source: PathBuf,
    pub error: LinkError,
}

#[derive(Debug, Error)]
pub enum BatchLinkError {
    #[error("selected link kind does not support the given sources")]
    UnsupportedSources,
    #[error("no source paths were provided")]
    EmptySources,
    #[error("{}", describe_failures(.created.len(), .failures))]
    Failed {
        created: Vec<PathBuf>,
        failures: Vec<BatchFailure>,
    },
}

pub(crate) fn describe_failures(created: usize, failures: &[BatchFailure]) -> String {
    const SHOWN: usize = 10;
    let mut text = if created == 0 && failures.len() == 1 {
        return failures[0].error.to_string();
    } else {
        format!("{} link(s) created, {} failed:", created, failures.len())
    };
    for failure in failures.iter().take(SHOWN) {
        text.push_str(&format!("\n- {}", failure.error));
    }
    if failures.len() > SHOWN {
        text.push_str(&format!("\n- and {} more", failures.len() - SHOWN));
    }
    text
}

/// Links every source into `target_dir`. A failing source does not stop the
/// others; all failures are returned together.
pub fn execute_batch(
    kind: LinkKind,
    target_dir: &Path,
    sources: &[PickedSource],
) -> Result<Vec<PathBuf>, BatchLinkError> {
    if sources.is_empty() {
        return Err(BatchLinkError::EmptySources);
    }
    if !kind.supports_sources(sources) {
        return Err(BatchLinkError::UnsupportedSources);
    }
    run_batch(sources, |source| create_link(kind, source, target_dir))
}

pub(crate) fn run_batch(
    sources: &[PickedSource],
    link: impl Fn(&PickedSource) -> Result<PathBuf, LinkError>,
) -> Result<Vec<PathBuf>, BatchLinkError> {
    let mut created = Vec::with_capacity(sources.len());
    let mut failures = Vec::new();
    for source in sources {
        match link(source) {
            Ok(path) => created.push(path),
            Err(error) => failures.push(BatchFailure {
                source: source.path.clone(),
                error,
            }),
        }
    }
    if failures.is_empty() {
        Ok(created)
    } else {
        Err(BatchLinkError::Failed { created, failures })
    }
}

fn source_file_name(source: &Path) -> Option<&std::ffi::OsStr> {
    #[cfg(windows)]
    {
        source.file_name()
    }
    #[cfg(not(windows))]
    {
        source.file_name().and_then(|name| {
            if let Some(s) = name.to_str() {
                if let Some(pos) = s.rfind('\\') {
                    return Some(std::ffi::OsStr::new(&s[pos + 1..]));
                }
            }
            Some(name)
        })
    }
}

pub fn destination_for(target_dir: &Path, source: &Path) -> Result<PathBuf, LinkError> {
    let name = source_file_name(source)
        .ok_or_else(|| LinkError::MissingFileName(source.to_path_buf()))?;
    Ok(target_dir.join(name))
}

pub fn create_link(
    kind: LinkKind,
    source: &PickedSource,
    target_dir: &Path,
) -> Result<PathBuf, LinkError> {
    if kind == LinkKind::Junction && !source.is_dir {
        return Err(LinkError::JunctionNeedsDirectory(source.path.clone()));
    }
    if kind == LinkKind::HardLink && source.is_dir {
        return Err(LinkError::HardLinkNeedsFile(source.path.clone()));
    }

    check_target_dir(target_dir)?;

    match source_is_dir(&source.path) {
        Ok(is_dir) if is_dir != source.is_dir => {
            return Err(LinkError::SourceKindChanged(source.path.clone()))
        }
        Err(error) if error.kind() == ErrorKind::NotFound => {
            return Err(LinkError::SourceMissing(source.path.clone()))
        }
        // Any other error may only mean that this user cannot read the source.
        // Creating the link gives the authoritative answer.
        _ => {}
    }

    create_with_free_name(target_dir, &source.path, source.is_dir, |destination| {
        create_platform_link(kind, source, destination)
    })
}

pub(crate) fn check_target_dir(target_dir: &Path) -> Result<(), LinkError> {
    match fs::metadata(target_dir) {
        Ok(metadata) if metadata.is_dir() => Ok(()),
        Ok(_) => Err(LinkError::MissingTargetDirectory(target_dir.to_path_buf())),
        Err(error) if error.kind() == ErrorKind::NotFound => {
            Err(LinkError::MissingTargetDirectory(target_dir.to_path_buf()))
        }
        Err(error) => Err(LinkError::TargetInaccessible {
            path: target_dir.to_path_buf(),
            error,
        }),
    }
}

/// Calls `create` with the name of `source` inside `target_dir`, numbered when
/// that name is taken.
pub(crate) fn create_with_free_name(
    target_dir: &Path,
    source: &Path,
    is_dir: bool,
    create: impl Fn(&Path) -> Result<(), LinkError>,
) -> Result<PathBuf, LinkError> {
    let first = destination_for(target_dir, source)?;
    let name = first
        .file_name()
        .ok_or_else(|| LinkError::MissingFileName(source.to_path_buf()))?
        .to_os_string();

    // The name can be taken between the check and the creation, so an
    // "already exists" answer from Windows also moves on to the next number.
    for counter in 0..MAX_NAME_ATTEMPTS {
        let destination = if counter == 0 {
            first.clone()
        } else {
            target_dir.join(numbered_name(&name, is_dir, counter))
        };
        if fs::symlink_metadata(&destination).is_ok() {
            continue;
        }
        match create(&destination) {
            Ok(()) => return Ok(destination),
            Err(LinkError::CreateFailed { error, .. })
                if error.kind() == ErrorKind::AlreadyExists => {}
            Err(error) => return Err(error),
        }
    }
    Err(LinkError::DestinationExists(first))
}

const MAX_NAME_ATTEMPTS: u32 = 10_000;

/// `report.txt` becomes `report (1).txt`. Folder names have no extension, so
/// `v1.2` becomes `v1.2 (1)`.
fn numbered_name(name: &OsStr, is_dir: bool, counter: u32) -> OsString {
    let path = Path::new(name);
    let (stem, extension) = if is_dir {
        (name, None)
    } else {
        (path.file_stem().unwrap_or(name), path.extension())
    };
    let mut result = stem.to_os_string();
    result.push(format!(" ({counter})"));
    if let Some(extension) = extension {
        result.push(".");
        result.push(extension);
    }
    result
}

#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) fn creation_error(
    kind: LinkKind,
    source: &Path,
    destination: &Path,
    error: std::io::Error,
) -> LinkError {
    const ERROR_INVALID_FUNCTION: i32 = 1;
    const ERROR_NOT_SAME_DEVICE: i32 = 17;
    const ERROR_NOT_SUPPORTED: i32 = 50;
    const ERROR_TOO_MANY_LINKS: i32 = 1142;
    match error.raw_os_error() {
        Some(ERROR_NOT_SAME_DEVICE) if kind == LinkKind::HardLink => {
            LinkError::CrossVolumeHardLink(source.to_path_buf(), destination.to_path_buf())
        }
        Some(ERROR_TOO_MANY_LINKS) if kind == LinkKind::HardLink => {
            LinkError::TooManyHardLinks(source.to_path_buf())
        }
        Some(ERROR_INVALID_FUNCTION) | Some(ERROR_NOT_SUPPORTED) => {
            LinkError::UnsupportedFileSystem(destination.to_path_buf())
        }
        _ => LinkError::CreateFailed {
            source: source.to_path_buf(),
            destination: destination.to_path_buf(),
            error,
        },
    }
}

/// Path from `link_dir` to `source`, or `None` when they do not share a root.
///
/// `pathdiff` alone answers with an absolute path when the roots differ, so
/// the roots are compared here first and only the remainder is passed on.
#[cfg(windows)]
pub(crate) fn relative_target(source: &Path, link_dir: &Path) -> Option<PathBuf> {
    use std::path::{Component, Prefix};

    fn split(path: &Path) -> Option<(OsString, PathBuf)> {
        let mut components = path.components();
        let Some(Component::Prefix(prefix)) = components.next() else {
            return None;
        };
        let root = match prefix.kind() {
            Prefix::Disk(letter) | Prefix::VerbatimDisk(letter) => {
                OsString::from((letter as char).to_ascii_uppercase().to_string())
            }
            Prefix::UNC(server, share) | Prefix::VerbatimUNC(server, share) => {
                let mut root = server.to_ascii_lowercase();
                root.push("\\");
                root.push(share.to_ascii_lowercase());
                root
            }
            _ => prefix.as_os_str().to_ascii_lowercase(),
        };
        let rest = components
            .filter(|component| !matches!(component, Component::RootDir))
            .collect();
        Some((root, rest))
    }

    let (source_root, source_rest) = split(source)?;
    let (link_root, link_rest) = split(link_dir)?;
    if source_root != link_root {
        return None;
    }
    let relative = pathdiff::diff_paths(source_rest, link_rest)?;
    if relative.as_os_str().is_empty() {
        Some(PathBuf::from("."))
    } else {
        Some(relative)
    }
}

#[cfg(windows)]
pub(crate) fn create_platform_link(
    kind: LinkKind,
    source: &PickedSource,
    destination: &Path,
) -> Result<(), LinkError> {
    let symlink = |target: &Path| {
        if source.is_dir {
            std::os::windows::fs::symlink_dir(target, destination)
        } else {
            std::os::windows::fs::symlink_file(target, destination)
        }
    };
    let result = match kind {
        LinkKind::Symbolic => symlink(&source.path),
        LinkKind::RelativeSymbolic => {
            let link_dir = destination.parent().unwrap_or_else(|| Path::new(""));
            let target = relative_target(&source.path, link_dir).ok_or_else(|| {
                LinkError::RelativePathFailed(source.path.clone(), link_dir.to_path_buf())
            })?;
            symlink(&target)
        }
        LinkKind::Junction => junction::create(&source.path, destination),
        LinkKind::HardLink => fs::hard_link(&source.path, destination),
    };
    result.map_err(|error| creation_error(kind, &source.path, destination, error))
}

#[cfg(not(windows))]
pub(crate) fn create_platform_link(
    _kind: LinkKind,
    source: &PickedSource,
    destination: &Path,
) -> Result<(), LinkError> {
    Err(LinkError::CreateFailed {
        source: source.path.clone(),
        destination: destination.to_path_buf(),
        error: std::io::Error::new(
            std::io::ErrorKind::Unsupported,
            "LSENext link creation is only supported on Windows",
        ),
    })
}

#[cfg(windows)]
pub(crate) mod junction {
    use crate::reparse::{is_network_target, mount_point_buffer, native_target, without_verbatim};
    use std::fs;
    use std::io;
    use std::os::windows::ffi::OsStrExt;
    use std::os::windows::fs::OpenOptionsExt;
    use std::os::windows::io::AsRawHandle;
    use std::path::Path;
    use windows_sys::Win32::Foundation::HANDLE;
    use windows_sys::Win32::Storage::FileSystem::{
        FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, FILE_GENERIC_WRITE,
    };
    use windows_sys::Win32::System::IO::DeviceIoControl;

    const FSCTL_SET_REPARSE_POINT_LOCAL: u32 = 0x000900A4;

    pub fn create(source: &Path, destination: &Path) -> io::Result<()> {
        // Everything that can be rejected is rejected before the folder exists.
        let canonical = wide(&source.canonicalize()?);
        let substitute = native_target(&canonical);
        if is_network_target(&substitute) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "junctions cannot point to a network path; use a symbolic link instead",
            ));
        }
        let buffer = mount_point_buffer(&substitute, &without_verbatim(&wide(source)))?;
        create_from_buffer(&buffer, destination)
    }

    pub fn create_from_buffer(buffer: &[u8], destination: &Path) -> io::Result<()> {
        fs::create_dir(destination)?;
        let result = set_reparse_point(destination, buffer);
        if result.is_err() {
            let _ = fs::remove_dir(destination);
        }
        result
    }

    fn wide(path: &Path) -> Vec<u16> {
        path.as_os_str().encode_wide().collect()
    }

    fn set_reparse_point(directory: &Path, buffer: &[u8]) -> io::Result<()> {
        let file = std::fs::OpenOptions::new()
            .write(true)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_BACKUP_SEMANTICS)
            .access_mode(FILE_GENERIC_WRITE)
            .open(directory)?;

        let mut returned = 0u32;
        // SAFETY: `file` keeps the handle open for the whole call. The input
        // pointer and length describe `buffer`, which is only read. There is no
        // output buffer, and `returned` is a valid u32. The call is synchronous
        // because the handle was not opened for overlapped I/O.
        let ok = unsafe {
            DeviceIoControl(
                file.as_raw_handle() as HANDLE,
                FSCTL_SET_REPARSE_POINT_LOCAL,
                buffer.as_ptr().cast(),
                buffer.len() as u32,
                std::ptr::null_mut(),
                0,
                &mut returned,
                std::ptr::null_mut(),
            )
        };
        if ok == 0 {
            Err(io::Error::last_os_error())
        } else {
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn destination_uses_source_file_name() {
        let dest = destination_for(Path::new(r"C:\out"), Path::new(r"C:\in\file.txt")).unwrap();
        assert_eq!(dest, Path::new(r"C:\out").join("file.txt"));
    }

    #[test]
    fn link_kind_conversions_and_titles() {
        for kind in [
            LinkKind::Symbolic,
            LinkKind::RelativeSymbolic,
            LinkKind::Junction,
            LinkKind::HardLink,
        ] {
            assert_eq!(LinkKind::from_cli_name(kind.cli_name()), Some(kind));
            assert_eq!(LinkKind::from_drop_subcommand(kind.drop_subcommand()), Some(kind));
            assert!(!kind.drop_title().is_empty());
            assert!(!kind.create_title().is_empty());
        }
    }

    #[test]
    fn junction_rejects_files() {
        let source = PickedSource {
            path: PathBuf::from(r"C:\file.txt"),
            is_dir: false,
        };
        let err = create_link(LinkKind::Junction, &source, Path::new(r"C:\missing")).unwrap_err();
        assert!(matches!(err, LinkError::JunctionNeedsDirectory(_)));
    }

    #[test]
    fn hard_links_reject_directories() {
        let source = PickedSource {
            path: PathBuf::from(r"C:\folder"),
            is_dir: true,
        };
        let err = create_link(LinkKind::HardLink, &source, Path::new(r"C:\missing")).unwrap_err();
        assert!(matches!(err, LinkError::HardLinkNeedsFile(_)));
    }

    #[test]
    fn symbolic_links_allow_files_and_directories() {
        let file = PickedSource {
            path: PathBuf::from(r"C:\src\file.txt"),
            is_dir: false,
        };
        let dir = PickedSource {
            path: PathBuf::from(r"C:\src\folder"),
            is_dir: true,
        };
        assert!(matches!(
            create_link(LinkKind::Symbolic, &file, Path::new(r"C:\missing")),
            Err(LinkError::MissingTargetDirectory(_))
        ));
        assert!(matches!(
            create_link(LinkKind::Symbolic, &dir, Path::new(r"C:\missing")),
            Err(LinkError::MissingTargetDirectory(_))
        ));
    }

    #[test]
    fn numbered_names_keep_file_extensions_and_whole_folder_names() {
        let name = |text: &str, is_dir| numbered_name(OsStr::new(text), is_dir, 1);
        assert_eq!(name("report.txt", false), "report (1).txt");
        assert_eq!(name("README", false), "README (1)");
        assert_eq!(name(".gitignore", false), ".gitignore (1)");
        assert_eq!(name("v1.2", true), "v1.2 (1)");
    }

    #[test]
    fn hard_link_errors_are_explained() {
        let map = |code| {
            creation_error(
                LinkKind::HardLink,
                Path::new("a"),
                Path::new("b"),
                std::io::Error::from_raw_os_error(code),
            )
        };
        assert!(matches!(map(17), LinkError::CrossVolumeHardLink(..)));
        assert!(matches!(map(1142), LinkError::TooManyHardLinks(_)));
        assert!(matches!(map(1), LinkError::UnsupportedFileSystem(_)));
        assert!(is_elevation_required(&map(5)));
        assert!(!is_elevation_required(&map(17)));
    }

    #[cfg(windows)]
    #[test]
    fn relative_targets_need_a_common_root() {
        let relative = |source: &str, dir: &str| relative_target(Path::new(source), Path::new(dir));
        assert_eq!(relative(r"C:\a\file.txt", r"C:\a\b"), Some(r"..\file.txt".into()));
        assert_eq!(relative(r"\\?\C:\a\file.txt", r"c:\a"), Some("file.txt".into()));
        assert_eq!(relative(r"C:\a", r"C:\a"), Some(".".into()));
        assert_eq!(relative(r"C:\a", r"D:\a"), None);
        assert_eq!(relative(r"\\srv\one\a", r"\\SRV\One\b"), Some(r"..\a".into()));
        assert_eq!(relative(r"\\srv\one\a", r"\\srv\two\b"), None);
    }
}
