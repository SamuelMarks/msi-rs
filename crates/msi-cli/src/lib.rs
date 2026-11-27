#![deny(missing_docs)]
#![deny(clippy::missing_docs_in_private_items)]
#![deny(clippy::unwrap_used)]
//! # msi-cli
//!
//! Command-line interface for creating, inspecting, and manipulating Windows Installer (`.msi`) packages.
//!
//! Provides complete parity with standard `msiexec.exe` options and commands:
//! - Install (`msi install` / `/i`)
//! - Uninstall (`msi uninstall` / `/x`)
//! - Administrative install (`msi admin` / `/a`)
//! - Repair modes (`msi repair` / `/f`)
//! - Advertisement (`msi advertise` / `/j`)
//! - Patching (`msi patch` / `/p`)
//! - Package creation and metadata inspection (`create`, `info`)
//! - Comprehensive logging dispatcher supporting standard MSI log flags (`/li`, `/lw`, `/le`, etc.)
//! - Standard MSI exit codes (0, 1602, 1603, 1605, 3010)

use clap::{Parser, Subcommand};
#[cfg(test)]
use msi::database::tables::record::FieldValue;
#[cfg(test)]
use msi::execution::{
    DiskCostEngine, EvaluationContext, LoggingOptions, RepairFlags, Transaction, UiLevel,
};
#[cfg(test)]
use msi::{Package, ProductVersion};
#[cfg(test)]
use std::collections::HashMap;
#[cfg(test)]
use std::path::Path;
use std::process::ExitCode;

/// Standard MSI return code for successful installation.
pub const MSI_ERROR_SUCCESS: u32 = 0;
/// Standard MSI return code when user cancels the operation.
pub const MSI_ERROR_USER_CANCEL: u32 = 1602;
/// Standard MSI return code for fatal failure during installation.
pub const MSI_ERROR_FATAL: u32 = 1603;
/// Standard MSI return code when product is not currently installed.
pub const MSI_ERROR_NOT_INSTALLED: u32 = 1605;
/// Standard MSI return code when operation succeeded but system reboot is required.
pub const MSI_ERROR_SUCCESS_REBOOT_REQUIRED: u32 = 3010;

/// Command-line arguments for the MSI tool.
#[derive(Debug, Parser)]
#[command(
    name = "msi",
    version,
    about = "Windows Installer (.msi) manipulation and execution tool"
)]
pub struct Cli {
    /// Subcommand to execute.
    #[command(subcommand)]
    pub command: Commands,
}

/// Available subcommands for the CLI.
#[derive(Debug, Subcommand)]
pub enum Commands {
    /// Create a new MSI package scaffold.
    Create(CreateArgs),
    /// Inspect metadata of a package.
    Info(InfoArgs),
    /// Install a package.
    Install(InstallArgs),
    /// Uninstall a package.
    Uninstall(UninstallArgs),
    /// Run an administrative installation.
    Admin(AdminArgs),
    /// Repair an installed package.
    Repair(RepairArgs),
    /// Advertise a product.
    Advertise(AdvertiseArgs),
    /// Apply an installer patch (.msp).
    Patch(PatchArgs),
    /// Execute arbitrary raw msiexec command-line flags.
    Msiexec(MsiexecArgs),
    /// Run privileged installation worker daemon over IPC.
    Worker(WorkerArgs),
    /// Harvest directory or registry into `WiX` source XML.
    Harvest(Box<HarvestArgs>),
    /// Decompile an MSI database into `WiX` source XML.
    Decompile(DecompileArgs),
    /// Compile and link `WiX` source manifests into an MSI package.
    Pack(PackArgs),
    /// Inspect and verify Authenticode and relational digital signatures.
    Sign(SignArgs),
}

pub mod commands;
pub use commands::*;

