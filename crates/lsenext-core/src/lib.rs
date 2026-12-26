pub mod devmode;
pub mod elevation;
pub mod existing;
pub mod links;
pub mod operations;
mod reparse;
pub mod state;
pub mod ui;

pub use devmode::{
    has_prompted_developer_mode, is_developer_mode_enabled, mark_prompted_developer_mode,
    open_developer_settings, prompt_developer_mode_if_needed,
};
pub use elevation::{elevate_create, elevate_drop, is_process_elevated, run_elevated};
pub use existing::{copy_link, inspect_link, is_link, replace_link, ExistingLink};
pub use links::{
    create_link, destination_for, execute_batch, is_elevation_required, BatchFailure,
    BatchLinkError, LinkError, LinkKind,
};
pub use operations::{
    copy_links_from_paths, copy_picked_links, create_links_from_paths, drop_picked_links,
    replace_link_with, OperationError,
};
pub use state::{
    clear_state, load_state, save_sources, source_is_dir, PickedSource, SelectionState,
};
pub use ui::{ask_yes_no, show_error, show_info, show_message, wide_null};
