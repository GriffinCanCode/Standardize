//! Comprehensive error handling and recovery system for Standardize.
//! Optimized with smart pointers for efficient memory usage and sharing.
//!
//! This module provides a robust error handling framework with:
//! - Hierarchical error classification
//! - Context-aware error reporting
//! - Recovery strategies and retry mechanisms
//! - Circuit breakers for resilience
//! - Error aggregation and batch handling

use std::fmt;
use std::sync::Arc;
use std::time::{Duration, SystemTime};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use crate::utils::caching::CacheError;

pub mod recovery;
pub mod reporting;

// Re-export key types from submodules
pub use recovery::{
    RecoveryStrategy, RetryStrategy, CircuitBreakerStrategy, CircuitBreakerConfig,
    FallbackStrategy, GracefulDegradationStrategy, RecoveryManager,
    with_recovery, with_recovery_context
};
pub use reporting::{
    ErrorReporter, ErrorReport, ErrorMetrics, ConsoleErrorReporter,
    MetricsErrorReporter, CompositeErrorReporter, ErrorReportingManager,
    ErrorReporting
};

// Export error chain combinator traits
// Re-export traits defined later in this file

/// Result type alias for Standardize operations.
pub type StandardizeResult<T> = std::result::Result<T, StandardizeError>;

/// Enhanced result type with recovery context.
pub type RecoverableResult<T> = std::result::Result<T, RecoverableError>;

/// Error severity levels for classification and handling.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum ErrorSeverity {
    /// Low severity - warnings that don't prevent operation
    Low,
    /// Medium severity - issues that might affect quality
    Medium,
    /// High severity - errors that prevent normal operation
    High,
    /// Critical severity - system-level failures
    Critical,
}

/// Error category for recovery strategy selection.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ErrorCategory {
    /// Transient errors that might succeed on retry
    Transient,
    /// Permanent errors that won't succeed on retry
    Permanent,
    /// Resource errors (memory, disk, network)
    Resource,
    /// Configuration or validation errors
    Configuration,
    /// System or environment errors
    System,
    /// User input errors
    UserInput,
    /// I/O errors
    Io,
}

/// Error context providing additional information for debugging and recovery.
/// Optimized with smart pointers for efficient sharing of context data.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ErrorContext {
    /// Timestamp when the error occurred
    pub timestamp: SystemTime,
    /// File or component where the error originated
    pub component: Arc<str>,
    /// Operation being performed when error occurred
    pub operation: Arc<str>,
    /// Additional metadata for debugging
    pub metadata: HashMap<Arc<str>, Arc<str>>,
    /// Chain of error causes
    pub error_chain: Vec<Arc<str>>,
}

impl ErrorContext {
    pub fn new(component: impl Into<Arc<str>>, operation: impl Into<Arc<str>>) -> Self {
        Self {
            timestamp: SystemTime::now(),
            component: component.into(),
            operation: operation.into(),
            metadata: HashMap::new(),
            error_chain: Vec::new(),
        }
    }
    
    /// Create context with string references.
    pub fn from_str(component: &str, operation: &str) -> Self {
        Self {
            timestamp: SystemTime::now(),
            component: Arc::from(component),
            operation: Arc::from(operation),
            metadata: HashMap::new(),
            error_chain: Vec::new(),
        }
    }
    
    pub fn with_metadata(mut self, key: impl Into<Arc<str>>, value: impl Into<Arc<str>>) -> Self {
        self.metadata.insert(key.into(), value.into());
        self
    }
    
    /// Add metadata with string references.
    pub fn with_metadata_str(mut self, key: &str, value: &str) -> Self {
        self.metadata.insert(Arc::from(key), Arc::from(value));
        self
    }
    
    /// Add metadata to existing context (mutable version).
    pub fn add_metadata(&mut self, key: impl Into<String>, value: impl Into<String>) {
        self.metadata.insert(Arc::from(key.into()), Arc::from(value.into()));
    }
    
    pub fn with_cause(mut self, cause: impl Into<Arc<str>>) -> Self {
        self.error_chain.push(cause.into());
        self
    }
    
    /// Add cause with string reference.
    pub fn with_cause_str(mut self, cause: &str) -> Self {
        self.error_chain.push(Arc::from(cause));
        self
    }
}

/// Comprehensive error types for the Standardize formatter.
#[derive(Debug, Clone, thiserror::Error)]
pub enum StandardizeError {
    /// Configuration-related errors with enhanced context.
    #[error("Configuration error: {message}")]
    Config {
        message: Arc<str>,
        severity: ErrorSeverity,
        category: ErrorCategory,
        context: Option<ErrorContext>,
    },

    /// Parsing errors from tree-sitter with detailed information.
    #[error("Parse error in {file_path}: {message}")]
    Parse {
        file_path: Arc<str>,
        message: Arc<str>,
        line: Option<usize>,
        column: Option<usize>,
        severity: ErrorSeverity,
        category: ErrorCategory,
        context: Option<ErrorContext>,
    },

    /// Formatting errors during AST transformation.
    #[error("Formatting error in {file_path}: {message}")]
    Format {
        file_path: Arc<str>,
        message: Arc<str>,
        severity: ErrorSeverity,
        category: ErrorCategory,
        context: Option<ErrorContext>,
    },

    /// I/O errors when reading or writing files.
    #[error("I/O error: {message}")]
    Io {
        message: Arc<str>,
        source: Option<Arc<std::io::Error>>,
        severity: ErrorSeverity,
        category: ErrorCategory,
        context: Option<ErrorContext>,
    },

    /// Language not supported.
    #[error("Language '{language}' is not supported")]
    UnsupportedLanguage {
        language: Arc<str>,
        available_languages: Vec<Arc<str>>,
        severity: ErrorSeverity,
        category: ErrorCategory,
        context: Option<ErrorContext>,
    },

    /// Plugin-related errors with enhanced debugging.
    #[error("Plugin error: {message}")]
    Plugin {
        message: String,
        plugin_name: Option<String>,
        plugin_version: Option<String>,
        severity: ErrorSeverity,
        category: ErrorCategory,
        context: Option<ErrorContext>,
    },

    /// Internal errors that shouldn't typically occur.
    #[error("Internal error: {message}")]
    Internal {
        message: String,
        severity: ErrorSeverity,
        category: ErrorCategory,
        context: Option<ErrorContext>,
    },

    /// Validation errors with field-specific information.
    #[error("Validation error: {message}")]
    Validation {
        message: String,
        field: Option<String>,
        expected: Option<String>,
        actual: Option<String>,
        severity: ErrorSeverity,
        category: ErrorCategory,
        context: Option<ErrorContext>,
    },

    /// Resource exhaustion errors.
    #[error("Resource error: {message}")]
    Resource {
        message: String,
        resource_type: String,
        current_usage: Option<String>,
        limit: Option<String>,
        severity: ErrorSeverity,
        category: ErrorCategory,
        context: Option<ErrorContext>,
    },

