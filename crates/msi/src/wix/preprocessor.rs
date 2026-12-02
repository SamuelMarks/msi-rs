//! `WiX` source code preprocessor.
//!
//! Implements macro expansions, variable scoping stack, conditional blocks,
//! loop unrolling (`foreach`), and file inclusions per the `WiX` Preprocessor specification.

use crate::database::summary_info::Architecture;
use crate::error::{MsiError, Result};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

/// System variable values for preprocessor macro resolution.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SystemVariables {
    /// Working directory (`$(sys.CURRENTDIR)`).
    pub current_dir: PathBuf,
    /// Source file directory (`$(sys.SOURCEFILEDIR)`).
    pub source_file_dir: PathBuf,
    /// Full source file path (`$(sys.SOURCEFILEPATH)`).
    pub source_file_path: PathBuf,
    /// Target build architecture (`$(sys.BUILDARCH)`).
    pub build_arch: Architecture,
}

impl SystemVariables {
    /// Creates [`SystemVariables`] configured for a specific target [`Architecture`].
    ///
    /// # Arguments
    ///
    /// * `arch` - Target build [`Architecture`].
    ///
    /// # Returns
    ///
    /// Initialized [`SystemVariables`] targeting `arch`.
    #[must_use]
    pub fn for_architecture(arch: Architecture) -> Self {
        Self {
            current_dir: PathBuf::from("."),
            source_file_dir: PathBuf::from("."),
            source_file_path: PathBuf::from("main.wxs"),
            build_arch: arch,
        }
    }
}

impl Default for SystemVariables {
    fn default() -> Self {
        Self::for_architecture(Architecture::X86)
    }
}

/// Variable context stack supporting scoped definitions and environment variables.
#[derive(Debug, Clone)]
pub struct PreprocessorContext {
    /// Stack of variable scopes (top of stack is deepest scope).
    scopes: Vec<HashMap<String, String>>,
    /// Custom environment variable overrides (for deterministic processing / testing).
    env_overrides: HashMap<String, String>,
    /// Search paths for `<?include?>` resolution.
    include_paths: Vec<PathBuf>,
    /// Set of already included canonical file paths (for include-once semantics).
    included_files: HashSet<PathBuf>,
    /// System variables.
    sys_vars: SystemVariables,
}

impl PreprocessorContext {
    /// Creates a new [`PreprocessorContext`] with default system variables.
    ///
    /// # Returns
    ///
    /// A new initialized context.
    #[must_use]
    pub fn new() -> Self {
        Self {
            scopes: vec![HashMap::new()],
            env_overrides: HashMap::new(),
            include_paths: Vec::new(),
            included_files: HashSet::new(),
            sys_vars: SystemVariables::default(),
        }
    }

    /// Creates a new [`PreprocessorContext`] targeting the specified [`Architecture`].
    ///
    /// # Arguments
    ///
    /// * `arch` - Target build [`Architecture`].
    ///
    /// # Returns
    ///
    /// A new [`PreprocessorContext`] configured for `arch`.
    #[must_use]
    pub fn with_architecture(arch: Architecture) -> Self {
        Self {
            scopes: vec![HashMap::new()],
            env_overrides: HashMap::new(),
            include_paths: Vec::new(),
            included_files: HashSet::new(),
            sys_vars: SystemVariables::for_architecture(arch),
        }
    }

    /// Sets the target build [`Architecture`] (`$(sys.BUILDARCH)`, `$(sys.BUILDARCHSHORT)`, `$(sys.PLATFORM)`).
    ///
    /// # Arguments
    ///
    /// * `arch` - Target build [`Architecture`].
    pub const fn set_build_arch(&mut self, arch: Architecture) {
        self.sys_vars.build_arch = arch;
    }

    /// Returns the configured target build [`Architecture`].
    ///
    /// # Returns
    ///
    /// Current target [`Architecture`].
    #[must_use]
    pub const fn build_arch(&self) -> Architecture {
        self.sys_vars.build_arch
    }

    /// Sets the system variables for this context.
    ///
    /// # Arguments
    ///
    /// * `sys_vars` - System variables.
    pub fn set_system_variables(&mut self, sys_vars: SystemVariables) {
        self.sys_vars = sys_vars;
    }

    /// Adds an include search directory.
    ///
    /// # Arguments
    ///
    /// * `path` - Directory to search when resolving `<?include ?>`.
    pub fn add_include_path(&mut self, path: impl Into<PathBuf>) {
        self.include_paths.push(path.into());
    }

    /// Returns the list of configured include search directories.
    ///
    /// # Returns
    ///
    /// Slice of configured include paths.
    #[must_use]
    pub fn include_paths(&self) -> &[PathBuf] {
        &self.include_paths
    }

    /// Overrides an environment variable in this context.
    ///
    /// # Arguments
    ///
    /// * `key` - Environment variable name.
    /// * `value` - Environment variable value.
    pub fn set_env(&mut self, key: impl Into<String>, value: impl Into<String>) {
        self.env_overrides.insert(key.into(), value.into());
    }

    /// Defines a preprocessor variable in the current (innermost) scope.
    ///
    /// # Arguments
    ///
    /// * `name` - Variable name.
    /// * `value` - Variable string value.
    pub fn define_var(&mut self, name: impl Into<String>, value: impl Into<String>) {
        let idx = self.scopes.len().saturating_sub(1);
        let key = name.into();
        let val = value.into();
        crate::error::slice_with_mut(&mut self.scopes, idx, |scope| {
            scope.insert(key, val);
        });
    }

    /// Parses and defines a variable from a definition string (e.g. `VAR=VALUE` or `VAR`).
    ///
    /// # Arguments
    ///
    /// * `def` - Definition expression.
    pub fn parse_define(&mut self, def: &str) {
        if let Some((name, val)) = def.split_once('=') {
            self.define_var(name.trim(), val.trim().trim_matches('"'));
        } else {
            self.define_var(def.trim(), "1");
        }
    }

    /// Pushes a new variable scope onto the stack.
    pub fn push_scope(&mut self) {
        self.scopes.push(HashMap::new());
    }

    /// Pops the innermost variable scope from the stack.
    pub fn pop_scope(&mut self) {
        if self.scopes.len() > 1 {
            self.scopes.pop();
        }
    }

    /// Resolves a preprocessor variable (`$(var.NAME)`).
    ///
    /// Checks scopes from innermost to outermost.
    ///
    /// # Arguments
    ///
    /// * `name` - Variable name.
    ///
    /// # Returns
    ///
    /// Optional reference to variable value.
    #[must_use]
    pub fn get_var(&self, name: &str) -> Option<&str> {
        for scope in self.scopes.iter().rev() {
            if let Some(val) = scope.get(name) {
                return Some(val.as_str());
            }
        }
        None
    }

    /// Checks if a preprocessor variable is defined.
    ///
    /// # Arguments
    ///
    /// * `name` - Variable name.
    ///
    /// # Returns
    ///
    /// `true` if defined, `false` otherwise.
    #[must_use]
    pub fn is_defined(&self, name: &str) -> bool {
        self.get_var(name).is_some()
    }

    /// Resolves an environment variable (`$(env.VAR)`).
    ///
    /// # Arguments
    ///
    /// * `name` - Environment variable name.
    ///
    /// # Returns
    ///
    /// Value string if set.
    #[must_use]
    pub fn get_env(&self, name: &str) -> Option<String> {
        if let Some(val) = self.env_overrides.get(name) {
            return Some(val.clone());
        }
        std::env::var(name).ok()
    }
}

impl Default for PreprocessorContext {
    fn default() -> Self {
        Self::new()
    }
}

/// `WiX` Preprocessor engine.
#[derive(Debug, Default)]
pub struct Preprocessor;

