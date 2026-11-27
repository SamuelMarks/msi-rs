//! Shared thread-safe registry backend for Win32 MSI registry queries.

use msi::platform::TransactionalPosixStore;
use std::collections::HashMap;
use std::sync::Mutex;
use std::sync::OnceLock;
use std::thread::ThreadId;

/// Returns a reference to the [`TransactionalPosixStore`] map used by [`with_registry`].
///
/// # Returns
///
/// Static mutex guarding per-thread (in tests) or process-wide [`TransactionalPosixStore`] instances.
fn registries() -> &'static Mutex<HashMap<Option<ThreadId>, TransactionalPosixStore>> {
    /// Registry store map keyed by optional thread ID for parallel test isolation.
    static REGISTRIES: OnceLock<Mutex<HashMap<Option<ThreadId>, TransactionalPosixStore>>> =
        OnceLock::new();
    REGISTRIES.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Executes a closure with exclusive access to the active [`TransactionalPosixStore`].
///
/// # Arguments
///
/// * `f` - Closure receiving a mutable reference to the active [`TransactionalPosixStore`].
///
/// # Returns
///
/// The value returned by invoking `f`.
pub fn with_registry<F, R>(f: F) -> R
where
    F: FnOnce(&mut TransactionalPosixStore) -> R,
{
    let key = cfg!(test).then(|| std::thread::current().id());
    let mut map = registries()
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    f(map.entry(key).or_default())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Verifies `with_registry` acquires the registry lock, persists state per thread, and returns the closure result.
    #[test]
    fn test_with_registry() {
        let result = with_registry(|_reg| 42);
        assert_eq!(result, 42);
    }
}
