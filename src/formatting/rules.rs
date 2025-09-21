//! Generic formatting rules that apply across languages.

use super::{FormatOptions, FormatContext};
use crate::{
    error::StandardizeResult,
    parser::{node_utils, ParsedSource},
};
use tree_sitter::Node;

/// Generic formatting rule trait.
pub trait GenericFormattingRule: Send + Sync {
    /// Get the name of this rule.
    fn name(&self) -> &'static str;
    
    /// Check if this rule applies to the given node.
    fn matches(&self, node: &Node, source: &ParsedSource) -> bool;
    
    /// Apply the rule to format the node.
    fn apply(
        &self,
        node: &Node,
        source: &ParsedSource,
        options: &FormatOptions,
        context: &mut FormatContext,
    ) -> StandardizeResult<String>;
    
    /// Get the priority of this rule.
    fn priority(&self) -> i32 {
        0
    }
}

/// Rule for normalizing whitespace.
pub struct WhitespaceNormalizationRule;

impl GenericFormattingRule for WhitespaceNormalizationRule {
    fn name(&self) -> &'static str {
        "whitespace_normalization"
    }

    fn matches(&self, node: &Node, _source: &ParsedSource) -> bool {
        // Apply to all text nodes
        node.kind() == "string_content" || node.kind() == "comment"
    }

    fn apply(
        &self,
        node: &Node,
        source: &ParsedSource,
        options: &FormatOptions,
        _context: &mut FormatContext,
    ) -> StandardizeResult<String> {
        let text = node_utils::node_text(node, source.source_bytes());
        
        if !options.normalize_whitespace {
            return Ok(text.to_string());
        }

        // Normalize whitespace within the text
        let normalized = text
            .lines()
            .map(|line| line.trim_end()) // Remove trailing whitespace
            .collect::<Vec<_>>()
            .join("\n");

        Ok(normalized)
    }

    fn priority(&self) -> i32 {
        10 // Low priority - should run after most other rules
    }
}

/// Rule for handling indentation.
pub struct IndentationRule;

impl GenericFormattingRule for IndentationRule {
    fn name(&self) -> &'static str {
        "indentation"
    }

    fn matches(&self, node: &Node, _source: &ParsedSource) -> bool {
        // Apply to block-like nodes
        matches!(
            node.kind(),
            "block"
            | "statement_block"
            | "function_body"
            | "class_body"
            | "if_statement"
            | "while_statement"
            | "for_statement"
        )
    }

    fn apply(
        &self,
        node: &Node,
        source: &ParsedSource,
        options: &FormatOptions,
        context: &mut FormatContext,
    ) -> StandardizeResult<String> {
        let mut result = String::new();
        let _indent_str = options.indent_string();
        
        // Add opening brace with proper indentation
        result.push_str(&options.indent_for_level(context.indent_level));
        
        if matches!(node.kind(), "block" | "statement_block" | "function_body" | "class_body") {
            result.push_str("{\n");
            context.indent();
        }

        // Process child nodes
        let mut cursor = node.walk();
        for child in node.children(&mut cursor) {
            if !child.kind().contains("whitespace") && !child.kind().contains("newline") {
                result.push_str(&options.indent_for_level(context.indent_level));
                result.push_str(&node_utils::node_text(&child, source.source_bytes()));
                result.push('\n');
            }
        }

        // Add closing brace
        if matches!(node.kind(), "block" | "statement_block" | "function_body" | "class_body") {
            context.dedent();
            result.push_str(&options.indent_for_level(context.indent_level));
            result.push('}');
        }

        Ok(result)
    }

    fn priority(&self) -> i32 {
        80 // High priority for structural formatting
    }
}

/// Rule for line length management.
pub struct LineLengthRule;

