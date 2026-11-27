//! Authenticode `PKCS#7` & `X.509` Digital Signature Verification and Signing.
//!
//! Implements `[MS-OSHARED]` Section 2.3.2.3 Compound File Binary (`CFB`) Authenticode
//! hashing (excluding `\u{0005}DigitalSignature` and `\u{0005}MsiDigitalSignatureEx`),
//! `ASN.1 DER` `PKCS#7` `SignedData` (`1.2.840.113549.1.7.2`) and `SpcIndirectDataContent`
//! (`1.3.6.1.4.1.311.2.1.4`) verification, real `X.509` `Subject`/`Issuer`/`Serial`/`Thumbprint`
//! extraction, and cryptographic `RSA` `PKCS#1 v1.5` and `NIST P-256` `ECDSA` verification.

pub mod crypto;
pub mod der;
#[cfg(test)]
mod tests;

use crate::cfb::{
    compare_cfb_names, CfbReader, CfbStorage, CfbWriter, DirectoryEntry, ObjectType, StreamId,
    CFB_SIGNATURE, DIGITAL_SIGNATURE_STREAM,
};
use crate::error::{MsiError, Result};
pub use crate::execution::signature::crypto::{
    compute_sha256, format_upper_hex, sign_ecdsa_p256_with_nonce, sign_rsa_pkcs1_v15,
    verify_ecdsa_p256, verify_rsa_pkcs1_v15, DigestAlgorithm,
};
use crate::execution::signature::der::{
    der_encode_tlv, der_encode_uint, parse_and_verify_authenticode_pkcs7, parse_x509_certificate,
    verify_signature_with_key, ParsedCertificate,
};
use std::collections::HashSet;
use std::fs;
use std::path::Path;

/// Extended Windows Installer digital signature metadata stream excluded from Authenticode hashing.
pub const MSI_DIGITAL_SIGNATURE_EX_STREAM: &str = "\u{0005}MsiDigitalSignatureEx";

/// Extracted and cryptographically verified `X.509` / Authenticode signature metadata.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SignatureInfo {
    /// Subject Distinguished Name extracted from `TBSCertificate.subject`.
    pub subject: String,
    /// Issuer Distinguished Name extracted from `TBSCertificate.issuer`.
    pub issuer: String,
    /// Uppercase hexadecimal certificate serial number from `TBSCertificate.serialNumber`.
    pub serial_number: String,
    /// 40-character uppercase `SHA-1` thumbprint of the raw `DER` `X.509` certificate.
    pub thumbprint: String,
    /// Verified [`DigestAlgorithm`] protecting the signed container or certificate.
    pub digest_algorithm: DigestAlgorithm,
    /// Raw `ASN.1 DER` `X.509` signer certificate bytes.
    pub cert_data: Vec<u8>,
}

impl SignatureInfo {
    /// Constructs a [`SignatureInfo`] from a verified [`ParsedCertificate`] and [`DigestAlgorithm`].
    ///
    /// # Arguments
    ///
    /// * `cert` - Parsed and verified `X.509` certificate.
    /// * `digest_algorithm` - Verified [`DigestAlgorithm`].
    ///
    /// # Returns
    ///
    /// Populated [`SignatureInfo`].
    fn from_parsed(cert: ParsedCertificate, digest_algorithm: DigestAlgorithm) -> Self {
        Self {
            subject: cert.subject,
            issuer: cert.issuer,
            serial_number: cert.serial_number,
            thumbprint: cert.thumbprint,
            digest_algorithm,
            cert_data: cert.raw_der,
        }
    }
}

/// Computes the `[MS-OSHARED]` Section 2.3.2.3 Authenticode digest of a `CFB` container.
///
/// Traverses storage hierarchies starting at `Root Entry` in canonical `[MS-CFB]`
/// `compare_cfb_names` order, hashing stream payloads and storage `CLSID`s while excluding
/// `\u{0005}DigitalSignature` and `\u{0005}MsiDigitalSignatureEx`.
///
/// # Arguments
///
/// * `reader` - Opened [`CfbReader`] over the `.msi`, `.msp`, or `.mst` container.
/// * `alg` - [`DigestAlgorithm`] (`Sha1` or `Sha256`) to compute.
///
/// # Returns
///
/// Computed 20-byte or 32-byte Authenticode container digest.
///
/// # Errors
///
/// Returns [`MsiError`] if the `CFB` root entry is missing or a stream sector chain is corrupt.
pub fn compute_cfb_authenticode_digest(
    reader: &CfbReader,
    alg: DigestAlgorithm,
) -> Result<Vec<u8>> {
    let root = crate::error::slice_get(reader.entries(), 0)?;
    let mut hash_input = Vec::new();
    let mut visited_storages = HashSet::new();
    visited_storages.insert(0u32);
    append_storage_authenticode_bytes(reader, root, &mut visited_storages, &mut hash_input)?;
    Ok(alg.compute(&hash_input))
}

