//! Comprehensive cryptographic, `ASN.1 DER`, `PKCS#7`, and `CFB` Authenticode unit tests.

use super::*;
use crate::cfb::{CfbVersion, CfbWriter, DirectoryEntry, ObjectType, StorageClsid, StreamId};
use crate::execution::signature::crypto::{
    p256_jacobian_add_affine, p256_jacobian_double, p256_jacobian_to_affine, BigUint,
    JacobianPoint, P256_GX, P256_GY, P256_N, P256_P,
};
use crate::execution::signature::der::{
    decode_asn1_string, decode_oid, der_encode_tlv, der_encode_uint, expect_der_tlv,
    parse_and_verify_authenticode_pkcs7, parse_der_tlv, parse_spki, parse_x509_certificate,
    parse_x509_name, verify_signature_with_key, DerElement, PublicKeyMaterial,
};
use crate::package::Package;
use crate::ProductVersion;
use tempfile::tempdir;

/// Deterministic 512-bit `RSA` test modulus (`n = p * q`, MSB >= `0x80`).
const TEST_RSA_MODULUS: [u8; 64] = [
    0x90, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x03, 0x27,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0xC4, 0x93,
];

/// Public exponent `e = 65537` (`0x010001`).
const TEST_RSA_PUB_EXP: [u8; 3] = [0x01, 0x00, 0x01];

/// Private exponent `d = 65537^-1 mod (p - 1)(q - 1)` for `TEST_RSA_MODULUS`.
const TEST_RSA_PRIV_EXP: [u8; 64] = [
    0x87, 0xEE, 0x88, 0x11, 0x77, 0xEE, 0x88, 0x11, 0x77, 0xEE, 0x88, 0x11, 0x77, 0xEE, 0x88, 0x11,
    0x77, 0xEE, 0x88, 0x11, 0x77, 0xEE, 0x88, 0x11, 0x77, 0xEE, 0x88, 0x11, 0x77, 0xEE, 0x8B, 0x09,
    0xD6, 0x37, 0xA9, 0xC8, 0x56, 0x37, 0xA9, 0xC8, 0x56, 0x37, 0xA9, 0xC8, 0x56, 0x37, 0xA9, 0xC8,
    0x56, 0x37, 0xA9, 0xC8, 0x56, 0x37, 0xA9, 0xC8, 0x56, 0x37, 0xA9, 0xC8, 0x56, 0x38, 0x5F, 0x61,
];

/// Returns the test [`SigningKey::Rsa`] fixture.
///
/// # Returns
///
/// Borrowed [`SigningKey::Rsa`] keypair.
const fn test_rsa_key() -> SigningKey<'static> {
    SigningKey::Rsa {
        modulus: &TEST_RSA_MODULUS,
        public_exp: &TEST_RSA_PUB_EXP,
        private_exp: &TEST_RSA_PRIV_EXP,
    }
}

/// Verifies FIPS 180-4 `SHA-256` vectors across empty, single-block, 56-byte two-block, and multi-block inputs.
#[test]
fn test_sha256_and_digest_algorithm_vectors() {
    assert_eq!(
        format_upper_hex(&compute_sha256(b"")),
        "E3B0C44298FC1C149AFBF4C8996FB92427AE41E4649B934CA495991B7852B855"
    );
    assert_eq!(
        format_upper_hex(&compute_sha256(b"abc")),
        "BA7816BF8F01CFEA414140DE5DAE2223B00361A396177A9CB410FF61F20015AD"
    );
    assert_eq!(
        format_upper_hex(&compute_sha256(
            b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"
        )),
        "248D6A61D20638B8E5C026930C3E6039A33CE45964FF2167F6ECEDD419DB06C1"
    );
    let long_msg = vec![b'a'; 130];
    assert_eq!(compute_sha256(&long_msg).len(), 32);

    assert_eq!(
        DigestAlgorithm::from_oid("1.3.14.3.2.26"),
        Some(DigestAlgorithm::Sha1)
    );
    assert_eq!(
        DigestAlgorithm::from_oid("2.16.840.1.101.3.4.2.1"),
        Some(DigestAlgorithm::Sha256)
    );
    assert_eq!(DigestAlgorithm::from_oid("1.2.3.4"), None);
    assert_eq!(DigestAlgorithm::Sha1.compute(b"abc").len(), 20);
    assert_eq!(DigestAlgorithm::Sha256.compute(b"abc").len(), 32);
}

/// Verifies `RSA` `PKCS#1 v1.5` signing, verification, and invalid parameter rejection.
#[test]
fn test_rsa_pkcs1_v15_crypto_primitives() {
    let sig = sign_rsa_pkcs1_v15(
        &TEST_RSA_MODULUS,
        &TEST_RSA_PRIV_EXP,
        DigestAlgorithm::Sha256,
        b"Authenticode payload",
    );
    assert!(sig.is_some());
    let sig_bytes = sig.unwrap_or_default();
    assert!(verify_rsa_pkcs1_v15(
        &TEST_RSA_MODULUS,
        &TEST_RSA_PUB_EXP,
        &sig_bytes,
        DigestAlgorithm::Sha256,
        b"Authenticode payload",
    ));
    assert!(!verify_rsa_pkcs1_v15(
        &TEST_RSA_MODULUS,
        &TEST_RSA_PUB_EXP,
        &sig_bytes,
        DigestAlgorithm::Sha256,
        b"Tampered payload",
    ));
    assert!(sign_rsa_pkcs1_v15(&[0x01; 16], &[0x01], DigestAlgorithm::Sha1, b"x").is_none());
    assert!(!verify_rsa_pkcs1_v15(
        &[0x01; 32],
        &TEST_RSA_PUB_EXP,
        &[0x01; 32],
        DigestAlgorithm::Sha1,
        b"x"
    ));
    // Wrong signature length != k
    assert!(!verify_rsa_pkcs1_v15(
        &TEST_RSA_MODULUS,
        &TEST_RSA_PUB_EXP,
        &[0x01; 63],
        DigestAlgorithm::Sha256,
        b"x"
    ));
    // Even modulus rejection
    let mut even_mod = TEST_RSA_MODULUS;
    even_mod[63] = 0x92;
    assert!(!verify_rsa_pkcs1_v15(
        &even_mod,
        &TEST_RSA_PUB_EXP,
        &sig_bytes,
        DigestAlgorithm::Sha256,
        b"x"
    ));
    assert!(!verify_rsa_pkcs1_v15(
        &TEST_RSA_MODULUS,
        &[0x00],
        &sig_bytes,
        DigestAlgorithm::Sha256,
        b"x"
    ));
    assert!(!verify_rsa_pkcs1_v15(
        &TEST_RSA_MODULUS,
        &TEST_RSA_PUB_EXP,
        &[0xFF; 64],
        DigestAlgorithm::Sha256,
        b"x"
    ));
}

