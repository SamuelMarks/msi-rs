//! Focused unit test suites for the modular `WiX` compiler (`product`, `directory_component`, `feature`, `registry_ini`, `custom_action_seq`, `media_payload`, `upgrade_patch`, `ui_controls`).

mod components_and_files;
mod core_and_sections;
mod errors_and_arch;
mod services_sql_and_com;
mod ui_search_and_sequences;

use crate::error::Result;
use crate::wix::wixobj::{IntermediateSection, IntermediateTable};

/// Shared empty [`IntermediateTable`] fallback for read-only test table lookups.
static EMPTY_TABLE: std::sync::LazyLock<IntermediateTable> =
    std::sync::LazyLock::new(|| IntermediateTable::new(""));

/// Retrieves an [`IntermediateTable`] by `name` from `sec`, returning an empty table if absent.
///
/// # Arguments
///
/// * `sec` - Compiled [`IntermediateSection`] to inspect.
/// * `name` - Target table name.
///
/// # Returns
///
/// Reference to the matching [`IntermediateTable`] or [`EMPTY_TABLE`].
pub(super) fn get_table<'a>(sec: &'a IntermediateSection, name: &str) -> &'a IntermediateTable {
    sec.tables
        .iter()
        .find(|t| t.name == name)
        .unwrap_or(&EMPTY_TABLE)
}

/// Converts a [`Result<T>`] into a 0-or-1 element vector for concise row assertions.
///
/// # Arguments
///
/// * `res` - Fallible parse result.
///
/// # Returns
///
/// Single-element `Vec<T>` when `Ok`, or empty `Vec<T>` when `Err`.
pub(super) fn into_vec<T>(res: Result<T>) -> Vec<T> {
    res.ok().into_iter().collect()
}