impl Preprocessor {
    /// Creates a new [`Preprocessor`].
    ///
    /// # Returns
    ///
    /// A new preprocessor.
    #[must_use]
    pub const fn new() -> Self {
        Self
    }

    /// Preprocesses the given `WiX` source text with the provided context.
    ///
    /// Executes:
    /// 1. Include file expansion (`<?include ?>`).
    /// 2. Foreach loops (`<?foreach ?> ... <?endforeach?>`).
    /// 3. Conditional directives (`<?if ?>`, `<?ifdef ?>`, `<?ifndef ?>`, `<?elseif ?>`, `<?else?>`, `<?endif?>`).
    /// 4. Variable and macro expansion (`$(var.X)`, `$(env.X)`, `$(sys.X)`).
    ///
    /// # Arguments
    ///
    /// * `source` - Raw `WiX` source string.
    /// * `ctx` - Preprocessor context.
    ///
    /// # Returns
    ///
    /// Fully preprocessed `WiX` XML source string.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::Preprocessor`] if any directive syntax or macro expansion fails.
    pub fn process(&self, source: &str, ctx: &mut PreprocessorContext) -> Result<String> {
        let lines: Vec<&str> = source.lines().collect();
        let (processed_lines, _) = self.process_lines(&lines, 0, ctx, true)?;
        Ok(processed_lines.join("\n"))
    }

    /// Recursively processes a slice of source lines starting at `start_idx`.
    ///
    /// Returns `(output_lines, next_line_index)`.
    ///
    /// # Arguments
    ///
    /// * `lines` - Source `WiX` XML lines split by newline.
    /// * `idx` - Zero-based index of the starting line.
    /// * `ctx` - Active variable scope and evaluation context.
    /// * `is_active` - Whether lines in the current block should be emitted.
    ///
    /// # Returns
    ///
    /// Tuple `(expanded_lines, next_line_index)` after directives are evaluated.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::Preprocessor`] on malformed directive syntax, failed includes, or `<?error?>`.
    fn process_lines(
        &self,
        lines: &[&str],
        mut idx: usize,
        ctx: &mut PreprocessorContext,
        is_active: bool,
    ) -> Result<(Vec<String>, usize)> {
        let mut out = Vec::new();

        while idx < lines.len() {
            let line = lines.get(idx).copied().unwrap_or_default();
            let trimmed = line.trim();

            if trimmed.starts_with("<?if ") {
                let (if_out, next_idx) = self.process_if_block(lines, idx, ctx, is_active)?;
                out.extend(if_out);
                idx = next_idx;
            } else if trimmed.starts_with("<?ifdef ") || trimmed.starts_with("<?ifndef ") {
                let is_neg = trimmed.starts_with("<?ifndef ");
                let prefix = if is_neg { "<?ifndef " } else { "<?ifdef " };
                let var_name = trimmed
                    .trim_start_matches(prefix)
                    .trim_end_matches("?>")
                    .trim();
                let defined = ctx.is_defined(var_name);
                let cond_val = is_active && if is_neg { !defined } else { defined };
                let (branch_lines, next_idx) =
                    self.process_lines(lines, idx.saturating_add(1), ctx, cond_val)?;
                if cond_val {
                    out.extend(branch_lines);
                }
                idx = if next_idx < lines.len() {
                    next_idx.saturating_add(1)
                } else {
                    next_idx
                };
            } else if trimmed.starts_with("<?elseif ")
                || trimmed == "<?else?>"
                || trimmed == "<?else ?>"
                || trimmed == "<?endif?>"
                || trimmed == "<?endif ?>"
            {
                return Ok((out, idx));
            } else if trimmed.starts_with("<?foreach ") {
                let (loop_out, next_idx) =
                    self.process_foreach_block(lines, idx, ctx, is_active)?;
                out.extend(loop_out);
                idx = next_idx;
            } else {
                self.process_single_directive_or_line(
                    line, trimmed, idx, ctx, is_active, &mut out,
                )?;
                idx = idx.saturating_add(1);
            }
        }

        Ok((out, idx))
    }

    /// Evaluates a `<?if ...?>` / `<?elseif ...?>` / `<?else?>` / `<?endif?>` block.
    ///
    /// # Arguments
    ///
    /// * `lines` - Source `WiX` XML lines.
    /// * `idx` - Index of the opening `<?if ...?>` line.
    /// * `ctx` - Active preprocessor variable context.
    /// * `is_active` - Whether the enclosing block is active.
    ///
    /// # Returns
    ///
    /// Tuple `(emitted_lines, index_after_endif)`.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::Preprocessor`] if condition evaluation or nested directives fail.
    fn process_if_block(
        &self,
        lines: &[&str],
        mut idx: usize,
        ctx: &mut PreprocessorContext,
        is_active: bool,
    ) -> Result<(Vec<String>, usize)> {
        let mut out = Vec::new();
        let expr = crate::error::slice_get(lines, idx)?
            .trim()
            .trim_start_matches("<?if ")
            .trim_end_matches("?>")
            .trim();
        let cond_val = is_active && self.eval_expression(expr, ctx)?;
        let mut condition_met = cond_val;

        let (branch_lines, next_idx) =
            self.process_lines(lines, idx.saturating_add(1), ctx, cond_val)?;
        if cond_val {
            out.extend(branch_lines);
        }
        idx = next_idx;

        while idx < lines.len() {
            let next_trimmed = crate::error::slice_get(lines, idx)?.trim();
            if next_trimmed.starts_with("<?elseif ") {
                let next_expr = next_trimmed
                    .trim_start_matches("<?elseif ")
                    .trim_end_matches("?>")
                    .trim();
                let branch_active =
                    is_active && !condition_met && self.eval_expression(next_expr, ctx)?;
                if branch_active {
                    condition_met = true;
                }
                let (elif_lines, after_elif) =
                    self.process_lines(lines, idx.saturating_add(1), ctx, branch_active)?;
                if branch_active {
                    out.extend(elif_lines);
                }
                idx = after_elif;
            } else if next_trimmed == "<?else?>" || next_trimmed == "<?else ?>" {
                let else_active = is_active && !condition_met;
                let (else_lines, after_else) =
                    self.process_lines(lines, idx.saturating_add(1), ctx, else_active)?;
                if else_active {
                    out.extend(else_lines);
                }
                idx = after_else;
            } else {
                break;
            }
        }

        if idx < lines.len() {
            idx = idx.saturating_add(1);
        }
        Ok((out, idx))
    }

    /// Evaluates a `<?foreach var in a;b;c ?> ... <?endforeach?>` loop block.
    ///
    /// # Arguments
    ///
    /// * `lines` - Source `WiX` XML lines.
    /// * `idx` - Index of the opening `<?foreach ...?>` line.
    /// * `ctx` - Active preprocessor variable context.
    /// * `is_active` - Whether the enclosing block is active.
    ///
    /// # Returns
    ///
    /// Tuple `(emitted_lines, index_after_endforeach)`.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::Preprocessor`] on malformed `foreach` syntax or nested body errors.
    fn process_foreach_block(
        &self,
        lines: &[&str],
        mut idx: usize,
        ctx: &mut PreprocessorContext,
        is_active: bool,
    ) -> Result<(Vec<String>, usize)> {
        let trimmed = crate::error::slice_get(lines, idx)?.trim();
        let body = trimmed
            .trim_start_matches("<?foreach ")
            .trim_end_matches("?>")
            .trim();
        let parts: Vec<&str> = body.split(" in ").collect();
        if parts.len() != 2 {
            return Err(MsiError::Preprocessor {
                line: idx.saturating_add(1),
                column: 1,
                message: format!("invalid foreach syntax: '{trimmed}'"),
            });
        }
        let loop_var = crate::error::slice_get(&parts, 0)?.trim();
        let items: Vec<&str> = crate::error::slice_get(&parts, 1)?
            .trim()
            .split(';')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .collect();

        idx = idx.saturating_add(1);
        let mut loop_body_lines = Vec::new();
        let mut depth = 1_usize;
        while idx < lines.len() {
            let cur = crate::error::slice_get(lines, idx)?.trim();
            if cur.starts_with("<?foreach ") {
                depth = depth.saturating_add(1);
            } else if cur == "<?endforeach?>" || cur == "<?endforeach ?>" {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    idx = idx.saturating_add(1);
                    break;
                }
            }
            loop_body_lines.push(lines.get(idx).copied().unwrap_or_default());
            idx = idx.saturating_add(1);
        }

