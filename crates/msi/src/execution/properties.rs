//! MSI Property & Expression Evaluation Engine.
//!
//! Grounded directly in official Microsoft Windows Installer SDK:
//! - Property scoping & accessibility:
//!   - Public properties (uppercase letters `[A-Z_0-9]`, can be set via CLI/UI).
//!   - Private properties (contains lowercase `[a-z]`, session-internal).
//!   - Restricted public properties enforcement.
//! - Expression evaluation:
//!   - Logical operators: `AND`, `OR`, `NOT`, `XOR`.
//!   - Bitwise operators: `&`, `|`.
//!   - Comparison operators: `=`, `<>`, `<`, `>`, `<=`, `>=`, and case-insensitive `~=`, `~<>`, etc.
//!   - Substring & pattern operators: `><` (contains), `<<` (starts with), `>>` (ends with),
//!     and case-insensitive variants `~><`, `~<<`, `~>>`.
//!   - Feature & Component state symbols: `&Feature`, `!Feature`, `$Component`, `?Component`.
//! - Formatted string engine:
//!   - `[PropertyName]`: Expand property.
//!   - `[\#FileKey]`: Resolved file path.
//!   - `[\$ComponentKey]`: Target directory of component.
//!   - `[\%EnvVar]`: System environment variable.
//!   - Escape sequences: `[\[]`, `[\]]`, `[\{]`, `[\}]`.

use crate::error::{MsiError, Result};
use std::collections::HashMap;

/// Installation states for Features and Components in MSI expressions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum InstallState {
    /// State is unknown (uninitialized).
    #[default]
    Unknown = -1,
    /// Not installed / absent.
    Absent = 2,
    /// Installed to run locally.
    Local = 3,
    /// Installed to run from source / CD / network.
    Source = 4,
    /// Advertised state.
    Advertised = 5,
}

impl InstallState {
    /// Converts integer value to [`InstallState`].
    ///
    /// # Arguments
    ///
    /// * `val` - Value to store, format, or evaluate.
    ///
    /// # Returns
    ///
    /// `Some(Self)` if found, or `None` if absent.
    #[must_use]
    pub const fn from_i32(val: i32) -> Option<Self> {
        match val {
            2 => Some(Self::Absent),
            3 => Some(Self::Local),
            4 => Some(Self::Source),
            5 => Some(Self::Advertised),
            _ => None,
        }
    }

    /// Returns numeric value corresponding to MSI state constants.
    ///
    /// # Returns
    ///
    /// Standard Windows Installer `INSTALLSTATE_*` integer code (`-1` to `5`).
    #[must_use]
    pub const fn as_i32(self) -> i32 {
        self as i32
    }
}

/// Execution session properties and lookup context for expressions and formatted strings.
#[derive(Debug, Clone, Default)]
pub struct EvaluationContext {
    /// Property table mapping property name to string value.
    properties: HashMap<String, String>,
    /// Feature requested action state (`&Feature`).
    feature_action_states: HashMap<String, InstallState>,
    /// Feature installed state (`!Feature`).
    feature_installed_states: HashMap<String, InstallState>,
    /// Component requested action state (`$Component`).
    component_action_states: HashMap<String, InstallState>,
    /// Component installed state (`?Component`).
    component_installed_states: HashMap<String, InstallState>,
    /// Resolved file key paths (`[#FileKey]`).
    file_paths: HashMap<String, String>,
    /// Resolved component directories (`[$ComponentKey]`).
    component_directories: HashMap<String, String>,
}

impl EvaluationContext {
    /// Creates a new empty [`EvaluationContext`].
    ///
    /// # Returns
    ///
    /// A new [`EvaluationContext`].
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Checks if a property name is public (consists only of uppercase ASCII, digits, and underscore).
    ///
    /// # Arguments
    ///
    /// * `name` - Property name.
    ///
    /// # Returns
    ///
    /// `true` if public, `false` if private.
    #[must_use]
    pub fn is_public_property(name: &str) -> bool {
        !name.is_empty()
            && name
                .chars()
                .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_')
            && crate::database::PropertyName::new(name).is_ok_and(|p| p.is_public())
    }

    /// Sets a property value.
    ///
    /// # Arguments
    ///
    /// * `name` - Property name.
    /// * `value` - String value.
    pub fn set_property(&mut self, name: impl Into<String>, value: impl Into<String>) {
        self.properties.insert(name.into(), value.into());
    }

    /// Retrieves a property value, or None if unset.
    ///
    /// # Arguments
    ///
    /// * `name` - Property name.
    ///
    /// # Returns
    ///
    /// String slice.
    #[must_use]
    pub fn get_property(&self, name: &str) -> Option<&str> {
        self.properties.get(name).map(String::as_str)
    }

    /// Removes a property.
    ///
    /// # Arguments
    ///
    /// * `name` - Property name.
    pub fn remove_property(&mut self, name: &str) {
        self.properties.remove(name);
    }

    /// Retrieves the requested action state of a feature.
    ///
    /// # Arguments
    /// * `name` - Feature name.
    ///
    /// # Returns
    ///
    /// Requested [`InstallState`] (`&Feature`), or [`InstallState::Unknown`] if unset.
    #[must_use]
    pub fn get_feature_action_state(&self, name: &str) -> InstallState {
        self.feature_action_states
            .get(name)
            .copied()
            .unwrap_or(InstallState::Unknown)
    }

    /// Retrieves the installed state of a feature.
    ///
    /// # Arguments
    /// * `name` - Feature name.
    ///
    /// # Returns
    ///
    /// Currently installed [`InstallState`] (`!Feature`), or [`InstallState::Unknown`] if unset.
    #[must_use]
    pub fn get_feature_installed_state(&self, name: &str) -> InstallState {
        self.feature_installed_states
            .get(name)
            .copied()
            .unwrap_or(InstallState::Unknown)
    }

    /// Sets the requested action state of a feature.
    ///
    /// # Arguments
    /// * `name` - Feature name.
    /// * `state` - Install state.
    pub fn set_feature_action_state(&mut self, name: impl Into<String>, state: InstallState) {
        self.feature_action_states.insert(name.into(), state);
    }

    /// Sets the installed state of a feature.
    ///
    /// # Arguments
    /// * `name` - Feature name.
    /// * `state` - Install state.
    pub fn set_feature_installed_state(&mut self, name: impl Into<String>, state: InstallState) {
        self.feature_installed_states.insert(name.into(), state);
    }

    /// Retrieves the requested action state of a component.
    ///
    /// # Arguments
    /// * `name` - Component name.
    ///
    /// # Returns
    ///
    /// Requested [`InstallState`] (`$Component`), or [`InstallState::Unknown`] if unset.
    #[must_use]
    pub fn get_component_action_state(&self, name: &str) -> InstallState {
        self.component_action_states
            .get(name)
            .copied()
            .unwrap_or(InstallState::Unknown)
    }

    /// Retrieves the installed state of a component.
    ///
    /// # Arguments
    /// * `name` - Component name.
    ///
    /// # Returns
    ///
    /// Currently installed [`InstallState`] (`?Component`), or [`InstallState::Unknown`] if unset.
    #[must_use]
    pub fn get_component_installed_state(&self, name: &str) -> InstallState {
        self.component_installed_states
            .get(name)
            .copied()
            .unwrap_or(InstallState::Unknown)
    }

