//! Source list FFI unit tests (part 2.0).

#![allow(
    unused_imports,
    clippy::wildcard_imports,
    clippy::similar_names,
    clippy::as_underscore,
    clippy::as_pointer_underscore,
    clippy::ptr_as_ptr,
    reason = "Shared submodule preamble imports common symbols across split implementation/test files; Split submodule or test module imports sibling/parent FFI definitions via wildcard; Paired domain identifiers (such as ANSI/Wide, source/target, or x/y coordinates) intentionally mirror each other; Intentional clippy::as_underscore allowance for domain/ABI compatibility; Intentional clippy::as_pointer_underscore allowance for domain/ABI compatibility; Intentional clippy::ptr_as_ptr allowance for domain/ABI compatibility"
)]
use crate::action::{ProductCodeA, ProductCodeW};
use msi::execution::source_resiliency::{source_list_cache, SourcePath};
use std::ffi::{c_char, CString};
use std::ptr;

use super::*;

#[test]
fn test_stubs_impl() {
    // SAFETY: FFI pointers and buffers in this scope satisfy NUL-termination or null/capacity invariants.
    unsafe {
        assert_eq!(
            MsiSourceListClearMediaDiskA(std::ptr::null(), std::ptr::null(), 0, 0, 0),
            87
        );
        assert_eq!(
            MsiSourceListClearMediaDiskW(std::ptr::null(), std::ptr::null(), 0, 0, 0),
            87
        );
        assert_eq!(
            MsiSourceListForceResolutionExA(std::ptr::null(), std::ptr::null(), 0, 0),
            87
        );
        assert_eq!(
            MsiSourceListForceResolutionExW(std::ptr::null(), std::ptr::null(), 0, 0),
            87
        );
    }
}