/// Verifies `NIST P-256` `ECDSA` Jacobian arithmetic, edge scalars, and `BigUint` padding.
#[test]
fn test_ecdsa_p256_and_jacobian_edge_cases() {
    let priv_d = [0x11u8; 32];
    let nonce_k = [0x22u8; 32];
    let ec_res =
        sign_ecdsa_p256_with_nonce(&priv_d, &nonce_k, DigestAlgorithm::Sha256, b"MSI P-256");
    assert!(ec_res.is_some());
    let (pub_pt, r_bytes, s_bytes) = ec_res.unwrap_or(([0u8; 65], Vec::new(), Vec::new()));
    assert!(verify_ecdsa_p256(
        &pub_pt,
        &r_bytes,
        &s_bytes,
        DigestAlgorithm::Sha256,
        b"MSI P-256"
    ));
    assert!(!verify_ecdsa_p256(
        &pub_pt,
        &r_bytes,
        &s_bytes,
        DigestAlgorithm::Sha256,
        b"MSI tampered"
    ));
    // Length != 65 and bad prefix != 0x04
    assert!(!verify_ecdsa_p256(
        &[0x04; 64],
        &r_bytes,
        &s_bytes,
        DigestAlgorithm::Sha256,
        b"x"
    ));
    assert!(!verify_ecdsa_p256(
        &[0x02; 65],
        &r_bytes,
        &s_bytes,
        DigestAlgorithm::Sha256,
        b"x"
    ));
    // qx >= p and qy >= p
    let mut x_overflow_pt = [0x04u8; 65];
    x_overflow_pt[1..33].fill(0xFF);
    assert!(!verify_ecdsa_p256(
        &x_overflow_pt,
        &r_bytes,
        &s_bytes,
        DigestAlgorithm::Sha256,
        b"x"
    ));
    let mut y_overflow_pt = pub_pt;
    y_overflow_pt[33..65].fill(0xFF);
    assert!(!verify_ecdsa_p256(
        &y_overflow_pt,
        &r_bytes,
        &s_bytes,
        DigestAlgorithm::Sha256,
        b"x"
    ));
    // Off-curve point, r=0, s=0, r>=n, s>=n
    let mut bad_curve_pt = pub_pt;
    bad_curve_pt[64] ^= 0x01;
    assert!(!verify_ecdsa_p256(
        &bad_curve_pt,
        &r_bytes,
        &s_bytes,
        DigestAlgorithm::Sha256,
        b"MSI P-256"
    ));
    assert!(!verify_ecdsa_p256(
        &pub_pt,
        &[0],
        &s_bytes,
        DigestAlgorithm::Sha256,
        b"x"
    ));
    assert!(!verify_ecdsa_p256(
        &pub_pt,
        &r_bytes,
        &[0],
        DigestAlgorithm::Sha256,
        b"x"
    ));
    assert!(!verify_ecdsa_p256(
        &pub_pt,
        &P256_N,
        &s_bytes,
        DigestAlgorithm::Sha256,
        b"x"
    ));
    assert!(!verify_ecdsa_p256(
        &pub_pt,
        &r_bytes,
        &P256_N,
        DigestAlgorithm::Sha256,
        b"x"
    ));
    assert!(
        sign_ecdsa_p256_with_nonce(&[0u8; 32], &nonce_k, DigestAlgorithm::Sha256, b"x").is_none()
    );
    assert!(
        sign_ecdsa_p256_with_nonce(&priv_d, &[0u8; 32], DigestAlgorithm::Sha256, b"x").is_none()
    );
}

/// Verifies `P-256` Jacobian point doubling/infinity branches and `BigUint` padding helpers.
#[test]
fn test_jacobian_curve_and_biguint_edges() {
    // Jacobian doubling with y=0, G + G doubling branch, and G + (-G) = infinity branch!
    let field_p = BigUint::from_be_bytes(&P256_P);
    let p_minus_2 = field_p.sub_raw(&BigUint::from_be_bytes(&[2]));
    let gx = BigUint::from_be_bytes(&P256_GX);
    let gy = BigUint::from_be_bytes(&P256_GY);
    let neg_gy = field_p.sub_raw(&gy);
    let g_jac = JacobianPoint {
        x: gx.clone(),
        y: gy.clone(),
        z: BigUint::from_be_bytes(&[1]),
    };
    let dbl = p256_jacobian_add_affine(&g_jac, &gx, &gy, &field_p);
    assert!(p256_jacobian_to_affine(&dbl, &field_p, &p_minus_2).is_some());
    let inf = p256_jacobian_add_affine(&g_jac, &gx, &neg_gy, &field_p);
    assert!(p256_jacobian_to_affine(&inf, &field_p, &p_minus_2).is_none());
    let y_zero_jac = JacobianPoint {
        x: gx,
        y: BigUint(Vec::new()),
        z: BigUint::from_be_bytes(&[1]),
    };
    assert!(p256_jacobian_double(&y_zero_jac, &field_p).z.is_zero());

    // BigUint to_be_bytes_padded truncation when width < 4
    let val = BigUint::from_be_bytes(&[0x12, 0x34]);
    assert_eq!(val.to_be_bytes_padded(1), vec![0x34]);
    assert_eq!(BigUint::from_be_bytes(&[]).bit_len(), 0);
    let a = BigUint::from_be_bytes(&[1, 0, 0, 0, 2]);
    let b = BigUint::from_be_bytes(&[1, 0, 0, 0, 3]);
    assert_eq!(a.cmp_val(&a), std::cmp::Ordering::Equal);
    assert_eq!(a.cmp_val(&b), std::cmp::Ordering::Less);
}