    /// Sets the requested action state of a component.
    ///
    /// # Arguments
    /// * `name` - Component name.
    /// * `state` - Install state.
    pub fn set_component_action_state(&mut self, name: impl Into<String>, state: InstallState) {
        self.component_action_states.insert(name.into(), state);
    }

    /// Sets the installed state of a component.
    ///
    /// # Arguments
    /// * `name` - Component name.
    /// * `state` - Install state.
    pub fn set_component_installed_state(&mut self, name: impl Into<String>, state: InstallState) {
        self.component_installed_states.insert(name.into(), state);
    }

    /// Returns a reference to the map of all properties.
    ///
    /// # Returns
    ///
    /// Reference to [`HashMap<String, String>`].
    #[must_use]
    pub const fn properties(&self) -> &HashMap<String, String> {
        &self.properties
    }

    /// Checks if a property should be masked in logs according to `MsiHiddenProperties`.
    ///
    /// # Arguments
    ///
    /// * `name` - The property name to check.
    ///
    /// # Returns
    ///
    /// `true` if the property is hidden, `false` otherwise.
    #[must_use]
    pub fn is_hidden_property(&self, name: &str) -> bool {
        self.get_property("MsiHiddenProperties")
            .is_some_and(|hidden_list| {
                hidden_list
                    .split(';')
                    .map(str::trim)
                    .any(|hidden_prop| hidden_prop.eq_ignore_ascii_case(name))
            })
    }

