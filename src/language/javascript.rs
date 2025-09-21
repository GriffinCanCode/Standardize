//! JavaScript language formatter implementation.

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

/// JavaScript-specific formatter.
pub struct JavaScriptFormatter {
    rule_manager: RuleManager,
}

impl JavaScriptFormatter {
    /// Create a new JavaScript formatter.
    pub fn new() -> Self {
        let mut formatter = Self {
            rule_manager: RuleManager::new(),
        };

        // Register JavaScript-specific formatting rules
        formatter.register_rules();
        formatter
    }

    /// Register all JavaScript formatting rules.
    fn register_rules(&mut self) {
        // Rules will be implemented when AST formatting is complete
    }
    
    /// Simple JavaScript formatter for basic structure preservation
    fn simple_javascript_format(&self, code: &str, options: &FormatOptions) -> StandardizeResult<String> {
        let mut result = String::new();
        let mut indent_level = 0;
        let indent_str = match options.indent.style {
            crate::formatting::IndentStyle::Spaces => " ".repeat(options.indent.size),
            crate::formatting::IndentStyle::Tabs => "\t".to_string(),
        };
        
        for line in code.lines() {
            let trimmed = line.trim();
            if trimmed.is_empty() {
                result.push('\n');
                continue;
            }
            
            // Handle closing braces - decrease indent before writing line
            if trimmed.starts_with('}') && indent_level > 0 {
                indent_level -= 1;
            }
            
            // Add indentation
            result.push_str(&indent_str.repeat(indent_level));
            result.push_str(trimmed);
            result.push('\n');
            
            // Increase indent after opening braces or certain keywords
            if trimmed.ends_with('{') {
                indent_level += 1;
            }
        }
        
        Ok(result.trim_end().to_string())
    }
}

impl Formatter for JavaScriptFormatter {
    fn format(&self, source: &ParsedSource, options: &FormatOptions) -> StandardizeResult<String> {
        // Simple fallback formatter until full AST implementation is complete
        let formatted = self.simple_javascript_format(source.source_str(), options)?;
        Ok(formatted)
    }

    fn language_id(&self) -> LanguageId {
        LanguageId::JavaScript
    }

    fn supports_partial_formatting(&self) -> bool {
        true
    }
}

impl LanguageFormatter for JavaScriptFormatter {
    fn get_rules(&self) -> Vec<Arc<dyn FormattingRule>> {
        vec![]
    }
}

/// AST visitor for JavaScript formatting.
struct JavaScriptAstFormatter {
    base: BaseFormatter,
    source: Option<ParsedSource>,
    in_object_expression: bool,
    in_array_expression: bool,
}

impl JavaScriptAstFormatter {
    fn new(options: FormatOptions) -> Self {
        Self {
            base: BaseFormatter::new(options),
            source: None,
            in_object_expression: false,
            in_array_expression: false,
        }
    }

    fn set_source(&mut self, source: &ParsedSource) {
        self.source = Some(source.clone());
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

    fn get_node_text(&self, node: &Node) -> &str {
        if let Some(ref source) = self.source {
            node_utils::node_text(node, source.source_bytes())
        } else {
            ""
        }
    }

    fn should_add_semicolon(&self) -> bool {
        self.base.options()
            .get_language_option::<bool>("semicolons")
            .unwrap_or(true)
    }

    fn should_add_trailing_comma(&self) -> bool {
        self.base.options()
            .get_language_option::<String>("trailing_commas")
            .map(|s| s == "es5" || s == "all")
            .unwrap_or(true)
    }

    fn bracket_spacing(&self) -> bool {
        self.base.options()
            .get_language_option::<bool>("bracket_spacing")
            .unwrap_or(true)
    }
}

impl AstVisitor for JavaScriptAstFormatter {
    fn visit_node_pre(&mut self, node: &Node, context: &mut FormatContext) -> StandardizeResult<()> {
        match node.kind() {
            "program" => Ok(()),
            
            "import_statement" => {
                self.format_import_statement(node, context)
            }
            
            "function_declaration" => {
                self.format_function_declaration(node, context)
            }
            
            "class_declaration" => {
                self.format_class_declaration(node, context)
            }
            
            "arrow_function" => {
                self.format_arrow_function(node, context)
            }
            
            "object" => {
                self.in_object_expression = true;
                self.format_object_expression(node, context)
            }
            
            "array" => {
                self.in_array_expression = true;
                self.format_array_expression(node, context)
            }
            
            "statement_block" => {
                self.format_block_start(node, context)
            }
            
            "if_statement" => {
                self.format_if_statement(node, context)
            }
            
            "for_statement" => {
                self.format_for_statement(node, context)
            }
            
            "while_statement" => {
                self.format_while_statement(node, context)
            }
            
            _ => Ok(()),
        }
    }

