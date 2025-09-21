//! Plugin API for external plugins to interact with Standardize.

use crate::{
    config::Config,
    error::{StandardizeError, StandardizeResult},
    formatting::FormatOptions,
    parser::{LanguageId, ParsedSource},
};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::rc::Rc;

/// API interface provided to plugins for interacting with Standardize.
#[derive(Debug, Clone)]
pub struct PluginApi {
    config: Config,
    logger: PluginLogger,
}

impl PluginApi {
    /// Create a new plugin API instance.
    pub fn new(config: Config) -> Self {
        Self {
            config,
            logger: PluginLogger::new(),
        }
    }
    
    /// Get the current configuration.
    pub fn config(&self) -> &Config {
        &self.config
    }
    
    /// Get format options for a language.
    pub fn get_format_options(&self, language_id: LanguageId) -> FormatOptions {
        FormatOptions::from_config(&self.config, language_id)
    }
    
    /// Log a message from the plugin.
    pub fn log(&self, level: LogLevel, message: &str) {
        self.logger.log(level, message);
    }
    
    /// Execute a system command.
    pub fn execute_command(&self, _command: &str, _args: Vec<String>) -> StandardizeResult<CommandResult> {
        // For security, this would need to be carefully implemented
        // with proper sandboxing and permission checks
        Err(StandardizeError::plugin("Command execution not implemented"))
    }
    
    /// Read a file from the workspace.
    pub fn read_file(&self, path: &str) -> StandardizeResult<String> {
        std::fs::read_to_string(path)
            .map_err(|e| StandardizeError::io(e))
    }
    
    /// Write a file to the workspace.
    pub fn write_file(&self, path: &str, content: &str) -> StandardizeResult<()> {
        std::fs::write(path, content)
            .map_err(|e| StandardizeError::io(e))
    }
    
    /// Get workspace root directory.
    pub fn workspace_root(&self) -> Option<String> {
        std::env::current_dir()
            .ok()
            .and_then(|p| p.to_str().map(|s| s.to_string()))
    }
}

/// Log levels for plugin messages.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LogLevel {
    Trace,
    Debug,
    Info,
    Warn,
    Error,
}

/// Logger for plugins.
#[derive(Debug, Clone)]
pub struct PluginLogger {
    // In a real implementation, this might integrate with tracing
}

impl PluginLogger {
    fn new() -> Self {
        Self {}
    }
    
    fn log(&self, level: LogLevel, message: &str) {
        match level {
            LogLevel::Trace => tracing::trace!("{}", message),
            LogLevel::Debug => tracing::debug!("{}", message),
            LogLevel::Info => tracing::info!("{}", message),
            LogLevel::Warn => tracing::warn!("{}", message),
            LogLevel::Error => tracing::error!("{}", message),
        }
    }
}

/// Result of executing a system command.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CommandResult {
    pub exit_code: i32,
    pub stdout: String,
    pub stderr: String,
}

/// Plugin context provided to plugins during execution.
#[derive(Debug, Clone)]
pub struct PluginContext {
    pub source: ParsedSource,
    pub options: FormatOptions,
    pub api: PluginApi,
}

impl PluginContext {
    /// Create a new plugin context.
    pub fn new(source: ParsedSource, options: FormatOptions, api: PluginApi) -> Self {
        Self {
            source,
            options,
            api,
        }
    }
}

/// Plugin event types that can be subscribed to.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "snake_case")]
pub enum PluginEvent {
    /// Before formatting a file.
    PreFormat,
    
    /// After formatting a file.
    PostFormat,
    
    /// Before parsing a file.
    PreParse,
    
    /// After parsing a file.
    PostParse,
    
    /// When configuration changes.
    ConfigChanged,
    
    /// When a file is watched for changes.
    FileChanged,
}

/// Helper trait to make PluginEventHandler cloneable.
pub trait ClonePluginEventHandler {
    fn clone_box(&self) -> Box<dyn PluginEventHandler>;
}

impl<T> ClonePluginEventHandler for T
where
    T: PluginEventHandler + Clone + 'static,
{
    fn clone_box(&self) -> Box<dyn PluginEventHandler> {
        Box::new(self.clone())
    }
}

impl Clone for Box<dyn PluginEventHandler> {
    fn clone(&self) -> Self {
        self.clone_box()
    }
}

/// Plugin event handler trait.
pub trait PluginEventHandler: Send + Sync + ClonePluginEventHandler {
    /// Handle a plugin event.
    fn handle_event(&self, event: &PluginEvent, context: &PluginContext) -> StandardizeResult<()>;
    
    /// Get the events this handler is interested in.
    fn interested_events(&self) -> Vec<PluginEvent>;
}

/// Plugin event manager for dispatching events to plugins.
pub struct PluginEventManager {
    handlers: HashMap<PluginEvent, Vec<Rc<dyn PluginEventHandler>>>,
}

impl PluginEventManager {
    /// Create a new event manager.
    pub fn new() -> Self {
        Self {
            handlers: HashMap::new(),
        }
    }
    
    /// Subscribe a handler to events.
    pub fn subscribe<H: PluginEventHandler + 'static>(&mut self, handler: H) {
        let events = handler.interested_events();
        let handler = Rc::new(handler);
        
        for event in events {
            self.handlers
                .entry(event)
                .or_insert_with(Vec::new)
                .push(handler.clone());
        }
        
        // This is a simplified approach - in practice, you'd need proper
        // lifetime management and reference counting
    }
    
    /// Dispatch an event to all interested handlers.
    pub fn dispatch_event(&self, event: &PluginEvent, context: &PluginContext) -> StandardizeResult<()> {
        if let Some(handlers) = self.handlers.get(event) {
            for handler in handlers {
                if let Err(e) = handler.handle_event(event, context) {
                    tracing::warn!("Plugin event handler failed: {}", e);
                }
            }
        }
        
        Ok(())
    }
}

impl Default for PluginEventManager {
    fn default() -> Self {
        Self::new()
    }
}
