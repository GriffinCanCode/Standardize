//! Core engine for the Standardize formatter.

use crate::{
    config::{Config, ConfigManager},
    error::{
        StandardizeError, StandardizeResult, ErrorContext,
        RecoveryManager, with_recovery, ErrorReportingManager, ResultExt, OptionExt,
    },
    formatting::{FormatOptions, FormatterRegistry},
    hashing::{HashingManager, HashUseCase},
    parser::{LanguageId, ParserFactory, ParsedSource    },
    utils::{
        caching::{
            manager::FormattedCodeCacheManager,
            specialized::UnifiedCacheCoordinator,
        },
        language_detection::SherlockLanguageDetector,
    },
};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tokio::fs;
use tokio::task::JoinSet;
use tracing::{debug, info, warn};

/// Result of a formatting operation.
/// Optimized with smart pointers for efficient memory usage.
#[derive(Debug, Clone)]
pub struct FormatResult {
    /// The file path that was processed.
    pub file_path: Arc<str>,
    
    /// Whether the file was actually changed.
    pub changed: bool,
    
    /// The formatted content (if changed).
    pub formatted_content: Option<String>,
    
    /// Any warnings or issues encountered.
    pub warnings: Vec<Arc<str>>,
    
    /// Processing time in milliseconds.
    pub processing_time: u64,
}

/// The main formatting engine for Standardize.
pub struct StandardizeEngine {
    config: Arc<Config>,
    parser_factory: Arc<ParserFactory>,
    formatter_registry: Arc<FormatterRegistry>,
    hashing_manager: Arc<HashingManager>,
    cache_manager: Option<Arc<FormattedCodeCacheManager>>,
    unified_cache: Option<Arc<UnifiedCacheCoordinator>>,
    recovery_manager: Arc<RecoveryManager>,
    error_reporter: Arc<ErrorReportingManager>,
    language_detector: Arc<SherlockLanguageDetector>,
}

impl StandardizeEngine {
    /// Create a new formatting engine with the given configuration.
    pub fn new(config: Config) -> StandardizeResult<Self> {
        let parser_factory = Arc::new(ParserFactory::new());
        let formatter_registry = Arc::new(FormatterRegistry::new());
        let hashing_manager = Arc::new(HashingManager::new());
        let recovery_manager = Arc::new(RecoveryManager::default());
        let error_reporter = Arc::new(ErrorReportingManager::default());
        let language_detector = Arc::new(SherlockLanguageDetector::new());
        
        // Cache will be initialized lazily due to async requirements
        let cache_manager = None;

        Ok(Self {
            config: Arc::new(config),
            parser_factory,
            formatter_registry,
            hashing_manager,
            cache_manager,
            unified_cache: None,
            recovery_manager,
            error_reporter,
            language_detector,
        })
    }

    /// Create a new engine from a configuration manager.
    pub fn from_config_manager(config_manager: &ConfigManager) -> StandardizeResult<Self> {
        Self::new(config_manager.config().clone())
    }

    /// Initialize the cache system asynchronously
    pub async fn initialize_cache(&mut self) -> StandardizeResult<()> {
        if !self.config.general.enable_cache.unwrap_or(true) {
            return Ok(());
        }

        let cache_dir = self.determine_cache_directory();
        let enable_persistent = self.config.general.persistent_cache.unwrap_or(false);

        self.initialize_formatted_code_cache(&cache_dir, enable_persistent).await?;
        self.initialize_unified_cache(&cache_dir, enable_persistent).await?;

        Ok(())
    }

    /// Determine the cache directory to use
    fn determine_cache_directory(&self) -> Option<std::path::PathBuf> {
        // For now, disable cache directory config, use system cache dir
        dirs::cache_dir().map(|d| d.join("standardize"))
    }

    /// Initialize the formatted code cache
    async fn initialize_formatted_code_cache(
        &mut self,
        cache_dir: &Option<std::path::PathBuf>,
        enable_persistent: bool,
    ) -> StandardizeResult<()> {
        if self.cache_manager.is_some() {
            return Ok(());
        }

        let result = FormattedCodeCacheManager::for_formatted_code(
            cache_dir.clone(),
            enable_persistent,
        ).await
        .with_component_context("StandardizeEngine", "cache_initialization")
        .with_metadata("cache_type", "formatted_code")
        .with_metadata("persistent", enable_persistent.to_string());

        match result {
            Ok(cache) => {
                self.cache_manager = Some(Arc::new(cache));
                info!("Formatted code cache initialized successfully");
            }
            Err(e) => {
                warn!("Formatted code cache initialization failed: {}", e);
                let error = StandardizeError::resource(
                    "Failed to initialize formatted code cache, continuing without cache",
                    "cache_manager"
                );
                self.error_reporter.report(&error);
            }
        }

        Ok(())
    }

