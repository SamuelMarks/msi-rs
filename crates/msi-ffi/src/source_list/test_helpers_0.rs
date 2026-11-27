//! Shared test helpers for source list suite (0).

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

pub(super) fn clear_cache() {
    let mut cache = source_list_cache()
        .write()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    cache.clear();
}
