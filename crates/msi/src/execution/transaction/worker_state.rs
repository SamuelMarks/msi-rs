//! Privileged worker session state (`WorkerContext`), cabinet lookup, and action/registry accessors.

use super::component_refs;
use super::deferred;
use super::rollback;
use crate::error::Result;
use crate::execution::properties::EvaluationContext;
use crate::execution::script::{InstallScript, RollbackScript};
use std::collections::{HashMap, HashSet};

/// In-memory privileged execution worker context managing physical filesystem,
/// quarantine storage, registry journals, and service lifecycles.
#[derive(Debug, Clone, Default)]
pub struct WorkerContext {
    /// Files currently present on the target filesystem with their content bytes.
    pub(super) filesystem_files: HashMap<String, Vec<u8>>,
    /// Directories created on the target filesystem.
    pub(super) filesystem_dirs: HashSet<String>,
    /// Quarantined pristine copies of overwritten files (`.rbf` storage).
    pub(super) quarantine_files: HashMap<String, Vec<u8>>,
    /// Registry storage mapping `(root, key, value_name)` to `value_data`.
    pub(super) registry: HashMap<(u32, String, Option<String>), Option<String>>,
    /// Shortcuts registered on the target system.
    pub(super) shortcuts: HashSet<String>,
    /// Services registered on the target system.
    pub(super) services: HashSet<String>,
    /// Services currently in running state.
    pub(super) running_services: HashSet<String>,
    /// List of action log records.
    pub(super) executed_actions: Vec<String>,
    /// Name of action configured to simulate failure (for rollback testing).
    pub(super) simulated_failure_action: Option<String>,
    /// Optional live worker executor for real physical disk operations and rollback quarantine.
    pub(super) live_executor: Option<crate::execution::worker::LiveWorkerExecutor>,
    /// Optional bare-metal rollback journal tracking low-level disk modifications.
    pub(super) bare_metal_journal: Option<crate::execution::bare_metal::BareMetalRollbackJournal>,
    /// Cabinet readers for payload extraction, keyed by cabinet stream or filename.
    pub(super) cabinet_readers: HashMap<String, crate::cab::reader::CabinetReader>,
    /// Custom action executor for executing deferred and immediate custom actions.
    pub(super) custom_action_executor: crate::execution::custom_action::CustomActionExecutor,
    /// Active property context for custom action formatting and execution.
    pub(super) evaluation_context: EvaluationContext,
    /// Embedded binary payloads extracted from the `Binary` table.
    pub(super) binaries: HashMap<String, Vec<u8>>,
    /// Client `ProductCode` associations per `ComponentId` GUID: `ComponentId` -> `Set<ProductCode>`.
    pub(super) component_clients: HashMap<String, HashSet<String>>,
    /// Component key paths: `ComponentId` -> `FilePath`.
    pub(super) component_key_paths: HashMap<String, String>,
    /// Services associated with controlling components: `ComponentId` -> `Set<ServiceName>`.
    pub(super) component_services: HashMap<String, HashSet<String>>,
}

impl WorkerContext {
    /// Creates a new empty [`WorkerContext`].
    ///
    /// # Returns
    ///
    /// A new [`WorkerContext`].
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Attaches a [`crate::execution::worker::LiveWorkerExecutor`] to perform physical filesystem writes and quarantine backups.
    ///
    /// # Arguments
    ///
    /// * `executor` - Configured live worker executor.
    ///
    /// # Returns
    ///
    /// A newly constructed instance of `Self`.
    #[must_use]
    pub fn with_live_executor(
        mut self,
        executor: crate::execution::worker::LiveWorkerExecutor,
    ) -> Self {
        self.live_executor = Some(executor);
        self
    }

    /// Attaches a [`crate::execution::bare_metal::BareMetalRollbackJournal`] to track disk operations for atomic rollback.
    ///
    /// # Arguments
    ///
    /// * `journal` - Configured bare metal rollback journal.
    ///
    /// # Returns
    ///
    /// Updated [`WorkerContext`].
    #[must_use]
    pub fn with_bare_metal_journal(
        mut self,
        journal: crate::execution::bare_metal::BareMetalRollbackJournal,
    ) -> Self {
        self.bare_metal_journal = Some(journal);
        self
    }