/// Executes the CLI command based on parsed options.
///
/// # Arguments
///
/// * `cli` - The parsed CLI arguments structure.
///
/// # Returns
///
/// A message string describing the outcome on success, or an [`msi::MsiError`] on failure.
///
/// # Errors
///
/// Returns an [`msi::MsiError`] if argument validation or package construction fails.
pub fn run(cli: &Cli) -> Result<String, msi::MsiError> {
    match &cli.command {
        Commands::Create(args) => handle_create(args),
        Commands::Info(args) => handle_info(args),
        Commands::Install(args) => handle_install(args),
        Commands::Uninstall(args) => handle_uninstall(args),
        Commands::Admin(args) => handle_admin(args),
        Commands::Repair(args) => handle_repair(args),
        Commands::Advertise(args) => handle_advertise(args),
        Commands::Patch(args) => handle_patch(args),
        Commands::Msiexec(args) => handle_msiexec(args),
        Commands::Worker(args) => handle_worker(args),
        Commands::Harvest(args) => handle_harvest(args),
        Commands::Decompile(args) => handle_decompile(args),
        Commands::Pack(args) => handle_pack(args),
        Commands::Sign(args) => handle_sign(args),
    }
}

/// Executes the CLI application given an arbitrary arguments iterator.
///
/// # Arguments
///
/// * `args` - The command-line argument sequence.
///
/// # Returns
///
/// A process [`ExitCode`] denoting execution status.
#[must_use = "process exit code must be handled"]
pub fn run_with_args<I>(args: I) -> ExitCode
where
    I: IntoIterator<Item = std::ffi::OsString>,
{
    run_with_os_args(args.into_iter().collect())
}

/// Normalizes single-dash multi-character `WiX` flags (e.g. `-sval`, `-ext`, `-arch`, `-out`) for CLI parsing.
///
/// # Arguments
///
/// * `args` - Command-line or invocation arguments slice.
///
/// # Returns
///
/// Vector of `std::ffi::OsString` items.
fn normalize_pack_flags(args: Vec<std::ffi::OsString>) -> Vec<std::ffi::OsString> {
    if args.get(1).is_some_and(|a| a == "pack") {
        args.into_iter()
            .map(|arg| {
                let s = arg.to_string_lossy();
                if s == "-sval" {
                    std::ffi::OsString::from("--suppress-validation")
                } else if s == "-ext" {
                    std::ffi::OsString::from("--extension")
                } else if s == "-arch" {
                    std::ffi::OsString::from("--arch")
                } else if s == "-out" {
                    std::ffi::OsString::from("--output")
                } else {
                    arg
                }
            })
            .collect()
    } else {
        args
    }
}

/// Executes the CLI application given an already-collected list of OS arguments.
///
/// # Arguments
///
/// * `args_vec` - Full `argv` vector including `argv[0]` executable name.
///
/// # Returns
///
/// [`ExitCode::SUCCESS`] when parsing and execution succeed, or [`ExitCode::FAILURE`] on error.
fn run_with_os_args(args_vec: Vec<std::ffi::OsString>) -> ExitCode {
    let args_vec = normalize_pack_flags(args_vec);

    // Direct msiexec flag parity: check if first arg starts with '/' or '-'
    if let Some(first_os) = args_vec.get(1) {
        let first_str = first_os.to_string_lossy();
        if first_str.starts_with('/') || (first_str.starts_with('-') && first_str.len() == 2) {
            let str_args: Vec<String> = args_vec
                .get(1..)
                .unwrap_or_default()
                .iter()
                .map(|s| s.to_string_lossy().to_string())
                .collect();
            let msiexec_cmd = Cli {
                command: Commands::Msiexec(MsiexecArgs { raw_args: str_args }),
            };
            return match run(&msiexec_cmd) {
                Ok(msg) => {
                    println!("{msg}");
                    ExitCode::SUCCESS
                }
                Err(err) => {
                    eprintln!("Error: {err}");
                    ExitCode::FAILURE
                }
            };
        }
    }

    match Cli::try_parse_from(args_vec) {
        Ok(cli) => match run(&cli) {
            Ok(msg) => {
                println!("{msg}");
                ExitCode::SUCCESS
            }
            Err(err) => {
                eprintln!("Error: {err}");
                ExitCode::FAILURE
            }
        },
        Err(err) => {
            drop(err.print());
            if err.exit_code() == 0 {
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            }
        }
    }
}

/// Entry point of the MSI command-line application.
///
/// # Returns
///
/// Process [`ExitCode`] denoting execution status.
#[must_use = "process exit code must be handled"]
pub fn run_env() -> ExitCode {
    run_with_args(std::env::args_os())
}

/// WiX and msitools compatible tool implementations.
pub mod tools;

#[cfg(test)]
mod tests;
