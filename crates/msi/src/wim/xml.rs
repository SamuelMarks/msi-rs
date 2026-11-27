//! WIM XML Manifest parsing.

use crate::error::{MsiError, Result};
use crate::wim::types::ImageIndex;
use crate::wix::xml::{XmlNode, XmlParser};

/// Metadata describing a specific image contained within the WIM file.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct WimImage {
    /// The 1-based index of this image.
    pub index: ImageIndex,
    /// The name of the image.
    pub name: String,
    /// A description of the image.
    pub description: Option<String>,
    /// The Windows architecture (e.g. `9` for x64, `0` for x86, `12` for ARM64).
    pub architecture: Option<u32>,
    /// The display name for the Windows edition.
    pub display_name: Option<String>,
    /// The default language (e.g. `en-US`).
    pub default_language: Option<String>,
}

/// The decoded XML manifest of a WIM archive.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct WimManifest {
    /// The total bytes of the WIM archive metadata.
    pub total_bytes: u64,
    /// List of images present in the archive.
    pub images: Vec<WimImage>,
}

impl WimManifest {
    /// Parses a WIM XML manifest from raw UTF-16LE (with or without BOM) or UTF-8 bytes.
    ///
    /// # Arguments
    ///
    /// * `bytes` - Raw XML manifest resource bytes from the WIM archive.
    ///
    /// # Returns
    ///
    /// Parsed [`WimManifest`] with `total_bytes` and per-image metadata records.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::WimXmlParseError`] if `bytes` is empty, XML syntax is malformed,
    /// the root tag is not `<WIM>`, or an `<IMAGE>` tag lacks a numeric `INDEX` attribute.
    pub fn parse(bytes: &[u8]) -> Result<Self> {
        if bytes.is_empty() {
            return Err(MsiError::WimXmlParseError {
                reason: "Empty XML manifest payload".to_string(),
            });
        }

        let xml_string = Self::decode_payload(bytes);
        let parser = XmlParser::new();

        let root = parser
            .parse(&xml_string)
            .map_err(|e| MsiError::WimXmlParseError {
                reason: format!("Failed to parse XML: {e}"),
            })?;

        if root.tag != "WIM" {
            return Err(MsiError::WimXmlParseError {
                reason: format!("Root node is '{}', expected 'WIM'", root.tag),
            });
        }

        let total_bytes = Self::parse_child_u64(&root, "TOTALBYTES").unwrap_or(0);
        let mut images = Vec::new();

        for child in &root.children {
            if child.tag == "IMAGE" {
                images.push(Self::parse_image(child)?);
            }
        }

        Ok(Self {
            total_bytes,
            images,
        })
    }

    /// Decodes a WIM XML resource slice into UTF-8 text from UTF-16LE (BOM or BOM-less) or UTF-8.
    ///
    /// # Arguments
    ///
    /// * `bytes` - Non-empty XML manifest byte slice.
    ///
    /// # Returns
    ///
    /// Decoded XML text ready for [`XmlParser`].
    fn decode_payload(bytes: &[u8]) -> String {
        match bytes {
            [0xFF, 0xFE, rest @ ..] => {
                let u16s: Vec<u16> = rest
                    .chunks_exact(2)
                    .map(|c| crate::error::read_u16_le(c, 0))
                    .collect();
                String::from_utf16_lossy(&u16s)
            }
            [b'<', 0x00, ..] => {
                let u16s: Vec<u16> = bytes
                    .chunks_exact(2)
                    .map(|c| crate::error::read_u16_le(c, 0))
                    .collect();
                String::from_utf16_lossy(&u16s)
            }
            _ => String::from_utf8_lossy(bytes).into_owned(),
        }
    }

