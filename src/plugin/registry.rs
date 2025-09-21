//! Plugin registry for managing plugin metadata and discovery.

use super::{PluginMetadata, PluginCapability};
use crate::error::{StandardizeError, StandardizeResult};
use std::collections::HashMap;
use std::sync::Arc;

/// Registry for managing plugin metadata and discovery.
pub struct PluginRegistry {
    plugins: HashMap<String, PluginMetadata>,
}

impl PluginRegistry {
    /// Create a new plugin registry.
    pub fn new() -> Self {
        Self {
            plugins: HashMap::new(),
        }
    }
    
    /// Register a plugin with the registry.
    pub fn register_plugin(&mut self, name: &str, metadata: PluginMetadata) -> StandardizeResult<()> {
        if self.plugins.contains_key(name) {
            return Err(StandardizeError::plugin(format!("Plugin '{}' is already registered", name)));
        }
        
        self.plugins.insert(name.to_string(), metadata);
        Ok(())
    }
    
    /// Unregister a plugin from the registry.
    pub fn unregister_plugin(&mut self, name: &str) -> StandardizeResult<()> {
        if self.plugins.remove(name).is_none() {
            return Err(StandardizeError::plugin(format!("Plugin '{}' is not registered", name)));
        }
        
        Ok(())
    }
    
    /// Get plugin metadata by name.
    pub fn get_plugin_metadata(&self, name: &str) -> Option<&PluginMetadata> {
        self.plugins.get(name)
    }
    
    /// List all registered plugins.
    pub fn list_plugins(&self) -> Vec<&PluginMetadata> {
        self.plugins.values().collect()
    }
    
    /// Find plugins that support a specific capability.
    pub fn find_plugins_with_capability(&self, capability: &PluginCapability) -> Vec<&PluginMetadata> {
        self.plugins
            .values()
            .filter(|metadata| metadata.capabilities.contains(capability))
            .collect()
    }
    
    /// Find plugins that support a specific language.
    pub fn find_plugins_for_language(&self, language: &str) -> Vec<&PluginMetadata> {
        self.plugins
            .values()
            .filter(|metadata| metadata.supported_languages.contains(&Arc::from(language.to_string().as_str())))
            .collect()
    }
    
    /// Check if a plugin is registered.
    pub fn is_registered(&self, name: &str) -> bool {
        self.plugins.contains_key(name)
    }
    
    /// Get the number of registered plugins.
    pub fn plugin_count(&self) -> usize {
        self.plugins.len()
    }
    
    /// Clear all registered plugins.
    pub fn clear(&mut self) {
        self.plugins.clear();
    }
}

impl Default for PluginRegistry {
    fn default() -> Self {
        Self::new()
    }
}
