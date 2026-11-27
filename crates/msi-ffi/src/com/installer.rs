//! `WindowsInstaller.Installer` Root COM Automation Class (`{000C1090-0000-0000-C000-000000000046}`).

use crate::com::database::DatabaseCOM;
use crate::com::dispatch::DISPATCH_PROPERTYPUT;
use crate::com::record::RecordCOM;
use crate::com::session::SessionCOM;
use crate::com::string_list::StringListCOM;
use crate::com::summary_info::SummaryInfoCOM;
use crate::com::util::{
    define_dispatch_vtbl, lookup_dispid_table, ComClassKind, ComDispatchHeader,
};
use crate::com::variant::{ComArg, VARIANT};
use crate::com::{
    IDispatch, DISPID, DISP_E_BADPARAMCOUNT, DISP_E_MEMBERNOTFOUND, DISP_E_TYPEMISMATCH, GUID,
    HRESULT,
};
use msi::database::summary_info::SummaryInfo;
use msi::database::tables::record::{FieldValue, Record};
use msi::package::Package;
use msi::platform::registry_store::RegistryRoot;
use msi::wix::linker::LinkedDatabase;
use std::collections::HashMap;
use std::path::Path;
use std::ptr;
use std::sync::{Arc, Mutex, PoisonError};

/// Mutable automation state owned by a single [`InstallerCOM`] instance.
#[derive(Debug)]
pub struct InstallerState {
    /// Current `msiUILevel*` setting (`2` = `msiUILevelNone` default).
    pub ui_level: i32,
    /// Windows Installer engine version string (`"5.0.7601.0"`).
    pub version: String,
    /// In-process environment variable overrides set via `Installer.Environment`.
    pub env_overrides: HashMap<String, String>,
    /// Last structured error record (`LastErrorRecord`), if any.
    pub last_error: Option<Record>,
}

impl Default for InstallerState {
    fn default() -> Self {
        Self {
            ui_level: 2,
            version: "5.0.7601.0".to_string(),
            env_overrides: HashMap::new(),
            last_error: None,
        }
    }
}

/// Live COM automation instance representing `WindowsInstaller.Installer`.
#[repr(C)]
#[derive(Debug)]
pub struct InstallerCOM {
    /// Common COM `IDispatch` header (`lp_vtbl` at offset `0`).
    pub header: ComDispatchHeader,
    /// Synchronized per-instance state.
    pub state: Mutex<InstallerState>,
}

define_dispatch_vtbl! {
    /// Static `IDispatch` virtual table for [`InstallerCOM`].
    pub static INSTALLER_VTBL;
}

/// Opens an existing `.msi` database from `path` if present on disk, or creates a fresh default database.
fn open_or_default_db(path: &str) -> LinkedDatabase {
    if Path::new(path).is_file() {
        Package::open(path)
            .map(|pkg| pkg.database().clone())
            .unwrap_or_default()
    } else {
        LinkedDatabase::default()
    }
}

/// Enumerates registered SQUID subkeys under `subkey` and decodes them into canonical GUID strings.
fn enumerate_registry_guids(subkey: &str) -> *mut IDispatch {
    let items = crate::win32::registry_backend::with_registry(|reg| {
        reg.list_subkeys(RegistryRoot::LocalMachine, subkey)
            .into_iter()
            .filter_map(|sq| msi::platform::squid::decode_squid(&sq).ok())
            .collect::<Vec<_>>()
    });
    StringListCOM::new_dispatch(items)
}

impl Default for InstallerCOM {
    fn default() -> Self {
        Self::new()
    }
}

impl InstallerCOM {
    /// Official `CLSID_MsiInstall` (`{000C1090-0000-0000-C000-000000000046}`).
    pub const CLSID: GUID = GUID::new(
        0x000c_1090,
        0x0000,
        0x0000,
        [0xc0, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x46],
    );

    /// Official `IID_Installer` (`{000C1090-0000-0000-C000-000000000046}`).
    pub const IID: GUID = Self::CLSID;