    /// Network or external service errors.
    #[error("Network error: {message}")]
    Network {
        message: String,
        endpoint: Option<String>,
        status_code: Option<u16>,
        retry_after: Option<Duration>,
        severity: ErrorSeverity,
        category: ErrorCategory,
        context: Option<ErrorContext>,
    },

    /// Timeout errors with timing information.
    #[error("Timeout error: {message}")]
    Timeout {
        message: String,
        duration: Duration,
        operation: String,
        severity: ErrorSeverity,
        category: ErrorCategory,
        context: Option<ErrorContext>,
    },

    /// Aggregated errors for batch operations.
    #[error("Multiple errors occurred: {count} errors")]
    Multiple {
        errors: Vec<StandardizeError>,
        count: usize,
        severity: ErrorSeverity,
        context: Option<ErrorContext>,
    },
}

impl StandardizeError {
    /// Get the severity of this error.
    pub fn severity(&self) -> ErrorSeverity {
        match self {
            Self::Config { severity, .. }
            | Self::Parse { severity, .. }
            | Self::Format { severity, .. }
            | Self::Io { severity, .. }
            | Self::UnsupportedLanguage { severity, .. }
            | Self::Plugin { severity, .. }
            | Self::Internal { severity, .. }
            | Self::Validation { severity, .. }
            | Self::Resource { severity, .. }
            | Self::Network { severity, .. }
            | Self::Timeout { severity, .. } => *severity,
            Self::Multiple { severity, .. } => *severity,
        }
    }
    
    /// Get the category of this error.
    pub fn category(&self) -> ErrorCategory {
        match self {
            Self::Config { category, .. }
            | Self::Parse { category, .. }
            | Self::Format { category, .. }
            | Self::Io { category, .. }
            | Self::UnsupportedLanguage { category, .. }
            | Self::Plugin { category, .. }
            | Self::Internal { category, .. }
            | Self::Validation { category, .. }
            | Self::Resource { category, .. }
            | Self::Network { category, .. }
            | Self::Timeout { category, .. } => *category,
            Self::Multiple { .. } => ErrorCategory::System,
        }
    }
    
    /// Check if this error is recoverable (transient).
    pub fn is_recoverable(&self) -> bool {
        matches!(self.category(), ErrorCategory::Transient | ErrorCategory::Resource)
    }
    
    /// Check if this error should trigger a retry.
    pub fn should_retry(&self) -> bool {
        self.is_recoverable() && matches!(self.severity(), ErrorSeverity::Low | ErrorSeverity::Medium)
    }
    
    /// Get the error context if available.
    pub fn context(&self) -> Option<&ErrorContext> {
        match self {
            Self::Config { context, .. }
            | Self::Parse { context, .. }
            | Self::Format { context, .. }
            | Self::Io { context, .. }
            | Self::UnsupportedLanguage { context, .. }
            | Self::Plugin { context, .. }
            | Self::Internal { context, .. }
            | Self::Validation { context, .. }
            | Self::Resource { context, .. }
            | Self::Network { context, .. }
            | Self::Timeout { context, .. }
            | Self::Multiple { context, .. } => context.as_ref(),
        }
    }
    
    /// Get mutable access to the error context.
    pub fn context_mut(&mut self) -> Option<&mut ErrorContext> {
        match self {
            Self::Config { context, .. }
            | Self::Parse { context, .. }
            | Self::Format { context, .. }
            | Self::Io { context, .. }
            | Self::UnsupportedLanguage { context, .. }
            | Self::Plugin { context, .. }
            | Self::Internal { context, .. }
            | Self::Validation { context, .. }
            | Self::Resource { context, .. }
            | Self::Network { context, .. }
            | Self::Timeout { context, .. }
            | Self::Multiple { context, .. } => context.as_mut(),
        }
    }
    
    /// Add metadata to this error, creating context if needed.
    pub fn with_metadata(mut self, key: impl Into<String>, value: impl Into<String>) -> Self {
        let key_str = key.into();
        let value_str = value.into();
        
        // If no context exists, create one
        if self.context().is_none() {
            self = self.with_context(ErrorContext::new("unknown", "unknown"));
        }
        
        // Now add metadata
        if let Some(ctx) = self.context_mut() {
            ctx.add_metadata(key_str, value_str);
        }
        
        self
    }
    
    /// Create a new configuration error.
    pub fn config(message: impl Into<String>) -> Self {
        Self::Config {
            message: Arc::from(message.into()),
            severity: ErrorSeverity::High,
            category: ErrorCategory::Configuration,
            context: None,
        }
    }
    
    /// Create a configuration error with string reference.
    pub fn config_str(message: &str) -> Self {
        Self::Config {
            message: Arc::from(message),
            severity: ErrorSeverity::High,
            category: ErrorCategory::Configuration,
            context: None,
        }
    }
    
    /// Create a configuration error with context.
    pub fn config_with_context(message: impl Into<String>, context: ErrorContext) -> Self {
        Self::Config {
            message: Arc::from(message.into()),
            severity: ErrorSeverity::High,
            category: ErrorCategory::Configuration,
            context: Some(context),
        }
    }

    /// Create a new parsing error.
    pub fn parse(file_path: impl Into<Arc<str>>, message: impl Into<Arc<str>>) -> Self {
        Self::Parse {
            file_path: file_path.into(),
            message: message.into(),
            line: None,
            column: None,
            severity: ErrorSeverity::High,
            category: ErrorCategory::UserInput,
            context: None,
        }
    }
    
    /// Create a parsing error with string references.
    pub fn parse_str(file_path: &str, message: &str) -> Self {
        Self::Parse {
            file_path: Arc::from(file_path),
            message: Arc::from(message),
            line: None,
            column: None,
            severity: ErrorSeverity::High,
            category: ErrorCategory::UserInput,
            context: None,
        }
    }
    
    /// Create a parsing error with position information.
    pub fn parse_with_position(
        file_path: impl Into<String>,
        message: impl Into<String>,
        line: usize,
        column: usize,
    ) -> Self {
        Self::Parse {
            file_path: Arc::from(file_path.into()),
            message: Arc::from(message.into()),
            line: Some(line),
            column: Some(column),
            severity: ErrorSeverity::High,
            category: ErrorCategory::UserInput,
            context: None,
        }
    }

    /// Create a new formatting error.
    pub fn format(file_path: impl Into<String>, message: impl Into<String>) -> Self {
        Self::Format {
            file_path: Arc::from(file_path.into()),
            message: Arc::from(message.into()),
            severity: ErrorSeverity::Medium,
            category: ErrorCategory::Transient,
            context: None,
        }
    }
    
