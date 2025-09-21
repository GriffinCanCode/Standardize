//! Registry for managing language-specific formatters.

use super::Formatter;
use crate::parser::LanguageId;
use std::collections::HashMap;
use std::sync::Arc;

/// Registry that manages formatters for different languages.
pub struct FormatterRegistry {
    formatters: HashMap<LanguageId, Arc<dyn Formatter>>,
}

impl FormatterRegistry {
    /// Create a new formatter registry.
    pub fn new() -> Self {
        let mut registry = Self {
            formatters: HashMap::new(),
        };

        // Register default formatters
        registry.register_default_formatters();
        
        registry
    }

    /// Register a formatter for a specific language.
    pub fn register<F>(&mut self, language_id: LanguageId, formatter: F)
    where
        F: Formatter + 'static,
    {
        self.formatters.insert(language_id, Arc::new(formatter));
    }

    /// Get a formatter for a specific language.
    pub fn get_formatter(&self, language_id: LanguageId) -> Option<Arc<dyn Formatter>> {
        self.formatters.get(&language_id).cloned()
    }

    /// Get all supported languages.
    pub fn supported_languages(&self) -> Vec<LanguageId> {
        self.formatters.keys().copied().collect()
    }

    /// Check if a language is supported.
    pub fn supports_language(&self, language_id: LanguageId) -> bool {
        self.formatters.contains_key(&language_id)
    }

    /// Register default formatters for all supported languages.
    fn register_default_formatters(&mut self) {
        use crate::language::{
            javascript::JavaScriptFormatter,
            python::PythonFormatter, 
            rust::RustFormatter,
            typescript::TypeScriptFormatter,
        };

        self.register(LanguageId::Rust, RustFormatter::new());
        self.register(LanguageId::Python, PythonFormatter::new());
        self.register(LanguageId::TypeScript, TypeScriptFormatter::new());
        self.register(LanguageId::JavaScript, JavaScriptFormatter::new());
    }
}

impl Default for FormatterRegistry {
    fn default() -> Self {
        Self::new()
    }
}

impl Clone for FormatterRegistry {
    fn clone(&self) -> Self {
        Self {
            formatters: self.formatters.clone(),
        }
    }
}
