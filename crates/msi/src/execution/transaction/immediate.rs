//! Phase 1 (Immediate Execution): directory graph resolution, sequence evaluation, costing, and `.ibs`/`.rbs` script generation.

use super::state::{Prepared, Transaction, Uninitialized};
use super::{file_ops, registry_ops, system_ops};
use crate::database::tables::record::{FieldValue, Record};
use crate::error::Result;
use crate::execution::costing::DiskCostEngine;
use crate::execution::properties::EvaluationContext;
use crate::execution::script::{InstallScript, RollbackScript};
use crate::package::Package;
use crate::wix::linker::LinkedDatabase;
use std::collections::{HashMap, HashSet};
use std::marker::PhantomData;
use std::path::PathBuf;

/// Helper that parses the target directory name from MSI `DefaultDir` specification.
///
/// Handles target:source formats (`target:source`), short|long formats (`short|long`),
/// and composite specifications (`target_short|target_long:source_short|source_long`).
///
/// # Arguments
///
/// * `default_dir` - Raw directory specification string.
///
/// # Returns
///
/// Subdirectory name or `"."` if root.
#[must_use]
pub fn parse_default_dir(default_dir: &str) -> &str {
    let target = default_dir.split(':').next().unwrap_or(default_dir);
    if let Some((_, long)) = target.split_once('|') {
        long
    } else {
        target
    }
}

/// Helper that parses the long filename from MSI `FileName` specification (`SHORT~1.TXT|LongFileName.txt`).
///
/// # Arguments
///
/// * `file_name_spec` - Raw file name specification string.
///
/// # Returns
///
/// Long filename if present, or original filename.
#[must_use]
pub fn parse_file_name(file_name_spec: &str) -> &str {
    if let Some((_, long)) = file_name_spec.split_once('|') {
        long
    } else {
        file_name_spec
    }
}

/// Helper entry representing a row in the MSI `Directory` table.
#[derive(Debug, Clone)]
struct DirEntry {
    /// Directory identifier.
    id: String,
    /// Parent directory identifier, or `None` if root.
    parent: Option<String>,
    /// Default directory layout or relative path.
    default_dir: String,
}

/// Helper entry representing a media cabinet entry in the MSI `Media` table.
#[derive(Debug, Clone)]
pub(super) struct MediaDisk {
    /// Maximum file sequence number stored on this media.
    pub(super) last_sequence: i32,
    /// Cabinet archive stream or file name.
    pub(super) cabinet: Option<String>,
}

/// Cached component metadata loaded from the `Component` table during Phase 1 preparation.
#[derive(Default)]
struct ComponentTables {
    /// `Component` -> `Directory_`.
    to_dir: HashMap<String, String>,
    /// `Component` -> `ComponentId` GUID.
    to_guid: HashMap<String, String>,
    /// `Component` -> `KeyPath`.
    keypaths: HashMap<String, String>,
    /// `Component` -> `Condition`.
    conditions: HashMap<String, String>,
}

