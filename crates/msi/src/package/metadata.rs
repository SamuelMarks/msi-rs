//! Package version and high-level metadata types and property extractors.
//!
//! Defines [`ProductVersion`] and [`PackageMetadata`], together with helpers that
//! synthesize [`PackageMetadata`] and [`SummaryInfo`] from relational [`Database`] tables.

use crate::database::string_pool::CODEPAGE_ANSI_1252;
use crate::database::summary_info::{Architecture, SummaryInfo, TemplateSummary};
use crate::database::tables::core::PropertyRow;
use crate::database::tables::types::ComponentGuid;
use crate::database::Database;
use crate::error::{MsiError, Result};
use std::collections::HashMap;
use std::fmt;

/// Strongly-typed Windows Installer product version (`major.minor.build`).
///
/// Windows Installer product versions enforce component bounds:
/// - `major`: `0..=255`
/// - `minor`: `0..=255`
/// - `build`: `0..=65535`
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ProductVersion {
    /// Major version component (`0..=255`).
    major: u8,
    /// Minor version component (`0..=255`).
    minor: u8,
    /// Build version component (`0..=65535`).
    build: u16,
}

impl ProductVersion {
    /// Creates a new [`ProductVersion`] from individual numeric components.
    ///
    /// # Arguments
    ///
    /// * `major` - Major release number (`0..=255`).
    /// * `minor` - Minor release number (`0..=255`).
    /// * `build` - Build number (`0..=65535`).
    ///
    /// # Returns
    ///
    /// Constructed [`ProductVersion`] value.
    #[must_use]
    pub const fn new(major: u8, minor: u8, build: u16) -> Self {
        Self {
            major,
            minor,
            build,
        }
    }

    /// Returns the major version component (`0..=255`).
    ///
    /// # Returns
    ///
    /// Major version number as [`u8`].
    #[must_use]
    pub const fn major(&self) -> u8 {
        self.major
    }

    /// Returns the minor version component (`0..=255`).
    ///
    /// # Returns
    ///
    /// Minor version number as [`u8`].
    #[must_use]
    pub const fn minor(&self) -> u8 {
        self.minor
    }

    /// Returns the build version component (`0..=65535`).
    ///
    /// # Returns
    ///
    /// Build version number as [`u16`].
    #[must_use]
    pub const fn build(&self) -> u16 {
        self.build
    }

    /// Parses a dotted version string in `major.minor` or `major.minor.build` format.
    ///
    /// # Arguments
    ///
    /// * `input` - Dotted version string to parse (for example `"1.2.3"` or `"2.0"`).
    ///
    /// # Returns
    ///
    /// Parsed [`ProductVersion`] with `build` defaulting to `0` for two-part inputs.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::InvalidArgument`] when `input` does not contain 2 or 3
    /// dot-separated segments or any numeric segment overflows its integer bounds.
    pub fn parse(input: &str) -> Result<Self> {
        let parts: Vec<&str> = input.split('.').collect();
        if parts.len() < 2 || parts.len() > 3 {
            return Err(MsiError::InvalidArgument {
                argument: "version".to_string(),
                reason: "ProductVersion must have 2 or 3 dot-separated components".to_string(),
            });
        }

        let major: u8 = crate::error::slice_get(&parts, 0)?.parse().map_err(
            |err: std::num::ParseIntError| MsiError::InvalidArgument {
                argument: "version.major".to_string(),
                reason: err.to_string(),
            },
        )?;

        let minor: u8 = crate::error::slice_get(&parts, 1)?.parse().map_err(
            |err: std::num::ParseIntError| MsiError::InvalidArgument {
                argument: "version.minor".to_string(),
                reason: err.to_string(),
            },
        )?;

        let build: u16 = if parts.len() == 3 {
            crate::error::slice_get(&parts, 2)?.parse().map_err(
                |err: std::num::ParseIntError| MsiError::InvalidArgument {
                    argument: "version.build".to_string(),
                    reason: err.to_string(),
                },
            )?
        } else {
            0
        };

        Ok(Self::new(major, minor, build))
    }
}

impl fmt::Display for ProductVersion {
    /// Formats this [`ProductVersion`] in canonical three-part `major.minor.build` notation.
    ///
    /// # Arguments
    ///
    /// * `f` - Destination text formatter.
    ///
    /// # Returns
    ///
    /// [`fmt::Result`] indicating whether formatting into `f` succeeded.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}.{}", self.major, self.minor, self.build)
    }
}