/// Appends canonical `[MS-OSHARED]` child stream/storage bytes plus `storage.clsid()` into `out`.
///
/// # Arguments
///
/// * `reader` - Opened [`CfbReader`].
/// * `storage` - Parent `Root` or `Storage` [`DirectoryEntry`].
/// * `visited_storages` - Cycle guard set of visited directory entry indices.
/// * `out` - Accumulator receiving canonical stream data and `CLSID` bytes.
///
/// # Errors
///
/// Returns [`MsiError`] if reading any child stream fails.
fn append_storage_authenticode_bytes(
    reader: &CfbReader,
    storage: &DirectoryEntry,
    visited_storages: &mut HashSet<u32>,
    out: &mut Vec<u8>,
) -> Result<()> {
    let entries = reader.entries();
    let mut children = Vec::new();
    let mut sibling_visited = HashSet::new();
    collect_rb_siblings(
        entries,
        storage.child(),
        &mut sibling_visited,
        &mut children,
    );
    children.sort_by(|&(_, lhs), &(_, rhs)| compare_cfb_names(lhs.name(), rhs.name()));

    for (entry_id, entry) in children {
        let name = entry.name();
        if name == DIGITAL_SIGNATURE_STREAM || name == MSI_DIGITAL_SIGNATURE_EX_STREAM {
            continue;
        }
        match entry.object_type() {
            ObjectType::Stream => {
                let data = reader.read_stream_from_entry(entry)?;
                out.extend_from_slice(&data);
            }
            ObjectType::Storage => {
                if visited_storages.insert(entry_id) {
                    append_storage_authenticode_bytes(reader, entry, visited_storages, out)?;
                }
            }
            ObjectType::Unknown | ObjectType::Root => {}
        }
    }
    out.extend_from_slice(storage.clsid());
    Ok(())
}

/// Collects all nodes in a `CFB` red-black sibling tree rooted at `node_id`.
///
/// # Arguments
///
/// * `entries` - Complete `CFB` directory table slice.
/// * `node_id` - Root [`StreamId`] of the sibling red-black tree.
/// * `visited` - Cycle guard tracking visited sibling [`StreamId`] values.
/// * `out` - Output vector receiving `(entry_index, &DirectoryEntry)` pairs.
pub(crate) fn collect_rb_siblings<'a>(
    entries: &'a [DirectoryEntry],
    node_id: StreamId,
    visited: &mut HashSet<u32>,
    out: &mut Vec<(u32, &'a DirectoryEntry)>,
) {
    if !node_id.is_valid() || !visited.insert(node_id.as_u32()) {
        return;
    }
    let Some(entry) = entries.get(node_id.as_u32() as usize) else {
        return;
    };
    collect_rb_siblings(entries, entry.left_sibling(), visited, out);
    out.push((node_id.as_u32(), entry));
    collect_rb_siblings(entries, entry.right_sibling(), visited, out);
}

/// Validator and extractor for Authenticode `PKCS#7` and `X.509` digital signatures.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SignatureValidator;

impl SignatureValidator {
    /// Validates the Authenticode signature of an in-memory container or `DER` payload.
    ///
    /// - For `CFB` containers (`.msi`, `.msp`, `.mst`): returns `Ok(false)` when `\u{0005}DigitalSignature`
    ///   is absent, `Ok(true)` when the `PKCS#7` signature AND `CFB` Authenticode digest verify, or
    ///   `Err(MsiError::SignatureVerification)` if the container, digest, or signature is tampered/corrupt.
    /// - For standalone `ASN.1 DER` `PKCS#7` `SignedData` or self-signed `X.509` `Certificate` blobs:
    ///   verifies structure and cryptographic signature, returning `Ok(true)` or `Err`.
    /// - For any other unsigned file bytes (including empty files or unsigned `.cab` archives):
    ///   returns `Ok(false)`.
    ///
    /// # Arguments
    ///
    /// * `bytes` - Raw file bytes to inspect.
    /// * `target` - Diagnostic path or stream identifier for error reporting.
    ///
    /// # Returns
    ///
    /// `Ok(true)` if cryptographically signed and intact, `Ok(false)` if unsigned.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::SignatureVerification`] if a present signature or `CFB` container is corrupt or tampered.
    pub fn validate_bytes(bytes: &[u8], target: &str) -> Result<bool> {
        if bytes.starts_with(&CFB_SIGNATURE) {
            let reader = CfbReader::new(bytes).map_err(|err| MsiError::SignatureVerification {
                target: target.to_string(),
                reason: format!("Corrupt CFB container header or FAT: {err}"),
            })?;
            if reader.find_entry(DIGITAL_SIGNATURE_STREAM).is_err() {
                return Ok(false);
            }
            let _info = verify_cfb_reader(&reader, target)?;
            return Ok(true);
        }

        if bytes.first() == Some(&0x30) {
            let _info = verify_der_blob(bytes, target)?;
            return Ok(true);
        }

        Ok(false)
    }

