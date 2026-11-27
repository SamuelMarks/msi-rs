//! Unit tests for `CustomActionDefinition` bitflags, UTF-16 buffer helpers, and `Msi*` C-API shims.

use super::super::session_api::{utf16_ptr_to_string, write_utf16_buffer};
use super::super::*;
use super::c_utf16;
use crate::database::tables::record::{FieldValue, Record, MSI_NULL_INTEGER_32};
use crate::error::Result;
use crate::execution::properties::EvaluationContext;
use crate::wix::linker::LinkedDatabase;

/// Verifies custom action source type and execution mode bitmask parsing.
#[test]
fn test_custom_action_definition_parsing() -> Result<()> {
    let ca_dll = CustomActionDefinition::parse("CADll", 0x0001, "MyDll", "MyFn")?;
    crate::check_eq!(ca_dll.source_type(), CustomActionSourceType::Dll);
    crate::check_eq!(
        ca_dll.execution_mode(),
        CustomActionExecutionMode::Synchronous
    );
    crate::check_eq!(ca_dll.in_script(), InScriptMode::Immediate);
    crate::check!(!ca_dll.no_impersonate());

    let ca_exe_def = CustomActionDefinition::parse(
        "CAExe",
        MSIDB_CUSTOM_ACTION_TYPE_EXE
            | MSIDB_CUSTOM_ACTION_TYPE_IN_SCRIPT
            | MSIDB_CUSTOM_ACTION_TYPE_NO_IMPERSONATE,
        "MyExe",
        "/install",
    )?;
    crate::check_eq!(ca_exe_def.source_type(), CustomActionSourceType::Exe);
    crate::check_eq!(ca_exe_def.in_script(), InScriptMode::Deferred);
    crate::check!(ca_exe_def.no_impersonate());

    let ca_rb = CustomActionDefinition::parse(
        "CARollback",
        MSIDB_CUSTOM_ACTION_TYPE_DLL | MSIDB_CUSTOM_ACTION_TYPE_ROLLBACK,
        "MyDll",
        "RollbackFn",
    )?;
    crate::check_eq!(ca_rb.in_script(), InScriptMode::Rollback);

    let ca_commit = CustomActionDefinition::parse(
        "CACommit",
        MSIDB_CUSTOM_ACTION_TYPE_DLL | MSIDB_CUSTOM_ACTION_TYPE_COMMIT,
        "MyDll",
        "CommitFn",
    )?;
    crate::check_eq!(ca_commit.in_script(), InScriptMode::Commit);

    let ca_text = CustomActionDefinition::parse(
        "CAText",
        MSIDB_CUSTOM_ACTION_TYPE_TEXT_DATA | MSIDB_CUSTOM_ACTION_TYPE_CONTINUE,
        "TARGET_PROP",
        "[SOURCE_PROP]",
    )?;
    crate::check_eq!(ca_text.source_type(), CustomActionSourceType::TextData);
    crate::check_eq!(
        ca_text.execution_mode(),
        CustomActionExecutionMode::Continue
    );

    let ca_js = CustomActionDefinition::parse(
        "CAJS",
        MSIDB_CUSTOM_ACTION_TYPE_JSCRIPT | MSIDB_CUSTOM_ACTION_TYPE_ASYNC,
        "ScriptKey",
        "RunScript",
    )?;
    crate::check_eq!(ca_js.source_type(), CustomActionSourceType::JScript);
    crate::check_eq!(ca_js.execution_mode(), CustomActionExecutionMode::Async);

    for (raw, expected) in [
        (
            MSIDB_CUSTOM_ACTION_TYPE_VBSCRIPT,
            CustomActionSourceType::VBScript,
        ),
        (
            MSIDB_CUSTOM_ACTION_TYPE_INSTALLED_DLL,
            CustomActionSourceType::InstalledDll,
        ),
        (
            MSIDB_CUSTOM_ACTION_TYPE_INSTALLED_EXE,
            CustomActionSourceType::InstalledExe,
        ),
        (
            MSIDB_CUSTOM_ACTION_TYPE_DIRECTORY,
            CustomActionSourceType::Directory,
        ),
        (
            MSIDB_CUSTOM_ACTION_TYPE_PROPERTY,
            CustomActionSourceType::Property,
        ),
    ] {
        crate::check_eq!(CustomActionSourceType::from_raw(raw), Ok(expected));
    }
    crate::check!(CustomActionSourceType::from_raw(0x002F).is_err());
    Ok(())
}

