#![deny(missing_docs)]
#![deny(clippy::missing_docs_in_private_items)]
#![deny(clippy::not_unsafe_ptr_arg_deref)]
#![allow(
    non_snake_case,
    reason = "Win32 msi.dll and COM ABI exports require exact PascalCase Microsoft symbol and parameter names"
)]
#![allow(
    clippy::significant_drop_tightening,
    clippy::missing_const_for_fn,
    unused_variables,
    reason = "C-ABI extern functions preserve fixed Win32 reserved parameters and explicit handle-guard lifetimes"
)]
//! # msi-ffi
//!
//! C-compatible Foreign Function Interface (C-ABI) for `msi-rs`.
//!
//! Enables external programming languages (Python, C, C++, Go, C#, Node.js, Zig, Rust)
//! to programmatically author, configure, pack, compile, inspect, and extract
//! Windows Installer (`.msi`) packages.
//!
//! ## Quality Standards
//! - 100% documentation coverage
//! - 100% test coverage
//! - No `unwrap` or `expect`
//! - Total panic boundary isolation (`catch_unwind`)
//! - Explicit memory lifecycle management

pub mod action;
pub mod advertisement;
pub mod builder;
pub mod database_mutation;
pub mod error;
pub mod handles;
pub mod hooks;
pub mod locator;
pub mod package;
pub mod patching;
pub mod source_list;
pub mod transaction;
pub mod types;
pub mod win32;
pub mod wix;

pub use action::*;
pub use advertisement::*;
pub use builder::*;
pub use database_mutation::*;
pub use error::*;
pub use handles::*;
pub use hooks::*;
pub use locator::*;
pub use package::*;
pub use patching::*;
pub use source_list::*;
pub use transaction::*;
pub use types::*;
pub use win32::*;
pub use wix::*;

#[cfg(test)]
mod integration;

pub mod com;