    /// Create an I/O error from std::io::Error.
    pub fn io(error: std::io::Error) -> Self {
        let category = match error.kind() {
            std::io::ErrorKind::NotFound
            | std::io::ErrorKind::PermissionDenied => ErrorCategory::System,
            std::io::ErrorKind::TimedOut
            | std::io::ErrorKind::Interrupted => ErrorCategory::Transient,
            _ => ErrorCategory::Resource,
        };
        
        Self::Io {
            message: error.to_string().into(),
            source: Some(std::sync::Arc::new(error)),
            severity: ErrorSeverity::High,
            category,
            context: None,
        }
    }

    /// Create a new unsupported language error.
    pub fn unsupported_language(language: impl Into<String>) -> Self {
        Self::UnsupportedLanguage {
            language: Arc::from(language.into()),
            available_languages: Vec::new(),
            severity: ErrorSeverity::Medium,
            category: ErrorCategory::Configuration,
            context: None,
        }
    }
    
    /// Create an unsupported language error with available languages list.
    pub fn unsupported_language_with_suggestions(
        language: impl Into<Arc<str>>,
        available: Vec<String>,
    ) -> Self {
        Self::UnsupportedLanguage {
            language: Arc::from(language.into()),
            available_languages: available.into_iter().map(|s| Arc::from(s.into_boxed_str())).collect(),
            severity: ErrorSeverity::Medium,
            category: ErrorCategory::Configuration,
            context: None,
        }
    }

    /// Create a new plugin error.
    pub fn plugin(message: impl Into<String>) -> Self {
        Self::Plugin {
            message: message.into(),
            plugin_name: None,
            plugin_version: None,
            severity: ErrorSeverity::Medium,
            category: ErrorCategory::System,
            context: None,
        }
    }
    
    /// Create a plugin error with plugin information.
    pub fn plugin_with_info(
        message: impl Into<String>,
        plugin_name: impl Into<String>,
        plugin_version: impl Into<String>,
    ) -> Self {
        Self::Plugin {
            message: message.into(),
            plugin_name: Some(plugin_name.into()),
            plugin_version: Some(plugin_version.into()),
            severity: ErrorSeverity::Medium,
            category: ErrorCategory::System,
            context: None,
        }
    }

    /// Create a new internal error.
    pub fn internal(message: impl Into<String>) -> Self {
        Self::Internal {
            message: message.into(),
            severity: ErrorSeverity::Critical,
            category: ErrorCategory::System,
            context: None,
        }
    }

    /// Create a new validation error.
    pub fn validation(message: impl Into<String>) -> Self {
        Self::Validation {
            message: message.into(),
            field: None,
            expected: None,
            actual: None,
            severity: ErrorSeverity::High,
            category: ErrorCategory::UserInput,
            context: None,
        }
    }
    
    /// Create a validation error with field details.
    pub fn validation_with_details(
        message: impl Into<String>,
        field: impl Into<String>,
        expected: impl Into<String>,
        actual: impl Into<String>,
    ) -> Self {
        Self::Validation {
            message: message.into(),
            field: Some(field.into()),
            expected: Some(expected.into()),
            actual: Some(actual.into()),
            severity: ErrorSeverity::High,
            category: ErrorCategory::UserInput,
            context: None,
        }
    }
    
    /// Create a resource error.
    pub fn resource(
        message: impl Into<String>,
        resource_type: impl Into<String>,
    ) -> Self {
        Self::Resource {
            message: message.into(),
            resource_type: resource_type.into(),
            current_usage: None,
            limit: None,
            severity: ErrorSeverity::High,
            category: ErrorCategory::Resource,
            context: None,
        }
    }
    
    /// Create a network error.
    pub fn network(message: impl Into<String>) -> Self {
        Self::Network {
            message: message.into(),
            endpoint: None,
            status_code: None,
            retry_after: None,
            severity: ErrorSeverity::Medium,
            category: ErrorCategory::Transient,
            context: None,
        }
    }
    
    /// Create a timeout error.
    pub fn timeout(
        message: impl Into<String>,
        duration: Duration,
        operation: impl Into<String>,
    ) -> Self {
        Self::Timeout {
            message: message.into(),
            duration,
            operation: operation.into(),
            severity: ErrorSeverity::Medium,
            category: ErrorCategory::Transient,
            context: None,
        }
    }
    
    /// Create a multiple error from a collection of errors.
    pub fn multiple(errors: Vec<StandardizeError>) -> Self {
        let count = errors.len();
        let max_severity = errors
            .iter()
            .map(|e| e.severity())
            .max()
            .unwrap_or(ErrorSeverity::Low);
        
        Self::Multiple {
            errors,
            count,
            severity: max_severity,
            context: None,
        }
    }
    
    /// Add context to any error type.
    pub fn with_context(mut self, context: ErrorContext) -> Self {
        match &mut self {
            Self::Config { context: c, .. }
            | Self::Parse { context: c, .. }
            | Self::Format { context: c, .. }
            | Self::Io { context: c, .. }
            | Self::UnsupportedLanguage { context: c, .. }
            | Self::Plugin { context: c, .. }
            | Self::Internal { context: c, .. }
            | Self::Validation { context: c, .. }
            | Self::Resource { context: c, .. }
            | Self::Network { context: c, .. }
            | Self::Timeout { context: c, .. }
            | Self::Multiple { context: c, .. } => {
                *c = Some(context);
            }
        }
        self
    }
}

/// Recoverable error wrapper for operations that support automatic recovery.
#[derive(Debug)]
pub struct RecoverableError {
    pub error: StandardizeError,
    pub retry_count: usize,
    pub max_retries: usize,
    pub backoff_duration: Duration,
    pub recovery_suggestions: Vec<String>,
    pub last_attempt_time: SystemTime,
}

impl RecoverableError {
    pub fn new(error: StandardizeError, max_retries: usize) -> Self {
        Self {
            error,
            retry_count: 0,
            max_retries,
            backoff_duration: Duration::from_millis(100),
            recovery_suggestions: Vec::new(),
            last_attempt_time: SystemTime::now(),
        }
    }
    
    pub fn can_retry(&self) -> bool {
        self.retry_count < self.max_retries && self.error.should_retry()
    }
    
    pub fn increment_retry(&mut self) {
        self.retry_count += 1;
        // Exponential backoff with jitter
        let base_duration = self.backoff_duration.as_millis() as u64;
        let jitter = base_duration / 10; // 10% jitter
        let new_duration = (base_duration * 2).min(30000); // Max 30 seconds
        self.backoff_duration = Duration::from_millis(new_duration + jitter);
    }
    
    pub fn add_suggestion(&mut self, suggestion: impl Into<String>) {
        self.recovery_suggestions.push(suggestion.into());
    }
}

impl fmt::Display for RecoverableError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}  (retry {}/{})", self.error, self.retry_count, self.max_retries)
    }
}

impl std::error::Error for RecoverableError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        Some(&self.error)
    }
}

/// Extension trait for Result types to provide comprehensive error chain combinators.
pub trait ResultExt<T, E> {
    /// Map an error to a StandardizeError::Config.
    fn map_config_err(self, message: impl Into<String>) -> StandardizeResult<T>;

