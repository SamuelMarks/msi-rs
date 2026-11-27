//! `WindowsInstaller.Database` COM Automation Class (`{000C109D-0000-0000-C000-000000000046}`).

use crate::com::dispatch::DISPATCH_PROPERTYPUT;
use crate::com::record::RecordCOM;
use crate::com::summary_info::SummaryInfoCOM;
use crate::com::util::{
    define_dispatch_vtbl, lookup_dispid_table, ComClassKind, ComDispatchHeader,
};
use crate::com::variant::{ComArg, VARIANT};
use crate::com::view::ViewCOM;
use crate::com::{
    IDispatch, DISPID, DISP_E_BADPARAMCOUNT, DISP_E_MEMBERNOTFOUND, E_FAIL, GUID, HRESULT,
};
use msi::database::tables::record::{FieldValue, Record};
use msi::wix::linker::LinkedDatabase;
use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError};

/// Live COM automation instance representing `WindowsInstaller.Database`.
#[repr(C)]
#[derive(Debug)]
pub struct DatabaseCOM {
    /// Common COM `IDispatch` header (`lp_vtbl` at offset `0`).
    pub header: ComDispatchHeader,
    /// Shared relational database instance.
    pub db: Arc<Mutex<LinkedDatabase>>,
    /// Open persistence state (`0` = read-only, `1` = read/write).
    pub db_state: i32,
}

define_dispatch_vtbl! {
    /// Static `IDispatch` virtual table for [`DatabaseCOM`].
    pub static DATABASE_VTBL;
}

impl DatabaseCOM {
    /// Official `IID_Database` (`{000C109D-0000-0000-C000-000000000046}`).
    pub const IID: GUID = GUID::new(
        0x000c_109d,
        0x0000,
        0x0000,
        [0xc0, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x46],
    );

    /// Per-interface `(name, DISPID)` lookup table for `Database`.
    const DISPID_TABLE: &[(&str, DISPID)] = &[
        ("DatabaseState", 1),
        ("SummaryInformation", 2),
        ("OpenView", 3),
        ("PrimaryKeys", 4),
        ("Import", 5),
        ("Export", 6),
        ("Merge", 7),
        ("GenerateTransform", 8),
        ("CreateTransformSummaryInfo", 9),
        ("EnableUIPreview", 10),
        ("TablePersistent", 11),
        ("Commit", 13),
    ];

    /// Constructs a [`DatabaseCOM`] from a shared [`LinkedDatabase`] and state flag.
    ///
    /// # Arguments
    ///
    /// * `db` - Shared [`LinkedDatabase`].
    /// * `db_state` - `0` for read-only or `1` for read-write.
    ///
    /// # Returns
    ///
    /// Newly initialized [`DatabaseCOM`].
    #[must_use]
    pub fn from_shared(db: Arc<Mutex<LinkedDatabase>>, db_state: i32) -> Self {
        Self {
            header: ComDispatchHeader::new(&raw const DATABASE_VTBL, ComClassKind::Database),
            db,
            db_state,
        }
    }

    /// Allocates a heap-backed [`DatabaseCOM`] and returns its `*mut IDispatch` pointer.
    ///
    /// # Arguments
    ///
    /// * `db` - Shared [`LinkedDatabase`].
    /// * `db_state` - `0` for read-only or `1` for read-write.
    ///
    /// # Returns
    ///
    /// Heap-allocated `*mut IDispatch` with initial `ref_count == 1`.
    #[must_use]
    pub fn new_dispatch(db: Arc<Mutex<LinkedDatabase>>, db_state: i32) -> *mut IDispatch {
        crate::com::dll::increment_com_object_count();
        Box::into_raw(Box::new(Self::from_shared(db, db_state))).cast::<IDispatch>()
    }

    /// Resolves a `Database` member name to its official `DISPID`.
    ///
    /// # Arguments
    ///
    /// * `name` - Member method or property name.
    ///
    /// # Returns
    ///
    /// `Some(DISPID)` or `None`.
    #[must_use]
    pub fn disp_id_of_name(name: &str) -> Option<DISPID> {
        lookup_dispid_table(Self::DISPID_TABLE, name)
    }

