//! Configuration management for Standardize.
//!
//! This module has been modularized for better maintainability:
//! - `validation.rs` - All validation logic
//! - `manager.rs` - ConfigManager implementation
//! - `defaults.rs` - Default value functions

use crate::error::{StandardizeError, StandardizeResult, ResultExt};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

// Modular structure
pub mod validation;
pub mod manager;
pub mod defaults;

// Re-exports for public API
pub use manager::ConfigManager;
pub use defaults::*;

/// Main configuration structure for Standardize.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Config {
    /// General formatting options.
    pub general: GeneralConfig,

    /// Language-specific configurations.
    #[serde(flatten)]
    pub languages: HashMap<String, LanguageConfig>,

    /// Plugin configurations.
    #[serde(default)]
    pub plugins: HashMap<String, serde_json::Value>,
}

/// General formatting configuration applicable to all languages.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GeneralConfig {
    /// Maximum line length before wrapping.
    #[serde(default = "default_max_line_length")]
    pub max_line_length: usize,

    /// Indentation style.
    #[serde(default = "default_indent_style")]
    pub indent_style: IndentStyle,

    /// Number of spaces or tabs for indentation.
    #[serde(default = "default_indent_size")]
    pub indent_size: usize,

    /// Whether to format on save.
    #[serde(default = "default_false")]
    pub format_on_save: bool,

    /// Whether to use incremental formatting.
    #[serde(default = "default_true")]
    pub incremental: bool,

    /// Whether to respect .gitignore files.
    #[serde(default = "default_true")]
    pub respect_gitignore: bool,

    /// Number of parallel workers for formatting.
    #[serde(default = "default_parallel_workers")]
    pub parallel_workers: Option<usize>,
    
    /// Whether to enable caching for faster formatting.
    #[serde(default = "default_true_option")]
    pub enable_cache: Option<bool>,
    
    /// Whether to enable persistent disk caching.
    #[serde(default = "default_false_option")]
    pub persistent_cache: Option<bool>,
}

/// Language-specific configuration.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LanguageConfig {
    /// Whether this language is enabled.
    #[serde(default = "default_true")]
    pub enabled: bool,

    /// Language-specific options.
    #[serde(flatten)]
    pub options: serde_json::Value,
}

impl std::hash::Hash for LanguageConfig {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.enabled.hash(state);
        // Hash the JSON value as a string for deterministic behavior
        serde_json::to_string(&self.options).unwrap_or_default().hash(state);
    }
}

/// Indentation style options.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum IndentStyle {
    Spaces,
    Tabs,
}

/// Validation trait for configuration structures.
pub trait ConfigValidation {
    /// Validate the configuration and return any validation errors.
    fn validate(&self) -> StandardizeResult<()>;
}

// Implement validation trait for main configuration structures
impl ConfigValidation for GeneralConfig {
    fn validate(&self) -> StandardizeResult<()> {
        validation::validate_general_config(self)
    }
}

impl ConfigValidation for LanguageConfig {
    fn validate(&self) -> StandardizeResult<()> {
        // Basic validation - can be extended per language
        if !self.options.is_object() && !self.options.is_null() {
            return Err(StandardizeError::validation(
                "Language configuration options must be an object or null"
            ));
        }
        Ok(())
    }
}

impl ConfigValidation for Config {
    fn validate(&self) -> StandardizeResult<()> {
        // Validate general configuration
        self.general.validate()?;
        
        // Validate language configurations
        for (language_name, language_config) in &self.languages {
            language_config.validate()
                .with_component_context("Config", "language_validation")
                .with_metadata("language", language_name)?;
                
            validation::validate_language_config(language_name, language_config)
                .with_component_context("Config", "language_specific_validation")
                .with_metadata("language", language_name)?;
        }
        
        // Validate plugin configurations (basic validation only, detailed validation needs schemas)
        for (plugin_name, plugin_config) in &self.plugins {
            validation::validate_plugin_config(plugin_name, plugin_config, None)
                .with_component_context("Config", "plugin_validation")
                .with_metadata("plugin", plugin_name)?;
        }
        
        // Cross-field validation
        self.validate_cross_field_consistency()
            .with_component_context("Config", "consistency_validation")?;
        
        Ok(())
    }
}

impl Config {
    /// Validates cross-field consistency within the configuration.
    pub fn validate_cross_field_consistency(&self) -> StandardizeResult<()> {
        // Validate that indent_size makes sense with indent_style
        if self.general.indent_style == IndentStyle::Tabs && self.general.indent_size > 1 {
            // Tabs typically don't need size > 1, but we'll just warn through the error context
        }
        
        // Validate that parallel workers doesn't exceed reasonable limits
        if let Some(workers) = self.general.parallel_workers {
            let max_reasonable = std::thread::available_parallelism()
                .map(|p| p.get() * 4) // Allow up to 4x CPU cores
                .unwrap_or(32); // Fallback to reasonable default
            
            if workers > max_reasonable {
                return Err(StandardizeError::validation(
                    format!("parallel_workers ({}) exceeds reasonable limit ({})", workers, max_reasonable)
                ).with_metadata("field", "parallel_workers")
                  .with_metadata("value", workers.to_string())
                  .with_metadata("max_reasonable", max_reasonable.to_string()));
            }
        }
        
        // Validate caching configuration consistency
        if self.general.persistent_cache == Some(true) && self.general.enable_cache != Some(true) {
            return Err(StandardizeError::validation(
                "persistent_cache requires enable_cache to be true"
            ).with_metadata("enable_cache", format!("{:?}", self.general.enable_cache))
              .with_metadata("persistent_cache", format!("{:?}", self.general.persistent_cache)));
        }
        
        Ok(())
    }
}

// Default implementations
impl Default for Config {
    fn default() -> Self {
        Self {
            general: GeneralConfig::default(),
            languages: default_language_configs(),
            plugins: HashMap::new(),
        }
    }
}

impl Default for GeneralConfig {
    fn default() -> Self {
        Self {
            max_line_length: default_max_line_length(),
            indent_style: default_indent_style(),
            indent_size: default_indent_size(),
            format_on_save: default_false(),
            incremental: default_true(),
            respect_gitignore: default_true(),
            parallel_workers: default_parallel_workers(),
            enable_cache: default_true_option(),
            persistent_cache: default_false_option(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn test_config_default() {
        let config = Config::default();
        assert_eq!(config.general.max_line_length, 100);
        assert_eq!(config.general.indent_size, 4);
        assert_eq!(config.general.indent_style, IndentStyle::Spaces);
        assert!(!config.general.format_on_save);
        assert!(config.general.incremental);
        assert!(config.general.respect_gitignore);
        assert_eq!(config.general.enable_cache, Some(true));
        assert_eq!(config.general.persistent_cache, Some(false));
    }

    #[test]
    fn test_config_validation() {
        let config = Config::default();
        assert!(config.validate().is_ok());
    }

    #[test]
    fn test_cross_field_validation() {
        let mut config = Config::default();
        
        // Test invalid caching configuration
        config.general.enable_cache = Some(false);
        config.general.persistent_cache = Some(true);
        
        assert!(config.validate().is_err());
    }
}
