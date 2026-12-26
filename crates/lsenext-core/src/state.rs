use serde::{Deserialize, Serialize};
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum StateError {
    #[error("LOCALAPPDATA is not available")]
    MissingLocalAppData,
    #[error("source does not exist: {0}")]
    MissingSource(PathBuf),
    #[error("failed to access path {path}: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("select at least one file or folder to pick")]
    EmptySelection,
    #[error("the stored link source is damaged; pick the source again ({0})")]
    Corrupt(PathBuf),
    #[error("failed to serialize state: {0}")]
    Json(#[from] serde_json::Error),
    #[error("failed to update Explorer menu registration while {operation}, Win32 error {code}")]
    Registry { operation: &'static str, code: u32 },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PickedSource {
    pub path: PathBuf,
    pub is_dir: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SelectionState {
    pub picked_at_unix: u64,
    pub sources: Vec<PickedSource>,
}

pub fn state_file() -> Result<PathBuf, StateError> {
    let base = env::var_os("LOCALAPPDATA").ok_or(StateError::MissingLocalAppData)?;
    Ok(PathBuf::from(base).join("LSENext").join("state.json"))
}

/// Whether a source is a folder. Follows links, and falls back to the link
/// itself when its target is missing, so a dangling link can still be picked.
pub fn source_is_dir(path: &Path) -> std::io::Result<bool> {
    match fs::metadata(path) {
        Ok(metadata) => Ok(metadata.is_dir()),
        Err(error) => match fs::symlink_metadata(path) {
            Ok(link) if link.file_type().is_symlink() => Ok(link_is_dir(&link)),
            _ => Err(error),
        },
    }
}

#[cfg(windows)]
pub(crate) fn link_is_dir(link: &fs::Metadata) -> bool {
    use std::os::windows::fs::FileTypeExt;
    link.file_type().is_symlink_dir()
}

#[cfg(not(windows))]
pub(crate) fn link_is_dir(_link: &fs::Metadata) -> bool {
    false
}

pub fn save_sources(paths: &[PathBuf]) -> Result<SelectionState, StateError> {
    if paths.is_empty() {
        return Err(StateError::EmptySelection);
    }
    let mut sources = Vec::with_capacity(paths.len());
    for path in paths {
        let is_dir = source_is_dir(path).map_err(|source| match source.kind() {
            std::io::ErrorKind::NotFound => StateError::MissingSource(path.clone()),
            _ => StateError::Io {
                path: path.clone(),
                source,
            },
        })?;
        sources.push(PickedSource {
            path: path.clone(),
            is_dir,
        });
    }

    let state = SelectionState {
        picked_at_unix: SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs(),
        sources,
    };

    write_state(&state_file()?, &state)?;
    sync_explorer_menu(Some(&state));
    Ok(state)
}

/// Writes to a temporary file and renames it, so that a reader sees either the
/// previous state or the new one and never a partial file.
fn write_state(path: &Path, state: &SelectionState) -> Result<(), StateError> {
    let io_error = |path: &Path| {
        let path = path.to_path_buf();
        move |source| StateError::Io { path, source }
    };
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(io_error(parent))?;
    }
    let json = serde_json::to_vec_pretty(state)?;
    let temporary = path.with_extension(format!("{}.tmp", std::process::id()));
    let result = fs::write(&temporary, json).and_then(|()| fs::rename(&temporary, path));
    if result.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    result.map_err(io_error(path))
}

pub fn load_state() -> Result<Option<SelectionState>, StateError> {
    read_state(&state_file()?)
}

fn read_state(path: &Path) -> Result<Option<SelectionState>, StateError> {
    let data = match fs::read(path) {
        Ok(data) => data,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(source) => {
            return Err(StateError::Io {
                path: path.to_path_buf(),
                source,
            })
        }
    };
    serde_json::from_slice(&data)
        .map(Some)
        .map_err(|_| StateError::Corrupt(path.to_path_buf()))
}

pub fn clear_state() -> Result<(), StateError> {
    let path = state_file()?;
    match fs::remove_file(&path) {
        Err(source) if source.kind() != std::io::ErrorKind::NotFound => {
            Err(StateError::Io { path, source })
        }
        _ => {
            sync_explorer_menu(None);
            Ok(())
        }
    }
}

pub fn validate_target_dir(path: &Path) -> Result<(), StateError> {
    let metadata = fs::metadata(path).map_err(|source| StateError::Io {
        path: path.to_path_buf(),
        source,
    })?;
    if metadata.is_dir() {
        Ok(())
    } else {
        Err(StateError::MissingSource(path.to_path_buf()))
    }
}

/// Removes menu keys left by early versions. This is housekeeping, so a failure
/// must not make a successful pick or clear look failed.
fn sync_explorer_menu(state: Option<&SelectionState>) {
    let _ = platform::sync_explorer_menu(state);
}

#[cfg(windows)]
mod platform {
    use super::{SelectionState, StateError};
    use windows_sys::Win32::Foundation::ERROR_SUCCESS;
    use windows_sys::Win32::System::Registry::{RegDeleteTreeW, HKEY_CURRENT_USER};

    const FILE_MENU_KEY: &str = r"Software\Classes\*\shell\LSENext";
    const DIRECTORY_MENU_KEY: &str = r"Software\Classes\Directory\shell\LSENext";
    const BACKGROUND_MENU_KEY: &str = r"Software\Classes\Directory\Background\shell\LSENext";

    pub fn sync_explorer_menu(_state: Option<&SelectionState>) -> Result<(), StateError> {
        delete_tree(FILE_MENU_KEY)?;
        delete_tree(DIRECTORY_MENU_KEY)?;
        delete_tree(BACKGROUND_MENU_KEY)?;
        Ok(())
    }

    fn delete_tree(key_path: &str) -> Result<(), StateError> {
        let key_path = wide_null(key_path);
        let result = unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, key_path.as_ptr()) };
        if result != ERROR_SUCCESS && result != 2 {
            return Err(StateError::Registry {
                operation: "deleting HKCU classic menu key",
                code: result,
            });
        }
        Ok(())
    }

    use crate::ui::wide_null;
}

#[cfg(not(windows))]
mod platform {
    use super::{SelectionState, StateError};

    pub fn sync_explorer_menu(_state: Option<&SelectionState>) -> Result<(), StateError> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selection_state_round_trips() {
        let state = SelectionState {
            picked_at_unix: 42,
            sources: vec![PickedSource {
                path: PathBuf::from(r"C:\src\file.txt"),
                is_dir: false,
            }],
        };
        let json = serde_json::to_string(&state).unwrap();
        let parsed: SelectionState = serde_json::from_str(&json).unwrap();
        assert_eq!(state, parsed);
    }

    #[test]
    fn state_file_is_replaced_and_damage_is_reported() {
        let dir = std::env::temp_dir().join(format!("lsenext-state-{}", std::process::id()));
        let path = dir.join("state.json");
        assert_eq!(read_state(&path).unwrap(), None);

        for name in ["one", "\u{8cc7}\u{6599} \u{1f517}"] {
            let state = SelectionState {
                picked_at_unix: 1,
                sources: vec![PickedSource {
                    path: PathBuf::from(name),
                    is_dir: true,
                }],
            };
            write_state(&path, &state).unwrap();
            assert_eq!(read_state(&path).unwrap(), Some(state));
        }
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 1, "no temporary file left");

        fs::write(&path, b"{\"picked_at").unwrap();
        assert!(matches!(read_state(&path), Err(StateError::Corrupt(_))));
        fs::remove_dir_all(&dir).unwrap();
    }
}
