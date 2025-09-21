//! Rust language formatter implementation.

use super::{FormattingRule, LanguageFormatter, RuleManager};
use crate::{
    error::StandardizeResult,
    formatting::{
        ast::{AstTraverser, AstVisitor, BaseFormatter},
        FormatContext, FormatOptions, Formatter,
    },
    parser::{node_utils, LanguageId, ParsedSource},
};
use std::sync::Arc;
use tree_sitter::Node;

/// Rust-specific formatter.
pub struct RustFormatter {
    rule_manager: RuleManager,
}

impl RustFormatter {
    /// Create a new Rust formatter.
    pub fn new() -> Self {
        let mut formatter = Self {
            rule_manager: RuleManager::new(),
        };

        // Register Rust-specific formatting rules
        formatter.register_rules();
        formatter
    }

    /// Register all Rust formatting rules.
    fn register_rules(&mut self) {
        self.rule_manager.add_rule(UseStatementRule);
        self.rule_manager.add_rule(FunctionDefinitionRule);
        self.rule_manager.add_rule(StructDefinitionRule);
        self.rule_manager.add_rule(ImplBlockRule);
        self.rule_manager.add_rule(MatchExpressionRule);
        self.rule_manager.add_rule(AttributeRule);
    }
}

impl Formatter for RustFormatter {
    fn format(&self, source: &ParsedSource, options: &FormatOptions) -> StandardizeResult<String> {
        let mut formatter = RustAstFormatter::new(options.clone());
        let mut traverser = AstTraverser::new(source);
        
        formatter.set_source(source);
        traverser.traverse(&mut formatter)?;
        
        Ok(formatter.take_output())
    }

    fn language_id(&self) -> LanguageId {
        LanguageId::Rust
    }

    fn supports_partial_formatting(&self) -> bool {
        true
    }
}

impl LanguageFormatter for RustFormatter {
    fn get_rules(&self) -> Vec<Arc<dyn FormattingRule>> {
        // Return a copy of rules for inspection
        vec![]
    }
}

/// AST visitor for Rust formatting.
struct RustAstFormatter {
    base: BaseFormatter,
    #[allow(dead_code)]
    in_use_group: bool,
    current_source: Option<String>,
}

impl RustAstFormatter {
    fn new(options: FormatOptions) -> Self {
        Self {
            base: BaseFormatter::new(options),
            in_use_group: false,
            current_source: None,
        }
    }

    fn take_output(self) -> String {
        self.base.take_output()
    }

    fn write(&mut self, text: &str) {
        self.base.write(text);
    }

    fn writeln(&mut self, text: &str) {
        self.base.writeln(text);
    }

    fn write_indent(&mut self, level: usize) {
        self.base.write_indent(level);
    }

    fn set_source(&mut self, source: &ParsedSource) {
        self.current_source = Some(source.source_str().to_string());
    }

    fn get_node_text(&self, node: &Node) -> String {
        if let Some(ref source) = self.current_source {
            let start = node.start_byte();
            let end = node.end_byte();
            if start < source.len() && end <= source.len() && start <= end {
                source[start..end].to_string()
            } else {
                "<invalid>".to_string()
            }
        } else {
            "<no source>".to_string()
        }
    }
}

impl AstVisitor for RustAstFormatter {
    fn visit_node_pre(&mut self, node: &Node, context: &mut FormatContext) -> StandardizeResult<()> {
        // Simple implementation that just reproduces the source
        if node.child_count() == 0 {
            // Leaf node - write its text
            let text = self.get_node_text(node);
            if !text.trim().is_empty() {
                self.write(&text);
            }
        }
        Ok(())
    }

    fn visit_node_post(&mut self, _node: &Node, _context: &mut FormatContext) -> StandardizeResult<()> {
        // Simple post-visit - nothing to do for now
        Ok(())
    }
}

impl RustAstFormatter {
    fn format_use_declaration(&mut self, node: &Node, context: &mut FormatContext) -> StandardizeResult<()> {
        self.write_indent(context.indent_level);
        self.write("use ");
        
        // Format the use path
        if let Some(use_clause) = node.child_by_field_name("argument") {
            self.format_use_path(&use_clause)?;
        }
        
        self.writeln(";");
        Ok(())
    }

