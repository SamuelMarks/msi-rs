#![deny(missing_docs)]
#![deny(clippy::missing_docs_in_private_items)]
#![deny(clippy::unwrap_used)]
//! Thin binary shim for `msiexec` delegating to [`msi_cli::tools::msiexec`].

use std::process::ExitCode;

/// Entry point for the `msiexec` executable.
///
/// # Returns
///
/// Process [`ExitCode`] denoting execution status.
fn main() -> ExitCode {
    msi_cli::tools::msiexec::run_env()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Verifies that the `msiexec` binary shim delegates to [`msi_cli::tools::msiexec::run_env`].
    #[test]
    fn test_shim_main() {
        assert_ne!(main(), ExitCode::SUCCESS);
    }
}