    /// Map an error to a StandardizeError::Parse.
    fn map_parse_err(self, file_path: impl Into<String>, message: impl Into<String>) -> StandardizeResult<T>;

    /// Map an error to a StandardizeError::Format.
    fn map_format_err(self, file_path: impl Into<String>, message: impl Into<String>) -> StandardizeResult<T>;
    
    /// Map an error to a StandardizeError::Internal.
    fn map_internal_err(self, message: impl Into<String>) -> StandardizeResult<T>;
    
    /// Map an error to a StandardizeError::Resource.
    fn map_resource_err(self, message: impl Into<String>, resource_type: impl Into<String>) -> StandardizeResult<T>;
    
    /// Map an error to a StandardizeError::Network.
    fn map_network_err(self, message: impl Into<String>) -> StandardizeResult<T>;
    
    /// Map an error to a StandardizeError::Timeout.
    fn map_timeout_err(self, message: impl Into<String>, duration: Duration, operation: impl Into<String>) -> StandardizeResult<T>;
    
    /// Map an error to a StandardizeError::Validation.
    fn map_validation_err(self, message: impl Into<String>) -> StandardizeResult<T>;
    
    /// Map an error to a StandardizeError::Plugin.
    fn map_plugin_err(self, message: impl Into<String>) -> StandardizeResult<T>;
    
    /// Convert to a recoverable error for retry handling.
    fn make_recoverable(self, max_retries: usize) -> RecoverableResult<T>;
    
    /// Add context to any error.
    fn with_error_context(self, context: ErrorContext) -> StandardizeResult<T>;
    
    /// Add contextual error information with lazy evaluation.
    fn with_context<F>(self, f: F) -> StandardizeResult<T>
    where
        F: FnOnce() -> ErrorContext;
    
    /// Add contextual error information with component and operation.
    fn with_component_context(self, component: impl Into<String>, operation: impl Into<String>) -> StandardizeResult<T>;
    
    /// Chain an additional error message to the error chain.
    fn chain_err<F>(self, f: F) -> StandardizeResult<T>
    where
        F: FnOnce(&E) -> String;
    
    /// Add metadata to the error context.
    fn with_metadata(self, key: impl Into<String>, value: impl Into<String>) -> StandardizeResult<T>;
    
    /// Inspect the error without changing it (useful for logging).
    fn inspect_err<F>(self, f: F) -> StandardizeResult<T>
    where
        F: FnOnce(&E);
    
    /// Inspect the error with context information.
    fn inspect_err_with_context<F>(self, component: impl Into<String>, f: F) -> StandardizeResult<T>
    where
        F: FnOnce(&E, &str);
    
    /// Convert any Result to StandardizeResult with automatic error conversion.
    fn into_standardize_err(self) -> StandardizeResult<T>;
    
    /// Retry the operation using a closure that can be retried.
    fn retry_on_error<F>(self, max_retries: usize, retry_delay: Duration, operation: F) -> StandardizeResult<T>
    where
        F: FnMut() -> Result<T, E>;
    
    /// Transform error based on its properties with fallback.
    fn transform_err<F>(self, transformer: F) -> StandardizeResult<T>
    where
        F: FnOnce(E) -> StandardizeError;
    
    /// Add operation timing context to errors.
    fn with_timing_context(self, operation: impl Into<String>, start_time: std::time::Instant) -> StandardizeResult<T>;
    
    /// Create a recoverable operation that can be retried with circuit breaker.
    fn with_circuit_breaker(self, circuit_breaker: &recovery::CircuitBreakerStrategy) -> StandardizeResult<T>;
    
    /// Handle errors gracefully with a fallback value.
    fn or_else_with_fallback<F>(self, fallback: F) -> StandardizeResult<T>
    where
        F: FnOnce(E) -> StandardizeResult<T>;
    
    /// Convert error to multiple error format for batch operations.
    fn into_multiple_error(self) -> StandardizeResult<T>;
}


/// Implementation for StandardizeResult to add recovery functionality.
impl<T> ResultExt<T, StandardizeError> for StandardizeResult<T> {
    fn map_config_err(self, message: impl Into<String>) -> StandardizeResult<T> {
        self.map_err(|e| match e {
            StandardizeError::Config { .. } => e,
            _ => StandardizeError::config(message),
        })
    }

    fn map_parse_err(self, file_path: impl Into<String>, message: impl Into<String>) -> StandardizeResult<T> {
        self.map_err(|e| match e {
            StandardizeError::Parse { .. } => e,
            _ => StandardizeError::parse(file_path.into(), message.into()),
        })
    }

    fn map_format_err(self, file_path: impl Into<String>, message: impl Into<String>) -> StandardizeResult<T> {
        self.map_err(|e| match e {
            StandardizeError::Format { .. } => e,
            _ => StandardizeError::format(file_path, message),
        })
    }
    
    fn map_internal_err(self, message: impl Into<String>) -> StandardizeResult<T> {
        self.map_err(|e| match e {
            StandardizeError::Internal { .. } => e,
            _ => StandardizeError::internal(message),
        })
    }
    
    fn map_resource_err(self, message: impl Into<String>, resource_type: impl Into<String>) -> StandardizeResult<T> {
        self.map_err(|e| match e {
            StandardizeError::Resource { .. } => e,
            _ => StandardizeError::resource(message, resource_type),
        })
    }
    
    fn map_network_err(self, message: impl Into<String>) -> StandardizeResult<T> {
        self.map_err(|e| match e {
            StandardizeError::Network { .. } => e,
            _ => StandardizeError::network(message),
        })
    }
    
    fn map_timeout_err(self, message: impl Into<String>, duration: Duration, operation: impl Into<String>) -> StandardizeResult<T> {
        self.map_err(|e| match e {
            StandardizeError::Timeout { .. } => e,
            _ => StandardizeError::timeout(message, duration, operation),
        })
    }
    
    fn map_validation_err(self, message: impl Into<String>) -> StandardizeResult<T> {
        self.map_err(|e| match e {
            StandardizeError::Validation { .. } => e,
            _ => StandardizeError::validation(message),
        })
    }
    
    fn map_plugin_err(self, message: impl Into<String>) -> StandardizeResult<T> {
        self.map_err(|e| match e {
            StandardizeError::Plugin { .. } => e,
            _ => StandardizeError::plugin(message),
        })
    }
    
    fn make_recoverable(self, max_retries: usize) -> RecoverableResult<T> {
        match self {
            Ok(value) => Ok(value),
            Err(error) => Err(RecoverableError::new(error, max_retries)),
        }
    }
    
    fn with_error_context(self, context: ErrorContext) -> StandardizeResult<T> {
        self.map_err(|error| error.with_context(context))
    }
    
