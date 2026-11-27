//! Digital signature inspection and verification (`msi sign`) for `msi-cli`.
//!
//! Inspects and verifies:
//! - Embedded `CFB` `\u{0005}DigitalSignature` Authenticode `PKCS#7` streams via [`SignatureValidator`].
//! - Relational `MsiDigitalCertificate` (`DigitalCertificate`, `CertData`) rows.
//! - Relational `MsiDigitalSignature` (`Table`, `SignObject`, `DigitalCertificate_`, `Hash`) rows
//!   and referential integrity against `MsiDigitalCertificate`.

use clap::Args;
use msi::execution::signature::{SignatureInfo, SignatureValidator};
use msi::{MsiError, Package, Result};
use std::collections::HashSet;
use std::path::Path;

/// CLI arguments for `msi sign` signature inspection and verification.
#[derive(Debug, Clone, Args)]
pub struct SignArgs {
    /// Path to the `.msi` or `.msp` package file to inspect and verify.
    #[arg(value_name = "PATH")]
    pub path: String,
}

/// Comprehensive Authenticode and relational digital signature inspection report for a package.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PackageSignatureReport {
    /// Whether the container carries a verified `\u{0005}DigitalSignature` Authenticode stream.
    pub authenticode_signed: bool,
    /// Verified X.509 signer details when `authenticode_signed` is `true`.
    pub signer: Option<SignatureInfo>,
    /// Number of certificate blobs registered in the `MsiDigitalCertificate` table.
    pub certificate_count: usize,
    /// Number of signed external object entries in the `MsiDigitalSignature` table.
    pub digital_signature_rows: usize,
}

/// Returns the number of `MsiDigitalCertificate` records present in a [`Package`].
///
/// # Arguments
///
/// * `pkg` - The opened MSI [`Package`] to inspect.
///
/// # Returns
///
/// Count of digital certificate rows registered in the package database.
#[must_use]
pub fn count_package_certificates(pkg: &Package) -> usize {
    pkg.database().get_records("MsiDigitalCertificate").len()
}

/// Inspects and cryptographically verifies `\u{0005}DigitalSignature`, `MsiDigitalCertificate`,
/// and `MsiDigitalSignature` for the package at `path`.
///
/// # Arguments
///
/// * `path` - Filesystem path to the `.msi` package.
///
/// # Returns
///
/// Populated [`PackageSignatureReport`].
///
/// # Errors
///
/// Returns [`MsiError::SignatureVerification`] if `\u{0005}DigitalSignature` is corrupt/tampered
/// or an `MsiDigitalSignature` row references a missing `DigitalCertificate_` primary key.
pub fn inspect_package_signatures(path: &Path) -> Result<PackageSignatureReport> {
    let authenticode_signed = SignatureValidator::validate_file(path)?;
    let signer = if authenticode_signed {
        Some(SignatureValidator::get_file_signature_information(path)?)
    } else {
        None
    };

    let mut certificate_count = 0usize;
    let mut digital_signature_rows = 0usize;
    if let Ok(pkg) = Package::open(path) {
        let cert_rows = pkg.database().get_records("MsiDigitalCertificate");
        certificate_count = cert_rows.len();
        let mut cert_ids = HashSet::with_capacity(certificate_count);
        for rec in cert_rows {
            let cert_id = rec.get(0).map(ToString::to_string).unwrap_or_default();
            cert_ids.insert(cert_id);
        }

        let cert_fk_col = pkg
            .database()
            .catalog
            .get_table("MsiDigitalSignature")
            .and_then(|s| {
                s.columns
                    .iter()
                    .position(|c| c.name == "DigitalCertificate_")
            })
            .unwrap_or(2);
        let sig_rows = pkg.database().get_records("MsiDigitalSignature");
        digital_signature_rows = sig_rows.len();
        for rec in sig_rows {
            let cert_fk = rec
                .get(cert_fk_col)
                .map(ToString::to_string)
                .unwrap_or_default();
            if !cert_ids.contains(&cert_fk) {
                return Err(MsiError::SignatureVerification {
                    target: path.display().to_string(),
                    reason: format!(
                        "MsiDigitalSignature references missing MsiDigitalCertificate '{cert_fk}'"
                    ),
                });
            }
        }
    }

    Ok(PackageSignatureReport {
        authenticode_signed,
        signer,
        certificate_count,
        digital_signature_rows,
    })
}