    /// Initialize the unified specialized cache
    async fn initialize_unified_cache(
        &mut self,
        cache_dir: &Option<std::path::PathBuf>,
        enable_persistent: bool,
    ) -> StandardizeResult<()> {
        if self.unified_cache.is_some() {
            return Ok(());
        }

        let result = UnifiedCacheCoordinator::new(cache_dir.clone(), enable_persistent).await
            .with_component_context("StandardizeEngine", "unified_cache_initialization")
            .with_metadata("cache_type", "unified_specialized")
            .with_metadata("persistent", enable_persistent.to_string());

        match result {
            Ok(unified) => {
                self.unified_cache = Some(Arc::new(unified));
                info!("Unified specialized cache system initialized successfully");
            }
            Err(e) => {
                warn!("Unified cache initialization failed: {}", e);
                let error = StandardizeError::resource(
                    "Failed to initialize unified cache, continuing with limited caching",
                    "unified_cache"
                );
                self.error_reporter.report(&error);
            }
        }

        Ok(())
    }

    /// Check formatted code cache and return result if valid cache hit found.
    async fn check_formatted_cache(&self, file_path: &str) -> StandardizeResult<Option<FormatResult>> {
        let cache_manager = match &self.cache_manager {
            Some(manager) => manager,
            None => return Ok(None),
        };
        
        let file_path_buf = std::path::PathBuf::from(file_path);
        let config_hash = self.compute_config_hash();
        
        let cached_code = match cache_manager.get_formatted_code(&file_path_buf, &config_hash).await {
            Ok(Some(cached)) => cached,
            Ok(None) => {
                debug!("Cache miss for file: {}", file_path);
                return Ok(None);
            }
            Err(e) => {
                warn!("Cache error for file {}: {}", file_path, e);
                return Ok(None);
            }
        };

        let file_metadata = fs::metadata(file_path).await?;
        let file_mtime = file_metadata.modified().unwrap_or(std::time::UNIX_EPOCH);
        
        if cached_code.file_mtime != file_mtime {
            debug!("Cache entry outdated for file: {}", file_path);
            return Ok(None);
        }

        debug!("Cache hit for file: {}", file_path);
        Ok(Some(FormatResult {
            file_path: Arc::from(file_path),
            changed: cached_code.was_changed(),
            formatted_content: cached_code.was_changed().then(|| cached_code.formatted_content),
            warnings: cached_code.warnings.into_iter().map(|w| Arc::from(w.into_boxed_str())).collect(),
            processing_time: cached_code.processing_time,
        }))
    }

    /// Compute configuration hash for cache validation.
    fn compute_config_hash(&self) -> String {
        use std::hash::{Hash, Hasher};
        use std::collections::hash_map::DefaultHasher;
        
        let mut hasher = DefaultHasher::new();
        let mut keys: Vec<_> = self.config.languages.keys().collect();
        keys.sort_unstable();
        
        for key in keys {
            key.hash(&mut hasher);
            self.config.languages[key].hash(&mut hasher);
        }
        
        hasher.finish().to_string()
    }

    /// Check parsed source cache and return cached result if available.
    #[allow(dead_code)]
    async fn check_parsed_cache(&self, file_path: &str, content: &str) -> Option<ParsedSource> {
        let parsed_cache = self.unified_cache.as_ref()?.parsed_source.as_ref()?;
        
        let content_hash = self.hashing_manager.hash_content(content, HashUseCase::ContentChange);
        
        match parsed_cache.get_parsed_source(&Path::new(file_path), content, content_hash).await {
            Ok(Some(cached)) => {
                debug!("Parse cache hit for file: {file_path}");
                // Convert ParsedSourceCache back to ParsedSource
                match cached.to_parsed_source() {
                    Ok(parsed) => Some(parsed),
                    Err(e) => {
                        warn!("Failed to convert cached ParsedSource: {}", e);
                        None
                    }
                }
            }
            Ok(None) => {
                debug!("Parse cache miss for file: {file_path}");
                None
            }
            Err(e) => {
                warn!("Parse cache error for file {file_path}: {e}");
                None
            }
        }
    }

