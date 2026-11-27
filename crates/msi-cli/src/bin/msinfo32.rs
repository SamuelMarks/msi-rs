#![deny(missing_docs)]
#![deny(clippy::missing_docs_in_private_items)]
#![deny(clippy::unwrap_used)]
//! Thin binary shim for `msinfo32` delegating to [`msi_cli::tools::msinfo32`].

use std::process::ExitCode;

/// Entry point for the `msinfo32` executable.
///
/// # Returns
///
/// Process [`ExitCode`] denoting execution status.
fn main() -> ExitCode {
    msi_cli::tools::msinfo32::run_env()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Verifies that the `msinfo32` binary shim delegates to [`msi_cli::tools::msinfo32`].
    #[test]
    fn test_shim_main() {
        std::hint::black_box(&main());
        assert_eq!(msi_cli::tools::msinfo32::run_app(&[]), ExitCode::SUCCESS);
    }
}
