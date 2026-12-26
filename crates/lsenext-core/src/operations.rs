//! The complete "create these links" action, shared by the shell extension and
//! the helper so that both treat failures and elevation the same way.

use crate::elevation::{elevate_create, is_elevation_declined, is_process_elevated};
use crate::links::{
    describe_failures, execute_batch, is_elevation_required, BatchLinkError, LinkError, LinkKind,
};
use crate::state::{clear_state, load_state, source_is_dir, PickedSource, StateError};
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
    #[error("Administrator approval was declined, so {0} link(s) were not created.")]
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
    let state = load_state()?.ok_or(OperationError::NothingPicked)?;
    let result = create_links(kind, target, &state.sources, helper);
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
    let sources: Vec<PickedSource> = paths
        .iter()
        .map(|path| PickedSource {
            path: path.clone(),
            is_dir: source_is_dir(path).unwrap_or(false),
        })
        .collect();
    create_links(kind, target, &sources, helper)
}

/// Creates what it can directly, then passes only the items that need
/// administrator rights to `helper`.
fn create_links(
    kind: LinkKind,
    target: &Path,
    sources: &[PickedSource],
    helper: &Path,
) -> Result<(), OperationError> {
    let (created, failures) = match execute_batch(kind, target, sources) {
        Ok(_) => return Ok(()),
        Err(BatchLinkError::Failed { created, failures }) if !is_process_elevated() => {
            (created, failures)
        }
        Err(error) => return Err(error.into()),
    };

    let (elevate, other): (Vec<_>, Vec<_>) = failures
        .into_iter()
        .partition(|failure| is_elevation_required(&failure.error));
    if !elevate.is_empty() {
        let paths: Vec<PathBuf> = elevate.iter().map(|item| item.source.clone()).collect();
        if let Err(error) = elevate_create(helper, kind, target, &paths) {
            if is_elevation_declined(&error) && other.is_empty() {
                return Err(OperationError::ElevationDeclined(elevate.len()));
            }
            let all: Vec<_> = elevate.into_iter().chain(other).collect();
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
