//! Plugin system for extensible formatting capabilities.

pub mod loader;
pub mod registry;
pub mod api;

use crate::{
    error::{StandardizeError, StandardizeResult},
    formatting::Formatter,
};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;

pub use api::PluginApi;
pub use loader::PluginLoader;
pub use registry::PluginRegistry;

/// Plugin metadata information.
/// Optimized with smart pointers for efficient memory usage and sharing.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PluginMetadata {
    /// Plugin name (using Arc for efficient sharing).
    pub name: Arc<str>,
    
    /// Plugin version (using Arc for efficient sharing).
    pub version: Arc<str>,
    
    /// Plugin description (using Arc for efficient sharing).
    pub description: Arc<str>,
    
    /// Plugin author (using Arc for efficient sharing).
    pub author: Arc<str>,
    
    /// Languages supported by this plugin (using Arc for shared language strings).
    pub supported_languages: Vec<Arc<str>>,
    
    /// Plugin capabilities.
    pub capabilities: Vec<PluginCapability>,
    
    /// Configuration schema (JSON Schema).
    pub config_schema: Option<serde_json::Value>,
}

/// Plugin capabilities.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum PluginCapability {
    /// Provides formatting for a language.
    Formatter,
    
    /// Provides parsing for a language.
    Parser,
    
    /// Provides linting rules.
    Linter,
    
    /// Provides code transformation.
    Transformer,
    
    /// Provides configuration validation.
    ConfigValidator,
    
    /// Provides file watching.
    FileWatcher,
}