    /// Parses a single `<IMAGE>` XML element into a [`WimImage`].
    ///
    /// # Arguments
    ///
    /// * `node` - Parsed `<IMAGE>` [`XmlNode`].
    ///
    /// # Returns
    ///
    /// Populated [`WimImage`] descriptor.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::WimXmlParseError`] if `INDEX` is missing or not a valid `u32`.
    fn parse_image(node: &XmlNode) -> Result<WimImage> {
        let index_str = node
            .attributes
            .get("INDEX")
            .ok_or_else(|| MsiError::WimXmlParseError {
                reason: "IMAGE tag missing 'INDEX' attribute".to_string(),
            })?;

        let index_val = index_str
            .parse::<u32>()
            .map_err(|_| MsiError::WimXmlParseError {
                reason: format!("Invalid IMAGE index: '{index_str}'"),
            })?;

        let name = Self::get_child_text(node, "NAME").unwrap_or_default();
        let description = Self::get_child_text(node, "DESCRIPTION");

        let mut architecture = None;
        let mut display_name = None;
        let mut default_language = None;

        if let Some(windows_node) = node.children.iter().find(|c| c.tag == "WINDOWS") {
            if let Some(arch_str) = Self::get_child_text(windows_node, "ARCH") {
                architecture = arch_str.parse::<u32>().ok();
            }
            if let Some(ed_node) = windows_node.children.iter().find(|c| c.tag == "EDITION") {
                display_name = Some(ed_node.text.clone());
            }
            if let Some(lang_node) = windows_node.children.iter().find(|c| c.tag == "LANGUAGES") {
                default_language = Self::get_child_text(lang_node, "DEFAULT");
            }
        }

        Ok(WimImage {
            index: ImageIndex(index_val),
            name,
            description,
            architecture,
            display_name,
            default_language,
        })
    }

    /// Returns the text content of the first direct child element matching `name`.
    ///
    /// # Arguments
    ///
    /// * `node` - Parent [`XmlNode`] whose direct children are searched.
    /// * `name` - Exact XML tag name to match.
    ///
    /// # Returns
    ///
    /// Inner text of the matching child element, or `None` if not present.
    fn get_child_text(node: &XmlNode, name: &str) -> Option<String> {
        node.children
            .iter()
            .find(|c| c.tag == name)
            .map(|c| c.text.clone())
    }

    /// Parses an unsigned 64-bit integer from the text of direct child element `name`.
    ///
    /// # Arguments
    ///
    /// * `node` - Parent [`XmlNode`] whose direct children are searched.
    /// * `name` - Exact XML tag name containing a decimal `u64`.
    ///
    /// # Returns
    ///
    /// Parsed `u64` value, or `None` if the element is missing or non-numeric.
    fn parse_child_u64(node: &XmlNode, name: &str) -> Option<u64> {
        Self::get_child_text(node, name).and_then(|text| text.parse::<u64>().ok())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Verifies WIM XML manifest parsing with UTF-16LE BOM encoding and `<WINDOWS>` metadata.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError`] if valid UTF-16LE BOM XML fails to parse.
    #[test]
    fn test_wim_xml_parse_utf16le_bom() -> Result<()> {
        let xml = r#"<WIM><TOTALBYTES>12345</TOTALBYTES><IMAGE INDEX="1"><NAME>Windows 10 Pro</NAME><DESCRIPTION>Description</DESCRIPTION><WINDOWS><ARCH>9</ARCH><EDITION>Professional</EDITION><LANGUAGES><DEFAULT>en-US</DEFAULT></LANGUAGES></WINDOWS></IMAGE></WIM>"#;

        let mut bytes = vec![0xFF, 0xFE];
        for b in xml.encode_utf16() {
            bytes.extend_from_slice(&b.to_le_bytes());
        }

        let manifest = WimManifest::parse(&bytes)?;
        crate::check_eq!(manifest.total_bytes, 12345);
        crate::check_eq!(manifest.images.len(), 1);

        let img = crate::error::slice_get(&manifest.images, 0)?;
        crate::check_eq!(img.index, ImageIndex(1));
        crate::check_eq!(img.name, "Windows 10 Pro");
        crate::check_eq!(img.description, Some("Description".to_string()));
        crate::check_eq!(img.architecture, Some(9));
        crate::check_eq!(img.display_name, Some("Professional".to_string()));
        crate::check_eq!(img.default_language, Some("en-US".to_string()));
        Ok(())
    }

    /// Verifies WIM XML manifest parsing with UTF-8 encoding.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError`] if valid UTF-8 XML fails to parse.
    #[test]
    fn test_wim_xml_parse_utf8() -> Result<()> {
        let xml = r#"<WIM><TOTALBYTES>42</TOTALBYTES><IMAGE INDEX="2"><NAME>ReactOS</NAME></IMAGE></WIM>"#;
        let manifest = WimManifest::parse(xml.as_bytes())?;

        crate::check_eq!(manifest.total_bytes, 42);
        crate::check_eq!(manifest.images.len(), 1);

        let img = crate::error::slice_get(&manifest.images, 0)?;
        crate::check_eq!(img.index, ImageIndex(2));
        crate::check_eq!(img.name, "ReactOS");
        crate::check_eq!(img.architecture, None);
        Ok(())
    }