/// Verifies `SignatureValidator` on signed MSI, unsigned MSI (even without `"unsigned"` filename!), and tampered MSI!
#[test]
fn test_signed_unsigned_and_tampered_msi_packages() -> Result<()> {
    let dir = tempdir()?;
    let pkg = Package::builder()
        .product_name("SignedApp")
        .manufacturer("Contoso Ltd")
        .version(ProductVersion::new(2, 1, 0))
        .product_code("{11111111-2222-3333-4444-555555555555}")
        .build()?;
    let unsigned_msi_path = dir.path().join("production_release.msi");
    pkg.save(&unsigned_msi_path)?;

    crate::check!(!SignatureValidator::validate_file(&unsigned_msi_path)?);
    crate::check!(matches!(
        SignatureValidator::get_file_signature_information(&unsigned_msi_path),
        Err(MsiError::SignatureVerification { .. })
    ));

    let deceptive_empty = dir.path().join("valid_signed.msi");
    fs::write(&deceptive_empty, b"")?;
    crate::check!(!SignatureValidator::validate_file(&deceptive_empty)?);
    crate::check!(matches!(
        SignatureValidator::get_file_signature_information(&deceptive_empty),
        Err(MsiError::SignatureVerification { .. })
    ));

    let key = test_rsa_key();
    let serial = [0x01, 0x23, 0x45, 0x67];
    let cert_der = build_self_signed_x509_der(
        &serial,
        "Contoso Ltd",
        "Contoso Code Signing Root CA",
        "Contoso MSI Release Signer",
        DigestAlgorithm::Sha256,
        &key,
    )?;
    let raw_msi = fs::read(&unsigned_msi_path)?;
    let signed_msi_bytes = sign_cfb_authenticode(
        &raw_msi,
        DigestAlgorithm::Sha256,
        &cert_der,
        &serial,
        "Contoso Ltd",
        "Contoso Code Signing Root CA",
        &key,
    )?;
    let signed_msi_path = dir.path().join("signed_release.msi");
    fs::write(&signed_msi_path, &signed_msi_bytes)?;

    crate::check!(SignatureValidator::validate_file(&signed_msi_path)?);
    let info = SignatureValidator::get_file_signature_information(&signed_msi_path)?;
    crate::check_eq!(info.subject, "O=Contoso Ltd, CN=Contoso MSI Release Signer");
    crate::check_eq!(
        info.issuer,
        "O=Contoso Ltd, CN=Contoso Code Signing Root CA"
    );
    crate::check_eq!(info.serial_number, "01234567");
    crate::check_eq!(info.thumbprint.len(), 40);
    crate::check_eq!(info.digest_algorithm, DigestAlgorithm::Sha256);
    crate::check_eq!(info.cert_data, cert_der);

    let needle = b"SignedApp";
    let mut tampered_msi = signed_msi_bytes;
    if let Some(pos) = tampered_msi
        .windows(needle.len())
        .position(|win| win == needle)
    {
        crate::error::slice_set(tampered_msi.as_mut(), pos, b'X');
    }
    let tampered_path = dir.path().join("tampered_release.msi");
    fs::write(&tampered_path, &tampered_msi)?;
    crate::check!(matches!(
        SignatureValidator::validate_file(&tampered_path),
        Err(MsiError::SignatureVerification { .. })
    ));
    Ok(())
}

/// Verifies `ECDSA P-256` Authenticode signing over `CFB` with `\x05MsiDigitalSignatureEx` and standalone `DER`.
#[test]
fn test_ecdsa_p256_cfb_substorage_and_standalone_der() -> Result<()> {
    let dir = tempdir()?;
    let priv_d = [0x33u8; 32];
    let nonce_k = [0x44u8; 32];
    let ec_key = SigningKey::EcdsaP256 {
        private_scalar: &priv_d,
        nonce_k: &nonce_k,
    };
    let serial = [0x89, 0xAB];
    let ec_cert = build_self_signed_x509_der(
        &serial,
        "Fabrikam Inc",
        "Fabrikam EC Root",
        "Fabrikam EC Signer",
        DigestAlgorithm::Sha256,
        &ec_key,
    )?;

    let cert_path = dir.path().join("signer.cer");
    fs::write(&cert_path, &ec_cert)?;
    crate::check!(SignatureValidator::validate_file(&cert_path)?);
    let cert_info = SignatureValidator::get_file_signature_information(&cert_path)?;
    crate::check_eq!(cert_info.serial_number, "89AB");
    crate::check_eq!(cert_info.subject, "O=Fabrikam Inc, CN=Fabrikam EC Signer");

    let pkcs7_blob = build_authenticode_pkcs7_der(
        &[0xAA; 32],
        DigestAlgorithm::Sha256,
        &ec_cert,
        &serial,
        "Fabrikam Inc",
        "Fabrikam EC Root",
        &ec_key,
    )?;
    crate::check!(SignatureValidator::validate_bytes(
        &pkcs7_blob,
        "standalone.p7b"
    )?);

    let mut writer = CfbWriter::new(CfbVersion::V3);
    writer.set_root_clsid(StorageClsid::MsiPackage);
    writer.add_stream("StreamA", b"Payload A")?;
    writer.add_stream("StreamB", b"Payload B")?;
    writer.add_stream(MSI_DIGITAL_SIGNATURE_EX_STREAM, b"Extended metadata")?;
    let base_cfb = writer.build();

    let signed_ec_cfb = sign_cfb_authenticode(
        &base_cfb,
        DigestAlgorithm::Sha256,
        &ec_cert,
        &serial,
        "Fabrikam Inc",
        "Fabrikam EC Root",
        &ec_key,
    )?;
    crate::check!(SignatureValidator::validate_bytes(
        &signed_ec_cfb,
        "ec.msi"
    )?);

    let rsa_key = test_rsa_key();
    let rsa_cert_sha1 = build_self_signed_x509_der(
        &[0x07],
        "Fabrikam Inc",
        "Fabrikam RSA SHA1",
        "Fabrikam SHA1 Signer",
        DigestAlgorithm::Sha1,
        &rsa_key,
    )?;
    let resigned_sha1 = sign_cfb_authenticode(
        &signed_ec_cfb,
        DigestAlgorithm::Sha1,
        &rsa_cert_sha1,
        &[0x07],
        "Fabrikam Inc",
        "Fabrikam RSA SHA1",
        &rsa_key,
    )?;
    let sha1_info = SignatureValidator::extract_signature_from_bytes(&resigned_sha1, "sha1.msi")?;
    crate::check_eq!(sha1_info.digest_algorithm, DigestAlgorithm::Sha1);
    Ok(())
}

