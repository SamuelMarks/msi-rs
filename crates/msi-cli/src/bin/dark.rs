#![deny(missing_docs)]
#![deny(clippy::missing_docs_in_private_items)]
#![deny(clippy::unwrap_used)]
//! Thin binary shim for `dark` delegating to [`msi_cli::tools::dark`].

use std::process::ExitCode;

/// Entry point for the `dark` executable.
///
/// # Returns
///
/// Process [`ExitCode`] denoting execution status.
fn main() -> ExitCode {
    msi_cli::tools::dark::run_env()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Verifies that the `dark` binary shim delegates to [`msi_cli::tools::dark::run_env`].
    #[test]
    fn test_shim_main() {
        assert_eq!(main(), ExitCode::FAILURE);
    }
}
