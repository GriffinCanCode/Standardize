//! Python language formatter implementation.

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

/// Python-specific formatter.
pub struct PythonFormatter {
    rule_manager: RuleManager,
}

impl PythonFormatter {
    /// Create a new Python formatter.
    pub fn new() -> Self {
        let mut formatter = Self {
            rule_manager: RuleManager::new(),
        };

        // Register Python-specific formatting rules
        formatter.register_rules();
        formatter
    }

    /// Register all Python formatting rules.
    fn register_rules(&mut self) {
        // Rules will be implemented when AST formatting is complete
        // self.rule_manager.add_rule(ImportStatementRule);
        // self.rule_manager.add_rule(FunctionDefinitionRule);
        // self.rule_manager.add_rule(ClassDefinitionRule);
        // self.rule_manager.add_rule(StringLiteralRule);
        // self.rule_manager.add_rule(ListComprehensionRule);
    }
    
    /// Simple Python formatter for basic structure preservation
    fn simple_python_format(&self, code: &str, options: &FormatOptions) -> StandardizeResult<String> {
        let mut result = String::new();
        let mut indent_level = 0;
        let indent_str = match options.indent.style {
            crate::formatting::IndentStyle::Spaces => " ".repeat(options.indent.size),
            crate::formatting::IndentStyle::Tabs => "\t".to_string(),
        };
        
        let lines: Vec<&str> = code.lines().collect();
        for (i, line) in lines.iter().enumerate() {
            let trimmed = line.trim();
            if trimmed.is_empty() {
                result.push('\n');
                continue;
            }
            
            // Calculate current line's indent level based on the original indentation
            let original_indent = line.len() - line.trim_start().len();
            
            // For top-level statements, reset to 0
            if original_indent == 0 {
                indent_level = 0;
            }
            
            // Check if this is a dedent line (less indented than previous non-empty line)
            if i > 0 {
                let prev_line = lines[..i].iter().rev().find(|l| !l.trim().is_empty());
                if let Some(prev) = prev_line {
                    let prev_indent = prev.len() - prev.trim_start().len();
                    if original_indent < prev_indent {
                        // This is a dedent
                        indent_level = std::cmp::max(0, (original_indent / 4).try_into().unwrap_or(0));
                    }
                }
            }
            
            // Add indentation
            result.push_str(&indent_str.repeat(indent_level));
            result.push_str(trimmed);
            result.push('\n');
            
            // Increase indent after colon for next line
            if trimmed.ends_with(':') {
                indent_level += 1;
            }
        }
        
        Ok(result.trim_end().to_string())
    }
}

impl Formatter for PythonFormatter {
    fn format(&self, source: &ParsedSource, options: &FormatOptions) -> StandardizeResult<String> {
        // Simple fallback formatter until full AST implementation is complete
        let formatted = self.simple_python_format(source.source_str(), options)?;
        Ok(formatted)
    }

    fn language_id(&self) -> LanguageId {
        LanguageId::Python
    }

    fn supports_partial_formatting(&self) -> bool {
        true
    }
}

impl LanguageFormatter for PythonFormatter {
    fn get_rules(&self) -> Vec<Arc<dyn FormattingRule>> {
        // Return a copy of rules for inspection
        vec![]
    }
}

/// AST visitor for Python formatting.
struct PythonAstFormatter {
    base: BaseFormatter,
    source: Option<ParsedSource>,
    in_function_def: bool,
    in_class_def: bool,
}

