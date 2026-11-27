//! Strongly-typed [`IceRule`] trait, [`IceDiagnostic`], and [`IceRegistry`] dispatcher.
//!
//! Aggregates all 105 Windows Installer Internal Consistency Evaluator (ICE) rules from
//! their domain submodules (`structural`, `components`, `files`, `sequences`, `ui`,
//! `system`, and `advanced`) behind a unified, strongly-typed [`IceRule`] trait.

pub use super::types::{IceCode, IceReport, IceSeverity};

use crate::database::Database;
use crate::error::{MsiError, Result};
use rayon::prelude::*;
use std::fmt;

/// Diagnostic severity level emitted by an ICE evaluator (`Error`, `Warning`, or `Info`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum IceDiagnosticType {
    /// Fatal ICE violation (`1` in `MsiProcessMessage` ICE protocol).
    Error = 1,
    /// Non-fatal ICE warning (`2` in `MsiProcessMessage` ICE protocol).
    Warning = 2,
    /// Informational ICE message (`3` in `MsiProcessMessage` ICE protocol).
    Info = 3,
}

impl fmt::Display for IceDiagnosticType {
    /// Formats this [`IceDiagnosticType`] as `"ERROR"`, `"WARNING"`, or `"INFO"`.
    ///
    /// # Arguments
    ///
    /// * `f` - Destination text formatter.
    ///
    /// # Returns
    ///
    /// [`fmt::Result`] indicating formatting outcome.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Error => write!(f, "ERROR"),
            Self::Warning => write!(f, "WARNING"),
            Self::Info => write!(f, "INFO"),
        }
    }
}

/// Structured diagnostic emitted by an [`IceRule`] evaluation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IceDiagnostic {
    /// Canonical ICE rule identifier (for example `"ICE03"`).
    pub ice: String,
    /// Severity classification (`Error`, `Warning`, or `Info`).
    pub diagnostic_type: IceDiagnosticType,
    /// Human-readable violation message.
    pub description: String,
    /// Optional target database table name.
    pub table: Option<String>,
    /// Optional target column name.
    pub column: Option<String>,
    /// Optional primary-key row locator.
    pub row_key: Option<String>,
}

impl IceDiagnostic {
    /// Constructs a new [`IceDiagnostic`] without table/column/row location context.
    ///
    /// # Arguments
    ///
    /// * `ice` - Rule code string (such as `"ICE01"`).
    /// * `diagnostic_type` - Severity level of the diagnostic.
    /// * `description` - Human-readable diagnostic message.
    ///
    /// # Returns
    ///
    /// Constructed [`IceDiagnostic`].
    #[must_use]
    pub fn new(
        ice: impl Into<String>,
        diagnostic_type: IceDiagnosticType,
        description: impl Into<String>,
    ) -> Self {
        Self {
            ice: ice.into(),
            diagnostic_type,
            description: description.into(),
            table: None,
            column: None,
            row_key: None,
        }
    }

    /// Attaches table, column, and primary-key row location metadata to this diagnostic.
    ///
    /// # Arguments
    ///
    /// * `table` - Database table where the violation occurred.
    /// * `column` - Column where the violation occurred.
    /// * `row_key` - Primary-key identifier of the offending row.
    ///
    /// # Returns
    ///
    /// Updated [`IceDiagnostic`] with location fields populated.
    #[must_use]
    pub fn with_location(
        mut self,
        table: impl Into<String>,
        column: impl Into<String>,
        row_key: impl Into<String>,
    ) -> Self {
        self.table = Some(table.into());
        self.column = Some(column.into());
        self.row_key = Some(row_key.into());
        self
    }
}

impl fmt::Display for IceDiagnostic {
    /// Formats this [`IceDiagnostic`] in `WiX` ICE diagnostic text notation.
    ///
    /// # Arguments
    ///
    /// * `f` - Destination text formatter.
    ///
    /// # Returns
    ///
    /// [`fmt::Result`] indicating formatting outcome.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{}: {}: {}",
            self.ice, self.diagnostic_type, self.description
        )?;
        if let Some(ref tbl) = self.table {
            write!(f, " {tbl}")?;
            if let Some(ref col) = self.column {
                write!(f, " {col}")?;
                if let Some(ref rk) = self.row_key {
                    write!(f, " {rk}")?;
                }
            }
        }
        Ok(())
    }
}

impl From<IceReport> for IceDiagnostic {
    /// Converts an [`IceReport`] into an [`IceDiagnostic`], preserving table and column metadata.
    ///
    /// # Arguments
    ///
    /// * `rep` - Source [`IceReport`].
    ///
    /// # Returns
    ///
    /// Equivalent [`IceDiagnostic`].
    fn from(rep: IceReport) -> Self {
        Self {
            ice: rep.ice,
            diagnostic_type: if rep.is_error {
                IceDiagnosticType::Error
            } else {
                IceDiagnosticType::Warning
            },
            description: rep.message,
            table: rep.table,
            column: rep.column,
            row_key: None,
        }
    }
}