/// High-level identifying metadata for an MSI package.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PackageMetadata {
    /// Friendly display name stored in `ProductName`.
    pub(crate) product_name: String,
    /// Vendor or publisher organization stored in `Manufacturer`.
    pub(crate) manufacturer: String,
    /// Release version stored in `ProductVersion`.
    pub(crate) version: ProductVersion,
    /// Braced product identity GUID stored in `ProductCode`.
    pub(crate) product_code: String,
}

impl PackageMetadata {
    /// Constructs a new [`PackageMetadata`] record.
    ///
    /// # Arguments
    ///
    /// * `product_name` - Friendly product display title.
    /// * `manufacturer` - Vendor or publisher name.
    /// * `version` - Structured [`ProductVersion`].
    /// * `product_code` - Braced product identity GUID string.
    ///
    /// # Returns
    ///
    /// Newly initialized [`PackageMetadata`].
    #[must_use]
    pub fn new(
        product_name: impl Into<String>,
        manufacturer: impl Into<String>,
        version: ProductVersion,
        product_code: impl Into<String>,
    ) -> Self {
        Self {
            product_name: product_name.into(),
            manufacturer: manufacturer.into(),
            version,
            product_code: product_code.into(),
        }
    }

    /// Returns the friendly product display title.
    ///
    /// # Returns
    ///
    /// Borrowed string slice of `ProductName`.
    #[must_use]
    pub fn product_name(&self) -> &str {
        &self.product_name
    }

    /// Returns the publisher or vendor name.
    ///
    /// # Returns
    ///
    /// Borrowed string slice of `Manufacturer`.
    #[must_use]
    pub fn manufacturer(&self) -> &str {
        &self.manufacturer
    }

    /// Returns the structured [`ProductVersion`].
    ///
    /// # Returns
    ///
    /// Copy of the package's [`ProductVersion`].
    #[must_use]
    pub const fn version(&self) -> ProductVersion {
        self.version
    }

    /// Returns the braced `ProductCode` GUID string.
    ///
    /// # Returns
    ///
    /// Borrowed string slice of `ProductCode`.
    #[must_use]
    pub fn product_code(&self) -> &str {
        &self.product_code
    }
}

/// Resolves [`PackageMetadata`] from a deserialized [`Database`] and its [`SummaryInfo`].
///
/// Falls back to summary stream properties (`subject`, `author`, `rev_number`) when
/// corresponding `Property` table rows are absent or malformed.
pub(crate) fn resolve_loaded_metadata(
    database: &Database,
    summary_info: &SummaryInfo,
) -> PackageMetadata {
    let mut product_name = summary_info
        .subject
        .clone()
        .unwrap_or_else(|| "Unknown Product".to_string());
    let mut manufacturer = summary_info
        .author
        .clone()
        .unwrap_or_else(|| "Unknown Manufacturer".to_string());
    let mut product_code = summary_info
        .rev_number
        .clone()
        .unwrap_or_else(|| "{00000000-0000-0000-0000-000000000000}".to_string());
    let mut version = ProductVersion::new(1, 0, 0);

    for rec in database.get_records("Property") {
        let Ok(prop_row) = PropertyRow::from_record(rec) else {
            continue;
        };
        match prop_row.property.as_str() {
            "ProductName" => product_name = prop_row.value,
            "Manufacturer" => manufacturer = prop_row.value,
            "ProductCode" => product_code = prop_row.value,
            "ProductVersion" => {
                if let Ok(parsed_ver) = ProductVersion::parse(&prop_row.value) {
                    version = parsed_ver;
                }
            }
            _ => {}
        }
    }

    PackageMetadata::new(product_name, manufacturer, version, product_code)
}

/// Computes `(unix_nanos, windows_filetime_100ns)` from [`std::time::SystemTime::now`].
///
/// # Returns
///
/// Tuple `(nanos_since_unix_epoch, ticks_100ns_since_1601)`.
fn current_windows_filetime_and_nanos() -> (u128, u64) {
    let now_dur = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default();
    let filetime_100ns = now_dur
        .as_secs()
        .saturating_add(11_644_473_600)
        .saturating_mul(10_000_000)
        .saturating_add(u64::from(now_dur.subsec_nanos() / 100));
    (now_dur.as_nanos(), filetime_100ns)
}

