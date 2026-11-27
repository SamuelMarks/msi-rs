//! Definite-length `ASN.1 DER`, `X.509` certificate, and `PKCS#7` `Authenticode` parser/encoder.
//!
//! Parses and encodes `ContentInfo` (`1.2.840.113549.1.7.2` `signedData`), Authenticode
//! `SpcIndirectDataContent` (`1.3.6.1.4.1.311.2.1.4`), `X.509` v1/v3 `Certificate` structures,
//! and `SignerInfo` structures without external `ASN.1` crate dependencies.

use crate::error::{MsiError, Result};
use crate::execution::signature::crypto::{
    format_upper_hex, trim_asn1_uint, verify_ecdsa_p256, verify_rsa_pkcs1_v15, DigestAlgorithm,
};
use crate::wim::types::FileHash;

/// `PKCS#7` `signedData` content type `OID` (`1.2.840.113549.1.7.2`).
pub const OID_PKCS7_SIGNED_DATA: &str = "1.2.840.113549.1.7.2";

/// Microsoft Authenticode `SpcIndirectDataContent` `OID` (`1.3.6.1.4.1.311.2.1.4`).
pub const OID_SPC_INDIRECT_DATA: &str = "1.3.6.1.4.1.311.2.1.4";

/// `PKCS#9` `messageDigest` authenticated attribute `OID` (`1.2.840.113549.1.9.4`).
pub const OID_PKCS9_MESSAGE_DIGEST: &str = "1.2.840.113549.1.9.4";

/// `RSA` public key / encryption `OID` (`1.2.840.113549.1.1.1`).
pub const OID_RSA_ENCRYPTION: &str = "1.2.840.113549.1.1.1";

/// `EC` public key `OID` (`1.2.840.10045.2.1`).
pub const OID_EC_PUBLIC_KEY: &str = "1.2.840.10045.2.1";

/// `NIST P-256` (`secp256r1` / `prime256v1`) curve `OID` (`1.2.840.10045.3.1.7`).
pub const OID_SECP256R1: &str = "1.2.840.10045.3.1.7";

/// Borrowed view over a single definite-length `ASN.1 DER` Tag-Length-Value (`TLV`) element.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct DerElement<'a> {
    /// Raw 1-byte `DER` tag identifier.
    pub(crate) tag: u8,
    /// Inner value slice of length `L`.
    pub(crate) value: &'a [u8],
    /// Complete outer `TLV` slice (`tag + length_octets + value`).
    pub(crate) full_tlv: &'a [u8],
}

/// Parses one definite-length `ASN.1 DER` element from the front of `input`, returning `(element, rest)`.
///
/// # Arguments
///
/// * `input` - Raw `DER` byte slice to read from.
/// * `target` - Target file/stream label for [`MsiError::SignatureVerification`] reporting.
///
/// # Returns
///
/// Tuple `(DerElement, remaining_slice)`.
///
/// # Errors
///
/// Returns [`MsiError::SignatureVerification`] on empty input, indefinite length (`0x80`),
/// > 4-byte length, non-minimal long-form length, or truncated value bytes.
pub(crate) fn parse_der_tlv<'a>(
    input: &'a [u8],
    target: &str,
) -> Result<(DerElement<'a>, &'a [u8])> {
    if input.len() < 2 {
        return Err(MsiError::SignatureVerification {
            target: target.to_string(),
            reason: "Truncated ASN.1 DER tag/length header".to_string(),
        });
    }
    let tag = input.first().copied().unwrap_or_default();
    let len_byte = input.get(1).copied().unwrap_or_default();
    let (hdr_len, content_len) = if (len_byte & 0x80) == 0 {
        (2usize, usize::from(len_byte))
    } else {
        let num_octets = usize::from(len_byte & 0x7F);
        if num_octets == 0 || num_octets > 4 || input.len() < 2 + num_octets {
            return Err(MsiError::SignatureVerification {
                target: target.to_string(),
                reason: "Invalid or unsupported ASN.1 DER length encoding".to_string(),
            });
        }
        if input.get(2).copied().unwrap_or_default() == 0 {
            return Err(MsiError::SignatureVerification {
                target: target.to_string(),
                reason: "Non-minimal ASN.1 DER long-form length".to_string(),
            });
        }
        let mut len_val = 0usize;
        for &b in input.get(2..2 + num_octets).unwrap_or_default() {
            len_val = (len_val << 8) | usize::from(b);
        }
        if len_val < 128 {
            return Err(MsiError::SignatureVerification {
                target: target.to_string(),
                reason: "ASN.1 DER long-form length used for value < 128".to_string(),
            });
        }
        (2 + num_octets, len_val)
    };

    let total_len = hdr_len.saturating_add(content_len);
    let Some(full_tlv) = input.get(..total_len) else {
        return Err(MsiError::SignatureVerification {
            target: target.to_string(),
            reason: "Truncated ASN.1 DER element body".to_string(),
        });
    };
    let elem = DerElement {
        tag,
        value: full_tlv.get(hdr_len..).unwrap_or_default(),
        full_tlv,
    };
    Ok((elem, input.get(total_len..).unwrap_or_default()))
}

