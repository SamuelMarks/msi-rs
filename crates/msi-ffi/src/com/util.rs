//! Shared COM `IDispatch` object header, class discriminator, `DISPID` table helper,
//! and `IUnknown` vtable builders.

use crate::com::database::DatabaseCOM;
use crate::com::feature_info::FeatureInfoCOM;
use crate::com::installer::InstallerCOM;
use crate::com::record::RecordCOM;
use crate::com::record_list::RecordListCOM;
use crate::com::session::SessionCOM;
use crate::com::string_list::StringListCOM;
use crate::com::summary_info::SummaryInfoCOM;
use crate::com::view::ViewCOM;
use crate::com::{IDispatchVtbl, IUnknown, DISPID, GUID, ULONG};
use std::sync::atomic::{AtomicU32, Ordering};

/// Magic sentinel (`"MSID"`) identifying genuine `msi-ffi` `ComDispatchHeader` allocations.
pub const COM_DISPATCH_MAGIC: u32 = 0x4D53_4944;

/// Concrete Windows Installer OLE Automation class tag stored in [`ComDispatchHeader`].
#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ComClassKind {
    /// `WindowsInstaller.Installer` (`{000C1090-...}`).
    Installer = 1,
    /// `WindowsInstaller.Session` (`{000C109E-...}`).
    Session = 2,
    /// `WindowsInstaller.Database` (`{000C109D-...}`).
    Database = 3,
    /// `WindowsInstaller.View` (`{000C109C-...}`).
    View = 4,
    /// `WindowsInstaller.Record` (`{000C1093-...}`).
    Record = 5,
    /// `WindowsInstaller.SummaryInfo` (`{000C109B-...}`).
    SummaryInfo = 6,
    /// `WindowsInstaller.FeatureInfo` (`{000C109F-...}`).
    FeatureInfo = 7,
    /// `WindowsInstaller.StringList` (`{000C1095-...}`).
    StringList = 8,
    /// `WindowsInstaller.RecordList` (`{000C1096-...}`).
    RecordList = 9,
}

impl ComClassKind {
    /// Returns the primary automation interface `IID` associated with this class.
    ///
    /// # Returns
    ///
    /// Official Windows Installer interface [`GUID`] for `self`.
    #[must_use]
    pub const fn primary_iid(self) -> GUID {
        match self {
            Self::Installer => InstallerCOM::IID,
            Self::Session => SessionCOM::IID,
            Self::Database => DatabaseCOM::IID,
            Self::View => ViewCOM::IID,
            Self::Record => RecordCOM::IID,
            Self::SummaryInfo => SummaryInfoCOM::IID,
            Self::FeatureInfo => FeatureInfoCOM::IID,
            Self::StringList => StringListCOM::IID,
            Self::RecordList => RecordListCOM::IID,
        }
    }
}

/// ABI-compatible `#[repr(C)]` header placed at offset `0` of every `msi-ffi` COM automation struct.
///
/// Because `lp_vtbl` sits at byte offset `0`, any `#[repr(C)]` struct starting with
/// `ComDispatchHeader` is layout-compatible with `*mut IDispatch` and `*mut IUnknown`.
#[repr(C)]
#[derive(Debug)]
pub struct ComDispatchHeader {
    /// Pointer to the static per-class [`IDispatchVtbl`].
    pub lp_vtbl: *const IDispatchVtbl,
    /// Atomic COM reference counter (`1` upon heap creation).
    pub ref_count: AtomicU32,
    /// Integrity sentinel equal to [`COM_DISPATCH_MAGIC`].
    pub magic: u32,
    /// Concrete automation class tag used for per-class `DISPID` lookup and invocation.
    pub class_kind: ComClassKind,
}

impl ComDispatchHeader {
    /// Constructs a new [`ComDispatchHeader`] with `ref_count = 1`.
    ///
    /// # Arguments
    ///
    /// * `lp_vtbl` - Static per-class [`IDispatchVtbl`] pointer.
    /// * `class_kind` - Concrete [`ComClassKind`] tag.
    ///
    /// # Returns
    ///
    /// Newly initialized [`ComDispatchHeader`].
    #[must_use]
    pub const fn new(lp_vtbl: *const IDispatchVtbl, class_kind: ComClassKind) -> Self {
        Self {
            lp_vtbl,
            ref_count: AtomicU32::new(1),
            magic: COM_DISPATCH_MAGIC,
            class_kind,
        }
    }

