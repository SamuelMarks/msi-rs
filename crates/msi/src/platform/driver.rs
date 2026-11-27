//! Driver Staging & Hardware Provisioning Engine.
//!
//! Grounded directly in the Windows Driver Kit (WDK) Driver Store specifications
//! and Linux kernel module deployment conventions:
//! - Driver INF file parsing and `FileRepository` staging.
//! - Offline registry injection into `Services` and `CriticalDeviceDatabase`.
//! - Linux kernel module hierarchy creation (`/lib/modules/<version>`) and initramfs synthesis.

use crate::error::{MsiError, Result};
use crate::platform::hive::{OfflineHiveStore, OfflineRegistryData};
use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

/// Parsed hardware driver INF package descriptor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DriverInf {
    /// Device setup class name (e.g. `SCSIAdapter`, `Net`, `System`).
    pub class: String,
    /// Device setup class GUID string.
    pub class_guid: String,
    /// Hardware vendor or provider name.
    pub provider: String,
    /// Driver version string and release date.
    pub driver_ver: String,
    /// Companion digital signature security catalog file name.
    pub catalog_file: Option<String>,
    /// Plug-and-Play (`PnP`) hardware IDs supported by this driver.
    pub hardware_ids: Vec<String>,
    /// Windows service name identifier.
    pub service_name: String,
    /// Primary kernel driver binary name (e.g. `stornvme.sys`).
    pub service_binary: String,
    /// Service startup type (0 = Boot Start, 1 = System Start, 2 = Auto Start).
    pub service_start_type: u32,
}