/// Parses one `ASN.1 DER` element and enforces `elem.tag == expected_tag`.
///
/// # Arguments
///
/// * `input` - Raw `DER` byte slice.
/// * `expected_tag` - Required 1-byte `ASN.1` tag (`0x30`, `0x31`, `0x06`, `0x04`, `0x03`, `0x02`, `0xA0`).
/// * `target` - Target file/stream label for error reporting.
///
/// # Returns
///
/// Tuple `(DerElement, remaining_slice)`.
///
/// # Errors
///
/// Returns [`MsiError::SignatureVerification`] if parsing fails or `elem.tag != expected_tag`.
pub(crate) fn expect_der_tlv<'a>(
    input: &'a [u8],
    expected_tag: u8,
    target: &str,
) -> Result<(DerElement<'a>, &'a [u8])> {
    let (elem, rest) = parse_der_tlv(input, target)?;
    if elem.tag != expected_tag {
        return Err(MsiError::SignatureVerification {
            target: target.to_string(),
            reason: format!(
                "Expected ASN.1 DER tag 0x{expected_tag:02X}, found 0x{:02X}",
                elem.tag
            ),
        });
    }
    Ok((elem, rest))
}

/// Decodes raw `ASN.1` `OBJECT IDENTIFIER` value octets into a dotted decimal string.
///
/// # Arguments
///
/// * `bytes` - Inner `OID` octets (excluding `0x06` tag and length).
/// * `target` - Target file/stream label for error reporting.
///
/// # Returns
///
/// Dotted `OID` string such as `"1.2.840.113549.1.7.2"`.
///
/// # Errors
///
/// Returns [`MsiError::SignatureVerification`] if `bytes` is empty, has an unterminated sub-id, or overflows `u64`.
pub(crate) fn decode_oid(bytes: &[u8], target: &str) -> Result<String> {
    let Some((&first, rest)) = bytes.split_first() else {
        return Err(MsiError::SignatureVerification {
            target: target.to_string(),
            reason: "Empty ASN.1 OBJECT IDENTIFIER".to_string(),
        });
    };
    let (arc0, arc1) = if first < 80 {
        (u64::from(first / 40), u64::from(first % 40))
    } else {
        (2u64, u64::from(first.saturating_sub(80)))
    };
    let mut out = format!("{arc0}.{arc1}");
    let mut idx = 0usize;
    while idx < rest.len() {
        let mut sub_id = 0u64;
        loop {
            let Some(&b) = rest.get(idx) else {
                return Err(MsiError::SignatureVerification {
                    target: target.to_string(),
                    reason: "Unterminated base-128 arc in ASN.1 OID".to_string(),
                });
            };
            idx = idx.saturating_add(1);
            if (sub_id >> 57) != 0 {
                return Err(MsiError::SignatureVerification {
                    target: target.to_string(),
                    reason: "ASN.1 OID arc overflows u64".to_string(),
                });
            }
            sub_id = (sub_id << 7) | u64::from(b & 0x7F);
            if (b & 0x80) == 0 {
                break;
            }
        }
        out.push('.');
        out.push_str(&sub_id.to_string());
    }
    Ok(out)
}