    /// Cache formatted result for future use.
    async fn cache_formatted_result(
        &self, 
        file_path: &str, 
        content: &str, 
        formatted_content: &str, 
        language_id: LanguageId, 
        start_time: &std::time::Instant
    ) {
        let Some(ref cache_manager) = self.cache_manager else {
            return;
        };

        let file_path_buf = std::path::PathBuf::from(file_path);
        let config_hash = self.compute_config_hash();
        let _file_mtime = self.get_file_mtime(file_path).await;
        let processing_time_ms = start_time.elapsed().as_millis() as u64;

        match cache_manager.cache_formatted_code(
            file_path_buf,
            content.to_string(),
            formatted_content.to_string(),
            config_hash,
            language_id.to_string(),
            processing_time_ms,
        ).await {
            Ok(()) => debug!("Cached formatted result for {}", file_path),
            Err(e) => warn!("Failed to cache formatted result for {}: {}", file_path, e),
        }
    }

    /// Get file modification time with fallbacks.
    async fn get_file_mtime(&self, file_path: &str) -> std::time::SystemTime {
        let get_metadata = || async {
            fs::metadata(file_path).await
                .or_else(|_| std::fs::metadata(file_path))
        };

        match get_metadata().await {
            Ok(metadata) => metadata.modified().unwrap_or(std::time::UNIX_EPOCH),
            Err(e) => {
                warn!("Failed to get file metadata for {}: {}", file_path, e);
                std::time::UNIX_EPOCH
            }
        }
    }

    /// Determine language from file path using sherlock-io with error reporting.
    fn determine_language(
        &self, 
        file_path: &str, 
        content: Option<&str>,
        context: &ErrorContext, 
        error_reporter: &Arc<ErrorReportingManager>
    ) -> StandardizeResult<LanguageId> {
        // Use sherlock-io language detector for enhanced detection
        self.language_detector
            .detect_language(file_path, content)
            .with_component_context("StandardizeEngine", "language_detection")
            .with_metadata("file_path", file_path)
            .with_metadata("file_extension", Path::new(file_path)
                .extension()
                .and_then(|ext| ext.to_str())
                .unwrap_or("unknown"))
            .inspect_err(|e| {
                debug!("Sherlock detection failed for {}: {}", file_path, e);
                error_reporter.report(&e);
            })
            .or_else(|_| {
                // Fallback to simple extension-based detection if sherlock fails
                debug!("Falling back to extension-based detection for: {}", file_path);
                LanguageId::from_path(file_path)
                    .ok_or_validation_err(format!("Unable to determine language for file: {}", file_path))
                    .with_component_context("StandardizeEngine", "fallback_language_detection")
                    .with_metadata("file_path", file_path)
            })
            .map_err(|_| {
                let extension = Path::new(file_path)
                    .extension()
                    .and_then(|ext| ext.to_str())
                    .unwrap_or("unknown");
                
                let supported_langs: Vec<String> = self.supported_languages()
                    .into_iter()
                    .map(|l| l.to_string())
                    .collect();
                
                StandardizeError::unsupported_language_with_suggestions(
                    extension.to_string(),
                    supported_langs
                ).with_context(context.clone())
            })
    }

    /// Validate if the language is enabled and return early result if disabled.
    fn validate_language_enabled(
        &self, 
        language_id: LanguageId, 
        file_path: &str, 
        start_time: &std::time::Instant
    ) -> Option<FormatResult> {
        let lang_config = self.config.languages.get(language_id.as_str())?;
        
        if lang_config.enabled {
            return None;
        }

        Some(FormatResult {
            file_path: Arc::from(file_path),
            changed: false,
            formatted_content: None,
            warnings: vec![Arc::from(format!("Language {language_id} is disabled").into_boxed_str())],
            processing_time: start_time.elapsed().as_millis() as u64,
        })
    }