    /// Returns a masked representation of a property value if registered in `MsiHiddenProperties`.
    ///
    /// # Arguments
    ///
    /// * `name` - The property name.
    /// * `value` - The raw property value.
    ///
    /// # Returns
    ///
    /// `"******"` if hidden, otherwise the original `value`.
    #[must_use]
    pub fn mask_if_hidden<'a>(&self, name: &str, value: &'a str) -> &'a str {
        if self.is_hidden_property(name) {
            "******"
        } else {
            value
        }
    }

    /// Checks if a property name represents sensitive data according to `MsiHiddenProperties` or keyword patterns.
    ///
    /// # Arguments
    ///
    /// * `name` - The property name to check.
    ///
    /// # Returns
    ///
    /// `true` if sensitive, `false` otherwise.
    #[must_use]
    pub fn is_sensitive_property(&self, name: &str) -> bool {
        if self.is_hidden_property(name) {
            return true;
        }
        let upper = name.to_ascii_uppercase();
        upper.contains("PASSWORD")
            || upper.contains("SECRET")
            || upper.contains("TOKEN")
            || upper.contains("CREDENTIAL")
            || upper.ends_with("_KEY")
    }

    /// Masks sensitive property values in an execution log line or message string.
    ///
    /// Any property value belonging to a property in `MsiHiddenProperties` or matching
    /// sensitive keywords is replaced with `"******"`.
    ///
    /// # Arguments
    ///
    /// * `text` - Input log line or command string.
    ///
    /// # Returns
    ///
    /// Sanitized string with sensitive values replaced by `"******"`.
    #[must_use]
    pub fn mask_log_string(&self, text: &str) -> String {
        let mut result = text.to_string();
        for (prop_name, prop_value) in &self.properties {
            if prop_value.len() >= 3 && self.is_sensitive_property(prop_name) {
                result = result.replace(prop_value, "******");
            }
        }
        result
    }

    /// Sets requested action state for a Feature (`&Feature`).
    ///
    /// # Arguments
    ///
    /// * `feature` - Feature identifier in the `Feature` table.
    /// * `state` - Current or requested installation state.
    pub fn set_feature_action(&mut self, feature: impl Into<String>, state: InstallState) {
        self.feature_action_states.insert(feature.into(), state);
    }

    /// Sets installed state for a Feature (`!Feature`).
    ///
    /// # Arguments
    ///
    /// * `feature` - Feature identifier in the `Feature` table.
    /// * `state` - Current or requested installation state.
    pub fn set_feature_installed(&mut self, feature: impl Into<String>, state: InstallState) {
        self.feature_installed_states.insert(feature.into(), state);
    }

    /// Sets requested action state for a Component (`$Component`).
    ///
    /// # Arguments
    ///
    /// * `comp` - Component identifier in the `Component` table.
    /// * `state` - Current or requested installation state.
    pub fn set_component_action(&mut self, comp: impl Into<String>, state: InstallState) {
        self.component_action_states.insert(comp.into(), state);
    }

    /// Sets installed state for a Component (`?Component`).
    ///
    /// # Arguments
    ///
    /// * `comp` - Component identifier in the `Component` table.
    /// * `state` - Current or requested installation state.
    pub fn set_component_installed(&mut self, comp: impl Into<String>, state: InstallState) {
        self.component_installed_states.insert(comp.into(), state);
    }

    /// Sets the resolved path for a File key (`[#FileKey]`).
    ///
    /// # Arguments
    ///
    /// * `file_key` - The file key value.
    /// * `path` - Filesystem path to the target file or directory.
    pub fn set_file_path(&mut self, file_key: impl Into<String>, path: impl Into<String>) {
        self.file_paths.insert(file_key.into(), path.into());
    }

    /// Sets the resolved directory for a Component key (`[$ComponentKey]`).
    ///
    /// # Arguments
    ///
    /// * `comp_key` - The comp key value.
    /// * `dir` - Directory path or `Directory` table identifier.
    pub fn set_component_dir(&mut self, comp_key: impl Into<String>, dir: impl Into<String>) {
        self.component_directories
            .insert(comp_key.into(), dir.into());
    }

    /// Converts this evaluation context into a [`crate::execution::format::FormatContext`].
    ///
    /// # Returns
    ///
    /// Snapshot [`crate::execution::format::FormatContext`] populated with cloned properties, file paths, and component directories.
    #[must_use]
    pub fn to_format_context(&self) -> crate::execution::format::FormatContext {
        crate::execution::format::FormatContext {
            properties: self.properties.clone(),
            env_vars: HashMap::new(),
            files: self.file_paths.clone(),
            components: self.component_directories.clone(),
        }
    }

    /// Formats a template string by expanding `[Property]`, `[#File]`, `[!File]`, `[$Comp]`, `[?Comp]`, `[%Env]`, and `{...}`.
    ///
    /// # Arguments
    ///
    /// * `template` - Formatted template string.
    ///
    /// # Returns
    ///
    /// Expanded result string.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::Validation`] on unclosed brackets.
    pub fn format_string(&self, template: &str) -> Result<String> {
        let chars: Vec<char> = template.chars().collect();
        let mut i = 0;
        let mut depth = 0usize;
        let mut start = 0usize;

        while i < chars.len() {
            if chars.get(i).copied().unwrap_or_default() == '[' {
                if i.saturating_add(3) < chars.len()
                    && chars.get(i.saturating_add(1)).copied().unwrap_or_default() == '\\'
                    && chars.get(i.saturating_add(3)).copied().unwrap_or_default() == ']'
                {
                    i = i.saturating_add(4);
                    continue;
                }
                if depth == 0 {
                    start = i;
                }
                depth = depth.saturating_add(1);
                i = i.saturating_add(1);
            } else if chars.get(i).copied().unwrap_or_default() == '\\' && depth > 0 {
                return Err(MsiError::Validation {
                    element: "FormattedString".to_string(),
                    reason: format!(
                        "invalid escape sequence inside bracket starting at position {start}"
                    ),
                });
            } else if chars.get(i).copied().unwrap_or_default() == ']' && depth > 0 {
                depth = depth.saturating_sub(1);
                i = i.saturating_add(1);
            } else {
                i = i.saturating_add(1);
            }
        }

        if depth > 0 {
            return Err(MsiError::Validation {
                element: "FormattedString".to_string(),
                reason: format!("unclosed bracket starting at position {start}"),
            });
        }

        crate::execution::format::format_string(template, &self.to_format_context())
    }

    /// Evaluates a Windows Installer condition expression string to boolean.
    ///
    /// Empty condition evaluates to `true`.
    ///
    /// # Arguments
    ///
    /// * `expr` - Expression string.
    ///
    /// # Returns
    ///
    /// Boolean result.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::Validation`] on invalid syntax or unclosed parentheses.
    pub fn evaluate_condition(&self, expr: &str) -> Result<bool> {
        let trimmed = expr.trim();
        if trimmed.is_empty() {
            return Ok(true);
        }

        let tokens = Self::tokenize_expression(trimmed);
        let mut parser = ConditionParser::new(tokens, self);
        let result = parser.parse_or_expr()?;

        if parser.cursor < parser.tokens.len() {
            return Err(MsiError::Validation {
                element: "ConditionExpression".to_string(),
                reason: format!(
                    "unexpected trailing tokens in condition: {:?}",
                    parser.peek()
                ),
            });
        }

        Ok(result)
    }

    /// Checks if a character terminates an unquoted word in condition syntax.
    ///
    /// # Arguments
    ///
    /// * `c` - Character to inspect.
    ///
    /// # Returns
    ///
    /// `true` if `c` is whitespace or a condition operator/delimiter (`(`, `)`, `=`, `<`, `>`, `~`).
    const fn is_word_terminator(c: char) -> bool {
        matches!(
            c,
            ' ' | '\t' | '\r' | '\n' | '(' | ')' | '=' | '<' | '>' | '~'
        )
    }

    /// Tokenizes an expression string.
    ///
    /// # Arguments
    ///
    /// * `expr` - Condition or script expression string.
    ///
    /// # Returns
    ///
    /// Vector of `Token` items.
    fn tokenize_expression(expr: &str) -> Vec<Token> {
        let mut tokens = Vec::new();
        let chars: Vec<char> = expr.chars().collect();
        let mut i = 0;

        while i < chars.len() {
            let ch = chars.get(i).copied().unwrap_or_default();
            if ch.is_whitespace() {
                i = i.saturating_add(1);
                continue;
            }

            let tok = match ch {
                '(' => {
                    i = i.saturating_add(1);
                    Token::OpenParen
                }
                ')' => {
                    i = i.saturating_add(1);
                    Token::CloseParen
                }
                '=' => {
                    i = i.saturating_add(1);
                    Token::Eq
                }
                '<' => Self::lex_less_op(&chars, &mut i),
                '>' => Self::lex_greater_op(&chars, &mut i),
                '~' => Self::lex_tilde_op(&chars, &mut i),
                '&' | '|' | '!' | '?' | '$' | '%' => Self::lex_sigil_op(&chars, &mut i),
                '"' | '\'' => Self::lex_quoted_literal(&chars, &mut i),
                _ => Self::lex_word_or_keyword(&chars, &mut i),
            };
            tokens.push(tok);
        }

        tokens
    }

    /// Scans `<`, `<>`, `<=`, or `<<` starting at `*i`.
    ///
    /// # Arguments
    ///
    /// * `chars` - Expression character slice.
    /// * `i` - Mutable cursor positioned at `<`.
    ///
    /// # Returns
    ///
    /// Parsed relational [`Token`].
    fn lex_less_op(chars: &[char], i: &mut usize) -> Token {
        match chars.get((*i).saturating_add(1)).copied() {
            Some('>') => {
                *i = (*i).saturating_add(2);
                Token::Neq
            }
            Some('=') => {
                *i = (*i).saturating_add(2);
                Token::Lte
            }
            Some('<') => {
                *i = (*i).saturating_add(2);
                Token::StartsWith
            }
            _ => {
                *i = (*i).saturating_add(1);
                Token::Lt
            }
        }
    }

    /// Scans `>`, `>=`, `><`, or `>>` starting at `*i`.
    ///
    /// # Arguments
    ///
    /// * `chars` - Expression character slice.
    /// * `i` - Mutable cursor positioned at `>`.
    ///
    /// # Returns
    ///
    /// Parsed relational [`Token`].
    fn lex_greater_op(chars: &[char], i: &mut usize) -> Token {
        match chars.get((*i).saturating_add(1)).copied() {
            Some('=') => {
                *i = (*i).saturating_add(2);
                Token::Gte
            }
            Some('<') => {
                *i = (*i).saturating_add(2);
                Token::Contains
            }
            Some('>') => {
                *i = (*i).saturating_add(2);
                Token::EndsWith
            }
            _ => {
                *i = (*i).saturating_add(1);
                Token::Gt
            }
        }
    }

    /// Scans case-insensitive `~` relational operators starting at `*i`.
    ///
    /// # Arguments
    ///
    /// * `chars` - Expression character slice.
    /// * `i` - Mutable cursor positioned at `~`.
    ///
    /// # Returns
    ///
    /// Case-insensitive relational [`Token`] or literal `"~"` fallback.
    fn lex_tilde_op(chars: &[char], i: &mut usize) -> Token {
        *i = (*i).saturating_add(1);
        if *i >= chars.len() {
            return Token::Literal("~".to_string());
        }
        match chars.get(*i).copied().unwrap_or_default() {
            '=' => {
                *i = (*i).saturating_add(1);
                Token::CiEq
            }
            '<' => match Self::lex_less_op(chars, i) {
                Token::Neq => Token::CiNeq,
                Token::Lte => Token::CiLte,
                Token::StartsWith => Token::CiStartsWith,
                _ => Token::CiLt,
            },
            '>' => match Self::lex_greater_op(chars, i) {
                Token::Gte => Token::CiGte,
                Token::Contains => Token::CiContains,
                Token::EndsWith => Token::CiEndsWith,
                _ => Token::CiGt,
            },
            _ => Token::Literal("~".to_string()),
        }
    }

    /// Scans feature/component/environment sigil prefixes and bitwise `&`/`|`/`!` operators.
    ///
    /// # Arguments
    ///
    /// * `chars` - Expression character slice.
    /// * `i` - Mutable cursor positioned at the sigil character.
    ///
    /// # Returns
    ///
    /// Parsed sigil or bitwise [`Token`].
    fn lex_sigil_op(chars: &[char], i: &mut usize) -> Token {
        let ch = chars.get(*i).copied().unwrap_or_default();
        let read_alnum_ident = |idx: &mut usize| -> String {
            let mut name = String::new();
            while *idx < chars.len()
                && (chars
                    .get(*idx)
                    .copied()
                    .unwrap_or_default()
                    .is_alphanumeric()
                    || chars.get(*idx).copied().unwrap_or_default() == '_')
            {
                name.push(chars.get(*idx).copied().unwrap_or_default());
                *idx = (*idx).saturating_add(1);
            }
            name
        };

        if ch == '&' {
            if (*i).saturating_add(1) < chars.len()
                && (chars
                    .get((*i).saturating_add(1))
                    .copied()
                    .unwrap_or_default()
                    .is_alphanumeric()
                    || chars
                        .get((*i).saturating_add(1))
                        .copied()
                        .unwrap_or_default()
                        == '_')
            {
                *i = (*i).saturating_add(1);
                Token::FeatureAction(read_alnum_ident(i))
            } else {
                *i = (*i).saturating_add(1);
                Token::BitAnd
            }
        } else if ch == '!' {
            if (*i).saturating_add(1) < chars.len()
                && (chars
                    .get((*i).saturating_add(1))
                    .copied()
                    .unwrap_or_default()
                    .is_alphanumeric()
                    || chars
                        .get((*i).saturating_add(1))
                        .copied()
                        .unwrap_or_default()
                        == '_')
            {
                *i = (*i).saturating_add(1);
                Token::FeatureInstalled(read_alnum_ident(i))
            } else {
                *i = (*i).saturating_add(1);
                Token::Not
            }
        } else if ch == '$' {
            *i = (*i).saturating_add(1);
            Token::ComponentAction(read_alnum_ident(i))
        } else if ch == '?' {
            *i = (*i).saturating_add(1);
            Token::ComponentInstalled(read_alnum_ident(i))
        } else if ch == '%' {
            *i = (*i).saturating_add(1);
            let mut name = String::new();
            while *i < chars.len()
                && !Self::is_word_terminator(chars.get(*i).copied().unwrap_or_default())
            {
                name.push(chars.get(*i).copied().unwrap_or_default());
                *i = (*i).saturating_add(1);
            }
            Token::EnvVar(name)
        } else {
            *i = (*i).saturating_add(1);
            Token::BitOr
        }
    }

    /// Scans a single- or double-quoted string literal starting at `*i`.
    ///
    /// # Arguments
    ///
    /// * `chars` - Expression character slice.
    /// * `i` - Mutable cursor positioned at the opening quote.
    ///
    /// # Returns
    ///
    /// [`Token::Literal`] containing the unquoted string contents.
    fn lex_quoted_literal(chars: &[char], i: &mut usize) -> Token {
        let quote = chars.get(*i).copied().unwrap_or_default();
        *i = (*i).saturating_add(1);
        let mut lit = String::new();
        while *i < chars.len() && chars.get(*i).copied().unwrap_or_default() != quote {
            lit.push(chars.get(*i).copied().unwrap_or_default());
            *i = (*i).saturating_add(1);
        }
        if *i < chars.len() {
            *i = (*i).saturating_add(1);
        }
        Token::Literal(lit)
    }

    /// Scans a bare word (logical keyword, identifier, or integer) starting at `*i`.
    ///
    /// # Arguments
    ///
    /// * `chars` - Expression character slice.
    /// * `i` - Mutable cursor positioned at the first word character.
    ///
    /// # Returns
    ///
    /// Logical operator [`Token`] or [`Token::Identifier`].
    fn lex_word_or_keyword(chars: &[char], i: &mut usize) -> Token {
        let mut word = String::new();
        while *i < chars.len()
            && !Self::is_word_terminator(chars.get(*i).copied().unwrap_or_default())
        {
            word.push(chars.get(*i).copied().unwrap_or_default());
            *i = (*i).saturating_add(1);
        }

        let upper = word.to_ascii_uppercase();
        if upper == "AND" {
            Token::And
        } else if upper == "OR" {
            Token::Or
        } else if upper == "NOT" {
            Token::Not
        } else if upper == "XOR" {
            Token::Xor
        } else if upper == "IMP" {
            Token::Imp
        } else {
            Token::Identifier(word)
        }
    }
}