/// Decodes an `ASN.1` string value (`UTF8String`, `PrintableString`, `IA5String`, or `BMPString`).
///
/// # Arguments
///
/// * `elem` - Parsed [`DerElement`] carrying a string tag.
/// * `target` - Target file/stream label for error reporting.
///
/// # Returns
///
/// Decoded UTF-8 [`String`].
///
/// # Errors
///
/// Returns [`MsiError::SignatureVerification`] if the tag is unsupported or UTF-8 / UTF-16BE decoding fails.
pub(crate) fn decode_asn1_string(elem: DerElement<'_>, target: &str) -> Result<String> {
    match elem.tag {
        0x0C | 0x13 | 0x16 => std::str::from_utf8(elem.value)
            .map(str::to_owned)
            .map_err(|_| MsiError::SignatureVerification {
                target: target.to_string(),
                reason: "Invalid UTF-8 in X.509 RDN attribute string".to_string(),
            }),
        0x1E => {
            if elem.value.len() % 2 != 0 {
                return Err(MsiError::SignatureVerification {
                    target: target.to_string(),
                    reason: "Odd byte length in X.509 BMPString".to_string(),
                });
            }
            let units: Vec<u16> = elem
                .value
                .chunks_exact(2)
                .map(|pair| {
                    u16::from_be_bytes([
                        pair.first().copied().unwrap_or_default(),
                        pair.get(1).copied().unwrap_or_default(),
                    ])
                })
                .collect();
            String::from_utf16(&units).map_err(|_| MsiError::SignatureVerification {
                target: target.to_string(),
                reason: "Invalid UTF-16BE in X.509 BMPString".to_string(),
            })
        }
        _ => Err(MsiError::SignatureVerification {
            target: target.to_string(),
            reason: format!("Unsupported ASN.1 string tag 0x{:02X}", elem.tag),
        }),
    }
}

/// Parses an `X.509` `Name` (`RDNSequence`) into a comma-separated Distinguished Name string.
///
/// # Arguments
///
/// * `name_seq` - Inner bytes of the `Name` `SEQUENCE` (`0x30`).
/// * `target` - Target file/stream label for error reporting.
///
/// # Returns
///
/// Formatted Distinguished Name (e.g. `"O=Contoso Corp, CN=Contoso Signer"`).
///
/// # Errors
///
/// Returns [`MsiError::SignatureVerification`] if any `RDN` `SET` or `AttributeTypeAndValue` is malformed.
pub(crate) fn parse_x509_name(mut name_seq: &[u8], target: &str) -> Result<String> {
    let mut parts = Vec::new();
    while !name_seq.is_empty() {
        let (rdn_set, next_seq) = expect_der_tlv(name_seq, 0x31, target)?;
        name_seq = next_seq;
        let (atv, _) = expect_der_tlv(rdn_set.value, 0x30, target)?;
        let (oid_el, val_rest) = expect_der_tlv(atv.value, 0x06, target)?;
        let oid = decode_oid(oid_el.value, target)?;
        let (val_el, _) = parse_der_tlv(val_rest, target)?;
        let val_str = decode_asn1_string(val_el, target)?;
        let label = match oid.as_str() {
            "2.5.4.3" => "CN",
            "2.5.4.6" => "C",
            "2.5.4.7" => "L",
            "2.5.4.8" => "ST",
            "2.5.4.10" => "O",
            "2.5.4.11" => "OU",
            other => other,
        };
        parts.push(format!("{label}={val_str}"));
    }
    Ok(parts.join(", "))
}

/// Extracted public key material from an `X.509` `SubjectPublicKeyInfo`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum PublicKeyMaterial {
    /// `RSA` public key `(modulus, exponent)`.
    Rsa {
        /// Big-endian modulus `n`.
        modulus: Vec<u8>,
        /// Big-endian public exponent `e`.
        exponent: Vec<u8>,
    },
    /// `NIST P-256` (`secp256r1`) uncompressed SEC1 point (`65` bytes `0x04 || Qx || Qy`).
    EcP256 {
        /// 65-byte uncompressed public point.
        uncompressed_point: Vec<u8>,
    },
}

/// Parsed `X.509` certificate metadata and public key material.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ParsedCertificate {
    /// Subject Distinguished Name (`RDNSequence`).
    pub(crate) subject: String,
    /// Issuer Distinguished Name (`RDNSequence`).
    pub(crate) issuer: String,
    /// Uppercase hexadecimal certificate serial number.
    pub(crate) serial_number: String,
    /// 40-character uppercase `SHA-1` certificate thumbprint.
    pub(crate) thumbprint: String,
    /// Raw outer `DER` bytes of `tbsCertificate` for self-signed certificate verification.
    pub(crate) tbs_der: Vec<u8>,
    /// Certificate signature algorithm `OID`.
    pub(crate) sig_alg_oid: String,
    /// Certificate `signatureValue` octets (without unused-bits prefix byte).
    pub(crate) sig_bytes: Vec<u8>,
    /// Parsed `SubjectPublicKeyInfo` key material.
    pub(crate) public_key: PublicKeyMaterial,
    /// Complete outer `DER` `Certificate` `TLV` bytes.
    pub(crate) raw_der: Vec<u8>,
}

