//! Symbol graph solver, transitive `ComponentGroup` resolver, and relative sequence DAG solver.

use super::{
    Linker, SequenceConstraint, STANDARD_DIRECTORIES, STANDARD_INSTALL_EXECUTE_ACTIONS,
    STANDARD_INSTALL_UI_ACTIONS,
};
use crate::database::memory::LinkedDatabase;
use crate::database::tables::record::{FieldValue, Record};
use crate::error::{MsiError, Result};
use crate::wix::wixobj::{IntermediateSection, Reference, SectionType, Symbol};
use std::collections::{HashMap, HashSet, VecDeque};

/// Checks whether an unresolved symbol reference names a standard built-in directory,
/// action, dialog, property, or `WixUI` dialog set.
///
/// # Arguments
///
/// * `linker` - Active [`Linker`] holding registered `WiX` extensions.
/// * `rf` - Unresolved [`Reference`] from an active intermediate section.
/// * `defined_symbols` - Map of all explicitly defined symbols across input sections.
///
/// # Returns
///
/// `true` if `rf` targets a built-in MSI/`WiX` entity that needs no explicit fragment symbol; `false` otherwise.
pub(super) fn is_special_reference(
    linker: &Linker,
    rf: &Reference,
    defined_symbols: &HashMap<Symbol, Vec<usize>>,
) -> bool {
    use crate::database::standard_defs::KNOWN_EXTRA_STANDARD_ACTIONS;

    match rf.namespace.as_str() {
        "Directory" => STANDARD_DIRECTORIES.iter().any(|d| d.id == rf.id),
        "Action" => {
            STANDARD_INSTALL_EXECUTE_ACTIONS
                .iter()
                .any(|a| a.name == rf.id)
                || STANDARD_INSTALL_UI_ACTIONS.iter().any(|a| a.name == rf.id)
                || KNOWN_EXTRA_STANDARD_ACTIONS.iter().any(|a| a.name == rf.id)
                || defined_symbols.contains_key(&Symbol::new("Dialog", &rf.id))
                || defined_symbols.contains_key(&Symbol::new("CustomAction", &rf.id))
        }
        "Binary" => {
            matches!(
                rf.id.as_str(),
                "Wix4UtilCA_X86" | "Wix4UtilCA_X64" | "Wix4UtilCA_A64" | "WixCA" | "WixUtilCA"
            ) && linker
                .extension_registry
                .get_by_id("WixUtilExtension")
                .is_some()
        }
        "UI" => rf.id.starts_with("WixUI_") || rf.id == "WixUI",
        "Property" => {
            rf.id.starts_with("WIXUI_") || rf.id.starts_with("ARP") || rf.id == "ALLUSERS"
        }
        _ => false,
    }
}

/// Solves relative sequencing directives (`Before`, `After`, `OnExit`) across execution and UI sequences.
///
/// # Arguments
///
/// * `db` - Mutable [`LinkedDatabase`] whose `_WixSequenceRelative` constraints are resolved into sequence tables.
///
/// # Returns
///
/// `Ok(())` when all relative sequence constraints have been ordered without cycles.
///
/// # Errors
///
/// Returns [`MsiError::WixLinker`] if a dependency cycle or unknown anchor action exists in `Before`/`After` constraints.
pub(super) fn solve_relative_sequences(db: &mut LinkedDatabase) -> Result<()> {
    let rel_records = db.tables.remove("_WixSequenceRelative").unwrap_or_default();
    if rel_records.is_empty() {
        return Ok(());
    }

    let constraints_by_table = group_sequence_constraints(&rel_records);

    for (table_name, constraints) in constraints_by_table {
        let existing_records = db.tables.entry(table_name.clone()).or_default();
        apply_onexit_constraints(existing_records, &constraints);
        ensure_standard_anchor_actions(&table_name, existing_records, &constraints);

        let mut action_seqs = build_initial_action_sequences(&table_name, existing_records);
        validate_sequence_dag(&table_name, &constraints)?;
        assign_relative_sequence_numbers(
            &table_name,
            existing_records,
            &mut action_seqs,
            &constraints,
        )?;

        existing_records.sort_by(|a, b| {
            let seq_a = match a.get(2) {
                Some(FieldValue::Short(s)) => *s,
                _ => 0,
            };
            let seq_b = match b.get(2) {
                Some(FieldValue::Short(s)) => *s,
                _ => 0,
            };
            seq_a.cmp(&seq_b)
        });
    }

    Ok(())
}