/// Token types inside a Windows Installer expression.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Token {
    /// `(`
    OpenParen,
    /// `)`
    CloseParen,
    /// `AND`
    And,
    /// `OR`
    Or,
    /// `NOT`
    Not,
    /// `XOR`
    Xor,
    /// `IMP` (logical implication)
    Imp,
    /// `&`
    BitAnd,
    /// `|`
    BitOr,
    /// `=`
    Eq,
    /// `<>`
    Neq,
    /// `<`
    Lt,
    /// `>`
    Gt,
    /// `<=`
    Lte,
    /// `>=`
    Gte,
    /// `><`
    Contains,
    /// `<<`
    StartsWith,
    /// `>>`
    EndsWith,
    /// `~=`
    CiEq,
    /// `~<>`
    CiNeq,
    /// `~<`
    CiLt,
    /// `~>`
    CiGt,
    /// `~<=`
    CiLte,
    /// `~>=`
    CiGte,
    /// `~><`
    CiContains,
    /// `~<<`
    CiStartsWith,
    /// `~>>`
    CiEndsWith,
    /// `&Feature`
    FeatureAction(String),
    /// `!Feature`
    FeatureInstalled(String),
    /// `$Component`
    ComponentAction(String),
    /// `?Component`
    ComponentInstalled(String),
    /// Quoted literal string.
    Literal(String),
    /// Identifier or numeric literal.
    Identifier(String),
    /// `%ENV_VAR`
    EnvVar(String),
}

/// Recursive descent parser for boolean expressions.
struct ConditionParser<'a> {
    /// Token sequence.
    tokens: Vec<Token>,
    /// Current token position.
    cursor: usize,
    /// Property evaluation context.
    context: &'a EvaluationContext,
}

impl<'a> ConditionParser<'a> {
    /// Creates a new parser.
    ///
    /// # Arguments
    ///
    /// * `tokens` - Slice of lexical tokens.
    /// * `context` - Active property and condition evaluation context.
    ///
    /// # Returns
    ///
    /// A newly constructed instance of `Self`.
    const fn new(tokens: Vec<Token>, context: &'a EvaluationContext) -> Self {
        Self {
            tokens,
            cursor: 0,
            context,
        }
    }

    /// Returns the current token without consuming it.
    ///
    /// # Returns
    ///
    /// `Some(&Token)` if found, or `None` if absent.
    fn peek(&self) -> Option<&Token> {
        self.tokens.get(self.cursor)
    }

    /// Advances and returns the current token.
    ///
    /// # Returns
    ///
    /// `Some(Token)` if found, or `None` if absent.
    fn advance(&mut self) -> Option<Token> {
        let t = self.tokens.get(self.cursor).cloned()?;
        self.cursor = self.cursor.saturating_add(1);
        Some(t)
    }

    /// Parses an OR expression.
    ///
    /// # Returns
    ///
    /// `Ok(true)` if the condition holds, `Ok(false)` otherwise, or an error on evaluation failure.
    fn parse_or_expr(&mut self) -> Result<bool> {
        let mut left = self.parse_xor_expr()?;
        while matches!(self.peek(), Some(Token::Or)) {
            self.advance();
            let right = self.parse_xor_expr()?;
            left = left || right;
        }
        Ok(left)
    }

    /// Parses an XOR expression.
    ///
    /// # Returns
    ///
    /// Boolean result of the XOR expression.
    fn parse_xor_expr(&mut self) -> Result<bool> {
        let mut left = self.parse_imp_expr()?;
        while matches!(self.peek(), Some(Token::Xor)) {
            self.advance();
            let right = self.parse_imp_expr()?;
            left ^= right;
        }
        Ok(left)
    }

    /// Parses an IMP (logical implication: `!left || right`) expression.
    ///
    /// # Returns
    ///
    /// Boolean result of the IMP expression.
    fn parse_imp_expr(&mut self) -> Result<bool> {
        let mut left = self.parse_and_expr()?;
        while matches!(self.peek(), Some(Token::Imp)) {
            self.advance();
            let right = self.parse_and_expr()?;
            left = !left || right;
        }
        Ok(left)
    }

