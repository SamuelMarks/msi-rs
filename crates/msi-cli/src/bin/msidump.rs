#![deny(missing_docs)]
#![deny(clippy::missing_docs_in_private_items)]
#![deny(clippy::unwrap_used)]
//! Thin binary shim for `msidump` delegating to [`msi_cli::tools::msidump`].

/// Entry point for the `msidump` executable.
///
/// # Returns
///
/// `Ok(())` when dumping succeeds.
///
/// # Errors
///
/// Returns [`msi::MsiError`] if reading or decoding the MSI stream pool fails.
fn main() -> msi::Result<()> {
    msi_cli::tools::msidump::run_env()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Verifies that the `msidump` binary shim delegates to [`msi_cli::tools::msidump::run_env`].
    #[test]
    fn test_shim_main() {
        assert!(main().is_err());
    }
}