    fn with_context<F>(self, f: F) -> StandardizeResult<T>
    where
        F: FnOnce() -> ErrorContext,
    {
        self.map_err(|error| error.with_context(f()))
    }
    
    fn with_component_context(self, component: impl Into<String>, operation: impl Into<String>) -> StandardizeResult<T> {
        self.with_context(|| ErrorContext::new(component.into(), operation.into()))
    }
    
    fn chain_err<F>(self, f: F) -> StandardizeResult<T>
    where
        F: FnOnce(&StandardizeError) -> String,
    {
        self.map_err(|e| {
            let cause = f(&e);
            match e.context() {
                Some(context) => {
                    let mut new_context = context.clone();
                    new_context.error_chain.push(cause.into());
                    e.with_context(new_context)
                }
                None => {
                    let context = ErrorContext {
                        timestamp: SystemTime::now(),
                        component: "unknown".to_string().into(),
                        operation: "unknown".to_string().into(),
                        metadata: HashMap::new(),
                        error_chain: vec![cause.into()],
                    };
                    e.with_context(context)
                }
            }
        })
    }
    
    fn with_metadata(self, key: impl Into<String>, value: impl Into<String>) -> StandardizeResult<T> {
        self.map_err(|e| {
            let mut context = e.context().cloned().unwrap_or_else(|| ErrorContext::new("unknown", "unknown"));
            context.metadata.insert(key.into().into(), value.into().into());
            e.with_context(context)
        })
    }
    
    fn inspect_err<F>(self, f: F) -> StandardizeResult<T>
    where
        F: FnOnce(&StandardizeError),
    {
        self.map_err(|e| {
            f(&e);
            e
        })
    }
    
    fn inspect_err_with_context<F>(self, component: impl Into<String>, f: F) -> StandardizeResult<T>
    where
        F: FnOnce(&StandardizeError, &str),
    {
        let comp = component.into();
        self.map_err(|e| {
            f(&e, &comp);
            e
        })
    }
    
    fn into_standardize_err(self) -> StandardizeResult<T> {
        self
    }
    
    fn retry_on_error<F>(self, max_retries: usize, retry_delay: Duration, mut operation: F) -> StandardizeResult<T>
    where
        F: FnMut() -> Result<T, StandardizeError>,
    {
        match self {
            Ok(value) => Ok(value),
            Err(original_error) => {
                let mut attempts = 0;
                let mut last_error = original_error;
                
                while attempts < max_retries && last_error.should_retry() {
                    std::thread::sleep(retry_delay);
                    attempts += 1;
                    
                    match operation() {
                        Ok(value) => return Ok(value),
                        Err(e) => last_error = e,
                    }
                }
                
                Err(last_error)
            }
        }
    }
    
    fn transform_err<F>(self, transformer: F) -> StandardizeResult<T>
    where
        F: FnOnce(StandardizeError) -> StandardizeError,
    {
        self.map_err(transformer)
    }
    
    fn with_timing_context(self, operation: impl Into<String>, start_time: std::time::Instant) -> StandardizeResult<T> {
        let op = operation.into();
        let elapsed = start_time.elapsed();
        self.with_metadata("operation", op)
            .with_metadata("elapsed_ms", elapsed.as_millis().to_string())
    }
    
    fn with_circuit_breaker(self, _circuit_breaker: &recovery::CircuitBreakerStrategy) -> StandardizeResult<T> {
        // Circuit breaker implementation would be more complex in practice
        self
    }
    
    fn or_else_with_fallback<F>(self, fallback: F) -> StandardizeResult<T>
    where
        F: FnOnce(StandardizeError) -> StandardizeResult<T>,
    {
        self.or_else(fallback)
    }
    
    fn into_multiple_error(self) -> StandardizeResult<T> {
        match self {
            Ok(value) => Ok(value),
            Err(e) => Err(StandardizeError::multiple(vec![e])),
        }
    }
}

/// Implementation for std::io::Result to provide error chain combinators.
impl<T> ResultExt<T, std::io::Error> for std::io::Result<T> {
    fn map_config_err(self, message: impl Into<String>) -> StandardizeResult<T> {
        self.map_err(|_| StandardizeError::config(message))
    }

    fn map_parse_err(self, file_path: impl Into<String>, message: impl Into<String>) -> StandardizeResult<T> {
        self.map_err(|_| StandardizeError::parse(file_path.into(), message.into()))
    }

    fn map_format_err(self, file_path: impl Into<String>, message: impl Into<String>) -> StandardizeResult<T> {
        self.map_err(|_| StandardizeError::format(file_path, message))
    }
    
    fn map_internal_err(self, message: impl Into<String>) -> StandardizeResult<T> {
        self.map_err(|_| StandardizeError::internal(message))
    }
    
    fn map_resource_err(self, message: impl Into<String>, resource_type: impl Into<String>) -> StandardizeResult<T> {
        self.map_err(|_| StandardizeError::resource(message, resource_type))
    }
    
    fn map_network_err(self, message: impl Into<String>) -> StandardizeResult<T> {
        self.map_err(|_| StandardizeError::network(message))
    }
    
    fn map_timeout_err(self, message: impl Into<String>, duration: Duration, operation: impl Into<String>) -> StandardizeResult<T> {
        self.map_err(|_| StandardizeError::timeout(message, duration, operation))
    }
    
    fn map_validation_err(self, message: impl Into<String>) -> StandardizeResult<T> {
        self.map_err(|_| StandardizeError::validation(message))
    }
    
    fn map_plugin_err(self, message: impl Into<String>) -> StandardizeResult<T> {
        self.map_err(|_| StandardizeError::plugin(message))
    }
    
    fn make_recoverable(self, max_retries: usize) -> RecoverableResult<T> {
        match self {
            Ok(value) => Ok(value),
            Err(error) => Err(RecoverableError::new(StandardizeError::io(error), max_retries)),
        }
    }
    
    fn with_error_context(self, context: ErrorContext) -> StandardizeResult<T> {
        self.map_err(|e| StandardizeError::io(e).with_context(context))
    }
    
    fn with_context<F>(self, f: F) -> StandardizeResult<T>
    where
        F: FnOnce() -> ErrorContext,
    {
        self.map_err(|e| StandardizeError::io(e).with_context(f()))
    }
    
    fn with_component_context(self, component: impl Into<String>, operation: impl Into<String>) -> StandardizeResult<T> {
        self.with_context(|| ErrorContext::new(component.into(), operation.into()))
    }
    
    fn chain_err<F>(self, f: F) -> StandardizeResult<T>
    where
        F: FnOnce(&std::io::Error) -> String,
    {
        self.map_err(|e| {
            let cause = f(&e);
            let context = ErrorContext {
                timestamp: SystemTime::now(),
                component: "io".to_string().into(),
                operation: "file_operation".to_string().into(),
                metadata: HashMap::new(),
                error_chain: vec![cause.into()],
            };
            StandardizeError::io(e).with_context(context)
        })
    }
    