    /// Parses an AND expression.
    ///
    /// # Returns
    ///
    /// `Ok(true)` if the condition holds, `Ok(false)` otherwise, or an error on evaluation failure.
    fn parse_and_expr(&mut self) -> Result<bool> {
        let mut left = self.parse_not_expr()?;
        while matches!(self.peek(), Some(Token::And)) {
            self.advance();
            let right = self.parse_not_expr()?;
            left = left && right;
        }
        Ok(left)
    }

    /// Parses a NOT expression.
    ///
    /// # Returns
    ///
    /// `Ok(true)` if the condition holds, `Ok(false)` otherwise, or an error on evaluation failure.
    fn parse_not_expr(&mut self) -> Result<bool> {
        if matches!(self.peek(), Some(Token::Not)) {
            self.advance();
            let val = self.parse_not_expr()?;
            Ok(!val)
        } else {
            self.parse_relational_or_primary()
        }
    }

    /// Parses a primary term or relational comparison.
    ///
    /// # Returns
    ///
    /// Boolean result of the relational or primary expression.
    fn parse_relational_or_primary(&mut self) -> Result<bool> {
        if matches!(self.peek(), Some(Token::OpenParen)) {
            let saved = self.cursor;
            self.advance();
            let val = self.parse_or_expr()?;
            if matches!(self.peek(), Some(Token::CloseParen)) {
                self.advance();
                if let Some(op_token) = self.peek().cloned() {
                    if is_relational_op(&op_token) {
                        self.cursor = saved;
                    } else {
                        return Ok(val);
                    }
                } else {
                    return Ok(val);
                }
            } else {
                return Err(MsiError::Validation {
                    element: "ConditionExpression".to_string(),
                    reason: "missing closing parenthesis".to_string(),
                });
            }
        }

        let left_val = self.parse_value_expr()?;

        // Check if there is an operator
        if let Some(op_token) = self.peek().cloned() {
            if is_relational_op(&op_token) {
                self.advance();
                let right_val = self.parse_value_expr()?;
                return Ok(compare_values(&left_val, &op_token, &right_val));
            }
        }

        // Single value evaluates to true if non-empty and non-zero
        Ok(is_truthy(&left_val))
    }

    /// Parses a value expression supporting integer bitwise `&` and `|` operations (`cond.y`).
    ///
    /// # Returns
    ///
    /// Evaluated string or integer representation.
    fn parse_value_expr(&mut self) -> Result<String> {
        let mut left = if matches!(self.peek(), Some(Token::OpenParen)) {
            self.advance();
            let inner = self.parse_value_expr()?;
            self.advance();
            inner
        } else {
            self.parse_value()?
        };

        while let Some(op @ (Token::BitAnd | Token::BitOr)) = self.peek().cloned() {
            self.advance();
            let right = self.parse_value()?;
            let li = left.parse::<i64>().unwrap_or(0);
            let ri = right.parse::<i64>().unwrap_or(0);
            let combined = if matches!(op, Token::BitAnd) {
                li & ri
            } else {
                li | ri
            };
            left = combined.to_string();
        }

        Ok(left)
    }

    /// Parses a value operand.
    ///
    /// # Returns
    ///
    /// `Ok` containing the formatted or resolved string, or an error on failure.
    fn parse_value(&mut self) -> Result<String> {
        match self.advance() {
            Some(Token::Literal(s)) => Ok(s),
            Some(Token::Identifier(id)) => {
                // If id is integer literal, keep it, otherwise lookup property
                if id.chars().all(|c| c.is_ascii_digit() || c == '-') {
                    Ok(id)
                } else {
                    Ok(self.context.get_property(&id).unwrap_or("").to_string())
                }
            }
            Some(Token::FeatureAction(feat)) => {
                let state = self
                    .context
                    .feature_action_states
                    .get(&feat)
                    .copied()
                    .unwrap_or(InstallState::Absent);
                Ok(state.as_i32().to_string())
            }
            Some(Token::FeatureInstalled(feat)) => {
                let state = self
                    .context
                    .feature_installed_states
                    .get(&feat)
                    .copied()
                    .unwrap_or(InstallState::Absent);
                Ok(state.as_i32().to_string())
            }
            Some(Token::ComponentAction(comp)) => {
                let state = self
                    .context
                    .component_action_states
                    .get(&comp)
                    .copied()
                    .unwrap_or(InstallState::Absent);
                Ok(state.as_i32().to_string())
            }
            Some(Token::ComponentInstalled(comp)) => {
                let state = self
                    .context
                    .component_installed_states
                    .get(&comp)
                    .copied()
                    .unwrap_or(InstallState::Absent);
                Ok(state.as_i32().to_string())
            }
            Some(Token::EnvVar(var)) => Ok(std::env::var(&var).unwrap_or_default()),
            other => Err(MsiError::Validation {
                element: "ConditionExpression".to_string(),
                reason: format!("expected value or identifier, found {other:?}"),
            }),
        }
    }
}

/// Checks if a token is a relational comparison operator.
///
/// # Arguments
///
/// * `t` - Lexical `Token` to inspect.
///
/// # Returns
///
/// `true` if `t` is a case-sensitive or case-insensitive comparison or substring operator.
const fn is_relational_op(t: &Token) -> bool {
    matches!(
        t,
        Token::Eq
            | Token::Neq
            | Token::Lt
            | Token::Gt
            | Token::Lte
            | Token::Gte
            | Token::Contains
            | Token::StartsWith
            | Token::EndsWith
            | Token::CiEq
            | Token::CiNeq
            | Token::CiLt
            | Token::CiGt
            | Token::CiLte
            | Token::CiGte
            | Token::CiContains
            | Token::CiStartsWith
            | Token::CiEndsWith
    )
}

/// Compares two string or integer operand values.
///
/// # Arguments
///
/// * `left` - Left-hand side operand.
/// * `op` - Operator token or operation code.
/// * `right` - Right-hand side operand.
///
/// # Returns
///
/// `true` if `left` and `right` satisfy the comparison operator `op` under MSI condition rules.
fn compare_values(left: &str, op: &Token, right: &str) -> bool {
    // Check if both sides can be parsed as integers
    let l_int = left.parse::<i64>().ok();
    let r_int = right.parse::<i64>().ok();

    if let (Some(li), Some(ri)) = (l_int, r_int) {
        return match op {
            Token::Eq | Token::CiEq => li == ri,
            Token::Neq | Token::CiNeq => li != ri,
            Token::Lt | Token::CiLt => li < ri,
            Token::Gt | Token::CiGt => li > ri,
            Token::Lte | Token::CiLte => li <= ri,
            Token::Gte | Token::CiGte => li >= ri,
            _ => false,
        };
    }

    // In Wine's cond.y (compare_int_str), comparing a non-empty non-numeric string
    // with an integer using =, <>, <, >, <=, >= evaluates to FALSE.
    let is_ordering_or_eq = matches!(
        op,
        Token::Eq
            | Token::Neq
            | Token::Lt
            | Token::Gt
            | Token::Lte
            | Token::Gte
            | Token::CiEq
            | Token::CiNeq
            | Token::CiLt
            | Token::CiGt
            | Token::CiLte
            | Token::CiGte
    );
    if is_ordering_or_eq
        && ((l_int.is_some() && !right.is_empty()) || (r_int.is_some() && !left.is_empty()))
    {
        return false;
    }

    match op {
        Token::Eq => left == right,
        Token::Neq => left != right,
        Token::Lt => left < right,
        Token::Gt => left > right,
        Token::Lte => left <= right,
        Token::Gte => left >= right,
        Token::Contains => left.contains(right),
        Token::StartsWith => left.starts_with(right),
        Token::EndsWith => left.ends_with(right),
        Token::CiEq => left.eq_ignore_ascii_case(right),
        Token::CiNeq => !left.eq_ignore_ascii_case(right),
        Token::CiLt => left.to_lowercase() < right.to_lowercase(),
        Token::CiGt => left.to_lowercase() > right.to_lowercase(),
        Token::CiLte => left.to_lowercase() <= right.to_lowercase(),
        Token::CiGte => left.to_lowercase() >= right.to_lowercase(),
        Token::CiContains => left.to_lowercase().contains(&right.to_lowercase()),
        Token::CiStartsWith => left.to_lowercase().starts_with(&right.to_lowercase()),
        _ => left.to_lowercase().ends_with(&right.to_lowercase()),
    }
}