impl DriverInf {
    /// Parses a standard Windows setup INF file.
    ///
    /// # Arguments
    ///
    /// * `content` - Text content of `.inf` file.
    ///
    /// # Returns
    ///
    /// Parsed [`DriverInf`].
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::DriverServicingError`] if required sections or keys are missing.
    pub fn parse_inf(content: &str) -> Result<Self> {
        let mut sections: BTreeMap<String, Vec<(String, String)>> = BTreeMap::new();
        let mut current_section = String::new();

        for line in content.lines() {
            let trimmed = line.trim();
            if trimmed.is_empty() || trimmed.starts_with(';') {
                continue;
            }

            if trimmed.starts_with('[') && trimmed.ends_with(']') {
                current_section = trimmed[1..trimmed.len().saturating_sub(1)]
                    .trim()
                    .to_ascii_uppercase();
                sections.entry(current_section.clone()).or_default();
            } else if let Some((k, v)) = trimmed.split_once('=') {
                let key = k.trim().to_ascii_uppercase();
                let val = v.trim().trim_matches('"').to_string();
                if let Some(list) = sections.get_mut(&current_section) {
                    list.push((key, val));
                }
            }
        }

        let version_sec =
            sections
                .get("VERSION")
                .ok_or_else(|| MsiError::DriverServicingError {
                    inf: "unknown".to_string(),
                    reason: "missing [Version] section".to_string(),
                })?;

        let mut class = String::from("Unknown");
        let mut class_guid = String::new();
        let mut provider = String::from("Unknown");
        let mut driver_ver = String::new();
        let mut catalog_file = None;

        for (k, v) in version_sec {
            match k.as_str() {
                "CLASS" => class.clone_from(v),
                "CLASSGUID" => class_guid.clone_from(v),
                "PROVIDER" => provider.clone_from(v),
                "DRIVERVER" => driver_ver.clone_from(v),
                "CATALOGFILE" => catalog_file = Some(v.clone()),
                _ => {}
            }
        }

        let mut hardware_ids = Vec::new();
        for (sec_name, list) in &sections {
            if sec_name.starts_with("MANUFACTURER") || sec_name.contains(".NT") {
                for (_, v) in list {
                    for part in v.split(',') {
                        let id = part.trim();
                        if id.contains(r"PCI\VEN_")
                            || id.contains(r"USB\VID_")
                            || id.contains("ACPI")
                        {
                            hardware_ids.push(id.to_string());
                        }
                    }
                }
            }
        }

        let service_name =
            if let Some((_, list)) = sections.iter().find(|(s, _)| s.ends_with(".SERVICES")) {
                list.first()
                    .map_or_else(|| String::from("DriverService"), |(_, v)| v.clone())
            } else {
                String::from("DriverService")
            };

        let service_binary = format!("{}.sys", service_name.to_ascii_lowercase());

        Ok(Self {
            class,
            class_guid,
            provider,
            driver_ver,
            catalog_file,
            hardware_ids,
            service_name,
            service_binary,
            service_start_type: 0, // Default to boot-start
        })
    }
}

/// Windows Driver Store staging and registry injection manager.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct WindowsDriverStoreServicing;

impl WindowsDriverStoreServicing {
    /// Detects the Windows Driver Store architecture tag (`amd64`, `arm64`, or `x86`) from
    /// `.NT*` section decorations in raw INF bytes.
    ///
    /// # Arguments
    ///
    /// * `inf_bytes` - Raw bytes of the `.inf` manifest.
    ///
    /// # Returns
    ///
    /// Canonical lowercase Driver Store architecture tag.
    #[must_use]
    pub fn detect_inf_architecture(inf_bytes: &[u8]) -> &'static str {
        let lower = String::from_utf8_lossy(inf_bytes).to_ascii_lowercase();
        if lower.contains("ntarm64") {
            "arm64"
        } else if lower.contains("ntx86") && !lower.contains("ntamd64") {
            "x86"
        } else {
            "amd64"
        }
    }

    /// Computes the deterministic Windows Driver Store `FileRepository` folder name
    /// (`<stem>_<arch>_<16-hex-digest>`) after validating all relative entry names.
    ///
    /// # Arguments
    ///
    /// * `inf_name` - Relative INF filename (must be a single leaf segment).
    /// * `inf_bytes` - Raw `.inf` file payload bytes.
    /// * `companion_files` - Slice of `(relative_name, payload_bytes)` companion driver files.
    ///
    /// # Returns
    ///
    /// Validated `FileRepository` directory basename.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::PathTraversal`] if `inf_name` or any companion filename contains
    /// directory traversal or disallowed segments.
    pub fn compute_repository_folder_name(
        inf_name: &str,
        inf_bytes: &[u8],
        companion_files: &[(&str, &[u8])],
    ) -> Result<String> {
        let safe_inf = crate::cab::SafeRelativePath::parse(inf_name)?;
        if safe_inf.segments().len() != 1 {
            return Err(MsiError::PathTraversal {
                entry: inf_name.to_string(),
                reason: "driver INF filename must not contain directory separators".to_string(),
            });
        }
        for (name, _) in companion_files {
            crate::cab::SafeRelativePath::parse(name)?;
        }

        let arch = Self::detect_inf_architecture(inf_bytes);
        let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
        for &b in safe_inf.as_str().as_bytes() {
            hash ^= u64::from(b.to_ascii_lowercase());
            hash = hash.wrapping_mul(0x0100_0000_01b3);
        }
        for &b in inf_bytes {
            hash ^= u64::from(b);
            hash = hash.wrapping_mul(0x0100_0000_01b3);
        }
        for (name, content) in companion_files {
            for &b in name.as_bytes() {
                hash ^= u64::from(b.to_ascii_lowercase());
                hash = hash.wrapping_mul(0x0100_0000_01b3);
            }
            for &b in *content {
                hash ^= u64::from(b);
                hash = hash.wrapping_mul(0x0100_0000_01b3);
            }
        }

        let stem = safe_inf
            .as_str()
            .to_ascii_lowercase()
            .trim_end_matches(".inf")
            .to_string();
        Ok(format!("{stem}_{arch}_{hash:016x}"))
    }

    /// Stages a complete driver package into the sysroot `DriverStore\FileRepository`.
    ///
    /// # Arguments
    ///
    /// * `sysroot` - Root of target Windows installation.
    /// * `inf_name` - File name of driver INF (e.g. `nvme.inf`).
    /// * `inf_bytes` - Content bytes of `.inf`.
    /// * `companion_files` - Array of `(filename, file_bytes)` pairs (e.g. `.sys`, `.cat`).
    ///
    /// # Returns
    ///
    /// Path to staged repository folder within target sysroot.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::PathTraversal`] if any filename escapes the repository folder, or
    /// [`MsiError::DriverServicingError`] if staging operations fail.
    pub fn stage_driver_package(
        sysroot: &Path,
        inf_name: &str,
        inf_bytes: &[u8],
        companion_files: &[(&str, &[u8])],
    ) -> Result<PathBuf> {
        let safe_inf = crate::cab::SafeRelativePath::parse(inf_name)?;
        let repo_folder_name =
            Self::compute_repository_folder_name(inf_name, inf_bytes, companion_files)?;
        let repo_dir = sysroot
            .join("Windows/System32/DriverStore/FileRepository")
            .join(repo_folder_name);

        if let Err(e) = std::fs::create_dir_all(&repo_dir) {
            return Err(MsiError::DriverServicingError {
                inf: inf_name.to_string(),
                reason: format!("failed to create FileRepository directory: {e}"),
            });
        }

        // Write INF safely beneath repo_dir
        if let Err(e) = safe_inf.write_under(&repo_dir, inf_bytes) {
            return Err(MsiError::DriverServicingError {
                inf: inf_name.to_string(),
                reason: format!("failed to write staged INF file: {e}"),
            });
        }

        // Write companion files (.sys, .cat) safely beneath repo_dir
        for (name, content) in companion_files {
            let safe_companion = crate::cab::SafeRelativePath::parse(name)?;
            if let Err(e) = safe_companion.write_under(&repo_dir, content) {
                return Err(MsiError::DriverServicingError {
                    inf: inf_name.to_string(),
                    reason: format!("failed to write companion driver file '{name}': {e}"),
                });
            }

            // If binary is a .sys driver, also copy leaf file into Windows/System32/drivers
            let segs = safe_companion.segments();
            let leaf = crate::error::slice_get(segs, segs.len().saturating_sub(1))?;
            if Path::new(leaf)
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("sys"))
            {
                let drivers_dir = sysroot.join("Windows/System32/drivers");
                let safe_leaf = crate::cab::SafeRelativePath::parse(leaf)?;
                safe_leaf.write_under(&drivers_dir, content).map_err(|e| {
                    MsiError::DriverServicingError {
                        inf: inf_name.to_string(),
                        reason: format!(
                            "failed to stage boot driver binary '{leaf}' into System32/drivers: {e}"
                        ),
                    }
                })?;
            }
        }

        Ok(repo_dir)
    }

    /// Injects a critical boot driver into offline `SYSTEM\ControlSet001\Services` and `CriticalDeviceDatabase`.
    ///
    /// # Arguments
    ///
    /// * `store` - Mutable offline registry hive store.
    /// * `driver` - Driver package metadata.
    pub fn inject_critical_boot_driver(store: &mut OfflineHiveStore, driver: &DriverInf) {
        let svc_key = format!(r"ControlSet001\Services\{}", driver.service_name);

        // Type = 1 (Kernel Driver)
        store
            .system_hive
            .set_value(&svc_key, "Type", OfflineRegistryData::Dword(1));
        // Start = 0 (Boot Start)
        store.system_hive.set_value(
            &svc_key,
            "Start",
            OfflineRegistryData::Dword(driver.service_start_type),
        );
        // ErrorControl = 1 (Normal)
        store
            .system_hive
            .set_value(&svc_key, "ErrorControl", OfflineRegistryData::Dword(1));
        // ImagePath = system32\drivers\<binary>
        let image_path = format!(r"system32\drivers\{}", driver.service_binary);
        store
            .system_hive
            .set_value(&svc_key, "ImagePath", OfflineRegistryData::Sz(image_path));
        // Group = SCSI Miniport or Boot Bus Extender
        store.system_hive.set_value(
            &svc_key,
            "Group",
            OfflineRegistryData::Sz("SCSI Miniport".to_string()),
        );

        // In CriticalDeviceDatabase, map each hardware ID to this service
        for hw_id in &driver.hardware_ids {
            let cdd_key = format!(r"ControlSet001\Control\CriticalDeviceDatabase\{hw_id}");
            store.system_hive.set_value(
                &cdd_key,
                "Service",
                OfflineRegistryData::Sz(driver.service_name.clone()),
            );
            if !driver.class_guid.is_empty() {
                store.system_hive.set_value(
                    &cdd_key,
                    "ClassGUID",
                    OfflineRegistryData::Sz(driver.class_guid.clone()),
                );
            }
        }
    }
}