/// Verifies all accessors and predicate methods on `CustomActionDefinition` and related enums.
#[test]
fn test_custom_action_definition_accessors_and_modes() -> Result<()> {
    let raw_flags = MSIDB_CUSTOM_ACTION_TYPE_DLL
        | MSIDB_CUSTOM_ACTION_TYPE_CONTINUE
        | MSIDB_CUSTOM_ACTION_TYPE_FIRST_SEQUENCE
        | MSIDB_CUSTOM_ACTION_TYPE_NO_IMPERSONATE;
    let ca = CustomActionDefinition::parse("ActionFull", raw_flags, "SrcKey", "TargetFn")?;

    crate::check_eq!(ca.name(), "ActionFull");
    crate::check_eq!(ca.raw_type(), raw_flags);
    crate::check_eq!(ca.source_type(), CustomActionSourceType::Dll);
    crate::check_eq!(ca.execution_mode(), CustomActionExecutionMode::Continue);
    crate::check_eq!(ca.in_script(), InScriptMode::Immediate);
    crate::check!(ca.first_sequence());
    crate::check!(!ca.once_per_process());
    crate::check!(!ca.client_repeat());
    crate::check!(ca.no_impersonate());
    crate::check_eq!(ca.source(), "SrcKey");
    crate::check_eq!(ca.target(), "TargetFn");

    let ca_once = CustomActionDefinition::parse(
        "ActionOnce",
        MSIDB_CUSTOM_ACTION_TYPE_EXE | MSIDB_CUSTOM_ACTION_TYPE_ONCE_PER_PROCESS,
        "SrcExe",
        "RunExe",
    )?;
    crate::check!(!ca_once.first_sequence());
    crate::check!(ca_once.once_per_process());
    crate::check!(!ca_once.client_repeat());

    let ca_repeat = CustomActionDefinition::parse(
        "ActionRepeat",
        MSIDB_CUSTOM_ACTION_TYPE_TEXT_DATA | MSIDB_CUSTOM_ACTION_TYPE_CLIENT_REPEAT,
        "PropName",
        "PropVal",
    )?;
    crate::check!(!ca_repeat.first_sequence());
    crate::check!(!ca_repeat.once_per_process());
    crate::check!(ca_repeat.client_repeat());

    crate::check!(!CustomActionExecutionMode::Synchronous.is_async());
    crate::check!(!CustomActionExecutionMode::Synchronous.is_continue());
    crate::check!(CustomActionExecutionMode::Continue.is_async());
    crate::check!(CustomActionExecutionMode::Continue.is_continue());
    crate::check!(CustomActionExecutionMode::Async.is_async());
    crate::check!(!CustomActionExecutionMode::Async.is_continue());
    crate::check_eq!(
        CustomActionExecutionMode::default(),
        CustomActionExecutionMode::Synchronous
    );
    crate::check_eq!(InScriptMode::default(), InScriptMode::Immediate);
    Ok(())
}