    /// Returns a mutable reference to the attached [`crate::execution::bare_metal::BareMetalRollbackJournal`], if present.
    ///
    /// # Returns
    ///
    /// `Some(&mut crate::execution::bare_metal::BareMetalRollbackJournal)` if found, or `None` if absent.
    pub const fn bare_metal_journal_mut(
        &mut self,
    ) -> Option<&mut crate::execution::bare_metal::BareMetalRollbackJournal> {
        self.bare_metal_journal.as_mut()
    }

    /// Returns an optional reference to the attached [`crate::execution::worker::LiveWorkerExecutor`].
    ///
    /// # Returns
    ///
    /// `Some(&crate::execution::worker::LiveWorkerExecutor)` if found, or `None` if absent.
    #[must_use]
    pub const fn live_executor(&self) -> Option<&crate::execution::worker::LiveWorkerExecutor> {
        self.live_executor.as_ref()
    }

    /// Sets the live executor for rollback recovery.
    ///
    /// # Arguments
    ///
    /// * `exec` - [`crate::execution::worker::LiveWorkerExecutor`] instance tracking physical filesystem changes.
    pub fn set_live_executor(&mut self, exec: crate::execution::worker::LiveWorkerExecutor) {
        self.live_executor = Some(exec);
    }

    /// Registers a cabinet archive from raw bytes for payload extraction.
    ///
    /// # Arguments
    ///
    /// * `name` - Cabinet stream or filename (e.g. `#cab1.cab` or `cab1.cab`).
    /// * `bytes` - Raw cabinet archive bytes.
    ///
    /// # Returns
    ///
    /// `Ok(())` when the cabinet archive is parsed and registered.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError`](crate::error::MsiError) if the cabinet header or files cannot be parsed.
    pub fn add_cabinet_bytes(&mut self, name: &str, bytes: &[u8]) -> Result<()> {
        let reader = crate::cab::reader::CabinetReader::new(bytes)?;
        self.cabinet_readers.insert(name.to_string(), reader);
        Ok(())
    }

    /// Registers an already parsed [`crate::cab::reader::CabinetReader`].
    ///
    /// # Arguments
    ///
    /// * `name` - Cabinet stream or filename.
    /// * `reader` - Parsed cabinet reader.
    pub fn add_cabinet_reader(&mut self, name: &str, reader: crate::cab::reader::CabinetReader) {
        self.cabinet_readers.insert(name.to_string(), reader);
    }

    /// Attaches a cabinet archive from raw bytes.
    ///
    /// # Arguments
    ///
    /// * `name` - Cabinet stream or filename.
    /// * `bytes` - Raw cabinet archive bytes.
    ///
    /// # Returns
    ///
    /// Updated [`WorkerContext`] with the parsed cabinet registered.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError`](crate::error::MsiError) if parsing fails.
    pub fn with_cabinet_bytes(mut self, name: &str, bytes: &[u8]) -> Result<Self> {
        self.add_cabinet_bytes(name, bytes)?;
        Ok(self)
    }

    /// Attaches an already parsed [`crate::cab::reader::CabinetReader`].
    ///
    /// # Arguments
    ///
    /// * `name` - Cabinet stream or filename.
    /// * `reader` - Parsed cabinet reader.
    ///
    /// # Returns
    ///
    /// Updated [`WorkerContext`].
    #[must_use]
    pub fn with_cabinet_reader(
        mut self,
        name: &str,
        reader: crate::cab::reader::CabinetReader,
    ) -> Self {
        self.add_cabinet_reader(name, reader);
        self
    }

    /// Checks if a cabinet is registered under the given name.
    ///
    /// # Arguments
    ///
    /// * `name` - Cabinet stream or filename.
    ///
    /// # Returns
    ///
    /// `true` if registered, `false` otherwise.
    #[must_use]
    pub fn has_cabinet(&self, name: &str) -> bool {
        if self.cabinet_readers.contains_key(name) {
            return true;
        }
        let stripped = name.strip_prefix('#').unwrap_or(name);
        if self.cabinet_readers.contains_key(stripped) {
            return true;
        }
        let with_hash = format!("#{stripped}");
        self.cabinet_readers.contains_key(&with_hash)
    }

