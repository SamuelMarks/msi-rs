//! Fuzz Testing Harnesses for Container Formats, Compression, Cryptography, and Parsers.
//!
//! Provides deterministic, panic-free fuzzing entrypoints compatible with `cargo-fuzz` and
//! `libFuzzer` across every binary and text parser in `msi`:
//! - [`fuzz_cfbf_parse`]: Compound File Binary (`[MS-CFB]`) header, FAT, and directory parsing.
//! - [`fuzz_cab_decompress`] & [`fuzz_cab_quantum`]: `MSZIP`, `LZX`, and `Quantum` cabinet codecs.
//! - [`fuzz_wim_parse_and_decompress`]: `WIM`/`ESD` `WimHeader`, `SecurityData`, `DirectoryEntry`,
//!   `decompress_xpress`, `decompress_xpress_huffman`, and `LzmsState`.
//! - [`fuzz_offline_hive`]: Windows `regf`/`hbin` [`OfflineRegistryHive::from_bytes`] parser.
//! - [`fuzz_squid_guid`]: Windows Installer `SQUID` and canonical [`Guid`] / [`Squid`] parsers.
//! - [`fuzz_signature_verify`]: `ASN.1 DER` `PKCS#7` Authenticode and `X.509` [`SignatureValidator`].
//! - [`fuzz_sql_query_parse`]: MSI SQL lexer/parser/executor, schema bitmasks, and XML parser.
//! - [`fuzz_condition_eval`]: Windows Installer condition evaluator and formatted-string expander.

use crate::cab::lzx::LzxState;
use crate::cab::mszip::MszipDecompressor;
use crate::cab::quantum::QuantumDecompressor;
use crate::cfb::header::CfbHeader;
use crate::cfb::reader::CfbReader;
use crate::database::column::ColumnDef;
use crate::execution::properties::EvaluationContext;
use crate::execution::signature::SignatureValidator;
use crate::platform::hive::OfflineRegistryHive;
use crate::platform::squid::{decode_squid, encode_squid, Guid, Squid};
use crate::wim::header::WimHeader;
use crate::wim::lzms::LzmsState;
use crate::wim::metadata::DirectoryEntry;
use crate::wim::security::SecurityData;
use crate::wim::xpress::{decompress_xpress, decompress_xpress_huffman};
use crate::wix::xml::XmlParser;
use std::io::Cursor;

/// Fuzzing harness targeting Compound File Binary Format (`[MS-CFB]`) parsing.
///
/// # Arguments
///
/// * `data` - Arbitrary or mutated container byte slice.
///
/// # Returns
///
/// `true` if `data` parsed as a valid `CFB` container, `false` otherwise.
#[must_use]
pub fn fuzz_cfbf_parse(data: &[u8]) -> bool {
    if CfbHeader::parse(data).is_ok() {
        if let Ok(reader) = CfbReader::new(data) {
            std::hint::black_box(reader.entries());
            drop(reader.find_entry("\u{0005}SummaryInformation"));
            drop(reader.read_stream("!_Tables"));
            return true;
        }
    }
    false
}

/// Fuzzing harness targeting Cabinet `MSZIP` and `LZX` decompression engines.
///
/// # Arguments
///
/// * `data` - Arbitrary or mutated compressed block bytes.
///
/// # Returns
///
/// `true` if either `MSZIP` or `LZX` decompressed a block without error, `false` otherwise.
#[must_use]
pub fn fuzz_cab_decompress(data: &[u8]) -> bool {
    let out_len = data.first().map_or(16, |&b| usize::from(b).max(1));
    let payload = data.get(1..).unwrap_or(&[]);

    let mut mszip = MszipDecompressor::new();
    let mszip_ok = mszip.decompress_block(payload, out_len).is_ok();

    let window_bits = data.first().copied().unwrap_or(15);
    let lzx_ok = LzxState::new(window_bits)
        .and_then(|mut lzx| lzx.decompress_block(payload, out_len))
        .is_ok();

    mszip_ok | lzx_ok
}

/// Fuzzing harness targeting the Cabinet `Quantum` arithmetic range decompressor.
///
/// # Arguments
///
/// * `data` - Arbitrary byte slice where byte `0` selects `window_bits` and `1..` supplies compressed data.
///
/// # Returns
///
/// `true` if `QuantumDecompressor` decoded the target block cleanly, `false` otherwise.
#[must_use]
pub fn fuzz_cab_quantum(data: &[u8]) -> bool {
    let Some((&window_bits, rest)) = data.split_first() else {
        return false;
    };
    let out_len = rest.first().map_or(8, |&b| usize::from(b).max(1));
    let payload = rest.get(1..).unwrap_or(&[]);
    QuantumDecompressor::new(window_bits)
        .and_then(|mut q| q.decompress_block(payload, out_len))
        .is_ok()
}