    /// Invokes a resolved `DISPID` member on this [`DatabaseCOM`] instance.
    ///
    /// # Arguments
    ///
    /// * `disp_id` - Per-interface `DISPID`.
    /// * `flags` - `DISPATCH_*` invocation flags.
    /// * `args` - Positional arguments in left-to-right order.
    ///
    /// # Returns
    ///
    /// `Ok(VARIANT)` on success, or negative `HRESULT` on error.
    ///
    /// # Errors
    ///
    /// Returns `DISP_E_BADPARAMCOUNT`, `E_FAIL`, or `DISP_E_MEMBERNOTFOUND`.
    pub fn invoke_member(
        &self,
        disp_id: DISPID,
        flags: u16,
        args: &[ComArg],
    ) -> Result<VARIANT, HRESULT> {
        if (flags & DISPATCH_PROPERTYPUT) != 0 {
            return Err(DISP_E_MEMBERNOTFOUND);
        }

        match disp_id {
            1 => Ok(VARIANT::new_i4(self.db_state)),
            2 => {
                let guard = self.db.lock().unwrap_or_else(PoisonError::into_inner);
                let si = guard.summary_info.clone();
                drop(guard);
                Ok(VARIANT::new_dispatch(SummaryInfoCOM::new_dispatch(si)))
            }
            3 => {
                let sql = args
                    .first()
                    .and_then(ComArg::as_string)
                    .filter(|s| !s.trim().is_empty())
                    .ok_or(DISP_E_BADPARAMCOUNT)?;
                Ok(VARIANT::new_dispatch(ViewCOM::new_dispatch(
                    Arc::clone(&self.db),
                    sql,
                )))
            }
            4 => {
                let tbl = args
                    .first()
                    .and_then(ComArg::as_string)
                    .ok_or(DISP_E_BADPARAMCOUNT)?;
                let guard = self.db.lock().unwrap_or_else(PoisonError::into_inner);
                let pks: Vec<String> = guard.catalog.get_table(&tbl).map_or_else(
                    || {
                        if tbl == "Property" {
                            vec!["Property".to_string()]
                        } else {
                            Vec::new()
                        }
                    },
                    |sc| {
                        sc.columns
                            .iter()
                            .filter(|c| c.primary_key)
                            .map(|c| c.name.clone())
                            .collect()
                    },
                );
                drop(guard);
                let mut fields = vec![FieldValue::String(tbl)];
                for pk in pks {
                    fields.push(FieldValue::String(pk));
                }
                Ok(VARIANT::new_dispatch(RecordCOM::new_dispatch(
                    Record::with_fields(fields),
                )))
            }
            11 => {
                let tbl = args
                    .first()
                    .and_then(ComArg::as_string)
                    .ok_or(DISP_E_BADPARAMCOUNT)?;
                let guard = self.db.lock().unwrap_or_else(PoisonError::into_inner);
                let state = if guard.catalog.get_table(&tbl).is_some() {
                    1
                } else if guard.tables.contains_key(&tbl) {
                    0
                } else {
                    2
                };
                drop(guard);
                Ok(VARIANT::new_i4(state))
            }
            13 => {
                if self.db_state > 0 {
                    let guard = self.db.lock().unwrap_or_else(PoisonError::into_inner);
                    if let Some(ref path) = guard.backing_path {
                        guard.commit_to_path(Path::new(path)).map_err(|_| E_FAIL)?;
                    }
                }
                Ok(VARIANT::new_empty())
            }
            _ => Err(DISP_E_MEMBERNOTFOUND),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::com::dispatch::{DISPATCH_METHOD, DISPATCH_PROPERTYGET};
    use msi::database::catalogs::DatabaseCatalog;
    use msi::database::sql::executor::execute_sql;

    /// Verifies `DatabaseCOM` query, schema inspection, and read-only behaviors.
    #[test]
    fn test_database_com_queries_and_schema() {
        let _com_guard = crate::com::dll::COM_TEST_LOCK
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let mut raw_db = LinkedDatabase::default();
        raw_db.set_property_value("Manufacturer", "Contoso");
        assert!(execute_sql(
            &mut raw_db,
            "CREATE TABLE `CustomTbl` (`Id` CHAR(72) NOT NULL, `Val` CHAR(255), PRIMARY KEY `Id`)",
            &[],
        )
        .is_ok());
        raw_db.tables.insert("TempOnly".to_string(), Vec::new());

        let db = DatabaseCOM::from_shared(Arc::new(Mutex::new(raw_db)), 0);
        assert_eq!(DatabaseCOM::disp_id_of_name("OpenView"), Some(3));
        assert_eq!(DatabaseCOM::disp_id_of_name("OpenPackage"), None);

        assert_eq!(
            db.invoke_member(1, DISPATCH_PROPERTYGET, &[])
                .ok()
                .and_then(|v| v.as_i4()),
            Some(0)
        );
        let mut si_v = db
            .invoke_member(2, DISPATCH_PROPERTYGET, &[])
            .unwrap_or(VARIANT::new_empty());
        let mut vw_v = db
            .invoke_member(
                3,
                DISPATCH_METHOD,
                &[ComArg::Str("SELECT * FROM `Property`".to_string())],
            )
            .unwrap_or(VARIANT::new_empty());
        let mut pk_cat = db
            .invoke_member(
                4,
                DISPATCH_PROPERTYGET,
                &[ComArg::Str("CustomTbl".to_string())],
            )
            .unwrap_or(VARIANT::new_empty());
        let mut uncataloged_db = LinkedDatabase {
            catalog: DatabaseCatalog::default(),
            ..LinkedDatabase::default()
        };
        uncataloged_db.set_property_value("K", "V");
        let db_no_cat = DatabaseCOM::from_shared(Arc::new(Mutex::new(uncataloged_db)), 0);
        let mut pk_prop = db_no_cat
            .invoke_member(
                4,
                DISPATCH_PROPERTYGET,
                &[ComArg::Str("Property".to_string())],
            )
            .unwrap_or(VARIANT::new_empty());
        let mut pk_miss = db_no_cat
            .invoke_member(
                4,
                DISPATCH_PROPERTYGET,
                &[ComArg::Str("Missing".to_string())],
            )
            .unwrap_or(VARIANT::new_empty());
        // SAFETY: All returned `VARIANT`s hold freshly allocated `IDispatch` objects.
        unsafe {
            si_v.clear();
            vw_v.clear();
            pk_cat.clear();
            pk_prop.clear();
            pk_miss.clear();
        }

        // TablePersistent: 1 = catalog, 0 = temporary in-memory, 2 = missing.
        assert_eq!(
            db.invoke_member(
                11,
                DISPATCH_PROPERTYGET,
                &[ComArg::Str("CustomTbl".to_string())]
            )
            .ok()
            .and_then(|v| v.as_i4()),
            Some(1)
        );
        assert_eq!(
            db.invoke_member(
                11,
                DISPATCH_PROPERTYGET,
                &[ComArg::Str("TempOnly".to_string())]
            )
            .ok()
            .and_then(|v| v.as_i4()),
            Some(0)
        );
        assert_eq!(
            db.invoke_member(
                11,
                DISPATCH_PROPERTYGET,
                &[ComArg::Str("NoSuchTbl".to_string())]
            )
            .ok()
            .and_then(|v| v.as_i4()),
            Some(2)
        );
    }

    /// Verifies `DatabaseCOM` `Commit` persistence modes and error branches.
    #[test]
    fn test_database_com_commit_and_errors() {
        let _com_guard = crate::com::dll::COM_TEST_LOCK
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let mut raw_db = LinkedDatabase::default();
        let ro_db = DatabaseCOM::from_shared(Arc::new(Mutex::new(raw_db.clone())), 0);
        assert!(ro_db.invoke_member(13, DISPATCH_METHOD, &[]).is_ok());

        let rw_in_mem = DatabaseCOM::from_shared(Arc::new(Mutex::new(raw_db.clone())), 1);
        assert!(rw_in_mem.invoke_member(13, DISPATCH_METHOD, &[]).is_ok());

        let tmp_path = std::env::temp_dir().join("msi_ffi_database_com_commit_test.msi");
        raw_db.backing_path = Some(tmp_path.to_string_lossy().into_owned());
        let rw_file = DatabaseCOM::from_shared(Arc::new(Mutex::new(raw_db.clone())), 1);
        assert!(rw_file.invoke_member(13, DISPATCH_METHOD, &[]).is_ok());
        drop(std::fs::remove_file(&tmp_path));

        raw_db.backing_path = Some("/nonexistent_parent_dir_msi_com/out.msi".to_string());
        let rw_bad = DatabaseCOM::from_shared(Arc::new(Mutex::new(raw_db)), 1);
        assert_eq!(rw_bad.invoke_member(13, DISPATCH_METHOD, &[]), Err(E_FAIL));

        assert_eq!(
            ro_db.invoke_member(1, DISPATCH_PROPERTYPUT, &[]),
            Err(DISP_E_MEMBERNOTFOUND)
        );
        assert_eq!(
            ro_db.invoke_member(3, DISPATCH_METHOD, &[ComArg::Str("   ".to_string())]),
            Err(DISP_E_BADPARAMCOUNT)
        );
        assert_eq!(
            ro_db.invoke_member(
                4,
                DISPATCH_PROPERTYGET,
                &[ComArg::Dispatch(std::ptr::null_mut())]
            ),
            Err(DISP_E_BADPARAMCOUNT)
        );
        assert_eq!(
            ro_db.invoke_member(
                11,
                DISPATCH_PROPERTYGET,
                &[ComArg::Dispatch(std::ptr::null_mut())]
            ),
            Err(DISP_E_BADPARAMCOUNT)
        );
        assert_eq!(
            ro_db.invoke_member(99, DISPATCH_METHOD, &[]),
            Err(DISP_E_MEMBERNOTFOUND)
        );
    }
}
