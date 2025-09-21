//! Error reporting and monitoring system.
//!
//! This module provides comprehensive error reporting capabilities:
//! - Structured error logging with contextual information
//! - Error metrics collection and aggregation
//! - Error notification and alerting
//! - Error trend analysis and reporting

use super::{StandardizeError, ErrorSeverity, ErrorCategory, ErrorContext};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, RwLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tracing::{debug, warn, error};

/// Error report containing detailed information about an error occurrence.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ErrorReport {
    /// Unique identifier for this error occurrence
    pub id: String,
    /// Timestamp when the error occurred
    pub timestamp: u64,
    /// The error that occurred
    pub error_type: String,
    /// Error message
    pub message: String,
    /// Error severity level
    pub severity: ErrorSeverity,
    /// Error category
    pub category: ErrorCategory,
    /// Contextual information
    pub context: Option<ErrorContext>,
    /// Stack trace if available
    pub stack_trace: Option<String>,
    /// Additional metadata
    pub metadata: HashMap<String, String>,
    /// Environment information
    pub environment: EnvironmentInfo,
}

/// Environment information for error reports.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EnvironmentInfo {
    /// Operating system
    pub os: String,
    /// System architecture
    pub arch: String,
    /// Application version
    pub version: String,
    /// Working directory
    pub working_dir: Option<String>,
    /// Environment variables (filtered)
    pub env_vars: HashMap<String, String>,
}

impl Default for EnvironmentInfo {
    fn default() -> Self {
        let mut env_vars = HashMap::new();
        
        // Only include safe environment variables
        for (key, value) in std::env::vars() {
            if key.starts_with("STANDARDIZE_") || key == "PATH" || key == "HOME" {
                env_vars.insert(key, value);
            }
        }
        
        Self {
            os: std::env::consts::OS.to_string(),
            arch: std::env::consts::ARCH.to_string(),
            version: env!("CARGO_PKG_VERSION").to_string(),
            working_dir: std::env::current_dir().ok().map(|p| p.display().to_string()),
            env_vars,
        }
    }
}

/// Error metrics for monitoring and analysis.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ErrorMetrics {
    /// Total number of errors
    pub total_errors: usize,
    /// Errors by severity
    pub errors_by_severity: HashMap<ErrorSeverity, usize>,
    /// Errors by category
    pub errors_by_category: HashMap<ErrorCategory, usize>,
    /// Error rates over time
    pub error_rates: Vec<ErrorRatePoint>,
    /// Most common error types
    pub top_errors: Vec<ErrorFrequency>,
    /// Error trends
    pub trends: ErrorTrends,
}

/// Point in time error rate measurement.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ErrorRatePoint {
    pub timestamp: u64,
    pub count: usize,
    pub rate_per_minute: f64,
}

/// Error frequency information.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ErrorFrequency {
    pub error_type: String,
    pub count: usize,
    pub percentage: f64,
}

/// Error trend analysis.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ErrorTrends {
    /// Whether error rate is increasing
    pub increasing: bool,
    /// Percentage change in error rate
    pub change_percentage: f64,
    /// Time period for trend analysis
    pub analysis_period: Duration,
}

/// Error reporter interface following the Observer pattern.
pub trait ErrorReporter: Send + Sync {
    /// Report an error occurrence.
    fn report_error(&self, error: &StandardizeError);
    
    /// Get error metrics.
    fn get_metrics(&self) -> ErrorMetrics;
    
    /// Clear accumulated metrics.
    fn clear_metrics(&self);
    
    /// Get the name of this reporter.
    fn name(&self) -> &'static str;
}

/// Console error reporter that outputs errors to the console.
pub struct ConsoleErrorReporter {
    show_context: bool,
    show_stack_trace: bool,
    min_severity: ErrorSeverity,
}

impl ConsoleErrorReporter {
    pub fn new() -> Self {
        Self {
            show_context: true,
            show_stack_trace: false,
            min_severity: ErrorSeverity::Low,
        }
    }
    
    pub fn with_min_severity(mut self, severity: ErrorSeverity) -> Self {
        self.min_severity = severity;
        self
    }
    
    pub fn with_context(mut self, show: bool) -> Self {
        self.show_context = show;
        self
    }
    
    pub fn with_stack_trace(mut self, show: bool) -> Self {
        self.show_stack_trace = show;
        self
    }
    