/// Parses an `AlgorithmIdentifier ::= SEQUENCE { algorithm OID, parameters ANY OPTIONAL }`.
///
/// # Arguments
///
/// * `alg_seq_bytes` - Inner value slice of the `AlgorithmIdentifier` `SEQUENCE`.
/// * `target` - Target file/stream label for error reporting.
///
/// # Returns
///
/// Tuple `(algorithm_oid, optional_parameter_element)`.
///
/// # Errors
///
/// Returns [`MsiError::SignatureVerification`] if the leading element is not a valid `OID`.
fn parse_algorithm_id<'a>(
    alg_seq_bytes: &'a [u8],
    target: &str,
) -> Result<(String, Option<DerElement<'a>>)> {
    let (oid_el, rest) = expect_der_tlv(alg_seq_bytes, 0x06, target)?;
    let oid = decode_oid(oid_el.value, target)?;
    let param = if rest.is_empty() {
        None
    } else {
        Some(parse_der_tlv(rest, target)?.0)
    };
    Ok((oid, param))
}

/// Extracts byte octets from a zero-unused-bits `ASN.1 DER` `BIT STRING` (`0x03`).
///
/// # Arguments
///
/// * `input` - Raw `DER` bytes beginning with a `BIT STRING` element.
/// * `target` - Target file/stream label for error reporting.
///
/// # Returns
///
/// Tuple `(bit_string_payload_without_unused_byte, remaining_slice)`.
///
/// # Errors
///
/// Returns [`MsiError::SignatureVerification`] if the tag is not `0x03` or unused-bits byte != `0x00`.
fn expect_zero_pad_bit_string<'a>(input: &'a [u8], target: &str) -> Result<(&'a [u8], &'a [u8])> {
    let (bit_str, rest) = expect_der_tlv(input, 0x03, target)?;
    if bit_str.value.first() != Some(&0x00) {
        return Err(MsiError::SignatureVerification {
            target: target.to_string(),
            reason: "Expected 0 unused bits in ASN.1 BIT STRING".to_string(),
        });
    }
    Ok((bit_str.value.get(1..).unwrap_or_default(), rest))
}

/// Parses `SubjectPublicKeyInfo` into [`PublicKeyMaterial`].
///
/// # Arguments
///
/// * `spki_value` - Inner bytes of `SubjectPublicKeyInfo` `SEQUENCE`.
/// * `target` - Target file/stream label for error reporting.
///
/// # Returns
///
/// Extracted [`PublicKeyMaterial`] (`Rsa` or `EcP256`).
///
/// # Errors
///
/// Returns [`MsiError::SignatureVerification`] if the algorithm or key `BIT STRING` is malformed or unsupported.
pub(crate) fn parse_spki(spki_value: &[u8], target: &str) -> Result<PublicKeyMaterial> {
    let (alg_el, rest) = expect_der_tlv(spki_value, 0x30, target)?;
    let (alg_oid, alg_param) = parse_algorithm_id(alg_el.value, target)?;
    let (key_bytes, _) = expect_zero_pad_bit_string(rest, target)?;
    match alg_oid.as_str() {
        OID_RSA_ENCRYPTION => {
            let (rsa_seq, _) = expect_der_tlv(key_bytes, 0x30, target)?;
            let (mod_el, mod_rest) = expect_der_tlv(rsa_seq.value, 0x02, target)?;
            let (exp_el, _) = expect_der_tlv(mod_rest, 0x02, target)?;
            Ok(PublicKeyMaterial::Rsa {
                modulus: mod_el.value.to_vec(),
                exponent: exp_el.value.to_vec(),
            })
        }
        OID_EC_PUBLIC_KEY => {
            let curve_oid = match alg_param {
                Some(el) if el.tag == 0x06 => decode_oid(el.value, target)?,
                _ => String::new(),
            };
            if curve_oid != OID_SECP256R1 {
                return Err(MsiError::SignatureVerification {
                    target: target.to_string(),
                    reason: format!("Unsupported EC curve OID '{curve_oid}'"),
                });
            }
            Ok(PublicKeyMaterial::EcP256 {
                uncompressed_point: key_bytes.to_vec(),
            })
        }
        other => Err(MsiError::SignatureVerification {
            target: target.to_string(),
            reason: format!("Unsupported SubjectPublicKeyInfo algorithm OID '{other}'"),
        }),
    }
}