    fn format_use_path(&mut self, node: &Node) -> StandardizeResult<()> {
        match node.kind() {
            "scoped_use_list" => {
                // Format: use path::{item1, item2};
                if let Some(path) = node.child_by_field_name("path") {
                    // Write the path part
                    self.write(&node_utils::node_text(&path, &[]));
                    self.write("::");
                }
                
                if let Some(use_list) = node.child_by_field_name("list") {
                    self.format_use_list(&use_list)?;
                }
            }
            
            "use_list" => {
                self.format_use_list(node)?;
            }
            
            _ => {
                // Simple path
                self.write(&node_utils::node_text(node, &[]));
            }
        }
        
        Ok(())
    }

    fn format_use_list(&mut self, node: &Node) -> StandardizeResult<()> {
        self.write("{");
        
        let mut cursor = node.walk();
        let children: Vec<Node> = node.children(&mut cursor)
            .filter(|child| child.kind() != "," && child.kind() != "{" && child.kind() != "}")
            .collect();

        for (i, child) in children.iter().enumerate() {
            if i > 0 {
                self.write(", ");
            }
            self.write(&node_utils::node_text(child, &[]));
        }
        
        self.write("}");
        Ok(())
    }

    fn format_function_item(&mut self, node: &Node, context: &mut FormatContext) -> StandardizeResult<()> {
        self.write_indent(context.indent_level);
        
        // Format visibility
        if let Some(visibility) = node.child_by_field_name("visibility") {
            self.write(&node_utils::node_text(&visibility, &[]));
            self.write(" ");
        }
        
        self.write("fn ");
        
        // Function name
        if let Some(name) = node.child_by_field_name("name") {
            self.write(&node_utils::node_text(&name, &[]));
        }
        
        // Generic parameters
        if let Some(generics) = node.child_by_field_name("type_parameters") {
            self.write(&node_utils::node_text(&generics, &[]));
        }
        
        // Parameters
        if let Some(params) = node.child_by_field_name("parameters") {
            self.format_parameters(&params)?;
        }
        
        // Return type
        if let Some(return_type) = node.child_by_field_name("return_type") {
            self.write(" ");
            self.write(&node_utils::node_text(&return_type, &[]));
        }
        
        self.write(" ");
        
        Ok(())
    }

    fn format_parameters(&mut self, node: &Node) -> StandardizeResult<()> {
        self.write("(");
        
        let mut cursor = node.walk();
        let params: Vec<Node> = node.children(&mut cursor)
            .filter(|child| matches!(child.kind(), "parameter" | "self_parameter"))
            .collect();

        for (i, param) in params.iter().enumerate() {
            if i > 0 {
                self.write(", ");
            }
            self.write(&node_utils::node_text(param, &[]));
        }
        
        self.write(")");
        Ok(())
    }

    fn format_struct_item(&mut self, node: &Node, context: &mut FormatContext) -> StandardizeResult<()> {
        self.write_indent(context.indent_level);
        
        // Format visibility
        if let Some(visibility) = node.child_by_field_name("visibility") {
            self.write(&node_utils::node_text(&visibility, &[]));
            self.write(" ");
        }
        
        self.write("struct ");
        
        // Struct name
        if let Some(name) = node.child_by_field_name("name") {
            self.write(&node_utils::node_text(&name, &[]));
        }
        
        // Generic parameters
        if let Some(generics) = node.child_by_field_name("type_parameters") {
            self.write(&node_utils::node_text(&generics, &[]));
        }
        
        Ok(())
    }

    fn format_impl_item(&mut self, node: &Node, context: &mut FormatContext) -> StandardizeResult<()> {
        self.write_indent(context.indent_level);
        self.write("impl");
        
        // Generic parameters
        if let Some(generics) = node.child_by_field_name("type_parameters") {
            self.write(&node_utils::node_text(&generics, &[]));
        }
        
        self.write(" ");
        
        // Type being implemented
        if let Some(impl_type) = node.child_by_field_name("type") {
            self.write(&node_utils::node_text(&impl_type, &[]));
        }
        
        // Trait being implemented
        if let Some(trait_impl) = node.child_by_field_name("trait") {
            self.write(" for ");
            self.write(&node_utils::node_text(&trait_impl, &[]));
        }
        
        self.write(" ");
        
        Ok(())
    }

    fn format_match_expression(&mut self, node: &Node, _context: &mut FormatContext) -> StandardizeResult<()> {
        self.write("match ");
        
        // Match value
        if let Some(value) = node.child_by_field_name("value") {
            self.write(&node_utils::node_text(&value, &[]));
        }
        
        self.write(" ");
        
        Ok(())
    }