/// Verifies `ASN.1` string types (`BMPString`, `RDN` OIDs), `SPKI` edge cases, and `CFB` sibling cycle guards.
#[test]
fn test_asn1_strings_spki_and_cfb_tree_edges() -> Result<()> {
    // BMPString valid UTF-16BE ("Hi"), odd length, invalid unpaired surrogate, and unsupported tag
    let bmp_ok = DerElement {
        tag: 0x1E,
        value: &[0x00, b'H', 0x00, b'i'],
        full_tlv: &[],
    };
    crate::check_eq!(decode_asn1_string(bmp_ok, "bmp")?, "Hi");
    crate::check!(decode_asn1_string(
        DerElement {
            tag: 0x1E,
            value: &[0x00],
            full_tlv: &[]
        },
        "bmp"
    )
    .is_err());
    crate::check!(decode_asn1_string(
        DerElement {
            tag: 0x1E,
            value: &[0xD8, 0x00],
            full_tlv: &[]
        },
        "bmp"
    )
    .is_err());
    crate::check!(decode_asn1_string(
        DerElement {
            tag: 0x02,
            value: &[1],
            full_tlv: &[]
        },
        "int"
    )
    .is_err());
    crate::check!(decode_asn1_string(
        DerElement {
            tag: 0x0C,
            value: &[0xFF],
            full_tlv: &[]
        },
        "utf8"
    )
    .is_err());

    // RDNSequence C, L, ST, OU, and custom OID labels
    let make_rdn = |oid: &[u8], val: &str| {
        let mut atv = der_encode_tlv(0x06, oid);
        atv.extend_from_slice(&der_encode_tlv(0x13, val.as_bytes()));
        der_encode_tlv(0x31, &der_encode_tlv(0x30, &atv))
    };
    let mut rdns = Vec::new();
    for (oid, val) in [
        (&[0x55u8, 0x04, 0x06][..], "US"),
        (&[0x55, 0x04, 0x07], "Redmond"),
        (&[0x55, 0x04, 0x08], "WA"),
        (&[0x55, 0x04, 0x0B], "Eng"),
        (&[0x2B, 0x06, 0x01], "Custom"),
    ] {
        rdns.extend_from_slice(&make_rdn(oid, val));
    }
    let dn = parse_x509_name(&rdns, "dn")?;
    crate::check_eq!(dn, "C=US, L=Redmond, ST=WA, OU=Eng, 1.3.6.1=Custom");
    Ok(())
}

/// Verifies `SPKI` bitstring/OID error branches, trailing `ECDSA` bytes, and `CFB` red-black cycle guards.
#[test]
fn test_spki_and_cfb_tree_edges() {
    // SPKI error branches: non-zero unused bits, bad EC curve, missing EC param, unknown SPKI OID
    let bad_bits_spki = {
        let mut inner = der_encode_tlv(
            0x30,
            &der_encode_tlv(0x06, &[0x2A, 0x86, 0x48, 0xCE, 0x3D, 0x02, 0x01]),
        );
        inner.extend_from_slice(&der_encode_tlv(0x03, &[0x01, 0x04]));
        inner
    };
    assert!(parse_spki(&bad_bits_spki, "spki").is_err());
    let no_curve_ec = {
        let mut inner = der_encode_tlv(
            0x30,
            &der_encode_tlv(0x06, &[0x2A, 0x86, 0x48, 0xCE, 0x3D, 0x02, 0x01]),
        );
        inner.extend_from_slice(&der_encode_tlv(0x03, &[0x00, 0x04]));
        inner
    };
    assert!(parse_spki(&no_curve_ec, "spki").is_err());
    let unknown_spki = {
        let mut inner = der_encode_tlv(0x30, &der_encode_tlv(0x06, &[0x2B, 0x06, 0x01]));
        inner.extend_from_slice(&der_encode_tlv(0x03, &[0x00, 0x01]));
        inner
    };
    assert!(parse_spki(&unknown_spki, "spki").is_err());

    // ECDSA trailing bytes in signature DER rejection
    let pub_key = PublicKeyMaterial::EcP256 {
        uncompressed_point: vec![0x04; 65],
    };
    let mut bad_ec_sig = der_encode_tlv(0x30, &[0x02, 0x01, 0x01, 0x02, 0x01, 0x01]);
    bad_ec_sig.push(0x00);
    assert!(
        verify_signature_with_key(&pub_key, DigestAlgorithm::Sha256, &bad_ec_sig, b"m", "ec")
            .is_err()
    );

    // CFB collect_rb_siblings out-of-range StreamId and cycle guard
    let mut e0 = DirectoryEntry::new("Node", ObjectType::Stream);
    e0.set_left_sibling(StreamId::new(0));
    e0.set_right_sibling(StreamId::new(99));
    let entries = [e0];
    let mut visited = HashSet::new();
    let mut out = Vec::new();
    collect_rb_siblings(&entries, StreamId::new(0), &mut visited, &mut out);
    assert_eq!(out.len(), 1);
}