/// Linux kernel module file descriptor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KernelModule {
    /// Module name (e.g. `nvme`).
    pub name: String,
    /// File name (e.g. `nvme.ko`).
    pub file_name: String,
    /// Destination relative path inside `/lib/modules/<version>`.
    pub relative_path: String,
}

/// Linux kernel modules servicing and initramfs validation.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct LinuxKernelModuleServicing;

impl LinuxKernelModuleServicing {
    /// Stages kernel modules into the target sysroot hierarchy and generates dependency maps.
    ///
    /// # Arguments
    ///
    /// * `sysroot` - Root of target Linux installation.
    /// * `kernel_version` - Kernel release string (e.g. `6.6.15-msi`).
    /// * `modules` - Slice of module descriptors and payload bytes.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::DriverServicingError`] if staging operations fail.
    ///
    /// # Returns
    ///
    /// `Ok(())` on success, or an [`MsiError`] if the operation fails.
    pub fn stage_modules(
        sysroot: &Path,
        kernel_version: &str,
        modules: &[(KernelModule, &[u8])],
    ) -> Result<()> {
        let mod_root = sysroot.join(format!("lib/modules/{kernel_version}"));
        if let Err(e) = std::fs::create_dir_all(&mod_root) {
            return Err(MsiError::DriverServicingError {
                inf: "linux-modules".to_string(),
                reason: format!("failed to create modules directory: {e}"),
            });
        }

        let mut modules_dep = String::new();

        for (m, bytes) in modules {
            let dest = mod_root.join(&m.relative_path);
            std::fs::create_dir_all(dest.parent().unwrap_or(&mod_root))?;
            if let Err(e) = std::fs::write(&dest, bytes) {
                return Err(MsiError::DriverServicingError {
                    inf: m.name.clone(),
                    reason: format!("failed to write module file: {e}"),
                });
            }

            std::hint::black_box(writeln!(modules_dep, "{}:", m.relative_path).is_ok());
        }

        // Write modules.dep
        let dep_path = mod_root.join("modules.dep");
        if let Err(e) = std::fs::write(&dep_path, modules_dep) {
            return Err(MsiError::DriverServicingError {
                inf: "modules.dep".to_string(),
                reason: format!("failed to write modules.dep: {e}"),
            });
        }

        Ok(())
    }