impl From<IceDiagnostic> for IceReport {
    /// Converts an [`IceDiagnostic`] into an [`IceReport`], preserving table and column metadata.
    ///
    /// # Arguments
    ///
    /// * `diag` - Source [`IceDiagnostic`].
    ///
    /// # Returns
    ///
    /// Equivalent [`IceReport`].
    fn from(diag: IceDiagnostic) -> Self {
        Self {
            ice: diag.ice,
            is_error: diag.diagnostic_type == IceDiagnosticType::Error,
            message: diag.description,
            table: diag.table,
            column: diag.column,
        }
    }
}

/// Strongly-typed trait implemented by every Internal Consistency Evaluator rule.
pub trait IceRule: Send + Sync {
    /// Returns the strongly-typed [`IceCode`] identifier of this rule (for example `ICE01`).
    ///
    /// # Returns
    ///
    /// [`IceCode`] uniquely identifying this rule.
    fn code(&self) -> IceCode;

    /// Returns a human-readable summary of the consistency invariant checked by this rule.
    ///
    /// # Returns
    ///
    /// Borrowed description string slice.
    fn description(&self) -> &str;

    /// Evaluates this ICE rule against `db` and returns all discovered [`IceDiagnostic`]s.
    ///
    /// # Arguments
    ///
    /// * `db` - Target relational [`Database`] to inspect.
    ///
    /// # Returns
    ///
    /// Vector of [`IceDiagnostic`] items (`Vec::new()` when the database is compliant).
    fn evaluate(&self, db: &Database) -> Vec<IceDiagnostic>;

    /// Returns whether this rule belongs to the core fast-path linker validation set.
    ///
    /// # Returns
    ///
    /// `true` if evaluated by default during `Linker::link`, `false` for extended suite rules.
    fn is_core_link_rule(&self) -> bool {
        false
    }
}

/// Compact rule registration tuple `(number, description, validator, core_link_rule)`.
pub(crate) type IceRuleSpec = (u16, &'static str, fn(&Database) -> Option<IceReport>, bool);

/// Function-backed built-in [`IceRule`] adapter wrapping a domain validator function.
#[derive(Debug, Clone, Copy)]
pub struct StandardIceRule {
    /// Strongly-typed rule code (`ICE01`..`ICE105`).
    code: IceCode,
    /// Human-readable description of the rule's invariant.
    description: &'static str,
    /// Pure validator function returning `Some(IceReport)` on violation.
    validator: fn(&Database) -> Option<IceReport>,
    /// Whether this rule runs in the core linker pass.
    core_link_rule: bool,
}

impl StandardIceRule {
    /// Constructs a new [`StandardIceRule`] from a typed [`IceCode`], description, and validator fn.
    ///
    /// # Arguments
    ///
    /// * `code` - Strongly-typed [`IceCode`] identifier.
    /// * `description` - Concise description of the rule's validation check.
    /// * `validator` - Validator function inspecting `&Database`.
    ///
    /// # Returns
    ///
    /// Constructed [`StandardIceRule`].
    #[must_use]
    pub const fn new(
        code: IceCode,
        description: &'static str,
        validator: fn(&Database) -> Option<IceReport>,
    ) -> Self {
        Self {
            code,
            description,
            validator,
            core_link_rule: false,
        }
    }

    /// Marks this [`StandardIceRule`] as part of the core linker validation pass.
    ///
    /// # Returns
    ///
    /// Updated [`StandardIceRule`] with `core_link_rule = true`.
    #[must_use]
    pub const fn as_core_link_rule(mut self) -> Self {
        self.core_link_rule = true;
        self
    }

    /// Converts a compact [`IceRuleSpec`] slice into [`StandardIceRule`]s.
    pub(crate) fn from_specs(specs: &[IceRuleSpec]) -> Vec<Self> {
        specs
            .iter()
            .map(|&(num, desc, func, core)| Self {
                code: IceCode::new(num),
                description: desc,
                validator: func,
                core_link_rule: core,
            })
            .collect()
    }
}

impl IceRule for StandardIceRule {
    fn code(&self) -> IceCode {
        self.code
    }

    fn description(&self) -> &str {
        self.description
    }

    fn evaluate(&self, db: &Database) -> Vec<IceDiagnostic> {
        (self.validator)(db)
            .into_iter()
            .map(IceDiagnostic::from)
            .collect()
    }

    fn is_core_link_rule(&self) -> bool {
        self.core_link_rule
    }
}

/// Registry and parallel/filtered execution engine for [`IceRule`] evaluators.
#[derive(Default)]
pub struct IceRegistry {
    /// Ordered collection of registered [`IceRule`] trait objects.
    rules: Vec<Box<dyn IceRule>>,
}

impl fmt::Debug for IceRegistry {
    /// Formats [`IceRegistry`] displaying the registered `rule_count`.
    ///
    /// # Arguments
    ///
    /// * `f` - Destination text formatter.
    ///
    /// # Returns
    ///
    /// [`fmt::Result`] indicating formatting outcome.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("IceRegistry")
            .field("rule_count", &self.rules.len())
            .finish()
    }
}