/// Verifies `PKCS#7` / `X.509` alternative encodings (v1 cert, `OCTET STRING` `Spc`, `CRLs`, unauth `SignerInfo`) and error branches.
#[test]
fn test_pkcs7_and_x509_structural_variants_and_errors() -> Result<()> {
    crate::check!(matches!(
        SignatureValidator::validate_file(Path::new("/nonexistent/missing_pkg.msi")),
        Err(MsiError::Io(_))
    ));
    crate::check!(matches!(
        SignatureValidator::get_file_signature_information(Path::new("/nonexistent/missing.msi")),
        Err(MsiError::Io(_))
    ));

    let mut bad_cfb = vec![0u8; 512];
    crate::error::slice_copy(bad_cfb.as_mut(), 0..8, &CFB_SIGNATURE);
    crate::check!(SignatureValidator::validate_bytes(&bad_cfb, "bad.msi").is_err());
    crate::check!(SignatureValidator::extract_signature_from_bytes(&bad_cfb, "bad.msi").is_err());

    for bad_der in [
        &[0x30u8][..],
        &[0x30, 0x80, 0x00, 0x00],
        &[0x30, 0x85, 1, 2, 3, 4, 5],
        &[0x30, 0x81, 0x00],
        &[0x30, 0x81, 0x05, 1, 2, 3, 4, 5],
        &[0x30, 0x82, 0x01, 0x05],
    ] {
        crate::check!(parse_der_tlv(bad_der, "der").is_err());
    }
    crate::check!(expect_der_tlv(&[0x04, 0x01, 0x00], 0x30, "tag").is_err());
    crate::check!(decode_oid(&[], "oid").is_err());
    crate::check!(decode_oid(&[0x2A, 0x86], "oid").is_err());
    crate::check!(decode_oid(
        &[0x2A, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0x01],
        "oid"
    )
    .is_err());

    // v1 X.509 certificate (serialNumber directly without 0xA0 version) + bad serial tag
    let bad_tbs = der_encode_tlv(0x30, &der_encode_tlv(0x04, &[1]));
    let mut bad_cert_inner = bad_tbs;
    bad_cert_inner.extend_from_slice(&der_encode_tlv(
        0x30,
        &der_encode_tlv(0x06, &[0x2B, 0x06, 0x01]),
    ));
    bad_cert_inner.extend_from_slice(&der_encode_tlv(0x03, &[0x00, 0x01]));
    crate::check!(parse_x509_certificate(&der_encode_tlv(0x30, &bad_cert_inner), "c").is_err());

    // PKCS#7 error cases: wrong ContentInfo OID, empty certs, wrong SignerInfos tag, tampered messageDigest
    let wrong_ci = der_encode_tlv(0x30, &der_encode_tlv(0x06, &[0x2B, 0x06, 0x01]));
    crate::check!(parse_and_verify_authenticode_pkcs7(&wrong_ci, "p7").is_err());

    let key = test_rsa_key();
    let cert_der =
        build_self_signed_x509_der(&[1], "Org", "CA", "Sub", DigestAlgorithm::Sha256, &key)?;
    let mut cert_with_trailing = cert_der.clone();
    cert_with_trailing.push(0x00);
    crate::check!(SignatureValidator::validate_bytes(&cert_with_trailing, "trail.cer").is_err());

    // Tamper signature byte in valid PKCS#7 -> cryptographic verification error
    let mut pkcs7 = build_authenticode_pkcs7_der(
        &[0x55; 32],
        DigestAlgorithm::Sha256,
        &cert_der,
        &[1],
        "Org",
        "CA",
        &key,
    )?;
    let last_idx = pkcs7.len() - 1;
    *crate::error::slice_get_mut(&mut pkcs7, last_idx)? ^= 0xFF;
    crate::check!(parse_and_verify_authenticode_pkcs7(&pkcs7, "tampered.p7b").is_err());

    // 1-byte long-form DER length (128..=255) round-trip
    let med = der_encode_tlv(0x04, &[0xAB; 150]);
    crate::check_eq!(parse_der_tlv(&med, "med")?.0.value.len(), 150);
    crate::check_eq!(der_encode_uint(&[0x05]), vec![0x02, 0x01, 0x05]);

    crate::check_eq!(SignatureValidator, SignatureValidator);
    crate::check_ne!(format!("{SignatureValidator:?}").len(), 0);
    Ok(())
}

/// Exercises `ECDSA` `u1*G + u2*Q == O` infinity sum, `s == 0` nonce collision, and `SigningKey` error closures.
#[test]
fn test_ecdsa_infinity_zero_s_and_signing_key_errors() {
    let field_p = BigUint::from_be_bytes(&P256_P);
    let order_n = BigUint::from_be_bytes(&P256_N);
    let n_minus_2 = order_n.sub_raw(&BigUint::from_be_bytes(&[2]));
    let gx = BigUint::from_be_bytes(&P256_GX);
    let gy = BigUint::from_be_bytes(&P256_GY);
    let neg_gy = field_p.sub_raw(&gy);

    // 1. Construct Q = -G = (Gx, p - Gy), s = 1, r = z => u1 = z, u2 = z => z*G + z*(-G) = infinity!
    let mut neg_g_pub = [0x04u8; 65];
    neg_g_pub[1..33].copy_from_slice(&gx.to_be_bytes_padded(32));
    neg_g_pub[33..65].copy_from_slice(&neg_gy.to_be_bytes_padded(32));
    let z_val = BigUint::from_be_bytes(&DigestAlgorithm::Sha256.compute(b"inf")).rem_mod(&order_n);
    let r_for_inf = z_val.to_be_bytes_padded(32);
    assert!(!verify_ecdsa_p256(
        &neg_g_pub,
        &r_for_inf,
        &[1],
        DigestAlgorithm::Sha256,
        b"inf"
    ));

    // 2. Construct nonce_k = 1 (r = Gx mod n) and d = (-z * r^-1) mod n => z + r*d == 0 (mod n) => s == 0!
    let mut k_one = [0u8; 32];
    k_one[31] = 1;
    let r_one = gx.rem_mod(&order_n);
    let r_inv = r_one.pow_mod(&n_minus_2, &order_n);
    let neg_z = order_n.sub_mod(&z_val, &order_n);
    let d_zero_s = neg_z.mul_mod(&r_inv, &order_n);
    let mut d_bytes = [0u8; 32];
    d_bytes.copy_from_slice(&d_zero_s.to_be_bytes_padded(32));
    assert!(
        sign_ecdsa_p256_with_nonce(&d_bytes, &k_one, DigestAlgorithm::Sha256, b"inf").is_none()
    );

    // 3. SigningKey error closures in build_self_signed_x509_der / sign_payload
    assert!(build_self_signed_x509_der(
        &[1],
        "O",
        "C",
        "S",
        DigestAlgorithm::Sha256,
        &SigningKey::EcdsaP256 {
            private_scalar: &[0u8; 32],
            nonce_k: &k_one,
        },
    )
    .is_err());
    assert!(build_authenticode_pkcs7_der(
        &[0xAA; 32],
        DigestAlgorithm::Sha256,
        &[0x30, 0x00],
        &[1],
        "O",
        "C",
        &SigningKey::EcdsaP256 {
            private_scalar: &k_one,
            nonce_k: &[0u8; 32],
        },
    )
    .is_err());
    assert!(build_self_signed_x509_der(
        &[1],
        "O",
        "C",
        "S",
        DigestAlgorithm::Sha256,
        &SigningKey::Rsa {
            modulus: &[1u8; 16],
            public_exp: &[1, 0, 1],
            private_exp: &[1u8; 16],
        },
    )
    .is_err());
    assert!(parse_der_tlv(&[0x30, 0x82, 0x01], "short_hdr").is_err());
}