/// Checks truthiness of a single value.
///
/// # Arguments
///
/// * `val` - Value to store, format, or evaluate.
///
/// # Returns
///
/// `true` if `val` is non-empty and does not parse to integer `0`.
fn is_truthy(val: &str) -> bool {
    if val.is_empty() {
        return false;
    }
    if let Ok(i) = val.parse::<i64>() {
        return i != 0;
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_property_scoping() {
        assert!(EvaluationContext::is_public_property("INSTALLDIR"));
        assert!(EvaluationContext::is_public_property("ALLUSERS"));
        assert!(EvaluationContext::is_public_property("PROP_123"));
        assert!(!EvaluationContext::is_public_property("myPrivateProp"));
        assert!(!EvaluationContext::is_public_property(""));

        let mut ctx = EvaluationContext::new();
        ctx.set_property("MY_PROP", "my_val");
        assert_eq!(ctx.properties().get("MY_PROP"), Some(&"my_val".to_string()));

        assert!(!is_truthy(""));
        assert!(!is_truthy("0"));
        assert!(is_truthy("1"));
        assert!(is_truthy("true"));
    }

    #[test]
    fn test_hidden_properties_masking() {
        let mut ctx = EvaluationContext::new();
        ctx.set_property("PUBLIC_VAR", "visible_value");
        ctx.set_property("DB_PASSWORD", "secret_pass_123");
        ctx.set_property("API_KEY", "secret_token_abc");
        ctx.set_property("CUSTOM_FLAG", "flag_val_123");
        ctx.set_property(
            "MsiHiddenProperties",
            "DB_PASSWORD;API_KEY;AUTH_TOKEN;CUSTOM_FLAG",
        );

        assert!(!ctx.is_hidden_property("PUBLIC_VAR"));
        assert!(ctx.is_hidden_property("DB_PASSWORD"));
        assert!(ctx.is_hidden_property("db_password")); // case-insensitive
        assert!(ctx.is_hidden_property("API_KEY"));
        assert!(ctx.is_hidden_property("AUTH_TOKEN"));
        assert!(!ctx.is_hidden_property("UNKNOWN"));

        assert_eq!(
            ctx.mask_if_hidden("PUBLIC_VAR", "visible_value"),
            "visible_value"
        );
        assert_eq!(
            ctx.mask_if_hidden("DB_PASSWORD", "secret_pass_123"),
            "******"
        );
        assert_eq!(ctx.mask_if_hidden("API_KEY", "secret_token_abc"), "******");

        // Without MsiHiddenProperties set
        let empty_ctx = EvaluationContext::new();
        assert!(!empty_ctx.is_hidden_property("DB_PASSWORD"));
        assert_eq!(empty_ctx.mask_if_hidden("DB_PASSWORD", "pass"), "pass");

        // Sensitive properties and mask_log_string coverage
        assert!(ctx.is_sensitive_property("CUSTOM_FLAG"));
        assert!(ctx.is_sensitive_property("DB_PASSWORD"));
        assert!(ctx.is_sensitive_property("USER_PASSWORD"));
        assert!(ctx.is_sensitive_property("SOME_SECRET_VALUE"));
        assert!(ctx.is_sensitive_property("API_TOKEN"));
        assert!(ctx.is_sensitive_property("USER_CREDENTIAL"));
        assert!(ctx.is_sensitive_property("CLIENT_KEY"));
        assert!(!ctx.is_sensitive_property("PUBLIC_VAR"));

        let masked =
            ctx.mask_log_string("Credentials: secret_pass_123 for PUBLIC_VAR visible_value");
        assert_eq!(masked, "Credentials: ****** for PUBLIC_VAR visible_value");
    }

    #[test]
    fn test_formatted_string() {
        let mut ctx = EvaluationContext::new();
        ctx.set_property("ProductName", "Acme Widget");
        ctx.set_file_path("MainExe", r"C:\Program Files\Acme\widget.exe");
        ctx.set_component_dir("MainComp", r"C:\Program Files\Acme");

        let res = ctx.format_string("Installing [ProductName] to [$MainComp] (binary: [#MainExe])");
        assert_eq!(
            res,
            Ok(r"Installing Acme Widget to C:\Program Files\Acme (binary: C:\Program Files\Acme\widget.exe)".to_string())
        );

        // Escape test
        let esc = ctx.format_string(r"Escaped: [\[]bracket[\]] and [\{]brace[\}]");
        assert_eq!(esc, Ok("Escaped: [bracket] and {brace}".to_string()));

        // Individual escapes test
        let esc_rb = ctx.format_string(r"[\]]");
        assert_eq!(esc_rb, Ok("]".to_string()));
        let esc_rbr = ctx.format_string(r"[\}]");
        assert_eq!(esc_rbr, Ok("}".to_string()));

        // Non-matching escapes and missing keys
        let missing = ctx.format_string(
            "Missing: [#MissingFile] [$MissingComp] [%MISSING_ENV_VAR] [MissingProp]",
        );
        assert_eq!(missing, Ok("Missing:    ".to_string()));

        // Trailing backslash inside bracket
        assert!(ctx.format_string(r"Bad [Prop\]").is_err());
        assert!(ctx.format_string(r"Bad [Prop\").is_err());

        assert!(ctx.format_string("Unclosed [Prop").is_err());
    }

    #[test]
    fn test_condition_evaluation() {
        let mut ctx = EvaluationContext::new();
        ctx.set_property("VersionNT", "601");
        ctx.set_property("ACTION", "INSTALL");
        ctx.set_property("FEATURE_STATE", "ENABLED");
        ctx.set_feature_action("MainFeature", InstallState::Local);
        ctx.set_feature_installed("OldFeature", InstallState::Local);
        ctx.set_component_action("CompA", InstallState::Local);
        ctx.set_component_installed("CompB", InstallState::Local);

        // Test feature and component symbols at end-of-string to cover while loops terminating at chars.len()
        assert_eq!(ctx.evaluate_condition("&MainFeature"), Ok(true));
        assert_eq!(ctx.evaluate_condition("!OldFeature"), Ok(true));
        assert_eq!(ctx.evaluate_condition("$CompA"), Ok(true));
        assert_eq!(ctx.evaluate_condition("?CompB"), Ok(true));

        // Test feature and component symbols starting with and containing underscores
        ctx.set_feature_action("_F_1", InstallState::Local);
        ctx.set_feature_installed("_F_2", InstallState::Local);
        ctx.set_component_action("_C_1", InstallState::Local);
        ctx.set_component_installed("_C_2", InstallState::Local);
        assert_eq!(ctx.evaluate_condition("&_F_1"), Ok(true));
        assert_eq!(ctx.evaluate_condition("!_F_2"), Ok(true));
        assert_eq!(ctx.evaluate_condition("$_C_1"), Ok(true));
        assert_eq!(ctx.evaluate_condition("?_C_2"), Ok(true));

        // Test isolated '!' at end-of-string (i + 1 < chars.len() is false)
        assert!(ctx.evaluate_condition("1 = 1 AND !").is_err());

        // Test bitwise operators followed by non-alphanumeric (such as space or digit)
        assert_eq!(ctx.evaluate_condition("5 & 1"), Ok(true));
        assert_eq!(ctx.evaluate_condition("4 & 1"), Ok(false));

        // Test logical NOT followed by non-alphanumeric or space
        assert_eq!(ctx.evaluate_condition("NOT 0"), Ok(true));
        assert_eq!(ctx.evaluate_condition("! 0"), Ok(true));

        // Test unterminated string literal in condition (i < chars.len() is false at quote check)
        assert!(ctx.evaluate_condition("\"unterminated").is_ok());
        ctx.set_feature_installed("MainFeature", InstallState::Absent);

        assert_eq!(ctx.evaluate_condition(""), Ok(true));
        assert_eq!(
            ctx.evaluate_condition(r#"VersionNT >= 600 AND ACTION = "INSTALL""#),
            Ok(true)
        );
        assert_eq!(ctx.evaluate_condition("NOT (VersionNT < 500)"), Ok(true));
        assert_eq!(ctx.evaluate_condition("! VersionNT < 500"), Ok(true));
        assert_eq!(
            ctx.evaluate_condition(r#"FEATURE_STATE ~= "enabled""#),
            Ok(true)
        );
        assert_eq!(ctx.evaluate_condition(r#"ACTION >< "NST""#), Ok(true));
        assert_eq!(ctx.evaluate_condition(r#"ACTION << "IN""#), Ok(true));
        assert_eq!(ctx.evaluate_condition(r#"ACTION >> "ALL""#), Ok(true));
        assert_eq!(
            ctx.evaluate_condition("&MainFeature = 3 AND !MainFeature = 2"),
            Ok(true)
        );

        // Bitwise test
        ctx.set_property("FLAGS", "5");
        assert_eq!(ctx.evaluate_condition("FLAGS & 4"), Ok(true));
        assert_eq!(ctx.evaluate_condition("FLAGS & 2"), Ok(false));
        assert_eq!(ctx.evaluate_condition("FLAGS & 1 = 1"), Ok(true));
        assert_eq!(ctx.evaluate_condition("(FLAGS & 4) = 4"), Ok(true));
        assert_eq!(ctx.evaluate_condition("(FLAGS | 2) = 7"), Ok(true));
        assert!(ctx.evaluate_condition("((FLAGS & 4) = 4").is_err());

        // Logical XOR and IMP
        assert_eq!(ctx.evaluate_condition("1 XOR 0"), Ok(true));
        assert_eq!(ctx.evaluate_condition("1 XOR 1"), Ok(false));
        assert_eq!(ctx.evaluate_condition("1 IMP 0"), Ok(false));
        assert_eq!(ctx.evaluate_condition("1 IMP 1"), Ok(true));
        assert_eq!(ctx.evaluate_condition("0 IMP 0"), Ok(true));

        // Logical OR combinations
        assert_eq!(ctx.evaluate_condition("0 OR 1"), Ok(true));
        assert_eq!(ctx.evaluate_condition("1 OR 0"), Ok(true));
        assert_eq!(ctx.evaluate_condition("0 OR 0"), Ok(false));

        // Standalone bitwise and symbols at end of expression or before operator
        assert_eq!(ctx.evaluate_condition("FLAGS & 4"), Ok(true));
        assert_eq!(ctx.evaluate_condition("! 1"), Ok(false));
        assert_eq!(ctx.evaluate_condition("! 0"), Ok(true));
    }

    #[test]
    fn test_condition_evaluation_extended() {
        let mut ctx = EvaluationContext::new();
        ctx.set_property("VersionNT", "601");
        ctx.set_property("FLAGS", "5");

        // Component state symbols ($Component and ?Component)
        ctx.set_component_action("Comp1", InstallState::Local);
        ctx.set_component_installed("Comp1", InstallState::Source);
        assert_eq!(ctx.evaluate_condition("$Comp1 = 3"), Ok(true));
        assert_eq!(ctx.evaluate_condition("?Comp1 = 4"), Ok(true));

        // Unset component and feature states fallback to InstallState::Absent (2)
        assert_eq!(ctx.evaluate_condition("$UnsetComp = 2"), Ok(true));
        assert_eq!(ctx.evaluate_condition("?UnsetComp = 2"), Ok(true));
        assert_eq!(ctx.evaluate_condition("&UnsetFeat = 2"), Ok(true));
        assert_eq!(ctx.evaluate_condition("!UnsetFeat = 2"), Ok(true));

        // Relational comparisons
        assert_eq!(ctx.evaluate_condition("10 < 20"), Ok(true));
        assert_eq!(ctx.evaluate_condition("20 > 10"), Ok(true));
        assert_eq!(ctx.evaluate_condition("10 <= 10"), Ok(true));
        assert_eq!(ctx.evaluate_condition("10 >= 10"), Ok(true));
        assert_eq!(ctx.evaluate_condition("10 <> 20"), Ok(true));
        assert_eq!(ctx.evaluate_condition("FLAGS | 2"), Ok(true));

        // String-vs-integer comparisons per Wine cond.y compare_int_str
        assert_eq!(ctx.evaluate_condition(r#""abc" = 123"#), Ok(false));
        assert_eq!(ctx.evaluate_condition(r#""abc" <> 123"#), Ok(false));
        assert_eq!(ctx.evaluate_condition(r#"123 <> "abc""#), Ok(false));
        assert_eq!(ctx.evaluate_condition(r#""abc" < 123"#), Ok(false));
        assert_eq!(ctx.evaluate_condition(r#""abc" >< "b""#), Ok(true));

        // String non-integer comparisons for all operators
        assert_eq!(ctx.evaluate_condition("10 >< 20"), Ok(false));
        assert_eq!(ctx.evaluate_condition(r#""a" & "b""#), Ok(false));
        assert_eq!(ctx.evaluate_condition(r#""a" <> "b""#), Ok(true));
        assert_eq!(ctx.evaluate_condition(r#""a" <= "b""#), Ok(true));
        assert_eq!(ctx.evaluate_condition(r#""b" >= "a""#), Ok(true));
        assert_eq!(ctx.evaluate_condition(r#""apple" < "banana""#), Ok(true));
        assert_eq!(ctx.evaluate_condition(r#""banana" > "apple""#), Ok(true));
        assert_eq!(ctx.evaluate_condition(r#""APPLE" ~< "banana""#), Ok(true));
        assert_eq!(ctx.evaluate_condition(r#""banana" ~> "apple""#), Ok(true));
        assert_eq!(ctx.evaluate_condition(r#""apple" ~> "banana""#), Ok(false));
        assert_eq!(ctx.evaluate_condition(r#""banana" ~> "APPLE""#), Ok(true));
        assert_eq!(ctx.evaluate_condition(r#""APPLE" ~<= "apple""#), Ok(true));
        assert_eq!(ctx.evaluate_condition(r#""APPLE" ~>= "apple""#), Ok(true));
        assert_eq!(ctx.evaluate_condition(r#""APPLE" ~<> "orange""#), Ok(true));
        assert_eq!(
            ctx.evaluate_condition(r#""hello world" ~>< "WORLD""#),
            Ok(true)
        );
        assert_eq!(
            ctx.evaluate_condition(r#""hello world" ~<< "HELLO""#),
            Ok(true)
        );
        assert_eq!(
            ctx.evaluate_condition(r#""hello world" ~>> "WORLD""#),
            Ok(true)
        );

        // Truthiness
        assert_eq!(ctx.evaluate_condition("VersionNT"), Ok(true));
        assert_eq!(ctx.evaluate_condition("0"), Ok(false));
        assert_eq!(ctx.evaluate_condition(r#""non_numeric_string""#), Ok(true));

        // Environment variable in format_string
        std::env::set_var("MSI_TEST_VAR", "TestVal");
        let formatted_env = ctx.format_string("[%MSI_TEST_VAR]");
        assert_eq!(formatted_env, Ok("TestVal".to_string()));

        // InstallState conversions
        assert_eq!(InstallState::from_i32(2), Some(InstallState::Absent));
        assert_eq!(InstallState::from_i32(3), Some(InstallState::Local));
        assert_eq!(InstallState::from_i32(4), Some(InstallState::Source));
        assert_eq!(InstallState::from_i32(5), Some(InstallState::Advertised));
        assert_eq!(InstallState::from_i32(99), None);

        // Feature and component identifiers at end of string
        ctx.set_feature_action("MainFeature", InstallState::Local);
        assert_eq!(ctx.evaluate_condition("&MainFeature"), Ok(true));
        assert_eq!(ctx.evaluate_condition("!MainFeature"), Ok(true));
        assert_eq!(ctx.evaluate_condition("$Comp1"), Ok(true));
        assert_eq!(ctx.evaluate_condition("?Comp1"), Ok(true));

        // Standalone prefix symbols
        assert!(ctx.evaluate_condition("&").is_err());
        assert_eq!(ctx.evaluate_condition("$"), Ok(true));
        assert_eq!(ctx.evaluate_condition("?"), Ok(true));

        // Standalone ~ and unknown operator starting with ~
        assert_eq!(ctx.evaluate_condition("~"), Ok(true));
        assert!(ctx.evaluate_condition("~?").is_err());

        // Trailing comparison operators at EOF (syntax errors covering EOF branch)
        assert!(ctx.evaluate_condition("1 <").is_err());
        assert!(ctx.evaluate_condition("1 >").is_err());
        assert!(ctx.evaluate_condition("1 ~<").is_err());
        assert!(ctx.evaluate_condition("1 ~>").is_err());
        assert!(ctx.evaluate_condition("1 &").is_err());

        // Syntax errors covering sub-expression error branches
        assert!(ctx.evaluate_condition("1 OR =").is_err());
        assert!(ctx.evaluate_condition("1 XOR =").is_err());
        assert!(ctx.evaluate_condition("1 AND =").is_err());
        assert!(ctx.evaluate_condition("NOT =").is_err());
        assert!(ctx.evaluate_condition("! =").is_err());
        assert!(ctx.evaluate_condition("1 = =").is_err());

        // Unclosed quotes
        assert_eq!(ctx.evaluate_condition(r#""unclosed quote"#), Ok(true));

        // Syntax error
        assert!(ctx.evaluate_condition("(VersionNT = 601").is_err());
        assert!(ctx.evaluate_condition("(=").is_err());
        assert!(ctx.evaluate_condition("=").is_err());
    }
}

#[cfg(test)]
mod additional_properties_tests {
    use super::*;

    #[test]
    fn test_install_state_from_i32() {
        assert_eq!(InstallState::from_i32(2), Some(InstallState::Absent));
        assert_eq!(InstallState::from_i32(3), Some(InstallState::Local));
        assert_eq!(InstallState::from_i32(4), Some(InstallState::Source));
        assert_eq!(InstallState::from_i32(5), Some(InstallState::Advertised));
        assert_eq!(InstallState::from_i32(0), None);
        assert_eq!(InstallState::from_i32(1), None);
    }
}

#[cfg(test)]
mod properties_additional_tests {
    use super::*;

    #[test]
    fn test_missing_feature_and_component_states() {
        let ctx = EvaluationContext::new();
        // Evaluating missing features/components should fallback to Absent (2)
        assert_eq!(ctx.evaluate_condition("&MissingFeature = 2"), Ok(true));
        assert_eq!(ctx.evaluate_condition("!MissingFeature = 2"), Ok(true));
        assert_eq!(ctx.evaluate_condition("$MissingComp = 2"), Ok(true));
        assert_eq!(ctx.evaluate_condition("?MissingComp = 2"), Ok(true));
    }

    #[test]
    fn test_env_var_condition() {
        let ctx = EvaluationContext::new();
        std::env::set_var("MSI_TEST_EVAL_ENV", "1");
        assert_eq!(ctx.evaluate_condition("%MSI_TEST_EVAL_ENV = 1"), Ok(true));
        std::env::remove_var("MSI_TEST_EVAL_ENV");
        assert_eq!(ctx.evaluate_condition("%MSI_TEST_EVAL_ENV"), Ok(false));
    }
}

#[test]
fn test_properties_accessors_coverage() {
    let mut ctx = EvaluationContext::new();
    ctx.set_property("TEST_PROP", "1");
    ctx.remove_property("TEST_PROP");
    assert_eq!(ctx.get_property("TEST_PROP"), None);

    assert_eq!(ctx.get_feature_action_state("F1"), InstallState::Unknown);
    ctx.set_feature_action_state("F1", InstallState::Local);
    assert_eq!(ctx.get_feature_action_state("F1"), InstallState::Local);

    assert_eq!(ctx.get_feature_installed_state("F1"), InstallState::Unknown);
    ctx.set_feature_installed_state("F1", InstallState::Source);
    assert_eq!(ctx.get_feature_installed_state("F1"), InstallState::Source);

    assert_eq!(ctx.get_component_action_state("C1"), InstallState::Unknown);
    ctx.set_component_action_state("C1", InstallState::Local);
    assert_eq!(ctx.get_component_action_state("C1"), InstallState::Local);

    assert_eq!(
        ctx.get_component_installed_state("C1"),
        InstallState::Unknown
    );
    ctx.set_component_installed_state("C1", InstallState::Source);
    assert_eq!(
        ctx.get_component_installed_state("C1"),
        InstallState::Source
    );

    ctx.set_property("INNER", "NESTED_PROP");
    ctx.set_property("NESTED_PROP", "Val");
    ctx.set_property("EMPTY_STR", "");
    assert_eq!(ctx.format_string("[[INNER]]"), Ok("Val".to_string()));
    assert!(ctx.format_string("[a").is_err());
    assert!(ctx.format_string(r"[\ab]").is_err());
    assert!(ctx.format_string(r"[\aX]").is_err());
    assert_eq!(
        ctx.format_string("standalone ] close"),
        Ok("standalone ] close".to_string())
    );
    assert_eq!(ctx.evaluate_condition("'single' = 'single'"), Ok(true));
    assert_eq!(ctx.evaluate_condition("EMPTY_STR < 5"), Ok(true));
    assert_eq!(ctx.evaluate_condition("5 < EMPTY_STR"), Ok(false));
}
