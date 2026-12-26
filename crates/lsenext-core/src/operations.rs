//! The complete "create these links" action, shared by the shell extension and
//! the helper so that both treat failures and elevation the same way.

use crate::elevation::{
    elevate_create, is_elevation_declined, is_process_elevated, run_elevated,
};
use crate::existing::{copy_link, replace_link};
use crate::links::{
    describe_failures, execute_batch, is_elevation_required, run_batch, BatchFailure,
    BatchLinkError, LinkError, LinkKind,
};
use crate::state::{clear_state, load_state, source_is_dir, PickedSource, StateError};
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum OperationError {
    #[error("Pick a link source before creating a link.")]
    NothingPicked,
    #[error("The picked source no longer exists, so it has been cleared. Pick a source again.\n\n{0}")]
    PickedSourcesGone(PathBuf),
    #[error(transparent)]
    State(#[from] StateError),
    #[error(transparent)]
    Batch(#[from] BatchLinkError),
    #[error("Administrator approval was declined, so {0} link(s) were left undone.")]
    ElevationDeclined(usize),
    #[error("{summary}\n\nRetrying as administrator failed: {error}")]
    ElevationFailed {
        summary: String,
        #[source]
        error: std::io::Error,
    },
}

/// Links the picked sources into `target`.
pub fn drop_picked_links(
    kind: LinkKind,
    target: &Path,
    helper: &Path,
) -> Result<(), OperationError> {
    with_picked_sources(|sources| create_links(kind, target, sources, helper))
}

/// Copies the picked links into `target` as links.
pub fn copy_picked_links(target: &Path, helper: &Path) -> Result<(), OperationError> {
    with_picked_sources(|sources| copy_links(target, sources, helper))
}

fn with_picked_sources(
    action: impl Fn(&[PickedSource]) -> Result<(), OperationError>,
) -> Result<(), OperationError> {
    let state = load_state()?.ok_or(OperationError::NothingPicked)?;
    let result = action(&state.sources);
    if let Err(OperationError::Batch(BatchLinkError::Failed { created, failures })) = &result {
        let all_gone = created.is_empty()
            && failures.len() == state.sources.len()
            && failures
                .iter()
                .all(|failure| matches!(failure.error, LinkError::SourceMissing(_)));
        if all_gone {
            let first = failures[0].source.clone();
            clear_state()?;
            return Err(OperationError::PickedSourcesGone(first));
        }
    }
    result
}

/// Links the given paths into `target`.
pub fn create_links_from_paths(
    kind: LinkKind,
    target: &Path,
    paths: &[PathBuf],
    helper: &Path,
) -> Result<(), OperationError> {
    create_links(kind, target, &picked_sources(paths), helper)
}

/// Copies the given links into `target` as links.
pub fn copy_links_from_paths(
    target: &Path,
    paths: &[PathBuf],
    helper: &Path,
) -> Result<(), OperationError> {
    copy_links(target, &picked_sources(paths), helper)
}

/// Makes the existing `link` lead to `source`.
pub fn replace_link_with(link: &Path, source: &Path, helper: &Path) -> Result<(), OperationError> {
    let result = replace_link(link, source).map_err(|error| BatchLinkError::Failed {
        created: Vec::new(),
        failures: vec![BatchFailure {
            source: source.to_path_buf(),
            error,
        }],
    });
    retry_elevated(result, |_| {
        run_elevated(helper, &["replace-link".into(), link.into(), source.into()])
    })
}

fn picked_sources(paths: &[PathBuf]) -> Vec<PickedSource> {
    paths
        .iter()
        .map(|path| PickedSource {
            path: path.clone(),
            is_dir: source_is_dir(path).unwrap_or(false),
        })
        .collect()
}

fn create_links(
    kind: LinkKind,
    target: &Path,
    sources: &[PickedSource],
    helper: &Path,
) -> Result<(), OperationError> {
    retry_elevated(execute_batch(kind, target, sources), |paths| {
        elevate_create(helper, kind, target, paths)
    })
}

fn copy_links(
    target: &Path,
    sources: &[PickedSource],
    helper: &Path,
) -> Result<(), OperationError> {
    if sources.is_empty() {
        return Err(BatchLinkError::EmptySources.into());
    }
    let result = run_batch(sources, |source| copy_link(&source.path, target));
    retry_elevated(result, |paths| {
        let mut args: Vec<OsString> = vec!["copy-links".into(), target.into()];
        args.extend(paths.iter().map(OsString::from));
        run_elevated(helper, &args)
    })
}

/// Passes only the items that need administrator rights to `elevate`, which
/// starts the helper for them. Everything else that failed is reported.
fn retry_elevated<T>(
    result: Result<T, BatchLinkError>,
    elevate: impl Fn(&[PathBuf]) -> std::io::Result<()>,
) -> Result<(), OperationError> {
    let (created, failures) = match result {
        Ok(_) => return Ok(()),
        Err(BatchLinkError::Failed { created, failures }) if !is_process_elevated() => {
            (created, failures)
        }
        Err(error) => return Err(error.into()),
    };

    let (denied, other): (Vec<_>, Vec<_>) = failures
        .into_iter()
        .partition(|failure| is_elevation_required(&failure.error));
    if !denied.is_empty() {
        let paths: Vec<PathBuf> = denied.iter().map(|item| item.source.clone()).collect();
        if let Err(error) = elevate(&paths) {
            if is_elevation_declined(&error) && other.is_empty() {
                return Err(OperationError::ElevationDeclined(denied.len()));
            }
            let all: Vec<_> = denied.into_iter().chain(other).collect();
            return Err(OperationError::ElevationFailed {
                summary: describe_failures(created.len(), &all),
                error,
            });
        }
    }
    if other.is_empty() {
        Ok(())
    } else {
        Err(BatchLinkError::Failed {
            created,
            failures: other,
        }
        .into())
    }
}