    /// Handle individual format task result and update collections.
    async fn handle_format_result(
        &self,
        result: Result<StandardizeResult<FormatResult>, tokio::task::JoinError>,
        results: &mut Vec<FormatResult>,
        errors: &mut Vec<StandardizeError>,
        context: &ErrorContext,
    ) {
        match result {
            Ok(Ok(format_result)) => {
                results.push(format_result);
            }
            Ok(Err(e)) => {
                self.handle_format_error(e, results, errors);
            }
            Err(join_error) => {
                self.handle_join_error(join_error, errors, context);
            }
        }
    }

    /// Handle formatting errors
    fn handle_format_error(
        &self,
        error: StandardizeError,
        results: &mut Vec<FormatResult>,
        errors: &mut Vec<StandardizeError>,
    ) {
        self.error_reporter.report(&error);
        errors.push(error.clone());
        
        results.push(FormatResult {
            file_path: Arc::from("unknown"),
            changed: false,
            formatted_content: None,
            warnings: vec![Arc::from(format!("Error: {error}").into_boxed_str())],
            processing_time: 0,
        });
    }

    /// Handle task join errors
    fn handle_join_error(
        &self,
        join_error: tokio::task::JoinError,
        errors: &mut Vec<StandardizeError>,
        context: &ErrorContext,
    ) {
        let task_error = StandardizeError::internal(
            format!("Task execution failed: {join_error}")
        ).with_context(context.clone());
        
        self.error_reporter.report(&task_error);
        errors.push(task_error);
        warn!("Task failed: {join_error}");
    }

    /// Report aggregated errors if any exist.
    fn report_aggregated_errors(&self, errors: Vec<StandardizeError>, context: &ErrorContext) {
        if !errors.is_empty() {
            let multiple_error = StandardizeError::multiple(errors)
                .with_context(context.clone());
            self.error_reporter.report(&multiple_error);
        }
    }

    /// Format a single file with enhanced error handling and recovery.
    pub async fn format_file(&self, file_path: &str) -> StandardizeResult<FormatResult> {
        let start_time = std::time::Instant::now();
        let context = ErrorContext::new("StandardizeEngine", "format_file")
            .with_metadata("file_path", file_path);
        
        debug!("Starting to format file: {}", file_path);
        
        // Read file content
        let content = self.read_file_with_recovery(file_path).await?;
        
        // Determine and validate language (pass content for sherlock analysis)
        let language_id = self.determine_language(file_path, Some(&content), &context, &self.error_reporter)?;
        
        if let Some(early_result) = self.validate_language_enabled(language_id, file_path, &start_time) {
            return Ok(early_result);
        }

        // Check caches before processing
        if let Some(cached_result) = self.check_formatted_cache(file_path).await? {
            return Ok(cached_result);
        }

        // Parse source code
        let (parsing_result, parse_duration) = self.parse_source_code(file_path, &content, language_id).await?;
        
        // Cache parsing result
        self.cache_parsing_result(file_path, &parsing_result, &content, parse_duration).await;

        // Check for parse errors and collect warnings
        let warnings = self.collect_parse_warnings(&parsing_result, file_path, &context);

        // Format the code
        let formatted_content = self.format_parsed_source(
            &parsing_result, language_id, file_path
        ).await?;
        
        let changed = formatted_content != content;
        self.log_formatting_result(file_path, changed);

        // Cache the formatted result
        self.cache_formatted_result(file_path, &content, &formatted_content, language_id, &start_time).await;

        Ok(FormatResult {
            file_path: Arc::from(file_path),
            changed,
            formatted_content: if changed { Some(formatted_content) } else { None },
            warnings,
            processing_time: start_time.elapsed().as_millis() as u64,
        })
    }

    /// Read file content with recovery mechanism
    async fn read_file_with_recovery(&self, file_path: &str) -> StandardizeResult<String> {
        let error_reporter = Arc::clone(&self.error_reporter);
        
        with_recovery(
            || async {
                fs::read_to_string(file_path).await
                    .with_component_context("StandardizeEngine", "file_reading")
                    .with_metadata("file_path", file_path)
                    .chain_err(|_| format!("Failed to read file content: {}", file_path))
                    .inspect_err(|e| error_reporter.report(e))
            },
            &self.recovery_manager
        ).await
    }