/// Pre-seeds standard MSI directory properties (`TARGETDIR`, `ProgramFilesFolder`, etc.) into `context`.
///
/// # Arguments
///
/// * `dir_records` - Rows from the `Directory` table.
/// * `context` - Mutable [`EvaluationContext`].
///
/// # Returns
///
/// Initial resolved directory map.
fn seed_standard_directories(
    dir_records: &[Record],
    context: &mut EvaluationContext,
) -> HashMap<String, PathBuf> {
    let product = context.get_property("ProductName").unwrap_or("Application");
    let allusers = context.get_property("ALLUSERS").unwrap_or("").to_string();
    let is_per_machine = allusers == "1" || allusers == "2";

    let resolver = crate::platform::paths::PathResolver::new(
        crate::platform::paths::TargetOs::host(),
        product,
    )
    .per_machine(is_per_machine);

    let mut resolved_dirs: HashMap<String, PathBuf> = HashMap::new();
    let mut entries_with_parent: HashSet<String> = HashSet::new();
    for d in dir_records {
        if let (Some(FieldValue::String(id)), Some(FieldValue::String(parent))) =
            (d.get(0), d.get(1))
        {
            if !parent.is_empty() {
                entries_with_parent.insert(id.clone());
            }
        }
    }

    let standard_ids = [
        crate::platform::paths::StandardDirectoryId::TargetDir,
        crate::platform::paths::StandardDirectoryId::ProgramFilesFolder,
        crate::platform::paths::StandardDirectoryId::ProgramFiles64Folder,
        crate::platform::paths::StandardDirectoryId::DesktopFolder,
        crate::platform::paths::StandardDirectoryId::ProgramMenuFolder,
        crate::platform::paths::StandardDirectoryId::CommonAppDataFolder,
        crate::platform::paths::StandardDirectoryId::LocalAppDataFolder,
        crate::platform::paths::StandardDirectoryId::AppDataFolder,
        crate::platform::paths::StandardDirectoryId::TempFolder,
        crate::platform::paths::StandardDirectoryId::CommonFilesFolder,
        crate::platform::paths::StandardDirectoryId::SystemFolder,
        crate::platform::paths::StandardDirectoryId::System64Folder,
        crate::platform::paths::StandardDirectoryId::WindowsFolder,
        crate::platform::paths::StandardDirectoryId::ProfilesFolder,
    ];

    for id in standard_ids {
        let name = id.as_str();
        if let Some(existing) = context.get_property(name) {
            resolved_dirs.insert(name.to_string(), PathBuf::from(existing));
        } else if !entries_with_parent.contains(name) {
            let p = resolver.resolve(id);
            context.set_property(name, p.to_string_lossy().to_string());
            resolved_dirs.insert(name.to_string(), p);
        }
    }

    if !resolved_dirs.contains_key("TARGETDIR") {
        #[cfg(windows)]
        let root = PathBuf::from("C:\\");
        #[cfg(not(windows))]
        let root = PathBuf::from("/");
        context.set_property("TARGETDIR", root.to_string_lossy().to_string());
        resolved_dirs.insert("TARGETDIR".to_string(), root);
    }

    resolved_dirs
}

/// Resolves standard Windows Installer directory properties and builds the directory graph.
///
/// # Arguments
///
/// * `database` - Linked MSI database.
/// * `context` - Active evaluation context.
///
/// # Returns
///
/// Map of directory identifier to its resolved absolute [`PathBuf`].
///
/// # Errors
///
/// Returns [`crate::MsiError::PathTraversal`] if any `Directory.DefaultDir` segment attempts traversal or names a reserved device.
pub(super) fn resolve_directories(
    database: &LinkedDatabase,
    context: &mut EvaluationContext,
) -> Result<HashMap<String, PathBuf>> {
    let dir_records = database.get_records("Directory");
    for d in dir_records {
        if let Some(FieldValue::String(raw_spec)) = d.get(2) {
            for half in raw_spec.split(':') {
                let seg = half.split('|').next_back().unwrap_or(half);
                if !seg.is_empty() && seg != "." && seg != "SourceDir" {
                    drop(crate::cab::SafeRelativePath::parse(seg)?);
                }
            }
        }
    }
    let mut resolved_dirs = seed_standard_directories(dir_records, context);

    let mut entries: Vec<DirEntry> = Vec::new();
    for d in dir_records {
        if let Some(FieldValue::String(id)) = d.get(0) {
            let parent = match d.get(1) {
                Some(FieldValue::String(p)) if !p.is_empty() => Some(p.clone()),
                _ => None,
            };
            let default_dir = match d.get(2) {
                Some(FieldValue::String(def)) => def.clone(),
                _ => ".".to_string(),
            };
            if let Some(prop_val) = context.get_property(id) {
                resolved_dirs.insert(id.clone(), PathBuf::from(prop_val));
            }
            entries.push(DirEntry {
                id: id.clone(),
                parent,
                default_dir,
            });
        }
    }

    let mut changed = true;
    let mut iterations = 0;
    let max_iterations = entries.len().max(16);

    while changed && iterations < max_iterations {
        changed = false;
        iterations = iterations.saturating_add(1);

        for entry in &entries {
            if resolved_dirs.contains_key(&entry.id) {
                continue;
            }
            let sub_name = parse_default_dir(&entry.default_dir);
            if let Some(ref parent_id) = entry.parent {
                if let Some(parent_path) = resolved_dirs.get(parent_id).cloned() {
                    let dir_path = if sub_name == "." || sub_name.is_empty() {
                        parent_path
                    } else {
                        parent_path.join(sub_name)
                    };
                    context.set_property(&entry.id, dir_path.to_string_lossy().to_string());
                    resolved_dirs.insert(entry.id.clone(), dir_path);
                    changed = true;
                }
            } else {
                let dir_path = PathBuf::from(format!(r"C:\{}", entry.id));
                context.set_property(&entry.id, dir_path.to_string_lossy().to_string());
                resolved_dirs.insert(entry.id.clone(), dir_path);
                changed = true;
            }
        }
    }

    for entry in &entries {
        if !resolved_dirs.contains_key(&entry.id) {
            let path = PathBuf::from(format!(r"C:\{}", entry.id));
            context.set_property(&entry.id, path.to_string_lossy().to_string());
            resolved_dirs.insert(entry.id.clone(), path);
        }
    }

    Ok(resolved_dirs)
}

