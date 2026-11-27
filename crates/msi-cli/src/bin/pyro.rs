#![deny(missing_docs)]
#![deny(clippy::missing_docs_in_private_items)]
#![deny(clippy::unwrap_used)]
//! Thin binary shim for `pyro` delegating to [`msi_cli::tools::pyro`].

use std::process::ExitCode;

/// Entry point for the `pyro` executable.
///
/// # Returns
///
/// Process [`ExitCode`] denoting execution status.
fn main() -> ExitCode {
    msi_cli::tools::pyro::run_env()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Verifies that the `pyro` binary shim delegates to [`msi_cli::tools::pyro::run_env`].
    #[test]
    fn test_shim_main() {
        assert_eq!(main(), ExitCode::FAILURE);
    }
}