impl GenericFormattingRule for LineLengthRule {
    fn name(&self) -> &'static str {
        "line_length"
    }

    fn matches(&self, node: &Node, _source: &ParsedSource) -> bool {
        // Apply to expressions that might need wrapping
        matches!(
            node.kind(),
            "call_expression"
            | "function_call"
            | "method_call"
            | "array"
            | "list"
            | "arguments"
            | "parameters"
        )
    }

    fn apply(
        &self,
        node: &Node,
        source: &ParsedSource,
        options: &FormatOptions,
        context: &mut FormatContext,
    ) -> StandardizeResult<String> {
        let text = node_utils::node_text(node, source.source_bytes());
        let current_line_length = context.current_line_length;
        
        // Check if the line would be too long
        if current_line_length + text.len() <= options.max_line_length {
            return Ok(text.to_string());
        }

        // Need to wrap - this is a simplified approach
        match node.kind() {
            "arguments" | "parameters" => {
                self.wrap_comma_separated(node, source, options, context)
            }
            "array" | "list" => {
                self.wrap_array_like(node, source, options, context)
            }
            _ => Ok(text.to_string()), // Fallback to original text
        }
    }

    fn priority(&self) -> i32 {
        50 // Medium priority
    }
}

impl LineLengthRule {
    /// Wrap comma-separated items.
    fn wrap_comma_separated(
        &self,
        node: &Node,
        source: &ParsedSource,
        options: &FormatOptions,
        context: &mut FormatContext,
    ) -> StandardizeResult<String> {
        let mut result = String::new();
        result.push('(');

        let mut cursor = node.walk();
        let items: Vec<Node> = node.children(&mut cursor)
            .filter(|child| child.kind() != "," && child.kind() != "(" && child.kind() != ")")
            .collect();

        if items.len() > 1 {
            result.push('\n');
            for (i, item) in items.iter().enumerate() {
                result.push_str(&options.indent_for_level(context.indent_level + 1));
                result.push_str(&node_utils::node_text(item, source.source_bytes()));
                
                if i < items.len() - 1 {
                    result.push(',');
                }
                result.push('\n');
            }
            result.push_str(&options.indent_for_level(context.indent_level));
        } else if let Some(item) = items.first() {
            result.push_str(&node_utils::node_text(item, source.source_bytes()));
        }

        result.push(')');
        Ok(result)
    }

    /// Wrap array-like structures.
    fn wrap_array_like(
        &self,
        node: &Node,
        source: &ParsedSource,
        options: &FormatOptions,
        context: &mut FormatContext,
    ) -> StandardizeResult<String> {
        let mut result = String::new();
        result.push('[');

        let mut cursor = node.walk();
        let items: Vec<Node> = node.children(&mut cursor)
            .filter(|child| child.kind() != "," && child.kind() != "[" && child.kind() != "]")
            .collect();

        if items.len() > 3 {
            result.push('\n');
            for (i, item) in items.iter().enumerate() {
                result.push_str(&options.indent_for_level(context.indent_level + 1));
                result.push_str(&node_utils::node_text(item, source.source_bytes()));
                
                if i < items.len() - 1 {
                    result.push(',');
                }
                result.push('\n');
            }
            result.push_str(&options.indent_for_level(context.indent_level));
        } else {
            for (i, item) in items.iter().enumerate() {
                if i > 0 {
                    result.push_str(", ");
                }
                result.push_str(&node_utils::node_text(item, source.source_bytes()));
            }
        }

        result.push(']');
        Ok(result)
    }
}

/// Rule for blank line management.
pub struct BlankLineRule;

