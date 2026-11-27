//! Shared-DLL reference counting and component client/service tracking helpers for [`WorkerContext`].

use super::worker_state::WorkerContext;
use crate::error::{MsiError, Result};

/// Extracts a file payload from a [`WorkerContext`]'s registered cabinet readers.
///
/// # Arguments
///
/// * `worker` - Active [`WorkerContext`].
/// * `cabinet` - Optional specific cabinet stream or name.
/// * `file_key` - File identifier or filename to extract.
///
/// # Returns
///
/// Decompressed file byte vector.
///
/// # Errors
///
/// Returns [`MsiError::CabinetFileNotFound`] if the cabinet or file is absent or unreadable.
pub(super) fn extract_cabinet_file_from_worker(
    worker: &WorkerContext,
    cabinet: Option<&str>,
    file_key: &str,
) -> Result<Vec<u8>> {
    if let Some(cab) = cabinet {
        let stripped = cab.strip_prefix('#').unwrap_or(cab);
        let with_hash = format!("#{stripped}");
        let reader = worker
            .cabinet_readers
            .get(cab)
            .or_else(|| worker.cabinet_readers.get(stripped))
            .or_else(|| worker.cabinet_readers.get(&with_hash))
            .or_else(|| {
                worker
                    .cabinet_readers
                    .iter()
                    .find(|(k, _)| k.eq_ignore_ascii_case(cab) || k.eq_ignore_ascii_case(stripped))
                    .map(|(_, r)| r)
            });

        if let Some(r) = reader {
            return r
                .extract_file(file_key)
                .map_err(|_| MsiError::CabinetFileNotFound {
                    name: format!("{cab}:{file_key}"),
                });
        }

        return Err(MsiError::CabinetFileNotFound {
            name: format!("{cab}:{file_key}"),
        });
    }

    for reader in worker.cabinet_readers.values() {
        if let Ok(bytes) = reader.extract_file(file_key) {
            return Ok(bytes);
        }
    }

    Err(MsiError::CabinetFileNotFound {
        name: file_key.to_string(),
    })
}

/// Registry path for Windows `SharedDLLs` reference counts.
const SHARED_DLLS_KEY: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\SharedDLLs";

/// Reads the current `SharedDLLs` reference count for `path`.
///
/// # Arguments
///
/// * `worker` - Active [`WorkerContext`].
/// * `path` - Target file path.
///
/// # Returns
///
/// Current reference count, or `0` if absent/invalid.
#[must_use]
pub(super) fn get_shared_dll_ref(worker: &WorkerContext, path: &str) -> u32 {
    let key = (2, SHARED_DLLS_KEY.to_string(), Some(path.to_string()));
    match worker.registry.get(&key) {
        Some(Some(val)) => val.parse::<u32>().unwrap_or(0),
        _ => 0,
    }
}

/// Increments the `SharedDLLs` reference count for `path`.
///
/// # Arguments
///
/// * `worker` - Mutable [`WorkerContext`].
/// * `path` - Target file path.
///
/// # Returns
///
/// Updated reference count.
pub(super) fn increment_shared_dll_ref(worker: &mut WorkerContext, path: &str) -> u32 {
    let current = get_shared_dll_ref(worker, path);
    let new_count = current.saturating_add(1);
    let key = (2, SHARED_DLLS_KEY.to_string(), Some(path.to_string()));
    worker.registry.insert(key, Some(new_count.to_string()));
    new_count
}

/// Decrements the `SharedDLLs` reference count for `path`, removing the entry when it hits `0`.
///
/// # Arguments
///
/// * `worker` - Mutable [`WorkerContext`].
/// * `path` - Target file path.
///
/// # Returns
///
/// Updated reference count.
pub(super) fn decrement_shared_dll_ref(worker: &mut WorkerContext, path: &str) -> u32 {
    let current = get_shared_dll_ref(worker, path);
    let new_count = current.saturating_sub(1);
    let key = (2, SHARED_DLLS_KEY.to_string(), Some(path.to_string()));
    if new_count == 0 {
        worker.registry.remove(&key);
    } else {
        worker.registry.insert(key, Some(new_count.to_string()));
    }
    new_count
}

/// Installs a component file and optionally increments `SharedDLLs` reference count.
///
/// # Arguments
///
/// * `worker` - Mutable [`WorkerContext`].
/// * `path` - Target destination file path.
/// * `content` - Raw file byte content.
/// * `shared_dll_ref_count` - Whether `SharedDLLs` ref-counting is enabled.
pub(super) fn install_component_file(
    worker: &mut WorkerContext,
    path: String,
    content: Vec<u8>,
    shared_dll_ref_count: bool,
) {
    if shared_dll_ref_count {
        increment_shared_dll_ref(worker, &path);
    }
    worker.filesystem_files.insert(path, content);
}

/// Removes a component file when no `SharedDLLs` references remain.
///
/// # Arguments
///
/// * `worker` - Mutable [`WorkerContext`].
/// * `path` - Target file path.
/// * `shared_dll_ref_count` - Whether `SharedDLLs` ref-counting is enabled.
///
/// # Returns
///
/// `true` if removed; `false` if retained due to positive reference count.
pub(super) fn uninstall_component_file(
    worker: &mut WorkerContext,
    path: &str,
    shared_dll_ref_count: bool,
) -> bool {
    if shared_dll_ref_count {
        let count = decrement_shared_dll_ref(worker, path);
        if count > 0 {
            worker
                .executed_actions
                .push(format!("SuppressFileRemovalRefHeld:{path}"));
            return false;
        }
    }
    worker.filesystem_files.remove(path);
    true
}

