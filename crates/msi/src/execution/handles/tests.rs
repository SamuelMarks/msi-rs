//! Unit tests for [`MsiHandle`], [`RawMsiHandle`], [`MsiObject`], and [`HandleTable`].

use super::*;
use crate::database::tables::record::FieldValue;

/// Verifies [`MsiHandle`] and [`RawMsiHandle`] conversions, `Display`, and null rejection.
#[test]
fn test_handle_newtypes_conversions_and_display() {
    assert!(MsiHandle::new(0).is_none());
    assert!(RawMsiHandle::NULL.is_null());
    assert_eq!(RawMsiHandle::default(), MSI_NULL_HANDLE);
    assert_eq!(RawMsiHandle::NULL.as_u32(), 0);
    assert!(RawMsiHandle::NULL.to_valid().is_none());
    assert_eq!(format!("{}", RawMsiHandle::from_raw(42)), "42");

    let err_u32 = MsiHandle::try_from(0u32);
    assert!(matches!(
        err_u32,
        Err(MsiError::InvalidHandle { handle: 0, .. })
    ));
    let err_raw = MsiHandle::try_from(RawMsiHandle::NULL);
    assert!(matches!(
        err_raw,
        Err(MsiError::InvalidHandle { handle: 0, .. })
    ));

    let nz = NonZeroU32::MIN;
    let valid = MsiHandle::from_non_zero(nz);
    assert_eq!(valid.get(), 1);
    assert_eq!(format!("{valid}"), "1");

    let raw: RawMsiHandle = valid.into();
    assert!(!raw.is_null());
    assert_eq!(u32::from(raw), 1);
    assert_eq!(RawMsiHandle::from(7u32).as_u32(), 7);
    assert_eq!(MsiHandle::try_from(7u32).ok().map(MsiHandle::get), Some(7));
    assert_eq!(MsiHandle::try_from(raw).ok(), Some(valid));
}

/// Verifies [`MsiObject`] variant downcasts for matching and non-matching variants.
///
/// # Errors
///
/// Returns [`MsiError`] if initializing an empty [`LinkedDatabase`] fails.
#[test]
fn test_msi_object_variant_accessors() -> crate::error::Result<()> {
    let mut view_obj = MsiObject::View(MsiViewHandle {
        database_handle: RawMsiHandle::from_raw(1),
        query: "SELECT * FROM `Property`".to_string(),
        fetched_records: VecDeque::new(),
        last_error_column: None,
    });
    crate::check!(view_obj.as_view_mut().is_some());
    crate::check!(view_obj.as_record_mut().is_none());
    crate::check!(view_obj.as_session_mut().is_none());
    crate::check!(view_obj.as_database_mut().is_none());

    let mut rec_obj = MsiObject::Record(MsiRecordHandle {
        inner: Record::new(),
    });
    crate::check!(rec_obj.as_record_mut().is_some());
    crate::check!(rec_obj.as_view_mut().is_none());

    let mut sess_obj = MsiObject::Session(Box::default());
    crate::check!(sess_obj.as_session_mut().is_some());
    crate::check!(sess_obj.as_database_mut().is_none());

    let mut db_obj = MsiObject::Database(MsiDatabaseHandle {
        inner: LinkedDatabase::new()?,
        state: 0,
    });
    crate::check!(db_obj.as_database_mut().is_some());
    crate::check!(db_obj.as_session_mut().is_none());
    Ok(())
}

/// Verifies `u32::MAX` wrap-around skipping `0` and collision avoidance in [`HandleTable`].
#[test]
fn test_handle_table_wraparound_and_collision_skip() {
    let table = HandleTable::default();
    assert_eq!(table.close_all_for_current_thread(), 0);
    assert!(!table.close(RawMsiHandle::NULL));
    assert!(!table.close(RawMsiHandle::from_raw(999)));

    let wrap_table = HandleTable::with_start_id(u32::MAX);
    let h_max = wrap_table.alloc(MsiObject::Record(MsiRecordHandle {
        inner: Record::new(),
    }));
    assert_eq!(h_max.get(), u32::MAX);

    // Next allocation wraps `0` -> skips `0` -> allocates `1`.
    let h_one = wrap_table.alloc(MsiObject::Record(MsiRecordHandle {
        inner: Record::new(),
    }));
    assert_eq!(h_one.get(), 1);

    // Force counter back to `1` while `1` is already occupied -> skips `1` and allocates `2`.
    wrap_table.next_id.store(1, Ordering::Relaxed);
    let h_two = wrap_table.alloc(MsiObject::Record(MsiRecordHandle {
        inner: Record::new(),
    }));
    assert_eq!(h_two.get(), 2);

    assert!(wrap_table.close(h_one.to_raw()));
    // `close_all_for_current_thread` closes remaining `h_max` and `h_two`.
    assert_eq!(wrap_table.close_all_for_current_thread(), 2);
}