    fn format_attribute_item(&mut self, node: &Node, context: &mut FormatContext) -> StandardizeResult<()> {
        self.write_indent(context.indent_level);
        self.writeln(&node_utils::node_text(node, &[]));
        Ok(())
    }

    fn format_block_start(&mut self, _node: &Node, context: &mut FormatContext) -> StandardizeResult<()> {
        self.writeln("{");
        context.indent();
        Ok(())
    }

    fn format_block_end(&mut self, _node: &Node, context: &mut FormatContext) -> StandardizeResult<()> {
        context.dedent();
        self.write_indent(context.indent_level);
        self.writeln("}");
        Ok(())
    }
}

// Rust-specific formatting rules

struct UseStatementRule;

impl FormattingRule for UseStatementRule {
    fn name(&self) -> &'static str {
        "rust_use_statement"
    }

    fn matches(&self, node: &Node, _source: &ParsedSource) -> bool {
        node.kind() == "use_declaration"
    }

    fn apply(&self, node: &Node, source: &ParsedSource, _options: &FormatOptions) -> StandardizeResult<String> {
        // Sort and format use statements
        let text = node_utils::node_text(node, source.source_bytes());
        Ok(text.to_string()) // Simplified for now
    }

    fn priority(&self) -> i32 {
        100
    }
}

struct FunctionDefinitionRule;

impl FormattingRule for FunctionDefinitionRule {
    fn name(&self) -> &'static str {
        "rust_function_definition"
    }

    fn matches(&self, node: &Node, _source: &ParsedSource) -> bool {
        node.kind() == "function_item"
    }

    fn apply(&self, node: &Node, source: &ParsedSource, _options: &FormatOptions) -> StandardizeResult<String> {
        // Format function definitions
        let text = node_utils::node_text(node, source.source_bytes());
        Ok(text.to_string()) // Simplified for now
    }

    fn priority(&self) -> i32 {
        90
    }
}

struct StructDefinitionRule;

impl FormattingRule for StructDefinitionRule {
    fn name(&self) -> &'static str {
        "rust_struct_definition"
    }

    fn matches(&self, node: &Node, _source: &ParsedSource) -> bool {
        node.kind() == "struct_item"
    }

    fn apply(&self, node: &Node, source: &ParsedSource, _options: &FormatOptions) -> StandardizeResult<String> {
        let text = node_utils::node_text(node, source.source_bytes());
        Ok(text.to_string()) // Simplified for now
    }

    fn priority(&self) -> i32 {
        80
    }
}

struct ImplBlockRule;

impl FormattingRule for ImplBlockRule {
    fn name(&self) -> &'static str {
        "rust_impl_block"
    }

    fn matches(&self, node: &Node, _source: &ParsedSource) -> bool {
        node.kind() == "impl_item"
    }

    fn apply(&self, node: &Node, source: &ParsedSource, _options: &FormatOptions) -> StandardizeResult<String> {
        let text = node_utils::node_text(node, source.source_bytes());
        Ok(text.to_string()) // Simplified for now
    }

    fn priority(&self) -> i32 {
        70
    }
}

struct MatchExpressionRule;

impl FormattingRule for MatchExpressionRule {
    fn name(&self) -> &'static str {
        "rust_match_expression"
    }

    fn matches(&self, node: &Node, _source: &ParsedSource) -> bool {
        node.kind() == "match_expression"
    }

    fn apply(&self, node: &Node, source: &ParsedSource, _options: &FormatOptions) -> StandardizeResult<String> {
        let text = node_utils::node_text(node, source.source_bytes());
        Ok(text.to_string()) // Simplified for now
    }

    fn priority(&self) -> i32 {
        60
    }
}

struct AttributeRule;

impl FormattingRule for AttributeRule {
    fn name(&self) -> &'static str {
        "rust_attribute"
    }

    fn matches(&self, node: &Node, _source: &ParsedSource) -> bool {
        node.kind() == "attribute_item"
    }

    fn apply(&self, node: &Node, source: &ParsedSource, _options: &FormatOptions) -> StandardizeResult<String> {
        let text = node_utils::node_text(node, source.source_bytes());
        Ok(text.to_string()) // Simplified for now
    }

    fn priority(&self) -> i32 {
        110
    }
}
