//! Package creation (`create`) and metadata inspection (`info`) subcommand handlers.

use clap::Args;
use msi::{MsiError, Package, ProductVersion};
use std::path::Path;

/// Arguments for creating a new package.
/// The created package will be saved to disk as `{name}.msi`.
#[derive(Debug, Args)]
pub struct CreateArgs {
    /// Friendly product display name.
    #[arg(long)]
    pub name: String,

    /// Manufacturer or vendor name.
    #[arg(long)]
    pub manufacturer: String,

    /// Product release version (e.g. 1.0.0).
    #[arg(long)]
    pub version: String,

    /// Unique GUID product code.
    #[arg(long)]
    pub product_code: String,
}

/// Arguments for inspecting an existing package.
#[derive(Debug, Args)]
pub struct InfoArgs {
    /// Path to the MSI file to inspect.
    #[arg(value_name = "PATH")]
    pub path: String,
}

/// Handles the `create` command using default package architecture and installer version.
///
/// Builds a new package in memory and writes it to disk as `{args.name}.msi`.
///
/// # Arguments
///
/// * `args` - Parsed [`CreateArgs`] (`name`, `manufacturer`, `version`, `product_code`).
///
/// # Returns
///
/// Summary message naming the created product, version, manufacturer, and output `.msi` path.
///
/// # Errors
///
/// Returns [`MsiError`] if version parsing, package construction, or disk persistence fails.
pub fn handle_create(args: &CreateArgs) -> Result<String, MsiError> {
    handle_create_with_arch(args, None, None)
}

/// Handles the `create` command with optional explicit target architecture and installer version.
///
/// # Arguments
///
/// * `args` - Creation arguments (`name`, `manufacturer`, `version`, `product_code`).
/// * `arch` - Optional target architecture string (e.g., `"x86"`, `"x64"`, `"arm64"`).
/// * `installer_version` - Optional explicit `PID_PAGECOUNT` installer version.
///
/// # Returns
///
/// `Ok` containing the formatted summary string, or an [`MsiError`] on failure.
///
/// # Errors
///
/// Returns [`MsiError`] if the architecture, version, or package creation fails.
pub fn handle_create_with_arch(
    args: &CreateArgs,
    arch: Option<&str>,
    installer_version: Option<i32>,
) -> Result<String, MsiError> {
    let version = ProductVersion::parse(&args.version)?;
    let mut builder = Package::builder()
        .product_name(&args.name)
        .manufacturer(&args.manufacturer)
        .version(version)
        .product_code(&args.product_code);
    if let Some(arch_str) = arch {
        let parsed_arch = msi::Architecture::parse(arch_str)?;
        builder = builder.architecture(parsed_arch);
    }
    if let Some(iv) = installer_version {
        builder = builder.installer_version(iv);
    }
    let pkg = builder.build()?;

    let output_path = format!("{}.msi", args.name);
    pkg.save(&output_path)?;

    Ok(format!(
        "Created package configuration for '{}' v{} by {} at {}",
        pkg.metadata().product_name(),
        pkg.metadata().version(),
        pkg.metadata().manufacturer(),
        output_path
    ))
}

/// Handles the `info` command, reporting package metadata, template, and Authenticode status.
///
/// # Arguments
///
/// * `args` - Parsed [`InfoArgs`] containing the target `.msi` file path.
///
/// # Returns
///
/// Multi-line package summary string including product metadata and Authenticode verification state.
///
/// # Errors
///
/// Returns [`MsiError::CliUsage`] if `args.path` is empty or does not exist on disk.
pub fn handle_info(args: &InfoArgs) -> Result<String, MsiError> {
    if args.path.trim().is_empty() {
        return Err(MsiError::CliUsage {
            tool: "msi info",
            reason: "Path cannot be empty".to_string(),
        });
    }
    if !Path::new(&args.path).exists() {
        return Err(MsiError::CliUsage {
            tool: "msi info",
            reason: format!("File not found: {}", args.path),
        });
    }
    if let Ok(pkg) = Package::open(&args.path) {
        let tmpl = pkg.summary_info().template_summary();
        let arch = tmpl
            .as_ref()
            .map_or(msi::Architecture::X86, |t| t.architecture);
        let template_str = pkg
            .summary_info()
            .template
            .as_deref()
            .unwrap_or("Intel;1033");
        let inst_ver = pkg.summary_info().page_count.unwrap_or(200);
        let sig_status =
            match crate::commands::sign::inspect_package_signatures(Path::new(&args.path)) {
                Ok(rep) if rep.authenticode_signed => "Verified",
                Ok(_) => "Unsigned",
                Err(_) => "Invalid",
            };
        let cert_rows = crate::commands::sign::count_package_certificates(&pkg);
        return Ok(format!(
            "Package: {}
Version: {}
Manufacturer: {}
ProductCode: {}
Architecture: {} ({})
Template: {}
InstallerVersion: {}
Authenticode: {}
DigitalCertificates: {}",
            pkg.metadata().product_name(),
            pkg.metadata().version(),
            pkg.metadata().manufacturer(),
            pkg.metadata().product_code(),
            arch.as_wix_str(),
            arch.bitness(),
            template_str,
            inst_ver,
            sig_status,
            cert_rows
        ));
    }
    Ok(format!("Inspecting package: {}", args.path))
}

