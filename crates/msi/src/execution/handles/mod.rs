//! Shared Strongly-Typed `MSIHANDLE` Newtypes & Unified Global Handle Registry.
//!
//! Provides the single workspace-wide handle table shared between [`crate::execution`]
//! (native/script custom actions) and `msi-ffi` (Win32 `Msi*` and C exports):
//! - [`MsiHandle`]: `#[repr(transparent)]` validated non-zero handle (`NonZeroU32`).
//! - [`RawMsiHandle`]: `#[repr(transparent)]` C/Win32 ABI handle (`u32`) supporting `0`
//!   ([`MSI_NULL_HANDLE`]) across `extern "system"` and `extern "C"` boundaries.
//! - [`HandleTable`]: Re-entrancy-safe, panic-safe, per-slot `Arc<RwLock<MsiObject>>`
//!   registry that never holds the global table lock across caller closures.

use crate::database::memory::LinkedDatabase;
use crate::database::summary_info::SummaryInfo;
use crate::database::tables::record::Record;
use crate::error::MsiError;
use crate::execution::properties::EvaluationContext;
use crate::execution::transaction::MultiPackageTransactionManager;
use crate::ui::engine::UiEngine;
use std::collections::{HashMap, VecDeque};
use std::fmt;
use std::num::NonZeroU32;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex, OnceLock, PoisonError, RwLock};
use std::thread::ThreadId;

/// Validated non-zero 32-bit Windows Installer handle (`MSIHANDLE`).
#[repr(transparent)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct MsiHandle(NonZeroU32);

impl MsiHandle {
    /// Constructs a validated [`MsiHandle`] if `raw != 0`.
    ///
    /// # Arguments
    ///
    /// * `raw` - Raw 32-bit numeric handle value.
    ///
    /// # Returns
    ///
    /// `Some(MsiHandle)` when `raw` is non-zero, or `None` when `raw == 0`.
    #[must_use]
    pub const fn new(raw: u32) -> Option<Self> {
        match NonZeroU32::new(raw) {
            Some(nz) => Some(Self(nz)),
            None => None,
        }
    }

    /// Wraps an existing [`NonZeroU32`] into an [`MsiHandle`].
    ///
    /// # Arguments
    ///
    /// * `id` - Non-zero 32-bit handle identifier.
    ///
    /// # Returns
    ///
    /// Newly constructed [`MsiHandle`].
    #[must_use]
    pub const fn from_non_zero(id: NonZeroU32) -> Self {
        Self(id)
    }

    /// Returns the underlying non-zero `u32` handle value.
    ///
    /// # Returns
    ///
    /// Non-zero 32-bit integer representation of this handle.
    #[must_use]
    pub const fn get(self) -> u32 {
        self.0.get()
    }

    /// Converts this validated handle into an ABI-transparent [`RawMsiHandle`].
    ///
    /// # Returns
    ///
    /// [`RawMsiHandle`] preserving the exact non-zero `u32` bit pattern.
    #[must_use]
    pub const fn to_raw(self) -> RawMsiHandle {
        RawMsiHandle(self.0.get())
    }
}

impl fmt::Display for MsiHandle {
    /// Formats the numeric `MSIHANDLE` identifier for diagnostics and logging.
    ///
    /// # Arguments
    ///
    /// * `f` - Destination formatter.
    ///
    /// # Returns
    ///
    /// [`fmt::Result`] indicating whether formatting succeeded.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

impl TryFrom<u32> for MsiHandle {
    type Error = MsiError;

    /// Converts a raw `u32` into a validated non-null [`MsiHandle`].
    ///
    /// # Arguments
    ///
    /// * `value` - Raw 32-bit `MSIHANDLE` integer.
    ///
    /// # Returns
    ///
    /// Validated [`MsiHandle`] when `value != 0`.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::InvalidHandle`] when `value == 0`.
    fn try_from(value: u32) -> Result<Self, Self::Error> {
        Self::new(value).ok_or(MsiError::InvalidHandle {
            handle: 0,
            expected_kind: "non-null MSIHANDLE",
        })
    }
}

/// ABI-transparent 32-bit Windows Installer handle (`MSIHANDLE`) used at C and Win32 boundaries.
///
/// Unlike [`MsiHandle`], `RawMsiHandle` permits `0` ([`RawMsiHandle::NULL`] / [`MSI_NULL_HANDLE`])
/// so `extern "system"` and `extern "C"` entry points can safely accept and reject null handles
/// without undefined behavior.
#[repr(transparent)]
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct RawMsiHandle(pub u32);

impl RawMsiHandle {
    /// Null or uninitialized `MSIHANDLE` constant (`0`).
    pub const NULL: Self = Self(0);

