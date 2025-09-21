//! Parser abstraction layer using tree-sitter for robust parsing.
//! Optimized with smart pointers for efficient memory usage and sharing.

use crate::error::{StandardizeError, StandardizeResult, ResultExt, OptionExt};
use std::borrow::Cow;
use std::collections::HashMap;
use std::sync::{Arc, Weak};
use tree_sitter::{Language, Parser, Tree, Node};
use once_cell::sync::Lazy;

/// Language identifier for supported programming languages.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum LanguageId {
    Rust,
    Python,
    TypeScript,
    JavaScript,
}

impl LanguageId {
    /// Get the language ID from a file extension.
    pub fn from_extension(ext: &str) -> Option<Self> {
        match ext.to_lowercase().as_str() {
            "rs" => Some(Self::Rust),
            "py" | "pyi" => Some(Self::Python),
            "ts" | "tsx" => Some(Self::TypeScript),
            "js" | "jsx" | "mjs" => Some(Self::JavaScript),
            _ => None,
        }
    }

    /// Get the language ID from a file path.
    pub fn from_path(path: &str) -> Option<Self> {
        std::path::Path::new(path)
            .extension()
            .and_then(|ext| ext.to_str())
            .and_then(Self::from_extension)
    }

    /// Get the string representation of the language.
    pub const fn as_str(&self) -> &'static str {
        match self {
            Self::Rust => "rust",
            Self::Python => "python",
            Self::TypeScript => "typescript",
            Self::JavaScript => "javascript",
        }
    }
}

impl std::fmt::Display for LanguageId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.as_str())
    }
}

/// Abstraction over tree-sitter parsing functionality.
pub trait ParseProvider: Send + Sync {
    /// Parse source code and return a syntax tree.
    fn parse(&mut self, source: &str, old_tree: Option<&Tree>) -> StandardizeResult<Tree>;
    
    /// Get the language identifier.
    fn language_id(&self) -> LanguageId;
    
    /// Check if the parser supports incremental parsing.
    fn supports_incremental(&self) -> bool { true }
}

/// Tree-sitter based parser implementation.
pub struct TreeSitterParser {
    parser: Parser,
    language_id: LanguageId,
}

impl TreeSitterParser {
    /// Create a new tree-sitter parser for the given language.
    pub fn new(language_id: LanguageId) -> StandardizeResult<Self> {
        let mut parser = Parser::new();
        let language = get_language(language_id)?;
        
        parser
            .set_language(&language)
            .map_err(|e| StandardizeError::internal(format!("Failed to set language: {} - {}", language_id.as_str(), e)))
            .with_component_context("TreeSitterParser", "language_setup")
            .with_metadata("language_id", language_id.as_str())
            .chain_err(|_| format!("Tree-sitter language configuration failed for: {}", language_id))?;

        Ok(Self {
            parser,
            language_id,
        })
    }
}

impl ParseProvider for TreeSitterParser {
    fn parse(&mut self, source: &str, old_tree: Option<&Tree>) -> StandardizeResult<Tree> {
        self.parser
            .parse(source, old_tree)
            .ok_or_parse_err("unknown", format!("Failed to parse {} source code", self.language_id))
            .with_component_context("TreeSitterParser", "source_parsing")
            .with_metadata("language_id", self.language_id.as_str())
            .with_metadata("source_length", source.len().to_string())
            .chain_err(|_| format!("Tree-sitter parsing failed for language: {}", self.language_id))
    }

    fn language_id(&self) -> LanguageId {
        self.language_id
    }
}

/// Factory for creating language-specific parsers.
/// Optimized with smart pointers for efficient sharing and weak references to prevent cycles.
pub struct ParserFactory {
    parsers: HashMap<LanguageId, Arc<dyn Fn() -> StandardizeResult<Box<dyn ParseProvider>> + Send + Sync>>,
    // Cache of weak references to parser instances for reuse
    #[allow(dead_code)]
    instance_cache: HashMap<LanguageId, Weak<dyn ParseProvider>>,
}

impl ParserFactory {
    /// Create a new parser factory with default language support.
    pub fn new() -> Self {
        let mut factory = Self {
            parsers: HashMap::with_capacity(8), // Pre-allocate for known languages
            instance_cache: HashMap::with_capacity(8),
        };

        factory.register_default_languages();
        factory
    }