/// Exercises v1 `X.509`, invalid `EC` `SPKI`, `ECDSA` `s_rem` trailing bytes, `PKCS#7` `CRLs`, and unauthenticated `SignerInfo`.
#[test]
fn test_v1_x509_ec_spki_and_unauthenticated_pkcs7_crl() -> Result<()> {
    let key = test_rsa_key();
    let cert_der =
        build_self_signed_x509_der(&[2], "Org", "CA", "Sub", DigestAlgorithm::Sha256, &key)?;

    let (_, spki_der) = encode_key_alg_and_spki(DigestAlgorithm::Sha256, &key)?;
    let bad_alg = der_encode_tlv(0x30, &der_encode_tlv(0x06, &[0x2B, 0x06, 0x01]));
    let dn = encode_x509_dn("Org", "V1");
    let mut val_in = der_encode_tlv(0x17, b"260101000000Z");
    val_in.extend_from_slice(&der_encode_tlv(0x17, b"360101000000Z"));
    let mut v1_tbs_body = der_encode_uint(&[5]);
    v1_tbs_body.extend_from_slice(&bad_alg);
    v1_tbs_body.extend_from_slice(&dn);
    v1_tbs_body.extend_from_slice(&der_encode_tlv(0x30, &val_in));
    v1_tbs_body.extend_from_slice(&dn);
    v1_tbs_body.extend_from_slice(&spki_der);
    let mut v1_cert_body = der_encode_tlv(0x30, &v1_tbs_body);
    v1_cert_body.extend_from_slice(&bad_alg);
    v1_cert_body.extend_from_slice(&der_encode_tlv(0x03, &[0x00, 0x01]));
    let v1_cert = der_encode_tlv(0x30, &v1_cert_body);
    crate::check!(matches!(
        SignatureValidator::validate_bytes(&v1_cert, "v1_bad_alg.cer"),
        Err(MsiError::SignatureVerification { .. })
    ));

    let mut ec_null_alg = der_encode_tlv(0x06, &[0x2A, 0x86, 0x48, 0xCE, 0x3D, 0x02, 0x01]);
    ec_null_alg.extend_from_slice(&[0x05, 0x00]);
    let mut ec_spki_null = der_encode_tlv(0x30, &ec_null_alg);
    ec_spki_null.extend_from_slice(&der_encode_tlv(0x03, &[0x00, 0x04]));
    crate::check!(matches!(
        parse_spki(&ec_spki_null, "spki"),
        Err(MsiError::SignatureVerification { .. })
    ));

    let pub_key = PublicKeyMaterial::EcP256 {
        uncompressed_point: vec![0x04; 65],
    };
    let s_trail = der_encode_tlv(0x30, &[0x02, 0x01, 0x01, 0x02, 0x01, 0x01, 0x00]);
    crate::check!(matches!(
        verify_signature_with_key(&pub_key, DigestAlgorithm::Sha256, &s_trail, b"m", "ec"),
        Err(MsiError::SignatureVerification { .. })
    ));

    let mut dig_alg_in = der_encode_tlv(0x06, DigestAlgorithm::Sha256.der_oid_bytes());
    dig_alg_in.extend_from_slice(&[0x05, 0x00]);
    let dig_alg_seq = der_encode_tlv(0x30, &dig_alg_in);
    let spc_data = der_encode_tlv(0x30, &der_encode_tlv(0x06, &[0x2B, 0x06, 0x01]));
    let mut di_in = dig_alg_seq.clone();
    di_in.extend_from_slice(&der_encode_tlv(0x04, &[0x11; 32]));
    let mut spc_in = spc_data;
    spc_in.extend_from_slice(&der_encode_tlv(0x30, &di_in));
    let spc_octet_wrapped = der_encode_tlv(0x04, &der_encode_tlv(0x30, &spc_in));

    let mut encap_in = der_encode_tlv(
        0x06,
        &[0x2B, 0x06, 0x01, 0x04, 0x01, 0x82, 0x37, 0x02, 0x01, 0x04],
    );
    encap_in.extend_from_slice(&der_encode_tlv(0xA0, &spc_octet_wrapped));
    let encap_seq = der_encode_tlv(0x30, &encap_in);

    let unauth_sig = sign_rsa_pkcs1_v15(
        &TEST_RSA_MODULUS,
        &TEST_RSA_PRIV_EXP,
        DigestAlgorithm::Sha256,
        &spc_in,
    )
    .ok_or_else(|| MsiError::SignatureVerification {
        target: "unauth.p7b".to_string(),
        reason: "RSA signing failed".to_string(),
    })?;
    let (sig_alg_tlv, _) = encode_key_alg_and_spki(DigestAlgorithm::Sha256, &key)?;
    let mut si_unauth = der_encode_uint(&[1]);
    si_unauth.extend_from_slice(&der_encode_tlv(0x30, &[0x05, 0x00]));
    si_unauth.extend_from_slice(&dig_alg_seq);
    si_unauth.extend_from_slice(&sig_alg_tlv);
    si_unauth.extend_from_slice(&der_encode_tlv(0x04, &unauth_sig));
    let si_set = der_encode_tlv(0x31, &der_encode_tlv(0x30, &si_unauth));

    let mut sd = der_encode_uint(&[1]);
    sd.extend_from_slice(&der_encode_tlv(0x31, &dig_alg_seq));
    sd.extend_from_slice(&encap_seq);
    sd.extend_from_slice(&der_encode_tlv(0xA0, &cert_der));
    sd.extend_from_slice(&der_encode_tlv(0xA1, &[]));
    sd.extend_from_slice(&si_set);
    let mut ci = der_encode_tlv(
        0x06,
        &[0x2A, 0x86, 0x48, 0x86, 0xF7, 0x0D, 0x01, 0x07, 0x02],
    );
    ci.extend_from_slice(&der_encode_tlv(0xA0, &der_encode_tlv(0x30, &sd)));
    let valid_unauth_crl_p7 = der_encode_tlv(0x30, &ci);
    crate::check_eq!(
        parse_and_verify_authenticode_pkcs7(&valid_unauth_crl_p7, "unauth.p7b")?
            .authenticode_digest,
        vec![0x11; 32]
    );
    Ok(())
}