impl PythonAstFormatter {
    fn new(options: FormatOptions) -> Self {
        Self {
            base: BaseFormatter::new(options),
            source: None,
            in_function_def: false,
            in_class_def: false,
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
}

impl AstVisitor for PythonAstFormatter {
    fn visit_node_pre(&mut self, node: &Node, context: &mut FormatContext) -> StandardizeResult<()> {
        match node.kind() {
            "module" => {
                // Start of file
                Ok(())
            }
            
            "import_statement" | "import_from_statement" => {
                self.format_import_statement(node, context)
            }
            
            "function_definition" => {
                self.in_function_def = true;
                self.format_function_definition(node, context)
            }
            
            "class_definition" => {
                self.in_class_def = true;
                self.format_class_definition(node, context)
            }
            
            "string" => {
                self.format_string_literal(node, context)
            }
            
            "list_comprehension" => {
                self.format_list_comprehension(node, context)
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
            
            "block" => {
                self.format_block_start(node, context)
            }
            
            _ => Ok(()),
        }
    }

    fn visit_node_post(&mut self, node: &Node, context: &mut FormatContext) -> StandardizeResult<()> {
        match node.kind() {
            "function_definition" => {
                self.in_function_def = false;
                Ok(())
            }
            
            "class_definition" => {
                self.in_class_def = false;
                Ok(())
            }
            
            "block" => {
                self.format_block_end(node, context)
            }
            
            _ => Ok(()),
        }
    }
}

impl PythonAstFormatter {
    fn format_import_statement(&mut self, node: &Node, context: &mut FormatContext) -> StandardizeResult<()> {
        self.write_indent(context.indent_level);
        
        match node.kind() {
            "import_statement" => {
                self.write("import ");
                
                // Handle dotted names
                let mut cursor = node.walk();
                let imports: Vec<Node> = node.children(&mut cursor)
                    .filter(|child| child.kind() == "dotted_name" || child.kind() == "identifier")
                    .collect();

                for (i, import) in imports.iter().enumerate() {
                    if i > 0 {
                        self.write(", ");
                    }
                    let text = self.get_node_text(import).to_string();
                    self.write(&text);
                }
            }
            
            "import_from_statement" => {
                self.write("from ");
                
                // Module name
                if let Some(module) = node.child_by_field_name("module_name") {
            let text = self.get_node_text(&module).to_string();
            self.write(&text);
                }
                
                self.write(" import ");
                
                // Import list
                let mut cursor = node.walk();
                let imports: Vec<Node> = node.children(&mut cursor)
                    .filter(|child| matches!(child.kind(), "identifier" | "dotted_name"))
                    .collect();

                for (i, import) in imports.iter().enumerate() {
                    if i > 0 {
                        self.write(", ");
                    }
                    let text = self.get_node_text(import).to_string();
                    self.write(&text);
                }
            }
            
            _ => {}
        }
        
        self.writeln("");
        Ok(())
    }

    fn format_function_definition(&mut self, node: &Node, context: &mut FormatContext) -> StandardizeResult<()> {
        self.write_indent(context.indent_level);
        
        // Decorators
        let mut cursor = node.walk();
        for child in node.children(&mut cursor) {
            if child.kind() == "decorator" {
                let text = self.get_node_text(&child).to_string();
                self.write(&text);
                self.writeln("");
                self.write_indent(context.indent_level);
            }
        }
        
        self.write("def ");
        
        // Function name
        if let Some(name) = node.child_by_field_name("name") {
            let text = self.get_node_text(&name).to_string();
            self.write(&text);
        }
        
        // Parameters
        if let Some(params) = node.child_by_field_name("parameters") {
            self.format_parameters(&params)?;
        }
        
        // Return annotation
        if let Some(return_type) = node.child_by_field_name("return_type") {
            self.write(" -> ");
            let text = self.get_node_text(&return_type).to_string();
            self.write(&text);
        }
        
        self.writeln(":");
        
        Ok(())
    }

    fn format_parameters(&mut self, node: &Node) -> StandardizeResult<()> {
        self.write("(");
        
        let mut cursor = node.walk();
        let params: Vec<Node> = node.children(&mut cursor)
            .filter(|child| {
                matches!(
                    child.kind(),
                    "identifier" | "default_parameter" | "typed_parameter" | "typed_default_parameter"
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

    fn format_class_definition(&mut self, node: &Node, context: &mut FormatContext) -> StandardizeResult<()> {
        self.write_indent(context.indent_level);
        
        // Decorators
        let mut cursor = node.walk();
        for child in node.children(&mut cursor) {
            if child.kind() == "decorator" {
                let text = self.get_node_text(&child).to_string();
                self.write(&text);
                self.writeln("");
                self.write_indent(context.indent_level);
            }
        }
        
        self.write("class ");
        
        // Class name
        if let Some(name) = node.child_by_field_name("name") {
            let text = self.get_node_text(&name).to_string();
            self.write(&text);
        }
        
        // Superclasses
        if let Some(superclasses) = node.child_by_field_name("superclasses") {
            self.write("(");
            let text = self.get_node_text(&superclasses).to_string();
            self.write(&text);
            self.write(")");
        }
        
        self.writeln(":");
        
        Ok(())
    }

    fn format_string_literal(&mut self, node: &Node, _context: &mut FormatContext) -> StandardizeResult<()> {
        let text = self.get_node_text(node).to_string();
        
        // Check if we should normalize quotes based on options
        if let Some(quote_style) = self.base.options().get_language_option::<String>("quote_style") {
            let normalized = self.normalize_string_quotes(&text, &quote_style);
            self.write(&normalized);
        } else {
            self.write(&text);
        }
        
        Ok(())
    }

    fn normalize_string_quotes(&self, text: &str, preferred_quote: &str) -> String {
        // Simplified quote normalization
        if text.starts_with('"') && preferred_quote == "single" {
            format!("'{}'", &text[1..text.len()-1])
        } else if text.starts_with('\'') && preferred_quote == "double" {
            format!("\"{}\"", &text[1..text.len()-1])
        } else {
            text.to_string()
        }
    }

    fn format_list_comprehension(&mut self, node: &Node, _context: &mut FormatContext) -> StandardizeResult<()> {
        self.write("[");
        let text = self.get_node_text(node).to_string();
        self.write(&text);
        self.write("]");
        Ok(())
    }

    fn format_if_statement(&mut self, node: &Node, context: &mut FormatContext) -> StandardizeResult<()> {
        self.write_indent(context.indent_level);
        self.write("if ");
        
        if let Some(condition) = node.child_by_field_name("condition") {
            let text = self.get_node_text(&condition).to_string();
            self.write(&text);
        }
        
        self.writeln(":");
        Ok(())
    }

    fn format_for_statement(&mut self, node: &Node, context: &mut FormatContext) -> StandardizeResult<()> {
        self.write_indent(context.indent_level);
        self.write("for ");
        
        if let Some(left) = node.child_by_field_name("left") {
            let text = self.get_node_text(&left).to_string();
            self.write(&text);
        }
        
        self.write(" in ");
        
        if let Some(right) = node.child_by_field_name("right") {
            let text = self.get_node_text(&right).to_string();
            self.write(&text);
        }
        
        self.writeln(":");
        Ok(())
    }

    fn format_while_statement(&mut self, node: &Node, context: &mut FormatContext) -> StandardizeResult<()> {
        self.write_indent(context.indent_level);
        self.write("while ");
        
        if let Some(condition) = node.child_by_field_name("condition") {
            let text = self.get_node_text(&condition).to_string();
            self.write(&text);
        }
        
        self.writeln(":");
        Ok(())
    }

    fn format_block_start(&mut self, _node: &Node, context: &mut FormatContext) -> StandardizeResult<()> {
        context.indent();
        Ok(())
    }

    fn format_block_end(&mut self, _node: &Node, context: &mut FormatContext) -> StandardizeResult<()> {
        context.dedent();
        Ok(())
    }
}

// Python-specific formatting rules

struct ImportStatementRule;

impl FormattingRule for ImportStatementRule {
    fn name(&self) -> &'static str {
        "python_import_statement"
    }

    fn matches(&self, node: &Node, _source: &ParsedSource) -> bool {
        matches!(node.kind(), "import_statement" | "import_from_statement")
    }

    fn apply(&self, node: &Node, source: &ParsedSource, _options: &FormatOptions) -> StandardizeResult<String> {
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
        "python_function_definition"
    }

    fn matches(&self, node: &Node, _source: &ParsedSource) -> bool {
        node.kind() == "function_definition"
    }

    fn apply(&self, node: &Node, source: &ParsedSource, _options: &FormatOptions) -> StandardizeResult<String> {
        let text = node_utils::node_text(node, source.source_bytes());
        Ok(text.to_string()) // Simplified for now
    }

    fn priority(&self) -> i32 {
        90
    }
}

struct ClassDefinitionRule;

impl FormattingRule for ClassDefinitionRule {
    fn name(&self) -> &'static str {
        "python_class_definition"
    }

    fn matches(&self, node: &Node, _source: &ParsedSource) -> bool {
        node.kind() == "class_definition"
    }

    fn apply(&self, node: &Node, source: &ParsedSource, _options: &FormatOptions) -> StandardizeResult<String> {
        let text = node_utils::node_text(node, source.source_bytes());
        Ok(text.to_string()) // Simplified for now
    }

    fn priority(&self) -> i32 {
        80
    }
}

struct StringLiteralRule;

impl FormattingRule for StringLiteralRule {
    fn name(&self) -> &'static str {
        "python_string_literal"
    }

    fn matches(&self, node: &Node, _source: &ParsedSource) -> bool {
        node.kind() == "string"
    }

    fn apply(&self, node: &Node, source: &ParsedSource, _options: &FormatOptions) -> StandardizeResult<String> {
        let text = node_utils::node_text(node, source.source_bytes());
        Ok(text.to_string()) // Simplified for now
    }

    fn priority(&self) -> i32 {
        70
    }
}

struct ListComprehensionRule;

impl FormattingRule for ListComprehensionRule {
    fn name(&self) -> &'static str {
        "python_list_comprehension"
    }

    fn matches(&self, node: &Node, _source: &ParsedSource) -> bool {
        node.kind() == "list_comprehension"
    }

    fn apply(&self, node: &Node, source: &ParsedSource, _options: &FormatOptions) -> StandardizeResult<String> {
        let text = node_utils::node_text(node, source.source_bytes());
        Ok(text.to_string()) // Simplified for now
    }

    fn priority(&self) -> i32 {
        60
    }
}