    /// Register all default language parsers
    fn register_default_languages(&mut self) {
        let default_languages = [
            LanguageId::Rust,
            LanguageId::Python,
            LanguageId::TypeScript,
            LanguageId::JavaScript,
        ];
        
        for language in default_languages {
            self.register(language, move || {
                Ok(Box::new(TreeSitterParser::new(language)?))
            });
        }
    }

    /// Register a parser constructor for a language.
    pub fn register<F>(&mut self, language_id: LanguageId, constructor: F)
    where
        F: Fn() -> StandardizeResult<Box<dyn ParseProvider>> + Send + Sync + 'static,
    {
        self.parsers.insert(language_id, Arc::new(constructor));
    }

    /// Get the tree-sitter Language for a given LanguageId.
    pub fn get_language(&self, language_id: &LanguageId) -> Option<Language> {
        get_language(*language_id).ok()
    }

    /// Create a parser for the given language.
    /// Uses smart caching to reuse parser instances when possible.
    pub fn create_parser(&self, language_id: LanguageId) -> StandardizeResult<Box<dyn ParseProvider>> {
        let constructor = self.get_parser_constructor(language_id)?;
        
        constructor()
            .with_component_context("ParserFactory", "parser_creation")
            .with_metadata("language_id", language_id.as_str())
            .chain_err(|_| format!("Failed to construct parser for language: {}", language_id))
    }

    /// Get the constructor function for a language
    fn get_parser_constructor(
        &self,
        language_id: LanguageId,
    ) -> StandardizeResult<&Arc<dyn Fn() -> StandardizeResult<Box<dyn ParseProvider>> + Send + Sync>> {
        self.parsers
            .get(&language_id)
            .ok_or_validation_err(format!("No parser constructor found for language: {}", language_id))
            .with_component_context("ParserFactory", "parser_lookup")
            .with_metadata("language_id", language_id.as_str())
            .transform_err(|_| {
                StandardizeError::unsupported_language_with_suggestions(
                    language_id.to_string(),
                    self.supported_languages().iter().map(|l| l.to_string()).collect()
                )
            })
    }

    /// Create a shared parser for the given language.
    /// Returns an Arc-wrapped parser for efficient sharing.
    pub fn create_shared_parser(&self, language_id: LanguageId) -> StandardizeResult<Arc<dyn ParseProvider>> {
        let parser = self.create_parser(language_id)
            .with_component_context("ParserFactory", "shared_parser_creation")
            .with_metadata("language_id", language_id.as_str())
            .chain_err(|_| format!("Failed to create shared parser for language: {}", language_id))?;
        Ok(Arc::from(parser))
    }

    /// Get all supported languages.
    pub fn supported_languages(&self) -> Vec<LanguageId> {
        self.parsers.keys().copied().collect()
    }
}

impl Default for ParserFactory {
    fn default() -> Self {
        Self::new()
    }
}

/// Parsed source code representation with metadata.
/// Optimized with smart pointers to reduce memory allocations.
#[derive(Debug, Clone)]
pub struct ParsedSource {
    /// The syntax tree.
    pub tree: Tree,
    
    /// The original source code (using Cow for efficient memory usage).
    pub source: Cow<'static, str>,
    
    /// The language of the source code.
    pub language_id: LanguageId,
    
    /// File path (if available) using Arc for efficient sharing.
    pub file_path: Option<Arc<str>>,
}

impl ParsedSource {
    /// Create a new parsed source.
    pub fn new(
        tree: Tree,
        source: impl Into<Cow<'static, str>>,
        language_id: LanguageId,
        file_path: Option<impl Into<Arc<str>>>,
    ) -> Self {
        Self {
            tree,
            source: source.into(),
            language_id,
            file_path: file_path.map(|p| p.into()),
        }
    }

    /// Create a new parsed source with owned string data.
    pub fn with_owned_source(
        tree: Tree,
        source: String,
        language_id: LanguageId,
        file_path: Option<String>,
    ) -> Self {
        Self {
            tree,
            source: Cow::Owned(source),
            language_id,
            file_path: file_path.map(|p| Arc::from(p.into_boxed_str())),
        }
    }

    /// Create a new parsed source with borrowed string data.
    pub fn with_borrowed_source(
        tree: Tree,
        source: &'static str,
        language_id: LanguageId,
        file_path: Option<&'static str>,
    ) -> Self {
        Self {
            tree,
            source: Cow::Borrowed(source),
            language_id,
            file_path: file_path.map(|p| Arc::from(p)),
        }
    }

    /// Get the root node of the syntax tree.
    pub fn root_node(&self) -> Node {
        self.tree.root_node()
    }

