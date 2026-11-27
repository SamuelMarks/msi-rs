#![deny(missing_docs)]
#![deny(clippy::missing_docs_in_private_items)]
#![deny(clippy::unwrap_used)]
//! Thin binary entrypoint for the `msi` / `msi-cli` command-line application.

use std::process::ExitCode;

/// Entry point of the `msi-cli` command-line application.
///
/// # Returns
///
/// Process [`ExitCode`] denoting execution status.
fn main() -> ExitCode {
    msi_cli::run_env()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Verifies that the `msi-cli` binary entrypoint delegates to [`msi_cli::run_env`].
    #[test]
    fn test_main_entrypoint() {
        assert_eq!(main(), ExitCode::FAILURE);
    }
}