/// Formats an [`msi::MsiError`] as its human-readable [`Display`](std::fmt::Display) string.
///
/// # Arguments
///
/// * `err` - Error instance produced by an MSI CLI command handler.
///
/// # Returns
///
/// Formatted diagnostic message string for `err`.
#[must_use]
pub fn err_to_string(err: MsiError) -> String {
    let s = err.to_string();
    drop(err);
    s
}

#[cfg(test)]
mod tests {
    use super::*;
    use msi::database::sql::execute_sql;
    use msi::execution::signature::{
        build_self_signed_x509_der, sign_cfb_authenticode, DigestAlgorithm, SigningKey,
    };

    /// Verifies `handle_info` reports `Verified`, `Unsigned`, and `Invalid` Authenticode states.
    #[test]
    fn test_handle_info_signature_states() -> msi::Result<()> {
        let dir = std::env::temp_dir().join(format!("msi_cli_info_sig_{}", std::process::id()));
        std::fs::create_dir_all(&dir)?;

        let mut pkg = Package::builder()
            .product_name("InfoSigPkg")
            .manufacturer("Contoso")
            .version(ProductVersion::new(1, 2, 0))
            .product_code("{12345678-1234-1234-1234-1234567890AB}")
            .build()?;
        let base_path = dir.join("base.msi");
        pkg.save(&base_path)?;
        let uns_info = handle_info(&InfoArgs {
            path: base_path.display().to_string(),
        })?;
        msi::check!(uns_info.contains("Authenticode: Unsigned"));

        let priv_d = [0x22u8; 32];
        let nonce_k = [0x33u8; 32];
        let key = SigningKey::EcdsaP256 {
            private_scalar: &priv_d,
            nonce_k: &nonce_k,
        };
        let cert_der = build_self_signed_x509_der(
            &[0x09],
            "Contoso",
            "Contoso Root",
            "Contoso Info Signer",
            DigestAlgorithm::Sha256,
            &key,
        )?;
        let raw_base = std::fs::read(&base_path)?;
        let signed_bytes = sign_cfb_authenticode(
            &raw_base,
            DigestAlgorithm::Sha256,
            &cert_der,
            &[0x09],
            "Contoso",
            "Contoso Root",
            &key,
        )?;
        let signed_path = dir.join("signed.msi");
        std::fs::write(&signed_path, &signed_bytes)?;
        let ver_info = handle_info(&InfoArgs {
            path: signed_path.display().to_string(),
        })?;
        msi::check!(ver_info.contains("Authenticode: Verified"));

        execute_sql(
            pkg.database_mut(),
            "CREATE TABLE `MsiDigitalSignature` (`Table` CHAR(32) NOT NULL, `SignObject` CHAR(72) NOT NULL, `DigitalCertificate_` CHAR(72) NOT NULL, `Hash` OBJECT, PRIMARY KEY (`Table`, `SignObject`))",
            &[],
        )?;
        execute_sql(
            pkg.database_mut(),
            "INSERT INTO `MsiDigitalSignature` (`Table`, `SignObject`, `DigitalCertificate_`, `Hash`) VALUES ('Media', '1', 'Missing', NULL)",
            &[],
        )?;
        let invalid_path = dir.join("invalid_sig.msi");
        pkg.save(&invalid_path)?;
        let inv_info = handle_info(&InfoArgs {
            path: invalid_path.display().to_string(),
        })?;
        msi::check!(inv_info.contains("Authenticode: Invalid"));

        std::fs::remove_dir_all(&dir)?;
        Ok(())
    }
}