/// Verifies UTF-16 pointer conversion and buffer truncation helpers directly.
#[test]
fn test_utf16_helpers_and_buffer_edge_cases() {
    // SAFETY: utf16_ptr_to_string safely validates null pointers.
    unsafe {
        assert!(utf16_ptr_to_string(std::ptr::null()).is_none());
    }

    // SAFETY: Exercising write_utf16_buffer pointer validations and truncation behavior with stack buffers.
    unsafe {
        assert_eq!(
            write_utf16_buffer("Test", std::ptr::null_mut(), std::ptr::null_mut()),
            ERROR_INVALID_PARAMETER
        );

        let mut cch: u32 = 0;
        assert_eq!(
            write_utf16_buffer("Test", std::ptr::null_mut(), &raw mut cch),
            ERROR_SUCCESS
        );
        assert_eq!(cch, 4);

        let mut buf = [0u16; 16];
        let mut cch_zero: u32 = 0;
        assert_eq!(
            write_utf16_buffer("LongString", buf.as_mut_ptr(), &raw mut cch_zero),
            ERROR_MORE_DATA
        );
        assert_eq!(cch_zero, 10);

        let mut cch_small: u32 = 4;
        assert_eq!(
            write_utf16_buffer("LongString", buf.as_mut_ptr(), &raw mut cch_small),
            ERROR_MORE_DATA
        );
        assert_eq!(cch_small, 10);
        assert_eq!(String::from_utf16_lossy(&buf[..3]), "Lon");
        assert_eq!(buf[3], 0);
    }
}

/// Exercises `MsiCreateRecord`, `MsiRecordSetStringW`, `MsiRecordGetStringW`, `MsiRecordSetInteger`, and `MsiProcessMessage`.
///
/// # Arguments
///
/// * `h_install` - Active session raw handle.
///
/// # Returns
///
/// Allocated record handle to be closed by the caller.
///
/// # Safety
///
/// `h_install` must be a valid session handle allocated in the shared handle table.
unsafe fn verify_record_and_message_shims(h_install: RawMsiHandle) -> RawMsiHandle {
    // SAFETY: `h_install` is a valid session handle and all UTF-16 slices/buffers are stack-allocated and NUL-terminated.
    unsafe {
        let h_record = MsiCreateRecord(3);
        assert!(!h_record.is_null());
        let rec_str_utf16 = c_utf16("RecordFieldContent");
        assert_eq!(
            MsiRecordSetStringW(h_record, 1, rec_str_utf16.as_ptr()),
            ERROR_SUCCESS
        );

        let mut rec_buf = [0u16; 64];
        let mut rec_cch: u32 = 64;
        assert_eq!(
            MsiRecordGetStringW(h_record, 1, rec_buf.as_mut_ptr(), &raw mut rec_cch),
            ERROR_SUCCESS
        );
        assert_eq!(
            String::from_utf16_lossy(rec_buf.get(..rec_cch as usize).unwrap_or_default()),
            "RecordFieldContent"
        );

        assert_eq!(MsiRecordSetInteger(h_record, 2, 42), ERROR_SUCCESS);
        assert_eq!(MsiRecordGetInteger(h_record, 2), 42);

        let msg0_utf16 = c_utf16("RecordMessageTemplate");
        assert_eq!(
            MsiRecordSetStringW(h_record, 0, msg0_utf16.as_ptr()),
            ERROR_SUCCESS
        );
        assert_eq!(MsiProcessMessage(h_install, 1, h_record), 1);
        h_record
    }
}