    fn visit_node_post(&mut self, node: &Node, context: &mut FormatContext) -> StandardizeResult<()> {
        match node.kind() {
            "object" => {
                self.in_object_expression = false;
                self.format_object_expression_end(node, context)
            }
            
            "array" => {
                self.in_array_expression = false;
                self.format_array_expression_end(node, context)
            }
            
            "statement_block" => {
                self.format_block_end(node, context)
            }
            
            _ => Ok(()),
        }
    }
}

impl JavaScriptAstFormatter {
    /// Format a tree-sitter Node recursively
    fn format_node(&mut self, node: &Node) -> StandardizeResult<()> {
        // Simple node formatting - just write the text content
        let text = self.get_node_text(node).to_string();
        self.write(&text);
        Ok(())
    }

    fn format_import_statement(&mut self, node: &Node, context: &mut FormatContext) -> StandardizeResult<()> {
        self.write_indent(context.indent_level);
        self.write("import ");

        // Import clause
        if let Some(import_clause) = node.child_by_field_name("import_clause") {
            let text = self.get_node_text(&import_clause).to_string();
            self.write(&text);
        }

        self.write(" from ");

        // Module source
        if let Some(source) = node.child_by_field_name("source") {
            let text = self.get_node_text(&source).to_string();
            self.write(&text);
        }

        if self.should_add_semicolon() {
            self.write(";");
        }
        
        self.writeln("");
        Ok(())
    }

    fn format_function_declaration(&mut self, node: &Node, context: &mut FormatContext) -> StandardizeResult<()> {
        self.write_indent(context.indent_level);
        
        // Export modifier
        if let Some(_export) = node.child_by_field_name("export") {
            self.write("export ");
        }

        // Async modifier
        if let Some(_async_mod) = node.child_by_field_name("async") {
            self.write("async ");
        }

        self.write("function ");

        // Function name
        if let Some(name) = node.child_by_field_name("name") {
            let text = self.get_node_text(&name).to_string();
            self.write(&text);
        }

        // Parameters
        if let Some(params) = node.child_by_field_name("parameters") {
            self.format_parameters(&params)?;
        }

        self.write(" ");
        Ok(())
    }

    fn format_parameters(&mut self, node: &Node) -> StandardizeResult<()> {
        self.write("(");
        
        let mut cursor = node.walk();
        let params: Vec<Node> = node.children(&mut cursor)
            .filter(|child| {
                matches!(
                    child.kind(),
                    "identifier" | "assignment_pattern" | "rest_pattern" | "object_pattern" | "array_pattern"
                )
            })
            .collect();

        for (i, param) in params.iter().enumerate() {
            if i > 0 {
                self.write(", ");
            }
            let text = self.get_node_text(param).to_string();
            self.write(&text);
        }
        
        self.write(")");
        Ok(())
    }

    fn format_class_declaration(&mut self, node: &Node, context: &mut FormatContext) -> StandardizeResult<()> {
        self.write_indent(context.indent_level);
        
        // Export modifier
        if let Some(_export) = node.child_by_field_name("export") {
            self.write("export ");
        }

        self.write("class ");

        // Class name
        if let Some(name) = node.child_by_field_name("name") {
            let text = self.get_node_text(&name).to_string();
            self.write(&text);
        }

        // Extends clause
        if let Some(extends) = node.child_by_field_name("extends") {
            self.write(" extends ");
            let text = self.get_node_text(&extends).to_string();
            self.write(&text);
        }

        self.write(" ");
        Ok(())
    }