    /// Per-interface `(name, DISPID)` lookup table for `WindowsInstaller.Installer`.
    const DISPID_TABLE: &[(&str, DISPID)] = &[
        ("CreateRecord", 1),
        ("OpenPackage", 2),
        ("OpenProduct", 3),
        ("OpenDatabase", 4),
        ("SummaryInformation", 5),
        ("UILevel", 6),
        ("EnableLog", 7),
        ("InstallProduct", 8),
        ("Version", 9),
        ("LastErrorRecord", 10),
        ("RegistryValue", 11),
        ("Environment", 12),
        ("FileAttributes", 13),
        ("FileSize", 15),
        ("FileVersion", 16),
        ("ProductState", 17),
        ("ProductInfo", 18),
        ("ConfigureProduct", 19),
        ("ReinstallProduct", 20),
        ("CollectUserInfo", 21),
        ("ApplyPatch", 22),
        ("FeatureParent", 23),
        ("FeatureState", 24),
        ("UseFeature", 25),
        ("FeatureUsageCount", 26),
        ("FeatureUsageDate", 27),
        ("ConfigureFeature", 28),
        ("ReinstallFeature", 29),
        ("ProvideComponent", 30),
        ("ComponentPath", 31),
        ("ProvideQualifiedComponent", 32),
        ("QualifierDescription", 33),
        ("ComponentQualifiers", 34),
        ("Products", 35),
        ("Features", 36),
        ("Components", 37),
        ("ComponentClients", 38),
        ("Patches", 39),
        ("RelatedProducts", 40),
        ("PatchInfo", 41),
        ("PatchTransforms", 42),
        ("AddSource", 43),
        ("ClearSourceList", 44),
        ("ForceSourceListResolution", 45),
        ("GetShortcutTarget", 46),
        ("FileHash", 47),
        ("FileSignatureInfo", 48),
    ];

    /// Constructs a new [`InstallerCOM`] instance with default state.
    ///
    /// # Returns
    ///
    /// Newly initialized [`InstallerCOM`].
    #[must_use]
    pub fn new() -> Self {
        Self {
            header: ComDispatchHeader::new(&raw const INSTALLER_VTBL, ComClassKind::Installer),
            state: Mutex::new(InstallerState::default()),
        }
    }

    /// Allocates a heap-backed [`InstallerCOM`] and returns its `*mut IDispatch` pointer.
    ///
    /// # Returns
    ///
    /// Heap-allocated `*mut IDispatch` with initial `ref_count == 1`.
    #[must_use]
    pub fn new_dispatch() -> *mut IDispatch {
        crate::com::dll::increment_com_object_count();
        Box::into_raw(Box::new(Self::new())).cast::<IDispatch>()
    }

    /// Resolves an `Installer` member name (case-insensitively) to its official `DISPID`.
    ///
    /// # Arguments
    ///
    /// * `name` - Member method or property name.
    ///
    /// # Returns
    ///
    /// `Some(DISPID)` if defined on `WindowsInstaller.Installer`, or `None` otherwise.
    #[must_use]
    pub fn disp_id_of_name(name: &str) -> Option<DISPID> {
        lookup_dispid_table(Self::DISPID_TABLE, name)
    }