    /// Wraps a raw 32-bit integer as a [`RawMsiHandle`].
    ///
    /// # Arguments
    ///
    /// * `raw` - Raw 32-bit `MSIHANDLE` value (`0` permitted).
    ///
    /// # Returns
    ///
    /// [`RawMsiHandle`] wrapping `raw`.
    #[must_use]
    pub const fn from_raw(raw: u32) -> Self {
        Self(raw)
    }

    /// Returns the raw 32-bit integer value.
    ///
    /// # Returns
    ///
    /// Underlying `u32` handle value (`0` if null).
    #[must_use]
    pub const fn as_u32(self) -> u32 {
        self.0
    }

    /// Checks whether this handle equals [`RawMsiHandle::NULL`] (`0`).
    ///
    /// # Returns
    ///
    /// `true` if the raw value is `0`, or `false` otherwise.
    #[must_use]
    pub const fn is_null(self) -> bool {
        self.0 == 0
    }

    /// Attempts to upgrade this raw handle into a validated non-zero [`MsiHandle`].
    ///
    /// # Returns
    ///
    /// `Some(MsiHandle)` when `self.0 != 0`, or `None` when null.
    #[must_use]
    pub const fn to_valid(self) -> Option<MsiHandle> {
        MsiHandle::new(self.0)
    }
}

impl fmt::Display for RawMsiHandle {
    /// Formats the raw numeric `MSIHANDLE` value.
    ///
    /// # Arguments
    ///
    /// * `f` - Destination formatter.
    ///
    /// # Returns
    ///
    /// [`fmt::Result`] indicating whether formatting succeeded.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

impl From<MsiHandle> for RawMsiHandle {
    /// Converts a validated [`MsiHandle`] into an ABI-transparent [`RawMsiHandle`].
    ///
    /// # Arguments
    ///
    /// * `handle` - Validated non-zero handle.
    ///
    /// # Returns
    ///
    /// Equivalent non-zero [`RawMsiHandle`].
    fn from(handle: MsiHandle) -> Self {
        handle.to_raw()
    }
}

impl From<u32> for RawMsiHandle {
    /// Wraps a raw `u32` integer into a [`RawMsiHandle`].
    ///
    /// # Arguments
    ///
    /// * `raw` - Raw 32-bit `MSIHANDLE` integer.
    ///
    /// # Returns
    ///
    /// [`RawMsiHandle`] wrapping `raw`.
    fn from(raw: u32) -> Self {
        Self(raw)
    }
}

impl From<RawMsiHandle> for u32 {
    /// Extracts the underlying `u32` integer from a [`RawMsiHandle`].
    ///
    /// # Arguments
    ///
    /// * `handle` - ABI-transparent [`RawMsiHandle`].
    ///
    /// # Returns
    ///
    /// Underlying `u32` handle integer.
    fn from(handle: RawMsiHandle) -> Self {
        handle.0
    }
}

impl TryFrom<RawMsiHandle> for MsiHandle {
    type Error = MsiError;