/// Parses a single `ASN.1 DER` `X.509` `Certificate` from `input`.
///
/// # Arguments
///
/// * `input` - Raw `DER` byte slice starting with `Certificate` `SEQUENCE` (`0x30`).
/// * `target` - Target file/stream label for error reporting.
///
/// # Returns
///
/// Tuple `(ParsedCertificate, remaining_bytes)`.
///
/// # Errors
///
/// Returns [`MsiError::SignatureVerification`] if the certificate structure is invalid or truncated.
pub(crate) fn parse_x509_certificate<'a>(
    input: &'a [u8],
    target: &str,
) -> Result<(ParsedCertificate, &'a [u8])> {
    let (cert_seq, outer_rest) = expect_der_tlv(input, 0x30, target)?;
    let (tbs_el, after_tbs) = expect_der_tlv(cert_seq.value, 0x30, target)?;
    let (sig_alg_el, after_sig_alg) = expect_der_tlv(after_tbs, 0x30, target)?;
    let (sig_bytes, _) = expect_zero_pad_bit_string(after_sig_alg, target)?;
    let (sig_alg_oid, _) = parse_algorithm_id(sig_alg_el.value, target)?;

    let (first_el, rest_after_first) = parse_der_tlv(tbs_el.value, target)?;
    let (serial_el, after_serial) = if first_el.tag == 0xA0 {
        expect_der_tlv(rest_after_first, 0x02, target)?
    } else if first_el.tag == 0x02 {
        (first_el, rest_after_first)
    } else {
        return Err(MsiError::SignatureVerification {
            target: target.to_string(),
            reason: "Expected INTEGER (0x02) serialNumber in TBSCertificate".to_string(),
        });
    };
    let serial_number = format_upper_hex(trim_asn1_uint(serial_el.value));

    let (_tbs_sig_alg, after_inner_alg) = expect_der_tlv(after_serial, 0x30, target)?;
    let (issuer_el, after_issuer) = expect_der_tlv(after_inner_alg, 0x30, target)?;
    let (_validity_el, after_validity) = expect_der_tlv(after_issuer, 0x30, target)?;
    let (subject_el, after_subject) = expect_der_tlv(after_validity, 0x30, target)?;
    let (spki_el, _) = expect_der_tlv(after_subject, 0x30, target)?;

    let issuer = parse_x509_name(issuer_el.value, target)?;
    let subject = parse_x509_name(subject_el.value, target)?;
    let public_key = parse_spki(spki_el.value, target)?;
    let thumbprint = format_upper_hex(&FileHash::compute_sha1(cert_seq.full_tlv).0);

    Ok((
        ParsedCertificate {
            subject,
            issuer,
            serial_number,
            thumbprint,
            tbs_der: tbs_el.full_tlv.to_vec(),
            sig_alg_oid,
            sig_bytes: sig_bytes.to_vec(),
            public_key,
            raw_der: cert_seq.full_tlv.to_vec(),
        },
        outer_rest,
    ))
}

/// Cryptographically verifies `signature_bytes` over `signed_payload` using `public_key` and `digest_alg`.
///
/// # Arguments
///
/// * `public_key` - Parsed [`PublicKeyMaterial`] from the signer's X.509 certificate.
/// * `digest_alg` - [`DigestAlgorithm`] used to hash `signed_payload`.
/// * `signature_bytes` - Raw `RSA` signature octets or `ASN.1 DER` `ECDSA-Sig-Value` `SEQUENCE`.
/// * `signed_payload` - Exact `DER` payload bytes covered by the signature.
/// * `target` - Target file/stream label for error reporting.
///
/// # Returns
///
/// `Ok(())` when the cryptographic signature verifies mathematically.
///
/// # Errors
///
/// Returns [`MsiError::SignatureVerification`] if the `RSA` or `ECDSA` verification fails.
pub(crate) fn verify_signature_with_key(
    public_key: &PublicKeyMaterial,
    digest_alg: DigestAlgorithm,
    signature_bytes: &[u8],
    signed_payload: &[u8],
    target: &str,
) -> Result<()> {
    let valid = match public_key {
        PublicKeyMaterial::Rsa { modulus, exponent } => verify_rsa_pkcs1_v15(
            modulus,
            exponent,
            signature_bytes,
            digest_alg,
            signed_payload,
        ),
        PublicKeyMaterial::EcP256 { uncompressed_point } => {
            let (seq_el, rem) = expect_der_tlv(signature_bytes, 0x30, target)?;
            let (r_el, r_rest) = expect_der_tlv(seq_el.value, 0x02, target)?;
            let (s_el, s_rem) = expect_der_tlv(r_rest, 0x02, target)?;
            if !rem.is_empty() || !s_rem.is_empty() {
                return Err(MsiError::SignatureVerification {
                    target: target.to_string(),
                    reason: "Trailing bytes in ECDSA-Sig-Value DER SEQUENCE".to_string(),
                });
            }
            verify_ecdsa_p256(
                uncompressed_point,
                r_el.value,
                s_el.value,
                digest_alg,
                signed_payload,
            )
        }
    };
    if !valid {
        return Err(MsiError::SignatureVerification {
            target: target.to_string(),
            reason: "Cryptographic signature verification failed".to_string(),
        });
    }
    Ok(())
}