        let mut out = Vec::new();
        if is_active {
            for item in items {
                ctx.push_scope();
                ctx.define_var(loop_var, item);
                let (expanded, _) = self.process_lines(&loop_body_lines, 0, ctx, true)?;
                out.extend(expanded);
                ctx.pop_scope();
            }
        }
        Ok((out, idx))
    }

    /// Processes a single-line directive (`<?include?>`, `<?define?>`, `<?undef?>`, `<?error?>`, `<?warning?>`, `<?pragma?>`) or expands macros on a normal XML line.
    ///
    /// # Arguments
    ///
    /// * `line` - Raw source line preserving indentation.
    /// * `trimmed` - Whitespace-trimmed view of `line`.
    /// * `idx` - Zero-based line index for diagnostic reporting.
    /// * `ctx` - Active preprocessor variable context.
    /// * `is_active` - Whether the enclosing block is active.
    /// * `out` - Output buffer receiving expanded XML lines.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::Preprocessor`] on missing includes, undefined macros, or `<?error?>`.
    fn process_single_directive_or_line(
        &self,
        line: &str,
        trimmed: &str,
        idx: usize,
        ctx: &mut PreprocessorContext,
        is_active: bool,
        out: &mut Vec<String>,
    ) -> Result<()> {
        if trimmed.starts_with("<?include ") {
            if is_active {
                let raw_path = trimmed
                    .trim_start_matches("<?include ")
                    .trim_end_matches("?>")
                    .trim();
                let inc_content = self.resolve_include(raw_path, ctx, idx.saturating_add(1))?;
                let sub_lines: Vec<&str> = inc_content.lines().collect();
                let (sub_processed, _) = self.process_lines(&sub_lines, 0, ctx, true)?;
                out.extend(sub_processed);
            }
        } else if trimmed.starts_with("<?define ") {
            if is_active {
                let def_body = trimmed
                    .trim_start_matches("<?define ")
                    .trim_end_matches("?>")
                    .trim();
                let parts: Vec<&str> = def_body.splitn(2, '=').collect();
                let var_name = crate::error::slice_get(&parts, 0)?.trim();
                let var_val = if parts.len() > 1 {
                    crate::error::slice_get(&parts, 1)?.trim().trim_matches('"')
                } else {
                    "1"
                };
                ctx.define_var(var_name, var_val);
            }
        } else if trimmed.starts_with("<?undef ") {
            if is_active {
                let var_name = trimmed
                    .trim_start_matches("<?undef ")
                    .trim_end_matches("?>")
                    .trim();
                let idx_scope = ctx.scopes.len().saturating_sub(1);
                crate::error::slice_get_mut(&mut ctx.scopes, idx_scope)?.remove(var_name);
            }
        } else if trimmed.starts_with("<?error ") {
            if is_active {
                let err_msg = trimmed
                    .trim_start_matches("<?error ")
                    .trim_end_matches("?>")
                    .trim();
                let expanded_msg = self.expand_macros(err_msg, ctx)?;
                return Err(MsiError::Preprocessor {
                    line: idx.saturating_add(1),
                    column: 1,
                    message: expanded_msg,
                });
            }
        } else if !trimmed.starts_with("<?warning ")
            && !trimmed.starts_with("<?pragma ")
            && is_active
        {
            out.push(self.expand_macros(line, ctx)?);
        }
        Ok(())
    }

    /// Resolves and reads an included file path.
    ///
    /// # Arguments
    ///
    /// * `raw_path` - Filesystem path for the raw path.
    /// * `ctx` - Active execution or evaluation context.
    /// * `line` - Source text line to parse.
    ///
    /// # Returns
    ///
    /// `Ok` containing the formatted or resolved string, or an error on failure.
    #[allow(
        clippy::unused_self,
        reason = "Method receiver retained for API consistency and cross-platform dispatch"
    )]
    fn resolve_include(
        &self,
        raw_path: &str,
        ctx: &mut PreprocessorContext,
        line: usize,
    ) -> Result<String> {
        let clean_path = raw_path.trim_matches('"').trim().replace('\\', "/");
        let target_path = Path::new(&clean_path);

        // 1. Direct path relative to source directory or current directory
        let mut candidates = Vec::new();
        candidates.push(ctx.sys_vars.source_file_dir.join(target_path));
        candidates.push(ctx.sys_vars.current_dir.join(target_path));
        for inc in &ctx.include_paths {
            candidates.push(inc.join(target_path));
        }

        let mut resolved = None;
        for c in candidates {
            if c.exists() && c.is_file() {
                resolved = Some(c);
                break;
            }
        }

        let Some(file_path) = resolved else {
            return Err(MsiError::Preprocessor {
                line,
                column: 1,
                message: format!("cannot resolve include file '{clean_path}'"),
            });
        };

        // Canonicalize for include-once semantics
        let canonical = file_path.canonicalize().unwrap_or(file_path);

        if ctx.included_files.contains(&canonical) {
            // Already included, skip
            return Ok(String::new());
        }

        ctx.included_files.insert(canonical.clone());

        std::fs::read_to_string(&canonical).map_err(|e| MsiError::Preprocessor {
            line,
            column: 1,
            message: format!("failed to read include file '{}': {e}", canonical.display()),
        })
    }

    /// Compares two operand strings with the specified comparison operator.
    ///
    /// # Arguments
    ///
    /// * `left` - Left-hand side operand.
    /// * `op` - Operator token or operation code.
    /// * `right` - Right-hand side operand.
    ///
    /// # Returns
    ///
    /// `true` when `left` and `right` satisfy the relational or equality operator `op`.
    fn eval_comparison(left: &str, op: &str, right: &str) -> bool {
        let l_clean = left.trim().trim_matches('"');
        let r_clean = right.trim().trim_matches('"');

        match op {
            "==" | "=" => l_clean == r_clean,
            "!=" => l_clean != r_clean,
            "~=" => l_clean.eq_ignore_ascii_case(r_clean),
            "<=" | ">=" | "<" | ">" => {
                if let (Ok(ver_l), Ok(ver_r)) = (
                    crate::package::ProductVersion::parse(l_clean),
                    crate::package::ProductVersion::parse(r_clean),
                ) {
                    match op {
                        "<=" => ver_l <= ver_r,
                        ">=" => ver_l >= ver_r,
                        "<" => ver_l < ver_r,
                        _ => ver_l > ver_r,
                    }
                } else if let (Ok(num_l), Ok(num_r)) =
                    (l_clean.parse::<i64>(), r_clean.parse::<i64>())
                {
                    match op {
                        "<=" => num_l <= num_r,
                        ">=" => num_l >= num_r,
                        "<" => num_l < num_r,
                        _ => num_l > num_r,
                    }
                } else {
                    match op {
                        "<=" => l_clean <= r_clean,
                        ">=" => l_clean >= r_clean,
                        "<" => l_clean < r_clean,
                        _ => l_clean > r_clean,
                    }
                }
            }
            _ => false,
        }
    }

    /// Evaluates a preprocessor conditional expression.
    ///
    /// # Arguments
    ///
    /// * `expr` - Expression string to evaluate.
    /// * `ctx` - Preprocessor context for variable resolution.
    ///
    /// # Returns
    ///
    /// Boolean result of evaluation.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::Preprocessor`] if macro expansion fails.
    fn eval_expression(&self, expr: &str, ctx: &PreprocessorContext) -> Result<bool> {
        let expanded = self.expand_macros(expr, ctx)?;
        Ok(Self::eval_expanded(expanded.trim()))
    }

    /// Recursively evaluates an already macro-expanded expression string.
    ///
    /// # Arguments
    ///
    /// * `trimmed` - Trimmed expression string without unexpanded macros.
    ///
    /// # Returns
    ///
    /// Boolean result of evaluation.
    fn eval_expanded(trimmed: &str) -> bool {
        // Handle logical OR: " or " or " || "
        if let Some((left, right)) = trimmed
            .split_once(" or ")
            .or_else(|| trimmed.split_once(" || "))
        {
            return Self::eval_expanded(left) || Self::eval_expanded(right);
        }

        // Handle logical AND: " and " or " && "
        if let Some((left, right)) = trimmed
            .split_once(" and ")
            .or_else(|| trimmed.split_once(" && "))
        {
            return Self::eval_expanded(left) && Self::eval_expanded(right);
        }

        // Handle logical NOT: "not " or "!"
        if let Some(rest) = trimmed.strip_prefix("not ") {
            return !Self::eval_expanded(rest);
        }
        if let Some(rest) = trimmed.strip_prefix('!') {
            return !Self::eval_expanded(rest);
        }

        // Handle comparison operators in order of precedence:
        // "!=", "==", "~=", "<=", ">=", "=", "<", ">"
        if let Some((left, right)) = trimmed.split_once("!=") {
            return Self::eval_comparison(left, "!=", right);
        }
        if let Some((left, right)) = trimmed.split_once("==") {
            return Self::eval_comparison(left, "==", right);
        }
        if let Some((left, right)) = trimmed.split_once("~=") {
            return Self::eval_comparison(left, "~=", right);
        }
        if let Some((left, right)) = trimmed.split_once("<=") {
            return Self::eval_comparison(left, "<=", right);
        }
        if let Some((left, right)) = trimmed.split_once(">=") {
            return Self::eval_comparison(left, ">=", right);
        }
        if let Some((left, right)) = trimmed.split_once('=') {
            return Self::eval_comparison(left, "=", right);
        }
        if let Some((left, right)) = trimmed.split_once('<') {
            return Self::eval_comparison(left, "<", right);
        }
        if let Some((left, right)) = trimmed.split_once('>') {
            return Self::eval_comparison(left, ">", right);
        }

        // Truthiness: non-empty, non-zero, not "false"
        match trimmed {
            "true" | "1" => true,
            "false" | "0" | "" => false,
            _ => !trimmed.is_empty(),
        }
    }

    /// Expands preprocessor macros (`$(...)`) in the input string.
    ///
    /// Supports:
    /// - `$(var.NAME)`
    /// - `$(env.VAR)`
    /// - `$(sys.CURRENTDIR)`
    /// - `$(sys.SOURCEFILEDIR)`
    /// - `$(sys.SOURCEFILEPATH)`
    ///
    /// # Arguments
    ///
    /// * `input` - Text containing preprocessor macros.
    /// * `ctx` - Preprocessor context.
    ///
    /// # Returns
    ///
    /// Expanded text string.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::Preprocessor`] if any macro variable cannot be resolved.
    pub fn expand_macros(&self, input: &str, ctx: &PreprocessorContext) -> Result<String> {
        let mut out = String::with_capacity(input.len());
        let mut cursor = 0;
        let bytes = input.as_bytes();

        while cursor < bytes.len() {
            if bytes.get(cursor).copied().unwrap_or_default() == b'$'
                && cursor.saturating_add(1) < bytes.len()
                && bytes
                    .get(cursor.saturating_add(1))
                    .copied()
                    .unwrap_or_default()
                    == b'('
            {
                // Find matching closing parenthesis considering nested parentheses
                let mut depth = 1_usize;
                let mut search_idx = cursor.saturating_add(2);
                let mut found_close = None;
                while search_idx < bytes.len() {
                    if bytes.get(search_idx).copied().unwrap_or_default() == b'(' {
                        depth = depth.saturating_add(1);
                    } else if bytes.get(search_idx).copied().unwrap_or_default() == b')' {
                        depth = depth.saturating_sub(1);
                        if depth == 0 {
                            found_close = Some(search_idx);
                            break;
                        }
                    }
                    search_idx = search_idx.saturating_add(1);
                }

                if let Some(close_idx) = found_close {
                    let macro_content = &input[cursor.saturating_add(2)..close_idx];
                    let expanded_content = self.expand_macros(macro_content, ctx)?;
                    let replacement = self.resolve_macro(&expanded_content, ctx)?;
                    out.push_str(&replacement);
                    cursor = close_idx.saturating_add(1);
                    continue;
                }
                return Err(MsiError::Preprocessor {
                    line: 1,
                    column: cursor.saturating_add(1),
                    message: format!("unclosed macro expression in '{input}'"),
                });
            }
            out.push(bytes.get(cursor).copied().unwrap_or_default() as char);
            cursor = cursor.saturating_add(1);
        }

        Ok(out)
    }

    /// Resolves advanced preprocessor functions (`$(fun.NAME(...))`).
    ///
    /// # Arguments
    ///
    /// * `expr` - Condition or script expression string.
    ///
    /// # Returns
    ///
    /// `Ok` containing the formatted or resolved string, or an error on failure.
    fn resolve_fun_macro(expr: &str) -> Result<String> {
        let Some(paren_open) = expr.find('(') else {
            return Err(MsiError::Preprocessor {
                line: 1,
                column: 1,
                message: format!("missing function argument list in '$(fun.{expr})'"),
            });
        };
        let Some(paren_close) = expr.rfind(')') else {
            return Err(MsiError::Preprocessor {
                line: 1,
                column: 1,
                message: format!("unclosed function call in '$(fun.{expr})'"),
            });
        };
        let fn_name = expr[..paren_open].trim();
        let args_str = &expr[paren_open.saturating_add(1)..paren_close];
        let raw_args: Vec<String> = if args_str.is_empty() {
            Vec::new()
        } else {
            args_str
                .split(',')
                .map(|a| a.trim().trim_matches('"').to_string())
                .collect()
        };

        match fn_name {
            "ToUpper" => {
                let s = raw_args.first().map_or("", String::as_str);
                Ok(s.to_uppercase())
            }
            "ToLower" => {
                let s = raw_args.first().map_or("", String::as_str);
                Ok(s.to_lowercase())
            }
            "SubString" => {
                let s = raw_args.first().map_or("", String::as_str);
                let start: usize = raw_args.get(1).and_then(|x| x.parse().ok()).unwrap_or(0);
                let len: usize = raw_args
                    .get(2)
                    .and_then(|x| x.parse().ok())
                    .unwrap_or(s.len());
                let sub: String = s.chars().skip(start).take(len).collect();
                Ok(sub)
            }
            "FileExists" => {
                let path_str = raw_args.first().map_or("", String::as_str);
                let exists = Path::new(path_str).exists();
                Ok(if exists {
                    "1".to_string()
                } else {
                    "0".to_string()
                })
            }
            "FormatVersion" => {
                let ver_str = raw_args.first().map_or("1.0.0", String::as_str);
                Ok(ver_str.to_string())
            }
            "AutoGuid" => {
                let seed = raw_args.join("_");
                let seed_str = if seed.is_empty() { "Seed" } else { &seed };
                let guid =
                    crate::database::tables::types::ComponentGuid::generate("AutoGuid", seed_str);
                Ok(format!("{guid}"))
            }
            other => Err(MsiError::Preprocessor {
                line: 1,
                column: 1,
                message: format!("unknown preprocessor function '$(fun.{other})'"),
            }),
        }
    }

    /// Resolves an individual macro expression (e.g. `var.NAME`, `env.VAR`, `sys.CURRENTDIR`).
    ///
    /// # Arguments
    ///
    /// * `macro_expr` - The macro expr value.
    /// * `ctx` - Active execution or evaluation context.
    ///
    /// # Returns
    ///
    /// `Ok` containing the formatted or resolved string, or an error on failure.
    #[allow(
        clippy::unused_self,
        reason = "Method receiver retained for API consistency and cross-platform dispatch"
    )]
    fn resolve_macro(&self, macro_expr: &str, ctx: &PreprocessorContext) -> Result<String> {
        if let Some(rest) = macro_expr.strip_prefix("fun.") {
            return Self::resolve_fun_macro(rest);
        }
        match macro_expr.split_once('.') {
            Some(("var", var_name)) => ctx.get_var(var_name).map_or_else(
                || {
                    Err(MsiError::Preprocessor {
                        line: 1,
                        column: 1,
                        message: format!("undefined variable '$(var.{var_name})'"),
                    })
                },
                |val| Ok(val.to_string()),
            ),
            Some(("env", env_name)) => ctx.get_env(env_name).map_or_else(
                || {
                    Err(MsiError::Preprocessor {
                        line: 1,
                        column: 1,
                        message: format!("undefined environment variable '$(env.{env_name})'"),
                    })
                },
                Ok,
            ),
            Some(("sys", "CURRENTDIR")) => {
                Ok(ctx.sys_vars.current_dir.to_string_lossy().to_string())
            }
            Some(("sys", "SOURCEFILEDIR")) => {
                Ok(ctx.sys_vars.source_file_dir.to_string_lossy().to_string())
            }
            Some(("sys", "SOURCEFILEPATH")) => {
                Ok(ctx.sys_vars.source_file_path.to_string_lossy().to_string())
            }
            Some(("sys", "BUILDARCH" | "PLATFORM")) => {
                Ok(ctx.sys_vars.build_arch.as_wix_str().to_string())
            }
            Some(("sys", "BUILDARCHSHORT")) => {
                Ok(ctx.sys_vars.build_arch.as_wix_short_str().to_string())
            }
            Some(("sys", other)) => Err(MsiError::Preprocessor {
                line: 1,
                column: 1,
                message: format!("unknown system variable '$(sys.{other})'"),
            }),
            _ => Err(MsiError::Preprocessor {
                line: 1,
                column: 1,
                message: format!("unrecognized macro syntax '$({macro_expr})'"),
            }),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Tests macro expansion with variables, environments, system directives, and dollar literals.
    #[test]
    fn test_macro_expansion() {
        let mut ctx = PreprocessorContext::new();
        ctx.define_var("AppName", "SuperInstaller");
        ctx.set_env("MY_ENV_VAR", "Production");

        let prep = Preprocessor::new();
        let input = "Name: $(var.AppName), Env: $(env.MY_ENV_VAR), Dir: $(sys.CURRENTDIR)";
        let result = prep.expand_macros(input, &ctx).unwrap_or_default();

        assert!(result.contains("Name: SuperInstaller"));
        assert!(result.contains("Env: Production"));
        assert!(result.contains("Dir: ."));

        // System source variables
        assert_eq!(
            prep.expand_macros("$(sys.SOURCEFILEDIR)", &ctx)
                .unwrap_or_default(),
            "."
        );
        assert_eq!(
            prep.expand_macros("$(sys.SOURCEFILEPATH)", &ctx)
                .unwrap_or_default(),
            "main.wxs"
        );

        // Dollar sign edge cases (not a macro)
        assert_eq!(
            prep.expand_macros("trailing$", &ctx).unwrap_or_default(),
            "trailing$"
        );
        assert_eq!(
            prep.expand_macros("dollar$word", &ctx).unwrap_or_default(),
            "dollar$word"
        );

        // Undefined variable error
        assert!(prep.expand_macros("$(var.MissingVar)", &ctx).is_err());
        assert!(prep.expand_macros("$(env.MissingEnv)", &ctx).is_err());
        assert!(prep.expand_macros("$(sys.UnknownSys)", &ctx).is_err());
        assert!(prep.expand_macros("$(badmacro)", &ctx).is_err());
    }

    /// Tests conditional directives: if, elseif, else, ifdef, and ifndef.
    #[test]
    fn test_conditional_directives() {
        let mut ctx = PreprocessorContext::new();
        ctx.define_var("Platform", "x64");
        ctx.define_var("Release", "1");

        let prep = Preprocessor::new();
        let source = r#"
<?if $(var.Platform) = "x86"?>
<Component Id="x86Comp" />
<?elseif $(var.Platform) = "x64"?>
<Component Id="x64Comp" />
<?else?>
<Component Id="OtherComp" />
<?endif?>
<?ifdef Release?>
<Optimization Level="Full" />
<?endif?>
<?ifndef Debug?>
<Debug Info="None" />
<?endif?>
"#;

        let result = prep.process(source, &mut ctx).unwrap_or_default();
        assert!(!result.contains("x86Comp"));
        assert!(result.contains("x64Comp"));
        assert!(!result.contains("OtherComp"));
        assert!(result.contains("Optimization Level=\"Full\""));
        assert!(result.contains("Debug Info=\"None\""));
    }

    /// Tests foreach loop iteration and whitespace handling.
    #[test]
    fn test_foreach_loop() {
        let mut ctx = PreprocessorContext::new();
        let prep = Preprocessor::new();

        let source = r#"
<?foreach LANG in en-US;fr-FR;de-DE?>
<Resource Language="$(var.LANG)" />
<?endforeach?>
"#;

        let result = prep.process(source, &mut ctx).unwrap_or_default();
        assert!(result.contains("<Resource Language=\"en-US\" />"));
        assert!(result.contains("<Resource Language=\"fr-FR\" />"));
        assert!(result.contains("<Resource Language=\"de-DE\" />"));

        let source_spaced = r#"
<?foreach ITEM in a;b?>
<Item Value="$(var.ITEM)" />
<?endforeach ?>
"#;
        let res_spaced = prep.process(source_spaced, &mut ctx).unwrap_or_default();
        assert!(res_spaced.contains("<Item Value=\"a\" />"));
    }

    /// Tests variable definition and un-definition within preprocessor contexts.
    #[test]
    fn test_define_and_undef() {
        let mut ctx = PreprocessorContext::new();
        let prep = Preprocessor::new();

        let source = r#"
<?define CustomVal="Alpha"?>
<?define BareFlag?>
<Value>$(var.CustomVal)_$(var.BareFlag)</Value>
<?undef CustomVal?>
<?ifndef CustomVal?>
<Unset>True</Unset>
<?endif?>
"#;

        let result = prep.process(source, &mut ctx).unwrap_or_default();
        assert!(result.contains("<Value>Alpha_1</Value>"));
        assert!(result.contains("<Unset>True</Unset>"));
    }

    /// Tests expression evaluations with comparisons and boolean logic operators.
    #[test]
    fn test_expression_operators() {
        let mut ctx = PreprocessorContext::new();
        ctx.define_var("Number", "500");
        let prep = Preprocessor::new();

        assert_eq!(prep.eval_expression("$(var.Number) = 500", &ctx), Ok(true));
        assert_eq!(prep.eval_expression("$(var.Number) == 500", &ctx), Ok(true));
        assert_eq!(prep.eval_expression("$(var.Number) != 400", &ctx), Ok(true));
        assert_eq!(prep.eval_expression("$(var.Number) > 400", &ctx), Ok(true));
        assert_eq!(prep.eval_expression("$(var.Number) >= 500", &ctx), Ok(true));
        assert_eq!(prep.eval_expression("$(var.Number) < 600", &ctx), Ok(true));
        assert_eq!(prep.eval_expression("$(var.Number) <= 500", &ctx), Ok(true));
        assert_eq!(prep.eval_expression("true", &ctx), Ok(true));
        assert_eq!(prep.eval_expression("false", &ctx), Ok(false));

        // Logical operators: and, or, not, &&, ||, !
        assert_eq!(
            prep.eval_expression("$(var.Number) = 500 and 1 = 1", &ctx),
            Ok(true)
        );
        assert_eq!(
            prep.eval_expression("$(var.Number) = 500 && 1 = 1", &ctx),
            Ok(true)
        );
        assert_eq!(
            prep.eval_expression("$(var.Number) = 400 or 1 = 1", &ctx),
            Ok(true)
        );
        assert_eq!(
            prep.eval_expression("$(var.Number) = 400 || 1 = 1", &ctx),
            Ok(true)
        );
        assert_eq!(prep.eval_expression("0 or 0", &ctx), Ok(false));
        assert_eq!(prep.eval_expression("1 or 0", &ctx), Ok(true));
        assert_eq!(prep.eval_expression("0 and 1", &ctx), Ok(false));
        assert_eq!(prep.eval_expression("1 and 0", &ctx), Ok(false));
        assert_eq!(prep.eval_expression("1 and 1", &ctx), Ok(true));
        assert_eq!(
            prep.eval_expression("not $(var.Number) = 400", &ctx),
            Ok(true)
        );
        assert_eq!(prep.eval_expression("!false", &ctx), Ok(true));

        // Case-insensitive string comparison: ~=
        assert_eq!(
            prep.eval_expression("\"Release\" ~= \"release\"", &ctx),
            Ok(true)
        );
        assert_eq!(
            prep.eval_expression("\"Release\" ~= \"debug\"", &ctx),
            Ok(false)
        );

        // Version comparisons
        assert_eq!(
            prep.eval_expression("\"2.1.0\" >= \"2.0.0\"", &ctx),
            Ok(true)
        );
        assert_eq!(
            prep.eval_expression("\"1.0.0\" < \"2.0.0\"", &ctx),
            Ok(true)
        );
        assert_eq!(
            prep.eval_expression("\"3.2.1\" > \"3.2.0\"", &ctx),
            Ok(true)
        );
        assert_eq!(
            prep.eval_expression("\"1.5.0\" <= \"1.5.0\"", &ctx),
            Ok(true)
        );
    }

    /// Tests advanced preprocessor functions: `ToUpper`, `ToLower`, `SubString`, `FormatVersion`, `AutoGuid`, `FileExists`.
    #[test]
    fn test_advanced_preprocessor_functions() {
        let mut ctx = PreprocessorContext::new();
        ctx.define_var("RawName", "superInstaller");

        let prep = Preprocessor::new();
        assert_eq!(
            prep.expand_macros("$(fun.ToUpper($(var.RawName)))", &ctx)
                .unwrap_or_default(),
            "SUPERINSTALLER"
        );
        assert_eq!(
            prep.expand_macros("$(fun.ToLower(\"UPPER\"))", &ctx)
                .unwrap_or_default(),
            "upper"
        );
        assert_eq!(
            prep.expand_macros("$(fun.SubString(\"abcdef\", 1, 3))", &ctx)
                .unwrap_or_default(),
            "bcd"
        );
        assert_eq!(
            prep.expand_macros("$(fun.FormatVersion(\"2.0.1\", \"x.y.z\"))", &ctx)
                .unwrap_or_default(),
            "2.0.1"
        );

        let guid = prep
            .expand_macros("$(fun.AutoGuid(\"Comp\", \"Dir\"))", &ctx)
            .unwrap_or_default();
        assert!(guid.starts_with('{'));
        assert!(guid.ends_with('}'));

        let temp_dir = std::env::temp_dir();
        let exists_test_file = temp_dir.join("fun_file_exists.txt");
        drop(std::fs::write(&exists_test_file, "content"));
        let exists_str = prep
            .expand_macros(
                &format!("$(fun.FileExists(\"{}\"))", exists_test_file.display()),
                &ctx,
            )
            .unwrap_or_default();
        assert_eq!(exists_str, "1");
        let not_exists_str = prep
            .expand_macros("$(fun.FileExists(\"/nonexistent/file/path\"))", &ctx)
            .unwrap_or_default();
        assert_eq!(not_exists_str, "0");
        drop(std::fs::remove_file(exists_test_file));

        // Error cases for invalid function syntax
        assert!(prep.expand_macros("$(fun.NoParen)", &ctx).is_err());
        assert!(prep.expand_macros("$(fun.NoClose(123)", &ctx).is_err());
        assert!(Preprocessor::resolve_fun_macro("NoClose(abc").is_err());
        assert!(prep.expand_macros("$(fun.UnknownFunc(1))", &ctx).is_err());

        // sys.BUILDARCH
        let arch = prep
            .expand_macros("$(sys.BUILDARCH)", &ctx)
            .unwrap_or_default();
        assert_ne!(arch, "");
    }

    /// Tests preprocessor warnings, pragmas, errors, and variable definition parsing.
    #[test]
    fn test_pragmas_warnings_errors_and_parse_define() {
        let mut ctx = PreprocessorContext::new();
        ctx.parse_define("DEF_KEY=DEF_VAL");
        ctx.parse_define("FLAG_KEY");
        assert_eq!(ctx.get_var("DEF_KEY"), Some("DEF_VAL"));
        assert_eq!(ctx.get_var("FLAG_KEY"), Some("1"));

        let prep = Preprocessor::new();
        let source = r#"
<?pragma warning disable 1024 ?>
<?warning Compilation is proceeding ?>
<Component Id="TestComp" />
"#;
        let processed = prep.process(source, &mut ctx).unwrap_or_default();
        assert!(processed.contains("<Component Id=\"TestComp\" />"));

        let error_source = "
<?error Critical failure in build ?>
";
        assert!(prep.process(error_source, &mut ctx).is_err());
    }

    /// Tests preprocessor scopes, include path resolution, include-once, and directory include checks.
    #[test]
    fn test_context_scopes_and_includes() {
        let mut ctx = PreprocessorContext::new();
        ctx.define_var("A", "1");
        assert_eq!(ctx.get_var("A"), Some("1"));

        ctx.push_scope();
        ctx.define_var("A", "2");
        assert_eq!(ctx.get_var("A"), Some("2"));

        ctx.pop_scope();
        assert_eq!(ctx.get_var("A"), Some("1"));
        // Pop when only root scope exists (scopes.len() == 1) exercises false branch
        ctx.pop_scope();
        assert_eq!(ctx.get_var("A"), Some("1"));

        ctx.add_include_path("/tmp/nonexistent");
        let prep = Preprocessor::new();
        // Including nonexistent file should error
        assert!(prep
            .process("<?include \"missing.wxi\"?>", &mut ctx)
            .is_err());

        // Test successful include file resolution and include-once semantics
        let temp_dir = std::env::temp_dir().join(format!("msi_inc_test_{}", std::process::id()));
        drop(std::fs::create_dir_all(&temp_dir));
        let inc_file = temp_dir.join("msi_test_include.wxi");
        assert!(std::fs::write(&inc_file, "<IncludedContent Value=\"1\" />\n").is_ok());
        ctx.add_include_path(&temp_dir);

        let inc_source =
            "<?include \"msi_test_include.wxi\"?>\n<?include \"msi_test_include.wxi\"?>";
        let content = prep.process(inc_source, &mut ctx).unwrap_or_default();
        let matches = content.matches("<IncludedContent").count();
        assert_eq!(matches, 1);

        // Include candidate that exists but is a directory (exercises is_file() false branch)
        let sub_dir = temp_dir.join("sub_dir_inc");
        assert!(std::fs::create_dir_all(&sub_dir).is_ok());
        assert!(prep
            .process("<?include \"sub_dir_inc\"?>", &mut ctx)
            .is_err());

        // Invalid UTF-8 include file test (triggers read_to_string failure even when running as root)
        let invalid_utf8_inc = temp_dir.join("invalid_utf8.wxi");
        assert!(std::fs::write(&invalid_utf8_inc, [0xFF, 0xFE, 0xFD]).is_ok());
        let inc_expr = format!("<?include \"{}\"?>", invalid_utf8_inc.display());
        assert!(prep.process(&inc_expr, &mut ctx).is_err());

        drop(std::fs::remove_dir_all(&temp_dir));
    }

    /// Tests `Preprocessor::default`, `PreprocessorContext::default`, `set_system_variables`, and `process`.
    #[test]
    fn test_preprocessor_default_and_set_system_variables() {
        let mut def_ctx = PreprocessorContext::default();
        assert_eq!(def_ctx.build_arch(), Architecture::X86);
        def_ctx.define_var("K", "V");
        assert_eq!(def_ctx.get_var("K"), Some("V"));

        let mut ctx = PreprocessorContext::with_architecture(Architecture::Arm64);
        assert_eq!(ctx.build_arch(), Architecture::Arm64);
        let prep = Preprocessor;
        assert_eq!(
            prep.expand_macros(
                "$(sys.BUILDARCH)|$(sys.BUILDARCHSHORT)|$(sys.PLATFORM)",
                &ctx
            )
            .unwrap_or_default(),
            "arm64|a64|arm64"
        );

        ctx.set_build_arch(Architecture::X64);
        assert_eq!(ctx.build_arch(), Architecture::X64);
        assert_eq!(
            prep.expand_macros(
                "$(sys.BUILDARCH)|$(sys.BUILDARCHSHORT)|$(sys.PLATFORM)",
                &ctx
            )
            .unwrap_or_default(),
            "x64|x64|x64"
        );

        let sys_vars = SystemVariables {
            current_dir: PathBuf::from("/tmp"),
            source_file_dir: PathBuf::from("/tmp"),
            source_file_path: PathBuf::from("/tmp/main.wxs"),
            build_arch: Architecture::X64,
        };
        ctx.set_system_variables(sys_vars);

        let res = prep
            .process("<Wix><Product/></Wix>", &mut ctx)
            .unwrap_or_default();
        assert!(res.contains("<Product/>"));
    }

    /// Tests conditional directives: active else, inactive else, elseif false, ifdef missing, ifndef present, and unclosed blocks.
    #[test]
    fn test_preprocessor_conditionals_branches() {
        let mut ctx = PreprocessorContext::new();
        ctx.define_var("DefinedVar", "yes");
        let prep = Preprocessor::new();

        // Active else branch with elseif false
        let source1 = "\n<?if 0?>\n<FalseIf/>\n<?elseif 0?>\n<FalseElif/>\n<?elseif 1?>\n<TrueElif/>\n<?else ?>\n<FalseElse/>\n<?endif ?>\n";
        let res1 = prep.process(source1, &mut ctx).unwrap_or_default();
        assert!(!res1.contains("<FalseIf/>"));
        assert!(!res1.contains("<FalseElif/>"));
        assert!(res1.contains("<TrueElif/>"));
        assert!(!res1.contains("<FalseElse/>"));

        // True else branch
        let source2 = "\n<?if 0?>\n<FalseIf/>\n<?else?>\n<TrueElse/>\n<?endif?>\n";
        let res2 = prep.process(source2, &mut ctx).unwrap_or_default();
        assert!(res2.contains("<TrueElse/>"));

        // ifdef with undefined var, ifndef with defined var
        let source3 = "\n<?ifdef UndefinedVar?>\n<FalseIfDef/>\n<?endif?>\n<?ifndef DefinedVar?>\n<FalseIfNDef/>\n<?endif?>\n";
        let res3 = prep.process(source3, &mut ctx).unwrap_or_default();
        assert!(!res3.contains("<FalseIfDef/>"));
        assert!(!res3.contains("<FalseIfNDef/>"));

        // Incomplete / unclosed conditional blocks
        assert!(prep.process("<?if 1?> <Incomplete/>", &mut ctx).is_ok());
        assert!(prep
            .process("<?ifdef DefinedVar?> <Incomplete/>", &mut ctx)
            .is_ok());
        assert!(prep
            .process("<?ifndef UndefinedVar?> <Incomplete/>", &mut ctx)
            .is_ok());

        assert!(prep
            .process("<?if 1?> <Line1/>\n<Line2/>", &mut ctx)
            .is_ok());
        assert!(prep
            .process("<?ifdef DefinedVar?> <Line1/>\n<Line2/>", &mut ctx)
            .is_ok());
        assert!(prep
            .process("<?ifndef UndefinedVar?> <Line1/>\n<Line2/>", &mut ctx)
            .is_ok());
    }

    /// Tests nested conditional blocks, inactive directives, and foreach loops.
    #[test]
    fn test_preprocessor_conditionals_nested_and_loops() {
        let mut ctx = PreprocessorContext::new();
        ctx.define_var("DefinedVar", "yes");
        let prep = Preprocessor::new();

        // Inactive conditional block containing nested directives
        let source4 = "\n<?if 0?>\n<?define InactiveDef=\"val\"?>\n<?undef InactiveDef?>\n<?include \"ignored.wxi\"?>\n<?error Ignored error ?>\n<?foreach X in 1;2;3?>\n<IgnoredLoop/>\n<?endforeach?>\n<IgnoredContent/>\n<?endif?>\n";
        let res4 = prep.process(source4, &mut ctx).unwrap_or_default();
        assert!(!res4.contains("<IgnoredContent/>"));

        // Invalid foreach syntax
        assert!(prep
            .process("<?foreach BAD_SYNTAX?>\n<?endforeach?>", &mut ctx)
            .is_err());

        // Nested foreach loops
        let nested_source = "\n<?foreach A in 1;2?>\n<?foreach B in x;y?>\n<Item Value=\"$(var.A)_$(var.B)\"/>\n<?endforeach?>\n<?endforeach?>\n";
        let res_nested = prep.process(nested_source, &mut ctx).unwrap_or_default();
        assert!(res_nested.contains("<Item Value=\"1_x\"/>"));
        assert!(res_nested.contains("<Item Value=\"2_y\"/>"));

        // Inactive nested conditionals
        let inactive_nested = "\n<?if 0?>\n<?if 1?>\n<NestedA/>\n<?elseif 1?>\n<NestedB/>\n<?else?>\n<NestedC/>\n<?endif?>\n<?ifdef DefinedVar?>\n<NestedDef/>\n<?endif?>\n<?ifndef UndefinedVar?>\n<NestedNoDef/>\n<?endif?>\n<?endif?>\n";
        assert!(prep.process(inactive_nested, &mut ctx).is_ok());

        // condition_met true before elseif and else
        let condition_met_first = "\n<?if 1?>\n<TrueIfBranch/>\n<?elseif 1?>\n<IgnoredElif/>\n<?else?>\n<IgnoredElse/>\n<?endif?>\n";
        let cond_res = prep
            .process(condition_met_first, &mut ctx)
            .unwrap_or_default();
        assert!(cond_res.contains("<TrueIfBranch/>"));

        // Unclosed foreach loop
        let unclosed_foreach = "<?foreach ITEM in 1;2?>\n<Item Value=\"$(var.ITEM)\"/>";
        assert!(prep.process(unclosed_foreach, &mut ctx).is_ok());
    }

    /// Tests extended expressions: numeric comparisons, string comparisons, truthiness, unknown op, and unclosed macros.
    #[test]
    fn test_preprocessor_expressions_extended() {
        let ctx = PreprocessorContext::new();
        let prep = Preprocessor::new();

        // Integer comparisons
        assert_eq!(prep.eval_expression("10 < 20", &ctx), Ok(true));
        assert_eq!(prep.eval_expression("10 <= 10", &ctx), Ok(true));
        assert_eq!(prep.eval_expression("20 > 10", &ctx), Ok(true));
        assert_eq!(prep.eval_expression("20 >= 20", &ctx), Ok(true));

        // Fallback string comparisons (non-numeric, non-version)
        assert_eq!(
            prep.eval_expression("\"apple\" < \"banana\"", &ctx),
            Ok(true)
        );
        assert_eq!(
            prep.eval_expression("\"apple\" <= \"banana\"", &ctx),
            Ok(true)
        );
        assert_eq!(
            prep.eval_expression("\"banana\" > \"apple\"", &ctx),
            Ok(true)
        );
        assert_eq!(
            prep.eval_expression("\"banana\" >= \"apple\"", &ctx),
            Ok(true)
        );

        // Truthiness
        assert_eq!(prep.eval_expression("0", &ctx), Ok(false));
        assert_eq!(prep.eval_expression("", &ctx), Ok(false));
        assert_eq!(
            prep.eval_expression("\"some_arbitrary_string\"", &ctx),
            Ok(true)
        );

        // Unknown comparison operator fallback
        assert!(!Preprocessor::eval_comparison("a", "??", "b"));

        // Unclosed macro error
        assert!(prep.expand_macros("$(unclosed_macro", &ctx).is_err());
    }

    /// Tests advanced functions with default arguments: `SubString` defaults, `FormatVersion` default, `AutoGuid` default.
    #[test]
    fn test_advanced_functions_defaults() {
        let ctx = PreprocessorContext::new();
        let prep = Preprocessor::new();

        assert_eq!(
            prep.expand_macros("$(fun.SubString())", &ctx)
                .unwrap_or_default(),
            ""
        );
        assert_eq!(
            prep.expand_macros("$(fun.SubString(\"hello\"))", &ctx)
                .unwrap_or_default(),
            "hello"
        );
        assert_eq!(
            prep.expand_macros("$(fun.FormatVersion())", &ctx)
                .unwrap_or_default(),
            "1.0.0"
        );
        let auto_guid_default = prep
            .expand_macros("$(fun.AutoGuid())", &ctx)
            .unwrap_or_default();
        assert!(auto_guid_default.starts_with('{'));
    }

    /// Tests error propagation branches across all conditional directives, loops, includes, errors, and boolean logic expressions.
    #[test]
    fn test_preprocessor_error_propagation_branches() {
        let mut ctx = PreprocessorContext::new();
        let prep = Preprocessor::new();

        // 1. eval_expression failure inside <?if ?> (line 265)
        assert!(prep
            .process(
                "<?if $(var.NO_SUCH_VAR) ?>\n<Content/>\n<?endif?>",
                &mut ctx
            )
            .is_err());

        // 2. process_lines failure inside <?if ?> (line 269)
        assert!(prep
            .process("<?if 1 = 1 ?>\n<?error ErrorInIf ?>\n<?endif?>", &mut ctx)
            .is_err());

        // 3. eval_expression failure inside <?elseif ?> (line 284)
        assert!(prep
            .process(
                "<?if 0 ?>\n<If/>\n<?elseif $(var.NO_SUCH_VAR) ?>\n<Elif/>\n<?endif?>",
                &mut ctx
            )
            .is_err());

        // 4. process_lines failure inside <?elseif ?> (line 290)
        assert!(prep
            .process(
                "<?if 0 ?>\n<If/>\n<?elseif 1 = 1 ?>\n<?error ErrorInElif ?>\n<?endif?>",
                &mut ctx
            )
            .is_err());

        // 5. process_lines failure inside <?else ?> (line 299)
        assert!(prep
            .process(
                "<?if 0 ?>\n<If/>\n<?else?>\n<?error ErrorInElse ?>\n<?endif?>",
                &mut ctx
            )
            .is_err());

        // 6. process_lines failure inside <?ifdef ?> (line 319)
        ctx.define_var("DefinedVar", "1");
        assert!(prep
            .process(
                "<?ifdef DefinedVar ?>\n<?error ErrorInIfDef ?>\n<?endif?>",
                &mut ctx
            )
            .is_err());

        // 7. process_lines failure inside <?ifndef ?> (line 334)
        assert!(prep
            .process(
                "<?ifndef NotDefinedVar ?>\n<?error ErrorInIfNDef ?>\n<?endif?>",
                &mut ctx
            )
            .is_err());

        // 8. process_lines failure inside <?foreach ?> loop body (line 395)
        assert!(prep
            .process(
                "<?foreach X in 1 ?>\n<?error ErrorInForEach ?>\n<?endforeach?>",
                &mut ctx
            )
            .is_err());

        // 9. process_lines failure inside <?include ?> included content (line 408)
        let temp_dir = std::env::temp_dir().join(format!("msi_inc_err_{}", std::process::id()));
        drop(std::fs::create_dir_all(&temp_dir));
        let err_inc_file = temp_dir.join("err_include.wxi");
        assert!(std::fs::write(&err_inc_file, "<?error IncludedError ?>\n").is_ok());
        ctx.add_include_path(&temp_dir);
        assert!(prep
            .process("<?include \"err_include.wxi\" ?>", &mut ctx)
            .is_err());
        drop(std::fs::remove_dir_all(&temp_dir));

        // 10. expand_macros failure inside <?error ?> (line 444)
        assert!(prep
            .process("<?error $(var.UNDEFINED_IN_ERROR) ?>", &mut ctx)
            .is_err());

        // 11. expand_macros failure inside eval_expression (line 563)
        assert!(prep
            .eval_expression("$(var.UNDEFINED_VAR) = 1", &ctx)
            .is_err());

        // 12. Logical OR left and right error branches (line 571)
        assert!(prep
            .eval_expression("$(var.UNDEFINED_VAR) or 1", &ctx)
            .is_err());
        assert!(prep
            .eval_expression("0 or $(var.UNDEFINED_VAR)", &ctx)
            .is_err());
        assert!(prep
            .eval_expression("$(var.UNDEFINED_VAR) || 1", &ctx)
            .is_err());
        assert!(prep
            .eval_expression("0 || $(var.UNDEFINED_VAR)", &ctx)
            .is_err());

        // 13. Logical AND left and right error branches (line 579)
        assert!(prep
            .eval_expression("$(var.UNDEFINED_VAR) and 1", &ctx)
            .is_err());
        assert!(prep
            .eval_expression("1 and $(var.UNDEFINED_VAR)", &ctx)
            .is_err());
        assert!(prep
            .eval_expression("$(var.UNDEFINED_VAR) && 1", &ctx)
            .is_err());
        assert!(prep
            .eval_expression("1 && $(var.UNDEFINED_VAR)", &ctx)
            .is_err());

        // 14. Logical NOT rest error branches (line 584, 587)
        assert!(prep
            .eval_expression("not $(var.UNDEFINED_VAR)", &ctx)
            .is_err());
        assert!(prep.eval_expression("!$(var.UNDEFINED_VAR)", &ctx).is_err());

        // 15. Nested macro expansion error in expand_macros (line 672)
        assert!(prep
            .expand_macros("$(fun.ToUpper($(var.UNDEFINED_IN_FUN)))", &ctx)
            .is_err());
    }
}