/// Collects positive-sequence `(sequence, action, condition)` tuples sorted by sequence number.
///
/// # Arguments
///
/// * `database` - Linked MSI database.
/// * `sequence_table` - Sequence table name.
///
/// # Returns
///
/// Sorted vector of `(i16, String, Option<String>)` action entries.
fn collect_ordered_actions(
    database: &LinkedDatabase,
    sequence_table: &str,
) -> Vec<(i16, String, Option<String>)> {
    let mut ordered_actions: Vec<(i16, String, Option<String>)> = Vec::new();
    for record in database.get_records(sequence_table) {
        let Some(FieldValue::String(action)) = record.get(0) else {
            continue;
        };
        let condition = match record.get(1) {
            Some(FieldValue::String(s)) => Some(s.clone()),
            _ => None,
        };
        let seq = match record.get(2) {
            Some(&FieldValue::Short(n)) => n,
            Some(&FieldValue::Long(n)) => i16::try_from(n).unwrap_or(0),
            _ => 0,
        };
        if seq > 0 {
            ordered_actions.push((seq, action.clone(), condition));
        }
    }
    ordered_actions.sort_by_key(|(seq, _, _)| *seq);
    ordered_actions
}

/// Loads `Component` table mappings (`Directory_`, `ComponentId`, `KeyPath`, `Condition`).
///
/// # Arguments
///
/// * `database` - Linked MSI database.
///
/// # Returns
///
/// Populated [`ComponentTables`].
fn load_component_tables(database: &LinkedDatabase) -> ComponentTables {
    let mut tables = ComponentTables::default();
    for comp in database.get_records("Component") {
        if let Some(FieldValue::String(c)) = comp.get(0) {
            if let Some(FieldValue::String(g)) = comp.get(1) {
                tables.to_guid.insert(c.clone(), g.clone());
            }
            if let Some(FieldValue::String(d)) = comp.get(2) {
                tables.to_dir.insert(c.clone(), d.clone());
            }
            if let Some(FieldValue::String(cond)) = comp.get(4) {
                tables.conditions.insert(c.clone(), cond.clone());
            }
            if let Some(FieldValue::String(kp)) = comp.get(5) {
                tables.keypaths.insert(c.clone(), kp.clone());
            }
        }
    }
    tables
}

/// Loads `Media` table disks sorted ascending by `LastSequence`.
///
/// # Arguments
///
/// * `database` - Linked MSI database.
///
/// # Returns
///
/// Sorted vector of [`MediaDisk`].
fn load_media_disks(database: &LinkedDatabase) -> Vec<MediaDisk> {
    let mut media_disks: Vec<MediaDisk> = Vec::new();
    for m in database.get_records("Media") {
        let last_seq = match m.get(1) {
            Some(&FieldValue::Short(s)) => i32::from(s),
            Some(&FieldValue::Long(l)) => l,
            _ => i32::MAX,
        };
        let cabinet = match m.get(3) {
            Some(FieldValue::String(cab)) if !cab.is_empty() => Some(cab.clone()),
            _ => None,
        };
        media_disks.push(MediaDisk {
            last_sequence: last_seq,
            cabinet,
        });
    }
    media_disks.sort_by_key(|m| m.last_sequence);
    media_disks
}

