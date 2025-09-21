//! Configuration manager for loading, validating, and managing configuration.
//!
//! This module contains the ConfigManager struct and its implementation, 
//! extracted from config.rs (lines 343-525).

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use crate::error::{StandardizeError, StandardizeResult, ResultExt};
use super::{Config, LanguageConfig, validation, ConfigValidation};

/// Configuration manager responsible for loading, validating and managing configuration.
pub struct ConfigManager {
    config: Config,
    config_path: Option<PathBuf>,
}

impl ConfigManager {
    /// Create a new ConfigManager with default configuration.
    pub fn new() -> Self {
        Self {
            config: Config::default(),
            config_path: None,
        }
    }

    /// Load configuration from a file.
    pub fn from_file<P: AsRef<Path>>(path: P) -> StandardizeResult<Self> {
        let path = path.as_ref();
        let content: String = std::fs::read_to_string(path)
            .with_component_context("ConfigManager", "file_reading")
            .with_metadata("config_path", path.to_string_lossy().as_ref())
            .chain_err(|_| format!("Failed to read configuration file: {}", path.display()))?;
        
        let config = Self::parse_config_content(&content, path)
            .with_component_context("ConfigManager", "content_parsing")
            .with_metadata("config_path", path.to_string_lossy().as_ref())?;
            
        config.validate()
            .with_component_context("ConfigManager", "validation")
            .with_metadata("config_path", path.to_string_lossy().as_ref())
            .map_config_err(format!("Configuration validation failed in {}", path.display()))?;

        Ok(Self {
            config,
            config_path: Some(path.to_path_buf()),
        })
    }

    /// Parse configuration content based on file extension.
    fn parse_config_content(content: &str, path: &Path) -> StandardizeResult<Config> {
        match path.extension().and_then(|s| s.to_str()) {
            Some("toml") => toml::from_str(content)
                .map_config_err("Invalid TOML format")
                .with_component_context("Config", "toml_parsing")
                .chain_err(|e| format!("TOML parsing error: {}", e)),
            Some("json") => serde_json::from_str(content)
                .map_err(|e| StandardizeError::config(format!("Invalid JSON: {}", e))),
            _ => Err(StandardizeError::config(
                "Configuration file must be .toml or .json"
            )),
        }
    }

    /// Discover and load configuration from the current directory or parent directories.
    pub fn discover() -> StandardizeResult<Self> {
        let current_dir = std::env::current_dir()?;
        let config_names = [".standardize.toml", ".standardize.json", "standardize.toml"];
        
        if let Some(config_path) = Self::find_config_file(current_dir.as_path(), &config_names) {
            return Self::from_file(config_path);
        }
        
        // No configuration found, use defaults
        Ok(Self::new())
    }

    /// Search for configuration files in current and parent directories
    fn find_config_file(start_dir: &Path, config_names: &[&str]) -> Option<PathBuf> {
        let mut search_dir = start_dir;
        
        loop {
            if let Some(config_path) = Self::check_dir_for_config(search_dir, config_names) {
                return Some(config_path);
            }
            
            search_dir = search_dir.parent()?;
        }
    }

    /// Check a specific directory for configuration files
    fn check_dir_for_config(dir: &Path, config_names: &[&str]) -> Option<PathBuf> {
        config_names.iter()
            .map(|name| dir.join(name))
            .find(|path| path.exists())
    }

    /// Get the current configuration.
    pub fn config(&self) -> &Config {
        &self.config
    }

    /// Get configuration for a specific language.
    pub fn language_config(&self, language: &str) -> Option<&LanguageConfig> {
        self.config.languages.get(language)
    }

    /// Update configuration dynamically.
    pub fn update_config(&mut self, config: Config) -> StandardizeResult<()> {
        // Validate the new configuration before updating
        config.validate()
            .map_err(|e| StandardizeError::config(
                format!("Configuration validation failed during update: {}", e)
            ))?;
        
        self.config = config;
        Ok(())
    }

    /// Validate the current configuration.
    pub fn validate(&self) -> StandardizeResult<()> {
        self.config.validate()
    }
    
    /// Validate configuration with plugin schemas from plugin manager.
    pub fn validate_with_plugin_schemas(&self, plugin_schemas: &HashMap<String, serde_json::Value>) -> StandardizeResult<()> {
        // Validate general and language configurations first
        self.config.general.validate()?;
        
        for (language, language_config) in &self.config.languages {
            language_config.validate()?;
            validation::validate_language_config(language, language_config)?;
        }
        
        // Validate plugin configurations with their schemas
        for (plugin_name, plugin_config) in &self.config.plugins {
            let schema = plugin_schemas.get(plugin_name);
            validation::validate_plugin_config(plugin_name, plugin_config, schema)?;
        }
        
        // Cross-field validation
        self.config.validate_cross_field_consistency()?;
        
        Ok(())
    }
    
    /// Update language configuration for a specific language.
    pub fn update_language_config(&mut self, language: &str, config: LanguageConfig) -> StandardizeResult<()> {
        // Validate the language configuration
        config.validate()?;
        validation::validate_language_config(language, &config)?;
        
        self.config.languages.insert(language.to_string(), config);
        
        // Re-validate the entire configuration for consistency
        self.validate()?;
        
        Ok(())
    }
    
    /// Update plugin configuration for a specific plugin.
    pub fn update_plugin_config(&mut self, plugin_name: &str, config: serde_json::Value) -> StandardizeResult<()> {
        // Basic validation
        validation::validate_plugin_config(plugin_name, &config, None)?;
        
        self.config.plugins.insert(plugin_name.to_string(), config);
        
        // Re-validate the entire configuration for consistency
        self.validate()?;
        
        Ok(())
    }

    /// Save configuration to file.
    pub fn save(&self) -> StandardizeResult<()> {
        // Validate before saving
        self.validate()
            .map_err(|e| StandardizeError::config(
                format!("Cannot save invalid configuration: {}", e)
            ))?;
            
        let Some(path) = &self.config_path else {
            return Ok(()); // No path to save to
        };

        let content = self.serialize_config(path)?;
        std::fs::write(path, content)?;
        
        Ok(())
    }

    /// Serialize configuration based on file extension.
    fn serialize_config(&self, path: &Path) -> StandardizeResult<String> {
        match path.extension().and_then(|s| s.to_str()) {
            Some("toml") => toml::to_string_pretty(&self.config)
                .map_err(|e| StandardizeError::config(format!("Failed to serialize TOML: {}", e))),
            Some("json") => serde_json::to_string_pretty(&self.config)
                .map_err(|e| StandardizeError::config(format!("Failed to serialize JSON: {}", e))),
            _ => Err(StandardizeError::config("Invalid configuration file extension")),
        }
    }
}

impl Default for ConfigManager {
    fn default() -> Self {
        Self::new()
    }
}