    /// Validates the Authenticode signature of an `.msi`, `.msp`, `.cab`, or `.der` file on disk.
    ///
    /// # Arguments
    ///
    /// * `path` - Filesystem path to the candidate signed file.
    ///
    /// # Returns
    ///
    /// `Ok(true)` if signed and cryptographically valid, `Ok(false)` if unsigned.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::Io`] if reading `path` fails, or [`MsiError::SignatureVerification`]
    /// if the signature or container bytes are corrupt or tampered.
    pub fn validate_file(path: &Path) -> Result<bool> {
        let bytes = fs::read(path)?;
        Self::validate_bytes(&bytes, &path.display().to_string())
    }

    /// Extracts and cryptographically verifies [`SignatureInfo`] from an in-memory container or `DER` blob.
    ///
    /// # Arguments
    ///
    /// * `bytes` - Raw `.msi` `CFB`, `PKCS#7` `SignedData`, or `X.509` `DER` bytes.
    /// * `target` - Diagnostic path or stream identifier for error reporting.
    ///
    /// # Returns
    ///
    /// Verified [`SignatureInfo`] with real `subject`, `issuer`, `serial_number`, `thumbprint`, and `cert_data`.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::SignatureVerification`] if the payload is unsigned, tampered, or invalid.
    pub fn extract_signature_from_bytes(bytes: &[u8], target: &str) -> Result<SignatureInfo> {
        if bytes.starts_with(&CFB_SIGNATURE) {
            let reader = CfbReader::new(bytes).map_err(|err| MsiError::SignatureVerification {
                target: target.to_string(),
                reason: format!("Corrupt CFB container header or FAT: {err}"),
            })?;
            return verify_cfb_reader(&reader, target);
        }

        if bytes.first() == Some(&0x30) {
            return verify_der_blob(bytes, target);
        }

        Err(MsiError::SignatureVerification {
            target: target.to_string(),
            reason: "File is unsigned".to_string(),
        })
    }

    /// Maps to Win32 `MsiGetFileSignatureInformation`: verifies `path` and returns its [`SignatureInfo`].
    ///
    /// # Arguments
    ///
    /// * `path` - Filesystem path to the signed `.msi` or `DER` certificate/signature file.
    ///
    /// # Returns
    ///
    /// Verified [`SignatureInfo`] extracted from the signer certificate.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::Io`] if reading `path` fails, or [`MsiError::SignatureVerification`]
    /// if the file is unsigned or fails Authenticode digest/signature verification.
    pub fn get_file_signature_information(path: &Path) -> Result<SignatureInfo> {
        let bytes = fs::read(path)?;
        Self::extract_signature_from_bytes(&bytes, &path.display().to_string())
    }
}

/// Verifies `\u{0005}DigitalSignature` inside `reader` against [`compute_cfb_authenticode_digest`].
///
/// # Arguments
///
/// * `reader` - Opened [`CfbReader`].
/// * `target` - Target file label for error reporting.
///
/// # Returns
///
/// Verified [`SignatureInfo`].
///
/// # Errors
///
/// Returns [`MsiError::SignatureVerification`] if `\u{0005}DigitalSignature` is missing, malformed, or mismatched.
fn verify_cfb_reader(reader: &CfbReader, target: &str) -> Result<SignatureInfo> {
    let sig_stream = reader.read_stream(DIGITAL_SIGNATURE_STREAM).map_err(|_| {
        MsiError::SignatureVerification {
            target: target.to_string(),
            reason: "CFB container is unsigned (missing DigitalSignature stream)".to_string(),
        }
    })?;
    let parsed = parse_and_verify_authenticode_pkcs7(&sig_stream, target)?;
    let actual_digest = compute_cfb_authenticode_digest(reader, parsed.digest_algorithm)?;
    if actual_digest != parsed.authenticode_digest {
        return Err(MsiError::SignatureVerification {
            target: target.to_string(),
            reason: "CFB Authenticode digest mismatch: container was modified after signing"
                .to_string(),
        });
    }
    Ok(SignatureInfo::from_parsed(
        parsed.signer_cert,
        parsed.digest_algorithm,
    ))
}