    /// Parse source code with recovery and timing
    async fn parse_source_code(
        &self,
        file_path: &str,
        content: &str,
        language_id: LanguageId,
    ) -> StandardizeResult<(ParsedSource, std::time::Duration)> {
        let parse_start = std::time::Instant::now();
        let error_reporter = Arc::clone(&self.error_reporter);
        
        let parsing_result = with_recovery(
            || async {
                let mut parser = self.parser_factory.create_parser(language_id)
                    .with_component_context("StandardizeEngine", "parser_creation")
                    .with_metadata("language", language_id.as_str())
                    .chain_err(|_| format!("Failed to create parser for language: {}", language_id))?;
                    
                let tree = parser.parse(content, None)
                    .with_component_context("StandardizeEngine", "source_parsing")
                    .with_metadata("file_path", file_path)
                    .with_metadata("language", language_id.as_str())
                    .chain_err(|_| format!("Failed to parse source code in file: {}", file_path))
                    .inspect_err(|e| error_reporter.report(e))?;
                
                Ok(ParsedSource::with_owned_source(
                    tree,
                    content.to_owned(),
                    language_id,
                    Some(file_path.to_owned()),
                ))
            },
            &self.recovery_manager
        ).await?;
        
        let parse_duration = parse_start.elapsed();
        Ok((parsing_result, parse_duration))
    }

    /// Cache parsing result if unified cache is available
    async fn cache_parsing_result(
        &self,
        file_path: &str,
        parsing_result: &ParsedSource,
        content: &str,
        parse_duration: std::time::Duration,
    ) {
        let Some(unified_cache) = &self.unified_cache else {
            return;
        };
        
        let Some(parsed_cache) = &unified_cache.parsed_source else {
            return;
        };
        
        let content_hash = self.hashing_manager.hash_content(content, HashUseCase::ContentChange);
        
        match parsed_cache.cache_parsed_source(
            PathBuf::from(file_path),
            parsing_result,
            content_hash,
            parse_duration.as_millis() as u64,
        ).await {
            Ok(()) => debug!("Cached parsing result for {}", file_path),
            Err(e) => warn!("Failed to cache parsing result for {}: {}", file_path, e),
        }
    }

    /// Collect warnings from parse errors
    fn collect_parse_warnings(
        &self,
        parsing_result: &ParsedSource,
        file_path: &str,
        context: &ErrorContext,
    ) -> Vec<Arc<str>> {
        if !parsing_result.has_errors() {
            return Vec::new();
        }
        
        let errors = parsing_result.get_errors();
        let error_count = errors.len();
        
        let parse_error = StandardizeError::parse(
            file_path,
            format!("Source code contains {error_count} parse errors")
        ).with_context(
            context.clone().with_metadata("parse_error_count", error_count.to_string())
        );
        
        self.error_reporter.report(&parse_error);
        warn!("Parse errors found in {}: {error_count} errors", file_path);
        
        vec![Arc::from(format!("File has {error_count} parse errors").into_boxed_str())]
    }

    /// Format parsed source code
    async fn format_parsed_source(
        &self,
        parsing_result: &ParsedSource,
        language_id: LanguageId,
        file_path: &str,
    ) -> StandardizeResult<String> {
        let formatter = self.get_formatter_with_error_handling(language_id, file_path)?;
        let format_options = FormatOptions::from_config(&self.config, language_id);
        let error_reporter = Arc::clone(&self.error_reporter);

        with_recovery(
            || async {
                formatter.format(parsing_result, &format_options)
                    .with_component_context("StandardizeEngine", "code_formatting")
                    .with_metadata("file_path", file_path)
                    .with_metadata("language", language_id.as_str())
                    .with_metadata("formatter", formatter.language_id().to_string())
                    .chain_err(|_| format!("Failed to format code in file: {}", file_path))
                    .inspect_err(|e| error_reporter.report(e))
            },
            &self.recovery_manager
        ).await
    }

    /// Get formatter with comprehensive error handling
    fn get_formatter_with_error_handling(
        &self,
        language_id: LanguageId,
        file_path: &str,
    ) -> StandardizeResult<Arc<dyn crate::formatting::Formatter>> {
        let context = ErrorContext::new("StandardizeEngine", "formatter_lookup")
            .with_metadata("language", language_id.as_str())
            .with_metadata("file_path", file_path);

        self.formatter_registry.get_formatter(language_id)
            .ok_or_validation_err(format!("No formatter available for language: {}", language_id))
            .inspect_err(|e| self.error_reporter.report(e))
            .transform_err(|_| {
                StandardizeError::unsupported_language_with_suggestions(
                    language_id.to_string(),
                    self.supported_languages().into_iter().map(|l| l.to_string()).collect()
                ).with_context(context)
            })
    }