/// Parsed Authenticode `PKCS#7` `SignedData` envelope and verified `SignerInfo`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ParsedAuthenticode {
    /// Digest algorithm declared inside `SpcIndirectDataContent.messageDigest`.
    pub(crate) digest_algorithm: DigestAlgorithm,
    /// Authenticode file/CFB digest octets stored in `SpcIndirectDataContent.messageDigest`.
    pub(crate) authenticode_digest: Vec<u8>,
    /// Verified signer X.509 certificate.
    pub(crate) signer_cert: ParsedCertificate,
}

/// Parses and cryptographically verifies a `PKCS#7` `SignedData` Authenticode blob.
///
/// # Arguments
///
/// * `pkcs7_der` - Raw `PKCS#7` `ContentInfo` `DER` bytes.
/// * `target` - Target file/stream label for error reporting.
///
/// # Returns
///
/// Verified [`ParsedAuthenticode`] containing the expected container digest and signer certificate.
///
/// # Errors
///
/// Returns [`MsiError::SignatureVerification`] if any `ASN.1` field, `OID`, digest, or signature is invalid.
pub(crate) fn parse_and_verify_authenticode_pkcs7(
    pkcs7_der: &[u8],
    target: &str,
) -> Result<ParsedAuthenticode> {
    let (ci_seq, _) = expect_der_tlv(pkcs7_der, 0x30, target)?;
    let (ct_oid_el, ci_rest) = expect_der_tlv(ci_seq.value, 0x06, target)?;
    if decode_oid(ct_oid_el.value, target)? != OID_PKCS7_SIGNED_DATA {
        return Err(MsiError::SignatureVerification {
            target: target.to_string(),
            reason: "PKCS#7 ContentInfo OID is not signedData (1.2.840.113549.1.7.2)".to_string(),
        });
    }
    let (ci_exp, _) = expect_der_tlv(ci_rest, 0xA0, target)?;
    let (sd_seq, _) = expect_der_tlv(ci_exp.value, 0x30, target)?;

    let (_ver_el, sd_r1) = expect_der_tlv(sd_seq.value, 0x02, target)?;
    let (_dig_algs_el, sd_r2) = expect_der_tlv(sd_r1, 0x31, target)?;
    let (encap_el, sd_r3) = expect_der_tlv(sd_r2, 0x30, target)?;
    let (spc_alg, auth_digest, spc_body_bytes) = parse_spc_indirect_data(encap_el.value, target)?;

    let (certs_el, after_certs) = expect_der_tlv(sd_r3, 0xA0, target)?;
    let mut cert_bytes = certs_el.value;
    let mut certs = Vec::new();
    while !cert_bytes.is_empty() {
        let (cert, rem) = parse_x509_certificate(cert_bytes, target)?;
        certs.push(cert);
        cert_bytes = rem;
    }
    let Some(signer_cert) = certs.into_iter().next() else {
        return Err(MsiError::SignatureVerification {
            target: target.to_string(),
            reason: "PKCS#7 SignedData contains no signer X.509 certificates".to_string(),
        });
    };

    let (maybe_crl, after_crl) = parse_der_tlv(after_certs, target)?;
    let signer_infos_el = if maybe_crl.tag == 0xA1 {
        expect_der_tlv(after_crl, 0x31, target)?.0
    } else if maybe_crl.tag == 0x31 {
        maybe_crl
    } else {
        return Err(MsiError::SignatureVerification {
            target: target.to_string(),
            reason: "Expected SET (0x31) for PKCS#7 SignerInfos".to_string(),
        });
    };

    verify_signer_info(signer_infos_el.value, &spc_body_bytes, &signer_cert, target)?;

    Ok(ParsedAuthenticode {
        digest_algorithm: spc_alg,
        authenticode_digest: auth_digest,
        signer_cert,
    })
}

