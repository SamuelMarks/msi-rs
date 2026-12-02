//! C-ABI interface for creating and configuring Windows Installer packages via `PackageBuilder`.
//!
//! Exposes complete package authoring capabilities to external languages.

use crate::error::{c_str_to_opt_str, c_str_to_str, ffi_boundary, MSI_SUCCESS};
use crate::types::{MsiPackageBuilderHandle, MsiPackageHandle};
use msi::cab::folder::CompressionType;
use msi::cab::writer::CabinetWriter;
use msi::database::tables::core::{
    file_attributes, ComponentRow, DirectoryRow, FeatureComponentsRow, FeatureRow, FileHashRow,
    FileRow, MediaRow,
};
use msi::database::tables::types::{
    ComponentGuid, ComponentName, DirectoryId, FeatureName, FileKey,
};
use msi::package::{PackageBuilder, ProductVersion};
use msi::MsiError;
use std::ffi::c_char;
use std::fs;
use std::path::Path;

/// Constructs a new [`MsiPackageBuilderHandle`].
///
/// # Arguments
///
/// * `product_name` - Descriptive product name.
/// * `manufacturer` - Manufacturer name.
/// * `ver_major` - Major product version component.
/// * `ver_minor` - Minor product version component.
/// * `ver_build` - Build product version component.
/// * `product_code` - Product code GUID in `{XXXXXXXX-XXXX-XXXX-XXXX-XXXXXXXXXXXX}` format.
/// * `out_builder` - Pointer receiving the allocated builder handle.
///
/// # Returns
///
/// [`MSI_SUCCESS`] on success, or an error code.
///
/// # Errors
///
/// Returns [`crate::error::MSI_ERROR_NULL_POINTER`] or [`crate::error::MSI_ERROR_INVALID_ARGUMENT`] if arguments are invalid.
///
/// # Safety
///
/// All string pointers must be valid null-terminated C strings.
/// `out_builder` must point to valid writable memory.
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
pub unsafe extern "C" fn msi_package_builder_create(
    product_name: *const c_char,
    manufacturer: *const c_char,
    ver_major: u8,
    ver_minor: u8,
    ver_build: u16,
    product_code: *const c_char,
    out_builder: *mut *mut MsiPackageBuilderHandle,
) -> i32 {
    // SAFETY: Pointer validity, alignment, and buffer bounds are verified by the caller/checks above.
    unsafe {
        ffi_boundary(|| {
            if out_builder.is_null() {
                return Err(MsiError::FfiNullPointer {
                    parameter: "out_builder",
                });
            }

            let name = c_str_to_str(product_name, "product_name")?;
            let mfr = c_str_to_str(manufacturer, "manufacturer")?;
            let code = c_str_to_str(product_code, "product_code")?;

            let version = ProductVersion::new(ver_major, ver_minor, ver_build);

            let builder = PackageBuilder::default()
                .product_name(name)
                .manufacturer(mfr)
                .version(version)
                .product_code(code);

            *out_builder = Box::into_raw(Box::new(MsiPackageBuilderHandle { inner: builder }));
            Ok(MSI_SUCCESS)
        })
    }
}

/// Sets the product name on the builder.
///
/// # Arguments
///
/// * `builder` - Target builder handle.
/// * `name` - Product name.
///
/// # Returns
///
/// [`MSI_SUCCESS`] on success, or an error code.
///
/// # Safety
///
/// `builder` must be a valid pointer obtained from `msi_package_builder_create`.
/// `name` must be a valid null-terminated C string.
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
pub unsafe extern "C" fn msi_package_builder_set_product_name(
    builder: *mut MsiPackageBuilderHandle,
    name: *const c_char,
) -> i32 {
    // SAFETY: Pointer validity, alignment, and buffer bounds are verified by the caller/checks above.
    unsafe {
        ffi_boundary(|| {
            if builder.is_null() {
                return Err(MsiError::FfiNullPointer {
                    parameter: "builder",
                });
            }
            let val = c_str_to_str(name, "name")?;
            (*builder).inner = std::mem::take(&mut (*builder).inner).product_name(val);
            Ok(MSI_SUCCESS)
        })
    }
}

/// Sets the manufacturer name on the builder.
///
/// # Arguments
///
/// * `builder` - Target builder handle.
/// * `manufacturer` - Manufacturer name.
///
/// # Returns
///
/// [`MSI_SUCCESS`] on success, or an error code.
///
/// # Safety
///
/// `builder` must be a valid pointer obtained from `msi_package_builder_create`.
/// `manufacturer` must be a valid null-terminated C string.
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
pub unsafe extern "C" fn msi_package_builder_set_manufacturer(
    builder: *mut MsiPackageBuilderHandle,
    manufacturer: *const c_char,
) -> i32 {
    // SAFETY: Pointer validity, alignment, and buffer bounds are verified by the caller/checks above.
    unsafe {
        ffi_boundary(|| {
            if builder.is_null() {
                return Err(MsiError::FfiNullPointer {
                    parameter: "builder",
                });
            }
            let val = c_str_to_str(manufacturer, "manufacturer")?;
            (*builder).inner = std::mem::take(&mut (*builder).inner).manufacturer(val);
            Ok(MSI_SUCCESS)
        })
    }
}

/// Sets the product version on the builder.
///
/// # Arguments
///
/// * `builder` - Target builder handle.
/// * `ver_major` - Major version.
/// * `ver_minor` - Minor version.
/// * `ver_build` - Build version.
///
/// # Returns
///
/// [`MSI_SUCCESS`] on success, or an error code.
///
/// # Safety
///
/// `builder` must be a valid pointer obtained from `msi_package_builder_create`.
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
pub unsafe extern "C" fn msi_package_builder_set_version(
    builder: *mut MsiPackageBuilderHandle,
    ver_major: u8,
    ver_minor: u8,
    ver_build: u16,
) -> i32 {
    // SAFETY: Pointer validity, alignment, and buffer bounds are verified by the caller/checks above.
    unsafe {
        ffi_boundary(|| {
            if builder.is_null() {
                return Err(MsiError::FfiNullPointer {
                    parameter: "builder",
                });
            }
            let version = ProductVersion::new(ver_major, ver_minor, ver_build);
            (*builder).inner = std::mem::take(&mut (*builder).inner).version(version);
            Ok(MSI_SUCCESS)
        })
    }
}

/// Sets the product code GUID on the builder.
///
/// # Arguments
///
/// * `builder` - Target builder handle.
/// * `product_code` - GUID string in `{XXXXXXXX-XXXX-XXXX-XXXX-XXXXXXXXXXXX}` format.
///
/// # Returns
///
/// [`MSI_SUCCESS`] on success, or an error code.
///
/// # Safety
///
/// `builder` must be a valid pointer obtained from `msi_package_builder_create`.
/// `product_code` must be a valid null-terminated C string.
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
pub unsafe extern "C" fn msi_package_builder_set_product_code(
    builder: *mut MsiPackageBuilderHandle,
    product_code: *const c_char,
) -> i32 {
    // SAFETY: Pointer validity, alignment, and buffer bounds are verified by the caller/checks above.
    unsafe {
        ffi_boundary(|| {
            if builder.is_null() {
                return Err(MsiError::FfiNullPointer {
                    parameter: "builder",
                });
            }
            let code = c_str_to_str(product_code, "product_code")?;
            (*builder).inner = std::mem::take(&mut (*builder).inner).product_code(code);
            Ok(MSI_SUCCESS)
        })
    }
}