    /// Returns a reference to all registered cabinet readers.
    ///
    /// # Returns
    ///
    /// Map of cabinet name to [`crate::cab::reader::CabinetReader`].
    #[must_use]
    pub const fn cabinet_readers(&self) -> &HashMap<String, crate::cab::reader::CabinetReader> {
        &self.cabinet_readers
    }

    /// Extracts a file payload from registered cabinet readers.
    ///
    /// # Arguments
    ///
    /// * `cabinet` - Optional specific cabinet stream or name.
    /// * `file_key` - File identifier or filename to extract.
    ///
    /// # Returns
    ///
    /// Decompressed file byte vector.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::CabinetFileNotFound`](crate::error::MsiError::CabinetFileNotFound) if not found, or decompression error on corrupt data.
    pub fn extract_cabinet_file(&self, cabinet: Option<&str>, file_key: &str) -> Result<Vec<u8>> {
        component_refs::extract_cabinet_file_from_worker(self, cabinet, file_key)
    }

    /// Returns a reference to the internal [`crate::execution::custom_action::CustomActionExecutor`].
    ///
    /// # Returns
    ///
    /// Shared reference to the [`crate::execution::custom_action::CustomActionExecutor`].
    #[must_use]
    pub const fn custom_action_executor(
        &self,
    ) -> &crate::execution::custom_action::CustomActionExecutor {
        &self.custom_action_executor
    }

    /// Returns a mutable reference to the internal [`crate::execution::custom_action::CustomActionExecutor`].
    ///
    /// # Returns
    ///
    /// Mutable reference to the [`crate::execution::custom_action::CustomActionExecutor`].
    pub const fn custom_action_executor_mut(
        &mut self,
    ) -> &mut crate::execution::custom_action::CustomActionExecutor {
        &mut self.custom_action_executor
    }

    /// Returns a reference to the active [`EvaluationContext`].
    ///
    /// # Returns
    ///
    /// Shared reference to the active [`EvaluationContext`].
    #[must_use]
    pub const fn evaluation_context(&self) -> &EvaluationContext {
        &self.evaluation_context
    }

    /// Returns a mutable reference to the active [`EvaluationContext`].
    ///
    /// # Returns
    ///
    /// Mutable reference to the active [`EvaluationContext`].
    pub const fn evaluation_context_mut(&mut self) -> &mut EvaluationContext {
        &mut self.evaluation_context
    }

    /// Sets the active evaluation context for custom action execution.
    ///
    /// # Arguments
    ///
    /// * `context` - Active evaluation context.
    pub fn set_evaluation_context(&mut self, context: EvaluationContext) {
        self.evaluation_context = context;
    }

    /// Registers an embedded binary payload extracted from the `Binary` table.
    ///
    /// # Arguments
    ///
    /// * `name` - Binary stream key.
    /// * `bytes` - Raw binary byte vector.
    pub fn add_binary(&mut self, name: &str, bytes: Vec<u8>) {
        self.custom_action_executor.add_binary(name, bytes.clone());
        self.binaries.insert(name.to_string(), bytes);
    }

    /// Looks up an embedded binary payload by name.
    ///
    /// # Arguments
    ///
    /// * `name` - Binary key to look up.
    ///
    /// # Returns
    ///
    /// Optional slice of binary bytes.
    #[must_use]
    pub fn get_binary(&self, name: &str) -> Option<&[u8]> {
        self.binaries.get(name).map(Vec::as_slice)
    }

    /// Returns a reference to all stored binary table payloads.
    ///
    /// # Returns
    ///
    /// Map of `Binary` table keys to raw byte vectors.
    #[must_use]
    pub const fn binaries(&self) -> &HashMap<String, Vec<u8>> {
        &self.binaries
    }

    /// Returns the recorded list of executed action log descriptions.
    ///
    /// # Returns
    ///
    /// Chronological slice of executed action descriptions.
    #[must_use]
    pub fn executed_actions(&self) -> &[String] {
        &self.executed_actions
    }

