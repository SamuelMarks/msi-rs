//! `WindowsInstaller.Session` COM Automation Class (`{000C109E-0000-0000-C000-000000000046}`).

use crate::com::database::DatabaseCOM;
use crate::com::dispatch::{resolve_com_class, DISPATCH_PROPERTYPUT};
use crate::com::installer::InstallerCOM;
use crate::com::record::RecordCOM;
use crate::com::util::{
    define_dispatch_vtbl, lookup_dispid_table, ComClassKind, ComDispatchHeader,
};
use crate::com::variant::{ComArg, VARIANT};
use crate::com::{
    IDispatch, DISPID, DISP_E_BADINDEX, DISP_E_BADPARAMCOUNT, DISP_E_MEMBERNOTFOUND,
    DISP_E_TYPEMISMATCH, GUID, HRESULT,
};
use msi::database::tables::record::FieldValue;
use msi::execution::costing::DiskCostEngine;
use msi::execution::custom_action::{
    MSICONDITION_ERROR, MSICONDITION_FALSE, MSICONDITION_NONE, MSICONDITION_TRUE,
};
use msi::execution::dispatcher::ActionDispatcher;
use msi::execution::properties::EvaluationContext;
use msi::execution::transaction::Transaction;
use msi::wix::linker::LinkedDatabase;
use std::sync::{Arc, Mutex, PoisonError};

/// Mutable session state backing [`SessionCOM`].
#[derive(Debug)]
pub struct SessionState {
    /// Shared active relational database.
    pub db: Arc<Mutex<LinkedDatabase>>,
    /// Property evaluation context.
    pub context: EvaluationContext,
    /// Session language LCID (`1033` default).
    pub language: i32,
    /// `MSIRUNMODE_*` bitmask (`0..32`).
    pub modes: u32,
    /// Active installation level (`1` default).
    pub install_level: i32,
}

/// Live COM automation instance representing `WindowsInstaller.Session`.
#[repr(C)]
#[derive(Debug)]
pub struct SessionCOM {
    /// Common COM `IDispatch` header (`lp_vtbl` at offset `0`).
    pub header: ComDispatchHeader,
    /// Synchronized session state.
    pub state: Mutex<SessionState>,
}

define_dispatch_vtbl! {
    /// Static `IDispatch` virtual table for [`SessionCOM`].
    pub static SESSION_VTBL;
}

/// Evaluates `Session.Mode(flag)` get/put against `SessionState`.
fn invoke_session_mode(
    st: &mut SessionState,
    is_put: bool,
    args: &[ComArg],
) -> Result<VARIANT, HRESULT> {
    let bit = args
        .first()
        .and_then(ComArg::as_i32)
        .and_then(|n| u32::try_from(n).ok())
        .filter(|&b| b < 32)
        .ok_or(DISP_E_BADINDEX)?;
    if is_put {
        let enabled = match args.get(1).ok_or(DISP_E_BADPARAMCOUNT)? {
            ComArg::Bool(b) => *b,
            ComArg::Int(n) => *n != 0,
            _ => return Err(DISP_E_TYPEMISMATCH),
        };
        if enabled {
            st.modes |= 1u32 << bit;
        } else {
            st.modes &= !(1u32 << bit);
        }
        Ok(VARIANT::new_empty())
    } else {
        Ok(VARIANT::new_bool((st.modes & (1u32 << bit)) != 0))
    }
}

/// Evaluates `Session.FormatRecord(recordDispatch)` against `SessionState`.
fn invoke_session_format_record(st: &SessionState, args: &[ComArg]) -> Result<VARIANT, HRESULT> {
    let disp = args
        .first()
        .and_then(ComArg::as_dispatch)
        .filter(|p| !p.is_null())
        .ok_or(DISP_E_TYPEMISMATCH)?;
    // SAFETY: `resolve_com_class` verifies `disp` is a genuine `RecordCOM` allocation.
    if unsafe { resolve_com_class(disp) } != Some(ComClassKind::Record) {
        return Err(DISP_E_TYPEMISMATCH);
    }
    // SAFETY: Verified `disp` is a live `RecordCOM` above.
    let rec = unsafe { (&*(disp.cast::<RecordCOM>())).snapshot() };
    let tmpl = match rec.get(0) {
        Some(FieldValue::String(s)) => s.clone(),
        _ => String::new(),
    };
    let mut fctx = msi::execution::FormatContext::default();
    for (k, v) in st.context.properties() {
        fctx.properties.insert(k.clone(), v.clone());
    }
    let formatted = msi::execution::format_record(&tmpl, &rec, &fctx).unwrap_or_default();
    Ok(VARIANT::new_bstr(&formatted))
}