    /// Upgrades a [`RawMsiHandle`] into a validated non-null [`MsiHandle`].
    ///
    /// # Arguments
    ///
    /// * `raw` - Raw C/Win32 handle value.
    ///
    /// # Returns
    ///
    /// Validated [`MsiHandle`] when `raw` is non-null.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::InvalidHandle`] when `raw` is [`RawMsiHandle::NULL`].
    fn try_from(raw: RawMsiHandle) -> Result<Self, Self::Error> {
        Self::try_from(raw.0)
    }
}

/// Null or invalid Windows Installer handle constant (`0`).
pub const MSI_NULL_HANDLE: RawMsiHandle = RawMsiHandle::NULL;

/// Active MSI install session holding property state, optional active database, and message logs.
#[derive(Debug, Default)]
pub struct InstallSession {
    /// Execution property evaluation context.
    pub context: EvaluationContext,
    /// Optional active relational database bound to this session.
    pub database: Option<LinkedDatabase>,
    /// Recorded `(message_type, formatted_message)` pairs emitted via `MsiProcessMessage`.
    pub messages: Vec<(u32, String)>,
}

/// Handle-managed relational database state (`MSIDBSTATE_*` + [`LinkedDatabase`]).
#[derive(Debug)]
pub struct MsiDatabaseHandle {
    /// Inner linked relational database instance.
    pub inner: LinkedDatabase,
    /// Persistence state (`0` = read-only, `1` = read/write, `2` = create/direct).
    pub state: i32,
}

/// Handle-managed relational database record.
#[derive(Debug)]
pub struct MsiRecordHandle {
    /// Inner database record instance.
    pub inner: Record,
}

/// Handle-managed Summary Information stream state (`\x05SummaryInformation`).
#[derive(Debug)]
pub struct MsiSummaryInfoHandle {
    /// Inner summary information property set.
    pub inner: SummaryInfo,
    /// Optional parent database handle (`0` when opened directly from path).
    pub db_handle: RawMsiHandle,
    /// Optional standalone `.msi` file path on disk.
    pub path: Option<String>,
    /// Remaining permitted property mutations (`uiUpdateCount`).
    pub update_count: u32,
}

/// Handle-managed multi-package transaction coordinator.
#[derive(Debug)]
pub struct MsiTransactionHandle {
    /// Inner multi-package transaction manager.
    pub inner: MultiPackageTransactionManager,
}

/// Handle-managed SQL query view over a parent [`MsiDatabaseHandle`].
#[derive(Debug)]
pub struct MsiViewHandle {
    /// Parent database handle to which this view belongs.
    pub database_handle: RawMsiHandle,
    /// SQL query string compiled for this view.
    pub query: String,
    /// Materialized records queued for sequential `MsiViewFetch` retrieval.
    pub fetched_records: VecDeque<Record>,
    /// Optional column name associated with the last view validation error.
    pub last_error_column: Option<String>,
}

/// Handle-managed UI preview engine session (`MsiEnableUIPreview`).
#[derive(Debug)]
pub struct MsiUiPreviewHandle {
    /// Mutex-synchronized UI dialog preview engine.
    pub inner: Mutex<UiEngine>,
}

/// Unified runtime object stored inside a [`HandleTable`] slot.
#[derive(Debug)]
pub enum MsiObject {
    /// Active custom action or installer session (`hInstall`).
    Session(Box<InstallSession>),
    /// Relational database (`hDatabase`).
    Database(MsiDatabaseHandle),
    /// Multi-package transaction manager (`hTransaction`).
    Transaction(Box<MsiTransactionHandle>),
    /// Relational record (`hRecord`).
    Record(MsiRecordHandle),
    /// Relational SQL view (`hView`).
    View(MsiViewHandle),
    /// UI dialog preview session (`hPreview`).
    UiPreview(Box<MsiUiPreviewHandle>),
    /// Summary Information stream (`hSummaryInfo`).
    SummaryInfo(MsiSummaryInfoHandle),
}

impl MsiObject {
    /// Returns a mutable reference to the inner [`MsiViewHandle`] when `self` is [`Self::View`].
    ///
    /// # Returns
    ///
    /// `Some(&mut MsiViewHandle)` for `View` slots, or `None` for any other variant.
    pub const fn as_view_mut(&mut self) -> Option<&mut MsiViewHandle> {
        if let Self::View(v) = self {
            Some(v)
        } else {
            None
        }
    }

    /// Returns a mutable reference to the inner [`MsiRecordHandle`] when `self` is [`Self::Record`].
    ///
    /// # Returns
    ///
    /// `Some(&mut MsiRecordHandle)` for `Record` slots, or `None` for any other variant.
    pub const fn as_record_mut(&mut self) -> Option<&mut MsiRecordHandle> {
        if let Self::Record(r) = self {
            Some(r)
        } else {
            None
        }
    }

    /// Returns a mutable reference to the inner [`InstallSession`] when `self` is [`Self::Session`].
    ///
    /// # Returns
    ///
    /// `Some(&mut InstallSession)` for `Session` slots, or `None` for any other variant.
    pub fn as_session_mut(&mut self) -> Option<&mut InstallSession> {
        if let Self::Session(s) = self {
            Some(s.as_mut())
        } else {
            None
        }
    }

