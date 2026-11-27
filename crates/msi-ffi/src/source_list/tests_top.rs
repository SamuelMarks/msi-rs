//! Top-level source list regression tests.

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
fn final_clear_all_test() {
    let dummy_w: Vec<u16> = "unique_dummy"
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    let prop_last_w: Vec<u16> = "LastUsedSource"
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    let p_w = crate::action::ProductCodeW(dummy_w.as_ptr());
    // SAFETY: Pointer validity, alignment, and buffer bounds are verified by the caller/checks above.
    unsafe {
        assert_eq!(MsiSourceListClearAllW(p_w, std::ptr::null(), 0), 0);
        let mut dummy_sz = 100;
        assert_eq!(
            MsiSourceListGetInfoW(
                p_w,
                std::ptr::null(),
                0,
                ResolutionMode(0),
                prop_last_w.as_ptr(),
                std::ptr::null_mut(),
                &raw mut dummy_sz
            ),
            1610
        );
    }
}