    fn with_metadata(self, key: impl Into<String>, value: impl Into<String>) -> StandardizeResult<T> {
        self.map_err(|e| {
            let mut context = ErrorContext::new("io", "file_operation");
            context.metadata.insert(key.into().into(), value.into().into());
            StandardizeError::io(e).with_context(context)
        })
    }
    
    fn inspect_err<F>(self, f: F) -> StandardizeResult<T>
    where
        F: FnOnce(&std::io::Error),
    {
        self.map_err(|e| {
            f(&e);
            StandardizeError::io(e)
        })
    }
    
    fn inspect_err_with_context<F>(self, component: impl Into<String>, f: F) -> StandardizeResult<T>
    where
        F: FnOnce(&std::io::Error, &str),
    {
        let comp = component.into();
        self.map_err(|e| {
            f(&e, &comp);
            StandardizeError::io(e)
        })
    }
    
    fn into_standardize_err(self) -> StandardizeResult<T> {
        self.map_err(StandardizeError::io)
    }
    
    fn retry_on_error<F>(self, max_retries: usize, retry_delay: Duration, mut operation: F) -> StandardizeResult<T>
    where
        F: FnMut() -> Result<T, std::io::Error>,
    {
        match self {
            Ok(value) => Ok(value),
            Err(original_error) => {
                let mut attempts = 0;
                let mut last_error = StandardizeError::io(original_error);
                
                while attempts < max_retries && last_error.should_retry() {
                    std::thread::sleep(retry_delay);
                    attempts += 1;
                    
                    match operation() {
                        Ok(value) => return Ok(value),
                        Err(e) => last_error = StandardizeError::io(e),
                    }
                }
                
                Err(last_error)
            }
        }
    }
    
    fn transform_err<F>(self, transformer: F) -> StandardizeResult<T>
    where
        F: FnOnce(std::io::Error) -> StandardizeError,
    {
        self.map_err(transformer)
    }
    
    fn with_timing_context(self, operation: impl Into<String>, start_time: std::time::Instant) -> StandardizeResult<T> {
        let op = operation.into();
        let elapsed = start_time.elapsed();
        self.with_metadata("operation", op)
            .with_metadata("elapsed_ms", elapsed.as_millis().to_string())
    }
    
    fn with_circuit_breaker(self, _circuit_breaker: &recovery::CircuitBreakerStrategy) -> StandardizeResult<T> {
        self.into_standardize_err()
    }
    
    fn or_else_with_fallback<F>(self, fallback: F) -> StandardizeResult<T>
    where
        F: FnOnce(std::io::Error) -> StandardizeResult<T>,
    {
        match self {
            Ok(value) => Ok(value),
            Err(e) => fallback(e),
        }
    }
    
    fn into_multiple_error(self) -> StandardizeResult<T> {
        match self {
            Ok(value) => Ok(value),
            Err(e) => Err(StandardizeError::multiple(vec![StandardizeError::io(e)])),
        }
    }
}

// Generic implementation removed to avoid trait conflicts with StandardizeError

/// Extension trait for Option types to provide error combinators.
pub trait OptionExt<T> {
    /// Convert None to a configuration error.
    fn ok_or_config_err(self, message: impl Into<String>) -> StandardizeResult<T>;
    
    /// Convert None to a parse error.
    fn ok_or_parse_err(self, file_path: impl Into<String>, message: impl Into<String>) -> StandardizeResult<T>;
    
    /// Convert None to a format error.
    fn ok_or_format_err(self, file_path: impl Into<String>, message: impl Into<String>) -> StandardizeResult<T>;
    
    /// Convert None to an internal error.
    fn ok_or_internal_err(self, message: impl Into<String>) -> StandardizeResult<T>;
    
    /// Convert None to a validation error.
    fn ok_or_validation_err(self, message: impl Into<String>) -> StandardizeResult<T>;
    
    /// Convert None to an error with context.
    fn ok_or_err_with_context(self, error: StandardizeError, context: ErrorContext) -> StandardizeResult<T>;
    
    /// Convert None to an error with component context.
    fn ok_or_err_with_component_context(
        self, 
        error: StandardizeError, 
        component: impl Into<String>, 
        operation: impl Into<String>
    ) -> StandardizeResult<T>;
    
    /// Inspect the None case without changing it.
    fn inspect_none<F>(self, f: F) -> Option<T>
    where
        F: FnOnce();
}

impl<T> OptionExt<T> for Option<T> {
    fn ok_or_config_err(self, message: impl Into<String>) -> StandardizeResult<T> {
        self.ok_or_else(|| StandardizeError::config(message))
    }
    
    fn ok_or_parse_err(self, file_path: impl Into<String>, message: impl Into<String>) -> StandardizeResult<T> {
        self.ok_or_else(|| StandardizeError::parse(file_path.into(), message.into()))
    }
    
    fn ok_or_format_err(self, file_path: impl Into<String>, message: impl Into<String>) -> StandardizeResult<T> {
        self.ok_or_else(|| StandardizeError::format(file_path, message))
    }
    
    fn ok_or_internal_err(self, message: impl Into<String>) -> StandardizeResult<T> {
        self.ok_or_else(|| StandardizeError::internal(message))
    }
    
    fn ok_or_validation_err(self, message: impl Into<String>) -> StandardizeResult<T> {
        self.ok_or_else(|| StandardizeError::validation(message))
    }
    
    fn ok_or_err_with_context(self, error: StandardizeError, context: ErrorContext) -> StandardizeResult<T> {
        self.ok_or_else(|| error.with_context(context))
    }
    
    fn ok_or_err_with_component_context(
        self, 
        error: StandardizeError, 
        component: impl Into<String>, 
        operation: impl Into<String>
    ) -> StandardizeResult<T> {
        self.ok_or_else(|| error.with_context(ErrorContext::new(component.into(), operation.into())))
    }
    
    fn inspect_none<F>(self, f: F) -> Option<T>
    where
        F: FnOnce(),
    {
        if self.is_none() {
            f();
        }
        self
    }
}

/// Convert std::io::Error to StandardizeError automatically.
impl From<std::io::Error> for StandardizeError {
    fn from(error: std::io::Error) -> Self {
        Self::io(error)
    }
}

/// Convert CacheError to StandardizeError automatically.
impl From<CacheError> for StandardizeError {
    fn from(error: CacheError) -> Self {
        match error {
            CacheError::Storage(msg) => Self::internal(format!("Cache storage error: {}", msg)),
            CacheError::Serialization(msg) => Self::internal(format!("Cache serialization error: {}", msg)),
            CacheError::Deserialization(msg) => Self::internal(format!("Cache deserialization error: {}", msg)),
            CacheError::KeyNotFound(msg) => Self::internal(format!("Cache key not found: {}", msg)),
            CacheError::EntryExpired(msg) => Self::internal(format!("Cache entry expired: {}", msg)),
            CacheError::CacheFull => Self::resource("Cache full, eviction failed", "cache"),
            CacheError::InvalidConfig(msg) => Self::config(format!("Invalid cache config: {}", msg)),
            CacheError::Compression(msg) => Self::internal(format!("Cache compression error: {}", msg)),
            CacheError::Io(io_err) => Self::Io {
                message: format!("Cache I/O error: {}", io_err).into(),
                source: Some(io_err),
                severity: ErrorSeverity::High,
                category: ErrorCategory::Io,
                context: None,
            },
            CacheError::Validation(msg) => Self::validation(msg),
        }
    }
}