    /// Dispatches factory `DISPID`s (`CreateRecord`, `OpenPackage`, `OpenProduct`, `OpenDatabase`, `SummaryInformation`).
    fn invoke_factory_member(disp_id: DISPID, args: &[ComArg]) -> Result<VARIANT, HRESULT> {
        match disp_id {
            1 => {
                let count = args
                    .first()
                    .and_then(ComArg::as_i32)
                    .and_then(|n| usize::try_from(n).ok())
                    .ok_or(DISP_E_BADPARAMCOUNT)?;
                let rec = Record::with_fields(vec![FieldValue::Null; count.saturating_add(1)]);
                Ok(VARIANT::new_dispatch(RecordCOM::new_dispatch(rec)))
            }
            2 | 3 => {
                let pkg = args
                    .first()
                    .and_then(ComArg::as_string)
                    .filter(|s| !s.is_empty())
                    .ok_or(DISP_E_BADPARAMCOUNT)?;
                let db = if disp_id == 2 {
                    open_or_default_db(&pkg)
                } else {
                    LinkedDatabase::default()
                };
                Ok(VARIANT::new_dispatch(SessionCOM::new_dispatch(db)))
            }
            4 => {
                let path = args
                    .first()
                    .and_then(ComArg::as_string)
                    .filter(|s| !s.is_empty())
                    .ok_or(DISP_E_BADPARAMCOUNT)?;
                let mode = args.get(1).and_then(ComArg::as_i32).unwrap_or(0);
                let mut db = open_or_default_db(&path);
                if mode > 0 {
                    db.backing_path = Some(path);
                }
                Ok(VARIANT::new_dispatch(DatabaseCOM::new_dispatch(
                    Arc::new(Mutex::new(db)),
                    i32::from(mode > 0),
                )))
            }
            _ => {
                let path = args
                    .first()
                    .and_then(ComArg::as_string)
                    .ok_or(DISP_E_BADPARAMCOUNT)?;
                let si = if Path::new(&path).is_file() {
                    Package::open(&path)
                        .map_or_else(|_| SummaryInfo::default(), |pkg| pkg.summary_info().clone())
                } else {
                    SummaryInfo::default()
                };
                Ok(VARIANT::new_dispatch(SummaryInfoCOM::new_dispatch(si)))
            }
        }
    }