/// Verifies MSI C API shims: `MsiGetPropertyW`, `MsiSetPropertyW`, `MsiEvaluateConditionW`, and `MsiGetActiveDatabase`.
#[test]
fn test_msi_api_c_shims() -> Result<()> {
    let mut session = InstallSession::default();
    session.context.set_property("MY_PROP", "InitialValue");
    session.database = Some(LinkedDatabase::new()?);

    // SAFETY: C API shims are exercised in tests with valid handles and stack-allocated UTF-16 buffers.
    unsafe {
        let h_install = alloc_raw_handle(MsiObject::Session(Box::new(session)));
        let prop_name_utf16 = c_utf16("MY_PROP");
        let mut buf = [0u16; 64];
        let mut cch: u32 = 64;

        crate::check_eq!(
            MsiGetPropertyW(
                h_install,
                prop_name_utf16.as_ptr(),
                buf.as_mut_ptr(),
                &raw mut cch
            ),
            ERROR_SUCCESS
        );
        crate::check_eq!(
            String::from_utf16_lossy(buf.get(..cch as usize).unwrap_or_default()),
            "InitialValue"
        );

        let new_val_utf16 = c_utf16("UpdatedValue");
        crate::check_eq!(
            MsiSetPropertyW(h_install, prop_name_utf16.as_ptr(), new_val_utf16.as_ptr()),
            ERROR_SUCCESS
        );

        cch = 64;
        crate::check_eq!(
            MsiGetPropertyW(
                h_install,
                prop_name_utf16.as_ptr(),
                buf.as_mut_ptr(),
                &raw mut cch
            ),
            ERROR_SUCCESS
        );
        crate::check_eq!(
            String::from_utf16_lossy(buf.get(..cch as usize).unwrap_or_default()),
            "UpdatedValue"
        );

        let h_record = verify_record_and_message_shims(h_install);

        let act_utf16 = c_utf16("InstallFiles");
        crate::check_eq!(MsiDoActionW(h_install, act_utf16.as_ptr()), ERROR_SUCCESS);

        let cond_true_utf16 = c_utf16(r#"MY_PROP = "UpdatedValue""#);
        crate::check_eq!(
            MsiEvaluateConditionW(h_install, cond_true_utf16.as_ptr()),
            MSICONDITION_TRUE
        );
        let cond_false_utf16 = c_utf16(r#"MY_PROP = "OldValue""#);
        crate::check_eq!(
            MsiEvaluateConditionW(h_install, cond_false_utf16.as_ptr()),
            MSICONDITION_FALSE
        );
        let cond_empty_utf16 = c_utf16("");
        crate::check_eq!(
            MsiEvaluateConditionW(h_install, cond_empty_utf16.as_ptr()),
            MSICONDITION_NONE
        );

        let h_db = MsiGetActiveDatabase(h_install);
        crate::check!(!h_db.is_null());
        crate::check_eq!(
            MsiSetPropertyW(h_db, prop_name_utf16.as_ptr(), new_val_utf16.as_ptr()),
            ERROR_SUCCESS
        );
        cch = 64;
        crate::check_eq!(
            MsiGetPropertyW(
                h_db,
                prop_name_utf16.as_ptr(),
                buf.as_mut_ptr(),
                &raw mut cch
            ),
            ERROR_SUCCESS
        );
        let h_db_clone = MsiGetActiveDatabase(h_db);
        crate::check!(!h_db_clone.is_null());
        crate::check_eq!(MsiCloseHandle(h_db_clone), ERROR_SUCCESS);
        crate::check_eq!(MsiCloseHandle(h_db), ERROR_SUCCESS);
        crate::check_eq!(MsiCloseHandle(h_record), ERROR_SUCCESS);
        crate::check_eq!(MsiCloseHandle(h_install), ERROR_SUCCESS);
        crate::check_eq!(
            MsiCloseHandle(RawMsiHandle::from_raw(999_999)),
            ERROR_INVALID_HANDLE
        );
    }
    Ok(())
}

/// Verifies invalid handles, null pointers, and wrong handle kinds on property/message C-API shims.
#[test]
fn test_msi_api_c_shims_property_and_message_errors() {
    let local_ht = crate::execution::handles::HandleTable::new();
    assert!(!local_ht.close(RawMsiHandle::from_raw(99_999)));

    // SAFETY: Exercising C API shims with null/invalid handles and corner-case stack buffers.
    unsafe {
        let session = InstallSession {
            context: EvaluationContext::new(),
            database: None,
            messages: Vec::new(),
        };
        let h_install = alloc_raw_handle(MsiObject::Session(Box::new(session)));
        let bogus = RawMsiHandle::from_raw(999_999);
        let prop_utf16 = c_utf16("NONEXISTENT");
        let mut cch: u32 = 16;
        let mut buf = [0u16; 16];

        assert_eq!(
            MsiGetPropertyW(
                h_install,
                std::ptr::null(),
                std::ptr::null_mut(),
                std::ptr::null_mut()
            ),
            ERROR_INVALID_PARAMETER
        );
        assert_eq!(
            MsiGetPropertyW(bogus, prop_utf16.as_ptr(), buf.as_mut_ptr(), &raw mut cch),
            ERROR_INVALID_HANDLE
        );
        assert_eq!(
            MsiGetPropertyW(
                h_install,
                prop_utf16.as_ptr(),
                buf.as_mut_ptr(),
                &raw mut cch
            ),
            ERROR_SUCCESS
        );
        assert_eq!(cch, 0);

        assert_eq!(
            MsiSetPropertyW(h_install, std::ptr::null(), std::ptr::null()),
            ERROR_INVALID_PARAMETER
        );
        assert_eq!(
            MsiSetPropertyW(bogus, prop_utf16.as_ptr(), std::ptr::null()),
            ERROR_INVALID_HANDLE
        );
        assert_eq!(
            MsiSetPropertyW(h_install, prop_utf16.as_ptr(), std::ptr::null()),
            ERROR_SUCCESS
        );

        assert_eq!(MsiProcessMessage(bogus, 1, RawMsiHandle::NULL), 0);
        let h_rec_empty = MsiCreateRecord(1);
        assert_eq!(MsiProcessMessage(h_install, 1, h_rec_empty), 1);
        assert_eq!(MsiProcessMessage(h_install, 1, bogus), 1);
        assert_eq!(MsiRecordSetInteger(h_rec_empty, 0, 100), ERROR_SUCCESS);
        assert_eq!(MsiProcessMessage(h_install, 1, h_rec_empty), 1);
        assert_eq!(MsiProcessMessage(bogus, 1, h_rec_empty), 0);
        assert_eq!(MsiProcessMessage(h_rec_empty, 1, h_install), 0);
        assert_eq!(
            MsiGetPropertyW(
                h_rec_empty,
                prop_utf16.as_ptr(),
                buf.as_mut_ptr(),
                &raw mut cch
            ),
            ERROR_INVALID_HANDLE
        );
        assert_eq!(
            MsiSetPropertyW(h_rec_empty, prop_utf16.as_ptr(), std::ptr::null()),
            ERROR_INVALID_HANDLE
        );

        assert_eq!(MsiCloseHandle(h_rec_empty), ERROR_SUCCESS);
        assert_eq!(MsiCloseHandle(h_install), ERROR_SUCCESS);
    }
}

/// Verifies record, condition, action, database, and unpaired UTF-16 surrogate error paths on C-API shims.
#[test]
fn test_msi_api_c_shims_record_and_condition_errors() {
    // SAFETY: Exercising record and condition C API shims with valid/invalid handles and buffers.
    unsafe {
        let h_install = alloc_raw_handle(MsiObject::Session(Box::default()));
        let h_rec_empty = MsiCreateRecord(1);
        let bogus = RawMsiHandle::from_raw(999_999);
        let prop_utf16 = c_utf16("NONEXISTENT");
        let mut buf = [0u16; 16];
        let mut get_cch: u32 = 16;

        assert_eq!(
            MsiRecordSetStringW(bogus, 1, std::ptr::null()),
            ERROR_INVALID_HANDLE
        );
        assert_eq!(
            MsiRecordSetStringW(h_install, 1, std::ptr::null()),
            ERROR_INVALID_HANDLE
        );
        assert_eq!(
            MsiRecordSetStringW(h_rec_empty, 1, std::ptr::null()),
            ERROR_SUCCESS
        );
        assert_eq!(
            MsiRecordSetStringW(h_rec_empty, 10, prop_utf16.as_ptr()),
            ERROR_SUCCESS
        );

        assert_eq!(
            MsiRecordGetStringW(bogus, 1, std::ptr::null_mut(), &raw mut get_cch),
            ERROR_INVALID_HANDLE
        );
        assert_eq!(
            MsiRecordGetStringW(h_install, 1, std::ptr::null_mut(), &raw mut get_cch),
            ERROR_INVALID_HANDLE
        );
        assert_eq!(
            MsiRecordGetStringW(h_rec_empty, 2, buf.as_mut_ptr(), &raw mut get_cch),
            ERROR_SUCCESS
        );

        assert_eq!(MsiRecordSetInteger(bogus, 1, 5), ERROR_INVALID_HANDLE);
        assert_eq!(MsiRecordSetInteger(h_install, 1, 5), ERROR_INVALID_HANDLE);
        assert_eq!(
            MsiRecordSetInteger(h_rec_empty, 1, MSI_NULL_INTEGER_32),
            ERROR_SUCCESS
        );
        assert_eq!(MsiRecordSetInteger(h_rec_empty, 12, 99), ERROR_SUCCESS);
        assert_eq!(MsiRecordGetInteger(bogus, 1), MSI_NULL_INTEGER_32);
        assert_eq!(MsiRecordGetInteger(h_install, 1), MSI_NULL_INTEGER_32);
        assert_eq!(MsiRecordGetInteger(h_rec_empty, 1), MSI_NULL_INTEGER_32);
        assert_eq!(MsiRecordGetInteger(h_rec_empty, 10), MSI_NULL_INTEGER_32);
        with_handle_mut(h_rec_empty, |obj| {
            if let Some(rec) = obj.as_record_mut() {
                let mut fields = rec.inner.fields().to_vec();
                fields.push(FieldValue::Short(77));
                rec.inner = Record::with_fields(fields);
            }
        });
        assert_eq!(MsiRecordGetInteger(h_rec_empty, 13), 77);

        let invalid_utf16 = [0xD800u16, 0u16];
        assert_eq!(
            MsiSetPropertyW(h_install, prop_utf16.as_ptr(), invalid_utf16.as_ptr()),
            ERROR_INVALID_PARAMETER
        );
        assert_eq!(
            MsiRecordSetStringW(h_rec_empty, 1, invalid_utf16.as_ptr()),
            ERROR_INVALID_PARAMETER
        );

        assert_eq!(
            MsiDoActionW(h_install, std::ptr::null()),
            ERROR_INVALID_PARAMETER
        );
        assert_eq!(
            MsiDoActionW(bogus, prop_utf16.as_ptr()),
            ERROR_INVALID_HANDLE
        );
        assert_eq!(
            MsiDoActionW(h_rec_empty, prop_utf16.as_ptr()),
            ERROR_INVALID_HANDLE
        );

        assert_eq!(
            MsiEvaluateConditionW(h_install, std::ptr::null()),
            MSICONDITION_ERROR
        );
        assert_eq!(
            MsiEvaluateConditionW(bogus, prop_utf16.as_ptr()),
            MSICONDITION_ERROR
        );
        assert_eq!(
            MsiEvaluateConditionW(h_rec_empty, prop_utf16.as_ptr()),
            MSICONDITION_ERROR
        );
        let bad_syntax_utf16 = c_utf16("=== INVALID CONDITION ===");
        assert_eq!(
            MsiEvaluateConditionW(h_install, bad_syntax_utf16.as_ptr()),
            MSICONDITION_ERROR
        );

        assert_eq!(MsiGetActiveDatabase(h_install), RawMsiHandle::NULL);
        assert_eq!(MsiGetActiveDatabase(h_rec_empty), RawMsiHandle::NULL);
        assert_eq!(MsiGetActiveDatabase(bogus), RawMsiHandle::NULL);

        assert_eq!(MsiCloseHandle(h_rec_empty), ERROR_SUCCESS);
        assert_eq!(MsiCloseHandle(h_install), ERROR_SUCCESS);
    }
}

/// Verifies per-slot `RwLock` poison recovery in [`crate::execution::handles::HandleTable`].
#[test]
fn test_handle_slot_poison_recovery() {
    let h = alloc_handle(MsiObject::Session(Box::default()));
    let panic_res = std::panic::catch_unwind(|| {
        with_handle_mut(h, |_obj| {
            std::panic::resume_unwind(Box::new("poison slot lock"));
        });
    });
    assert!(panic_res.is_err());
    let still_accessible = with_handle(h, |obj| matches!(obj, MsiObject::Session(_)));
    assert_eq!(still_accessible, Some(true));
    assert!(close_handle(h));
}