/// Fuzzing harness targeting `WIM` / `ESD` headers, `SecurityData`, `DirectoryEntry`, and `XPRESS` / `LZMS` codecs.
///
/// # Arguments
///
/// * `data` - Arbitrary byte slice fed to all WIM structural parsers and chunk decompressors.
///
/// # Returns
///
/// `true` if at least one WIM structure or compressed chunk decoded cleanly, `false` otherwise.
#[must_use]
pub fn fuzz_wim_parse_and_decompress(data: &[u8]) -> bool {
    let hdr_ok = WimHeader::read(Cursor::new(data)).is_ok();
    let sec_ok = (!data.is_empty()) && SecurityData::parse(data).is_ok();
    let dir_ok = DirectoryEntry::parse(data).is_ok();

    let out_len = data.first().map_or(16, |&b| usize::from(b).max(1));
    let payload = data.get(1..).unwrap_or(&[]);
    let plain_xpress_ok = decompress_xpress(payload, out_len).is_ok();
    let huff_xpress_ok = decompress_xpress_huffman(payload, out_len).is_ok();
    let lzms_ok = LzmsState::new(65_536, payload)
        .and_then(|mut st| st.decompress(payload, out_len))
        .is_ok();

    hdr_ok | sec_ok | dir_ok | plain_xpress_ok | huff_xpress_ok | lzms_ok
}

/// Fuzzing harness targeting offline Windows Registry `regf`/`hbin` hive parsing.
///
/// # Arguments
///
/// * `data` - Arbitrary candidate `regf` hive byte slice.
///
/// # Returns
///
/// `true` if `OfflineRegistryHive::from_bytes` parsed `data` as a valid hive, `false` otherwise.
#[must_use]
pub fn fuzz_offline_hive(data: &[u8]) -> bool {
    OfflineRegistryHive::from_bytes(data).is_ok()
}

/// Fuzzing harness targeting `SQUID` and canonical `GUID` bidirectional parsers.
///
/// # Arguments
///
/// * `input` - Arbitrary candidate `GUID` or 32-character `SQUID` string.
///
/// # Returns
///
/// `true` if `input` parsed as either a valid `GUID` or a valid `SQUID`, `false` otherwise.
#[must_use]
pub fn fuzz_squid_guid(input: &str) -> bool {
    let guid_ok = encode_squid(input).is_ok() && input.parse::<Guid>().is_ok();
    let squid_ok = decode_squid(input).is_ok() && input.parse::<Squid>().is_ok();
    guid_ok | squid_ok
}

/// Fuzzing harness targeting `ASN.1 DER` `PKCS#7` Authenticode and `CFB` digital signature verification.
///
/// # Arguments
///
/// * `data` - Arbitrary `CFB`, `PKCS#7` `SignedData`, or `X.509` `DER` byte slice.
///
/// # Returns
///
/// `true` if `data` contains a cryptographically verified Authenticode or self-signed `X.509` signature.
#[must_use]
pub fn fuzz_signature_verify(data: &[u8]) -> bool {
    let validated = SignatureValidator::validate_bytes(data, "fuzz.msi").unwrap_or(false);
    let extracted = SignatureValidator::extract_signature_from_bytes(data, "fuzz.msi").is_ok();
    validated & extracted
}

/// Fuzzing harness targeting SQL query lexing/parsing/execution, column bitmask decoding, and XML parsing.
///
/// # Arguments
///
/// * `data` - Raw SQL query, schema bitmask integer, or XML text.
///
/// # Returns
///
/// `true` if `data` decoded as valid SQL, a valid column bitmask, or a valid XML document, `false` otherwise.
#[must_use]
pub fn fuzz_sql_query_parse(data: &str) -> bool {
    let col_ok = data
        .parse::<u16>()
        .ok()
        .and_then(|bitmask| ColumnDef::from_bitmask("FuzzCol", bitmask).ok())
        .is_some();
    let xml_ok = XmlParser::new().parse(data).is_ok();
    let sql_ok = crate::database::sql::Lexer::new(data)
        .tokenize()
        .and_then(|tokens| crate::database::sql::Parser::new(tokens).parse())
        .is_ok();
    if sql_ok {
        let mut db = crate::wix::LinkedDatabase::default();
        drop(crate::database::sql::execute_sql(&mut db, data, &[]));
    }
    col_ok | xml_ok | sql_ok
}