    fn format_arrow_function(&mut self, node: &Node, _context: &mut FormatContext) -> StandardizeResult<()> {
        // Parameters
        if let Some(params) = node.child_by_field_name("parameters") {
            self.format_parameters(&params)?;
        }

        self.write(" => ");
        
        // Body
        if let Some(body) = node.child_by_field_name("body") {
            let text = self.get_node_text(&body).to_string();
            self.write(&text);
        }

        Ok(())
    }

    fn format_object_expression(&mut self, node: &Node, context: &mut FormatContext) -> StandardizeResult<()> {
        if self.bracket_spacing() {
            self.write("{ ");
        } else {
            self.write("{");
        }
        
        let mut cursor = node.walk();
        let properties: Vec<Node> = node.children(&mut cursor)
            .filter(|child| {
                matches!(
                    child.kind(),
                    "pair" | "method_definition" | "spread_element"
                )
            })
            .collect();

        if properties.len() > 3 {
            // Multi-line format
            self.writeln("");
            context.indent();

            for (i, prop) in properties.iter().enumerate() {
                self.write_indent(context.indent_level);
                let text = self.get_node_text(prop).to_string();
                self.write(&text);
                
                if i < properties.len() - 1 || self.should_add_trailing_comma() {
                    self.write(",");
                }
                self.writeln("");
            }

            context.dedent();
            self.write_indent(context.indent_level);
        } else {
            // Single-line format
            for (i, prop) in properties.iter().enumerate() {
                if i > 0 {
                    self.write(", ");
                }
                let text = self.get_node_text(prop).to_string();
                self.write(&text);
                }
        }
        
        Ok(())
    }

    fn format_object_expression_end(&mut self, _node: &Node, _context: &mut FormatContext) -> StandardizeResult<()> {
        if self.bracket_spacing() {
            self.write(" }");
        } else {
            self.write("}");
        }
        Ok(())
    }

    fn format_array_expression(&mut self, node: &Node, context: &mut FormatContext) -> StandardizeResult<()> {
        self.write("[");
        
        let mut cursor = node.walk();
        let elements: Vec<Node> = node.children(&mut cursor)
            .filter(|child| child.kind() != "," && child.kind() != "[" && child.kind() != "]")
            .collect();

        if elements.len() > 5 {
            // Multi-line format
            self.writeln("");
            context.indent();

            for (i, elem) in elements.iter().enumerate() {
                self.write_indent(context.indent_level);
                let text = self.get_node_text(elem).to_string();
                self.write(&text);
                
                if i < elements.len() - 1 || self.should_add_trailing_comma() {
                    self.write(",");
                }
                self.writeln("");
            }

            context.dedent();
            self.write_indent(context.indent_level);
        } else {
            // Single-line format
            for (i, elem) in elements.iter().enumerate() {
                if i > 0 {
                    self.write(", ");
                }
                let text = self.get_node_text(elem).to_string();
                self.write(&text);
                }
        }
        
        Ok(())
    }

    fn format_array_expression_end(&mut self, _node: &Node, _context: &mut FormatContext) -> StandardizeResult<()> {
        self.write("]");
        Ok(())
    }

    fn format_if_statement(&mut self, node: &Node, context: &mut FormatContext) -> StandardizeResult<()> {
        self.write_indent(context.indent_level);
        self.write("if ");

        // Condition
        if let Some(condition) = node.child_by_field_name("condition") {
            self.write("(");
            self.format_node(&condition)?;
            self.write(")");
        }

        self.write(" ");
        Ok(())
    }

    fn format_for_statement(&mut self, node: &Node, context: &mut FormatContext) -> StandardizeResult<()> {
        self.write_indent(context.indent_level);
        self.write("for ");

        // Condition
        if let Some(condition) = node.child_by_field_name("condition") {
            self.write("(");
            self.format_node(&condition)?;
            self.write(")");
        }

        self.write(" ");
        Ok(())
    }