/// Sets the upgrade code GUID on the builder.
///
/// # Arguments
///
/// * `builder` - Target builder handle.
/// * `upgrade_code` - GUID string in `{XXXXXXXX-XXXX-XXXX-XXXX-XXXXXXXXXXXX}` format.
///
/// # Returns
///
/// [`MSI_SUCCESS`] on success, or an error code.
///
/// # Safety
///
/// `builder` must be a valid pointer obtained from `msi_package_builder_create`.
/// `upgrade_code` must be a valid null-terminated C string.
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
pub unsafe extern "C" fn msi_package_builder_set_upgrade_code(
    builder: *mut MsiPackageBuilderHandle,
    upgrade_code: *const c_char,
) -> i32 {
    // SAFETY: Pointer validity, alignment, and buffer bounds are verified by the caller/checks above.
    unsafe {
        ffi_boundary(|| {
            if builder.is_null() {
                return Err(MsiError::FfiNullPointer {
                    parameter: "builder",
                });
            }
            let code = c_str_to_str(upgrade_code, "upgrade_code")?;
            (*builder).inner = std::mem::take(&mut (*builder).inner).upgrade_code(code);
            Ok(MSI_SUCCESS)
        })
    }
}

/// Sets the target processor architecture on the builder (e.g., `"x86"`, `"x64"`, `"arm"`, `"arm64"`, `"ia64"`, `"neutral"`).
///
/// # Arguments
///
/// * `builder` - Target builder handle.
/// * `arch` - Null-terminated C string specifying the target architecture.
///
/// # Returns
///
/// [`MSI_SUCCESS`] on success, or an error code.
///
/// # Safety
///
/// `builder` must be a valid pointer obtained from `msi_package_builder_create`.
/// `arch` must be a valid null-terminated C string.
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
pub unsafe extern "C" fn msi_package_builder_set_architecture(
    builder: *mut MsiPackageBuilderHandle,
    arch: *const c_char,
) -> i32 {
    // SAFETY: Pointer validity, alignment, and buffer bounds are verified by the caller/checks above.
    unsafe {
        ffi_boundary(|| {
            if builder.is_null() {
                return Err(MsiError::FfiNullPointer {
                    parameter: "builder",
                });
            }
            let arch_str = c_str_to_str(arch, "arch")?;
            let parsed_arch = msi::Architecture::parse(arch_str)?;
            (*builder).inner = std::mem::take(&mut (*builder).inner).architecture(parsed_arch);
            Ok(MSI_SUCCESS)
        })
    }
}

/// Sets the minimum Windows Installer schema version (`PID_PAGECOUNT`, e.g., `200`, `300`, `500`) on the builder.
///
/// # Arguments
///
/// * `builder` - Target builder handle.
/// * `installer_version` - Integer installer version (`>= 100`).
///
/// # Returns
///
/// [`MSI_SUCCESS`] on success, or an error code.
///
/// # Safety
///
/// `builder` must be a valid pointer obtained from `msi_package_builder_create`.
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
pub unsafe extern "C" fn msi_package_builder_set_installer_version(
    builder: *mut MsiPackageBuilderHandle,
    installer_version: i32,
) -> i32 {
    // SAFETY: Pointer validity, alignment, and buffer bounds are verified by the caller/checks above.
    unsafe {
        ffi_boundary(|| {
            if builder.is_null() {
                return Err(MsiError::FfiNullPointer {
                    parameter: "builder",
                });
            }
            if installer_version < 100 {
                return Err(MsiError::InvalidArgument {
                    argument: "installer_version".to_string(),
                    reason: format!("installer_version must be >= 100, got {installer_version}"),
                });
            }
            (*builder).inner =
                std::mem::take(&mut (*builder).inner).installer_version(installer_version);
            Ok(MSI_SUCCESS)
        })
    }
}

/// Adds a property to the package's `Property` table.
///
/// # Arguments
///
/// * `builder` - Target builder handle.
/// * `name` - Property identifier.
/// * `value` - Property value string.
///
/// # Returns
///
/// [`MSI_SUCCESS`] on success, or an error code.
///
/// # Safety
///
/// `builder` must be a valid pointer obtained from `msi_package_builder_create`.
/// `name` and `value` must be valid null-terminated C strings.
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
pub unsafe extern "C" fn msi_package_builder_add_property(
    builder: *mut MsiPackageBuilderHandle,
    name: *const c_char,
    value: *const c_char,
) -> i32 {
    // SAFETY: Pointer validity, alignment, and buffer bounds are verified by the caller/checks above.
    unsafe {
        ffi_boundary(|| {
            if builder.is_null() {
                return Err(MsiError::FfiNullPointer {
                    parameter: "builder",
                });
            }
            let prop_name = c_str_to_str(name, "name")?;
            let prop_val = c_str_to_str(value, "value")?;
            (*builder).inner =
                std::mem::take(&mut (*builder).inner).add_property(prop_name, prop_val);
            Ok(MSI_SUCCESS)
        })
    }
}

/// Adds a directory definition to the package.
///
/// # Arguments
///
/// * `builder` - Target builder handle.
/// * `dir_id` - Directory identifier (e.g. "TARGETDIR" or "INSTALLDIR").
/// * `parent_id` - Optional parent directory identifier, or NULL for root.
/// * `default_dir` - Directory path specifier (e.g. "`SourceDir`" or "PFiles|Program Files").
///
/// # Returns
///
/// [`MSI_SUCCESS`] on success, or an error code.
///
/// # Safety
///
/// All non-null string pointers must be valid null-terminated C strings.
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
pub unsafe extern "C" fn msi_package_builder_add_directory(
    builder: *mut MsiPackageBuilderHandle,
    dir_id: *const c_char,
    parent_id: *const c_char,
    default_dir: *const c_char,
) -> i32 {
    // SAFETY: Pointer validity, alignment, and buffer bounds are verified by the caller/checks above.
    unsafe {
        ffi_boundary(|| {
            if builder.is_null() {
                return Err(MsiError::FfiNullPointer {
                    parameter: "builder",
                });
            }
            let id_str = c_str_to_str(dir_id, "dir_id")?;
            let directory = DirectoryId::new(id_str)?;

            let parent_opt = c_str_to_opt_str(parent_id, "parent_id")?;
            let directory_parent = match parent_opt {
                Some(s) => Some(DirectoryId::new(s)?),
                None => None,
            };

            let def_dir = c_str_to_str(default_dir, "default_dir")?;

            let row = DirectoryRow {
                directory,
                directory_parent,
                default_dir: def_dir.to_string(),
            };

            (*builder).inner = std::mem::take(&mut (*builder).inner).add_directory(row);
            Ok(MSI_SUCCESS)
        })
    }
}

/// Adds a component definition to the package.
///
/// # Arguments
///
/// * `builder` - Target builder handle.
/// * `comp_id` - Component identifier.
/// * `comp_guid` - Optional Component GUID `{...}`, or NULL for unmanaged.
/// * `dir_id` - Foreign key to Directory table.
/// * `attributes` - Component attributes bitmask.
/// * `condition` - Optional installation condition expression, or NULL.
/// * `keypath` - Optional keypath file or registry key, or NULL.
///
/// # Returns
///
/// [`MSI_SUCCESS`] on success, or an error code.
///
/// # Safety
///
/// All non-null string pointers must be valid null-terminated C strings.
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
pub unsafe extern "C" fn msi_package_builder_add_component(
    builder: *mut MsiPackageBuilderHandle,
    comp_id: *const c_char,
    comp_guid: *const c_char,
    dir_id: *const c_char,
    attributes: i16,
    condition: *const c_char,
    keypath: *const c_char,
) -> i32 {
    // SAFETY: Pointer validity, alignment, and buffer bounds are verified by the caller/checks above.
    unsafe {
        ffi_boundary(|| {
            if builder.is_null() {
                return Err(MsiError::FfiNullPointer {
                    parameter: "builder",
                });
            }
            let id_str = c_str_to_str(comp_id, "comp_id")?;
            let component = ComponentName::new(id_str)?;

            let guid_opt = c_str_to_opt_str(comp_guid, "comp_guid")?;
            let component_id = match guid_opt {
                Some(g) => Some(ComponentGuid::parse(g)?),
                None => None,
            };

            let dir_str = c_str_to_str(dir_id, "dir_id")?;
            let directory = DirectoryId::new(dir_str)?;

            let cond_opt = c_str_to_opt_str(condition, "condition")?.map(ToString::to_string);
            let keypath_opt = c_str_to_opt_str(keypath, "keypath")?.map(ToString::to_string);

            let row = ComponentRow {
                component,
                component_id,
                directory,
                attributes,
                condition: cond_opt,
                key_path: keypath_opt,
            };

            (*builder).inner = std::mem::take(&mut (*builder).inner).add_component(row);
            Ok(MSI_SUCCESS)
        })
    }
}