    fn format_error(&self, error: &StandardizeError) -> String {
        let mut output = Vec::new();
        
        // Error header
        output.push(format!("[{}] {}", error.severity().name(), error));
        
        // Context information
        if self.show_context {
            if let Some(context) = error.context() {
                output.push(format!("  Component: {}", context.component));
                output.push(format!("  Operation: {}", context.operation));
                
                if !context.metadata.is_empty() {
                    output.push("  Metadata:".to_string());
                    for (key, value) in &context.metadata {
                        output.push(format!("    {}: {}", key, value));
                    }
                }
                
                if !context.error_chain.is_empty() {
                    output.push("  Error chain:".to_string());
                    for (i, cause) in context.error_chain.iter().enumerate() {
                        output.push(format!("    {}: {}", i + 1, cause));
                    }
                }
            }
        }
        
        output.join("\n")
    }
}

impl ErrorReporter for ConsoleErrorReporter {
    fn report_error(&self, error: &StandardizeError) {
        if error.severity() < self.min_severity {
            return;
        }
        
        let formatted = self.format_error(error);
        
        match error.severity() {
            ErrorSeverity::Low => debug!("{}", formatted),
            ErrorSeverity::Medium => warn!("{}", formatted),
            ErrorSeverity::High => error!("{}", formatted),
            ErrorSeverity::Critical => {
                error!("CRITICAL ERROR: {}", formatted);
                eprintln!("CRITICAL ERROR: {}", formatted);
            }
        }
    }
    
    fn get_metrics(&self) -> ErrorMetrics {
        // Console reporter doesn't collect metrics
        ErrorMetrics::empty()
    }
    
    fn clear_metrics(&self) {
        // Nothing to clear
    }
    
    fn name(&self) -> &'static str {
        "ConsoleErrorReporter"
    }
}

/// Metrics-collecting error reporter that tracks error statistics.
pub struct MetricsErrorReporter {
    metrics: Arc<RwLock<ErrorMetricsCollector>>,
}

impl MetricsErrorReporter {
    pub fn new() -> Self {
        Self {
            metrics: Arc::new(RwLock::new(ErrorMetricsCollector::new())),
        }
    }
}

impl ErrorReporter for MetricsErrorReporter {
    fn report_error(&self, error: &StandardizeError) {
        if let Ok(mut collector) = self.metrics.write() {
            collector.record_error(error);
        }
    }
    
    fn get_metrics(&self) -> ErrorMetrics {
        if let Ok(collector) = self.metrics.read() {
            collector.generate_metrics()
        } else {
            ErrorMetrics::empty()
        }
    }
    
    fn clear_metrics(&self) {
        if let Ok(mut collector) = self.metrics.write() {
            collector.clear();
        }
    }
    
    fn name(&self) -> &'static str {
        "MetricsErrorReporter"
    }
}

/// Internal metrics collector.
struct ErrorMetricsCollector {
    total_errors: usize,
    errors_by_severity: HashMap<ErrorSeverity, usize>,
    errors_by_category: HashMap<ErrorCategory, usize>,
    error_history: VecDeque<(Instant, String)>,
    error_counts: HashMap<String, usize>,
    max_history_size: usize,
    analysis_window: Duration,
}

impl ErrorMetricsCollector {
    fn new() -> Self {
        Self {
            total_errors: 0,
            errors_by_severity: HashMap::new(),
            errors_by_category: HashMap::new(),
            error_history: VecDeque::new(),
            error_counts: HashMap::new(),
            max_history_size: 10000,
            analysis_window: Duration::from_secs(3600), // 60 minutes
        }
    }
    
    fn record_error(&mut self, error: &StandardizeError) {
        self.total_errors += 1;
        
        // Count by severity
        *self.errors_by_severity.entry(error.severity()).or_insert(0) += 1;
        
        // Count by category
        *self.errors_by_category.entry(error.category()).or_insert(0) += 1;
        
        // Record in history
        let error_type = format!("{:?}", error).split('(').next().unwrap_or("Unknown").to_string();
        self.error_history.push_back((Instant::now(), error_type.clone()));
        
        // Limit history size
        while self.error_history.len() > self.max_history_size {
            self.error_history.pop_front();
        }
        
        // Count error types
        *self.error_counts.entry(error_type).or_insert(0) += 1;
    }
    