/// Parses `EncapsulatedContentInfo` containing Authenticode `SpcIndirectDataContent`.
///
/// # Arguments
///
/// * `encap_value` - Inner bytes of `EncapsulatedContentInfo` `SEQUENCE`.
/// * `target` - Target file/stream label for error reporting.
///
/// # Returns
///
/// Tuple `(digest_algorithm, authenticode_digest, spc_content_inner_bytes)`.
///
/// # Errors
///
/// Returns [`MsiError::SignatureVerification`] if `eContentType` is not `1.3.6.1.4.1.311.2.1.4` or `DigestInfo` is invalid.
fn parse_spc_indirect_data(
    encap_value: &[u8],
    target: &str,
) -> Result<(DigestAlgorithm, Vec<u8>, Vec<u8>)> {
    let (ect_oid_el, encap_rest) = expect_der_tlv(encap_value, 0x06, target)?;
    if decode_oid(ect_oid_el.value, target)? != OID_SPC_INDIRECT_DATA {
        return Err(MsiError::SignatureVerification {
            target: target.to_string(),
            reason: "EncapsulatedContentInfo OID is not SpcIndirectDataContent".to_string(),
        });
    }
    let (econtent_exp, _) = expect_der_tlv(encap_rest, 0xA0, target)?;
    let (inner_el, _) = parse_der_tlv(econtent_exp.value, target)?;
    let spc_seq = if inner_el.tag == 0x04 {
        expect_der_tlv(inner_el.value, 0x30, target)?.0
    } else if inner_el.tag == 0x30 {
        inner_el
    } else {
        return Err(MsiError::SignatureVerification {
            target: target.to_string(),
            reason: "Malformed SpcIndirectDataContent SEQUENCE".to_string(),
        });
    };
    let (_spc_data_el, spc_rest) = expect_der_tlv(spc_seq.value, 0x30, target)?;
    let (digest_info_el, _) = expect_der_tlv(spc_rest, 0x30, target)?;
    let (alg_el, dig_rest) = expect_der_tlv(digest_info_el.value, 0x30, target)?;
    let (alg_oid, _) = parse_algorithm_id(alg_el.value, target)?;
    let Some(digest_alg) = DigestAlgorithm::from_oid(&alg_oid) else {
        return Err(MsiError::SignatureVerification {
            target: target.to_string(),
            reason: format!("Unsupported Authenticode digest OID '{alg_oid}'"),
        });
    };
    let (dig_octets, _) = expect_der_tlv(dig_rest, 0x04, target)?;
    Ok((
        digest_alg,
        dig_octets.value.to_vec(),
        spc_seq.value.to_vec(),
    ))
}

/// Parses and verifies the first `SignerInfo` in `signer_infos_bytes` against `signer_cert`.
///
/// # Arguments
///
/// * `signer_infos_bytes` - Inner bytes of `SignerInfos` `SET`.
/// * `spc_body_bytes` - Value octets of `SpcIndirectDataContent` hashed by `PKCS#9` `messageDigest`.
/// * `signer_cert` - Parsed signer [`ParsedCertificate`].
/// * `target` - Target file/stream label for error reporting.
///
/// # Returns
///
/// `Ok(())` when authenticated attributes (if any) and cryptographic signature match.
///
/// # Errors
///
/// Returns [`MsiError::SignatureVerification`] on digest mismatch or signature failure.
fn verify_signer_info(
    signer_infos_bytes: &[u8],
    spc_body_bytes: &[u8],
    signer_cert: &ParsedCertificate,
    target: &str,
) -> Result<()> {
    let (si_seq, _) = expect_der_tlv(signer_infos_bytes, 0x30, target)?;
    let (_si_ver, r1) = expect_der_tlv(si_seq.value, 0x02, target)?;
    let (_sid_el, r2) = expect_der_tlv(r1, 0x30, target)?;
    let (dig_alg_el, r3) = expect_der_tlv(r2, 0x30, target)?;
    let (dig_oid, _) = parse_algorithm_id(dig_alg_el.value, target)?;
    let Some(si_digest_alg) = DigestAlgorithm::from_oid(&dig_oid) else {
        return Err(MsiError::SignatureVerification {
            target: target.to_string(),
            reason: format!("Unsupported SignerInfo digestAlgorithm OID '{dig_oid}'"),
        });
    };

    let (next_el, r4) = parse_der_tlv(r3, target)?;
    let (signed_payload, sig_octets_el) = if next_el.tag == 0xA0 {
        verify_auth_attrs_message_digest(next_el.value, si_digest_alg, spc_body_bytes, target)?;
        let mut retagged_set = next_el.full_tlv.to_vec();
        crate::error::slice_set(retagged_set.as_mut(), 0, 0x31);
        let (_sig_alg_el, r5) = expect_der_tlv(r4, 0x30, target)?;
        let (enc_dig, _) = expect_der_tlv(r5, 0x04, target)?;
        (retagged_set, enc_dig)
    } else {
        let (enc_dig, _) = expect_der_tlv(r4, 0x04, target)?;
        (spc_body_bytes.to_vec(), enc_dig)
    };

    verify_signature_with_key(
        &signer_cert.public_key,
        si_digest_alg,
        sig_octets_el.value,
        &signed_payload,
        target,
    )
}