/// Adds a feature definition to the package.
///
/// # Arguments
///
/// * `builder` - Target builder handle.
/// * `feat_id` - Feature identifier.
/// * `parent_id` - Optional parent feature identifier, or NULL.
/// * `title` - Optional UI title, or NULL.
/// * `description` - Optional UI description, or NULL.
/// * `display` - Optional UI display flag (>= 0 for value, < 0 for NULL).
/// * `level` - Initial installation level.
/// * `dir_id` - Optional directory reference, or NULL.
/// * `attributes` - Feature attribute bitmask.
///
/// # Returns
///
/// [`MSI_SUCCESS`] on success, or an error code.
///
/// # Safety
///
/// All non-null string pointers must be valid null-terminated C strings.
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
pub unsafe extern "C" fn msi_package_builder_add_feature(
    builder: *mut MsiPackageBuilderHandle,
    feat_id: *const c_char,
    parent_id: *const c_char,
    title: *const c_char,
    description: *const c_char,
    display: i16,
    level: i16,
    dir_id: *const c_char,
    attributes: i16,
) -> i32 {
    // SAFETY: Pointer validity, alignment, and buffer bounds are verified by the caller/checks above.
    unsafe {
        ffi_boundary(|| {
            if builder.is_null() {
                return Err(MsiError::FfiNullPointer {
                    parameter: "builder",
                });
            }
            let id_str = c_str_to_str(feat_id, "feat_id")?;
            let feature = FeatureName::new(id_str)?;

            let parent_opt = c_str_to_opt_str(parent_id, "parent_id")?;
            let feature_parent = match parent_opt {
                Some(p) => Some(FeatureName::new(p)?),
                None => None,
            };

            let title_opt = c_str_to_opt_str(title, "title")?.map(ToString::to_string);
            let desc_opt = c_str_to_opt_str(description, "description")?.map(ToString::to_string);
            let display_opt = (display >= 0).then_some(display);

            let dir_opt = c_str_to_opt_str(dir_id, "dir_id")?;
            let directory = match dir_opt {
                Some(d) => Some(DirectoryId::new(d)?),
                None => None,
            };

            let row = FeatureRow {
                feature,
                feature_parent,
                title: title_opt,
                description: desc_opt,
                display: display_opt,
                level,
                directory,
                attributes,
            };

            (*builder).inner = std::mem::take(&mut (*builder).inner).add_feature(row);
            Ok(MSI_SUCCESS)
        })
    }
}

/// Links a component to a feature in the `FeatureComponents` table.
///
/// # Arguments
///
/// * `builder` - Target builder handle.
/// * `feat_id` - Feature identifier.
/// * `comp_id` - Component identifier.
///
/// # Returns
///
/// [`MSI_SUCCESS`] on success, or an error code.
///
/// # Safety
///
/// All string pointers must be valid null-terminated C strings.
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
pub unsafe extern "C" fn msi_package_builder_add_feature_component(
    builder: *mut MsiPackageBuilderHandle,
    feat_id: *const c_char,
    comp_id: *const c_char,
) -> i32 {
    // SAFETY: Pointer validity, alignment, and buffer bounds are verified by the caller/checks above.
    unsafe {
        ffi_boundary(|| {
            if builder.is_null() {
                return Err(MsiError::FfiNullPointer {
                    parameter: "builder",
                });
            }
            let feat_str = c_str_to_str(feat_id, "feat_id")?;
            let comp_str = c_str_to_str(comp_id, "comp_id")?;

            let feature = FeatureName::new(feat_str)?;
            let component = ComponentName::new(comp_str)?;

            let row = FeatureComponentsRow { feature, component };
            (*builder).inner = std::mem::take(&mut (*builder).inner)
                .add_record("FeatureComponents", row.to_record());
            Ok(MSI_SUCCESS)
        })
    }
}

/// Adds a file definition to the `File` table.
///
/// # Arguments
///
/// * `builder` - Target builder handle.
/// * `file_id` - File identifier.
/// * `comp_id` - Foreign key to Component table.
/// * `file_name` - File name (e.g. "app.exe" or "app.exe|Application.exe").
/// * `file_size` - File size in bytes.
/// * `version` - Optional version string, or NULL.
/// * `language` - Optional language string, or NULL.
/// * `attributes` - File attribute flags.
/// * `sequence` - Sequence number in media.
///
/// # Returns
///
/// [`MSI_SUCCESS`] on success, or an error code.
///
/// # Safety
///
/// All non-null string pointers must be valid null-terminated C strings.
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
pub unsafe extern "C" fn msi_package_builder_add_file(
    builder: *mut MsiPackageBuilderHandle,
    file_id: *const c_char,
    comp_id: *const c_char,
    file_name: *const c_char,
    file_size: u32,
    version: *const c_char,
    language: *const c_char,
    attributes: i16,
    sequence: i16,
) -> i32 {
    // SAFETY: Pointer validity, alignment, and buffer bounds are verified by the caller/checks above.
    unsafe {
        ffi_boundary(|| {
            if builder.is_null() {
                return Err(MsiError::FfiNullPointer {
                    parameter: "builder",
                });
            }
            let f_id = c_str_to_str(file_id, "file_id")?;
            let c_id = c_str_to_str(comp_id, "comp_id")?;
            let f_name = c_str_to_str(file_name, "file_name")?;

            let file = FileKey::new(f_id)?;
            let component = ComponentName::new(c_id)?;

            let ver_opt = c_str_to_opt_str(version, "version")?.map(ToString::to_string);
            let lang_opt = c_str_to_opt_str(language, "language")?.map(ToString::to_string);

            let row = FileRow {
                file,
                component,
                file_name: f_name.to_string(),
                file_size: i32::try_from(file_size).unwrap_or(i32::MAX),
                version: ver_opt,
                language: lang_opt,
                attributes: Some(attributes),
                sequence,
            };

            (*builder).inner = std::mem::take(&mut (*builder).inner).add_file(row);
            Ok(MSI_SUCCESS)
        })
    }
}