    fn generate_metrics(&self) -> ErrorMetrics {
        let now = Instant::now();
        let cutoff = now - self.analysis_window;
        
        // Calculate error rates
        let recent_errors: Vec<_> = self.error_history
            .iter()
            .filter(|(timestamp, _)| *timestamp >= cutoff)
            .collect();
        
        let mut error_rates = Vec::new();
        let mut window_start = cutoff;
        let window_size = Duration::from_secs(300); // 5 minutes
        
        while window_start < now {
            let window_end = window_start + window_size;
            let count = recent_errors
                .iter()
                .filter(|(timestamp, _)| *timestamp >= window_start && *timestamp < window_end)
                .count();
            
            let rate_per_minute = count as f64 / window_size.as_secs_f64() * 60.0;
            
            error_rates.push(ErrorRatePoint {
                timestamp: window_start.elapsed().as_secs(),
                count,
                rate_per_minute,
            });
            
            window_start = window_end;
        }
        
        // Calculate top errors
        let mut top_errors: Vec<_> = self.error_counts
            .iter()
            .map(|(error_type, count)| {
                let percentage = (*count as f64 / self.total_errors as f64) * 100.0;
                ErrorFrequency {
                    error_type: error_type.clone(),
                    count: *count,
                    percentage,
                }
            })
            .collect();
        
        top_errors.sort_by(|a, b| b.count.cmp(&a.count));
        top_errors.truncate(10);
        
        // Calculate trends
        let trends = self.calculate_trends(&error_rates);
        
        ErrorMetrics {
            total_errors: self.total_errors,
            errors_by_severity: self.errors_by_severity.clone(),
            errors_by_category: self.errors_by_category.clone(),
            error_rates,
            top_errors,
            trends,
        }
    }
    
    fn calculate_trends(&self, error_rates: &[ErrorRatePoint]) -> ErrorTrends {
        if error_rates.len() < 2 {
            return ErrorTrends {
                increasing: false,
                change_percentage: 0.0,
                analysis_period: self.analysis_window,
            };
        }
        
        // Simple trend calculation - compare first and last periods
        let first_rate = error_rates.first().unwrap().rate_per_minute;
        let last_rate = error_rates.last().unwrap().rate_per_minute;
        
        let change_percentage = if first_rate > 0.0 {
            ((last_rate - first_rate) / first_rate) * 100.0
        } else if last_rate > 0.0 {
            100.0
        } else {
            0.0
        };
        
        ErrorTrends {
            increasing: change_percentage > 5.0, // Consider 5% increase as trending up
            change_percentage,
            analysis_period: self.analysis_window,
        }
    }
    
    fn clear(&mut self) {
        self.total_errors = 0;
        self.errors_by_severity.clear();
        self.errors_by_category.clear();
        self.error_history.clear();
        self.error_counts.clear();
    }
}

/// Composite error reporter that delegates to multiple reporters.
pub struct CompositeErrorReporter {
    reporters: Vec<Arc<dyn ErrorReporter>>,
}

impl CompositeErrorReporter {
    pub fn new() -> Self {
        Self {
            reporters: Vec::new(),
        }
    }
    
    pub fn add_reporter<R: ErrorReporter + 'static>(&mut self, reporter: R) {
        self.reporters.push(Arc::new(reporter));
    }
    
    pub fn get_reporter_names(&self) -> Vec<&'static str> {
        self.reporters.iter().map(|r| r.name()).collect()
    }
}

impl ErrorReporter for CompositeErrorReporter {
    fn report_error(&self, error: &StandardizeError) {
        for reporter in &self.reporters {
            reporter.report_error(error);
        }
    }
    
    fn get_metrics(&self) -> ErrorMetrics {
        // Combine metrics from all reporters (simplified implementation)
        for reporter in &self.reporters {
            let metrics = reporter.get_metrics();
            if metrics.total_errors > 0 {
                return metrics;
            }
        }
        ErrorMetrics::empty()
    }
    
    fn clear_metrics(&self) {
        for reporter in &self.reporters {
            reporter.clear_metrics();
        }
    }
    
    fn name(&self) -> &'static str {
        "CompositeErrorReporter"
    }
}

/// Global error reporting manager.
pub struct ErrorReportingManager {
    reporter: Arc<dyn ErrorReporter>,
}