    /// Checks whether an action description is present in the executed actions list.
    ///
    /// # Arguments
    ///
    /// * `action_desc` - Exact or prefix action description string to check.
    ///
    /// # Returns
    ///
    /// `true` if found, `false` otherwise.
    #[must_use]
    pub fn has_executed_action(&self, action_desc: &str) -> bool {
        self.executed_actions
            .iter()
            .any(|a| a.starts_with(action_desc))
    }

    /// Pre-populates an existing file on the filesystem (for testing overwrites and backups).
    ///
    /// # Arguments
    ///
    /// * `path` - Target file path.
    /// * `content` - Initial file bytes.
    pub fn pre_seed_file(&mut self, path: &str, content: &[u8]) {
        self.filesystem_files
            .insert(path.to_string(), content.to_vec());
    }

    /// Pre-populates an existing registry value (for testing registry rollback journal).
    ///
    /// # Arguments
    ///
    /// * `root` - Root key index.
    /// * `key` - Subkey path.
    /// * `name` - Value name.
    /// * `value` - Initial value data.
    pub fn pre_seed_registry(
        &mut self,
        root: u32,
        key: &str,
        name: Option<String>,
        value: Option<String>,
    ) {
        self.registry.insert((root, key.to_string(), name), value);
    }

    /// Configures the worker to simulate an execution failure at a specified action name.
    ///
    /// # Arguments
    ///
    /// * `action` - Action name to fail.
    pub fn simulate_failure_at(&mut self, action: &str) {
        self.simulated_failure_action = Some(action.to_string());
    }

    /// Returns the content of a file on the target filesystem, if present.
    ///
    /// # Arguments
    ///
    /// * `path` - Target file path.
    ///
    /// # Returns
    ///
    /// Optional byte slice of file content.
    #[must_use]
    pub fn get_file_content(&self, path: &str) -> Option<&[u8]> {
        self.filesystem_files.get(path).map(Vec::as_slice)
    }

    /// Checks if a directory exists on the target filesystem.
    ///
    /// # Arguments
    ///
    /// * `path` - Target directory path.
    ///
    /// # Returns
    ///
    /// `true` if exists, `false` otherwise.
    #[must_use]
    pub fn has_directory(&self, path: &str) -> bool {
        self.filesystem_dirs.contains(path)
    }

    /// Returns the current reference count for a path in `SharedDLLs`.
    ///
    /// # Arguments
    ///
    /// * `path` - Target file path.
    ///
    /// # Returns
    ///
    /// The current reference count, or `0` if absent.
    #[must_use]
    pub fn get_shared_dll_ref(&self, path: &str) -> u32 {
        component_refs::get_shared_dll_ref(self, path)
    }

    /// Increments the reference count for a file in `SharedDLLs`.
    ///
    /// # Arguments
    ///
    /// * `path` - Target file path.
    ///
    /// # Returns
    ///
    /// The updated reference count.
    pub fn increment_shared_dll_ref(&mut self, path: &str) -> u32 {
        component_refs::increment_shared_dll_ref(self, path)
    }

    /// Decrements the reference count for a file in `SharedDLLs`.
    ///
    /// # Arguments
    ///
    /// * `path` - Target file path.
    ///
    /// # Returns
    ///
    /// The updated reference count.
    pub fn decrement_shared_dll_ref(&mut self, path: &str) -> u32 {
        component_refs::decrement_shared_dll_ref(self, path)
    }

    /// Installs a component file, incrementing `SharedDLLs` ref-count if `shared_dll_ref_count` is true.
    ///
    /// # Arguments
    ///
    /// * `path` - Target destination file path.
    /// * `content` - Raw file byte content.
    /// * `shared_dll_ref_count` - Flag corresponding to `Component.Attributes & 0x0020`.
    pub fn install_component_file(
        &mut self,
        path: impl Into<String>,
        content: Vec<u8>,
        shared_dll_ref_count: bool,
    ) {
        component_refs::install_component_file(self, path.into(), content, shared_dll_ref_count);
    }

    /// Removes a component file, decrementing `SharedDLLs` ref-count if `shared_dll_ref_count` is true.
    ///
    /// # Arguments
    ///
    /// * `path` - Target file path.
    /// * `shared_dll_ref_count` - Flag corresponding to `Component.Attributes & 0x0020`.
    ///
    /// # Returns
    ///
    /// `true` if the physical file was removed, `false` if suppressed due to existing references.
    pub fn uninstall_component_file(&mut self, path: &str, shared_dll_ref_count: bool) -> bool {
        component_refs::uninstall_component_file(self, path, shared_dll_ref_count)
    }