    /// Returns a mutable reference to the inner [`MsiDatabaseHandle`] when `self` is [`Self::Database`].
    ///
    /// # Returns
    ///
    /// `Some(&mut MsiDatabaseHandle)` for `Database` slots, or `None` for any other variant.
    pub const fn as_database_mut(&mut self) -> Option<&mut MsiDatabaseHandle> {
        if let Self::Database(db) = self {
            Some(db)
        } else {
            None
        }
    }
}

/// Thread-safe, re-entrancy-safe, panic-safe registry mapping [`MsiHandle`] IDs to [`MsiObject`] slots.
#[derive(Debug)]
pub struct HandleTable {
    /// Monotonic atomic counter generating candidate handle IDs.
    next_id: AtomicU32,
    /// Map of live non-zero handles to reference-counted per-handle `RwLock` slots.
    map: RwLock<HashMap<MsiHandle, Arc<RwLock<MsiObject>>>>,
    /// Per-thread ownership tracking used by [`Self::close_all_for_current_thread`].
    owners: RwLock<HashMap<ThreadId, std::collections::HashSet<MsiHandle>>>,
}

impl Default for HandleTable {
    /// Constructs an empty [`HandleTable`] starting handle allocation at `1`.
    ///
    /// # Returns
    ///
    /// Newly initialized [`HandleTable`].
    fn default() -> Self {
        Self::new()
    }
}

impl HandleTable {
    /// Creates an empty [`HandleTable`] starting handle allocation at `1`.
    ///
    /// # Returns
    ///
    /// Newly initialized [`HandleTable`].
    #[must_use]
    pub fn new() -> Self {
        Self::with_start_id(1)
    }

    /// Creates an empty [`HandleTable`] seeded with an explicit starting counter value.
    ///
    /// # Arguments
    ///
    /// * `start_id` - Initial candidate `u32` counter value (`0` automatically advances to `1`).
    ///
    /// # Returns
    ///
    /// Newly initialized [`HandleTable`].
    #[must_use]
    pub fn with_start_id(start_id: u32) -> Self {
        Self {
            next_id: AtomicU32::new(start_id),
            map: RwLock::new(HashMap::new()),
            owners: RwLock::new(HashMap::new()),
        }
    }

    /// Allocates a unique [`MsiHandle`] for `obj` and records ownership for the calling thread.
    ///
    /// # Arguments
    ///
    /// * `obj` - [`MsiObject`] payload to store in the newly allocated slot.
    ///
    /// # Returns
    ///
    /// Guaranteed non-zero [`MsiHandle`].
    pub fn alloc(&self, obj: MsiObject) -> MsiHandle {
        let slot = Arc::new(RwLock::new(obj));
        let handle = loop {
            let raw = self.next_id.fetch_add(1, Ordering::Relaxed);
            let Some(candidate) = MsiHandle::new(raw) else {
                continue;
            };
            let mut map = self.map.write().unwrap_or_else(PoisonError::into_inner);
            if let std::collections::hash_map::Entry::Vacant(vacant) = map.entry(candidate) {
                vacant.insert(slot);
                break candidate;
            }
        };

        let tid = std::thread::current().id();
        self.owners
            .write()
            .unwrap_or_else(PoisonError::into_inner)
            .entry(tid)
            .or_default()
            .insert(handle);
        handle
    }

    /// Removes `raw` from the table and drops its slot outside table locks.
    ///
    /// # Arguments
    ///
    /// * `raw` - Raw handle to close (`0` returns `false` without mutating the table).
    ///
    /// # Returns
    ///
    /// `true` if `raw` referred to a live handle that was removed, or `false` otherwise.
    pub fn close(&self, raw: RawMsiHandle) -> bool {
        let Some(handle) = raw.to_valid() else {
            return false;
        };
        let removed_slot = self
            .map
            .write()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(&handle);
        let Some(slot) = removed_slot else {
            return false;
        };

        self.owners
            .write()
            .unwrap_or_else(PoisonError::into_inner)
            .retain(|_, set| {
                set.remove(&handle);
                !set.is_empty()
            });
        drop(slot);
        true
    }

    /// Closes all handles allocated on the calling thread while leaving other threads untouched.
    ///
    /// # Returns
    ///
    /// Number of live handles closed for the current thread.
    pub fn close_all_for_current_thread(&self) -> usize {
        let tid = std::thread::current().id();
        let thread_handles = self
            .owners
            .write()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(&tid);
        let Some(handles) = thread_handles else {
            return 0;
        };

        let removed_slots: Vec<_> = {
            let mut map = self.map.write().unwrap_or_else(PoisonError::into_inner);
            handles.into_iter().filter_map(|h| map.remove(&h)).collect()
        };
        let count = removed_slots.len();
        drop(removed_slots);
        count
    }

