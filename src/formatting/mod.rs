//! Formatting system for Standardize.
//! Optimized with smart pointers for efficient memory usage.

pub mod ast;
pub mod rules;
pub mod registry;

use crate::{
    config::Config,
    error::{StandardizeError, StandardizeResult},
    parser::{LanguageId, ParsedSource},
};
use serde::Deserialize;
use std::borrow::Cow;
use std::sync::Arc;

pub use registry::FormatterRegistry;

/// Formatting options derived from configuration.
#[derive(Debug, Clone)]
pub struct FormatOptions {
    /// Maximum line length.
    pub max_line_length: usize,
    
    /// Indentation settings.
    pub indent: IndentOptions,
    
    /// Language-specific options.
    pub language_options: serde_json::Value,
    
    /// Whether to preserve blank lines.
    pub preserve_blank_lines: bool,
    
    /// Whether to normalize whitespace.
    pub normalize_whitespace: bool,
    
    /// Whether to sort imports/use statements.
    pub sort_imports: bool,
}

/// Indentation options.
#[derive(Debug, Clone)]
pub struct IndentOptions {
    /// Indentation style (spaces or tabs).
    pub style: IndentStyle,
    
    /// Number of spaces or width of tabs.
    pub size: usize,
}

/// Indentation style.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IndentStyle {
    Spaces,
    Tabs,
}

/// Main formatter trait that all language formatters must implement.
pub trait Formatter: Send + Sync {
    /// Format the given parsed source code.
    fn format(&self, source: &ParsedSource, options: &FormatOptions) -> StandardizeResult<String>;
    
    /// Get the language this formatter supports.
    fn language_id(&self) -> LanguageId;
    
    /// Check if the formatter can handle partial formatting.
    fn supports_partial_formatting(&self) -> bool { false }
    
    /// Format a specific range within the source.
    fn format_range(
        &self,
        _source: &ParsedSource,
        _options: &FormatOptions,
        _start_byte: usize,
        _end_byte: usize,
    ) -> StandardizeResult<String> {
        Err(StandardizeError::internal(
            "Partial formatting not supported by this formatter"
        ))
    }
}

/// Context information for formatting decisions.
#[derive(Debug, Clone)]
pub struct FormatContext {
    /// Current indentation level.
    pub indent_level: usize,
    
    /// Current line length.
    pub current_line_length: usize,
    
    /// Whether we're inside a string or comment.
    pub in_string_or_comment: bool,
    
    /// Whether we're at the beginning of a line.
    pub at_line_start: bool,
    
    /// Stack of AST node types we're currently inside.
    /// Uses Arc<str> for efficient sharing and reduced allocations.
    pub node_stack: Vec<Arc<str>>,
}

impl FormatContext {
    /// Create a new format context.
    pub fn new() -> Self {
        Self {
            indent_level: 0,
            current_line_length: 0,
            in_string_or_comment: false,
            at_line_start: true,
            node_stack: Vec::new(),
        }
    }
    
    /// Enter a new AST node.
    /// Uses Arc<str> for efficient string sharing.
    pub fn enter_node(&mut self, node_type: impl Into<Arc<str>>) {
        self.node_stack.push(node_type.into());
    }
    
    /// Enter a new AST node with a string reference.
    pub fn enter_node_str(&mut self, node_type: &str) {
        self.node_stack.push(Arc::from(node_type));
    }
    
    /// Exit the current AST node.
    pub fn exit_node(&mut self) {
        self.node_stack.pop();
    }
    
    /// Increase indentation level.
    pub fn indent(&mut self) {
        self.indent_level += 1;
    }
    
    /// Decrease indentation level.
    pub fn dedent(&mut self) {
        if self.indent_level > 0 {
            self.indent_level -= 1;
        }
    }
    
    /// Add text to the current line.
    pub fn add_text(&mut self, text: &str) {
        self.current_line_length += text.len();
        self.at_line_start = false;
    }
    
    /// Start a new line.
    pub fn new_line(&mut self) {
        self.current_line_length = 0;
        self.at_line_start = true;
    }
}

impl Default for FormatContext {
    fn default() -> Self {
        Self::new()
    }
}

impl FormatOptions {
    /// Create format options from configuration and language ID.
    pub fn from_config(config: &Config, language_id: LanguageId) -> Self {
        Self {
            max_line_length: config.general.max_line_length,
            indent: Self::create_indent_options(&config.general),
            language_options: Self::extract_language_options(config, language_id),
            preserve_blank_lines: true,
            normalize_whitespace: true,
            sort_imports: false, // Default to false, can be overridden by language config
        }
    }

    /// Create indent options from general configuration
    fn create_indent_options(general: &crate::config::GeneralConfig) -> IndentOptions {
        IndentOptions {
            style: match general.indent_style {
                crate::config::IndentStyle::Spaces => IndentStyle::Spaces,
                crate::config::IndentStyle::Tabs => IndentStyle::Tabs,
            },
            size: general.indent_size,
        }
    }