    /// Uninstalls or stops a service, protecting it if its controlling shared component has active references.
    ///
    /// # Arguments
    ///
    /// * `service_name` - Service name.
    /// * `shared_key_path` - Optional shared file `KeyPath` associated with the service's component.
    ///
    /// # Returns
    ///
    /// `true` if service was stopped and removed, `false` if teardown was suppressed.
    pub fn uninstall_service_guarded(
        &mut self,
        service_name: &str,
        shared_key_path: Option<&str>,
    ) -> bool {
        component_refs::uninstall_service_guarded(self, service_name, shared_key_path)
    }

    /// Associates a background service with a controlling shared component identifier.
    ///
    /// # Arguments
    ///
    /// * `component_id` - GUID component identifier.
    /// * `service_name` - Name of the service controlled by this component.
    pub fn associate_component_service(&mut self, component_id: &str, service_name: &str) {
        self.component_services
            .entry(component_id.to_string())
            .or_default()
            .insert(service_name.to_string());
    }

    /// Registers a client `ProductCode` for a `ComponentId` GUID, updating component ref-counts.
    ///
    /// # Arguments
    ///
    /// * `component_id` - GUID component identifier.
    /// * `product_code` - Client `ProductCode` linking to this component.
    /// * `key_path` - Optional primary file key path.
    ///
    /// # Returns
    ///
    /// Updated number of client products referencing this component.
    pub fn register_component_client(
        &mut self,
        component_id: &str,
        product_code: &str,
        key_path: Option<&str>,
    ) -> u32 {
        component_refs::register_component_client(self, component_id, product_code, key_path)
    }

    /// Unregisters a client `ProductCode` from a `ComponentId` GUID, updating component ref-counts.
    ///
    /// # Arguments
    ///
    /// * `component_id` - GUID component identifier.
    /// * `product_code` - Client `ProductCode` to disassociate.
    ///
    /// # Returns
    ///
    /// Remaining number of client products referencing this component.
    pub fn unregister_component_client(&mut self, component_id: &str, product_code: &str) -> u32 {
        component_refs::unregister_component_client(self, component_id, product_code)
    }

    /// Returns the number of client products referencing a `ComponentId`.
    ///
    /// # Arguments
    ///
    /// * `component_id` - GUID component identifier.
    ///
    /// # Returns
    ///
    /// Client reference count.
    #[must_use]
    pub fn get_component_client_count(&self, component_id: &str) -> u32 {
        self.component_clients
            .get(component_id)
            .map_or(0, |set| u32::try_from(set.len()).unwrap_or(u32::MAX))
    }

    /// Returns the sorted list of client `ProductCode` identifiers referencing a `ComponentId`.
    ///
    /// # Arguments
    ///
    /// * `component_id` - GUID component identifier.
    ///
    /// # Returns
    ///
    /// Sorted list of client `ProductCode` strings.
    #[must_use]
    pub fn get_component_clients(&self, component_id: &str) -> Vec<String> {
        let mut clients: Vec<String> = self
            .component_clients
            .get(component_id)
            .map_or_else(Vec::new, |set| set.iter().cloned().collect());
        clients.sort();
        clients
    }

    /// Installs a component with client product registration, file extraction, and optional service association.
    ///
    /// # Arguments
    ///
    /// * `component_id` - GUID component identifier.
    /// * `product_code` - Client `ProductCode` installing this component.
    /// * `file_path` - Destination file path.
    /// * `content` - File payload bytes.
    /// * `shared_dll` - Whether `SharedDllRefCount="yes"` is enabled.
    /// * `service_name` - Optional background service controlled by this component.
    pub fn install_component(
        &mut self,
        component_id: &str,
        product_code: &str,
        file_path: &str,
        content: Vec<u8>,
        shared_dll: bool,
        service_name: Option<&str>,
    ) {
        component_refs::install_component(
            self,
            component_id,
            product_code,
            file_path,
            content,
            shared_dll,
            service_name,
        );
    }