    /// Log formatting result
    fn log_formatting_result(&self, file_path: &str, changed: bool) {
        if changed {
            info!("File {} was formatted", file_path);
        } else {
            debug!("File {} was already properly formatted", file_path);
        }
    }

    /// Format multiple files in parallel with comprehensive error handling.
    pub async fn format_files(&self, file_paths: Vec<String>) -> StandardizeResult<Vec<FormatResult>> {
        if file_paths.is_empty() {
            return Ok(Vec::new());
        }

        let context = ErrorContext::new("StandardizeEngine", "format_files")
            .with_metadata("file_count", file_paths.len().to_string());
        
        let worker_count = self.determine_worker_count();
        info!("Formatting {} files with {} workers", file_paths.len(), worker_count);

        let (results, errors) = self.spawn_and_collect_format_tasks(file_paths, &context).await;
        
        self.report_aggregated_errors(errors, &context);
        Ok(results)
    }

    /// Determine the optimal number of parallel workers
    fn determine_worker_count(&self) -> usize {
        self.config.general.parallel_workers
            .unwrap_or_else(|| std::thread::available_parallelism().map(|p| p.get()).unwrap_or(4))
    }

    /// Spawn format tasks and collect results
    async fn spawn_and_collect_format_tasks(
        &self,
        file_paths: Vec<String>,
        context: &ErrorContext,
    ) -> (Vec<FormatResult>, Vec<StandardizeError>) {
        let mut join_set = JoinSet::new();
        let file_count = file_paths.len();

        // Spawn tasks for each file
        for file_path in file_paths {
            let engine = self.clone();
            join_set.spawn(async move {
                engine.format_file(&file_path).await
            });
        }

        // Collect results with error aggregation
        let mut results = Vec::with_capacity(file_count);
        let mut errors = Vec::new();
        
        while let Some(result) = join_set.join_next().await {
            self.handle_format_result(result, &mut results, &mut errors, context).await;
        }

        (results, errors)
    }

    /// Check if files are properly formatted without making changes.
    pub async fn check_files(&self, file_paths: Vec<String>) -> StandardizeResult<Vec<FormatResult>> {
        // For check mode, we format but don't return the content
        let results = self.format_files(file_paths).await?;
        
        Ok(results.into_iter().map(|mut result| {
            // Clear the formatted content for check mode
            result.formatted_content = None;
            result
        }).collect())
    }

    /// Write formatted content back to files.
    pub async fn write_files(&self, results: Vec<FormatResult>) -> StandardizeResult<()> {
        let mut join_set = JoinSet::new();

        for result in results {
            if result.changed {
                if let Some(formatted_content) = result.formatted_content {
                    let file_path = result.file_path.clone();
                    join_set.spawn(async move {
                        fs::write(file_path.as_ref(), formatted_content).await
                            .map_err(|e| StandardizeError::io(e))
                    });
                }
            }
        }

        // Wait for all write operations to complete
        while let Some(result) = join_set.join_next().await {
            match result {
                Ok(write_result) => write_result?,
                Err(e) => warn!("Write task failed: {}", e),
            }
        }

        Ok(())
    }

    /// Get the configuration.
    pub fn config(&self) -> &Config {
        &self.config
    }

    /// Get supported languages.
    pub fn supported_languages(&self) -> Vec<LanguageId> {
        self.parser_factory.supported_languages()
    }
    
    /// Get error metrics for monitoring.
    pub fn get_error_metrics(&self) -> crate::error::ErrorMetrics {
        self.error_reporter.get_metrics()
    }
    
    /// Clear error metrics.
    pub fn clear_error_metrics(&self) {
        self.error_reporter.clear_metrics();
    }
    
    /// Get recovery manager for custom recovery strategies.
    pub fn recovery_manager(&self) -> &RecoveryManager {
        &self.recovery_manager
    }
    
    /// Get error reporter for custom error handling.
    pub fn error_reporter(&self) -> &ErrorReportingManager {
        &self.error_reporter
    }
}