    /// Verifies WIM XML manifest parsing with BOM-less UTF-16LE encoding.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError`] if valid BOM-less UTF-16LE XML fails to parse.
    #[test]
    fn test_wim_xml_parse_utf16le_no_bom() -> Result<()> {
        let xml = r#"<WIM><IMAGE INDEX="1"><NAME>Test</NAME></IMAGE></WIM>"#;
        let mut bytes = vec![];
        for b in xml.encode_utf16() {
            bytes.extend_from_slice(&b.to_le_bytes());
        }

        let manifest = WimManifest::parse(&bytes)?;
        crate::check_eq!(crate::error::slice_get(&manifest.images, 0)?.name, "Test");
        Ok(())
    }

    /// Verifies `WimManifest::parse` rejects empty, single-byte, partial-BOM, wrong-root, and malformed `<IMAGE>` inputs.
    #[test]
    fn test_wim_xml_parse_errors() {
        assert!(matches!(
            WimManifest::parse(&[]),
            Err(MsiError::WimXmlParseError { .. })
        ));
        assert!(matches!(
            WimManifest::parse(b"<"),
            Err(MsiError::WimXmlParseError { .. })
        ));
        assert!(matches!(
            WimManifest::parse(&[0xFF, 0x00]),
            Err(MsiError::WimXmlParseError { .. })
        ));
        assert!(matches!(
            WimManifest::parse(b"<ROOT><IMAGE INDEX=\"1\"></IMAGE></ROOT>"),
            Err(MsiError::WimXmlParseError { .. })
        ));
        assert!(matches!(
            WimManifest::parse(b"<WIM><IMAGE><NAME>Test</NAME></IMAGE></WIM>"),
            Err(MsiError::WimXmlParseError { .. })
        ));
        assert!(matches!(
            WimManifest::parse(b"<WIM><IMAGE INDEX=\"ABC\"><NAME>Test</NAME></IMAGE></WIM>"),
            Err(MsiError::WimXmlParseError { .. })
        ));
        assert!(matches!(
            WimManifest::parse(b"<WIM><IMAGE INDEX=\"1\"><NAME>Unclosed</IMAGE></WIM>"),
            Err(MsiError::WimXmlParseError { .. })
        ));
    }

    /// Verifies invalid `<TOTALBYTES>` falls back to `0` without failing image extraction.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError`] if valid `<WIM>` container parsing fails.
    #[test]
    fn test_wim_xml_totalbytes_invalid() -> Result<()> {
        let xml = r#"<WIM><TOTALBYTES>INVALID</TOTALBYTES><IMAGE INDEX="1"><NAME>Windows 10 Pro</NAME></IMAGE></WIM>"#;
        let manifest = WimManifest::parse(xml.as_bytes())?;
        crate::check_eq!(manifest.total_bytes, 0);
        Ok(())
    }

    /// Verifies `Default`, `Clone`, `PartialEq`, and `Debug` traits on `WimManifest` and `WimImage`.
    #[test]
    fn test_xml_traits() {
        let m1 = WimManifest {
            total_bytes: 100,
            ..WimManifest::default()
        };
        let m2 = m1.clone();
        assert_eq!(m1, m2);
        assert_eq!(format!("{m1:?}"), format!("{m2:?}"));

        let i1 = WimImage {
            name: "Test".to_string(),
            ..WimImage::default()
        };
        let i2 = i1.clone();
        assert_eq!(i1, i2);
        assert_eq!(format!("{i1:?}"), format!("{i2:?}"));
    }

    /// Verifies `<WINDOWS>` child parsing when optional sub-elements are missing or non-numeric.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError`] if valid `<WIM>` XML fails to parse.
    #[test]
    fn test_wim_xml_windows_edge_cases() -> Result<()> {
        let xml1 = r#"<WIM><IMAGE INDEX="1"><WINDOWS></WINDOWS></IMAGE></WIM>"#;
        let manifest1 = WimManifest::parse(xml1.as_bytes())?;
        crate::check_eq!(
            crate::error::slice_get(&manifest1.images, 0)?.architecture,
            None
        );
        crate::check_eq!(
            crate::error::slice_get(&manifest1.images, 0)?.display_name,
            None
        );
        crate::check_eq!(
            crate::error::slice_get(&manifest1.images, 0)?.default_language,
            None
        );

        let xml2 = r#"<WIM><IMAGE INDEX="1"><WINDOWS><ARCH>INVALID</ARCH></WINDOWS></IMAGE></WIM>"#;
        let manifest2 = WimManifest::parse(xml2.as_bytes())?;
        crate::check_eq!(
            crate::error::slice_get(&manifest2.images, 0)?.architecture,
            None
        );
        Ok(())
    }
}