/// Groups `_WixSequenceRelative` records by destination sequence table name.
///
/// # Arguments
///
/// * `rel_records` - Raw `_WixSequenceRelative` staging table rows.
///
/// # Returns
///
/// Map from sequence table name to ordered [`SequenceConstraint`] tuples.
fn group_sequence_constraints(rel_records: &[Record]) -> HashMap<String, Vec<SequenceConstraint>> {
    let mut constraints_by_table: HashMap<String, Vec<SequenceConstraint>> = HashMap::new();
    for r in rel_records {
        if let (
            Some(FieldValue::String(tbl)),
            Some(FieldValue::String(action)),
            Some(FieldValue::String(anchor)),
            Some(FieldValue::String(pos)),
        ) = (r.get(0), r.get(1), r.get(2), r.get(3))
        {
            let maybe_cond = match r.get(4) {
                Some(FieldValue::String(c)) => Some(c.clone()),
                _ => None,
            };
            constraints_by_table.entry(tbl.clone()).or_default().push((
                action.clone(),
                anchor.clone(),
                pos.clone(),
                maybe_cond,
            ));
        }
    }
    constraints_by_table
}

/// Applies `OnExit` sequence numbers (`-1`, `-2`, `-3`, `-4`) to matching sequence records.
///
/// # Arguments
///
/// * `existing_records` - Mutable sequence table records to update in place.
/// * `constraints` - Relative constraints for the target sequence table.
fn apply_onexit_constraints(existing_records: &mut [Record], constraints: &[SequenceConstraint]) {
    for (action, anchor, pos, maybe_cond) in constraints {
        if pos == "OnExit" {
            let on_exit_seq: i16 = match anchor.as_str() {
                "cancel" => -2,
                "error" => -3,
                "suspend" => -4,
                _ => -1,
            };
            for rec in existing_records.iter_mut() {
                let matches_cond = maybe_cond
                    .as_ref()
                    .is_none_or(|c| rec.get(1) == Some(&FieldValue::String(c.clone())));
                if rec.get(0) == Some(&FieldValue::String(action.clone())) && matches_cond {
                    rec.set(2, FieldValue::Short(on_exit_seq));
                }
            }
        }
    }
}

/// Returns the canonical standard action list for `table_name`.
fn standard_actions_for_table(
    table_name: &str,
) -> &'static [crate::wix::standard_defs::StandardActionOrder] {
    use crate::database::standard_defs::{
        STANDARD_ADMIN_EXECUTE_ACTIONS, STANDARD_ADMIN_UI_ACTIONS, STANDARD_ADVT_EXECUTE_ACTIONS,
    };

    match table_name {
        "InstallUISequence" => STANDARD_INSTALL_UI_ACTIONS,
        "AdminExecuteSequence" => STANDARD_ADMIN_EXECUTE_ACTIONS,
        "AdminUISequence" => STANDARD_ADMIN_UI_ACTIONS,
        "AdvtExecuteSequence" => STANDARD_ADVT_EXECUTE_ACTIONS,
        _ => STANDARD_INSTALL_EXECUTE_ACTIONS,
    }
}

/// Ensures any standard MSI action referenced as a `Before`/`After` anchor exists in `existing_records`.
fn ensure_standard_anchor_actions(
    table_name: &str,
    existing_records: &mut Vec<Record>,
    constraints: &[SequenceConstraint],
) {
    use crate::database::standard_defs::KNOWN_EXTRA_STANDARD_ACTIONS;

    let mut present: HashSet<String> = existing_records
        .iter()
        .filter_map(|r| r.get_str(0).map(str::to_string))
        .collect();

    for (_, anchor, pos, _) in constraints {
        if (pos == "After" || pos == "Before") && !present.contains(anchor) {
            let std_opt = standard_actions_for_table(table_name)
                .iter()
                .chain(KNOWN_EXTRA_STANDARD_ACTIONS.iter())
                .find(|a| a.name == anchor);
            if let Some(std_act) = std_opt {
                present.insert(anchor.clone());
                existing_records.push(super::section_merger::std_action_record(std_act));
            }
        }
    }
}