impl SessionCOM {
    /// Official `IID_Session` (`{000C109E-0000-0000-C000-000000000046}`).
    pub const IID: GUID = GUID::new(
        0x000c_109e,
        0x0000,
        0x0000,
        [0xc0, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x46],
    );

    /// Per-interface `(name, DISPID)` lookup table for `Session`.
    const DISPID_TABLE: &[(&str, DISPID)] = &[
        ("Installer", 1),
        ("Property", 2),
        ("Language", 3),
        ("Mode", 4),
        ("Database", 5),
        ("SourcePath", 6),
        ("TargetPath", 7),
        ("DoAction", 8),
        ("Sequence", 9),
        ("EvaluateCondition", 10),
        ("FormatRecord", 11),
        ("Message", 12),
        ("FeatureCurrentState", 13),
        ("FeatureRequestState", 14),
        ("FeatureValidStates", 15),
        ("FeatureCost", 16),
        ("ComponentCurrentState", 17),
        ("ComponentRequestState", 18),
        ("SetInstallLevel", 19),
    ];

    /// Constructs a [`SessionCOM`] bound to `db`.
    ///
    /// # Arguments
    ///
    /// * `db` - Initial [`LinkedDatabase`].
    ///
    /// # Returns
    ///
    /// Newly initialized [`SessionCOM`].
    #[must_use]
    pub fn from_database(db: LinkedDatabase) -> Self {
        let context = db.to_evaluation_context();
        Self {
            header: ComDispatchHeader::new(&raw const SESSION_VTBL, ComClassKind::Session),
            state: Mutex::new(SessionState {
                db: Arc::new(Mutex::new(db)),
                context,
                language: 1033,
                modes: 0,
                install_level: 1,
            }),
        }
    }

    /// Allocates a heap-backed [`SessionCOM`] and returns its `*mut IDispatch` pointer.
    ///
    /// # Arguments
    ///
    /// * `db` - Initial [`LinkedDatabase`].
    ///
    /// # Returns
    ///
    /// Heap-allocated `*mut IDispatch` with initial `ref_count == 1`.
    #[must_use]
    pub fn new_dispatch(db: LinkedDatabase) -> *mut IDispatch {
        crate::com::dll::increment_com_object_count();
        Box::into_raw(Box::new(Self::from_database(db))).cast::<IDispatch>()
    }

    /// Resolves a `Session` member name to its official `DISPID`.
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