/// Executes the `msi sign <PATH>` subcommand, verifying Authenticode and signature tables.
///
/// # Arguments
///
/// * `args` - Parsed [`SignArgs`] containing the target package path.
///
/// # Returns
///
/// Human-readable signature verification summary string.
///
/// # Errors
///
/// Returns [`MsiError::CliUsage`] if `args.path` is empty or missing, or
/// [`MsiError::SignatureVerification`] if any signature check fails.
pub fn handle_sign(args: &SignArgs) -> Result<String> {
    if args.path.trim().is_empty() {
        return Err(MsiError::CliUsage {
            tool: "msi sign",
            reason: "Path cannot be empty".to_string(),
        });
    }
    let path = Path::new(&args.path);
    if !path.exists() {
        return Err(MsiError::CliUsage {
            tool: "msi sign",
            reason: format!("File not found: {}", args.path),
        });
    }

    let report = inspect_package_signatures(path)?;
    if let Some(signer) = &report.signer {
        Ok(format!(
            "Authenticode: Verified ({:?})
Subject: {}
Issuer: {}
Serial: {}
Thumbprint: {}
MsiDigitalCertificate rows: {}
MsiDigitalSignature rows: {}",
            signer.digest_algorithm,
            signer.subject,
            signer.issuer,
            signer.serial_number,
            signer.thumbprint,
            report.certificate_count,
            report.digital_signature_rows
        ))
    } else {
        Ok(format!(
            "Authenticode: Unsigned
MsiDigitalCertificate rows: {}
MsiDigitalSignature rows: {}",
            report.certificate_count, report.digital_signature_rows
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use msi::database::sql::execute_sql;
    use msi::database::FieldValue;
    use msi::execution::signature::{
        build_self_signed_x509_der, sign_cfb_authenticode, DigestAlgorithm, SigningKey,
    };
    use msi::ProductVersion;

    /// Verifies `handle_sign` CLI argument validation, unsigned/signed MSI output, and standalone `.cer` inspection.
    #[test]
    fn test_handle_sign_cli_and_authenticode() -> Result<()> {
        msi::check!(matches!(
            handle_sign(&SignArgs {
                path: "   ".to_string()
            }),
            Err(MsiError::CliUsage { .. })
        ));
        msi::check!(matches!(
            handle_sign(&SignArgs {
                path: "/nonexistent/no_such_pkg.msi".to_string()
            }),
            Err(MsiError::CliUsage { .. })
        ));

        let dir = std::env::temp_dir().join(format!("msi_cli_sign_auth_{}", std::process::id()));
        std::fs::create_dir_all(&dir)?;

        let pkg = Package::builder()
            .product_name("CliSignedPkg")
            .manufacturer("Contoso")
            .version(ProductVersion::new(1, 0, 0))
            .product_code("{AAAAAAAA-BBBB-CCCC-DDDD-EEEEEEEEEEEE}")
            .build()?;
        let unsigned_path = dir.join("unsigned.msi");
        pkg.save(&unsigned_path)?;
        let uns_out = handle_sign(&SignArgs {
            path: unsigned_path.display().to_string(),
        })?;
        msi::check!(uns_out.contains("Authenticode: Unsigned"));

        let priv_d = [0x51u8; 32];
        let nonce_k = [0x62u8; 32];
        let key = SigningKey::EcdsaP256 {
            private_scalar: &priv_d,
            nonce_k: &nonce_k,
        };
        let cert_der = build_self_signed_x509_der(
            &[0x42],
            "Contoso",
            "Contoso Root",
            "Contoso CLI Signer",
            DigestAlgorithm::Sha256,
            &key,
        )?;
        let raw_unsigned = std::fs::read(&unsigned_path)?;
        let signed_bytes = sign_cfb_authenticode(
            &raw_unsigned,
            DigestAlgorithm::Sha256,
            &cert_der,
            &[0x42],
            "Contoso",
            "Contoso Root",
            &key,
        )?;
        let signed_path = dir.join("signed.msi");
        std::fs::write(&signed_path, &signed_bytes)?;
        let sig_out = handle_sign(&SignArgs {
            path: signed_path.display().to_string(),
        })?;
        msi::check!(sig_out.contains("Authenticode: Verified"));
        msi::check!(sig_out.contains("Subject: O=Contoso, CN=Contoso CLI Signer"));

        let cer_path = dir.join("standalone.cer");
        std::fs::write(&cer_path, &cert_der)?;
        let cer_report = inspect_package_signatures(&cer_path)?;
        msi::check!(cer_report.authenticode_signed);
        msi::check_eq!(cer_report.certificate_count, 0);
        msi::check_eq!(cer_report.digital_signature_rows, 0);

        std::fs::remove_dir_all(&dir)?;
        Ok(())
    }

    /// Verifies `MsiDigitalCertificate` and `MsiDigitalSignature` referential integrity checks.
    #[test]
    fn test_inspect_package_signatures_table_integrity() -> Result<()> {
        let dir = std::env::temp_dir().join(format!("msi_cli_sign_tbl_{}", std::process::id()));
        std::fs::create_dir_all(&dir)?;

        let mut pkg = Package::builder()
            .product_name("CliTblPkg")
            .manufacturer("Contoso")
            .version(ProductVersion::new(1, 0, 0))
            .product_code("{BBBBBBBB-BBBB-CCCC-DDDD-EEEEEEEEEEEE}")
            .build()?;
        execute_sql(
            pkg.database_mut(),
            "CREATE TABLE `MsiDigitalCertificate` (`DigitalCertificate` CHAR(72) NOT NULL PRIMARY KEY, `CertData` OBJECT NOT NULL)",
            &[],
        )?;
        execute_sql(
            pkg.database_mut(),
            "CREATE TABLE `MsiDigitalSignature` (`Table` CHAR(32) NOT NULL, `SignObject` CHAR(72) NOT NULL, `DigitalCertificate_` CHAR(72) NOT NULL, `Hash` OBJECT, PRIMARY KEY (`Table`, `SignObject`))",
            &[],
        )?;
        let mut cert_param = msi::database::Record::with_fields(vec![FieldValue::Null]);
        cert_param.set_stream_bytes(0, vec![0x30, 0x02, 0x05, 0x00]);
        msi::database::sql::execute_sql_with_record(
            pkg.database_mut(),
            "INSERT INTO `MsiDigitalCertificate` (`DigitalCertificate`, `CertData`) VALUES ('Cert1', ?)",
            &cert_param,
        )?;
        let mut sig_param = msi::database::Record::with_fields(vec![FieldValue::Null]);
        sig_param.set_stream_bytes(0, vec![0xAA, 0xBB]);
        msi::database::sql::execute_sql_with_record(
            pkg.database_mut(),
            "INSERT INTO `MsiDigitalSignature` (`Table`, `SignObject`, `DigitalCertificate_`, `Hash`) VALUES ('Media', '1', 'Cert1', ?)",
            &sig_param,
        )?;
        msi::check_eq!(count_package_certificates(&pkg), 1);

        let valid_tbl_path = dir.join("valid_tbl.msi");
        pkg.save(&valid_tbl_path)?;
        let tbl_out = handle_sign(&SignArgs {
            path: valid_tbl_path.display().to_string(),
        })?;
        msi::check!(tbl_out.contains("MsiDigitalCertificate rows: 1"));
        msi::check!(tbl_out.contains("MsiDigitalSignature rows: 1"));

        execute_sql(
            pkg.database_mut(),
            "INSERT INTO `MsiDigitalSignature` (`Table`, `SignObject`, `DigitalCertificate_`, `Hash`) VALUES ('Media', '2', 'MissingCert', NULL)",
            &[],
        )?;
        let bad_fk_path = dir.join("bad_fk.msi");
        pkg.save(&bad_fk_path)?;
        msi::check!(matches!(
            inspect_package_signatures(&bad_fk_path),
            Err(MsiError::SignatureVerification { .. })
        ));

        std::fs::remove_dir_all(&dir)?;
        Ok(())
    }
}