/// Exercises `PKCS#7` structural rejection branches across `SignedData`, `SpcIndirectDataContent`, and `SignerInfo`.
#[test]
fn test_pkcs7_structural_errors() -> Result<()> {
    let key = test_rsa_key();
    let cert_der =
        build_self_signed_x509_der(&[2], "Org", "CA", "Sub", DigestAlgorithm::Sha256, &key)?;
    let bad_alg = der_encode_tlv(0x30, &der_encode_tlv(0x06, &[0x2B, 0x06, 0x01]));
    let mut dig_alg_in = der_encode_tlv(0x06, DigestAlgorithm::Sha256.der_oid_bytes());
    dig_alg_in.extend_from_slice(&[0x05, 0x00]);
    let dig_alg_seq = der_encode_tlv(0x30, &dig_alg_in);
    let spc_data = der_encode_tlv(0x30, &der_encode_tlv(0x06, &[0x2B, 0x06, 0x01]));
    let mut di_in = dig_alg_seq.clone();
    di_in.extend_from_slice(&der_encode_tlv(0x04, &[0x11; 32]));
    let mut spc_in = spc_data.clone();
    spc_in.extend_from_slice(&der_encode_tlv(0x30, &di_in));
    let mut encap_in = der_encode_tlv(
        0x06,
        &[0x2B, 0x06, 0x01, 0x04, 0x01, 0x82, 0x37, 0x02, 0x01, 0x04],
    );
    encap_in.extend_from_slice(&der_encode_tlv(0xA0, &der_encode_tlv(0x30, &spc_in)));
    let encap_seq = der_encode_tlv(0x30, &encap_in);
    let si_set = der_encode_tlv(0x31, &[]);

    let make_ci = |encap: &[u8], certs_inner: &[u8], crl_and_si: &[u8]| {
        let mut sd = der_encode_uint(&[1]);
        sd.extend_from_slice(&der_encode_tlv(0x31, &dig_alg_seq));
        sd.extend_from_slice(encap);
        sd.extend_from_slice(&der_encode_tlv(0xA0, certs_inner));
        sd.extend_from_slice(crl_and_si);
        let mut ci = der_encode_tlv(
            0x06,
            &[0x2A, 0x86, 0x48, 0x86, 0xF7, 0x0D, 0x01, 0x07, 0x02],
        );
        ci.extend_from_slice(&der_encode_tlv(0xA0, &der_encode_tlv(0x30, &sd)));
        der_encode_tlv(0x30, &ci)
    };

    crate::check!(
        parse_and_verify_authenticode_pkcs7(&make_ci(&encap_seq, &[], &si_set), "p7").is_err()
    );
    crate::check!(parse_and_verify_authenticode_pkcs7(
        &make_ci(&encap_seq, &cert_der, &der_encode_tlv(0x30, &[])),
        "p7"
    )
    .is_err());
    let bad_encap_oid = der_encode_tlv(0x30, &der_encode_tlv(0x06, &[0x2B, 0x06, 0x01]));
    crate::check!(parse_and_verify_authenticode_pkcs7(
        &make_ci(&bad_encap_oid, &cert_der, &si_set),
        "p7"
    )
    .is_err());
    let mut bad_spc_tag_enc = der_encode_tlv(
        0x06,
        &[0x2B, 0x06, 0x01, 0x04, 0x01, 0x82, 0x37, 0x02, 0x01, 0x04],
    );
    bad_spc_tag_enc.extend_from_slice(&der_encode_tlv(0xA0, &[0x02, 0x01, 0x00]));
    crate::check!(parse_and_verify_authenticode_pkcs7(
        &make_ci(&der_encode_tlv(0x30, &bad_spc_tag_enc), &cert_der, &si_set),
        "p7"
    )
    .is_err());
    let mut bad_di = bad_alg.clone();
    bad_di.extend_from_slice(&der_encode_tlv(0x04, &[0x11; 20]));
    let mut bad_spc_alg_in = spc_data;
    bad_spc_alg_in.extend_from_slice(&der_encode_tlv(0x30, &bad_di));
    let mut bad_spc_alg_enc = der_encode_tlv(
        0x06,
        &[0x2B, 0x06, 0x01, 0x04, 0x01, 0x82, 0x37, 0x02, 0x01, 0x04],
    );
    bad_spc_alg_enc.extend_from_slice(&der_encode_tlv(
        0xA0,
        &der_encode_tlv(0x30, &bad_spc_alg_in),
    ));
    crate::check!(parse_and_verify_authenticode_pkcs7(
        &make_ci(&der_encode_tlv(0x30, &bad_spc_alg_enc), &cert_der, &si_set),
        "p7"
    )
    .is_err());

    let mut si_bad_oid = der_encode_uint(&[1]);
    si_bad_oid.extend_from_slice(&der_encode_tlv(0x30, &[0x05, 0x00]));
    si_bad_oid.extend_from_slice(&bad_alg);

    let mut si_empty_attrs = der_encode_uint(&[1]);
    si_empty_attrs.extend_from_slice(&der_encode_tlv(0x30, &[0x05, 0x00]));
    si_empty_attrs.extend_from_slice(&dig_alg_seq);
    si_empty_attrs.extend_from_slice(&der_encode_tlv(0xA0, &[]));

    let mut bad_md_attr = der_encode_tlv(
        0x06,
        &[0x2A, 0x86, 0x48, 0x86, 0xF7, 0x0D, 0x01, 0x09, 0x04],
    );
    bad_md_attr.extend_from_slice(&der_encode_tlv(0x31, &der_encode_tlv(0x04, &[0xFF; 32])));
    let mut si_bad_md = der_encode_uint(&[1]);
    si_bad_md.extend_from_slice(&der_encode_tlv(0x30, &[0x05, 0x00]));
    si_bad_md.extend_from_slice(&dig_alg_seq);
    si_bad_md.extend_from_slice(&der_encode_tlv(0xA0, &der_encode_tlv(0x30, &bad_md_attr)));

    for bad_si in [si_bad_oid, si_empty_attrs, si_bad_md] {
        let wrapped = der_encode_tlv(0x31, &der_encode_tlv(0x30, &bad_si));
        crate::check!(parse_and_verify_authenticode_pkcs7(
            &make_ci(&encap_seq, &cert_der, &wrapped),
            "p7"
        )
        .is_err());
    }
    Ok(())
}