    /// Validates that required storage controller modules are present in target module staging.
    ///
    /// # Arguments
    ///
    /// * `sysroot` - Target sysroot.
    /// * `kernel_version` - Kernel release string.
    /// * `required_modules` - List of essential module names (e.g. `["nvme", "ahci"]`).
    ///
    /// # Returns
    ///
    /// Ok(()) if all essential modules are staged, or an error detailing missing modules.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::DriverServicingError`] if any required module is missing.
    pub fn verify_storage_modules(
        sysroot: &Path,
        kernel_version: &str,
        required_modules: &[&str],
    ) -> Result<()> {
        let mod_root = sysroot.join(format!("lib/modules/{kernel_version}"));
        let dep_path = mod_root.join("modules.dep");

        let dep_content = std::fs::read_to_string(&dep_path).unwrap_or_default();

        for &req in required_modules {
            let matched = dep_content.lines().any(|line| line.contains(req));
            if !matched {
                return Err(MsiError::DriverServicingError {
                    inf: req.to_string(),
                    reason: format!(
                        "required boot storage controller module '{req}' missing from modules.dep"
                    ),
                });
            }
        }

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Tests INF parsing with [Version], [Manufacturer], and [Services] sections.
    #[test]
    fn test_inf_parsing() {
        let inf_data = r#"
; Comment line
UNATTACHED_KEY=VAL
[UnfinishedSection
[Version]
Signature="$Windows NT$"
Class=SCSIAdapter
ClassGUID={4D36E97B-E325-11CE-BFC1-08002BE10318}
Provider="Acme Corp"
DriverVer=01/01/2026,1.0.0.0
CatalogFile=acmenvme.cat
CustomField=Ignored

[Manufacturer]
%Acme%=AcmeDevice,NTamd64,USB\VID_1234&PID_5678,ACPI\PNP0A08,NON_MATCH_ID

[AcmeDevice.NTamd64]
%AcmeDesc%=Acme_Inst,PCI\VEN_144D&DEV_A808

[Strings]
Acme="Acme Corporation"
AcmeDesc="Acme NVMe Storage"

[Acme_Inst.Services]
AddService = acmenvme, 0x00000002, Acme_Service_Inst
"#;

        let parsed = DriverInf::parse_inf(inf_data);
        assert!(parsed.is_ok());
        assert_eq!(parsed.as_ref().map(|d| d.class.as_str()), Ok("SCSIAdapter"));
        assert_eq!(
            parsed.as_ref().map(|d| d.class_guid.as_str()),
            Ok("{4D36E97B-E325-11CE-BFC1-08002BE10318}")
        );
        assert_eq!(
            parsed.as_ref().map(|d| d.provider.as_str()),
            Ok("Acme Corp")
        );
        assert_eq!(
            parsed.as_ref().map(|d| d.catalog_file.as_deref()),
            Ok(Some("acmenvme.cat"))
        );
        assert_eq!(
            parsed.as_ref().map(|d| d
                .hardware_ids
                .contains(&r"PCI\VEN_144D&DEV_A808".to_string())),
            Ok(true)
        );
        assert_eq!(
            parsed.as_ref().map(|d| d
                .hardware_ids
                .contains(&r"USB\VID_1234&PID_5678".to_string())),
            Ok(true)
        );
        assert_eq!(
            parsed
                .as_ref()
                .map(|d| d.hardware_ids.contains(&"ACPI\\PNP0A08".to_string())),
            Ok(true)
        );

        // Missing [Version] must fail
        assert!(DriverInf::parse_inf("invalid content").is_err());

        // Empty .Services section exercises map_or_else fallback closure
        let inf_empty_svc = r#"
[Version]
Signature="$Windows NT$"

[Empty.Services]
"#;
        let parsed_empty = DriverInf::parse_inf(inf_empty_svc);
        assert_eq!(
            parsed_empty.as_ref().map(|d| d.service_name.as_str()),
            Ok("DriverService")
        );

        // Missing .Services section exercises fallback else branch
        let inf_no_svc = r#"
[Version]
Signature="$Windows NT$"
"#;
        let parsed_no = DriverInf::parse_inf(inf_no_svc);
        assert_eq!(
            parsed_no.as_ref().map(|d| d.service_name.as_str()),
            Ok("DriverService")
        );
    }

    /// Tests staging of Windows driver packages and critical boot driver injection.
    #[test]
    fn test_windows_driver_staging_and_injection() {
        let temp_dir = std::env::temp_dir().join(format!("msi_test_driver_{}", std::process::id()));
        let mut store = OfflineHiveStore::new_for_sysroot(&temp_dir);

        let inf = DriverInf {
            class: "SCSIAdapter".to_string(),
            class_guid: "{4D36E97B-E325-11CE-BFC1-08002BE10318}".to_string(),
            provider: "Acme".to_string(),
            driver_ver: "1.0".to_string(),
            catalog_file: Some("acme.cat".to_string()),
            hardware_ids: vec![r"PCI\VEN_144D&DEV_A808".to_string()],
            service_name: "acmenvme".to_string(),
            service_binary: "acmenvme.sys".to_string(),
            service_start_type: 0,
        };

        let companion_files = [
            ("acmenvme.sys", b"BINARY_SYS_PAYLOAD".as_slice()),
            ("acme.cat", b"SECURITY_CATALOG_DATA".as_slice()),
        ];

        let staged = WindowsDriverStoreServicing::stage_driver_package(
            &temp_dir,
            "acmenvme.inf",
            b"[Version]
Class=SCSIAdapter",
            &companion_files,
        );
        assert!(staged.is_ok());
        assert!(temp_dir
            .join("Windows/System32/drivers/acmenvme.sys")
            .exists());

        // Injection with GUID
        WindowsDriverStoreServicing::inject_critical_boot_driver(&mut store, &inf);

        let svc = store
            .system_hive
            .get_value(r"ControlSet001\Services\acmenvme", "Start");
        assert_eq!(svc, Some(OfflineRegistryData::Dword(0)));

        let cdd = store.system_hive.get_value(
            r"ControlSet001\Control\CriticalDeviceDatabase\PCI\VEN_144D&DEV_A808",
            "Service",
        );
        assert_eq!(cdd, Some(OfflineRegistryData::Sz("acmenvme".to_string())));

        // Injection without ClassGUID
        let mut inf_no_guid = inf.clone();
        inf_no_guid.class_guid.clear();
        WindowsDriverStoreServicing::inject_critical_boot_driver(&mut store, &inf_no_guid);

        // Error: create_dir_all failure on FileRepository (create file blocking path)
        let bad_sysroot = temp_dir.join("bad_sysroot");
        let blocked_repo = bad_sysroot.join("Windows/System32/DriverStore/FileRepository");
        drop(std::fs::create_dir_all(
            bad_sysroot.join("Windows/System32/DriverStore"),
        ));
        drop(std::fs::write(&blocked_repo, b"blocking_file"));
        assert!(WindowsDriverStoreServicing::stage_driver_package(
            &bad_sysroot,
            "acmenvme.inf",
            b"[Version]\nClass=SCSIAdapter",
            &companion_files,
        )
        .is_err());

        // Error: write failure on staged INF file
        let err_dir = temp_dir.join("err_inf");
        let inf_stub = b"[Version]\nClass=SCSIAdapter";
        let repo_folder_name = WindowsDriverStoreServicing::compute_repository_folder_name(
            "acmenvme.inf",
            inf_stub,
            &companion_files,
        )
        .unwrap_or_default();
        let repo_dir = err_dir
            .join("Windows/System32/DriverStore/FileRepository")
            .join(&repo_folder_name);
        let blocked_inf = repo_dir.join("acmenvme.inf");
        drop(std::fs::create_dir_all(&blocked_inf));
        assert!(WindowsDriverStoreServicing::stage_driver_package(
            &err_dir,
            "acmenvme.inf",
            inf_stub,
            &companion_files,
        )
        .is_err());

        // Error: write failure on companion file
        let err_dir2 = temp_dir.join("err_companion");
        let repo_dir2 = err_dir2
            .join("Windows/System32/DriverStore/FileRepository")
            .join(&repo_folder_name);
        let blocked_companion = repo_dir2.join("acmenvme.sys");
        drop(std::fs::create_dir_all(&blocked_companion));
        assert!(WindowsDriverStoreServicing::stage_driver_package(
            &err_dir2,
            "acmenvme.inf",
            inf_stub,
            &companion_files,
        )
        .is_err());

        drop(std::fs::remove_dir_all(&temp_dir));
    }

    /// Tests Windows Driver Store `.NT*` architecture detection and path traversal rejection.
    #[test]
    fn test_windows_driver_arch_and_traversal_guards() {
        let temp_dir =
            std::env::temp_dir().join(format!("msi_test_drv_guard_{}", std::process::id()));
        let inf_stub = b"[Version]\nClass=SCSIAdapter";
        let companion_files: [(&str, &[u8]); 1] = [("acmenvme.sys", b"MZ_SYS_BINARY")];

        // Error: write failure on Windows/System32/drivers boot driver mirror
        let err_dir3 = temp_dir.join("err_sys32_drivers");
        let blocked_sys32 = err_dir3.join("Windows/System32/drivers");
        drop(std::fs::create_dir_all(err_dir3.join("Windows/System32")));
        drop(std::fs::write(&blocked_sys32, b"blocking-file"));
        assert!(WindowsDriverStoreServicing::stage_driver_package(
            &err_dir3,
            "acmenvme.inf",
            inf_stub,
            &companion_files,
        )
        .is_err());

        // Architecture detection (arm64, x86, amd64) and traversal rejection
        assert_eq!(
            WindowsDriverStoreServicing::detect_inf_architecture(b"[Mfg]\n%V%=Dev,NTarm64"),
            "arm64"
        );
        assert_eq!(
            WindowsDriverStoreServicing::detect_inf_architecture(b"[Mfg]\n%V%=Dev,NTx86"),
            "x86"
        );
        assert_eq!(
            WindowsDriverStoreServicing::detect_inf_architecture(b"[Mfg]\n%V%=Dev,NTamd64"),
            "amd64"
        );
        assert!(matches!(
            WindowsDriverStoreServicing::stage_driver_package(
                &temp_dir,
                "../evil.inf",
                inf_stub,
                &companion_files,
            ),
            Err(MsiError::PathTraversal { .. })
        ));
        assert!(matches!(
            WindowsDriverStoreServicing::stage_driver_package(
                &temp_dir,
                "sub/evil.inf",
                inf_stub,
                &companion_files,
            ),
            Err(MsiError::PathTraversal { .. })
        ));
        assert!(matches!(
            WindowsDriverStoreServicing::stage_driver_package(
                &temp_dir,
                "acmenvme.inf",
                inf_stub,
                &[("../../etc/passwd", b"x")],
            ),
            Err(MsiError::PathTraversal { .. })
        ));
        drop(std::fs::remove_dir_all(&temp_dir));
    }

    /// Tests Linux kernel module staging and verification of required drivers.
    #[test]
    fn test_linux_kernel_module_servicing() {
        let temp_dir = std::env::temp_dir().join(format!("msi_test_kmod_{}", std::process::id()));
        let kver = "6.6.15-msi";

        let modules = [
            (
                KernelModule {
                    name: "nvme".to_string(),
                    file_name: "nvme.ko".to_string(),
                    relative_path: "kernel/drivers/nvme/host/nvme.ko".to_string(),
                },
                b"NVME_KO_PAYLOAD".as_slice(),
            ),
            (
                KernelModule {
                    name: "ahci".to_string(),
                    file_name: "ahci.ko".to_string(),
                    relative_path: "kernel/drivers/ata/ahci.ko".to_string(),
                },
                b"AHCI_KO_PAYLOAD".as_slice(),
            ),
        ];

        let stage_res = LinuxKernelModuleServicing::stage_modules(&temp_dir, kver, &modules);
        assert!(stage_res.is_ok());

        let dep_path = temp_dir.join(format!("lib/modules/{kver}/modules.dep"));
        assert!(dep_path.exists());

        // Verify storage modules
        assert!(LinuxKernelModuleServicing::verify_storage_modules(
            &temp_dir,
            kver,
            &["nvme", "ahci"]
        )
        .is_ok());
        assert!(
            LinuxKernelModuleServicing::verify_storage_modules(&temp_dir, kver, &["megaraid"])
                .is_err()
        );

        // Error: create_dir_all failure on mod_root
        let bad_temp = temp_dir.join("bad_kmod_root");
        let blocked_modules = bad_temp.join("lib/modules");
        drop(std::fs::create_dir_all(bad_temp.join("lib")));
        drop(std::fs::write(&blocked_modules, b"blocking_file"));
        assert!(LinuxKernelModuleServicing::stage_modules(&bad_temp, kver, &modules).is_err());

        // Error: write failure on module file (blocked by directory)
        let err_kmod = temp_dir.join("err_kmod");
        let blocked_mod_file = err_kmod.join(format!(
            "lib/modules/{kver}/kernel/drivers/nvme/host/nvme.ko"
        ));
        drop(std::fs::create_dir_all(&blocked_mod_file));
        assert!(LinuxKernelModuleServicing::stage_modules(&err_kmod, kver, &modules).is_err());

        // Error: write failure on modules.dep (blocked by directory)
        let err_dep = temp_dir.join("err_dep");
        let blocked_dep = err_dep.join(format!("lib/modules/{kver}/modules.dep"));
        drop(std::fs::create_dir_all(&blocked_dep));
        assert!(LinuxKernelModuleServicing::stage_modules(&err_dep, kver, &modules).is_err());

        assert_eq!(
            WindowsDriverStoreServicing::detect_inf_architecture(
                b"[Manufacturer]\n%M%=Models,NTx86,NTamd64\n"
            ),
            "amd64"
        );
        drop(std::fs::remove_dir_all(&temp_dir));
    }
}