/// Verifies re-entrant operations, canonical pair locking, panic safety, and thread isolation.
#[test]
fn test_global_handles_reentrancy_pair_locking_and_thread_isolation() {
    let h1 = alloc_handle(MsiObject::Record(MsiRecordHandle {
        inner: Record::with_fields(vec![FieldValue::Long(10)]),
    }));
    let h2 = alloc_raw_handle(MsiObject::Record(MsiRecordHandle {
        inner: Record::with_fields(vec![FieldValue::Long(20)]),
    }));
    assert!(h1.to_raw() < h2);

    // Re-entrant allocation, mutation, and close inside `with_handle` must never deadlock.
    let nested_val = with_handle(h1, |obj1| {
        let inner = alloc_handle(MsiObject::Session(Box::default()));
        with_handle_mut(inner, |s| {
            if let Some(sess) = s.as_session_mut() {
                sess.context.set_property("K", "V");
            }
        });
        let read_back = with_handle(inner, |s| match s {
            MsiObject::Session(sess) => sess.context.get_property("K").map(str::to_owned),
            _ => None,
        })
        .flatten();
        assert!(close_handle(inner));
        match obj1 {
            MsiObject::Record(r) => (r.inner.get(0).cloned(), read_back),
            _ => (None, None),
        }
    });
    assert_eq!(
        nested_val,
        Some((Some(FieldValue::Long(10)), Some("V".to_string())))
    );

    // Canonical pair locking in both orders (`h1 < h2` and `h2 > h1`) plus error cases.
    assert!(with_handle_mut_and_read(h1, h1, |_, _| ()).is_none());
    assert!(with_handle_mut_and_read(RawMsiHandle::NULL, h2, |_, _| ()).is_none());
    assert!(with_handle_mut_and_read(h1, RawMsiHandle::NULL, |_, _| ()).is_none());
    assert!(with_handle_mut_and_read(RawMsiHandle::from_raw(888_888), h2, |_, _| ()).is_none());
    assert!(with_handle_mut_and_read(h1, RawMsiHandle::from_raw(888_888), |_, _| ()).is_none());
    assert!(with_handle(RawMsiHandle::NULL, |_| ()).is_none());
    assert!(with_handle_mut(RawMsiHandle::NULL, |_| ()).is_none());

    let sum_asc = with_handle_mut_and_read(h1, h2, |m, r| {
        if let (MsiObject::Record(rm), MsiObject::Record(rr)) = (m, r) {
            rm.inner.set(0, FieldValue::Long(15));
            rr.inner.get(0).cloned()
        } else {
            None
        }
    });
    assert_eq!(sum_asc, Some(Some(FieldValue::Long(20))));

    let sum_desc = with_handle_mut_and_read(h2, h1, |m, r| {
        if let (MsiObject::Record(rm), MsiObject::Record(rr)) = (m, r) {
            rm.inner.set(0, FieldValue::Long(25));
            rr.inner.get(0).cloned()
        } else {
            None
        }
    });
    assert_eq!(sum_desc, Some(Some(FieldValue::Long(15))));

    // Panic inside closure must not drop or corrupt handles.
    let panic_res = std::panic::catch_unwind(|| {
        with_handle_mut_and_read(h1, h2, |_m, _r| {
            std::panic::resume_unwind(Box::new("simulated closure panic"));
        })
    });
    assert!(panic_res.is_err());
    assert!(with_handle(h1, |_| ()).is_some());

    // Spawned thread `close_all_handles` only closes handles owned by that thread.
    let worker = std::thread::spawn(|| {
        let ht = alloc_handle(MsiObject::Session(Box::default()));
        assert_eq!(close_all_handles(), 1);
        assert!(with_handle(ht, |_| ()).is_none());
    });
    assert!(worker.join().is_ok());

    // Manually close `h1` before `close_all_handles` so `owners` contains one stale + one live handle.
    assert!(close_handle(h1));
    assert!(!close_handle(h1));
    assert!(close_all_handles() >= 1);
    assert!(with_handle(h2, |_| ()).is_none());
}