/// Verifies either a standalone `PKCS#7` `SignedData` Authenticode blob or a self-signed `X.509` `DER` certificate.
///
/// # Arguments
///
/// * `bytes` - Raw `ASN.1 DER` bytes starting with `0x30`.
/// * `target` - Target file label for error reporting.
///
/// # Returns
///
/// Verified [`SignatureInfo`].
///
/// # Errors
///
/// Returns [`MsiError::SignatureVerification`] if parsing or cryptographic verification fails.
fn verify_der_blob(bytes: &[u8], target: &str) -> Result<SignatureInfo> {
    if let Ok(parsed) = parse_and_verify_authenticode_pkcs7(bytes, target) {
        return Ok(SignatureInfo::from_parsed(
            parsed.signer_cert,
            parsed.digest_algorithm,
        ));
    }
    let (cert, rem) = parse_x509_certificate(bytes, target)?;
    if !rem.is_empty() {
        return Err(MsiError::SignatureVerification {
            target: target.to_string(),
            reason: "Unexpected trailing bytes after X.509 DER certificate".to_string(),
        });
    }
    let Some(alg) = DigestAlgorithm::from_oid(&cert.sig_alg_oid) else {
        return Err(MsiError::SignatureVerification {
            target: target.to_string(),
            reason: format!(
                "Unsupported certificate signature OID '{}'",
                cert.sig_alg_oid
            ),
        });
    };
    verify_signature_with_key(
        &cert.public_key,
        alg,
        &cert.sig_bytes,
        &cert.tbs_der,
        target,
    )?;
    Ok(SignatureInfo::from_parsed(cert, alg))
}

/// Signing key parameters for constructing `X.509` certificates and Authenticode `PKCS#7` signatures.
#[derive(Debug, Clone)]
pub enum SigningKey<'a> {
    /// `RSA` signing key (`modulus`, `public_exp`, `private_exp`).
    Rsa {
        /// Big-endian modulus `n` (>= 64 bytes).
        modulus: &'a [u8],
        /// Big-endian public exponent `e` (e.g. `&[0x01, 0x00, 0x01]`).
        public_exp: &'a [u8],
        /// Big-endian private exponent `d`.
        private_exp: &'a [u8],
    },
    /// `NIST P-256` `ECDSA` signing key (`private_scalar`, `nonce_k`).
    EcdsaP256 {
        /// 32-byte private key scalar `d`.
        private_scalar: &'a [u8; 32],
        /// 32-byte deterministic signing nonce `k`.
        nonce_k: &'a [u8; 32],
    },
}

/// Encodes an `X.509` `Name` (`RDNSequence`) containing `O=<org>` and `CN=<common_name>`.
///
/// # Arguments
///
/// * `org` - Organization (`O`, `2.5.4.10`) UTF-8 string.
/// * `common_name` - Common Name (`CN`, `2.5.4.3`) UTF-8 string.
///
/// # Returns
///
/// `ASN.1 DER` `SEQUENCE` (`0x30`) encoding the two-attribute `RDNSequence`.
fn encode_x509_dn(org: &str, common_name: &str) -> Vec<u8> {
    let encode_rdn = |oid_bytes: &[u8], val: &str| -> Vec<u8> {
        let mut atv = der_encode_tlv(0x06, oid_bytes);
        atv.extend_from_slice(&der_encode_tlv(0x0C, val.as_bytes()));
        let seq = der_encode_tlv(0x30, &atv);
        der_encode_tlv(0x31, &seq)
    };
    let mut rdns = encode_rdn(&[0x55, 0x04, 0x0A], org);
    rdns.extend_from_slice(&encode_rdn(&[0x55, 0x04, 0x03], common_name));
    der_encode_tlv(0x30, &rdns)
}