/// Validates plugin configuration against a basic schema.
/// This is a simplified schema validation system that handles common validation cases.
/// For full JSON Schema support, consider adding the `jsonschema` crate.
pub fn validate_plugin_config_against_schema(
    config: &serde_json::Value,
    schema: &serde_json::Value,
    plugin_name: &str,
) -> StandardizeResult<()> {
    use serde_json::Value;
    
    // Basic schema validation - this is a simplified implementation
    // A full implementation would use a proper JSON Schema validator
    
    // Validate that config is an object if schema expects an object
    if schema.is_object() && !config.is_object() {
        return Err(StandardizeError::validation(
            format!("Plugin '{}' configuration must be an object", plugin_name)
        ));
    }
    
    // If schema defines properties, validate them
    if let Some(schema_obj) = schema.as_object() {
        if let Some(properties) = schema_obj.get("properties") {
            if let Some(props) = properties.as_object() {
                if let Some(config_obj) = config.as_object() {
                    // Check required properties if specified
                    if let Some(required) = schema_obj.get("required") {
                        if let Some(required_array) = required.as_array() {
                            for required_prop in required_array {
                                if let Some(prop_name) = required_prop.as_str() {
                                    if !config_obj.contains_key(prop_name) {
                                        return Err(StandardizeError::validation(
                                            format!("Plugin '{}' configuration is missing required property '{}'", 
                                                plugin_name, prop_name)
                                        ));
                                    }
                                }
                            }
                        }
                    }
                    
                    // Validate property types if specified
                    for (prop_name, prop_schema) in props {
                        if let Some(config_value) = config_obj.get(prop_name) {
                            validate_value_against_schema(config_value, prop_schema, &format!("{}:{}", plugin_name, prop_name))?;
                        }
                    }
                }
            }
        }
        
        // Check for additional properties validation
        if let Some(additional_props) = schema_obj.get("additionalProperties") {
            if additional_props == &Value::Bool(false) {
                if let Some(properties) = schema_obj.get("properties") {
                    if let Some(props) = properties.as_object() {
                        if let Some(config_obj) = config.as_object() {
                            for config_key in config_obj.keys() {
                                if !props.contains_key(config_key) {
                                    return Err(StandardizeError::validation(
                                        format!("Plugin '{}' configuration has unexpected property '{}'", 
                                            plugin_name, config_key)
                                    ));
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    
    Ok(())
}

/// Validates a JSON value against a schema property.
fn validate_value_against_schema(
    value: &serde_json::Value,
    schema: &serde_json::Value,
    context: &str,
) -> StandardizeResult<()> {
    use serde_json::Value;
    
    if let Some(schema_obj) = schema.as_object() {
        // Validate type if specified
        if let Some(expected_type) = schema_obj.get("type") {
            if let Some(type_str) = expected_type.as_str() {
                let type_matches = match (type_str, value) {
                    ("string", Value::String(_)) => true,
                    ("number", Value::Number(_)) => true,
                    ("integer", Value::Number(n)) => n.is_u64() || n.is_i64(),
                    ("boolean", Value::Bool(_)) => true,
                    ("array", Value::Array(_)) => true,
                    ("object", Value::Object(_)) => true,
                    ("null", Value::Null) => true,
                    _ => false,
                };
                
                if !type_matches {
                    return Err(StandardizeError::validation(
                        format!("Property '{}' must be of type '{}', got {:?}", 
                            context, type_str, value)
                    ));
                }
            }
        }
        
        // Validate enum values if specified
        if let Some(enum_values) = schema_obj.get("enum") {
            if let Some(enum_array) = enum_values.as_array() {
                if !enum_array.contains(value) {
                    return Err(StandardizeError::validation(
                        format!("Property '{}' must be one of {:?}, got {:?}", 
                            context, enum_array, value)
                    ));
                }
            }
        }
        
        // Validate minimum/maximum for numbers
        if let Some(minimum) = schema_obj.get("minimum") {
            if let (Some(min_num), Some(val_num)) = (minimum.as_f64(), value.as_f64()) {
                if val_num < min_num {
                    return Err(StandardizeError::validation(
                        format!("Property '{}' must be at least {}, got {}", 
                            context, min_num, val_num)
                    ));
                }
            }
        }
        
        if let Some(maximum) = schema_obj.get("maximum") {
            if let (Some(max_num), Some(val_num)) = (maximum.as_f64(), value.as_f64()) {
                if val_num > max_num {
                    return Err(StandardizeError::validation(
                        format!("Property '{}' must be at most {}, got {}", 
                            context, max_num, val_num)
                    ));
                }
            }
        }
        
        // Validate string length
        if let Some(min_length) = schema_obj.get("minLength") {
            if let (Some(min_len), Some(str_val)) = (min_length.as_u64(), value.as_str()) {
                if (str_val.len() as u64) < min_len {
                    return Err(StandardizeError::validation(
                        format!("Property '{}' must be at least {} characters long", 
                            context, min_len)
                    ));
                }
            }
        }
        
        if let Some(max_length) = schema_obj.get("maxLength") {
            if let (Some(max_len), Some(str_val)) = (max_length.as_u64(), value.as_str()) {
                if (str_val.len() as u64) > max_len {
                    return Err(StandardizeError::validation(
                        format!("Property '{}' must be at most {} characters long", 
                            context, max_len)
                    ));
                }
            }
        }
    }
    
    Ok(())
}

/// Plugin trait that all plugins must implement.
pub trait Plugin: Send + Sync {
    /// Get plugin metadata.
    fn metadata(&self) -> &PluginMetadata;
    
    /// Initialize the plugin with configuration.
    fn initialize(&mut self, config: serde_json::Value) -> StandardizeResult<()>;
    
    /// Check if the plugin supports a specific capability.
    fn supports_capability(&self, capability: &PluginCapability) -> bool {
        self.metadata().capabilities.contains(capability)
    }
    
    /// Get the formatter if this plugin provides one.
    fn formatter(&self) -> Option<Box<dyn Formatter>> {
        None
    }
    
    /// Get the parser if this plugin provides one.
    fn parser(&self) -> Option<Box<dyn crate::parser::ParseProvider>> {
        None
    }
    
    /// Execute a custom command.
    fn execute_command(&self, command: &str, _args: Vec<String>) -> StandardizeResult<serde_json::Value> {
        Err(StandardizeError::plugin(format!("Command '{}' not supported", command)))
    }
}

/// Plugin manager for loading and managing plugins.
/// Optimized with smart pointers for efficient sharing.
pub struct PluginManager {
    registry: Arc<PluginRegistry>,
    loader: Arc<PluginLoader>,
    plugins: HashMap<Arc<str>, Box<dyn Plugin>>,
}

impl PluginManager {
    /// Create a new plugin manager.
    pub fn new() -> Self {
        Self {
            registry: Arc::new(PluginRegistry::new()),
            loader: Arc::new(PluginLoader::new()),
            plugins: HashMap::new(),
        }
    }
    
    /// Load a plugin from a file path.
    pub fn load_plugin<P: AsRef<Path>>(&mut self, plugin_path: P) -> StandardizeResult<()> {
        let plugin = self.loader.load_plugin(plugin_path)?;
        let plugin_name = Arc::clone(&plugin.metadata().name);
        
        Arc::get_mut(&mut self.registry)
            .ok_or_else(|| StandardizeError::internal("Registry is shared and cannot be mutated"))?
            .register_plugin(&plugin_name, plugin.metadata().clone())?;
        self.plugins.insert(plugin_name, plugin);
        
        Ok(())
    }
    
    /// Load all plugins from a directory.
    pub fn load_plugins_from_dir<P: AsRef<Path>>(&mut self, plugins_dir: P) -> StandardizeResult<Vec<Arc<str>>> {
        let mut loaded_plugins = Vec::new();
        
        for entry in std::fs::read_dir(plugins_dir)? {
            let entry = entry?;
            let path = entry.path();
            
            if path.is_file() && path.extension().map_or(false, |ext| ext == "dll" || ext == "so" || ext == "dylib") {
                match self.load_plugin(&path) {
                    Ok(()) => {
                        if let Some(file_name) = path.file_stem().and_then(|s| s.to_str()) {
                            loaded_plugins.push(Arc::from(file_name));
                        }
                    }
                    Err(e) => {
                        tracing::warn!("Failed to load plugin {:?}: {}", path, e);
                    }
                }
            }
        }
        
        Ok(loaded_plugins)
    }
    
    /// Get a plugin by name.
    pub fn get_plugin(&self, name: &str) -> Option<&dyn Plugin> {
        // Create a temporary Arc to use as lookup key
        self.plugins.iter()
            .find(|(key, _)| key.as_ref() == name)
            .map(|(_, plugin)| plugin.as_ref())
    }
    
    /// Get all loaded plugins.
    pub fn get_all_plugins(&self) -> Vec<&dyn Plugin> {
        self.plugins.values().map(|p| p.as_ref()).collect()
    }
    
    /// Get plugins that support a specific capability.
    pub fn get_plugins_with_capability(&self, capability: &PluginCapability) -> Vec<&dyn Plugin> {
        self.plugins
            .values()
            .filter(|p| p.supports_capability(capability))
            .map(|p| p.as_ref())
            .collect()
    }
    
    /// Get plugins that support a specific language.
    pub fn get_plugins_for_language(&self, language: &str) -> Vec<&dyn Plugin> {
        self.plugins
            .values()
            .filter(|p| p.metadata().supported_languages.iter().any(|lang| lang.as_ref() == language))
            .map(|p| p.as_ref())
            .collect()
    }
    
    /// Initialize all loaded plugins with their configurations.
    pub fn initialize_plugins(&mut self, plugin_configs: HashMap<Arc<str>, serde_json::Value>) -> StandardizeResult<()> {
        for (name, plugin) in &mut self.plugins {
            if let Some(config) = plugin_configs.get(name) {
                plugin.initialize(config.clone())?;
            } else {
                // Initialize with empty config
                plugin.initialize(serde_json::Value::Object(serde_json::Map::new()))?;
            }
        }
        
        Ok(())
    }
    
    /// Get the plugin registry.
    pub fn registry(&self) -> &Arc<PluginRegistry> {
        &self.registry
    }
    
    /// Get plugin metadata by name.
    pub fn get_plugin_metadata(&self, name: &str) -> Option<&PluginMetadata> {
        self.registry.get_plugin_metadata(name)
    }
    
    /// List all registered plugins.
    pub fn list_plugins(&self) -> Vec<&PluginMetadata> {
        self.registry.list_plugins()
    }
    
    /// Unload a plugin.
    pub fn unload_plugin(&mut self, name: &str) -> StandardizeResult<()> {
        // Find the plugin by name and get its Arc<str> key
        let plugin_key = self.plugins.keys()
            .find(|key| key.as_ref() == name)
            .cloned();
        
        if let Some(key) = plugin_key {
            self.plugins.remove(&key);
            Arc::get_mut(&mut self.registry)
                .ok_or_else(|| StandardizeError::internal("Registry is shared and cannot be mutated"))?
                .unregister_plugin(name)?;
            Ok(())
        } else {
            Err(StandardizeError::plugin(format!("Plugin '{}' not found", name)))
        }
    }
}

impl Default for PluginManager {
    fn default() -> Self {
        Self::new()
    }
}

/// Base plugin implementation for common functionality.
pub struct BasePlugin {
    metadata: PluginMetadata,
    initialized: bool,
    config: serde_json::Value,
}

impl BasePlugin {
    /// Create a new base plugin.
    pub fn new(metadata: PluginMetadata) -> Self {
        Self {
            metadata,
            initialized: false,
            config: serde_json::Value::Object(serde_json::Map::new()),
        }
    }
    
    /// Check if the plugin is initialized.
    pub fn is_initialized(&self) -> bool {
        self.initialized
    }
    
    /// Get the plugin configuration.
    pub fn config(&self) -> &serde_json::Value {
        &self.config
    }
}

impl Plugin for BasePlugin {
    fn metadata(&self) -> &PluginMetadata {
        &self.metadata
    }
    
    fn initialize(&mut self, config: serde_json::Value) -> StandardizeResult<()> {
        // Validate config against schema if available
        if let Some(schema) = &self.metadata.config_schema {
            validate_plugin_config_against_schema(&config, schema, &self.metadata.name)?;
        }
        
        self.config = config;
        self.initialized = true;
        Ok(())
    }
}

/// Built-in plugins for core functionality.
pub mod builtin {
    use super::*;
    use crate::language::{
        rust::RustFormatter,
        python::PythonFormatter,
    };

    /// Built-in Rust formatter plugin.
    pub struct RustFormatterPlugin {
        base: BasePlugin,
        formatter: Option<RustFormatter>,
    }

    impl RustFormatterPlugin {
        pub fn new() -> Self {
            let metadata = PluginMetadata {
                name: Arc::from("rust_formatter"),
                version: Arc::from("1.0.0"),
                description: Arc::from("Built-in Rust formatter"),
                author: Arc::from("Standardize Team"),
                supported_languages: vec![Arc::from("rust")],
                capabilities: vec![PluginCapability::Formatter],
                config_schema: None,
            };

            Self {
                base: BasePlugin::new(metadata),
                formatter: None,
            }
        }
    }

    impl Plugin for RustFormatterPlugin {
        fn metadata(&self) -> &PluginMetadata {
            self.base.metadata()
        }

        fn initialize(&mut self, config: serde_json::Value) -> StandardizeResult<()> {
            self.base.initialize(config)?;
            self.formatter = Some(RustFormatter::new());
            Ok(())
        }

        fn formatter(&self) -> Option<Box<dyn Formatter>> {
            self.formatter.as_ref().map(|_f| {
                let f: Box<dyn Formatter> = Box::new(RustFormatter::new());
                f
            })
        }
    }

    /// Built-in Python formatter plugin.
    pub struct PythonFormatterPlugin {
        base: BasePlugin,
        formatter: Option<PythonFormatter>,
    }

    impl PythonFormatterPlugin {
        pub fn new() -> Self {
            let metadata = PluginMetadata {
                name: Arc::from("python_formatter"),
                version: Arc::from("1.0.0"),
                description: Arc::from("Built-in Python formatter"),
                author: Arc::from("Standardize Team"),
                supported_languages: vec![Arc::from("python")],
                capabilities: vec![PluginCapability::Formatter],
                config_schema: None,
            };

            Self {
                base: BasePlugin::new(metadata),
                formatter: None,
            }
        }
    }

    impl Plugin for PythonFormatterPlugin {
        fn metadata(&self) -> &PluginMetadata {
            self.base.metadata()
        }

        fn initialize(&mut self, config: serde_json::Value) -> StandardizeResult<()> {
            self.base.initialize(config)?;
            self.formatter = Some(PythonFormatter::new());
            Ok(())
        }

        fn formatter(&self) -> Option<Box<dyn Formatter>> {
            self.formatter.as_ref().map(|_f| {
                let f: Box<dyn Formatter> = Box::new(PythonFormatter::new());
                f
            })
        }
    }

    /// Create all built-in plugins.
    pub fn create_builtin_plugins() -> Vec<Box<dyn Plugin>> {
        vec![
            Box::new(RustFormatterPlugin::new()),
            Box::new(PythonFormatterPlugin::new()),
        ]
    }
}
