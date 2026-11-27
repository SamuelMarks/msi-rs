//! Validation and summary synthesis rules for [`super::PackageBuilder`].
//!
//! Enforces mandatory MSI identity invariants (`ProductName`, `Manufacturer`,
//! `ProductVersion`, `ProductCode`) and resolves target [`Architecture`], LCIDs,
//! `PID_TEMPLATE`, and `PID_PAGECOUNT` (`InstallerVersion`) from staged builder properties.

use crate::database::string_pool::CODEPAGE_ANSI_1252;
use crate::database::summary_info::{Architecture, SummaryInfo, TemplateSummary};
use crate::error::{MsiError, Result};
use crate::package::metadata::{PackageMetadata, ProductVersion};

/// Validates that a mandatory string property is present and contains non-whitespace characters.
pub(crate) fn require_non_empty_field(
    candidate: Option<&str>,
    element: &str,
    empty_reason: &str,
) -> Result<String> {
    match candidate {
        Some(val) if !val.trim().is_empty() => Ok(val.to_string()),
        _ => Err(MsiError::Validation {
            element: element.to_string(),
            reason: empty_reason.to_string(),
        }),
    }
}

/// Validates mandatory builder identity fields and constructs [`PackageMetadata`].
pub(crate) fn validate_builder_metadata(
    product_name: Option<&str>,
    manufacturer: Option<&str>,
    version: Option<ProductVersion>,
    product_code: Option<&str>,
) -> Result<PackageMetadata> {
    let resolved_name = require_non_empty_field(
        product_name,
        "ProductName",
        "Product name must not be empty",
    )?;
    let resolved_manufacturer = require_non_empty_field(
        manufacturer,
        "Manufacturer",
        "Manufacturer must not be empty",
    )?;
    let Some(resolved_version) = version else {
        return Err(MsiError::Validation {
            element: "ProductVersion".to_string(),
            reason: "Product version must be specified".to_string(),
        });
    };
    let resolved_code = require_non_empty_field(
        product_code,
        "ProductCode",
        "Product code must not be empty",
    )?;

    Ok(PackageMetadata::new(
        resolved_name,
        resolved_manufacturer,
        resolved_version,
        resolved_code,
    ))
}

/// Resolves the target [`Architecture`] from an explicit builder override or staged properties.
pub(crate) fn resolve_builder_architecture(
    explicit_platform: Option<Architecture>,
    properties: &[(String, String)],
) -> Architecture {
    let platform_str = explicit_platform
        .map(|a| a.as_str().to_string())
        .or_else(|| {
            properties
                .iter()
                .find(|(k, _)| k == "ProductPlatform" || k == "ModulePlatform" || k == "Platform")
                .map(|(_, v)| v.clone())
        })
        .unwrap_or_else(|| "x86".to_string());
    Architecture::parse(&platform_str).unwrap_or(Architecture::X86)
}

/// Resolves numeric LCIDs from explicit builder languages or staged language properties.
pub(crate) fn resolve_builder_languages(
    explicit_languages: Vec<u16>,
    properties: &[(String, String)],
) -> Vec<u16> {
    if !explicit_languages.is_empty() {
        return explicit_languages;
    }
    let product_language = properties
        .iter()
        .find(|(k, _)| {
            k == "ProductLanguage" || k == "ModuleLanguage" || k == "Languages" || k == "Language"
        })
        .map_or_else(|| "1033".to_string(), |(_, v)| v.clone());
    let parsed: Vec<u16> = product_language
        .split(',')
        .filter_map(|p| p.trim().parse::<u16>().ok())
        .collect();
    if parsed.is_empty() {
        vec![1033]
    } else {
        parsed
    }
}

/// Builds the [`SummaryInfo`] stream structure for a validated [`super::PackageBuilder`].
pub(crate) fn build_summary_info(
    metadata: &PackageMetadata,
    arch: Architecture,
    explicit_languages: Vec<u16>,
    explicit_template: Option<String>,
    explicit_installer_version: Option<i32>,
    properties: &[(String, String)],
) -> SummaryInfo {
    let resolved_langs = resolve_builder_languages(explicit_languages, properties);
    let template_str = explicit_template
        .or_else(|| {
            properties
                .iter()
                .find(|(k, _)| k == "SummaryTemplate")
                .map(|(_, v)| v.clone())
        })
        .unwrap_or_else(|| TemplateSummary::new(arch, resolved_langs).to_string());

    let resolved_iv = explicit_installer_version.or_else(|| {
        properties
            .iter()
            .rfind(|(k, _)| k == "InstallerVersion")
            .and_then(|(_, v)| v.trim().parse::<i32>().ok())
    });
    let page_count = resolved_iv.map_or_else(
        || arch.min_installer_version().max(500),
        |iv| iv.max(arch.min_installer_version()),
    );

    SummaryInfo {
        codepage: Some(CODEPAGE_ANSI_1252),
        title: Some("Installation Database".to_string()),
        subject: Some(metadata.product_name().to_string()),
        author: Some(metadata.manufacturer().to_string()),
        rev_number: Some(metadata.product_code().to_string()),
        template: Some(template_str),
        page_count: Some(page_count),
        word_count: Some(2),
        app_name: Some("msi-rs".to_string()),
        ..SummaryInfo::default()
    }
}
