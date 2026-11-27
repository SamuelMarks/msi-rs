#![deny(missing_docs)]
#![deny(clippy::missing_docs_in_private_items)]
#![deny(clippy::unwrap_used)]
//! Thin binary shim for `msidb` delegating to [`msi_cli::tools::msidb`].

use std::process::ExitCode;

/// Entry point for the `msidb` executable.
///
/// # Returns
///
/// Process [`ExitCode`] denoting execution status.
fn main() -> ExitCode {
    msi_cli::tools::msidb::run_env()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Verifies that the `msidb` binary shim delegates to [`msi_cli::tools::msidb::run_env`].
    #[test]
    fn test_shim_main() {
        std::hint::black_box(&main());
        assert_eq!(msi_cli::tools::msidb::run_app(&[]), ExitCode::SUCCESS);
    }
}