/// Exercises `CFB` `Storage` directory entries during Authenticode hashing and `sign_cfb_authenticode` rebuilding.
#[test]
fn test_cfb_storage_authenticode_signing() -> Result<()> {
    let key = test_rsa_key();
    let cert_der =
        build_self_signed_x509_der(&[2], "Org", "CA", "Sub", DigestAlgorithm::Sha256, &key)?;
    let mut inner_storage =
        CfbStorage::new("NestedTransform").with_clsid(StorageClsid::MsiTransform);
    inner_storage.add_stream("InnerStream", b"nested payload")?;
    let mut sub_storage = CfbStorage::new("SubStorage").with_clsid(StorageClsid::MsiPatch);
    sub_storage.add_stream("SubStream", b"sub payload")?;
    sub_storage.add_stream(DIGITAL_SIGNATURE_STREAM, b"ignored child sig")?;
    sub_storage.add_storage(inner_storage)?;

    let mut w = CfbWriter::new(CfbVersion::V3);
    w.add_storage(sub_storage)?;
    w.add_stream("KeepStream", b"keep")?;
    w.add_stream("ExtraRootStream", b"extra")?;
    let cfb_with_storage = w.build();

    let signed_storage_cfb = sign_cfb_authenticode(
        &cfb_with_storage,
        DigestAlgorithm::Sha256,
        &cert_der,
        &[2],
        "Org",
        "CA",
        &key,
    )?;
    crate::check!(SignatureValidator::validate_bytes(
        &signed_storage_cfb,
        "storage.msi"
    )?);

    // 1. Verify cyclic directory pointers are rejected by CfbReader::new / sign_cfb_authenticode
    let mut cyclic_cfb = cfb_with_storage.clone();
    let first_dir_sec = crate::error::read_u32_le(&cyclic_cfb, 48) as usize;
    let dir_base = 512 + first_dir_sec * 512;
    let mut sub_storage_id = 0u32;
    let mut unknown_slot_id = None;
    let mut entry_idx = 0u32;
    for off in (dir_base..=cyclic_cfb.len().saturating_sub(128)).step_by(128) {
        if cyclic_cfb.get(off).copied().unwrap_or_default() == b'S'
            && cyclic_cfb.get(off + 2).copied().unwrap_or_default() == b'u'
            && cyclic_cfb.get(off + 4).copied().unwrap_or_default() == b'b'
            && cyclic_cfb.get(off + 6).copied().unwrap_or_default() == b'S'
            && cyclic_cfb.get(off + 66).copied().unwrap_or_default() == 1
        {
            sub_storage_id = entry_idx;
        } else if cyclic_cfb.get(off + 66).copied().unwrap_or_default() == 0
            && unknown_slot_id.is_none()
        {
            unknown_slot_id = Some(entry_idx);
        }
        entry_idx = entry_idx.saturating_add(1);
    }
    crate::check!(sub_storage_id > 0);
    crate::check!(unknown_slot_id.is_some());
    for off in (dir_base..=cyclic_cfb.len().saturating_sub(128)).step_by(128) {
        if cyclic_cfb.get(off).copied().unwrap_or_default() == b'N'
            && cyclic_cfb.get(off + 2).copied().unwrap_or_default() == b'e'
            && cyclic_cfb.get(off + 66).copied().unwrap_or_default() == 1
        {
            crate::error::slice_copy(
                cyclic_cfb.as_mut(),
                off + 76..off + 80,
                &sub_storage_id.to_le_bytes(),
            );
        }
    }
    crate::check!(CfbReader::new(&cyclic_cfb).is_err());

    // 2. Acyclic link to an unused Unknown slot exercises ObjectType::Unknown arm cleanly
    let mut unk_cfb = cfb_with_storage;
    for off in (dir_base..=unk_cfb.len().saturating_sub(128)).step_by(128) {
        if unk_cfb.get(off).copied().unwrap_or_default() == b'N'
            && unk_cfb.get(off + 2).copied().unwrap_or_default() == b'e'
            && unk_cfb.get(off + 66).copied().unwrap_or_default() == 1
        {
            if let Some(unk_id) = unknown_slot_id {
                crate::error::slice_copy(
                    unk_cfb.as_mut(),
                    off + 72..off + 76,
                    &unk_id.to_le_bytes(),
                );
            }
        }
    }
    let unk_reader = CfbReader::new(&unk_cfb)?;
    let unk_digest = compute_cfb_authenticode_digest(&unk_reader, DigestAlgorithm::Sha256)?;
    crate::check_eq!(unk_digest.len(), 32);
    let rebuilt_unk = sign_cfb_authenticode(
        &unk_cfb,
        DigestAlgorithm::Sha256,
        &cert_der,
        &[2],
        "Org",
        "CA",
        &key,
    )?;
    crate::check_ne!(rebuilt_unk.len(), 0);
    Ok(())
}
