//! TypeScript language formatter implementation.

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

/// TypeScript-specific formatter.
pub struct TypeScriptFormatter {
    rule_manager: RuleManager,
}

impl TypeScriptFormatter {
    /// Create a new TypeScript formatter.
    pub fn new() -> Self {
        let mut formatter = Self {
            rule_manager: RuleManager::new(),
        };

        // Register TypeScript-specific formatting rules
        formatter.register_rules();
        formatter
    }

    /// Register all TypeScript formatting rules.
    fn register_rules(&mut self) {
        // Rules will be implemented when AST formatting is complete
    }
    
    /// Simple TypeScript formatter for basic structure preservation
    fn simple_typescript_format(&self, code: &str, options: &FormatOptions) -> StandardizeResult<String> {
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

impl Formatter for TypeScriptFormatter {
    fn format(&self, source: &ParsedSource, options: &FormatOptions) -> StandardizeResult<String> {
        // Simple fallback formatter until full AST implementation is complete
        let formatted = self.simple_typescript_format(source.source_str(), options)?;
        Ok(formatted)
    }

    fn language_id(&self) -> LanguageId {
        LanguageId::TypeScript
    }

    fn supports_partial_formatting(&self) -> bool {
        true
    }
}

impl LanguageFormatter for TypeScriptFormatter {
    fn get_rules(&self) -> Vec<Arc<dyn FormattingRule>> {
        vec![]
    }
}

/// AST visitor for TypeScript formatting.
struct TypeScriptAstFormatter {
    base: BaseFormatter,
    source: Option<ParsedSource>,
    in_interface: bool,
    in_type_alias: bool,
}

impl TypeScriptAstFormatter {
    fn new(options: FormatOptions) -> Self {
        Self {
            base: BaseFormatter::new(options),
            source: None,
            in_interface: false,
            in_type_alias: false,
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

    #[allow(dead_code)]
    fn should_add_trailing_comma(&self) -> bool {
        self.base.options()
            .get_language_option::<String>("trailing_commas")
            .map(|s| s == "es5" || s == "all")
            .unwrap_or(true)
    }
}

impl AstVisitor for TypeScriptAstFormatter {
    fn visit_node_pre(&mut self, node: &Node, context: &mut FormatContext) -> StandardizeResult<()> {
        match node.kind() {
            "program" => Ok(()),
            
            "import_statement" => {
                self.format_import_statement(node, context)
            }
            
            "interface_declaration" => {
                self.in_interface = true;
                self.format_interface_declaration(node, context)
            }
            
            "type_alias_declaration" => {
                self.in_type_alias = true;
                self.format_type_alias_declaration(node, context)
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
            
            "object_type" => {
                self.format_object_type(node, context)
            }
            
            "statement_block" => {
                self.format_block_start(node, context)
            }
            
            _ => Ok(()),
        }
    }

    fn visit_node_post(&mut self, node: &Node, context: &mut FormatContext) -> StandardizeResult<()> {
        match node.kind() {
            "interface_declaration" => {
                self.in_interface = false;
                Ok(())
            }
            
            "type_alias_declaration" => {
                self.in_type_alias = false;
                Ok(())
            }
            
            "statement_block" => {
                self.format_block_end(node, context)
            }
            
            _ => Ok(()),
        }
    }
}

impl TypeScriptAstFormatter {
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

    fn format_interface_declaration(&mut self, node: &Node, context: &mut FormatContext) -> StandardizeResult<()> {
        self.write_indent(context.indent_level);
        
        // Export modifier
        if let Some(_export) = node.child_by_field_name("export") {
            self.write("export ");
        }

        self.write("interface ");

        // Interface name
        if let Some(name) = node.child_by_field_name("name") {
            let text = self.get_node_text(&name).to_string();
            self.write(&text);
        }

        // Type parameters
        if let Some(type_params) = node.child_by_field_name("type_parameters") {
            let text = self.get_node_text(&type_params).to_string();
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

    fn format_type_alias_declaration(&mut self, node: &Node, context: &mut FormatContext) -> StandardizeResult<()> {
        self.write_indent(context.indent_level);
        
        // Export modifier
        if let Some(_export) = node.child_by_field_name("export") {
            self.write("export ");
        }

        self.write("type ");

        // Type alias name
        if let Some(name) = node.child_by_field_name("name") {
            let text = self.get_node_text(&name).to_string();
            self.write(&text);
        }

        // Type parameters
        if let Some(type_params) = node.child_by_field_name("type_parameters") {
            let text = self.get_node_text(&type_params).to_string();
            self.write(&text);
        }

        self.write(" = ");

        // Type value
        if let Some(value) = node.child_by_field_name("value") {
            let text = self.get_node_text(&value).to_string();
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

        // Type parameters
        if let Some(type_params) = node.child_by_field_name("type_parameters") {
            let text = self.get_node_text(&type_params).to_string();
            self.write(&text);
        }

        // Parameters
        if let Some(params) = node.child_by_field_name("parameters") {
            self.format_parameters(&params)?;
        }

        // Return type
        if let Some(return_type) = node.child_by_field_name("return_type") {
            self.write(": ");
            let text = self.get_node_text(&return_type).to_string();
            self.write(&text);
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
                    "required_parameter" | "optional_parameter" | "rest_parameter"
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

        // Abstract modifier
        if let Some(_abstract_mod) = node.child_by_field_name("abstract") {
            self.write("abstract ");
        }

        self.write("class ");

        // Class name
        if let Some(name) = node.child_by_field_name("name") {
            let text = self.get_node_text(&name).to_string();
            self.write(&text);
        }

        // Type parameters
        if let Some(type_params) = node.child_by_field_name("type_parameters") {
            let text = self.get_node_text(&type_params).to_string();
            self.write(&text);
        }

        // Extends clause
        if let Some(extends) = node.child_by_field_name("extends") {
            self.write(" extends ");
            let text = self.get_node_text(&extends).to_string();
            self.write(&text);
        }

        // Implements clause
        if let Some(implements) = node.child_by_field_name("implements") {
            self.write(" implements ");
            let text = self.get_node_text(&implements).to_string();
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

        // Return type
        if let Some(return_type) = node.child_by_field_name("return_type") {
            self.write(": ");
            let text = self.get_node_text(&return_type).to_string();
            self.write(&text);
        }

        self.write(" => ");
        
        // Body
        if let Some(body) = node.child_by_field_name("body") {
            let text = self.get_node_text(&body).to_string();
            self.write(&text);
        }

        Ok(())
    }

    fn format_object_type(&mut self, node: &Node, context: &mut FormatContext) -> StandardizeResult<()> {
        self.write("{");
        
        let mut cursor = node.walk();
        let members: Vec<Node> = node.children(&mut cursor)
            .filter(|child| {
                matches!(
                    child.kind(),
                    "property_signature" | "method_signature" | "index_signature"
                )
            })
            .collect();

        if !members.is_empty() {
            self.writeln("");
            context.indent();

            for (i, member) in members.iter().enumerate() {
                if i > 0 {
                    self.writeln("");
                }
                self.write_indent(context.indent_level);
                let text = self.get_node_text(member).to_string();
                self.write(&text);
                
                if self.should_add_semicolon() {
                    self.write(";");
                }
                self.writeln("");
            }

            context.dedent();
            self.write_indent(context.indent_level);
        }
        
        self.write("}");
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

// TypeScript-specific formatting rules

struct ImportStatementRule;

impl FormattingRule for ImportStatementRule {
    fn name(&self) -> &'static str {
        "typescript_import_statement"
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

struct InterfaceDeclarationRule;

impl FormattingRule for InterfaceDeclarationRule {
    fn name(&self) -> &'static str {
        "typescript_interface_declaration"
    }

    fn matches(&self, node: &Node, _source: &ParsedSource) -> bool {
        node.kind() == "interface_declaration"
    }

    fn apply(&self, node: &Node, source: &ParsedSource, _options: &FormatOptions) -> StandardizeResult<String> {
        let text = node_utils::node_text(node, source.source_bytes());
        Ok(text.to_string())
    }

    fn priority(&self) -> i32 {
        90
    }
}

struct TypeAliasRule;

impl FormattingRule for TypeAliasRule {
    fn name(&self) -> &'static str {
        "typescript_type_alias"
    }

    fn matches(&self, node: &Node, _source: &ParsedSource) -> bool {
        node.kind() == "type_alias_declaration"
    }

    fn apply(&self, node: &Node, source: &ParsedSource, _options: &FormatOptions) -> StandardizeResult<String> {
        let text = node_utils::node_text(node, source.source_bytes());
        Ok(text.to_string())
    }

    fn priority(&self) -> i32 {
        80
    }
}

struct FunctionDeclarationRule;

impl FormattingRule for FunctionDeclarationRule {
    fn name(&self) -> &'static str {
        "typescript_function_declaration"
    }

    fn matches(&self, node: &Node, _source: &ParsedSource) -> bool {
        node.kind() == "function_declaration"
    }

    fn apply(&self, node: &Node, source: &ParsedSource, _options: &FormatOptions) -> StandardizeResult<String> {
        let text = node_utils::node_text(node, source.source_bytes());
        Ok(text.to_string())
    }

    fn priority(&self) -> i32 {
        70
    }
}

struct ClassDeclarationRule;

impl FormattingRule for ClassDeclarationRule {
    fn name(&self) -> &'static str {
        "typescript_class_declaration"
    }

    fn matches(&self, node: &Node, _source: &ParsedSource) -> bool {
        node.kind() == "class_declaration"
    }

    fn apply(&self, node: &Node, source: &ParsedSource, _options: &FormatOptions) -> StandardizeResult<String> {
        let text = node_utils::node_text(node, source.source_bytes());
        Ok(text.to_string())
    }

    fn priority(&self) -> i32 {
        60
    }
}

struct ArrowFunctionRule;

impl FormattingRule for ArrowFunctionRule {
    fn name(&self) -> &'static str {
        "typescript_arrow_function"
    }

    fn matches(&self, node: &Node, _source: &ParsedSource) -> bool {
        node.kind() == "arrow_function"
    }

    fn apply(&self, node: &Node, source: &ParsedSource, _options: &FormatOptions) -> StandardizeResult<String> {
        let text = node_utils::node_text(node, source.source_bytes());
        Ok(text.to_string())
    }

    fn priority(&self) -> i32 {
        50
    }
}

struct ObjectTypeRule;

impl FormattingRule for ObjectTypeRule {
    fn name(&self) -> &'static str {
        "typescript_object_type"
    }

    fn matches(&self, node: &Node, _source: &ParsedSource) -> bool {
        node.kind() == "object_type"
    }

    fn apply(&self, node: &Node, source: &ParsedSource, _options: &FormatOptions) -> StandardizeResult<String> {
        let text = node_utils::node_text(node, source.source_bytes());
        Ok(text.to_string())
    }

    fn priority(&self) -> i32 {
        40
    }
}