/// Fuzzing harness targeting Windows Installer condition expression evaluation.
///
/// # Arguments
///
/// * `expression` - Arbitrary condition expression string.
///
/// # Returns
///
/// `true` if the condition evaluated without syntax error, `false` otherwise.
#[must_use]
pub fn fuzz_condition_eval(expression: &str) -> bool {
    let mut context = EvaluationContext::new();
    context.set_property("VersionNT", "601");
    context.set_property("ALLUSERS", "1");
    context.set_property("INSTALLDIR", r"C:\Program Files\App");

    let eval_ok = context.evaluate_condition(expression).is_ok();
    drop(context.format_string(expression));
    eval_ok
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cab::mszip::MszipCompressor;
    use crate::cab::quantum::QuantumCompressor;
    use crate::cfb::header::CfbVersion;
    use crate::cfb::writer::CfbWriter;
    use crate::error::Result;
    use crate::execution::signature::{
        build_self_signed_x509_der, sign_cfb_authenticode, DigestAlgorithm, SigningKey,
    };
    use crate::wim::lzms::compress_lzms;

    /// Verifies `fuzz_cfbf_parse` rejects malformed containers and accepts valid `CFB` archives.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError`](crate::MsiError) if constructing the valid `CFB` fixture fails.
    #[test]
    fn test_fuzz_cfbf_parse_corpus() -> Result<()> {
        crate::check!(!fuzz_cfbf_parse(&[]));
        crate::check!(!fuzz_cfbf_parse(b"\xD0\xCF\x11\xE0\xA1\xB1\x1A\xE1"));
        crate::check!(!fuzz_cfbf_parse(&[0u8; 512]));

        let mut sig_hdr = vec![0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1];
        sig_hdr.extend_from_slice(&[0u8; 100]);
        crate::check!(!fuzz_cfbf_parse(&sig_hdr));

        let hdr_bytes = CfbHeader::new(CfbVersion::V3).to_bytes();
        crate::check!(!fuzz_cfbf_parse(&hdr_bytes));

        let mut writer = CfbWriter::new(CfbVersion::V3);
        writer.add_stream("\u{0005}SummaryInformation", &[1, 2, 3, 4])?;
        writer.add_stream("!_Tables", &[5, 6, 7, 8])?;
        let cfb_bytes = writer.build();
        crate::check!(fuzz_cfbf_parse(&cfb_bytes));
        Ok(())
    }

    /// Verifies `fuzz_cab_decompress` and `fuzz_cab_quantum` on both valid compressed frames and corrupt inputs.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError`](crate::MsiError) if compressing valid MSZIP or Quantum test blocks fails.
    #[test]
    fn test_fuzz_cab_and_quantum_corpus() -> Result<()> {
        crate::check!(!fuzz_cab_decompress(&[]));
        crate::check!(!fuzz_cab_decompress(b"\x10CK\x00\x00"));
        crate::check!(!fuzz_cab_decompress(&[15, 0xFF, 0xFF, 0xFF]));

        let raw = b"Hello MSZIP Fuzz!";
        let mszip_block = MszipCompressor::new().compress(raw)?;
        let mut valid_mszip_fuzz = vec![u8::try_from(raw.len()).unwrap_or(1)];
        valid_mszip_fuzz.extend_from_slice(&mszip_block);
        crate::check!(fuzz_cab_decompress(&valid_mszip_fuzz));

        crate::check!(!fuzz_cab_quantum(&[]));
        crate::check!(!fuzz_cab_quantum(&[3]));
        crate::check!(!fuzz_cab_quantum(&[15, 8]));

        let mut qcomp = QuantumCompressor::new(10)?;
        let qblock = qcomp.compress(b"QuantumFuzzData!");
        let mut valid_q_fuzz = vec![10u8, 16u8];
        valid_q_fuzz.extend_from_slice(&qblock);
        crate::check!(fuzz_cab_quantum(&valid_q_fuzz));
        Ok(())
    }

    /// Verifies `fuzz_wim_parse_and_decompress`, `fuzz_offline_hive`, `fuzz_squid_guid`, and `fuzz_signature_verify`.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError`](crate::MsiError) if building valid hive or Authenticode fixtures fails.
    #[test]
    fn test_fuzz_wim_hive_squid_and_signature_corpus() -> Result<()> {
        crate::check!(!fuzz_wim_parse_and_decompress(&[]));
        let corrupt_wim = [4, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF];
        crate::check!(!fuzz_wim_parse_and_decompress(&corrupt_wim));

        let lzms_payload = compress_lzms(b"LZMS-Fuzz!");
        let mut lzms_fuzz = vec![10u8];
        lzms_fuzz.extend_from_slice(&lzms_payload);
        crate::check!(fuzz_wim_parse_and_decompress(&lzms_fuzz));

        crate::check!(!fuzz_offline_hive(&[]));
        crate::check!(!fuzz_offline_hive(b"regf_corrupt"));
        let hive = OfflineRegistryHive::new("SYSTEM");
        let hive_bytes = hive.to_bytes();
        crate::check!(fuzz_offline_hive(&hive_bytes));

        crate::check!(!fuzz_squid_guid(""));
        crate::check!(!fuzz_squid_guid("not-a-guid-or-squid"));
        crate::check!(fuzz_squid_guid("{01234567-89AB-CDEF-0123-456789ABCDEF}"));
        crate::check!(fuzz_squid_guid("76543210BA98FEDC0123456789ABCDEF"));

        crate::check!(!fuzz_signature_verify(&[]));
        crate::check!(!fuzz_signature_verify(&[0x30, 0x03, 0x02, 0x01, 0x00]));

        let mut writer = CfbWriter::new(CfbVersion::V3);
        writer.add_stream("Payload", b"msi-table-bytes")?;
        let unsigned_cfb = writer.build();
        crate::check!(!fuzz_signature_verify(&unsigned_cfb));

        let key = SigningKey::EcdsaP256 {
            private_scalar: &[0x01; 32],
            nonce_k: &[0x02; 32],
        };
        let cert_der = build_self_signed_x509_der(
            &[0x01],
            "MsiRs",
            "MsiRs Root",
            "MsiRs Signer",
            DigestAlgorithm::Sha256,
            &key,
        )?;
        let signed_cfb = sign_cfb_authenticode(
            &unsigned_cfb,
            DigestAlgorithm::Sha256,
            &cert_der,
            &[0x01],
            "MsiRs",
            "MsiRs Root",
            &key,
        )?;
        crate::check!(fuzz_signature_verify(&signed_cfb));
        Ok(())
    }

    /// Verifies `fuzz_sql_query_parse` across valid SQL, valid XML, valid column bitmasks, and invalid inputs.
    #[test]
    fn test_fuzz_sql_query_parse_corpus() {
        assert!(fuzz_sql_query_parse("<Wix><Product/></Wix>"));
        assert!(fuzz_sql_query_parse(
            "SELECT * FROM `File` WHERE `Sequence` > 10"
        ));
        assert!(fuzz_sql_query_parse(
            "CREATE TABLE `Fuzz` (`Id` CHAR(32) NOT NULL PRIMARY KEY)"
        ));
        assert!(fuzz_sql_query_parse("3328"));
        assert!(!fuzz_sql_query_parse("2305"));
        assert!(!fuzz_sql_query_parse(""));
        assert!(!fuzz_sql_query_parse("<UnclosedTag"));
        assert!(!fuzz_sql_query_parse("SELECT FROM WHERE"));
    }

    /// Verifies `fuzz_condition_eval` returns exact boolean parse outcomes across valid and malformed expressions.
    #[test]
    fn test_fuzz_condition_eval_corpus() {
        let valid_corpus = [
            "",
            "1",
            "0",
            "VersionNT > 500",
            r#"VersionNT = "601" AND ALLUSERS"#,
            r#"VersionNT = "unclosed quote"#,
            "NOT (A OR B AND (C XOR D))",
            r#"PROP1 >< "substr""#,
            r#"PROP1 << "prefix" AND PROP1 >> "suffix""#,
            "&Feature = 3",
            "$Component = 1",
            "((((((((((nested))))))))))",
        ];
        for expr in valid_corpus {
            assert!(
                fuzz_condition_eval(expr),
                "expected valid condition expression `{expr}`"
            );
        }

        let invalid_corpus = [
            "(VersionNT >= 600",
            r#"~= "case_insensitive""#,
            "AND OR NOT XOR = <> < > <= >= ~= ~<> ~< ~>",
        ];
        for expr in invalid_corpus {
            assert!(
                !fuzz_condition_eval(expr),
                "expected syntax error for `{expr}`"
            );
        }
    }
}
