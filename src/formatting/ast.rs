//! AST traversal and transformation utilities.

use super::{FormatContext, FormatOptions};
use crate::{
    error::StandardizeResult,
    parser::{node_utils, ParsedSource},
};
use tree_sitter::Node;

/// AST visitor pattern for formatting operations.
pub trait AstVisitor {
    /// Visit a node before processing its children.
    fn visit_node_pre(&mut self, node: &Node, context: &mut FormatContext) -> StandardizeResult<()>;
    
    /// Visit a node after processing its children.
    fn visit_node_post(&mut self, node: &Node, context: &mut FormatContext) -> StandardizeResult<()>;
    
    /// Check if a node should be visited.
    fn should_visit(&self, _node: &Node) -> bool {
        true
    }
}

/// AST traverser that walks the syntax tree and applies visitors.
pub struct AstTraverser<'a> {
    source: &'a ParsedSource,
    context: FormatContext,
}

impl<'a> AstTraverser<'a> {
    /// Create a new AST traverser.
    pub fn new(source: &'a ParsedSource) -> Self {
        Self {
            source,
            context: FormatContext::new(),
        }
    }

    /// Traverse the AST with the given visitor.
    pub fn traverse<V: AstVisitor>(&mut self, visitor: &mut V) -> StandardizeResult<()> {
        self.traverse_node(self.source.root_node(), visitor)
    }

    /// Traverse a specific node and its children.
    fn traverse_node<V: AstVisitor>(&mut self, node: Node, visitor: &mut V) -> StandardizeResult<()> {
        if !visitor.should_visit(&node) {
            return Ok(());
        }

        // Enter node context
        self.context.enter_node(node.kind());

        // Pre-visit
        visitor.visit_node_pre(&node, &mut self.context)?;

        // Visit children
        let mut cursor = node.walk();
        for child in node.children(&mut cursor) {
            self.traverse_node(child, visitor)?;
        }

        // Post-visit
        visitor.visit_node_post(&node, &mut self.context)?;

        // Exit node context
        self.context.exit_node();

        Ok(())
    }

    /// Get the current format context.
    pub fn context(&self) -> &FormatContext {
        &self.context
    }

    /// Get a mutable reference to the format context.
    pub fn context_mut(&mut self) -> &mut FormatContext {
        &mut self.context
    }
}

/// Base formatter that provides common AST traversal functionality.
pub struct BaseFormatter {
    output: String,
    options: FormatOptions,
}

impl BaseFormatter {
    /// Create a new base formatter.
    pub fn new(options: FormatOptions) -> Self {
        Self {
            output: String::new(),
            options,
        }
    }

    /// Get the current output.
    pub fn output(&self) -> &str {
        &self.output
    }

    /// Take the output, leaving an empty string.
    pub fn take_output(self) -> String {
        self.output
    }

    /// Append text to the output.
    pub fn write(&mut self, text: &str) {
        self.output.push_str(text);
    }

    /// Write a newline.
    pub fn writeln(&mut self, text: &str) {
        self.output.push_str(text);
        self.output.push('\n');
    }

    /// Write indentation for the current level.
    pub fn write_indent(&mut self, level: usize) {
        self.write(&self.options.indent_for_level(level));
    }

    /// Write a space if the last character isn't whitespace.
    pub fn write_space_if_needed(&mut self) {
        if !self.output.ends_with(char::is_whitespace) && !self.output.is_empty() {
            self.output.push(' ');
        }
    }

    /// Get the format options.
    pub fn options(&self) -> &FormatOptions {
        &self.options
    }
}

impl AstVisitor for BaseFormatter {
    fn visit_node_pre(&mut self, _node: &Node, _context: &mut FormatContext) -> StandardizeResult<()> {
        // Default implementation - can be overridden by specific formatters
        Ok(())
    }

    fn visit_node_post(&mut self, _node: &Node, _context: &mut FormatContext) -> StandardizeResult<()> {
        // Default implementation - can be overridden by specific formatters
        Ok(())
    }
}

/// Utility functions for AST operations.
pub mod ast_utils {
    use super::*;

    /// Extract text content from a node.
    pub fn node_text<'a>(node: &Node<'a>, source: &'a ParsedSource) -> &'a str {
        node_utils::node_text(node, source.source_bytes())
    }

    /// Check if a node needs parentheses based on context.
    pub fn needs_parentheses(node: &Node, parent: Option<Node>) -> bool {
        // This is a simplified check - language-specific formatters should override
        matches!(node.kind(), "binary_expression" | "call_expression")
            && parent.map_or(false, |p| p.kind() == "binary_expression")
    }

    /// Get the precedence of an operator for proper parenthesization.
    pub fn operator_precedence(operator: &str) -> i32 {
        match operator {
            "=" | "+=" | "-=" | "*=" | "/=" | "%=" => 1,
            "||" => 2,
            "&&" => 3,
            "|" => 4,
            "^" => 5,
            "&" => 6,
            "==" | "!=" | "<" | ">" | "<=" | ">=" => 7,
            "<<" | ">>" => 8,
            "+" | "-" => 9,
            "*" | "/" | "%" => 10,
            "!" | "~" => 11,
            _ => 0, // Unknown operators have lowest precedence
        }
    }

    /// Check if a node represents a statement vs an expression.
    pub fn is_statement(node: &Node) -> bool {
        matches!(
            node.kind(),
            "expression_statement" 
            | "let_declaration" 
            | "const_declaration"
            | "var_declaration"
            | "function_declaration"
            | "class_declaration"
            | "if_statement"
            | "while_statement"
            | "for_statement"
            | "return_statement"
            | "break_statement"
            | "continue_statement"
        )
    }

    /// Find the next sibling node of a given type.
    pub fn find_next_sibling_by_type<'a>(node: Node<'a>, node_type: &str) -> Option<Node<'a>> {
        let mut current = node;
        while let Some(next_sibling) = current.next_sibling() {
            if next_sibling.kind() == node_type {
                return Some(next_sibling);
            }
            current = next_sibling;
        }
        None
    }

    /// Find the previous sibling node of a given type.
    pub fn find_prev_sibling_by_type<'a>(node: Node<'a>, node_type: &str) -> Option<Node<'a>> {
        let mut current = node;
        while let Some(prev_sibling) = current.prev_sibling() {
            if prev_sibling.kind() == node_type {
                return Some(prev_sibling);
            }
            current = prev_sibling;
        }
        None
    }

    /// Check if a node is the first child of its parent.
    pub fn is_first_child(node: &Node) -> bool {
        node.prev_sibling().is_none()
    }

    /// Check if a node is the last child of its parent.
    pub fn is_last_child(node: &Node) -> bool {
        node.next_sibling().is_none()
    }

    /// Get the common ancestor of two nodes.
    pub fn common_ancestor<'a>(node1: Node<'a>, node2: Node<'a>) -> Option<Node<'a>> {
        let mut ancestors1 = Vec::new();
        let mut current = Some(node1);
        
        while let Some(node) = current {
            ancestors1.push(node);
            current = node.parent();
        }

        let mut current = Some(node2);
        while let Some(node) = current {
            if ancestors1.contains(&node) {
                return Some(node);
            }
            current = node.parent();
        }

        None
    }
}