/// Adds a media disk definition to the `Media` table.
///
/// # Arguments
///
/// * `builder` - Target builder handle.
/// * `disk_id` - 1-based disk number.
/// * `last_sequence` - Maximum sequence number of file on this disk.
/// * `disk_prompt` - Optional prompt string, or NULL.
/// * `cabinet` - Optional cabinet name (e.g. "#cab1.cab"), or NULL.
/// * `volume_label` - Optional volume label, or NULL.
/// * `source` - Optional source folder property, or NULL.
///
/// # Returns
///
/// [`MSI_SUCCESS`] on success, or an error code.
///
/// # Safety
///
/// All non-null string pointers must be valid null-terminated C strings.
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
pub unsafe extern "C" fn msi_package_builder_add_media(
    builder: *mut MsiPackageBuilderHandle,
    disk_id: i16,
    last_sequence: u32,
    disk_prompt: *const c_char,
    cabinet: *const c_char,
    volume_label: *const c_char,
    source: *const c_char,
) -> i32 {
    // SAFETY: Pointer validity, alignment, and buffer bounds are verified by the caller/checks above.
    unsafe {
        ffi_boundary(|| {
            if builder.is_null() {
                return Err(MsiError::FfiNullPointer {
                    parameter: "builder",
                });
            }
            let prompt_opt = c_str_to_opt_str(disk_prompt, "disk_prompt")?.map(ToString::to_string);
            let cab_opt = c_str_to_opt_str(cabinet, "cabinet")?.map(ToString::to_string);
            let vol_opt = c_str_to_opt_str(volume_label, "volume_label")?.map(ToString::to_string);
            let src_opt = c_str_to_opt_str(source, "source")?.map(ToString::to_string);

            let row = MediaRow {
                disk_id,
                last_sequence: i32::try_from(last_sequence).unwrap_or(i32::MAX),
                disk_prompt: prompt_opt,
                cabinet: cab_opt,
                volume_label: vol_opt,
                source: src_opt,
            };

            (*builder).inner = std::mem::take(&mut (*builder).inner).add_media(row);
            Ok(MSI_SUCCESS)
        })
    }
}

/// Injects an embedded cabinet stream archive into the package.
///
/// # Arguments
///
/// * `builder` - Target builder handle.
/// * `cab_name` - Cabinet stream name (e.g. "#cab1.cab").
/// * `cab_data` - Pointer to cabinet file bytes.
/// * `cab_len` - Length of cabinet file bytes.
///
/// # Returns
///
/// [`MSI_SUCCESS`] on success, or an error code.
///
/// # Safety
///
/// `cab_name` must be a valid null-terminated C string.
/// `cab_data` must point to valid memory of at least `cab_len` bytes.
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
pub unsafe extern "C" fn msi_package_builder_add_embedded_cabinet(
    builder: *mut MsiPackageBuilderHandle,
    cab_name: *const c_char,
    cab_data: *const u8,
    cab_len: usize,
) -> i32 {
    // SAFETY: Pointer validity, alignment, and buffer bounds are verified by the caller/checks above.
    unsafe {
        ffi_boundary(|| {
            if builder.is_null() {
                return Err(MsiError::FfiNullPointer {
                    parameter: "builder",
                });
            }
            if cab_data.is_null() && cab_len > 0 {
                return Err(MsiError::FfiNullPointer {
                    parameter: "cab_data",
                });
            }

            let name = c_str_to_str(cab_name, "cab_name")?;
            let data = if cab_len > 0 {
                std::slice::from_raw_parts(cab_data, cab_len).to_vec()
            } else {
                Vec::new()
            };

            (*builder).inner =
                std::mem::take(&mut (*builder).inner).add_embedded_cabinet(name, data);
            Ok(MSI_SUCCESS)
        })
    }
}

/// Automatically reads files from disk, generates hashes, compresses an embedded cabinet,
/// and populates the `File`, `FileHash`, `Media`, and cabinet streams.
///
/// # Arguments
///
/// * `builder` - Target builder handle.
/// * `source_paths` - Array of local filesystem source paths.
/// * `target_file_ids` - Array of unique File table identifiers.
/// * `component_ids` - Array of Component table foreign keys.
/// * `file_count` - Number of files in the arrays.
/// * `compression_type` - Compression algorithm (`0` None, `1` MSZIP, `2` Quantum, `3` LZX).
/// * `cabinet_name` - Cabinet stream name, or NULL to default to `"#cab1.cab"`.
///
/// # Returns
///
/// [`MSI_SUCCESS`] on success, or an error code.
///
/// # Safety
///
/// All array pointers must point to arrays of at least `file_count` valid null-terminated C strings.
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
pub unsafe extern "C" fn msi_package_builder_pack_files_from_disk(
    builder: *mut MsiPackageBuilderHandle,
    source_paths: *const *const c_char,
    target_file_ids: *const *const c_char,
    component_ids: *const *const c_char,
    file_count: usize,
    compression_type: i32,
    cabinet_name: *const c_char,
) -> i32 {
    // SAFETY: Pointer validity, alignment, and buffer bounds are verified by the caller/checks above.
    unsafe {
        ffi_boundary(|| {
            if builder.is_null() {
                return Err(MsiError::FfiNullPointer {
                    parameter: "builder",
                });
            }

            if file_count == 0 {
                return Ok(MSI_SUCCESS);
            }

            let Ok(last_seq_i16) = i16::try_from(file_count) else {
                return Err(MsiError::InvalidArgument {
                    argument: "file_count".to_string(),
                    reason: format!("Total file count {file_count} overflows i16 sequence limit"),
                });
            };
            let last_seq = i32::from(last_seq_i16);

            if source_paths.is_null() || target_file_ids.is_null() || component_ids.is_null() {
                return Err(MsiError::FfiNullPointer {
                    parameter: "source_paths/target_file_ids/component_ids",
                });
            }

            let comp_type = match compression_type {
                0 => CompressionType::None,
                2 => CompressionType::Quantum,
                3 => CompressionType::Lzx { window_bits: 17 },
                _ => CompressionType::Mszip,
            };

            let cab_name = c_str_to_opt_str(cabinet_name, "cabinet_name")?.unwrap_or("#cab1.cab");

            let mut cab_writer = CabinetWriter::new(comp_type);

            for i in 0..file_count {
                let src_ptr = *source_paths.add(i);
                let fid_ptr = *target_file_ids.add(i);
                let cid_ptr = *component_ids.add(i);

                let src_path = c_str_to_str(src_ptr, "source_paths[i]")?;
                let file_id = c_str_to_str(fid_ptr, "target_file_ids[i]")?;
                let comp_id = c_str_to_str(cid_ptr, "component_ids[i]")?;

                let data = fs::read(src_path)?;

                let (hash_part1, hash_part2, hash_part3, hash_part4) =
                    msi::database::md5::format_msi_md5_quads(&data);

                let file_key = FileKey::new(file_id)?;
                let component_name = ComponentName::new(comp_id)?;

                let hash_row = FileHashRow {
                    file: file_key.clone(),
                    options: 0,
                    hash_part1,
                    hash_part2,
                    hash_part3,
                    hash_part4,
                };

                let file_name_str = Path::new(src_path)
                    .file_name()
                    .and_then(|f| f.to_str())
                    .unwrap_or(file_id);

                #[allow(
                    clippy::cast_possible_truncation,
                    reason = "Bounded binary format or domain value fits within target integer width"
                )]
                #[allow(
                    clippy::cast_possible_wrap,
                    reason = "Unsigned protocol or binary format width intentionally reinterpreted as signed integer"
                )]
                let seq = i.saturating_add(1) as i16;
                let file_size = i32::try_from(data.len()).unwrap_or(i32::MAX);

                let file_row = FileRow {
                    file: file_key,
                    component: component_name,
                    file_name: file_name_str.to_string(),
                    file_size,
                    version: None,
                    language: None,
                    attributes: Some(file_attributes::COMPRESSED),
                    sequence: seq,
                };

                (*builder).inner = std::mem::take(&mut (*builder).inner)
                    .add_record("MsiFileHash", hash_row.to_record())
                    .add_file(file_row);

                cab_writer.add_file(file_id, &data)?;
            }

            let cab_bytes = cab_writer.build().unwrap_or_default();

            let media_row = MediaRow {
                disk_id: 1,
                last_sequence: last_seq,
                disk_prompt: None,
                cabinet: Some(cab_name.to_string()),
                volume_label: None,
                source: None,
            };

            (*builder).inner = std::mem::take(&mut (*builder).inner)
                .add_media(media_row)
                .add_embedded_cabinet(cab_name, cab_bytes);

            Ok(MSI_SUCCESS)
        })
    }
}