    /// Clones the reference-counted slot for `raw` without holding the table lock afterward.
    ///
    /// # Arguments
    ///
    /// * `raw` - Handle to look up.
    ///
    /// # Returns
    ///
    /// `Some(Arc<RwLock<MsiObject>>)` if `raw` is non-null and live, or `None` otherwise.
    #[must_use]
    pub fn lookup_slot(&self, raw: RawMsiHandle) -> Option<Arc<RwLock<MsiObject>>> {
        let handle = raw.to_valid()?;
        let map = self.map.read().unwrap_or_else(PoisonError::into_inner);
        map.get(&handle).cloned()
    }

    /// Looks up two distinct live handle slots and reports their canonical lock acquisition order.
    ///
    /// # Arguments
    ///
    /// * `raw_mut` - Handle requiring exclusive mutable access.
    /// * `raw_read` - Distinct handle requiring shared read access.
    ///
    /// # Returns
    ///
    /// `Some((slot_mut, slot_read, mut_first))` when both handles are non-null, distinct, and live,
    /// where `mut_first` is `true` when `raw_mut < raw_read`, or `None` otherwise.
    #[must_use]
    #[allow(
        clippy::type_complexity,
        reason = "Composite tuple/callback signature avoids single-use wrapper boilerplate"
    )]
    pub fn lookup_distinct_pair(
        &self,
        raw_mut: RawMsiHandle,
        raw_read: RawMsiHandle,
    ) -> Option<(Arc<RwLock<MsiObject>>, Arc<RwLock<MsiObject>>, bool)> {
        let h_mut = raw_mut.to_valid()?;
        let h_read = raw_read.to_valid()?;
        if h_mut == h_read {
            return None;
        }
        let map = self.map.read().unwrap_or_else(PoisonError::into_inner);
        let slot_mut = Arc::clone(map.get(&h_mut)?);
        let slot_read = Arc::clone(map.get(&h_read)?);
        drop(map);
        Some((slot_mut, slot_read, h_mut < h_read))
    }
}

/// Global process-wide [`HandleTable`] shared across `msi` custom actions and `msi-ffi` exports.
static GLOBAL_HANDLE_TABLE: OnceLock<HandleTable> = OnceLock::new();

/// Returns a reference to the process-wide shared [`HandleTable`].
///
/// # Returns
///
/// Static reference to the shared [`HandleTable`].
#[must_use]
pub fn global_handle_table() -> &'static HandleTable {
    GLOBAL_HANDLE_TABLE.get_or_init(HandleTable::new)
}

/// Allocates a validated non-zero [`MsiHandle`] in the shared global [`HandleTable`].
///
/// # Arguments
///
/// * `obj` - [`MsiObject`] instance to register.
///
/// # Returns
///
/// Newly allocated [`MsiHandle`].
#[must_use]
pub fn alloc_handle(obj: MsiObject) -> MsiHandle {
    global_handle_table().alloc(obj)
}

/// Allocates a handle in the shared global [`HandleTable`] and returns its [`RawMsiHandle`].
///
/// # Arguments
///
/// * `obj` - [`MsiObject`] instance to register.
///
/// # Returns
///
/// Newly allocated non-null [`RawMsiHandle`] suitable for C/Win32 FFI return values.
#[must_use]
pub fn alloc_raw_handle(obj: MsiObject) -> RawMsiHandle {
    alloc_handle(obj).to_raw()
}

/// Closes a handle in the shared global [`HandleTable`].
///
/// # Arguments
///
/// * `handle` - Validated [`MsiHandle`] or raw [`RawMsiHandle`] to close.
///
/// # Returns
///
/// `true` if the handle was open and removed, or `false` if null or unknown.
pub fn close_handle<H: Into<RawMsiHandle>>(handle: H) -> bool {
    global_handle_table().close(handle.into())
}

/// Closes all handles owned by the calling thread in the shared global [`HandleTable`].
///
/// # Returns
///
/// Number of handles closed for the current thread.
#[must_use]
pub fn close_all_handles() -> usize {
    global_handle_table().close_all_for_current_thread()
}

/// Non-generic read-lock dispatcher preventing per-closure branch duplication.
///
/// # Arguments
///
/// * `raw` - Raw handle identifier to look up.
/// * `f` - Type-erased callback invoked with `&MsiObject` when `raw` is live.
fn with_slot_read_dyn(raw: RawMsiHandle, f: &mut dyn FnMut(&MsiObject)) {
    if let Some(slot) = global_handle_table().lookup_slot(raw) {
        let guard = slot.read().unwrap_or_else(PoisonError::into_inner);
        f(&guard);
    }
}