    /// Increments the atomic reference count and returns the updated value.
    ///
    /// # Returns
    ///
    /// Updated reference count (`>= 1`).
    pub fn add_ref(&self) -> ULONG {
        self.ref_count
            .fetch_add(1, Ordering::SeqCst)
            .saturating_add(1)
    }

    /// Decrements the atomic reference count without underflowing below `0`.
    ///
    /// # Returns
    ///
    /// Remaining reference count (`0` indicates the caller must drop the allocation).
    pub fn release(&self) -> ULONG {
        let prev = self.ref_count.fetch_sub(1, Ordering::SeqCst);
        if prev == 0 {
            self.ref_count.store(0, Ordering::SeqCst);
            return 0;
        }
        prev.saturating_sub(1)
    }
}

/// Resolves `name` (case-insensitively without heap allocation) against a static `(name, DISPID)` table.
///
/// # Arguments
///
/// * `table` - Static slice of `(member_name, disp_id)` pairs for a single COM interface.
/// * `name` - Requested member name.
///
/// # Returns
///
/// `Some(DISPID)` when a matching entry exists, or `None` otherwise.
#[must_use]
pub fn lookup_dispid_table(table: &[(&str, DISPID)], name: &str) -> Option<DISPID> {
    for &(entry_name, id) in table {
        if entry_name.eq_ignore_ascii_case(name) {
            return Some(id);
        }
    }
    None
}