/// Builds the initial map of action names to sequence numbers.
///
/// # Arguments
///
/// * `table_name` - Sequence table name (`InstallUISequence`, `InstallExecuteSequence`, etc.).
/// * `existing_records` - Current rows in the sequence table.
///
/// # Returns
///
/// Map of action identifier to baseline sequence number (`i16`).
fn build_initial_action_sequences(
    table_name: &str,
    existing_records: &[Record],
) -> HashMap<String, i16> {
    use crate::database::standard_defs::KNOWN_EXTRA_STANDARD_ACTIONS;

    let mut action_seqs: HashMap<String, i16> = HashMap::new();
    let mut unassigned: HashSet<String> = HashSet::new();
    for rec in existing_records {
        if let Some(FieldValue::String(act)) = rec.get(0) {
            if let Some(FieldValue::Short(s)) = rec.get(2) {
                action_seqs.insert(act.clone(), *s);
            } else {
                unassigned.insert(act.clone());
            }
        }
    }

    for std in standard_actions_for_table(table_name)
        .iter()
        .chain(KNOWN_EXTRA_STANDARD_ACTIONS.iter())
    {
        if !unassigned.contains(std.name) {
            action_seqs
                .entry(std.name.to_string())
                .or_insert(std.sequence);
        }
    }
    action_seqs
}

/// Validates that `Before`/`After` constraints form a DAG without cycles.
///
/// # Arguments
///
/// * `table_name` - Sequence table name reported in diagnostic messages on cycle detection.
/// * `constraints` - Relative sequence constraints to topologically sort.
///
/// # Returns
///
/// `Ok(())` when the dependency graph is acyclic.
///
/// # Errors
///
/// Returns [`MsiError::WixLinker`] when Kahn's topological sort detects a cycle.
fn validate_sequence_dag(table_name: &str, constraints: &[SequenceConstraint]) -> Result<()> {
    let mut in_degree: HashMap<String, usize> = HashMap::new();
    let mut graph: HashMap<String, Vec<String>> = HashMap::new();
    for (action, anchor, pos, _) in constraints {
        if pos == "After" {
            graph
                .entry(anchor.clone())
                .or_default()
                .push(action.clone());
            {
                let slot_ref = in_degree.entry(action.clone()).or_insert(0);
                *slot_ref = slot_ref.saturating_add(1);
            }
            in_degree.entry(anchor.clone()).or_insert(0);
        } else if pos == "Before" {
            graph
                .entry(action.clone())
                .or_default()
                .push(anchor.clone());
            {
                let slot_ref = in_degree.entry(anchor.clone()).or_insert(0);
                *slot_ref = slot_ref.saturating_add(1);
            }
            in_degree.entry(action.clone()).or_insert(0);
        }
    }

    let mut queue: VecDeque<String> = VecDeque::new();
    for (node, &deg) in &in_degree {
        if deg == 0 {
            queue.push_back(node.clone());
        }
    }

    let mut sorted_count = 0_usize;
    while let Some(node) = queue.pop_front() {
        sorted_count = sorted_count.saturating_add(1);
        if let Some(neighbors) = graph.get(&node) {
            for n in neighbors {
                let d = in_degree.entry(n.clone()).or_default();
                *d = (*d).saturating_sub(1);
                if *d == 0 {
                    queue.push_back(n.clone());
                }
            }
        }
    }

    if sorted_count < in_degree.len() {
        return Err(MsiError::WixLinker {
            message: format!("cycle detected in relative sequencing constraints for {table_name}"),
        });
    }
    Ok(())
}