impl ErrorReportingManager {
    pub fn new<R: ErrorReporter + 'static>(reporter: R) -> Self {
        Self {
            reporter: Arc::new(reporter),
        }
    }
    
    pub fn report(&self, error: &StandardizeError) {
        self.reporter.report_error(error);
    }
    
    pub fn get_metrics(&self) -> ErrorMetrics {
        self.reporter.get_metrics()
    }
    
    pub fn clear_metrics(&self) {
        self.reporter.clear_metrics();
    }
}

impl Default for ErrorReportingManager {
    fn default() -> Self {
        let mut composite = CompositeErrorReporter::new();
        composite.add_reporter(ConsoleErrorReporter::new());
        composite.add_reporter(MetricsErrorReporter::new());
        
        Self::new(composite)
    }
}

impl ErrorMetrics {
    pub fn empty() -> Self {
        Self {
            total_errors: 0,
            errors_by_severity: HashMap::new(),
            errors_by_category: HashMap::new(),
            error_rates: Vec::new(),
            top_errors: Vec::new(),
            trends: ErrorTrends {
                increasing: false,
                change_percentage: 0.0,
                analysis_period: Duration::from_secs(0),
            },
        }
    }
    
    /// Print a formatted metrics report.
    pub fn print_report(&self) {
        println!("Error Metrics Report");
        println!("==================");
        println!("Total Errors: {}", self.total_errors);
        
        if !self.errors_by_severity.is_empty() {
            println!("\nErrors by Severity:");
            for (severity, count) in &self.errors_by_severity {
                let percentage = (*count as f64 / self.total_errors as f64) * 100.0;
                println!("  {:?}: {} ({:.1}%)", severity, count, percentage);
            }
        }
        
        if !self.errors_by_category.is_empty() {
            println!("\nErrors by Category:");
            for (category, count) in &self.errors_by_category {
                let percentage = (*count as f64 / self.total_errors as f64) * 100.0;
                println!("  {:?}: {} ({:.1}%)", category, count, percentage);
            }
        }
        
        if !self.top_errors.is_empty() {
            println!("\nTop Error Types:");
            for error_freq in &self.top_errors {
                println!("  {}: {} ({:.1}%)", error_freq.error_type, error_freq.count, error_freq.percentage);
            }
        }
        
        println!("\nTrends:");
        if self.trends.increasing {
            println!("  ⚠️  Error rate is increasing by {:.1}%", self.trends.change_percentage);
        } else {
            println!("  ✅ Error rate is stable or decreasing");
        }
    }
}

impl ErrorSeverity {
    pub fn name(self) -> &'static str {
        match self {
            Self::Low => "LOW",
            Self::Medium => "MEDIUM", 
            Self::High => "HIGH",
            Self::Critical => "CRITICAL",
        }
    }
}

/// Helper trait for creating error reports.
pub trait ErrorReporting {
    /// Convert to an error report.
    fn to_report(&self) -> ErrorReport;
}

impl ErrorReporting for StandardizeError {
    fn to_report(&self) -> ErrorReport {
        let id = format!("{:x}", fastrand::u64(..));
        let timestamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        
        let error_type = format!("{:?}", self).split('(').next().unwrap_or("Unknown").to_string();
        
        let mut metadata = HashMap::new();
        match self {
            Self::Parse { file_path, line, column, .. } => {
                metadata.insert("file_path".to_string(), file_path.to_string());
                if let Some(line) = line {
                    metadata.insert("line".to_string(), line.to_string());
                }
                if let Some(column) = column {
                    metadata.insert("column".to_string(), column.to_string());
                }
            }
            Self::Plugin { plugin_name, plugin_version, .. } => {
                if let Some(name) = plugin_name {
                    metadata.insert("plugin_name".to_string(), name.to_string());
                }
                if let Some(version) = plugin_version {
                    metadata.insert("plugin_version".to_string(), version.to_string());
                }
            }
            Self::Network { endpoint, status_code, .. } => {
                if let Some(endpoint) = endpoint {
                    metadata.insert("endpoint".to_string(), endpoint.to_string());
                }
                if let Some(status) = status_code {
                    metadata.insert("status_code".to_string(), status.to_string());
                }
            }
            _ => {}
        }
        
        ErrorReport {
            id,
            timestamp,
            error_type,
            message: self.to_string(),
            severity: self.severity(),
            category: self.category(),
            context: self.context().cloned(),
            stack_trace: None, // Could be enhanced with backtrace
            metadata,
            environment: EnvironmentInfo::default(),
        }
    }
}