/// Loads `CustomAction` table rows keyed by action name.
///
/// # Arguments
///
/// * `database` - Linked MSI database.
///
/// # Returns
///
/// Map of `Action` -> `(Type, Source, Target)`.
fn load_custom_actions(database: &LinkedDatabase) -> HashMap<String, (u32, String, String)> {
    let mut custom_actions_map: HashMap<String, (u32, String, String)> = HashMap::new();
    for ca_rec in database.get_records("CustomAction") {
        if let Some(FieldValue::String(action_name)) = ca_rec.get(0) {
            let action_type = match ca_rec.get(1) {
                Some(&FieldValue::Short(s)) => u32::try_from(s).unwrap_or(0),
                Some(&FieldValue::Long(l)) => u32::try_from(l).unwrap_or(0),
                _ => 0,
            };
            let source = match ca_rec.get(2) {
                Some(FieldValue::String(s)) => s.clone(),
                _ => String::new(),
            };
            let target = match ca_rec.get(3) {
                Some(FieldValue::String(t)) => t.clone(),
                _ => String::new(),
            };
            custom_actions_map.insert(action_name.clone(), (action_type, source, target));
        }
    }
    custom_actions_map
}

impl Transaction<Uninitialized> {
    /// Creates a new [`Transaction`] in the [`Uninitialized`] state.
    ///
    /// # Arguments
    ///
    /// * `database` - Linked MSI database with catalog and table records.
    /// * `context` - Initialized evaluation context.
    /// * `cost_engine` - Disk costing engine.
    ///
    /// # Returns
    ///
    /// A new uninitialized [`Transaction`].
    #[must_use]
    pub fn new(
        database: LinkedDatabase,
        mut context: EvaluationContext,
        cost_engine: DiskCostEngine,
    ) -> Self {
        if let Some(allusers) = context.get_property("ALLUSERS") {
            if allusers == "2" {
                if crate::platform::users::is_elevated() {
                    context.set_property("ALLUSERS", "1");
                } else {
                    context.set_property("ALLUSERS", "");
                }
            }
        }

        Self {
            database,
            context,
            cost_engine,
            install_script: InstallScript::new(),
            rollback_script: RollbackScript::new(),
            sequence_table: "InstallExecuteSequence".to_string(),
            embedded_cabinets: HashMap::new(),
            _state: PhantomData,
        }
    }

    /// Attaches an embedded cabinet payload.
    ///
    /// # Arguments
    ///
    /// * `name` - Cabinet stream or filename (e.g. `#cab1.cab`).
    /// * `bytes` - Raw cabinet bytes.
    ///
    /// # Returns
    ///
    /// Updated [`Transaction`].
    #[must_use]
    pub fn with_cabinet(mut self, name: &str, bytes: Vec<u8>) -> Self {
        self.embedded_cabinets.insert(name.to_string(), bytes);
        self
    }

    /// Attaches multiple embedded cabinet payloads.
    ///
    /// # Arguments
    ///
    /// * `cabinets` - Map of cabinet names to raw archive bytes.
    ///
    /// # Returns
    ///
    /// Updated [`Transaction`].
    #[must_use]
    pub fn with_cabinets(mut self, cabinets: HashMap<String, Vec<u8>>) -> Self {
        self.embedded_cabinets.extend(cabinets);
        self
    }

    /// Creates a [`Transaction`] from a high-level [`Package`].
    ///
    /// # Arguments
    ///
    /// * `package` - MSI package containing database and embedded cabinets.
    /// * `context` - Evaluation context.
    /// * `cost_engine` - Disk costing engine.
    ///
    /// # Returns
    ///
    /// A new [`Transaction`] preloaded with package database and cabinets.
    #[must_use]
    pub fn from_package(
        package: &Package,
        context: EvaluationContext,
        cost_engine: DiskCostEngine,
    ) -> Self {
        let mut tx = Self::new(package.database().clone(), context, cost_engine);
        for (name, bytes) in package.embedded_cabinets() {
            tx = tx.with_cabinet(name, bytes.clone());
        }
        tx
    }

    /// Sets the sequence table to walk (e.g. `AdminExecuteSequence`, `InstallExecuteSequence`).
    ///
    /// # Arguments
    ///
    /// * `table` - Table name.
    ///
    /// # Returns
    ///
    /// The updated [`Transaction`].
    #[must_use]
    pub fn sequence_table(mut self, table: &str) -> Self {
        self.sequence_table = table.to_string();
        self
    }