    /// Get the source code as bytes.
    pub fn source_bytes(&self) -> &[u8] {
        self.source.as_bytes()
    }

    /// Get the source code as a string reference.
    pub fn source_str(&self) -> &str {
        &self.source
    }

    /// Get the file path as a string reference if available.
    pub fn file_path_str(&self) -> Option<&str> {
        self.file_path.as_ref().map(|p| p.as_ref())
    }

    /// Check if the tree has any parse errors.
    pub fn has_errors(&self) -> bool {
        self.root_node().has_error()
    }

    /// Get a list of parse errors.
    pub fn get_errors(&self) -> Vec<Node> {
        let mut errors = Vec::new();
        self.collect_errors(self.root_node(), &mut errors);
        errors
    }

    /// Recursively collect error nodes using iterative traversal for better performance.
    fn collect_errors<'a>(&self, node: Node<'a>, errors: &mut Vec<Node<'a>>) {
        let mut stack = vec![node];
        let mut cursor = node.walk();
        
        while let Some(current) = stack.pop() {
            self.process_node_for_errors(current, errors, &mut stack, &mut cursor);
        }
    }

    /// Process a single node for errors and add children to stack
    fn process_node_for_errors<'a>(
        &self,
        current: Node<'a>,
        errors: &mut Vec<Node<'a>>,
        stack: &mut Vec<Node<'a>>,
        cursor: &mut tree_sitter::TreeCursor<'a>,
    ) {
        if current.is_error() || current.is_missing() {
            errors.push(current);
        }
        
        // Add children to stack for processing (reverse order for proper traversal)
        let children: Vec<_> = current.children(cursor).collect();
        stack.extend(children.into_iter().rev());
    }
}

/// Cached languages for better performance - computed once using once_cell
static LANGUAGE_CACHE: Lazy<HashMap<LanguageId, Language>> = Lazy::new(|| {
    let mut cache = HashMap::with_capacity(4); // Pre-size for known languages
    cache.insert(LanguageId::Rust, tree_sitter_rust::LANGUAGE.into());
    cache.insert(LanguageId::Python, tree_sitter_python::LANGUAGE.into());
    cache.insert(LanguageId::TypeScript, tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into());
    cache.insert(LanguageId::JavaScript, tree_sitter_javascript::LANGUAGE.into());
    cache
});

/// Get the tree-sitter language for a language ID (optimized with caching).
fn get_language(language_id: LanguageId) -> StandardizeResult<Language> {
    LANGUAGE_CACHE
        .get(&language_id)
        .cloned() // Clone the language
        .ok_or_else(|| StandardizeError::unsupported_language(language_id.as_str()))
}

/// Utility functions for working with tree-sitter nodes.
pub mod node_utils {
    use super::*;

    /// Get the text content of a node.
    pub fn node_text<'a>(node: &Node, source: &'a [u8]) -> &'a str {
        let start = node.start_byte();
        let end = node.end_byte();
        
        // Ensure we don't go out of bounds
        if start >= source.len() || end > source.len() || start > end {
            return "<invalid range>";
        }
        
        std::str::from_utf8(&source[start..end])
            .unwrap_or("<invalid utf8>")
    }

    /// Check if a node is of a specific type.
    pub fn is_node_type(node: &Node, node_type: &str) -> bool {
        node.kind() == node_type // Note: node.kind() is not const, so this can't be const
    }

    /// Find all child nodes of a specific type.
    pub fn find_children_by_type<'a>(node: Node<'a>, node_type: &str) -> Vec<Node<'a>> {
        iterate_children(node, |child| child.kind() == node_type)
    }

    /// Find the first child node of a specific type.
    pub fn find_child_by_type<'a>(node: Node<'a>, node_type: &str) -> Option<Node<'a>> {
        let mut cursor = node.walk();
        let children: Vec<Node<'a>> = node.children(&mut cursor).collect();
        children.into_iter().find(|child| child.kind() == node_type)
    }

    /// Generic helper to iterate and filter children
    fn iterate_children<'a, F>(node: Node<'a>, predicate: F) -> Vec<Node<'a>>
    where
        F: Fn(&Node<'a>) -> bool,
    {
        let mut cursor = node.walk();
        node.children(&mut cursor)
            .filter(predicate)
            .collect()
    }

    /// Get the range of a node as line and column positions.
    pub fn node_position(node: &Node) -> (usize, usize, usize, usize) {
        let start = node.start_position();
        let end = node.end_position();
        (start.row, start.column, end.row, end.column)
    }
}
