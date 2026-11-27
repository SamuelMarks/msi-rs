//! Focused unit test suites for `custom_action` (`types`, `session_api`, `process`, `dispatch`).

mod definitions_and_shims;
mod dlls_and_scripts;
mod executables_and_logs;

/// Encodes a Rust string slice as a NUL-terminated UTF-16 buffer for Win32 `W` C-API calls.
///
/// # Arguments
///
/// * `s` - UTF-8 string slice to encode.
///
/// # Returns
///
/// NUL-terminated `Vec<u16>`.
pub(super) fn c_utf16(s: &str) -> Vec<u16> {
    let mut v: Vec<u16> = s.encode_utf16().collect();
    v.push(0);
    v
}