/// Synthesizes [`PackageMetadata`] and [`SummaryInfo`] from a linked [`Database`] and cabinet map.
///
/// # Arguments
///
/// * `database` - Source [`Database`] whose `Property` and `Media` tables are inspected.
/// * `embedded_cabinets` - Map of embedded cabinet/stream names to byte buffers.
///
/// # Returns
///
/// Synthesized `(PackageMetadata, SummaryInfo)` pair.
pub(crate) fn synthesize_from_database(
    database: &Database,
    embedded_cabinets: &HashMap<String, Vec<u8>>,
) -> (PackageMetadata, SummaryInfo) {
    let find_prop = |name: &str| database.get_property_value(name).map(str::to_owned);
    let (timestamp, filetime_100ns) = current_windows_filetime_and_nanos();

    let product_name = find_prop("ProductName").unwrap_or_else(|| "WiX Application".to_string());
    let manufacturer = find_prop("Manufacturer").unwrap_or_else(|| "WiX Author".to_string());
    let raw_product_code = find_prop("ProductCode")
        .unwrap_or_else(|| "{00000000-0000-0000-0000-000000000000}".to_string());
    let version = find_prop("ProductVersion")
        .and_then(|v| ProductVersion::parse(&v).ok())
        .unwrap_or_else(|| ProductVersion::new(1, 0, 0));

    let product_code = if raw_product_code == "*" || raw_product_code == "?" {
        let seed = format!(
            "{product_name}_{manufacturer}_{version}_{timestamp}_{}",
            std::process::id()
        );
        ComponentGuid::generate_deterministic("ProductCode", &seed).to_string()
    } else {
        raw_product_code
    };

    let metadata = PackageMetadata::new(
        product_name.clone(),
        manufacturer.clone(),
        version,
        product_code.clone(),
    );

    let product_platform = find_prop("ProductPlatform")
        .or_else(|| find_prop("ModulePlatform"))
        .or_else(|| find_prop("Platform"))
        .unwrap_or_else(|| "x86".to_string());
    let arch = Architecture::parse(&product_platform).unwrap_or(Architecture::X86);

    let product_language = find_prop("ProductLanguage")
        .or_else(|| find_prop("ModuleLanguage"))
        .or_else(|| find_prop("Languages"))
        .or_else(|| find_prop("Language"))
        .unwrap_or_else(|| "1033".to_string());
    let parsed_langs: Vec<u16> = product_language
        .split(',')
        .filter_map(|p| p.trim().parse::<u16>().ok())
        .collect();
    let langs = if parsed_langs.is_empty() {
        vec![1033]
    } else {
        parsed_langs
    };
    let template_str = find_prop("SummaryTemplate")
        .unwrap_or_else(|| TemplateSummary::new(arch, langs).to_string());

    let page_count = find_prop("InstallerVersion")
        .and_then(|iv| iv.trim().parse::<i32>().ok())
        .map_or_else(
            || arch.min_installer_version().max(500),
            |iv| iv.max(arch.min_installer_version()),
        );

    let package_code_seed = format!("{timestamp}-{}-{product_code}", std::process::id());
    let package_code = ComponentGuid::generate_deterministic("packagecode", &package_code_seed)
        .to_string()
        .to_uppercase();

    let has_media_cab = database
        .media_rows()
        .iter()
        .any(|row| row.cabinet.as_ref().is_some_and(|c| !c.is_empty()));
    let mut word_count =
        if !embedded_cabinets.is_empty() || !database.embedded_cabinets.is_empty() || has_media_cab
        {
            2
        } else {
            0
        };
    if find_prop("InstallPrivileges").is_some_and(|p| p.eq_ignore_ascii_case("limited")) {
        word_count |= 8;
    }

    let codepage = find_prop("ProductCodepage")
        .or_else(|| find_prop("SummaryCodepage"))
        .and_then(|cp| cp.parse::<u16>().ok())
        .unwrap_or(CODEPAGE_ANSI_1252);

    let subject = find_prop("ProductDescription").unwrap_or_else(|| product_name.clone());
    let comments = Some(find_prop("ProductComments").unwrap_or_else(|| {
        format!("This installer database contains the logic and data required to install {product_name}.")
    }));
    let keywords = Some(find_prop("ProductKeywords").unwrap_or_else(|| "Installer".to_string()));

    let summary_info = SummaryInfo {
        codepage: Some(codepage),
        title: Some("Installation Database".to_string()),
        subject: Some(subject),
        author: Some(manufacturer),
        rev_number: Some(package_code),
        template: Some(template_str),
        comments,
        keywords,
        create_time: Some(filetime_100ns),
        last_save_time: Some(filetime_100ns),
        page_count: Some(page_count),
        word_count: Some(word_count),
        app_name: Some(format!("msi-rs {}", env!("CARGO_PKG_VERSION"))),
        security: Some(2),
        ..SummaryInfo::default()
    };

    (metadata, summary_info)
}
