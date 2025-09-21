//! Language-specific formatters and rules.

pub mod rust;
pub mod python; 
pub mod typescript;
pub mod javascript;

use crate::{
    error::StandardizeResult,
    formatting::{FormatOptions, Formatter},
    parser::ParsedSource,
};
use std::sync::Arc;

/// Common functionality for language formatters.
pub trait LanguageFormatter: Formatter {
    /// Get language-specific formatting rules.
    /// Returns Arc-wrapped rules for efficient sharing.
    fn get_rules(&self) -> Vec<Arc<dyn FormattingRule>>;
    
    /// Apply language-specific transformations before formatting.
    fn preprocess(&self, source: &ParsedSource) -> StandardizeResult<ParsedSource> {
        // Default implementation returns source unchanged
        Ok(ParsedSource::new(
            source.tree.clone(),
            source.source.clone(),
            source.language_id,
            source.file_path.clone(),
        ))
    }
    
    /// Apply language-specific transformations after formatting.
    fn postprocess(&self, formatted: String) -> StandardizeResult<String> {
        // Default implementation returns formatted unchanged
        Ok(formatted)
    }
}

/// A formatting rule that can be applied to AST nodes.
pub trait FormattingRule: Send + Sync {
    /// Get the name of this rule.
    fn name(&self) -> &'static str;
    
    /// Check if this rule applies to the given node.
    fn matches(&self, node: &tree_sitter::Node, source: &ParsedSource) -> bool;
    
    /// Apply the rule to format the node.
    fn apply(
        &self,
        node: &tree_sitter::Node,
        source: &ParsedSource,
        options: &FormatOptions,
    ) -> StandardizeResult<String>;
    
    /// Get the priority of this rule (higher numbers = higher priority).
    fn priority(&self) -> i32 {
        0
    }
}

/// Rule manager for organizing and applying formatting rules.
/// Optimized with smart pointers for efficient sharing of rules.
pub struct RuleManager {
    rules: Vec<Arc<dyn FormattingRule>>,
}

impl RuleManager {
    /// Create a new rule manager.
    pub fn new() -> Self {
        Self {
            rules: Vec::new(),
        }
    }
    
    /// Add a rule to the manager.
    pub fn add_rule<R: FormattingRule + 'static>(&mut self, rule: R) {
        self.rules.push(Arc::new(rule));
    }
    
    /// Add a shared rule to the manager.
    pub fn add_shared_rule(&mut self, rule: Arc<dyn FormattingRule>) {
        self.rules.push(rule);
    }
    
    /// Get all rules that match a given node.
    /// Returns Arc clones for efficient sharing without borrowing issues.
    pub fn get_matching_rules(&self, node: &tree_sitter::Node, source: &ParsedSource) -> Vec<Arc<dyn FormattingRule>> {
        self.rules
            .iter()
            .filter(|rule| rule.matches(node, source))
            .map(|rule| Arc::clone(rule))
            .collect()
    }
    
    /// Apply the best matching rule to a node.
    pub fn apply_best_rule(
        &self,
        node: &tree_sitter::Node,
        source: &ParsedSource,
        options: &FormatOptions,
    ) -> StandardizeResult<Option<String>> {
        let mut matching_rules = self.get_matching_rules(node, source);
        
        if matching_rules.is_empty() {
            return Ok(None);
        }
        
        // Sort by priority (highest first)
        matching_rules.sort_by(|a, b| b.priority().cmp(&a.priority()));
        
        // Apply the highest priority rule
        let formatted = matching_rules[0].apply(node, source, options)?;
        Ok(Some(formatted))
    }
}

impl Default for RuleManager {
    fn default() -> Self {
        Self::new()
    }
}

/// Common formatting utilities used across languages.
pub mod common {
    
    use crate::parser::node_utils;

    /// Remove excessive blank lines, keeping at most `max_blank_lines`.
    pub fn normalize_blank_lines(text: &str, max_blank_lines: usize) -> String {
        let lines: Vec<&str> = text.lines().collect();
        let mut result = Vec::new();
        let mut consecutive_blank = 0;

        for line in lines {
            if line.trim().is_empty() {
                consecutive_blank += 1;
                if consecutive_blank <= max_blank_lines {
                    result.push(line);
                }
            } else {
                consecutive_blank = 0;
                result.push(line);
            }
        }

        result.join("\n")
    }

    /// Ensure proper spacing around operators.
    pub fn normalize_operator_spacing(text: &str, operators: &[&str]) -> String {
        let mut result = text.to_string();
        
        for op in operators {
            let _pattern = format!("\\s*{}\\s*", regex::escape(op));
            let replacement = format!(" {} ", op);
            // This would require regex crate, for now just implement basic version
            result = result.replace(op, &replacement);
        }
        
        result
    }

    /// Format a comma-separated list with proper spacing.
    pub fn format_comma_list(items: Vec<&str>, multiline: bool, indent: &str) -> String {
        if items.is_empty() {
            return String::new();
        }

        if multiline {
            let mut result = String::new();
            for (i, item) in items.iter().enumerate() {
                if i > 0 {
                    result.push(',');
                    result.push('\n');
                    result.push_str(indent);
                }
                result.push_str(item);
            }
            result
        } else {
            items.join(", ")
        }
    }

    /// Check if parentheses are needed around an expression.
    pub fn needs_parentheses(node: &tree_sitter::Node, parent: Option<tree_sitter::Node>) -> bool {
        // Basic precedence check - specific languages should override
        let parent = match parent {
            Some(p) => p,
            None => return false,
        };

        match (node.kind(), parent.kind()) {
            ("binary_expression", "binary_expression") => true,
            ("conditional_expression", "binary_expression") => true,
            _ => false,
        }
    }

    /// Extract string literal content without quotes.
    pub fn extract_string_content(node: &tree_sitter::Node, source: &[u8]) -> Option<String> {
        let text = node_utils::node_text(node, source);
        
        if text.len() >= 2 {
            let quote_char = text.chars().next()?;
            if quote_char == '"' || quote_char == '\'' {
                return Some(text[1..text.len()-1].to_string());
            }
        }
        
        None
    }

    /// Check if a node is a comment.
    pub fn is_comment(node: &tree_sitter::Node) -> bool {
        node.kind().contains("comment")
    }

    /// Check if a node represents whitespace.
    pub fn is_whitespace(node: &tree_sitter::Node) -> bool {
        matches!(node.kind(), "whitespace" | "newline")
    }

    /// Get the indentation level based on nesting.
    pub fn calculate_indent_level(node: tree_sitter::Node) -> usize {
        let mut level = 0;
        let mut current = node;

        while let Some(parent) = current.parent() {
            if is_block_node(&parent) {
                level += 1;
            }
            current = parent;
        }

        level
    }

    /// Check if a node represents a block that increases indentation.
    fn is_block_node(node: &tree_sitter::Node) -> bool {
        matches!(
            node.kind(),
            "block"
            | "function_body"
            | "class_body"
            | "if_statement"
            | "while_statement"
            | "for_statement"
            | "switch_statement"
            | "case_clause"
        )
    }
}