/// Iteratively assigns concrete sequence numbers for `After` and `Before` constraints.
///
/// # Arguments
///
/// * `table_name` - Target sequence table name for diagnostic reporting.
/// * `existing_records` - Mutable sequence records whose column `2` receives assigned sequence numbers.
/// * `action_seqs` - Mutable map of resolved action sequence numbers used for collision avoidance.
/// * `constraints` - Relative `After`/`Before` sequence constraints.
///
/// # Returns
///
/// `Ok(())` when all relative sequence constraints resolve to concrete sequence numbers.
///
/// # Errors
///
/// Returns [`MsiError::WixLinker`] if an anchor action is neither present nor a standard MSI action.
fn assign_relative_sequence_numbers(
    table_name: &str,
    existing_records: &mut [Record],
    action_seqs: &mut HashMap<String, i16>,
    constraints: &[SequenceConstraint],
) -> Result<()> {
    let mut remaining: Vec<SequenceConstraint> = constraints
        .iter()
        .filter(|(_, _, pos, _)| pos == "After" || pos == "Before")
        .cloned()
        .collect();

    let mut pass = 0_usize;
    while !remaining.is_empty() {
        let mut deferred: Vec<SequenceConstraint> = Vec::new();
        let is_last_pass = pass >= remaining.len();
        for (action, anchor, pos, maybe_cond) in remaining {
            let Some(base_seq) = action_seqs.get(&anchor).copied() else {
                if is_last_pass {
                    return Err(MsiError::WixLinker {
                        message: format!(
                            "unresolved sequence anchor action '{anchor}' referenced by '{action}' in {table_name}"
                        ),
                    });
                }
                deferred.push((action, anchor, pos, maybe_cond));
                continue;
            };
            let assigned = if pos == "After" {
                let step = if base_seq >= 6550 { 1 } else { 25 };
                let mut cand = base_seq.saturating_add(step);
                while action_seqs.iter().any(|(k, &v)| k != &action && v == cand) {
                    cand = cand.saturating_add(1);
                }
                cand
            } else {
                let step = if base_seq <= 50 { 1 } else { 25 };
                let mut cand = base_seq.saturating_sub(step).max(1);
                while cand > 1 && action_seqs.iter().any(|(k, &v)| k != &action && v == cand) {
                    cand = cand.saturating_sub(1);
                }
                while action_seqs.iter().any(|(k, &v)| k != &action && v == cand) {
                    cand = cand.saturating_add(1);
                }
                cand
            };
            action_seqs.insert(action.clone(), assigned);
            for rec in existing_records.iter_mut() {
                let matches_cond = maybe_cond
                    .as_ref()
                    .is_none_or(|c| rec.get(1) == Some(&FieldValue::String(c.clone())));
                if rec.get(0) == Some(&FieldValue::String(action.clone())) && matches_cond {
                    rec.set(2, FieldValue::Short(assigned));
                }
            }
        }
        remaining = deferred;
        pass = pass.saturating_add(1);
    }
    Ok(())
}