/// Builds a self-signed `ASN.1 DER` `X.509` v3 `Certificate` for `subject_cn` / `issuer_cn`.
///
/// # Arguments
///
/// * `serial` - Positive serial number bytes.
/// * `org` - Organization name (`O`).
/// * `issuer_cn` - Issuer Common Name (`CN`).
/// * `subject_cn` - Subject Common Name (`CN`).
/// * `alg` - [`DigestAlgorithm`] (`Sha1` or `Sha256`).
/// * `key` - [`SigningKey`] (`Rsa` or `EcdsaP256`).
///
/// # Returns
///
/// Complete `DER`-encoded `X.509` `Certificate` bytes.
///
/// # Errors
///
/// Returns [`MsiError::SignatureVerification`] if the key parameters cannot produce a valid signature.
pub fn build_self_signed_x509_der(
    serial: &[u8],
    org: &str,
    issuer_cn: &str,
    subject_cn: &str,
    alg: DigestAlgorithm,
    key: &SigningKey<'_>,
) -> Result<Vec<u8>> {
    let (sig_alg_tlv, spki_tlv) = encode_key_alg_and_spki(alg, key)?;

    let version_tlv = der_encode_tlv(0xA0, &der_encode_uint(&[0x02]));
    let serial_tlv = der_encode_uint(serial);
    let issuer_tlv = encode_x509_dn(org, issuer_cn);
    let subject_tlv = encode_x509_dn(org, subject_cn);
    let mut validity_inner = der_encode_tlv(0x17, b"260101000000Z");
    validity_inner.extend_from_slice(&der_encode_tlv(0x17, b"360101000000Z"));
    let validity_tlv = der_encode_tlv(0x30, &validity_inner);

    let mut tbs_body = Vec::new();
    tbs_body.extend_from_slice(&version_tlv);
    tbs_body.extend_from_slice(&serial_tlv);
    tbs_body.extend_from_slice(&sig_alg_tlv);
    tbs_body.extend_from_slice(&issuer_tlv);
    tbs_body.extend_from_slice(&validity_tlv);
    tbs_body.extend_from_slice(&subject_tlv);
    tbs_body.extend_from_slice(&spki_tlv);
    let tbs_tlv = der_encode_tlv(0x30, &tbs_body);

    let raw_sig = sign_payload(&tbs_tlv, alg, key)?;
    let mut bit_str_body = Vec::with_capacity(raw_sig.len().saturating_add(1));
    bit_str_body.push(0x00);
    bit_str_body.extend_from_slice(&raw_sig);
    let sig_bit_str = der_encode_tlv(0x03, &bit_str_body);

    let mut cert_body = tbs_tlv;
    cert_body.extend_from_slice(&sig_alg_tlv);
    cert_body.extend_from_slice(&sig_bit_str);
    Ok(der_encode_tlv(0x30, &cert_body))
}

/// Encodes `(signatureAlgorithm TLV, SubjectPublicKeyInfo TLV)` for `key` and `alg`.
///
/// # Arguments
///
/// * `alg` - [`DigestAlgorithm`].
/// * `key` - [`SigningKey`].
///
/// # Returns
///
/// Tuple `(sig_alg_der, spki_der)`.
///
/// # Errors
///
/// Returns [`MsiError::SignatureVerification`] if `ECDSA` point derivation fails.
fn encode_key_alg_and_spki(
    alg: DigestAlgorithm,
    key: &SigningKey<'_>,
) -> Result<(Vec<u8>, Vec<u8>)> {
    match key {
        SigningKey::Rsa {
            modulus,
            public_exp,
            ..
        } => {
            let sig_oid = match alg {
                DigestAlgorithm::Sha1 => {
                    &[0x2A, 0x86, 0x48, 0x86, 0xF7, 0x0D, 0x01, 0x01, 0x05][..]
                }
                DigestAlgorithm::Sha256 => {
                    &[0x2A, 0x86, 0x48, 0x86, 0xF7, 0x0D, 0x01, 0x01, 0x0B][..]
                }
            };
            let mut sig_alg_inner = der_encode_tlv(0x06, sig_oid);
            sig_alg_inner.extend_from_slice(&[0x05, 0x00]);
            let sig_alg_tlv = der_encode_tlv(0x30, &sig_alg_inner);

            let mut rsa_pk_inner = der_encode_uint(modulus);
            rsa_pk_inner.extend_from_slice(&der_encode_uint(public_exp));
            let rsa_pk_seq = der_encode_tlv(0x30, &rsa_pk_inner);
            let mut bit_body = vec![0x00];
            bit_body.extend_from_slice(&rsa_pk_seq);

            let mut rsa_alg_inner = der_encode_tlv(
                0x06,
                &[0x2A, 0x86, 0x48, 0x86, 0xF7, 0x0D, 0x01, 0x01, 0x01],
            );
            rsa_alg_inner.extend_from_slice(&[0x05, 0x00]);
            let mut spki_inner = der_encode_tlv(0x30, &rsa_alg_inner);
            spki_inner.extend_from_slice(&der_encode_tlv(0x03, &bit_body));
            Ok((sig_alg_tlv, der_encode_tlv(0x30, &spki_inner)))
        }
        SigningKey::EcdsaP256 {
            private_scalar,
            nonce_k,
        } => {
            let (pub_pt, _, _) =
                sign_ecdsa_p256_with_nonce(private_scalar, nonce_k, DigestAlgorithm::Sha256, b"k")
                    .ok_or_else(|| MsiError::SignatureVerification {
                        target: "ECDSA".to_string(),
                        reason: "Invalid P-256 signing scalar or nonce".to_string(),
                    })?;
            let sig_alg_tlv = der_encode_tlv(
                0x30,
                &der_encode_tlv(0x06, &[0x2A, 0x86, 0x48, 0xCE, 0x3D, 0x04, 0x03, 0x02]),
            );
            let mut ec_alg_inner =
                der_encode_tlv(0x06, &[0x2A, 0x86, 0x48, 0xCE, 0x3D, 0x02, 0x01]);
            ec_alg_inner.extend_from_slice(&der_encode_tlv(
                0x06,
                &[0x2A, 0x86, 0x48, 0xCE, 0x3D, 0x03, 0x01, 0x07],
            ));
            let mut bit_body = vec![0x00];
            bit_body.extend_from_slice(&pub_pt);
            let mut spki_inner = der_encode_tlv(0x30, &ec_alg_inner);
            spki_inner.extend_from_slice(&der_encode_tlv(0x03, &bit_body));
            Ok((sig_alg_tlv, der_encode_tlv(0x30, &spki_inner)))
        }
    }
}