/// Declares a distinct static [`IDispatchVtbl`] wired to the shared `IDispatch_*` entry points.
macro_rules! define_dispatch_vtbl {
    ($(#[$meta:meta])* $vis:vis static $name:ident;) => {
        $(#[$meta])*
        $vis static $name: $crate::com::IDispatchVtbl = $crate::com::IDispatchVtbl {
            parent: $crate::com::IUnknownVtbl {
                QueryInterface: $crate::com::dispatch::IDispatch_QueryInterface,
                AddRef: $crate::com::dispatch::IDispatch_AddRef,
                Release: $crate::com::dispatch::IDispatch_Release,
            },
            GetTypeInfoCount: $crate::com::dispatch::IDispatch_GetTypeInfoCount,
            GetTypeInfo: $crate::com::dispatch::IDispatch_GetTypeInfo,
            GetIDsOfNames: $crate::com::dispatch::IDispatch_GetIDsOfNames,
            Invoke: $crate::com::dispatch::IDispatch_Invoke,
        };
    };
}

pub(crate) use define_dispatch_vtbl;

/// Trait implemented by non-`IDispatch` reference-counted COM structs (`NativeStorage`, `NativeStream`).
pub trait ComObject {
    /// Increments the reference count and returns the new count.
    ///
    /// # Returns
    ///
    /// Updated `ULONG` reference count.
    fn add_ref(&self) -> ULONG;

    /// Decrements the reference count and returns the remaining count.
    ///
    /// # Returns
    ///
    /// Remaining `ULONG` reference count (`0` when ready for deallocation).
    fn release(&self) -> ULONG;
}

/// Generic `IUnknown::AddRef` / `IUnknown::Release` adapter for [`ComObject`] structs.
#[derive(Debug)]
pub struct ComVTableBuilder;

impl ComVTableBuilder {
    /// Generic `IUnknown::AddRef` implementation delegating to [`ComObject::add_ref`].
    ///
    /// # Arguments
    ///
    /// * `this` - Live COM object pointer.
    ///
    /// # Returns
    ///
    /// Updated reference count (`0` if `this` is null).
    ///
    /// # Safety
    ///
    /// When non-null, `this` must point to a valid live instance of `T`.
    pub unsafe extern "system" fn add_ref<T: ComObject>(this: *mut IUnknown) -> ULONG {
        if this.is_null() {
            return 0;
        }
        // SAFETY: Caller guarantees non-null `this` points to a valid `T`.
        unsafe { (&*(this.cast::<T>())).add_ref() }
    }

    /// Generic `IUnknown::Release` implementation delegating to [`ComObject::release`] and freeing `Box<T>` at `0`.
    ///
    /// # Arguments
    ///
    /// * `this` - Live heap-allocated COM object pointer.
    ///
    /// # Returns
    ///
    /// Remaining reference count (`0` if `this` is null or freed).
    ///
    /// # Safety
    ///
    /// When non-null, `this` must point to a `Box`-allocated live instance of `T`.
    pub unsafe extern "system" fn release<T: ComObject>(this: *mut IUnknown) -> ULONG {
        if this.is_null() {
            return 0;
        }
        // SAFETY: Caller guarantees non-null `this` points to a valid `Box`-allocated `T`.
        let count = unsafe { (&*(this.cast::<T>())).release() };
        if count == 0 {
            crate::com::dll::decrement_com_object_count();
            // SAFETY: Reference count reached zero, reclaiming unique `Box<T>` ownership.
            unsafe {
                drop(Box::from_raw(this.cast::<T>()));
            }
        }
        count
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::com::installer::INSTALLER_VTBL;
    use std::ptr;

    /// Minimal `ComObject` test fixture exercising `ComVTableBuilder` null and zero-ref branches.
    #[repr(C)]
    struct DummyCom {
        /// Vtable pointer preserving `IUnknown` alignment.
        lp_vtbl: *const crate::com::IUnknownVtbl,
        /// Reference counter.
        refs: AtomicU32,
    }

    impl ComObject for DummyCom {
        fn add_ref(&self) -> ULONG {
            self.refs.fetch_add(1, Ordering::SeqCst).saturating_add(1)
        }

        fn release(&self) -> ULONG {
            let prev = self.refs.fetch_sub(1, Ordering::SeqCst);
            if prev == 0 {
                self.refs.store(0, Ordering::SeqCst);
                0
            } else {
                prev.saturating_sub(1)
            }
        }
    }

    /// Verifies `ComDispatchHeader`, `ComClassKind::primary_iid`, `lookup_dispid_table`, and `ComVTableBuilder`.
    #[test]
    fn test_com_dispatch_header_and_vtable_helpers() {
        let _com_guard = crate::com::dll::COM_TEST_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let hdr = ComDispatchHeader::new(&raw const INSTALLER_VTBL, ComClassKind::Installer);
        assert_eq!(hdr.magic, COM_DISPATCH_MAGIC);
        assert_eq!(hdr.add_ref(), 2);
        assert_eq!(hdr.release(), 1);
        assert_eq!(hdr.release(), 0);
        assert_eq!(hdr.release(), 0);

        let all_kinds = [
            ComClassKind::Installer,
            ComClassKind::Session,
            ComClassKind::Database,
            ComClassKind::View,
            ComClassKind::Record,
            ComClassKind::SummaryInfo,
            ComClassKind::FeatureInfo,
            ComClassKind::StringList,
            ComClassKind::RecordList,
        ];
        for kind in all_kinds {
            assert_ne!(kind.primary_iid().Data1, 0);
        }

        let table = &[("Alpha", 1), ("Beta", 2)];
        assert_eq!(lookup_dispid_table(table, "alpha"), Some(1));
        assert_eq!(lookup_dispid_table(table, "BETA"), Some(2));
        assert_eq!(lookup_dispid_table(table, "Gamma"), None);

        // SAFETY: Exercising `ComVTableBuilder` null checks and `Box<DummyCom>` lifecycle.
        unsafe {
            assert_eq!(ComVTableBuilder::add_ref::<DummyCom>(ptr::null_mut()), 0);
            assert_eq!(ComVTableBuilder::release::<DummyCom>(ptr::null_mut()), 0);

            crate::com::dll::increment_com_object_count();
            let raw = Box::into_raw(Box::new(DummyCom {
                lp_vtbl: ptr::null(),
                refs: AtomicU32::new(1),
            }))
            .cast::<IUnknown>();
            assert_eq!(ComVTableBuilder::add_ref::<DummyCom>(raw), 2);
            assert_eq!(ComVTableBuilder::release::<DummyCom>(raw), 1);
            assert_eq!(ComVTableBuilder::release::<DummyCom>(raw), 0);

            let zero_dummy = DummyCom {
                lp_vtbl: ptr::null(),
                refs: AtomicU32::new(0),
            };
            assert_eq!(zero_dummy.release(), 0);
        }
    }
}