/// Convert notify::Error to StandardizeError automatically.
impl From<notify::Error> for StandardizeError {
    fn from(error: notify::Error) -> Self {
        Self::Internal {
            message: format!("File watcher error: {}", error),
            severity: ErrorSeverity::Medium,
            category: ErrorCategory::System,
            context: None,
        }
    }
}

/// ResultExt implementation for CacheError.
impl<T> ResultExt<T, CacheError> for Result<T, CacheError> {
    fn map_config_err(self, message: impl Into<String>) -> StandardizeResult<T> {
        self.map_err(|_| StandardizeError::config(message))
    }

    fn map_parse_err(self, file_path: impl Into<String>, message: impl Into<String>) -> StandardizeResult<T> {
        self.map_err(|_| StandardizeError::parse(file_path.into(), message.into()))
    }

    fn map_format_err(self, file_path: impl Into<String>, message: impl Into<String>) -> StandardizeResult<T> {
        self.map_err(|_| StandardizeError::format(file_path, message))
    }
    
    fn map_internal_err(self, message: impl Into<String>) -> StandardizeResult<T> {
        self.map_err(|_| StandardizeError::internal(message))
    }
    
    fn map_resource_err(self, message: impl Into<String>, resource_type: impl Into<String>) -> StandardizeResult<T> {
        self.map_err(|_| StandardizeError::resource(message, resource_type))
    }
    
    fn map_network_err(self, message: impl Into<String>) -> StandardizeResult<T> {
        self.map_err(|_| StandardizeError::network(message))
    }
    
    fn map_timeout_err(self, message: impl Into<String>, duration: Duration, operation: impl Into<String>) -> StandardizeResult<T> {
        self.map_err(|_| StandardizeError::timeout(message, duration, operation))
    }
    
    fn map_validation_err(self, message: impl Into<String>) -> StandardizeResult<T> {
        self.map_err(|_| StandardizeError::validation(message))
    }
    
    fn map_plugin_err(self, message: impl Into<String>) -> StandardizeResult<T> {
        self.map_err(|_| StandardizeError::internal(format!("Plugin error: {}", message.into())))
    }
    
    fn make_recoverable(self, max_retries: usize) -> RecoverableResult<T> {
        self.map_err(|e| RecoverableError {
            error: StandardizeError::from(e),
            retry_count: 0,
            max_retries,
            backoff_duration: Duration::from_millis(100),
            recovery_suggestions: Vec::new(),
            last_attempt_time: std::time::SystemTime::now(),
        })
    }
    
    fn with_error_context(self, context: ErrorContext) -> StandardizeResult<T> {
        self.map_err(|e| StandardizeError::from(e).with_context(context))
    }
    
    fn with_context<F>(self, f: F) -> StandardizeResult<T>
    where
        F: FnOnce() -> ErrorContext,
    {
        self.map_err(|error| StandardizeError::from(error).with_context(f()))
    }
    
    fn with_timing_context(self, operation: impl Into<String>, start_time: std::time::Instant) -> StandardizeResult<T> {
        let elapsed = start_time.elapsed();
        self.map_err(|e| {
            let mut error = StandardizeError::from(e);
            if let Some(ctx) = error.context_mut() {
                ctx.add_metadata("operation".to_string(), operation.into());
                ctx.add_metadata("duration_ms".to_string(), elapsed.as_millis().to_string());
            }
            error
        })
    }
    
    fn with_circuit_breaker(self, _circuit_breaker: &recovery::CircuitBreakerStrategy) -> StandardizeResult<T> {
        // Simple implementation - could be enhanced
        self.map_err(|e| {
            let mut error = StandardizeError::from(e);
            if let Some(ctx) = error.context_mut() {
                ctx.add_metadata("circuit_breaker".to_string(), "triggered".to_string());
            }
            error
        })
    }
    
    fn or_else_with_fallback<F>(self, fallback: F) -> StandardizeResult<T>
    where
        F: FnOnce(CacheError) -> StandardizeResult<T>,
    {
        self.or_else(fallback)
    }
    
    fn into_multiple_error(self) -> StandardizeResult<T> {
        self.map_err(|e| StandardizeError::from(e))
    }
    
    fn with_component_context(self, component: impl Into<String>, operation: impl Into<String>) -> StandardizeResult<T> {
        self.with_context(|| ErrorContext::new(component.into(), operation.into()))
    }
    
    fn chain_err<F>(self, f: F) -> StandardizeResult<T>
    where
        F: FnOnce(&CacheError) -> String,
    {
        self.map_err(|e| {
            let cause = f(&e);
            let mut error = StandardizeError::from(e);
            if let Some(ctx) = error.context_mut() {
                ctx.add_metadata("chained_cause".to_string(), cause);
            }
            error
        })
    }
    
    fn with_metadata(self, key: impl Into<String>, value: impl Into<String>) -> StandardizeResult<T> {
        self.map_err(|e| {
            let mut error = StandardizeError::from(e);
            if let Some(ctx) = error.context_mut() {
                ctx.add_metadata(key.into(), value.into());
            }
            error
        })
    }
    
    fn inspect_err<F>(self, f: F) -> StandardizeResult<T>
    where
        F: FnOnce(&CacheError),
    {
        self.map_err(|e| {
            f(&e);
            StandardizeError::from(e)
        })
    }
    
    fn inspect_err_with_context<F>(self, component: impl Into<String>, f: F) -> StandardizeResult<T>
    where
        F: FnOnce(&CacheError, &str),
    {
        let comp = component.into();
        self.map_err(|e| {
            f(&e, &comp);
            StandardizeError::from(e)
        })
    }
    
    fn into_standardize_err(self) -> StandardizeResult<T> {
        self.map_err(StandardizeError::from)
    }
    
    fn retry_on_error<F>(self, max_retries: usize, retry_delay: Duration, mut operation: F) -> StandardizeResult<T>
    where
        F: FnMut() -> Result<T, CacheError>,
    {
        match self {
            Ok(value) => Ok(value),
            Err(original_error) => {
                let mut attempts = 0;
                let mut last_error = StandardizeError::from(original_error);
                
                while attempts < max_retries && last_error.should_retry() {
                    std::thread::sleep(retry_delay);
                    attempts += 1;
                    
                    match operation() {
                        Ok(value) => return Ok(value),
                        Err(e) => last_error = StandardizeError::from(e),
                    }
                }
                
                Err(last_error)
            }
        }
    }
    