/// Solves the symbol graph: identifies the single entry point (`Product` or `Module`),
/// detects duplicate symbols, and resolves all required references across sections.
///
/// # Arguments
///
/// * `linker` - Active [`Linker`] holding all loaded [`crate::wix::wixobj::WixObject`] inputs.
///
/// # Returns
///
/// Ordered vector of reachable [`IntermediateSection`] instances starting from the entry section.
///
/// # Errors
///
/// Returns [`MsiError::WixLinker`] if zero or multiple entry sections exist, duplicate symbols collide, or a reference is unresolved.
pub(super) fn solve_symbol_graph(linker: &Linker) -> Result<Vec<IntermediateSection>> {
    let mut all_sections: Vec<&IntermediateSection> = Vec::new();
    for obj in &linker.objects {
        for sec in &obj.sections {
            all_sections.push(sec);
        }
    }

    let entry_sections: Vec<&&IntermediateSection> = all_sections
        .iter()
        .filter(|s| s.section_type == SectionType::Product || s.section_type == SectionType::Module)
        .collect();

    if entry_sections.is_empty() {
        return Err(MsiError::WixLinker {
            message: "no entry section (Product or Module) found in input objects".to_string(),
        });
    }
    if entry_sections.len() > 1 {
        return Err(MsiError::WixLinker {
            message: format!(
                "multiple entry sections found: expected 1, found {}",
                entry_sections.len()
            ),
        });
    }

    let defined_symbols = collect_defined_symbols(&all_sections)?;
    let feature_extenders = collect_feature_extenders(&all_sections);

    let mut included_section_indices: HashSet<usize> = HashSet::new();
    let mut queue: Vec<usize> = Vec::new();

    let entry_idx = all_sections
        .iter()
        .position(|s| {
            s.section_type == SectionType::Product || s.section_type == SectionType::Module
        })
        .unwrap_or(0);

    included_section_indices.insert(entry_idx);
    queue.push(entry_idx);

    while let Some(current_idx) = queue.pop() {
        let current_sec = *crate::error::slice_get(&all_sections, current_idx)?;

        for sym in &current_sec.symbols {
            if sym.namespace == "Feature" {
                if let Some(extender_indices) = feature_extenders.get(&sym.id) {
                    for &ext_idx in extender_indices {
                        if included_section_indices.insert(ext_idx) {
                            queue.push(ext_idx);
                        }
                    }
                }
            }
        }

        for rf in &current_sec.references {
            let target_sym = Symbol::new(&rf.namespace, &rf.id);
            let mut target_sec_indices = defined_symbols.get(&target_sym).cloned();
            if target_sec_indices.is_none() && rf.namespace == "Action" {
                target_sec_indices = defined_symbols
                    .get(&Symbol::new("CustomAction", &rf.id))
                    .or_else(|| defined_symbols.get(&Symbol::new("Dialog", &rf.id)))
                    .cloned();
            }
            if let Some(target_indices) = target_sec_indices {
                for target_idx in target_indices {
                    if included_section_indices.insert(target_idx) {
                        queue.push(target_idx);
                    }
                }
            } else if !is_special_reference(linker, rf, &defined_symbols) {
                let loc_info = rf.span.map_or_else(String::new, |span| {
                    format!(" at line {}, column {}", span.line, span.column)
                });
                return Err(MsiError::WixLinker {
                    message: format!(
                        "unresolved symbol reference '{rf}' in section {:?}{loc_info}",
                        current_sec.id
                    ),
                });
            }
        }
    }

    let mut result = Vec::with_capacity(included_section_indices.len());
    for (i, sec) in all_sections.into_iter().enumerate() {
        if included_section_indices.contains(&i) {
            result.push(sec.clone());
        }
    }

    Ok(result)
}

/// Collects all defined symbols across sections and detects illegal duplicates.
///
/// # Arguments
///
/// * `all_sections` - Slice of all input section references across objects.
///
/// # Returns
///
/// Map from [`Symbol`] to defining section indices.
///
/// # Errors
///
/// Returns [`MsiError::WixLinker`] if a non-mergeable symbol is defined in more than one section.
fn collect_defined_symbols(
    all_sections: &[&IntermediateSection],
) -> Result<HashMap<Symbol, Vec<usize>>> {
    let mut defined_symbols: HashMap<Symbol, Vec<usize>> = HashMap::new();
    for (sec_idx, sec) in all_sections.iter().enumerate() {
        for sym in &sec.symbols {
            if let Some(existing_indices) = defined_symbols.get_mut(sym) {
                if existing_indices.contains(&sec_idx)
                    || sym.namespace == "Property"
                    || sym.namespace == "ComponentGroup"
                    || sym.namespace == "Directory"
                {
                    if !existing_indices.contains(&sec_idx) {
                        existing_indices.push(sec_idx);
                    }
                    continue;
                }
                let first_idx = existing_indices.first().copied().unwrap_or_default();
                return Err(MsiError::WixLinker {
                    message: format!(
                        "duplicate symbol definition '{sym}' across sections {first_idx} and {sec_idx}"
                    ),
                });
            }
            defined_symbols.insert(sym.clone(), vec![sec_idx]);
        }
    }
    Ok(defined_symbols)
}

/// Collects sections that extend features via `FeatureRef`.
///
/// # Arguments
///
/// * `all_sections` - Slice of all input section references across objects.
///
/// # Returns
///
/// Map from `Feature` identifier to section indices contributing components or groups to that feature.
fn collect_feature_extenders(all_sections: &[&IntermediateSection]) -> HashMap<String, Vec<usize>> {
    let mut feature_extenders: HashMap<String, Vec<usize>> = HashMap::new();
    for (sec_idx, sec) in all_sections.iter().enumerate() {
        for rf in &sec.references {
            if rf.namespace == "Feature" {
                let has_extension = sec.tables.iter().any(|t| {
                    (t.name == "FeatureComponents" || t.name == "_FeatureComponentGroupRef")
                        && t.records
                            .iter()
                            .any(|r| r.get(0) == Some(&FieldValue::String(rf.id.clone())))
                });
                if has_extension {
                    feature_extenders
                        .entry(rf.id.clone())
                        .or_default()
                        .push(sec_idx);
                }
            }
        }
    }
    feature_extenders
}