    /// Extract language-specific options from configuration
    fn extract_language_options(config: &Config, language_id: LanguageId) -> serde_json::Value {
        config.languages
            .get(language_id.as_str())
            .map(|lang_config| lang_config.options.clone())
            .unwrap_or_else(|| serde_json::Value::Null)
    }
    
    /// Get a language-specific option.
    pub fn get_language_option<T>(&self, key: &str) -> Option<T>
    where
        T: for<'de> Deserialize<'de>,
    {
        self.language_options
            .get(key)
            .and_then(|v| serde_json::from_value(v.clone()).ok())
    }
    
    /// Get indentation string.
    /// Returns Cow<str> for efficient memory usage.
    pub fn indent_string(&self) -> Cow<'static, str> {
        match self.indent.style {
            IndentStyle::Spaces if self.indent.size == 1 => Cow::Borrowed(" "),
            IndentStyle::Spaces if self.indent.size == 2 => Cow::Borrowed("  "),
            IndentStyle::Spaces if self.indent.size == 4 => Cow::Borrowed("    "),
            IndentStyle::Spaces => Cow::Owned(" ".repeat(self.indent.size)),
            IndentStyle::Tabs => Cow::Borrowed("\t"),
        }
    }
    
    /// Get indentation for a specific level.
    /// Returns Cow<str> for efficient memory usage.
    pub fn indent_for_level(&self, level: usize) -> Cow<'static, str> {
        if level == 0 {
            return Cow::Borrowed("");
        }
        
        match self.indent.style {
            IndentStyle::Spaces => self.spaces_for_level(level),
            IndentStyle::Tabs => self.tabs_for_level(level),
        }
    }

    /// Get spaces indentation for a specific level
    fn spaces_for_level(&self, level: usize) -> Cow<'static, str> {
        let total_spaces = self.indent.size * level;
        match total_spaces {
            1 => Cow::Borrowed(" "),
            2 => Cow::Borrowed("  "),
            4 => Cow::Borrowed("    "),
            8 => Cow::Borrowed("        "),
            _ => Cow::Owned(" ".repeat(total_spaces)),
        }
    }

    /// Get tabs indentation for a specific level
    fn tabs_for_level(&self, level: usize) -> Cow<'static, str> {
        match level {
            1 => Cow::Borrowed("\t"),
            2 => Cow::Borrowed("\t\t"),
            3 => Cow::Borrowed("\t\t\t"),
            4 => Cow::Borrowed("\t\t\t\t"),
            _ => Cow::Owned("\t".repeat(level)),
        }
    }
}

/// Format result with additional metadata.
#[derive(Debug, Clone)]
pub struct FormatResult {
    /// The formatted content.
    pub content: String,
    
    /// Whether the content was changed.
    pub changed: bool,
    
    /// Formatting statistics.
    pub stats: FormatStats,
}

/// Statistics about the formatting operation.
#[derive(Debug, Clone, Default)]
pub struct FormatStats {
    /// Number of lines processed.
    pub lines_processed: usize,
    
    /// Number of nodes traversed.
    pub nodes_traversed: usize,
    
    /// Number of formatting rules applied.
    pub rules_applied: usize,
    
    /// Processing time in microseconds.
    pub processing_time_micros: u64,
}

/// Utility functions for formatting.
pub mod utils {
    
    use tree_sitter::Node;

    /// Check if a line should be wrapped based on length.
    pub fn should_wrap_line(current_length: usize, addition: usize, max_length: usize) -> bool {
        current_length + addition > max_length
    }

    /// Normalize whitespace in a string.
    pub fn normalize_whitespace(text: &str) -> String {
        // Replace multiple whitespace characters with single space
        let mut result = String::new();
        let mut prev_was_whitespace = false;
        
        for ch in text.chars() {
            if ch.is_whitespace() {
                if !prev_was_whitespace {
                    result.push(' ');
                }
                prev_was_whitespace = true;
            } else {
                result.push(ch);
                prev_was_whitespace = false;
            }
        }
        
        result
    }

    /// Count the number of leading whitespace characters.
    pub fn count_leading_whitespace(text: &str) -> usize {
        text.chars().take_while(|c| c.is_whitespace()).count()
    }

    /// Extract lines from source text with line numbers.
    pub fn extract_lines(source: &str) -> Vec<(usize, &str)> {
        source
            .lines()
            .enumerate()
            .map(|(i, line)| (i + 1, line))
            .collect()
    }

    /// Check if a node is a leaf node (has no children).
    pub fn is_leaf_node(node: &Node) -> bool {
        node.child_count() == 0
    }

    /// Get the depth of a node in the AST.
    pub fn node_depth(node: Node) -> usize {
        let mut depth = 0;
        let mut current = node;
        
        while let Some(parent) = current.parent() {
            depth += 1;
            current = parent;
        }
        
        depth
    }

    /// Check if a node spans multiple lines.
    pub fn spans_multiple_lines(node: &Node) -> bool {
        node.start_position().row != node.end_position().row
    }
}