impl Clone for StandardizeEngine {
    fn clone(&self) -> Self {
        Self {
            config: Arc::clone(&self.config),
            parser_factory: Arc::clone(&self.parser_factory),
            formatter_registry: Arc::clone(&self.formatter_registry),
            hashing_manager: Arc::clone(&self.hashing_manager),
            cache_manager: self.cache_manager.as_ref().map(Arc::clone),
            unified_cache: self.unified_cache.as_ref().map(Arc::clone),
            recovery_manager: Arc::clone(&self.recovery_manager),
            error_reporter: Arc::clone(&self.error_reporter),
            language_detector: Arc::clone(&self.language_detector),
        }
    }
}

    /// Builder for creating a StandardizeEngine with custom configuration.
pub struct EngineBuilder {
    config: Option<Config>,
    parser_factory: Option<ParserFactory>,
    formatter_registry: Option<FormatterRegistry>,
    hashing_manager: Option<HashingManager>,
    recovery_manager: Option<RecoveryManager>,
    error_reporter: Option<ErrorReportingManager>,
    enable_cache: Option<bool>,
}

impl EngineBuilder {
    /// Create a new engine builder.
    pub fn new() -> Self {
        Self {
            config: None,
            parser_factory: None,
            formatter_registry: None,
            hashing_manager: None,
            recovery_manager: None,
            error_reporter: None,
            enable_cache: None,
        }
    }

    /// Set the configuration.
    pub fn with_config(mut self, config: Config) -> Self {
        self.config = Some(config);
        self
    }

    /// Set a custom parser factory.
    pub fn with_parser_factory(mut self, parser_factory: ParserFactory) -> Self {
        self.parser_factory = Some(parser_factory);
        self
    }

    /// Set a custom formatter registry.
    pub fn with_formatter_registry(mut self, formatter_registry: FormatterRegistry) -> Self {
        self.formatter_registry = Some(formatter_registry);
        self
    }
    
    /// Set a custom hashing manager.
    pub fn with_hashing_manager(mut self, hashing_manager: HashingManager) -> Self {
        self.hashing_manager = Some(hashing_manager);
        self
    }
    
    /// Set a custom recovery manager.
    pub fn with_recovery_manager(mut self, recovery_manager: RecoveryManager) -> Self {
        self.recovery_manager = Some(recovery_manager);
        self
    }
    
    /// Set a custom error reporter.
    pub fn with_error_reporter(mut self, error_reporter: ErrorReportingManager) -> Self {
        self.error_reporter = Some(error_reporter);
        self
    }
    
    /// Enable or disable caching.
    pub fn with_cache_enabled(mut self, enable: bool) -> Self {
        self.enable_cache = Some(enable);
        self
    }

    /// Build the engine with enhanced error handling.
    pub fn build(self) -> StandardizeResult<StandardizeEngine> {
        let components = self.create_engine_components();
        
        Ok(StandardizeEngine {
            config: Arc::new(components.config),
            parser_factory: components.parser_factory,
            formatter_registry: components.formatter_registry,
            hashing_manager: components.hashing_manager,
            cache_manager: None, // Initialized lazily due to async requirements
            unified_cache: None, // Initialized lazily when needed
            recovery_manager: components.recovery_manager,
            error_reporter: components.error_reporter,
            language_detector: Arc::new(SherlockLanguageDetector::new()),
        })
    }

    /// Create and configure engine components
    fn create_engine_components(self) -> EngineComponents {
        EngineComponents {
            config: self.config.unwrap_or_default(),
            parser_factory: Arc::new(self.parser_factory.unwrap_or_default()),
            formatter_registry: Arc::new(self.formatter_registry.unwrap_or_default()),
            hashing_manager: Arc::new(self.hashing_manager.unwrap_or_default()),
            recovery_manager: Arc::new(self.recovery_manager.unwrap_or_default()),
            error_reporter: Arc::new(self.error_reporter.unwrap_or_default()),
        }
    }
}

/// Helper struct for organizing engine components during build
struct EngineComponents {
    config: Config,
    parser_factory: Arc<ParserFactory>,
    formatter_registry: Arc<FormatterRegistry>,
    hashing_manager: Arc<HashingManager>,
    recovery_manager: Arc<RecoveryManager>,
    error_reporter: Arc<ErrorReportingManager>,
}

impl Default for EngineBuilder {
    fn default() -> Self {
        Self::new()
    }
}