impl IceRegistry {
    /// Creates an empty [`IceRegistry`].
    ///
    /// # Returns
    ///
    /// Empty [`IceRegistry`] with zero registered rules.
    #[must_use]
    pub fn new() -> Self {
        Self { rules: Vec::new() }
    }

    /// Creates an [`IceRegistry`] pre-populated with all 105 standard ICE rules across all 7 domains.
    ///
    /// # Returns
    ///
    /// Populated [`IceRegistry`] sorted in ascending [`IceCode`] order (`ICE01`..`ICE105`).
    #[must_use]
    pub fn with_standard_rules() -> Self {
        let mut domain_rules = Vec::with_capacity(105);
        domain_rules.extend(super::structural::rules());
        domain_rules.extend(super::components::rules());
        domain_rules.extend(super::files::rules());
        domain_rules.extend(super::sequences::rules());
        domain_rules.extend(super::ui::rules());
        domain_rules.extend(super::system::rules());
        domain_rules.extend(super::advanced::rules());
        domain_rules.sort_by_key(StandardIceRule::code);

        let mut registry = Self::new();
        for rule in domain_rules {
            registry.register(rule);
        }
        registry
    }

    /// Appends a typed [`IceRule`] implementation to this registry.
    ///
    /// # Arguments
    ///
    /// * `rule` - Concrete [`IceRule`] evaluator to register.
    pub fn register<R: IceRule + 'static>(&mut self, rule: R) {
        self.rules.push(Box::new(rule));
    }

    /// Returns a slice of all registered [`IceRule`] trait objects.
    ///
    /// # Returns
    ///
    /// Borrowed slice of boxed [`IceRule`] evaluators.
    #[must_use]
    pub fn rules(&self) -> &[Box<dyn IceRule>] {
        &self.rules
    }

    /// Returns the strongly-typed [`IceCode`] list of all registered rules.
    ///
    /// # Returns
    ///
    /// Ordered vector of [`IceCode`] values.
    #[must_use]
    pub fn rule_codes(&self) -> Vec<IceCode> {
        self.rules.iter().map(|r| r.code()).collect()
    }

    /// Returns formatted string identifiers (`"ICE01"`, `"ICE02"`, ...) of all registered rules.
    ///
    /// # Returns
    ///
    /// Ordered vector of canonical rule code strings.
    #[must_use]
    pub fn rule_names(&self) -> Vec<String> {
        self.rules.iter().map(|r| r.code().to_string()).collect()
    }

    /// Evaluates all registered [`IceRule`]s sequentially against `db`.
    ///
    /// # Arguments
    ///
    /// * `db` - Target [`Database`] to inspect.
    ///
    /// # Returns
    ///
    /// Combined vector of [`IceDiagnostic`] items across all rules.
    #[must_use]
    pub fn execute_all(&self, db: &Database) -> Vec<IceDiagnostic> {
        let mut out = Vec::new();
        for rule in &self.rules {
            out.extend(rule.evaluate(db));
        }
        out
    }

    /// Evaluates all registered [`IceRule`]s in parallel using Rayon worker threads.
    ///
    /// # Arguments
    ///
    /// * `db` - Target [`Database`] to inspect concurrently.
    ///
    /// # Returns
    ///
    /// Combined vector of [`IceDiagnostic`] items across all rules.
    #[must_use]
    pub fn execute_parallel(&self, db: &Database) -> Vec<IceDiagnostic> {
        self.rules.par_iter().flat_map(|r| r.evaluate(db)).collect()
    }

    /// Evaluates rules matching `selected` / `suppressed` filters, returning non-fatal warnings
    /// or short-circuiting with [`MsiError::IceValidation`] on the first fatal error.
    ///
    /// # Arguments
    ///
    /// * `db` - Target [`Database`] to validate.
    /// * `selected` - Optional whitelist of ICE codes (`empty` selects all applicable rules).
    /// * `suppressed` - ICE codes to skip.
    /// * `core_only` - When `true` and `selected` is empty, runs only [`IceRule::is_core_link_rule`] rules.
    ///
    /// # Returns
    ///
    /// Vector of non-fatal [`IceReport`] warnings when no fatal ICE violation is triggered.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::IceValidation`] immediately when an active rule emits a fatal error.
    pub fn evaluate_filtered(
        &self,
        db: &Database,
        selected: &[String],
        suppressed: &[String],
        core_only: bool,
    ) -> Result<Vec<IceReport>> {
        let mut warnings = Vec::new();
        for rule in &self.rules {
            if core_only && selected.is_empty() && !rule.is_core_link_rule() {
                continue;
            }
            let code_str = rule.code().to_string();
            if !selected.is_empty() && !selected.iter().any(|s| s.eq_ignore_ascii_case(&code_str)) {
                continue;
            }
            if suppressed.iter().any(|s| s.eq_ignore_ascii_case(&code_str)) {
                continue;
            }
            for diag in rule.evaluate(db) {
                let rep = IceReport::from(diag);
                if rep.is_error {
                    return Err(MsiError::IceValidation {
                        ice: rep.ice,
                        message: rep.message,
                    });
                }
                warnings.push(rep);
            }
        }
        Ok(warnings)
    }
}