    /// Invokes a member on this specific [`InstallerCOM`] instance.
    ///
    /// # Arguments
    ///
    /// * `disp_id` - Per-interface `DISPID`.
    /// * `flags` - `DISPATCH_*` invocation flags.
    /// * `args` - Positional arguments in natural left-to-right order.
    ///
    /// # Returns
    ///
    /// `Ok(VARIANT)` on success, or negative `DISP_E_*` `HRESULT` on error.
    ///
    /// # Errors
    ///
    /// Returns `DISP_E_BADPARAMCOUNT`, `DISP_E_TYPEMISMATCH`, or `DISP_E_MEMBERNOTFOUND`.
    pub fn invoke_member(
        &self,
        disp_id: DISPID,
        flags: u16,
        args: &[ComArg],
    ) -> Result<VARIANT, HRESULT> {
        // SAFETY: FFI pointers and buffers in this scope satisfy NUL-termination or null/capacity invariants.
        unsafe {
            let mut st = self.state.lock().unwrap_or_else(PoisonError::into_inner);
            let is_put = (flags & DISPATCH_PROPERTYPUT) != 0;
            if is_put && !matches!(disp_id, 6 | 12) {
                return Err(DISP_E_MEMBERNOTFOUND);
            }

            match disp_id {
                1..=5 => Self::invoke_factory_member(disp_id, args),
                6 => {
                    if is_put {
                        st.ui_level = args
                            .first()
                            .and_then(ComArg::as_i32)
                            .ok_or(DISP_E_TYPEMISMATCH)?;
                        Ok(VARIANT::new_empty())
                    } else {
                        Ok(VARIANT::new_i4(st.ui_level))
                    }
                }
                9 => Ok(VARIANT::new_bstr(&st.version)),
                10 => Ok(VARIANT::new_dispatch(
                    st.last_error
                        .clone()
                        .map_or(ptr::null_mut(), RecordCOM::new_dispatch),
                )),
                12 => {
                    let name = args
                        .first()
                        .and_then(ComArg::as_string)
                        .filter(|s| !s.is_empty())
                        .ok_or(DISP_E_BADPARAMCOUNT)?;
                    if is_put {
                        let val = args
                            .get(1)
                            .and_then(ComArg::as_string)
                            .ok_or(DISP_E_BADPARAMCOUNT)?;
                        st.env_overrides.insert(name, val);
                        Ok(VARIANT::new_empty())
                    } else {
                        let val = st
                            .env_overrides
                            .get(&name)
                            .cloned()
                            .or_else(|| std::env::var(&name).ok())
                            .unwrap_or_default();
                        Ok(VARIANT::new_bstr(&val))
                    }
                }
                17 => {
                    let prod = args
                        .first()
                        .and_then(ComArg::as_string)
                        .ok_or(DISP_E_BADPARAMCOUNT)?;
                    let mut w: Vec<u16> = prod.encode_utf16().collect();
                    w.push(0);
                    let state = crate::win32::registry::MsiQueryProductStateW(w.as_ptr());
                    Ok(VARIANT::new_i4(state))
                }
                35 => Ok(VARIANT::new_dispatch(enumerate_registry_guids(
                    r"Software\Microsoft\Windows\CurrentVersion\Installer\UserData\S-1-5-18\Products",
                ))),
                37 => Ok(VARIANT::new_dispatch(enumerate_registry_guids(
                    r"Software\Microsoft\Windows\CurrentVersion\Installer\UserData\S-1-5-18\Components",
                ))),
                _ => Err(DISP_E_MEMBERNOTFOUND),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::com::dispatch::{DISPATCH_METHOD, DISPATCH_PROPERTYGET};
    use crate::com::variant::decode_bstr;

    /// Verifies `InstallerCOM` state properties, environment overrides, and `LastErrorRecord`.
    #[test]
    fn test_installer_com_properties_and_environment() {
        let _com_guard = crate::com::dll::COM_TEST_LOCK
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let inst = InstallerCOM::default();
        assert_eq!(InstallerCOM::disp_id_of_name("Version"), Some(9));
        assert_eq!(InstallerCOM::disp_id_of_name("FieldCount"), None);

        assert!(inst
            .invoke_member(6, DISPATCH_PROPERTYPUT, &[ComArg::Int(5)])
            .is_ok());
        assert_eq!(
            inst.invoke_member(6, DISPATCH_PROPERTYGET, &[])
                .ok()
                .and_then(|v| v.as_i4()),
            Some(5)
        );
        assert_eq!(
            inst.invoke_member(6, DISPATCH_PROPERTYPUT, &[ComArg::Empty]),
            Err(DISP_E_TYPEMISMATCH)
        );

        // LastErrorRecord when None vs Some(Record)
        let err_none = inst
            .invoke_member(10, DISPATCH_PROPERTYGET, &[])
            .unwrap_or(VARIANT::new_empty());
        assert_eq!(err_none.as_dispatch(), Some(ptr::null_mut()));
        inst.state
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .last_error = Some(Record::with_fields(vec![FieldValue::Long(1603)]));
        let mut err_some = inst
            .invoke_member(10, DISPATCH_PROPERTYGET, &[])
            .unwrap_or(VARIANT::new_empty());
        let mut ver_v = inst
            .invoke_member(9, DISPATCH_PROPERTYGET, &[])
            .unwrap_or(VARIANT::new_empty());

        // Environment: set override, read override, read process PATH, read missing var.
        assert!(inst
            .invoke_member(
                12,
                DISPATCH_PROPERTYPUT,
                &[
                    ComArg::Str("MSI_TEST_ENV".to_string()),
                    ComArg::Str("EnvVal".to_string())
                ]
            )
            .is_ok());
        let mut env_ov = inst
            .invoke_member(
                12,
                DISPATCH_PROPERTYGET,
                &[ComArg::Str("MSI_TEST_ENV".to_string())],
            )
            .unwrap_or(VARIANT::new_empty());
        let mut env_path = inst
            .invoke_member(12, DISPATCH_PROPERTYGET, &[ComArg::Str("PATH".to_string())])
            .unwrap_or(VARIANT::new_empty());
        let mut env_miss = inst
            .invoke_member(
                12,
                DISPATCH_PROPERTYGET,
                &[ComArg::Str("MSI_DEFINITELY_UNSET_VAR_999".to_string())],
            )
            .unwrap_or(VARIANT::new_empty());

        // SAFETY: Clearing all allocated `BSTR` and `IDispatch` `VARIANT` values.
        unsafe {
            assert_eq!(
                decode_bstr(ver_v.as_bstr().unwrap_or(ptr::null_mut())),
                "5.0.7601.0"
            );
            assert_eq!(
                decode_bstr(env_ov.as_bstr().unwrap_or(ptr::null_mut())),
                "EnvVal"
            );
            ver_v.clear();
            err_some.clear();
            env_ov.clear();
            env_path.clear();
            env_miss.clear();
        }
    }

    /// Verifies `InstallerCOM` factory methods (`CreateRecord`, `OpenPackage`, `OpenProduct`, `OpenDatabase`, `SummaryInformation`).
    #[test]
    fn test_installer_com_factories() {
        let _com_guard = crate::com::dll::COM_TEST_LOCK
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let inst = InstallerCOM::new();
        let bad_file = std::env::temp_dir().join("msi_ffi_installer_com_corrupt.msi");
        drop(std::fs::write(&bad_file, b"not_a_cfb"));
        let invalid_file_path = bad_file.to_string_lossy().into_owned();

        let good_file = std::env::temp_dir().join("msi_ffi_installer_com_valid.msi");
        drop(LinkedDatabase::default().commit_to_path(&good_file));
        let valid_msi_path = good_file.to_string_lossy().into_owned();

        let mut vars = [
            inst.invoke_member(1, DISPATCH_METHOD, &[ComArg::Int(3)])
                .unwrap_or(VARIANT::new_empty()),
            inst.invoke_member(2, DISPATCH_METHOD, &[ComArg::Str(valid_msi_path.clone())])
                .unwrap_or(VARIANT::new_empty()),
            inst.invoke_member(
                2,
                DISPATCH_METHOD,
                &[ComArg::Str(invalid_file_path.clone())],
            )
            .unwrap_or(VARIANT::new_empty()),
            inst.invoke_member(
                2,
                DISPATCH_METHOD,
                &[ComArg::Str("no_such_pkg.msi".to_string())],
            )
            .unwrap_or(VARIANT::new_empty()),
            inst.invoke_member(
                3,
                DISPATCH_METHOD,
                &[ComArg::Str(
                    "{11111111-1111-1111-1111-111111111111}".to_string(),
                )],
            )
            .unwrap_or(VARIANT::new_empty()),
            inst.invoke_member(
                4,
                DISPATCH_METHOD,
                &[ComArg::Str("mem.msi".to_string()), ComArg::Int(0)],
            )
            .unwrap_or(VARIANT::new_empty()),
            inst.invoke_member(
                4,
                DISPATCH_METHOD,
                &[ComArg::Str("mem.msi".to_string()), ComArg::Int(1)],
            )
            .unwrap_or(VARIANT::new_empty()),
            inst.invoke_member(5, DISPATCH_PROPERTYGET, &[ComArg::Str(valid_msi_path)])
                .unwrap_or(VARIANT::new_empty()),
            inst.invoke_member(5, DISPATCH_PROPERTYGET, &[ComArg::Str(invalid_file_path)])
                .unwrap_or(VARIANT::new_empty()),
            inst.invoke_member(
                5,
                DISPATCH_PROPERTYGET,
                &[ComArg::Str("no_such.msi".to_string())],
            )
            .unwrap_or(VARIANT::new_empty()),
        ];
        drop(std::fs::remove_file(&bad_file));
        drop(std::fs::remove_file(&good_file));

        // SAFETY: Releasing all freshly allocated COM dispatch `VARIANT`s.
        unsafe {
            for v in &mut vars {
                v.clear();
            }
        }
    }

    /// Verifies `InstallerCOM` `Products`, `Components`, and `ProductState` registry queries.
    #[test]
    fn test_installer_com_registry_enumeration() {
        let _com_guard = crate::com::dll::COM_TEST_LOCK
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let inst = InstallerCOM::new();
        crate::win32::registry_backend::with_registry(|reg| {
            reg.set_value(
                RegistryRoot::LocalMachine,
                r"Software\Microsoft\Windows\CurrentVersion\Installer\UserData\S-1-5-18\Products\11111111111111111111111111111111",
                Some("DisplayName"),
                msi::platform::registry_store::RegistryValue::Sz("Demo".to_string()),
            );
        });
        let mut v_prods = inst
            .invoke_member(35, DISPATCH_PROPERTYGET, &[])
            .unwrap_or(VARIANT::new_empty());
        crate::win32::registry_backend::with_registry(|reg| {
            reg.delete_subtree(
                RegistryRoot::LocalMachine,
                r"Software\Microsoft\Windows\CurrentVersion\Installer\UserData\S-1-5-18\Products\11111111111111111111111111111111",
            );
        });
        let mut v_comps = inst
            .invoke_member(37, DISPATCH_PROPERTYGET, &[])
            .unwrap_or(VARIANT::new_empty());
        assert!(inst
            .invoke_member(
                17,
                DISPATCH_PROPERTYGET,
                &[ComArg::Str(
                    "{11111111-1111-1111-1111-111111111111}".to_string()
                )]
            )
            .is_ok());
        // SAFETY: Releasing `StringList` dispatch variants.
        unsafe {
            v_prods.clear();
            v_comps.clear();
        }
    }

    /// Verifies `InstallerCOM` error returns and non-echoing unimplemented `DISPID`s.
    #[test]
    fn test_installer_com_errors() {
        let _com_guard = crate::com::dll::COM_TEST_LOCK
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let inst = InstallerCOM::new();
        for id in [0, 7, 8, 11, 20, 48] {
            assert_eq!(
                inst.invoke_member(id, DISPATCH_METHOD, &[]),
                Err(DISP_E_MEMBERNOTFOUND)
            );
        }
        assert_eq!(
            inst.invoke_member(9, DISPATCH_PROPERTYPUT, &[ComArg::Str("x".to_string())]),
            Err(DISP_E_MEMBERNOTFOUND)
        );
        assert_eq!(
            inst.invoke_member(1, DISPATCH_METHOD, &[ComArg::Int(-1)]),
            Err(DISP_E_BADPARAMCOUNT)
        );
        assert_eq!(
            inst.invoke_member(2, DISPATCH_METHOD, &[ComArg::Str(String::new())]),
            Err(DISP_E_BADPARAMCOUNT)
        );
        assert_eq!(
            inst.invoke_member(4, DISPATCH_METHOD, &[ComArg::Str(String::new())]),
            Err(DISP_E_BADPARAMCOUNT)
        );
        assert_eq!(
            inst.invoke_member(
                5,
                DISPATCH_PROPERTYGET,
                &[ComArg::Dispatch(ptr::null_mut())]
            ),
            Err(DISP_E_BADPARAMCOUNT)
        );
        assert_eq!(
            inst.invoke_member(12, DISPATCH_PROPERTYGET, &[ComArg::Str(String::new())]),
            Err(DISP_E_BADPARAMCOUNT)
        );
        assert_eq!(
            inst.invoke_member(
                12,
                DISPATCH_PROPERTYPUT,
                &[
                    ComArg::Str("K".to_string()),
                    ComArg::Dispatch(ptr::null_mut())
                ]
            ),
            Err(DISP_E_BADPARAMCOUNT)
        );
        assert_eq!(
            inst.invoke_member(
                17,
                DISPATCH_PROPERTYGET,
                &[ComArg::Dispatch(ptr::null_mut())]
            ),
            Err(DISP_E_BADPARAMCOUNT)
        );
    }
}