/// Non-generic write-lock dispatcher preventing per-closure branch duplication.
///
/// # Arguments
///
/// * `raw` - Raw handle identifier to look up.
/// * `f` - Type-erased callback invoked with `&mut MsiObject` when `raw` is live.
fn with_slot_write_dyn(raw: RawMsiHandle, f: &mut dyn FnMut(&mut MsiObject)) {
    if let Some(slot) = global_handle_table().lookup_slot(raw) {
        let mut guard = slot.write().unwrap_or_else(PoisonError::into_inner);
        f(&mut guard);
    }
}

/// Non-generic canonical dual-slot lock dispatcher preventing per-closure branch duplication.
///
/// # Arguments
///
/// * `raw_mut` - Handle requiring mutable access.
/// * `raw_read` - Distinct handle requiring shared read access.
/// * `f` - Type-erased callback invoked with `(&mut MsiObject, &MsiObject)` when both are live.
fn with_distinct_pair_dyn(
    raw_mut: RawMsiHandle,
    raw_read: RawMsiHandle,
    f: &mut dyn FnMut(&mut MsiObject, &MsiObject),
) {
    if let Some((slot_mut, slot_read, mut_first)) =
        global_handle_table().lookup_distinct_pair(raw_mut, raw_read)
    {
        if mut_first {
            let mut guard_mut = slot_mut.write().unwrap_or_else(PoisonError::into_inner);
            let guard_read = slot_read.read().unwrap_or_else(PoisonError::into_inner);
            f(&mut guard_mut, &guard_read);
        } else {
            let guard_read = slot_read.read().unwrap_or_else(PoisonError::into_inner);
            let mut guard_mut = slot_mut.write().unwrap_or_else(PoisonError::into_inner);
            f(&mut guard_mut, &guard_read);
        }
    }
}

/// Executes `f` with shared read access to `handle` without holding the global table lock.
///
/// # Arguments
///
/// * `handle` - Validated [`MsiHandle`] or [`RawMsiHandle`] to inspect.
/// * `f` - Closure receiving `&MsiObject`.
///
/// # Returns
///
/// `Some(R)` when `handle` is live, or `None` when null or unknown.
pub fn with_handle<H, F, R>(handle: H, f: F) -> Option<R>
where
    H: Into<RawMsiHandle>,
    F: FnOnce(&MsiObject) -> R,
{
    let mut cb = Some(f);
    let mut out = None;
    with_slot_read_dyn(handle.into(), &mut |obj| {
        out = cb.take().map(|func| func(obj));
    });
    out
}

/// Executes `f` with exclusive mutable access to `handle` without holding the global table lock.
///
/// # Arguments
///
/// * `handle` - Validated [`MsiHandle`] or [`RawMsiHandle`] to mutate.
/// * `f` - Closure receiving `&mut MsiObject`.
///
/// # Returns
///
/// `Some(R)` when `handle` is live, or `None` when null or unknown.
pub fn with_handle_mut<H, F, R>(handle: H, f: F) -> Option<R>
where
    H: Into<RawMsiHandle>,
    F: FnOnce(&mut MsiObject) -> R,
{
    let mut cb = Some(f);
    let mut out = None;
    with_slot_write_dyn(handle.into(), &mut |obj| {
        out = cb.take().map(|func| func(obj));
    });
    out
}

/// Executes `f` with exclusive mutable access to `handle_mut` and shared read access to `handle_read`.
///
/// Acquires the two per-slot locks in canonical numeric handle order without removing either
/// handle from the registry, preventing both deadlocks and panic-induced handle leaks.
///
/// # Arguments
///
/// * `handle_mut` - Handle requiring mutable access (`&mut MsiObject`).
/// * `handle_read` - Distinct handle requiring shared access (`&MsiObject`).
/// * `f` - Closure receiving `(&mut MsiObject, &MsiObject)`.
///
/// # Returns
///
/// `Some(R)` when both handles are distinct and live, or `None` otherwise.
pub fn with_handle_mut_and_read<H1, H2, F, R>(handle_mut: H1, handle_read: H2, f: F) -> Option<R>
where
    H1: Into<RawMsiHandle>,
    H2: Into<RawMsiHandle>,
    F: FnOnce(&mut MsiObject, &MsiObject) -> R,
{
    let mut cb = Some(f);
    let mut out = None;
    with_distinct_pair_dyn(handle_mut.into(), handle_read.into(), &mut |m, r| {
        out = cb.take().map(|func| func(m, r));
    });
    out
}

#[cfg(test)]
mod tests;