    /// Uninstalls a component in a guarded manner respecting shared reference counts across client products.
    ///
    /// # Arguments
    ///
    /// * `component_id` - GUID component identifier.
    /// * `product_code` - Client `ProductCode` being uninstalled.
    ///
    /// # Returns
    ///
    /// `true` if component files and services were physically removed, `false` if retained.
    pub fn uninstall_component_guarded(&mut self, component_id: &str, product_code: &str) -> bool {
        component_refs::uninstall_component_guarded(self, component_id, product_code)
    }

    /// Returns the registry value for the specified key and name.
    ///
    /// # Arguments
    ///
    /// * `root` - Root key index.
    /// * `key` - Subkey path.
    /// * `name` - Value name.
    ///
    /// # Returns
    ///
    /// Optional reference to registry value.
    #[must_use]
    pub fn get_registry_value(
        &self,
        root: u32,
        key: &str,
        name: Option<&str>,
    ) -> Option<&Option<String>> {
        self.registry
            .get(&(root, key.to_string(), name.map(ToString::to_string)))
    }

    /// Checks if a shortcut exists.
    ///
    /// # Arguments
    ///
    /// * `link_path` - Shortcut link path.
    ///
    /// # Returns
    ///
    /// `true` if exists, `false` otherwise.
    #[must_use]
    pub fn has_shortcut(&self, link_path: &str) -> bool {
        self.shortcuts.contains(link_path)
    }

    /// Checks if a service is registered.
    ///
    /// # Arguments
    ///
    /// * `name` - Service name.
    ///
    /// # Returns
    ///
    /// `true` if registered, `false` otherwise.
    #[must_use]
    pub fn has_service(&self, name: &str) -> bool {
        self.services.contains(name)
    }

    /// Registers a service on the target system.
    ///
    /// # Arguments
    ///
    /// * `name` - Service name to register.
    pub fn register_service(&mut self, name: &str) {
        self.services.insert(name.to_string());
    }

    /// Checks if a service is running.
    ///
    /// # Arguments
    ///
    /// * `name` - Service name.
    ///
    /// # Returns
    ///
    /// `true` if running, `false` otherwise.
    #[must_use]
    pub fn is_service_running(&self, name: &str) -> bool {
        self.running_services.contains(name)
    }

    /// Starts a service on the target system.
    ///
    /// # Arguments
    ///
    /// * `name` - Service name to start.
    pub fn start_service(&mut self, name: &str) {
        self.services.insert(name.to_string());
        self.running_services.insert(name.to_string());
    }

    /// Returns the number of quarantine files currently held in `.rbf` storage.
    ///
    /// # Returns
    ///
    /// Count of quarantined files.
    #[must_use]
    pub fn quarantine_count(&self) -> usize {
        self.quarantine_files.len()
    }

    /// Phase 2: Executes an installation script (`.ibs`) sequentially.
    ///
    /// # Arguments
    ///
    /// * `script` - The [`InstallScript`] to execute.
    ///
    /// # Returns
    ///
    /// `Ok(())` when all operations succeed.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::ExecutionFailed`](crate::error::MsiError::ExecutionFailed) or [`MsiError`](crate::error::MsiError) if any operation fails.
    pub fn execute_script(&mut self, script: &InstallScript) -> Result<()> {
        deferred::execute_worker_script(self, script)
    }

    /// Phase 3 (Rollback): Plays the compensating rollback script in reverse chronological order.
    ///
    /// # Arguments
    ///
    /// * `script` - The [`RollbackScript`] to execute.
    ///
    /// # Returns
    ///
    /// `Ok(())` when rollback completes.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError`](crate::error::MsiError) if live worker or bare-metal rollback encounters an error.
    pub fn execute_rollback(&mut self, script: &RollbackScript) -> Result<()> {
        rollback::execute_worker_rollback(self, script)
    }

    /// Phase 3 (Commit): Purges quarantine storage files and finalizes installation.
    ///
    /// # Returns
    ///
    /// `Ok(())` when quarantine cleanup succeeds.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError`](crate::error::MsiError) on live worker commit failure.
    pub fn commit(&mut self) -> Result<()> {
        rollback::commit_worker(self)
    }
}