/// Builds and validates the package, returning an [`MsiPackageHandle`].
///
/// # Arguments
///
/// * `builder` - Target builder handle.
/// * `out_package` - Pointer receiving the constructed package handle.
///
/// # Returns
///
/// [`MSI_SUCCESS`] on success, or an error code.
///
/// # Safety
///
/// `builder` must be a valid pointer obtained from `msi_package_builder_create`.
/// `out_package` must point to valid writable memory.
#[cfg_attr(not(test), no_mangle)]
#[inline(never)]
pub unsafe extern "C" fn msi_package_builder_build(
    builder: *mut MsiPackageBuilderHandle,
    out_package: *mut *mut MsiPackageHandle,
) -> i32 {
    // SAFETY: Pointer validity, alignment, and buffer bounds are verified by the caller/checks above.
    unsafe {
        ffi_boundary(|| {
            if builder.is_null() {
                return Err(MsiError::FfiNullPointer {
                    parameter: "builder",
                });
            }
            if out_package.is_null() {
                return Err(MsiError::FfiNullPointer {
                    parameter: "out_package",
                });
            }

            let pkg = (*builder).inner.clone().build()?;

            *out_package = Box::into_raw(Box::new(MsiPackageHandle { inner: pkg }));
            Ok(MSI_SUCCESS)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::*;
    use crate::types::{msi_package_builder_destroy, msi_package_destroy};
    use std::ffi::{CStr, CString};
    use std::ptr;

    /// Exercises null-pointer checks for file, cabinet, and disk-packing methods on a valid `builder`.
    fn assert_builder_file_and_cabinet_null_arguments(
        builder: *mut MsiPackageBuilderHandle,
        name: &CStr,
    ) {
        // SAFETY: `builder` is valid and null pointers are rejected at the FFI boundary.
        unsafe {
            let np = name.as_ptr();
            for (f, c, n) in [
                (ptr::null(), np, np),
                (np, ptr::null(), np),
                (np, np, ptr::null()),
            ] {
                assert_eq!(
                    msi_package_builder_add_file(
                        builder,
                        f,
                        c,
                        n,
                        100,
                        ptr::null(),
                        ptr::null(),
                        0,
                        1
                    ),
                    MSI_ERROR_NULL_POINTER
                );
            }
            assert_eq!(
                msi_package_builder_add_embedded_cabinet(builder, ptr::null(), ptr::null(), 0),
                MSI_ERROR_NULL_POINTER
            );
            assert_eq!(
                msi_package_builder_add_embedded_cabinet(builder, np, ptr::null(), 10),
                MSI_ERROR_NULL_POINTER
            );
            assert_eq!(
                msi_package_builder_add_embedded_cabinet(builder, np, ptr::null(), 0),
                MSI_SUCCESS
            );

            let arr: [*const c_char; 1] = [np];
            for (s, f, c) in [
                (ptr::null(), ptr::null(), ptr::null()),
                (arr.as_ptr(), ptr::null(), ptr::null()),
                (arr.as_ptr(), arr.as_ptr(), ptr::null()),
            ] {
                assert_eq!(
                    msi_package_builder_pack_files_from_disk(builder, s, f, c, 1, 0, ptr::null()),
                    MSI_ERROR_NULL_POINTER
                );
            }
            assert_eq!(
                msi_package_builder_pack_files_from_disk(
                    builder,
                    ptr::null(),
                    ptr::null(),
                    ptr::null(),
                    0,
                    0,
                    ptr::null()
                ),
                MSI_SUCCESS
            );
            assert_eq!(
                msi_package_builder_build(builder, ptr::null_mut()),
                MSI_ERROR_NULL_POINTER
            );
        }
    }

    /// Exercises null-pointer argument checks on a valid `builder` handle.
    fn assert_builder_valid_handle_null_arguments(
        builder: *mut MsiPackageBuilderHandle,
        name: &CStr,
    ) {
        // SAFETY: `builder` is a valid handle and null arguments are explicitly rejected by FFI boundary guards.
        unsafe {
            let np = name.as_ptr();
            assert_eq!(
                msi_package_builder_set_product_name(builder, ptr::null()),
                MSI_ERROR_NULL_POINTER
            );
            assert_eq!(
                msi_package_builder_set_manufacturer(builder, ptr::null()),
                MSI_ERROR_NULL_POINTER
            );
            assert_eq!(
                msi_package_builder_set_product_code(builder, ptr::null()),
                MSI_ERROR_NULL_POINTER
            );
            assert_eq!(
                msi_package_builder_set_upgrade_code(builder, ptr::null()),
                MSI_ERROR_NULL_POINTER
            );
            assert_eq!(
                msi_package_builder_add_property(builder, ptr::null(), np),
                MSI_ERROR_NULL_POINTER
            );
            assert_eq!(
                msi_package_builder_add_property(builder, np, ptr::null()),
                MSI_ERROR_NULL_POINTER
            );
            assert_eq!(
                msi_package_builder_add_directory(builder, ptr::null(), ptr::null(), np),
                MSI_ERROR_NULL_POINTER
            );
            assert_eq!(
                msi_package_builder_add_directory(builder, np, ptr::null(), ptr::null()),
                MSI_ERROR_NULL_POINTER
            );
            assert_eq!(
                msi_package_builder_add_component(
                    builder,
                    ptr::null(),
                    ptr::null(),
                    np,
                    0,
                    ptr::null(),
                    ptr::null()
                ),
                MSI_ERROR_NULL_POINTER
            );
            assert_eq!(
                msi_package_builder_add_component(
                    builder,
                    np,
                    ptr::null(),
                    ptr::null(),
                    0,
                    ptr::null(),
                    ptr::null()
                ),
                MSI_ERROR_NULL_POINTER
            );
            assert_eq!(
                msi_package_builder_add_feature(
                    builder,
                    ptr::null(),
                    ptr::null(),
                    ptr::null(),
                    ptr::null(),
                    0,
                    1,
                    ptr::null(),
                    0
                ),
                MSI_ERROR_NULL_POINTER
            );
            assert_eq!(
                msi_package_builder_add_feature_component(builder, ptr::null(), np),
                MSI_ERROR_NULL_POINTER
            );
            assert_eq!(
                msi_package_builder_add_feature_component(builder, np, ptr::null()),
                MSI_ERROR_NULL_POINTER
            );
            assert_builder_file_and_cabinet_null_arguments(builder, name);
        }
    }

    /// Exercises null `builder` handle rejection on table-row addition methods.
    fn assert_null_builder_table_row_checks() {
        // SAFETY: Null builder handle is rejected before any dereference.
        unsafe {
            assert_eq!(
                msi_package_builder_add_directory(
                    ptr::null_mut(),
                    ptr::null(),
                    ptr::null(),
                    ptr::null()
                ),
                MSI_ERROR_NULL_POINTER
            );
            assert_eq!(
                msi_package_builder_add_component(
                    ptr::null_mut(),
                    ptr::null(),
                    ptr::null(),
                    ptr::null(),
                    0,
                    ptr::null(),
                    ptr::null()
                ),
                MSI_ERROR_NULL_POINTER
            );
            assert_eq!(
                msi_package_builder_add_feature(
                    ptr::null_mut(),
                    ptr::null(),
                    ptr::null(),
                    ptr::null(),
                    ptr::null(),
                    0,
                    1,
                    ptr::null(),
                    0
                ),
                MSI_ERROR_NULL_POINTER
            );
            assert_eq!(
                msi_package_builder_add_feature_component(
                    ptr::null_mut(),
                    ptr::null(),
                    ptr::null()
                ),
                MSI_ERROR_NULL_POINTER
            );
            assert_eq!(
                msi_package_builder_add_file(
                    ptr::null_mut(),
                    ptr::null(),
                    ptr::null(),
                    ptr::null(),
                    0,
                    ptr::null(),
                    ptr::null(),
                    0,
                    1
                ),
                MSI_ERROR_NULL_POINTER
            );
            assert_eq!(
                msi_package_builder_add_media(
                    ptr::null_mut(),
                    1,
                    1,
                    ptr::null(),
                    ptr::null(),
                    ptr::null(),
                    ptr::null()
                ),
                MSI_ERROR_NULL_POINTER
            );
            assert_eq!(
                msi_package_builder_add_embedded_cabinet(
                    ptr::null_mut(),
                    ptr::null(),
                    ptr::null(),
                    0
                ),
                MSI_ERROR_NULL_POINTER
            );
            assert_eq!(
                msi_package_builder_pack_files_from_disk(
                    ptr::null_mut(),
                    ptr::null(),
                    ptr::null(),
                    ptr::null(),
                    1,
                    0,
                    ptr::null()
                ),
                MSI_ERROR_NULL_POINTER
            );
            assert_eq!(
                msi_package_builder_build(ptr::null_mut(), ptr::null_mut()),
                MSI_ERROR_NULL_POINTER
            );
        }
    }

    /// Tests null-pointer rejection across all `msi_package_builder_*` entry points.
    #[test]
    fn test_builder_null_checks() {
        // SAFETY: Testing null pointer validation across all package builder FFI entry points.
        unsafe {
            assert_eq!(
                msi_package_builder_create(
                    ptr::null(),
                    ptr::null(),
                    1,
                    0,
                    0,
                    ptr::null(),
                    ptr::null_mut()
                ),
                MSI_ERROR_NULL_POINTER
            );
            assert_eq!(
                msi_package_builder_set_product_name(ptr::null_mut(), ptr::null()),
                MSI_ERROR_NULL_POINTER
            );
            assert_eq!(
                msi_package_builder_set_manufacturer(ptr::null_mut(), ptr::null()),
                MSI_ERROR_NULL_POINTER
            );
            assert_eq!(
                msi_package_builder_set_version(ptr::null_mut(), 1, 0, 0),
                MSI_ERROR_NULL_POINTER
            );
            assert_eq!(
                msi_package_builder_set_product_code(ptr::null_mut(), ptr::null()),
                MSI_ERROR_NULL_POINTER
            );
            assert_eq!(
                msi_package_builder_set_upgrade_code(ptr::null_mut(), ptr::null()),
                MSI_ERROR_NULL_POINTER
            );
            assert_eq!(
                msi_package_builder_add_property(ptr::null_mut(), ptr::null(), ptr::null()),
                MSI_ERROR_NULL_POINTER
            );
            assert_null_builder_table_row_checks();

            let name = CString::new("App").unwrap_or_default();
            let mfr = CString::new("Acme").unwrap_or_default();
            let code = CString::new("{12345678-1234-1234-1234-1234567890AB}").unwrap_or_default();
            let mut builder: *mut MsiPackageBuilderHandle = ptr::null_mut();
            assert_eq!(
                msi_package_builder_create(
                    name.as_ptr(),
                    mfr.as_ptr(),
                    1,
                    0,
                    0,
                    code.as_ptr(),
                    &raw mut builder
                ),
                MSI_SUCCESS
            );
            assert_builder_valid_handle_null_arguments(builder, &name);
            msi_package_builder_destroy(builder);
        }
    }

    /// Adds feature, file, media, and embedded cabinet rows to `builder` and builds the package.
    fn populate_builder_features_and_build(
        builder: *mut MsiPackageBuilderHandle,
        dir_id: &CStr,
        comp_id: &CStr,
    ) {
        // SAFETY: `builder` is a valid handle and all `CStr` pointers remain live through build.
        unsafe {
            let parent_feat = CString::new("ParentFeat").unwrap_or_default();
            assert_eq!(
                msi_package_builder_add_feature(
                    builder,
                    parent_feat.as_ptr(),
                    ptr::null(),
                    ptr::null(),
                    ptr::null(),
                    0,
                    1,
                    ptr::null(),
                    0
                ),
                MSI_SUCCESS
            );

            let feat_id = CString::new("MainFeat").unwrap_or_default();
            let feat_title = CString::new("Main Feature").unwrap_or_default();
            assert_eq!(
                msi_package_builder_add_feature(
                    builder,
                    feat_id.as_ptr(),
                    parent_feat.as_ptr(),
                    feat_title.as_ptr(),
                    ptr::null(),
                    1,
                    1,
                    dir_id.as_ptr(),
                    0
                ),
                MSI_SUCCESS
            );
            assert_eq!(
                msi_package_builder_add_feature_component(
                    builder,
                    feat_id.as_ptr(),
                    comp_id.as_ptr()
                ),
                MSI_SUCCESS
            );

            let file_id = CString::new("AppFile").unwrap_or_default();
            let file_name = CString::new("app.exe").unwrap_or_default();
            assert_eq!(
                msi_package_builder_add_file(
                    builder,
                    file_id.as_ptr(),
                    comp_id.as_ptr(),
                    file_name.as_ptr(),
                    1024,
                    ptr::null(),
                    ptr::null(),
                    0,
                    1
                ),
                MSI_SUCCESS
            );

            let cab_name = CString::new("#cab1.cab").unwrap_or_default();
            assert_eq!(
                msi_package_builder_add_media(
                    builder,
                    1,
                    1,
                    ptr::null(),
                    cab_name.as_ptr(),
                    ptr::null(),
                    ptr::null()
                ),
                MSI_SUCCESS
            );

            let cab_bytes = [0u8; 16];
            assert_eq!(
                msi_package_builder_add_embedded_cabinet(
                    builder,
                    cab_name.as_ptr(),
                    cab_bytes.as_ptr(),
                    cab_bytes.len()
                ),
                MSI_SUCCESS
            );

            let mut pkg_handle: *mut MsiPackageHandle = ptr::null_mut();
            assert_eq!(
                msi_package_builder_build(builder, &raw mut pkg_handle),
                MSI_SUCCESS
            );
            assert!(!pkg_handle.is_null());
            msi_package_destroy(pkg_handle);
        }
    }

    /// Tests end-to-end `MsiPackageBuilderHandle` configuration and `msi_package_builder_build`.
    #[test]
    fn test_builder_lifecycle_and_build() {
        let name = CString::new("App").unwrap_or_default();
        let mfr = CString::new("Acme").unwrap_or_default();
        let code = CString::new("{12345678-1234-1234-1234-1234567890AB}").unwrap_or_default();
        let upg = CString::new("{87654321-4321-4321-4321-BA0987654321}").unwrap_or_default();

        let mut builder: *mut MsiPackageBuilderHandle = ptr::null_mut();
        // SAFETY: Pointer validity, alignment, and buffer bounds are verified by the caller/checks below.
        unsafe {
            assert_eq!(
                msi_package_builder_create(
                    name.as_ptr(),
                    mfr.as_ptr(),
                    1,
                    2,
                    3,
                    code.as_ptr(),
                    &raw mut builder
                ),
                MSI_SUCCESS
            );
            assert!(!builder.is_null());

            let new_name = CString::new("App 2").unwrap_or_default();
            assert_eq!(
                msi_package_builder_set_product_name(builder, new_name.as_ptr()),
                MSI_SUCCESS
            );
            assert_eq!(
                msi_package_builder_set_manufacturer(builder, mfr.as_ptr()),
                MSI_SUCCESS
            );
            assert_eq!(
                msi_package_builder_set_version(builder, 2, 0, 0),
                MSI_SUCCESS
            );
            assert_eq!(
                msi_package_builder_set_product_code(builder, code.as_ptr()),
                MSI_SUCCESS
            );
            assert_eq!(
                msi_package_builder_set_upgrade_code(builder, upg.as_ptr()),
                MSI_SUCCESS
            );

            let p_key = CString::new("CustomProp").unwrap_or_default();
            let p_val = CString::new("Value").unwrap_or_default();
            assert_eq!(
                msi_package_builder_add_property(builder, p_key.as_ptr(), p_val.as_ptr()),
                MSI_SUCCESS
            );

            let dir_id = CString::new("TARGETDIR").unwrap_or_default();
            let def_dir = CString::new("SourceDir").unwrap_or_default();
            assert_eq!(
                msi_package_builder_add_directory(
                    builder,
                    dir_id.as_ptr(),
                    ptr::null(),
                    def_dir.as_ptr()
                ),
                MSI_SUCCESS
            );

            let comp_id = CString::new("MainComp").unwrap_or_default();
            assert_eq!(
                msi_package_builder_add_component(
                    builder,
                    comp_id.as_ptr(),
                    ptr::null(),
                    dir_id.as_ptr(),
                    0,
                    ptr::null(),
                    ptr::null()
                ),
                MSI_SUCCESS
            );

            populate_builder_features_and_build(builder, &dir_id, &comp_id);
            msi_package_builder_destroy(builder);
        }
    }

    /// Exercises feature and file identifier validation errors on `builder`.
    fn assert_builder_feature_and_file_validation_errors(
        builder: *mut MsiPackageBuilderHandle,
        empty: &CStr,
        valid_id: &CStr,
    ) {
        // SAFETY: `builder` is valid and invalid empty identifiers return `MSI_ERROR_VALIDATION`.
        unsafe {
            let ep = empty.as_ptr();
            let vp = valid_id.as_ptr();
            for (f, p, d) in [
                (ep, ptr::null(), ptr::null()),
                (vp, ep, ptr::null()),
                (vp, ptr::null(), ep),
            ] {
                assert_eq!(
                    msi_package_builder_add_feature(
                        builder,
                        f,
                        p,
                        ptr::null(),
                        ptr::null(),
                        0,
                        1,
                        d,
                        0
                    ),
                    MSI_ERROR_VALIDATION
                );
            }
            assert_eq!(
                msi_package_builder_add_feature_component(builder, ep, vp),
                MSI_ERROR_VALIDATION
            );
            assert_eq!(
                msi_package_builder_add_feature_component(builder, vp, ep),
                MSI_ERROR_VALIDATION
            );
            assert_eq!(
                msi_package_builder_add_file(
                    builder,
                    ep,
                    vp,
                    vp,
                    10,
                    ptr::null(),
                    ptr::null(),
                    0,
                    1
                ),
                MSI_ERROR_VALIDATION
            );
            assert_eq!(
                msi_package_builder_add_file(
                    builder,
                    vp,
                    ep,
                    vp,
                    10,
                    ptr::null(),
                    ptr::null(),
                    0,
                    1
                ),
                MSI_ERROR_VALIDATION
            );
        }
    }

    /// Tests identifier and GUID validation errors across `msi_package_builder_*` methods.
    #[test]
    fn test_builder_validation_errors() {
        let name = CString::new("ValidApp").unwrap_or_default();
        let mfr = CString::new("ValidMfr").unwrap_or_default();
        let code = CString::new("{12345678-1234-1234-1234-1234567890AB}").unwrap_or_default();
        let empty = CString::new("").unwrap_or_default();
        let valid_id = CString::new("ValidId").unwrap_or_default();

        let mut builder: *mut MsiPackageBuilderHandle = ptr::null_mut();
        // SAFETY: Builder operations with invalid identifier inputs to test validation error mapping.
        unsafe {
            assert_eq!(
                msi_package_builder_create(
                    name.as_ptr(),
                    mfr.as_ptr(),
                    1,
                    0,
                    0,
                    code.as_ptr(),
                    &raw mut builder
                ),
                MSI_SUCCESS
            );
            let ep = empty.as_ptr();
            let vp = valid_id.as_ptr();

            assert_eq!(
                msi_package_builder_add_directory(builder, ep, ptr::null(), vp),
                MSI_ERROR_VALIDATION
            );
            assert_eq!(
                msi_package_builder_add_directory(builder, vp, ep, vp),
                MSI_ERROR_VALIDATION
            );
            for (c, g, d) in [(ep, ptr::null(), vp), (vp, ep, vp), (vp, ptr::null(), ep)] {
                assert_eq!(
                    msi_package_builder_add_component(
                        builder,
                        c,
                        g,
                        d,
                        0,
                        ptr::null(),
                        ptr::null()
                    ),
                    MSI_ERROR_VALIDATION
                );
            }
            assert_builder_feature_and_file_validation_errors(builder, &empty, &valid_id);
            msi_package_builder_destroy(builder);

            let mut empty_builder: *mut MsiPackageBuilderHandle = ptr::null_mut();
            assert_eq!(
                msi_package_builder_create(
                    ep,
                    mfr.as_ptr(),
                    1,
                    0,
                    0,
                    code.as_ptr(),
                    &raw mut empty_builder
                ),
                MSI_SUCCESS
            );
            let mut fail_pkg: *mut MsiPackageHandle = ptr::null_mut();
            assert_eq!(
                msi_package_builder_build(empty_builder, &raw mut fail_pkg),
                MSI_ERROR_VALIDATION
            );
            msi_package_builder_destroy(empty_builder);
        }
    }

    /// Exercises duplicate-ID and invalid-UTF-8 array rejection in `msi_package_builder_pack_files_from_disk`.
    fn assert_pack_files_dup_and_utf8_errors(
        builder: *mut MsiPackageBuilderHandle,
        sources: &[*const c_char; 2],
        file_id_ptrs: &[*const c_char; 2],
        comp_id_ptrs: &[*const c_char; 2],
    ) {
        // SAFETY: Valid `builder` and NUL-terminated array slices passed to `msi_package_builder_pack_files_from_disk`.
        unsafe {
            let dup_sources = [sources[0], sources[0]];
            let dup_fids = [file_id_ptrs[0], file_id_ptrs[0]];
            let dup_comps = [comp_id_ptrs[0], comp_id_ptrs[0]];
            assert_ne!(
                msi_package_builder_pack_files_from_disk(
                    builder,
                    dup_sources.as_ptr(),
                    dup_fids.as_ptr(),
                    dup_comps.as_ptr(),
                    2,
                    1,
                    ptr::null()
                ),
                MSI_SUCCESS
            );

            let invalid_utf8 = [0xFF_u8, 0xFE, 0xFD, 0x00];
            let inv_ptr = invalid_utf8.as_ptr().cast::<c_char>();
            let inv_arr = [inv_ptr];
            for (s, f, c, cab) in [
                (
                    inv_arr.as_ptr(),
                    file_id_ptrs.as_ptr(),
                    comp_id_ptrs.as_ptr(),
                    ptr::null(),
                ),
                (
                    sources.as_ptr(),
                    inv_arr.as_ptr(),
                    comp_id_ptrs.as_ptr(),
                    ptr::null(),
                ),
                (
                    sources.as_ptr(),
                    file_id_ptrs.as_ptr(),
                    inv_arr.as_ptr(),
                    ptr::null(),
                ),
                (
                    sources.as_ptr(),
                    file_id_ptrs.as_ptr(),
                    comp_id_ptrs.as_ptr(),
                    inv_ptr,
                ),
            ] {
                assert_eq!(
                    msi_package_builder_pack_files_from_disk(builder, s, f, c, 1, 1, cab),
                    MSI_ERROR_INVALID_ARGUMENT
                );
            }
        }
    }

    /// Tests `msi_package_builder_pack_files_from_disk` across codecs, overflow, I/O, validation, and UTF-8 errors.
    #[test]
    fn test_pack_files_from_disk() {
        let temp_dir = std::env::temp_dir().join("msi_ffi_pack_test");
        assert!(fs::create_dir_all(&temp_dir).is_ok());
        let f1_path = temp_dir.join("test1.txt");
        let f2_path = temp_dir.join("test2.txt");
        assert!(fs::write(&f1_path, b"hello from file 1").is_ok());
        assert!(fs::write(&f2_path, b"hello from file 2").is_ok());

        let s1 = CString::new(f1_path.to_str().unwrap_or("")).unwrap_or_default();
        let s2 = CString::new(f2_path.to_str().unwrap_or("")).unwrap_or_default();
        let bad_src = CString::new("/nonexistent_dir_test/nofile.bin").unwrap_or_default();
        let sources = [s1.as_ptr(), s2.as_ptr()];
        let file_id_ptrs = [c"File1".as_ptr(), c"File2".as_ptr()];
        let comp_id_ptrs = [c"Comp1".as_ptr(), c"Comp2".as_ptr()];
        let bad_sources = [bad_src.as_ptr()];
        let empty_arr = [c"".as_ptr()];

        let mut builder: *mut MsiPackageBuilderHandle = ptr::null_mut();
        // SAFETY: Pointer validity, alignment, and buffer bounds are verified by the caller/checks below.
        unsafe {
            assert_eq!(
                msi_package_builder_create(
                    c"App".as_ptr(),
                    c"Acme".as_ptr(),
                    1,
                    0,
                    0,
                    c"{12345678-1234-1234-1234-1234567890AB}".as_ptr(),
                    &raw mut builder
                ),
                MSI_SUCCESS
            );
            let sp = sources.as_ptr();
            let fp = file_id_ptrs.as_ptr();
            let cp = comp_id_ptrs.as_ptr();
            for (s, f, c, cnt, ct, expected) in [
                (sp, fp, cp, 2, 0, MSI_SUCCESS),
                (sp, fp, cp, 2, 2, MSI_SUCCESS),
                (sp, fp, cp, 2, 3, MSI_SUCCESS),
                (sp, fp, cp, 40_000, 1, MSI_ERROR_INVALID_ARGUMENT),
                (bad_sources.as_ptr(), fp, cp, 1, 1, MSI_ERROR_IO),
                (sp, empty_arr.as_ptr(), cp, 1, 1, MSI_ERROR_VALIDATION),
                (sp, fp, empty_arr.as_ptr(), 1, 1, MSI_ERROR_VALIDATION),
            ] {
                assert_eq!(
                    msi_package_builder_pack_files_from_disk(
                        builder,
                        s,
                        f,
                        c,
                        cnt,
                        ct,
                        ptr::null()
                    ),
                    expected
                );
            }
            assert_pack_files_dup_and_utf8_errors(builder, &sources, &file_id_ptrs, &comp_id_ptrs);
            msi_package_builder_destroy(builder);
        }
        assert!(fs::remove_dir_all(temp_dir).is_ok());
    }

    /// Exercises invalid UTF-8 strings on file, media, architecture, and installer-version builder methods.
    fn assert_builder_file_media_and_arch_utf8(
        out_builder: *mut MsiPackageBuilderHandle,
        valid_name: &CStr,
        inv: *const c_char,
    ) {
        // SAFETY: Valid `out_builder` handle and NUL-terminated buffers passed to builder FFI methods.
        unsafe {
            let vp = valid_name.as_ptr();
            assert_eq!(
                msi_package_builder_add_file(out_builder, vp, vp, vp, 100, inv, ptr::null(), 0, 1),
                MSI_ERROR_INVALID_ARGUMENT
            );
            assert_eq!(
                msi_package_builder_add_file(out_builder, vp, vp, vp, 100, ptr::null(), inv, 0, 1),
                MSI_ERROR_INVALID_ARGUMENT
            );

            for (dp, cab, vlbl, src) in [
                (inv, ptr::null(), ptr::null(), ptr::null()),
                (ptr::null(), inv, ptr::null(), ptr::null()),
                (ptr::null(), ptr::null(), inv, ptr::null()),
                (ptr::null(), ptr::null(), ptr::null(), inv),
            ] {
                assert_eq!(
                    msi_package_builder_add_media(out_builder, 1, 10, dp, cab, vlbl, src),
                    MSI_ERROR_INVALID_ARGUMENT
                );
            }

            assert_eq!(
                msi_package_builder_set_architecture(ptr::null_mut(), vp),
                MSI_ERROR_NULL_POINTER
            );
            assert_eq!(
                msi_package_builder_set_architecture(out_builder, ptr::null()),
                MSI_ERROR_NULL_POINTER
            );
            assert_eq!(
                msi_package_builder_set_architecture(out_builder, vp),
                MSI_ERROR_INVALID_ARGUMENT
            );
            let arm64_c = CString::new("arm64").unwrap_or_default();
            assert_eq!(
                msi_package_builder_set_architecture(out_builder, arm64_c.as_ptr()),
                MSI_SUCCESS
            );
            assert_eq!(
                msi_package_builder_set_installer_version(ptr::null_mut(), 500),
                MSI_ERROR_NULL_POINTER
            );
            assert_eq!(
                msi_package_builder_set_installer_version(out_builder, 50),
                MSI_ERROR_INVALID_ARGUMENT
            );
            assert_eq!(
                msi_package_builder_set_installer_version(out_builder, 500),
                MSI_SUCCESS
            );
        }
    }

    /// Tests that invalid UTF-8 strings return [`MSI_ERROR_INVALID_ARGUMENT`] across builder methods.
    #[test]
    fn test_builder_invalid_utf8_arguments() {
        let invalid_utf8 = [0xFF_u8, 0xFE, 0xFD, 0x00];
        let inv = invalid_utf8.as_ptr().cast::<c_char>();
        let valid_name = CString::new("ValidName").unwrap_or_default();
        let valid_code = CString::new("{12345678-1234-1234-1234-1234567890AB}").unwrap_or_default();

        // SAFETY: Pointer validity, alignment, and buffer bounds are verified by the caller/checks below.
        unsafe {
            let vp = valid_name.as_ptr();
            let cp = valid_code.as_ptr();
            let mut out_builder: *mut MsiPackageBuilderHandle = ptr::null_mut();
            for (n, m, c) in [(inv, vp, cp), (vp, inv, cp), (vp, vp, inv)] {
                assert_eq!(
                    msi_package_builder_create(n, m, 1, 0, 0, c, &raw mut out_builder),
                    MSI_ERROR_INVALID_ARGUMENT
                );
            }
            assert_eq!(
                msi_package_builder_create(vp, vp, 1, 0, 0, cp, &raw mut out_builder),
                MSI_SUCCESS
            );

            assert_eq!(
                msi_package_builder_add_directory(out_builder, vp, inv, vp),
                MSI_ERROR_INVALID_ARGUMENT
            );
            for (g, cond, kp) in [
                (inv, ptr::null(), ptr::null()),
                (ptr::null(), inv, ptr::null()),
                (ptr::null(), ptr::null(), inv),
            ] {
                assert_eq!(
                    msi_package_builder_add_component(out_builder, vp, g, vp, 0, cond, kp),
                    MSI_ERROR_INVALID_ARGUMENT
                );
            }
            for (p, t, d, dir) in [
                (inv, ptr::null(), ptr::null(), ptr::null()),
                (ptr::null(), inv, ptr::null(), ptr::null()),
                (ptr::null(), ptr::null(), inv, ptr::null()),
                (ptr::null(), ptr::null(), ptr::null(), inv),
            ] {
                assert_eq!(
                    msi_package_builder_add_feature(out_builder, vp, p, t, d, 0, 1, dir, 0),
                    MSI_ERROR_INVALID_ARGUMENT
                );
            }

            assert_builder_file_media_and_arch_utf8(out_builder, &valid_name, inv);
            msi_package_builder_destroy(out_builder);
        }
    }
}