/// Signs `payload` using `key` and `alg`, returning raw `RSA` bytes or `DER` `ECDSA-Sig-Value`.
///
/// # Arguments
///
/// * `payload` - Exact `DER` payload bytes to sign.
/// * `alg` - [`DigestAlgorithm`].
/// * `key` - [`SigningKey`].
///
/// # Returns
///
/// Encoded signature bytes.
///
/// # Errors
///
/// Returns [`MsiError::SignatureVerification`] if signing fails.
fn sign_payload(payload: &[u8], alg: DigestAlgorithm, key: &SigningKey<'_>) -> Result<Vec<u8>> {
    match key {
        SigningKey::Rsa {
            modulus,
            private_exp,
            ..
        } => sign_rsa_pkcs1_v15(modulus, private_exp, alg, payload).ok_or_else(|| {
            MsiError::SignatureVerification {
                target: "RSA".to_string(),
                reason: "RSA modulus too short for PKCS#1 v1.5 block".to_string(),
            }
        }),
        SigningKey::EcdsaP256 {
            private_scalar,
            nonce_k,
        } => {
            let (_, r_bytes, s_bytes) =
                sign_ecdsa_p256_with_nonce(private_scalar, nonce_k, alg, payload).ok_or_else(
                    || MsiError::SignatureVerification {
                        target: "ECDSA".to_string(),
                        reason: "ECDSA P-256 signing produced zero component".to_string(),
                    },
                )?;
            let mut seq_inner = der_encode_uint(&r_bytes);
            seq_inner.extend_from_slice(&der_encode_uint(&s_bytes));
            Ok(der_encode_tlv(0x30, &seq_inner))
        }
    }
}