    /// Phase 1: Walks sequence table, evaluates action conditions, performs disk costing,
    /// and compiles `.ibs` and `.rbs` scripts.
    ///
    /// # Returns
    ///
    /// Transitioned [`Transaction<Prepared>`] on success.
    ///
    /// # Errors
    ///
    /// Returns [`crate::MsiError`] if condition evaluation, custom action, or disk costing fails.
    pub fn prepare(mut self) -> Result<Transaction<Prepared>> {
        let ordered_actions = collect_ordered_actions(&self.database, &self.sequence_table);
        let resolved_dirs = resolve_directories(&self.database, &mut self.context)?;
        let comp_tables = load_component_tables(&self.database);
        let media_disks = load_media_disks(&self.database);
        let custom_actions_map = load_custom_actions(&self.database);

        for (_seq, action, cond) in ordered_actions {
            if let Some(ref expression) = cond {
                if !expression.trim().is_empty() && !self.context.evaluate_condition(expression)? {
                    continue;
                }
            }
            self.dispatch_immediate_action(
                &action,
                &resolved_dirs,
                &comp_tables,
                &media_disks,
                &custom_actions_map,
            )?;
        }

        Ok(Transaction {
            database: self.database,
            context: self.context,
            cost_engine: self.cost_engine,
            install_script: self.install_script,
            rollback_script: self.rollback_script,
            sequence_table: self.sequence_table,
            embedded_cabinets: self.embedded_cabinets,
            _state: PhantomData,
        })
    }

    /// Dispatches a single immediate-phase standard or custom action into costing/scripts.
    ///
    /// # Arguments
    ///
    /// * `action` - Action identifier from the sequence table.
    /// * `resolved_dirs` - Resolved directory map.
    /// * `comp_tables` - Preloaded component mappings.
    /// * `media_disks` - Sorted media disk descriptors.
    /// * `custom_actions_map` - `CustomAction` table map.
    ///
    /// # Returns
    ///
    /// `Ok(())` when the action is processed.
    ///
    /// # Errors
    ///
    /// Returns [`crate::MsiError`] on `CostFinalize` quota failure or immediate custom action failure.
    fn dispatch_immediate_action(
        &mut self,
        action: &str,
        resolved_dirs: &HashMap<String, PathBuf>,
        comp_tables: &ComponentTables,
        media_disks: &[MediaDisk],
        custom_actions_map: &HashMap<String, (u32, String, String)>,
    ) -> Result<()> {
        match action {
            "CostInitialize" => self.cost_engine.cost_initialize(),
            "FileCost" => {
                for f in self.database.get_records("File") {
                    let size = match f.get(3) {
                        Some(&FieldValue::Long(n)) if n > 0 => u64::try_from(n).unwrap_or(0),
                        _ => 0,
                    };
                    self.cost_engine.file_cost("TARGETDIR", size, None);
                }
            }
            "CostFinalize" => {
                self.cost_engine.cost_finalize()?;
            }
            "InstallValidate" => {
                for (comp_id, comp_cond) in &comp_tables.conditions {
                    if !comp_cond.is_empty()
                        && !self.context.evaluate_condition(comp_cond).unwrap_or(true)
                    {
                        self.context.set_component_action(
                            comp_id,
                            crate::execution::properties::InstallState::Absent,
                        );
                    }
                }
            }
            "InstallInitialize" => self.context.set_property("InInstallScript", "1"),
            "InstallFinalize" => self.context.set_property("InInstallScript", "0"),
            "ProcessComponents" => {
                let prod_code = self
                    .context
                    .get_property("ProductCode")
                    .unwrap_or("{00000000-0000-0000-0000-000000000000}")
                    .to_string();
                for comp_id in comp_tables.to_guid.keys() {
                    if let Some(kp) = comp_tables.keypaths.get(comp_id) {
                        self.context
                            .set_property(format!("ComponentKeyPath_{comp_id}"), kp);
                    }
                    self.context
                        .set_property(format!("ComponentClient_{comp_id}"), &prod_code);
                }
            }
            other => {
                let mut file_ctx = file_ops::FilePrepContext {
                    database: &self.database,
                    context: &self.context,
                    resolved_dirs,
                    comp_to_dir: &comp_tables.to_dir,
                    media_disks,
                    install_script: &mut self.install_script,
                    rollback_script: &mut self.rollback_script,
                };
                if !file_ops::prepare_file_action(other, &mut file_ctx)
                    && !registry_ops::prepare_registry_action(
                        other,
                        &self.database,
                        &self.context,
                        &mut self.install_script,
                        &mut self.rollback_script,
                    )
                {
                    system_ops::prepare_system_or_custom_action(
                        other,
                        &self.database,
                        &mut self.context,
                        &comp_tables.keypaths,
                        custom_actions_map,
                        &mut self.install_script,
                        &mut self.rollback_script,
                    )?;
                }
            }
        }
        Ok(())
    }
}