/// Uninstalls or stops a service unless its controlling shared component still holds references.
///
/// # Arguments
///
/// * `worker` - Mutable [`WorkerContext`].
/// * `service_name` - Service name.
/// * `shared_key_path` - Optional shared file `KeyPath` associated with the service's component.
///
/// # Returns
///
/// `true` if stopped and removed; `false` if teardown was suppressed.
pub(super) fn uninstall_service_guarded(
    worker: &mut WorkerContext,
    service_name: &str,
    shared_key_path: Option<&str>,
) -> bool {
    if let Some(kp) = shared_key_path {
        if get_shared_dll_ref(worker, kp) > 0 {
            worker
                .executed_actions
                .push(format!("SuppressServiceTeardownRefHeld:{service_name}"));
            return false;
        }
    }
    worker.running_services.remove(service_name);
    worker.services.remove(service_name);
    true
}

/// Registers a client `ProductCode` for `component_id` and updates optional `key_path` ref-count.
///
/// # Arguments
///
/// * `worker` - Mutable [`WorkerContext`].
/// * `component_id` - GUID component identifier.
/// * `product_code` - Client `ProductCode`.
/// * `key_path` - Optional primary file key path.
///
/// # Returns
///
/// Updated number of client products referencing `component_id`.
pub(super) fn register_component_client(
    worker: &mut WorkerContext,
    component_id: &str,
    product_code: &str,
    key_path: Option<&str>,
) -> u32 {
    if let Some(kp) = key_path {
        worker
            .component_key_paths
            .insert(component_id.to_string(), kp.to_string());
        increment_shared_dll_ref(worker, kp);
    }

    worker.executed_actions.push(format!(
        "RegisterComponentClient:{component_id}:{product_code}"
    ));

    let set = worker
        .component_clients
        .entry(component_id.to_string())
        .or_default();
    set.insert(product_code.to_string());
    u32::try_from(set.len()).unwrap_or(u32::MAX)
}

/// Unregisters a client `ProductCode` from `component_id` and decrements any `key_path` ref-count.
///
/// # Arguments
///
/// * `worker` - Mutable [`WorkerContext`].
/// * `component_id` - GUID component identifier.
/// * `product_code` - Client `ProductCode` to disassociate.
///
/// # Returns
///
/// Remaining number of client products referencing `component_id`.
pub(super) fn unregister_component_client(
    worker: &mut WorkerContext,
    component_id: &str,
    product_code: &str,
) -> u32 {
    if let Some(kp) = worker.component_key_paths.get(component_id).cloned() {
        decrement_shared_dll_ref(worker, &kp);
    }

    worker.executed_actions.push(format!(
        "UnregisterComponentClient:{component_id}:{product_code}"
    ));

    worker
        .component_clients
        .get_mut(component_id)
        .map_or(0, |set| {
            set.remove(product_code);
            u32::try_from(set.len()).unwrap_or(u32::MAX)
        })
}

/// Installs a component with client product registration, file extraction, and optional service association.
///
/// # Arguments
///
/// * `worker` - Mutable [`WorkerContext`].
/// * `component_id` - GUID component identifier.
/// * `product_code` - Client `ProductCode`.
/// * `file_path` - Destination file path.
/// * `content` - File payload bytes.
/// * `shared_dll` - Whether `SharedDllRefCount="yes"` is enabled.
/// * `service_name` - Optional background service controlled by this component.
pub(super) fn install_component(
    worker: &mut WorkerContext,
    component_id: &str,
    product_code: &str,
    file_path: &str,
    content: Vec<u8>,
    shared_dll: bool,
    service_name: Option<&str>,
) {
    if shared_dll {
        register_component_client(worker, component_id, product_code, Some(file_path));
        if let Some(svc) = service_name {
            worker
                .component_services
                .entry(component_id.to_string())
                .or_default()
                .insert(svc.to_string());
            worker.services.insert(svc.to_string());
            worker.running_services.insert(svc.to_string());
        }
    }
    worker
        .filesystem_files
        .insert(file_path.to_string(), content);
}

/// Uninstalls a component in a guarded manner respecting shared reference counts across client products.
///
/// # Arguments
///
/// * `worker` - Mutable [`WorkerContext`].
/// * `component_id` - GUID component identifier.
/// * `product_code` - Client `ProductCode` being uninstalled.
///
/// # Returns
///
/// `true` if component files and services were physically removed; `false` if retained.
pub(super) fn uninstall_component_guarded(
    worker: &mut WorkerContext,
    component_id: &str,
    product_code: &str,
) -> bool {
    let remaining_clients = unregister_component_client(worker, component_id, product_code);
    if remaining_clients > 0 {
        worker.executed_actions.push(format!(
            "SuppressTeardownRefHeld:{component_id}:count={remaining_clients}"
        ));
        return false;
    }

    if let Some(kp) = worker.component_key_paths.remove(component_id) {
        worker.filesystem_files.remove(&kp);
        worker.executed_actions.push(format!("DeleteFile:{kp}"));
    }

    if let Some(services) = worker.component_services.remove(component_id) {
        for svc in services {
            worker.running_services.remove(&svc);
            worker.services.remove(&svc);
            worker.executed_actions.push(format!("StopService:{svc}"));
            worker.executed_actions.push(format!("DeleteService:{svc}"));
        }
    }

    worker
        .executed_actions
        .push(format!("RemoveComponentResources:{component_id}"));
    true
}