/// Builds a complete Authenticode `PKCS#7` `SignedData` (`1.2.840.113549.1.7.2`) `DER` signature.
///
/// Encapsulates `SpcIndirectDataContent` (`1.3.6.1.4.1.311.2.1.4`) over `authenticode_digest`,
/// embeds `cert_der`, attaches `PKCS#9` `messageDigest` `authenticatedAttributes`, and signs!
///
/// # Arguments
///
/// * `authenticode_digest` - Computed `CFB` or file Authenticode digest bytes.
/// * `alg` - [`DigestAlgorithm`] used to produce `authenticode_digest`.
/// * `cert_der` - `DER`-encoded signer `X.509` `Certificate`.
/// * `serial` - Signer certificate serial number bytes.
/// * `org` - Signer Issuer Organization (`O`).
/// * `issuer_cn` - Signer Issuer Common Name (`CN`).
/// * `key` - [`SigningKey`] matching `cert_der`.
///
/// # Returns
///
/// Complete `ASN.1 DER` `PKCS#7` `ContentInfo` bytes suitable for `\u{0005}DigitalSignature`.
///
/// # Errors
///
/// Returns [`MsiError::SignatureVerification`] if signing fails.
pub fn build_authenticode_pkcs7_der(
    authenticode_digest: &[u8],
    alg: DigestAlgorithm,
    cert_der: &[u8],
    serial: &[u8],
    org: &str,
    issuer_cn: &str,
    key: &SigningKey<'_>,
) -> Result<Vec<u8>> {
    let mut dig_alg_inner = der_encode_tlv(0x06, alg.der_oid_bytes());
    dig_alg_inner.extend_from_slice(&[0x05, 0x00]);
    let dig_alg_seq = der_encode_tlv(0x30, &dig_alg_inner);

    // SpcIndirectDataContent ::= SEQUENCE { data SpcAttributeTypeAndValue, messageDigest DigestInfo }
    let spc_data_seq = der_encode_tlv(
        0x30,
        &der_encode_tlv(
            0x06,
            &[0x2B, 0x06, 0x01, 0x04, 0x01, 0x82, 0x37, 0x02, 0x01, 0x1D],
        ),
    );
    let mut digest_info_inner = dig_alg_seq.clone();
    digest_info_inner.extend_from_slice(&der_encode_tlv(0x04, authenticode_digest));
    let digest_info_seq = der_encode_tlv(0x30, &digest_info_inner);

    let mut spc_inner = spc_data_seq;
    spc_inner.extend_from_slice(&digest_info_seq);
    let spc_seq = der_encode_tlv(0x30, &spc_inner);

    let mut encap_inner = der_encode_tlv(
        0x06,
        &[0x2B, 0x06, 0x01, 0x04, 0x01, 0x82, 0x37, 0x02, 0x01, 0x04],
    );
    encap_inner.extend_from_slice(&der_encode_tlv(0xA0, &spc_seq));
    let encap_seq = der_encode_tlv(0x30, &encap_inner);

    // AuthenticatedAttributes: PKCS#9 contentType (1.2.840.113549.1.9.3) + messageDigest (1.2.840.113549.1.9.4)
    let mut ct_attr_inner = der_encode_tlv(
        0x06,
        &[0x2A, 0x86, 0x48, 0x86, 0xF7, 0x0D, 0x01, 0x09, 0x03],
    );
    ct_attr_inner.extend_from_slice(&der_encode_tlv(
        0x31,
        &der_encode_tlv(
            0x06,
            &[0x2B, 0x06, 0x01, 0x04, 0x01, 0x82, 0x37, 0x02, 0x01, 0x04],
        ),
    ));
    let mut attrs_body = der_encode_tlv(0x30, &ct_attr_inner);
    let spc_hash = alg.compute(&spc_inner);
    let mut md_attr_inner = der_encode_tlv(
        0x06,
        &[0x2A, 0x86, 0x48, 0x86, 0xF7, 0x0D, 0x01, 0x09, 0x04],
    );
    md_attr_inner.extend_from_slice(&der_encode_tlv(0x31, &der_encode_tlv(0x04, &spc_hash)));
    attrs_body.extend_from_slice(&der_encode_tlv(0x30, &md_attr_inner));
    let attrs_set_for_sig = der_encode_tlv(0x31, &attrs_body);
    let attrs_implicit = der_encode_tlv(0xA0, &attrs_body);

    let sig_bytes = sign_payload(&attrs_set_for_sig, alg, key)?;
    let (sig_alg_tlv, _) = encode_key_alg_and_spki(alg, key)?;

    let mut issuer_serial = encode_x509_dn(org, issuer_cn);
    issuer_serial.extend_from_slice(&der_encode_uint(serial));
    let signer_id_seq = der_encode_tlv(0x30, &issuer_serial);

    let mut signer_info_inner = der_encode_uint(&[0x01]);
    signer_info_inner.extend_from_slice(&signer_id_seq);
    signer_info_inner.extend_from_slice(&dig_alg_seq);
    signer_info_inner.extend_from_slice(&attrs_implicit);
    signer_info_inner.extend_from_slice(&sig_alg_tlv);
    signer_info_inner.extend_from_slice(&der_encode_tlv(0x04, &sig_bytes));
    let signer_infos_set = der_encode_tlv(0x31, &der_encode_tlv(0x30, &signer_info_inner));

    let mut signed_data_inner = der_encode_uint(&[0x01]);
    signed_data_inner.extend_from_slice(&der_encode_tlv(0x31, &dig_alg_seq));
    signed_data_inner.extend_from_slice(&encap_seq);
    signed_data_inner.extend_from_slice(&der_encode_tlv(0xA0, cert_der));
    signed_data_inner.extend_from_slice(&signer_infos_set);
    let signed_data_seq = der_encode_tlv(0x30, &signed_data_inner);

    let mut ci_inner = der_encode_tlv(
        0x06,
        &[0x2A, 0x86, 0x48, 0x86, 0xF7, 0x0D, 0x01, 0x07, 0x02],
    );
    ci_inner.extend_from_slice(&der_encode_tlv(0xA0, &signed_data_seq));
    Ok(der_encode_tlv(0x30, &ci_inner))
}

