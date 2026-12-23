//! Системное окно и ввод macOS.

mod offsets;

#[cfg(target_os = "macos")]
#[allow(unsafe_code)]
mod native;
#[cfg(target_os = "macos")]
pub use native::{
    Controls, OpenDocuments, accent_color, attach, release_unused_memory, show_print_panel,
    variable_refresh,
};

pub use offsets::utf8_range;