    fn format_while_statement(&mut self, node: &Node, context: &mut FormatContext) -> StandardizeResult<()> {
        self.write_indent(context.indent_level);
        self.write("while ");

        // Condition
        if let Some(condition) = node.child_by_field_name("condition") {
            self.write("(");
            self.format_node(&condition)?;
            self.write(")");
        }

        self.write(" ");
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

// JavaScript-specific formatting rules

struct ImportStatementRule;

impl FormattingRule for ImportStatementRule {
    fn name(&self) -> &'static str {
        "javascript_import_statement"
    }

    fn matches(&self, node: &Node, _source: &ParsedSource) -> bool {
        node.kind() == "import_statement"
    }

    fn apply(&self, node: &Node, source: &ParsedSource, _options: &FormatOptions) -> StandardizeResult<String> {
        let text = node_utils::node_text(node, source.source_bytes());
        Ok(text.to_string())
    }

    fn priority(&self) -> i32 {
        100
    }
}

struct FunctionDeclarationRule;

impl FormattingRule for FunctionDeclarationRule {
    fn name(&self) -> &'static str {
        "javascript_function_declaration"
    }

    fn matches(&self, node: &Node, _source: &ParsedSource) -> bool {
        node.kind() == "function_declaration"
    }

    fn apply(&self, node: &Node, source: &ParsedSource, _options: &FormatOptions) -> StandardizeResult<String> {
        let text = node_utils::node_text(node, source.source_bytes());
        Ok(text.to_string())
    }

    fn priority(&self) -> i32 {
        90
    }
}

struct ClassDeclarationRule;

impl FormattingRule for ClassDeclarationRule {
    fn name(&self) -> &'static str {
        "javascript_class_declaration"
    }

    fn matches(&self, node: &Node, _source: &ParsedSource) -> bool {
        node.kind() == "class_declaration"
    }

    fn apply(&self, node: &Node, source: &ParsedSource, _options: &FormatOptions) -> StandardizeResult<String> {
        let text = node_utils::node_text(node, source.source_bytes());
        Ok(text.to_string())
    }

    fn priority(&self) -> i32 {
        80
    }
}

struct ArrowFunctionRule;

impl FormattingRule for ArrowFunctionRule {
    fn name(&self) -> &'static str {
        "javascript_arrow_function"
    }

    fn matches(&self, node: &Node, _source: &ParsedSource) -> bool {
        node.kind() == "arrow_function"
    }

    fn apply(&self, node: &Node, source: &ParsedSource, _options: &FormatOptions) -> StandardizeResult<String> {
        let text = node_utils::node_text(node, source.source_bytes());
        Ok(text.to_string())
    }

    fn priority(&self) -> i32 {
        70
    }
}

struct ObjectExpressionRule;

impl FormattingRule for ObjectExpressionRule {
    fn name(&self) -> &'static str {
        "javascript_object_expression"
    }

    fn matches(&self, node: &Node, _source: &ParsedSource) -> bool {
        node.kind() == "object"
    }

    fn apply(&self, node: &Node, source: &ParsedSource, _options: &FormatOptions) -> StandardizeResult<String> {
        let text = node_utils::node_text(node, source.source_bytes());
        Ok(text.to_string())
    }

    fn priority(&self) -> i32 {
        60
    }
}

struct ArrayExpressionRule;

impl FormattingRule for ArrayExpressionRule {
    fn name(&self) -> &'static str {
        "javascript_array_expression"
    }

    fn matches(&self, node: &Node, _source: &ParsedSource) -> bool {
        node.kind() == "array"
    }

    fn apply(&self, node: &Node, source: &ParsedSource, _options: &FormatOptions) -> StandardizeResult<String> {
        let text = node_utils::node_text(node, source.source_bytes());
        Ok(text.to_string())
    }

    fn priority(&self) -> i32 {
        50
    }
}