/// Collected child streams and nested [`CfbStorage`] items reconstructed from a `CFB` storage node.
struct RebuiltChildren {
    /// Direct non-signature child streams as `(name, payload)` pairs.
    streams: Vec<(String, Vec<u8>)>,
    /// Direct nested child [`CfbStorage`] subtrees.
    storages: Vec<CfbStorage>,
}

/// Recursively extracts non-signature child streams and nested [`CfbStorage`] subtrees starting at `first_child`.
///
/// # Arguments
///
/// * `reader` - Opened [`CfbReader`] containing source directory entries and streams.
/// * `first_child` - Root [`StreamId`] of the storage's red-black child tree.
/// * `visited_storages` - Cycle guard set tracking visited storage directory entry indices.
///
/// # Returns
///
/// [`RebuiltChildren`] with any `\u{0005}DigitalSignature` stream omitted.
///
/// # Errors
///
/// Returns [`MsiError`] if reading a stream fails or duplicate sibling names are encountered.
fn collect_rebuilt_children(
    reader: &CfbReader,
    first_child: StreamId,
    visited_storages: &mut HashSet<u32>,
) -> Result<RebuiltChildren> {
    let mut children = Vec::new();
    let mut sibling_visited = HashSet::new();
    collect_rb_siblings(
        reader.entries(),
        first_child,
        &mut sibling_visited,
        &mut children,
    );
    let mut streams = Vec::new();
    let mut storages = Vec::new();
    for (child_id, child_entry) in children {
        match child_entry.object_type() {
            ObjectType::Stream => {
                if child_entry.name() != DIGITAL_SIGNATURE_STREAM {
                    let payload = reader.read_stream_from_entry(child_entry)?;
                    streams.push((child_entry.name().to_string(), payload));
                }
            }
            ObjectType::Storage => {
                if visited_storages.insert(child_id) {
                    let mut nested =
                        CfbStorage::new(child_entry.name()).with_clsid(child_entry.storage_clsid());
                    let sub_children =
                        collect_rebuilt_children(reader, child_entry.child(), visited_storages)?;
                    for (name, data) in sub_children.streams {
                        nested.add_stream(&name, &data)?;
                    }
                    for sub in sub_children.storages {
                        nested.add_storage(sub)?;
                    }
                    storages.push(nested);
                }
            }
            ObjectType::Unknown | ObjectType::Root => {}
        }
    }
    Ok(RebuiltChildren { streams, storages })
}

/// Computes the Authenticode digest of an `.msi`/`CFB` container and embeds a signed `\u{0005}DigitalSignature` stream.
///
/// # Arguments
///
/// * `cfb_bytes` - Existing `CFB` container bytes (any prior `\u{0005}DigitalSignature` is replaced).
/// * `alg` - [`DigestAlgorithm`] (`Sha1` or `Sha256`).
/// * `cert_der` - Signer `X.509` `DER` certificate bytes.
/// * `serial` - Signer certificate serial bytes.
/// * `org` - Signer Organization (`O`).
/// * `issuer_cn` - Signer Issuer Common Name (`CN`).
/// * `key` - [`SigningKey`] matching `cert_der`.
///
/// # Returns
///
/// Newly serialized `CFB` container bytes carrying the valid `\u{0005}DigitalSignature` stream.
///
/// # Errors
///
/// Returns [`MsiError`] if `cfb_bytes` is not a valid `CFB` container or signing fails.
pub fn sign_cfb_authenticode(
    cfb_bytes: &[u8],
    alg: DigestAlgorithm,
    cert_der: &[u8],
    serial: &[u8],
    org: &str,
    issuer_cn: &str,
    key: &SigningKey<'_>,
) -> Result<Vec<u8>> {
    let reader = CfbReader::new(cfb_bytes)?;
    let digest = compute_cfb_authenticode_digest(&reader, alg)?;
    let pkcs7_der =
        build_authenticode_pkcs7_der(&digest, alg, cert_der, serial, org, issuer_cn, key)?;

    let mut writer = CfbWriter::new(reader.header().version());
    let root = crate::error::slice_get(reader.entries(), 0)?;
    writer.set_root_clsid(root.storage_clsid());
    let mut visited_storages = HashSet::new();
    visited_storages.insert(0u32);
    let rebuilt = collect_rebuilt_children(&reader, root.child(), &mut visited_storages)?;
    for (name, payload) in rebuilt.streams {
        writer.add_stream(&name, &payload)?;
    }
    for storage in rebuilt.storages {
        writer.add_storage(storage)?;
    }
    writer.add_stream(DIGITAL_SIGNATURE_STREAM, &pkcs7_der)?;
    Ok(writer.build())
}