/// Verifies the `PKCS#9` `messageDigest` (`1.2.840.113549.1.9.4`) attribute inside `authenticatedAttributes`.
///
/// # Arguments
///
/// * `mut attrs_bytes` - Inner `Attribute` `SEQUENCE` list inside `[0] IMPLICIT` `authenticatedAttributes`.
/// * `alg` - [`DigestAlgorithm`] from `SignerInfo.digestAlgorithm`.
/// * `spc_body_bytes` - Value octets of `SpcIndirectDataContent`.
/// * `target` - Target file/stream label for error reporting.
///
/// # Returns
///
/// `Ok(())` when a matching `messageDigest` attribute is present and equals `alg.compute(spc_body_bytes)`.
///
/// # Errors
///
/// Returns [`MsiError::SignatureVerification`] if the attribute is missing, malformed, or mismatched.
fn verify_auth_attrs_message_digest(
    mut attrs_bytes: &[u8],
    alg: DigestAlgorithm,
    spc_body_bytes: &[u8],
    target: &str,
) -> Result<()> {
    let expected = alg.compute(spc_body_bytes);
    while !attrs_bytes.is_empty() {
        let (attr_seq, rem) = expect_der_tlv(attrs_bytes, 0x30, target)?;
        attrs_bytes = rem;
        let (oid_el, val_set_bytes) = expect_der_tlv(attr_seq.value, 0x06, target)?;
        if decode_oid(oid_el.value, target)? == OID_PKCS9_MESSAGE_DIGEST {
            let (val_set, _) = expect_der_tlv(val_set_bytes, 0x31, target)?;
            let (octets, _) = expect_der_tlv(val_set.value, 0x04, target)?;
            if octets.value == expected.as_slice() {
                return Ok(());
            }
            return Err(MsiError::SignatureVerification {
                target: target.to_string(),
                reason: "PKCS#9 messageDigest attribute does not match SpcIndirectDataContent"
                    .to_string(),
            });
        }
    }
    Err(MsiError::SignatureVerification {
        target: target.to_string(),
        reason: "Missing PKCS#9 messageDigest in SignerInfo authenticatedAttributes".to_string(),
    })
}

/// Encodes a definite-length `ASN.1 DER` `TLV` element from `tag` and `content`.
///
/// # Arguments
///
/// * `tag` - 1-byte `ASN.1 DER` tag.
/// * `content` - Inner value bytes.
///
/// # Returns
///
/// Canonical minimal-length `DER` `TLV` byte vector.
#[must_use]
pub(crate) fn der_encode_tlv(tag: u8, content: &[u8]) -> Vec<u8> {
    let len = content.len();
    let be = len.to_be_bytes();
    let mut out = Vec::with_capacity(len.saturating_add(6));
    out.push(tag);
    if len < 128 {
        out.push(
            be.get(be.len().saturating_sub(1))
                .copied()
                .unwrap_or_default(),
        );
    } else if len <= 0xFF {
        out.push(0x81);
        out.push(
            be.get(be.len().saturating_sub(1))
                .copied()
                .unwrap_or_default(),
        );
    } else {
        out.push(0x82);
        out.extend_from_slice(be.get(be.len().saturating_sub(2)..).unwrap_or_default());
    }
    out.extend_from_slice(content);
    out
}

/// Encodes an unsigned big-endian integer as a positive `ASN.1 DER` `INTEGER` (`0x02`).
///
/// # Arguments
///
/// * `magnitude` - Unsigned big-endian integer bytes.
///
/// # Returns
///
/// Canonical `DER` `INTEGER` `TLV` with a leading `0x00` sign byte added when MSB >= `0x80`.
#[must_use]
pub(crate) fn der_encode_uint(magnitude: &[u8]) -> Vec<u8> {
    let trimmed = trim_asn1_uint(magnitude);
    if trimmed.first().copied().unwrap_or(0) >= 0x80 {
        let mut padded = Vec::with_capacity(trimmed.len().saturating_add(1));
        padded.push(0x00);
        padded.extend_from_slice(trimmed);
        der_encode_tlv(0x02, &padded)
    } else {
        der_encode_tlv(0x02, trimmed)
    }
}