    fn transform_err<F>(self, transformer: F) -> StandardizeResult<T>
    where
        F: FnOnce(CacheError) -> StandardizeError,
    {
        self.map_err(transformer)
    }
}

/// ResultExt implementation for toml::de::Error to support config parsing.
impl<T> ResultExt<T, toml::de::Error> for Result<T, toml::de::Error> {
    fn map_config_err(self, message: impl Into<String>) -> StandardizeResult<T> {
        self.map_err(|_| StandardizeError::config(message))
    }

    fn map_parse_err(self, file_path: impl Into<String>, message: impl Into<String>) -> StandardizeResult<T> {
        self.map_err(|_| StandardizeError::parse(file_path.into(), message.into()))
    }

    fn map_format_err(self, file_path: impl Into<String>, message: impl Into<String>) -> StandardizeResult<T> {
        self.map_err(|_| StandardizeError::format(file_path, message))
    }
    
    fn map_internal_err(self, message: impl Into<String>) -> StandardizeResult<T> {
        self.map_err(|_| StandardizeError::internal(message))
    }
    
    fn map_resource_err(self, message: impl Into<String>, resource_type: impl Into<String>) -> StandardizeResult<T> {
        self.map_err(|_| StandardizeError::resource(message, resource_type))
    }
    
    fn map_network_err(self, message: impl Into<String>) -> StandardizeResult<T> {
        self.map_err(|_| StandardizeError::network(message))
    }
    
    fn map_timeout_err(self, message: impl Into<String>, duration: Duration, operation: impl Into<String>) -> StandardizeResult<T> {
        self.map_err(|_| StandardizeError::timeout(message, duration, operation))
    }
    
    fn map_validation_err(self, message: impl Into<String>) -> StandardizeResult<T> {
        self.map_err(|_| StandardizeError::validation(message))
    }
    
    fn map_plugin_err(self, message: impl Into<String>) -> StandardizeResult<T> {
        self.map_err(|_| StandardizeError::internal(format!("Plugin error: {}", message.into())))
    }
    
    fn make_recoverable(self, max_retries: usize) -> RecoverableResult<T> {
        self.map_err(|e| RecoverableError {
            error: StandardizeError::config(format!("TOML error: {}", e)),
            retry_count: 0,
            max_retries,
            backoff_duration: Duration::from_millis(100),
            recovery_suggestions: Vec::new(),
            last_attempt_time: std::time::SystemTime::now(),
        })
    }
    
    fn with_error_context(self, context: ErrorContext) -> StandardizeResult<T> {
        self.map_err(|e| StandardizeError::config(format!("TOML error: {}", e)).with_context(context))
    }
    
    fn with_context<F>(self, f: F) -> StandardizeResult<T>
    where
        F: FnOnce() -> ErrorContext,
    {
        self.map_err(|e| StandardizeError::config(format!("TOML error: {}", e)).with_context(f()))
    }
    
    fn with_component_context(self, component: impl Into<String>, operation: impl Into<String>) -> StandardizeResult<T> {
        self.with_context(|| ErrorContext::new(component.into(), operation.into()))
    }
    
    fn chain_err<F>(self, f: F) -> StandardizeResult<T>
    where
        F: FnOnce(&toml::de::Error) -> String,
    {
        self.map_err(|e| {
            let cause = f(&e);
            let mut error = StandardizeError::config(format!("TOML error: {}", e));
            if let Some(ctx) = error.context_mut() {
                ctx.add_metadata("chained_cause".to_string(), cause);
            }
            error
        })
    }
    
    fn with_metadata(self, key: impl Into<String>, value: impl Into<String>) -> StandardizeResult<T> {
        self.map_err(|e| {
            let mut error = StandardizeError::config(format!("TOML error: {}", e));
            if let Some(ctx) = error.context_mut() {
                ctx.add_metadata(key.into(), value.into());
            }
            error
        })
    }
    
    fn inspect_err<F>(self, f: F) -> StandardizeResult<T>
    where
        F: FnOnce(&toml::de::Error),
    {
        self.map_err(|e| {
            f(&e);
            StandardizeError::config(format!("TOML error: {}", e))
        })
    }
    
    fn inspect_err_with_context<F>(self, component: impl Into<String>, f: F) -> StandardizeResult<T>
    where
        F: FnOnce(&toml::de::Error, &str),
    {
        let comp = component.into();
        self.map_err(|e| {
            f(&e, &comp);
            StandardizeError::config(format!("TOML error: {}", e))
        })
    }
    
    fn into_standardize_err(self) -> StandardizeResult<T> {
        self.map_err(|e| StandardizeError::config(format!("TOML error: {}", e)))
    }
    
    fn retry_on_error<F>(self, max_retries: usize, retry_delay: Duration, mut operation: F) -> StandardizeResult<T>
    where
        F: FnMut() -> Result<T, toml::de::Error>,
    {
        match self {
            Ok(value) => Ok(value),
            Err(original_error) => {
                let mut attempts = 0;
                let mut last_error = StandardizeError::config(format!("TOML error: {}", original_error));
                
                while attempts < max_retries && last_error.should_retry() {
                    std::thread::sleep(retry_delay);
                    attempts += 1;
                    
                    match operation() {
                        Ok(value) => return Ok(value),
                        Err(e) => last_error = StandardizeError::config(format!("TOML error: {}", e)),
                    }
                }
                
                Err(last_error)
            }
        }
    }
    
    fn transform_err<F>(self, transformer: F) -> StandardizeResult<T>
    where
        F: FnOnce(toml::de::Error) -> StandardizeError,
    {
        self.map_err(transformer)
    }
    
    fn with_timing_context(self, operation: impl Into<String>, start_time: std::time::Instant) -> StandardizeResult<T> {
        let elapsed = start_time.elapsed();
        self.map_err(|e| {
            let mut error = StandardizeError::config(format!("TOML error: {}", e));
            if let Some(ctx) = error.context_mut() {
                ctx.add_metadata("operation".to_string(), operation.into());
                ctx.add_metadata("duration_ms".to_string(), elapsed.as_millis().to_string());
            }
            error
        })
    }
    
    fn with_circuit_breaker(self, _circuit_breaker: &recovery::CircuitBreakerStrategy) -> StandardizeResult<T> {
        self.map_err(|e| StandardizeError::config(format!("TOML error: {}", e)))
    }
    
    fn or_else_with_fallback<F>(self, fallback: F) -> StandardizeResult<T>
    where
        F: FnOnce(toml::de::Error) -> StandardizeResult<T>,
    {
        self.or_else(fallback)
    }
    
    fn into_multiple_error(self) -> StandardizeResult<T> {
        self.map_err(|e| StandardizeError::config(format!("TOML error: {}", e)))
    }
}