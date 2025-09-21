//! Default value functions for configuration structures.
//!
//! These functions were extracted from config.rs (around line 560) and are used 
//! by serde's `#[serde(default = "function_name")]` attribute.

use std::collections::HashMap;
use super::{LanguageConfig, IndentStyle};

/// Default maximum line length.
pub fn default_max_line_length() -> usize { 100 }

/// Default indentation style.
pub fn default_indent_style() -> IndentStyle { IndentStyle::Spaces }

/// Default indentation size.
pub fn default_indent_size() -> usize { 4 }

/// Default true boolean value.
pub fn default_true() -> bool { true }

/// Default false boolean value.
pub fn default_false() -> bool { false }

/// Default true optional boolean value.
pub fn default_true_option() -> Option<bool> { Some(true) }

/// Default false optional boolean value.
pub fn default_false_option() -> Option<bool> { Some(false) }

/// Default parallel workers configuration.
pub fn default_parallel_workers() -> Option<usize> { None }

/// Default language configurations with sensible defaults for supported languages.
/// Default language configurations with String keys.
pub fn default_language_configs() -> HashMap<String, LanguageConfig> {
    let mut configs = HashMap::new();
    
    // Default Rust configuration
    configs.insert("rust".to_string(), LanguageConfig {
        enabled: true,
        options: serde_json::json!({
            "edition": "2021",
            "imports_layout": "mixed",
            "group_imports": "StdExternalCrate",
            "format_code_in_doc_comments": false,
            "normalize_comments": false,
            "normalize_doc_attributes": false
        }),
    });
    
    // Default Python configuration
    configs.insert("python".to_string(), LanguageConfig {
        enabled: true,
        options: serde_json::json!({
            "line_length": 88,
            "quote_style": "double",
            "magic_trailing_comma": true,
            "preview": false
        }),
    });
    
    // Default TypeScript configuration
    configs.insert("typescript".to_string(), LanguageConfig {
        enabled: true,
        options: serde_json::json!({
            "trailing_commas": "es5",
            "quote_props": "as-needed",
            "single_quote": false,
            "jsx_single_quote": false,
            "semi": true,
            "bracket_spacing": true,
            "jsx_bracket_same_line": false
        }),
    });
    
    // Default JavaScript configuration
    configs.insert("javascript".to_string(), LanguageConfig {
        enabled: true,
        options: serde_json::json!({
            "trailing_commas": "es5",
            "quote_props": "as-needed",
            "single_quote": false,
            "semi": true,
            "bracket_spacing": true
        }),
    });
    
    configs
}