impl GenericFormattingRule for BlankLineRule {
    fn name(&self) -> &'static str {
        "blank_lines"
    }

    fn matches(&self, node: &Node, _source: &ParsedSource) -> bool {
        // Apply to top-level declarations
        matches!(
            node.kind(),
            "function_declaration"
            | "function_definition"
            | "function_item"
            | "class_declaration"
            | "class_definition"
            | "struct_item"
            | "impl_item"
        )
    }

    fn apply(
        &self,
        node: &Node,
        source: &ParsedSource,
        _options: &FormatOptions,
        context: &mut FormatContext,
    ) -> StandardizeResult<String> {
        let text = node_utils::node_text(node, source.source_bytes());
        
        // Add blank line before major declarations (except the first one)
        let mut result = String::new();
        
        if !context.at_line_start && context.indent_level == 0 {
            result.push('\n');
        }
        
        result.push_str(text);
        Ok(result)
    }

    fn priority(&self) -> i32 {
        20 // Low-medium priority
    }
}

/// Rule for comment formatting.
pub struct CommentFormattingRule;

impl GenericFormattingRule for CommentFormattingRule {
    fn name(&self) -> &'static str {
        "comment_formatting"
    }

    fn matches(&self, node: &Node, _source: &ParsedSource) -> bool {
        node.kind().contains("comment")
    }

    fn apply(
        &self,
        node: &Node,
        source: &ParsedSource,
        _options: &FormatOptions,
        _context: &mut FormatContext,
    ) -> StandardizeResult<String> {
        let text = node_utils::node_text(node, source.source_bytes()).trim();
        
        // Ensure proper spacing after comment markers
        let formatted = if text.starts_with("//") {
            if text.len() > 2 && !text.chars().nth(2).unwrap_or(' ').is_whitespace() {
                format!("// {}", &text[2..])
            } else {
                text.to_string()
            }
        } else if text.starts_with('#') {
            if text.len() > 1 && !text.chars().nth(1).unwrap_or(' ').is_whitespace() {
                format!("# {}", &text[1..])
            } else {
                text.to_string()
            }
        } else {
            text.to_string()
        };

        Ok(formatted)
    }

    fn priority(&self) -> i32 {
        30 // Medium-low priority
    }
}

/// Rule manager for generic formatting rules.
pub struct GenericRuleManager {
    rules: Vec<Box<dyn GenericFormattingRule>>,
}

impl GenericRuleManager {
    /// Create a new rule manager with default rules.
    pub fn with_defaults() -> Self {
        let mut manager = Self {
            rules: Vec::new(),
        };

        manager.add_rule(WhitespaceNormalizationRule);
        manager.add_rule(IndentationRule);
        manager.add_rule(LineLengthRule);
        manager.add_rule(BlankLineRule);
        manager.add_rule(CommentFormattingRule);

        manager
    }

    /// Add a rule to the manager.
    pub fn add_rule<R: GenericFormattingRule + 'static>(&mut self, rule: R) {
        self.rules.push(Box::new(rule));
    }

    /// Get all rules that match a given node.
    pub fn get_matching_rules(&self, node: &Node, source: &ParsedSource) -> Vec<&dyn GenericFormattingRule> {
        self.rules
            .iter()
            .filter(|rule| rule.matches(node, source))
            .map(|rule| rule.as_ref())
            .collect()
    }

    /// Apply the best matching rule to a node.
    pub fn apply_best_rule(
        &self,
        node: &Node,
        source: &ParsedSource,
        options: &FormatOptions,
        context: &mut FormatContext,
    ) -> StandardizeResult<Option<String>> {
        let mut matching_rules = self.get_matching_rules(node, source);
        
        if matching_rules.is_empty() {
            return Ok(None);
        }
        
        // Sort by priority (highest first)
        matching_rules.sort_by(|a, b| b.priority().cmp(&a.priority()));
        
        // Apply the highest priority rule
        let formatted = matching_rules[0].apply(node, source, options, context)?;
        Ok(Some(formatted))
    }

    /// Get the number of rules.
    pub fn rule_count(&self) -> usize {
        self.rules.len()
    }

    /// Clear all rules.
    pub fn clear(&mut self) {
        self.rules.clear();
    }
}

impl Default for GenericRuleManager {
    fn default() -> Self {
        Self::with_defaults()
    }
}