    /// Invokes a resolved `DISPID` member on this [`SessionCOM`] instance.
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
    /// Returns `DISP_E_BADPARAMCOUNT`, `DISP_E_BADINDEX`, `DISP_E_TYPEMISMATCH`, or `DISP_E_MEMBERNOTFOUND`.
    pub fn invoke_member(
        &self,
        disp_id: DISPID,
        flags: u16,
        args: &[ComArg],
    ) -> Result<VARIANT, HRESULT> {
        let mut st = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        let is_put = (flags & DISPATCH_PROPERTYPUT) != 0;
        if is_put && !matches!(disp_id, 2 | 3 | 4 | 7) {
            return Err(DISP_E_MEMBERNOTFOUND);
        }

        match disp_id {
            1 => Ok(VARIANT::new_dispatch(InstallerCOM::new_dispatch())),
            2 | 7 => {
                let key = args
                    .first()
                    .and_then(ComArg::as_string)
                    .filter(|s| !s.is_empty())
                    .ok_or(DISP_E_BADPARAMCOUNT)?;
                if is_put {
                    let val = args
                        .get(1)
                        .and_then(ComArg::as_string)
                        .ok_or(DISP_E_BADPARAMCOUNT)?;
                    st.context.set_property(&key, &val);
                    if disp_id == 2 {
                        st.db
                            .lock()
                            .unwrap_or_else(PoisonError::into_inner)
                            .set_property_value(&key, &val);
                    }
                    Ok(VARIANT::new_empty())
                } else {
                    Ok(VARIANT::new_bstr(
                        st.context.get_property(&key).unwrap_or(""),
                    ))
                }
            }
            3 => {
                if is_put {
                    st.language = args
                        .first()
                        .and_then(ComArg::as_i32)
                        .ok_or(DISP_E_TYPEMISMATCH)?;
                    Ok(VARIANT::new_empty())
                } else {
                    Ok(VARIANT::new_i4(st.language))
                }
            }
            4 => invoke_session_mode(&mut st, is_put, args),
            5 => Ok(VARIANT::new_dispatch(DatabaseCOM::new_dispatch(
                Arc::clone(&st.db),
                0,
            ))),
            8 => {
                let action = args
                    .first()
                    .and_then(ComArg::as_string)
                    .filter(|s| !s.is_empty())
                    .ok_or(DISP_E_BADPARAMCOUNT)?;
                let db_snapshot = st.db.lock().unwrap_or_else(PoisonError::into_inner).clone();
                let mut txn =
                    Transaction::new(db_snapshot, st.context.clone(), DiskCostEngine::new());
                let ok = ActionDispatcher::new(&mut txn)
                    .dispatch_action(&action)
                    .is_ok();
                st.context = txn.context().clone();
                Ok(VARIANT::new_i4(if ok { 1 } else { 3 }))
            }
            10 => {
                let cond = args
                    .first()
                    .and_then(ComArg::as_string)
                    .ok_or(DISP_E_BADPARAMCOUNT)?;
                let code = if cond.trim().is_empty() {
                    MSICONDITION_NONE
                } else {
                    match st.context.evaluate_condition(&cond) {
                        Ok(true) => MSICONDITION_TRUE,
                        Ok(false) => MSICONDITION_FALSE,
                        Err(_) => MSICONDITION_ERROR,
                    }
                };
                Ok(VARIANT::new_i4(i32::try_from(code).unwrap_or(3)))
            }
            11 => invoke_session_format_record(&st, args),
            19 => {
                let lvl = args
                    .first()
                    .and_then(ComArg::as_i32)
                    .filter(|&n| n >= 0)
                    .ok_or(DISP_E_BADPARAMCOUNT)?;
                st.install_level = if lvl == 0 { 1 } else { lvl };
                let s = st.install_level.to_string();
                st.context.set_property("INSTALLLEVEL", &s);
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
    use crate::com::variant::decode_bstr;
    use msi::database::tables::record::Record;
    use std::ptr;

    /// Verifies `SessionCOM` properties, target paths, language, and boolean/integer mode flags.
    #[test]
    fn test_session_com_properties_and_modes() {
        let _com_guard = crate::com::dll::COM_TEST_LOCK
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let sess = SessionCOM::from_database(LinkedDatabase::default());
        assert_eq!(SessionCOM::disp_id_of_name("Property"), Some(2));
        assert_eq!(SessionCOM::disp_id_of_name("CreateRecord"), None);

        assert!(sess
            .invoke_member(
                2,
                DISPATCH_PROPERTYPUT,
                &[
                    ComArg::Str("INSTALLDIR".to_string()),
                    ComArg::Str(r"C:\App".to_string())
                ]
            )
            .is_ok());
        assert!(sess
            .invoke_member(
                7,
                DISPATCH_PROPERTYPUT,
                &[
                    ComArg::Str("TARGETDIR".to_string()),
                    ComArg::Str(r"C:\Root".to_string())
                ]
            )
            .is_ok());
        let mut prop_v = sess
            .invoke_member(
                2,
                DISPATCH_PROPERTYGET,
                &[ComArg::Str("INSTALLDIR".to_string())],
            )
            .unwrap_or(VARIANT::new_empty());
        let mut miss_v = sess
            .invoke_member(
                2,
                DISPATCH_PROPERTYGET,
                &[ComArg::Str("MISSING".to_string())],
            )
            .unwrap_or(VARIANT::new_empty());
        // SAFETY: `prop_v` and `miss_v` own valid `BSTR` pointers.
        unsafe {
            assert_eq!(
                decode_bstr(prop_v.as_bstr().unwrap_or(ptr::null_mut())),
                r"C:\App"
            );
            assert_eq!(decode_bstr(miss_v.as_bstr().unwrap_or(ptr::null_mut())), "");
            prop_v.clear();
            miss_v.clear();
        }

        assert!(sess
            .invoke_member(3, DISPATCH_PROPERTYPUT, &[ComArg::Int(1036)])
            .is_ok());
        assert_eq!(
            sess.invoke_member(3, DISPATCH_PROPERTYGET, &[])
                .ok()
                .and_then(|v| v.as_i4()),
            Some(1036)
        );
        assert_eq!(
            sess.invoke_member(3, DISPATCH_PROPERTYPUT, &[ComArg::Empty]),
            Err(DISP_E_TYPEMISMATCH)
        );

        assert!(sess
            .invoke_member(
                4,
                DISPATCH_PROPERTYPUT,
                &[ComArg::Int(2), ComArg::Bool(true)]
            )
            .is_ok());
        assert_eq!(
            sess.invoke_member(4, DISPATCH_PROPERTYGET, &[ComArg::Int(2)])
                .ok()
                .and_then(|v| v.as_bool()),
            Some(true)
        );
        assert!(sess
            .invoke_member(4, DISPATCH_PROPERTYPUT, &[ComArg::Int(2), ComArg::Int(0)])
            .is_ok());
        assert_eq!(
            sess.invoke_member(4, DISPATCH_PROPERTYGET, &[ComArg::Int(2)])
                .ok()
                .and_then(|v| v.as_bool()),
            Some(false)
        );
        assert_eq!(
            sess.invoke_member(4, DISPATCH_PROPERTYGET, &[ComArg::Int(32)]),
            Err(DISP_E_BADINDEX)
        );
        assert_eq!(
            sess.invoke_member(4, DISPATCH_PROPERTYPUT, &[ComArg::Int(2)]),
            Err(DISP_E_BADPARAMCOUNT)
        );
        assert_eq!(
            sess.invoke_member(
                4,
                DISPATCH_PROPERTYPUT,
                &[ComArg::Int(2), ComArg::Str("bad".to_string())]
            ),
            Err(DISP_E_TYPEMISMATCH)
        );
    }

    /// Verifies `SessionCOM` conditions, `FormatRecord`, actions, `SetInstallLevel`, and error branches.
    #[test]
    fn test_session_com_evaluation_and_actions() {
        let _com_guard = crate::com::dll::COM_TEST_LOCK
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let sess = SessionCOM::from_database(LinkedDatabase::default());
        assert!(sess
            .invoke_member(
                2,
                DISPATCH_PROPERTYPUT,
                &[
                    ComArg::Str("INSTALLDIR".to_string()),
                    ComArg::Str(r"C:\App".to_string()),
                ],
            )
            .is_ok());

        assert_eq!(
            sess.invoke_member(
                10,
                DISPATCH_METHOD,
                &[ComArg::Str(r#"INSTALLDIR = "C:\App""#.to_string())]
            )
            .ok()
            .and_then(|v| v.as_i4()),
            Some(1)
        );
        assert_eq!(
            sess.invoke_member(
                10,
                DISPATCH_METHOD,
                &[ComArg::Str(r#"INSTALLDIR = "Other""#.to_string())]
            )
            .ok()
            .and_then(|v| v.as_i4()),
            Some(0)
        );
        assert_eq!(
            sess.invoke_member(10, DISPATCH_METHOD, &[ComArg::Str(String::new())])
                .ok()
                .and_then(|v| v.as_i4()),
            Some(2)
        );
        assert_eq!(
            sess.invoke_member(10, DISPATCH_METHOD, &[ComArg::Str("(((".to_string())])
                .ok()
                .and_then(|v| v.as_i4()),
            Some(3)
        );

        let rec_disp = RecordCOM::new_dispatch(Record::with_fields(vec![FieldValue::String(
            "Dir=[INSTALLDIR]".to_string(),
        )]));
        let rec_null = RecordCOM::new_dispatch(Record::with_fields(vec![FieldValue::Null]));
        let mut fmt_v = sess
            .invoke_member(11, DISPATCH_METHOD, &[ComArg::Dispatch(rec_disp)])
            .unwrap_or(VARIANT::new_empty());
        let mut fmt_null = sess
            .invoke_member(11, DISPATCH_METHOD, &[ComArg::Dispatch(rec_null)])
            .unwrap_or(VARIANT::new_empty());
        let mut inst_v = sess
            .invoke_member(1, DISPATCH_PROPERTYGET, &[])
            .unwrap_or(VARIANT::new_empty());
        let mut db_v = sess
            .invoke_member(5, DISPATCH_PROPERTYGET, &[])
            .unwrap_or(VARIANT::new_empty());
        // Check `FormatRecord` rejecting non-Record COM class (`InstallerCOM`) and null pointer!
        assert_eq!(
            sess.invoke_member(
                11,
                DISPATCH_METHOD,
                &[ComArg::Dispatch(
                    inst_v.as_dispatch().unwrap_or(ptr::null_mut())
                )]
            ),
            Err(DISP_E_TYPEMISMATCH)
        );
        assert_eq!(
            sess.invoke_member(11, DISPATCH_METHOD, &[ComArg::Dispatch(ptr::null_mut())]),
            Err(DISP_E_TYPEMISMATCH)
        );

        let mut rh1 = VARIANT::new_dispatch(rec_disp);
        let mut rh2 = VARIANT::new_dispatch(rec_null);
        // SAFETY: Clearing all owned `BSTR` and `IDispatch` `VARIANT`s allocated above.
        unsafe {
            assert_eq!(
                decode_bstr(fmt_v.as_bstr().unwrap_or(ptr::null_mut())),
                r"Dir=C:\App"
            );
            fmt_v.clear();
            fmt_null.clear();
            rh1.clear();
            rh2.clear();
            inst_v.clear();
            db_v.clear();
        }
    }

    /// Verifies `SessionCOM` `DoAction`, `SetInstallLevel`, and error branches.
    #[test]
    fn test_session_com_actions_and_errors() {
        let _com_guard = crate::com::dll::COM_TEST_LOCK
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let mut db = LinkedDatabase::default();
        db.tables.insert(
            "CustomAction".to_string(),
            vec![Record::with_fields(vec![
                FieldValue::String("FailAction".to_string()),
                FieldValue::Short(19),
                FieldValue::Null,
                FieldValue::String("Fatal test error".to_string()),
            ])],
        );
        let sess = SessionCOM::from_database(db);
        assert_eq!(
            sess.invoke_member(
                8,
                DISPATCH_METHOD,
                &[ComArg::Str("CostInitialize".to_string())]
            )
            .ok()
            .and_then(|v| v.as_i4()),
            Some(1)
        );
        assert_eq!(
            sess.invoke_member(8, DISPATCH_METHOD, &[ComArg::Str("FailAction".to_string())])
                .ok()
                .and_then(|v| v.as_i4()),
            Some(3)
        );
        assert!(sess
            .invoke_member(19, DISPATCH_METHOD, &[ComArg::Int(0)])
            .is_ok());
        assert!(sess
            .invoke_member(19, DISPATCH_METHOD, &[ComArg::Int(100)])
            .is_ok());
        assert_eq!(
            sess.invoke_member(19, DISPATCH_METHOD, &[ComArg::Int(-1)]),
            Err(DISP_E_BADPARAMCOUNT)
        );
        assert_eq!(
            sess.invoke_member(2, DISPATCH_PROPERTYPUT, &[ComArg::Str("K".to_string())]),
            Err(DISP_E_BADPARAMCOUNT)
        );
        assert_eq!(
            sess.invoke_member(8, DISPATCH_METHOD, &[ComArg::Str(String::new())]),
            Err(DISP_E_BADPARAMCOUNT)
        );
        assert_eq!(
            sess.invoke_member(10, DISPATCH_METHOD, &[ComArg::Dispatch(ptr::null_mut())]),
            Err(DISP_E_BADPARAMCOUNT)
        );
        assert_eq!(
            sess.invoke_member(1, DISPATCH_PROPERTYPUT, &[]),
            Err(DISP_E_MEMBERNOTFOUND)
        );
        assert_eq!(
            sess.invoke_member(99, DISPATCH_METHOD, &[]),
            Err(DISP_E_MEMBERNOTFOUND)
        );
    }
}