/// Resolves multi-level nested `ComponentGroupRef` hierarchies and links components to features.
///
/// # Arguments
///
/// * `db` - Mutable [`LinkedDatabase`] whose `_ComponentGroup*` staging tables are expanded into `FeatureComponents`.
///
/// # Returns
///
/// `Ok(())` when all transitive component memberships have been materialized.
///
/// # Errors
///
/// Returns [`MsiError::Validation`] if a feature or component identifier fails MSI `Identifier` validation.
pub(super) fn resolve_component_groups(db: &mut LinkedDatabase) -> Result<()> {
    let members = db.get_records("_ComponentGroupMember").to_vec();
    let nested = db.get_records("_ComponentGroupNested").to_vec();
    let feat_refs = db.get_records("_FeatureComponentGroupRef").to_vec();

    if feat_refs.is_empty() && members.is_empty() {
        drop(db.tables.remove("_ComponentGroupMember"));
        drop(db.tables.remove("_ComponentGroupNested"));
        drop(db.tables.remove("_FeatureComponentGroupRef"));
        return Ok(());
    }

    let mut group_to_components: HashMap<String, HashSet<String>> = HashMap::new();
    for rec in &members {
        if let (Some(FieldValue::String(grp)), Some(FieldValue::String(comp))) =
            (rec.get(0), rec.get(1))
        {
            group_to_components
                .entry(grp.clone())
                .or_default()
                .insert(comp.clone());
        }
    }

    let mut group_to_children: HashMap<String, HashSet<String>> = HashMap::new();
    for rec in &nested {
        if let (Some(FieldValue::String(parent)), Some(FieldValue::String(child))) =
            (rec.get(0), rec.get(1))
        {
            group_to_children
                .entry(parent.clone())
                .or_default()
                .insert(child.clone());
        }
    }

    for rec in &feat_refs {
        if let (Some(FieldValue::String(feat)), Some(FieldValue::String(grp))) =
            (rec.get(0), rec.get(1))
        {
            let mut visited = HashSet::new();
            let comps = collect_transitive_components(
                grp,
                &group_to_components,
                &group_to_children,
                &mut visited,
            );
            for comp_id in comps {
                let fc = crate::database::tables::core::FeatureComponentsRow {
                    feature: crate::database::tables::types::FeatureName::new(feat)?,
                    component: crate::database::tables::types::ComponentName::new(&comp_id)?,
                };
                db.add_record("FeatureComponents", fc.to_record());
            }
        }
    }

    drop(db.tables.remove("_ComponentGroupMember"));
    drop(db.tables.remove("_ComponentGroupNested"));
    drop(db.tables.remove("_FeatureComponentGroupRef"));
    Ok(())
}

/// Recursively collects all transitive component IDs from a component group graph.
///
/// # Arguments
///
/// * `group` - Root `ComponentGroup` identifier to expand.
/// * `group_to_components` - Direct component memberships per group.
/// * `group_to_children` - Nested child `ComponentGroup` edges per parent group.
/// * `visited` - Cycle-guard set of already visited group identifiers.
///
/// # Returns
///
/// Set of all transitive `Component` identifiers reachable from `group`.
pub(super) fn collect_transitive_components(
    group: &str,
    group_to_components: &HashMap<String, HashSet<String>>,
    group_to_children: &HashMap<String, HashSet<String>>,
    visited: &mut HashSet<String>,
) -> HashSet<String> {
    if !visited.insert(group.to_string()) {
        return HashSet::new();
    }
    let mut result = group_to_components.get(group).cloned().unwrap_or_default();
    if let Some(children) = group_to_children.get(group) {
        for child in children {
            let child_comps = collect_transitive_components(
                child,
                group_to_components,
                group_to_children,
                visited,
            );
            result.extend(child_comps);
        }
    }
    result
}
