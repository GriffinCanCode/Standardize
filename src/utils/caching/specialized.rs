//! Specialized cache managers for specific use cases beyond formatted code.

use super::{
    traits::{Cacheable, CacheStatistics},
    entry::CacheValue,
    entry::{StringKey, PathKey},
    manager::CacheManager,
    CacheConfig, CacheResult, CacheError,
};
use crate::{
    parser::{LanguageId, ParsedSource},
    config::Config,
    plugin::PluginMetadata,
};
use serde::{Serialize, Deserialize};
use std::{
    path::{Path, PathBuf},
    time::{SystemTime, Duration},
    collections::HashMap,
    sync::Arc,
};

/// Parsed source code cache entry.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ParsedSourceCache {
    /// The parsed AST as a serialized representation
    pub tree_sexp: String, // S-expression representation of the tree
    /// Original source code
    pub source: String,
    /// Language identifier
    pub language_id: LanguageId,
    /// File path
    pub file_path: Option<String>,
    /// Source code hash for validation
    pub source_hash: u64,
    /// Parse timestamp
    pub parsed_at: SystemTime,
    /// Parse duration in milliseconds
    pub parse_duration_ms: u64,
    /// Whether the source had parse errors
    pub has_errors: bool,
    /// Error count if any
    pub error_count: usize,
}

impl ParsedSourceCache {
    /// Create from a ParsedSource with timing information
    pub fn from_parsed_source(
        parsed: &ParsedSource,
        source_hash: u64,
        parse_duration_ms: u64,
    ) -> Self {
        Self {
            tree_sexp: parsed.tree.root_node().to_sexp(),
            source: parsed.source.to_string(),
            language_id: parsed.language_id,
            file_path: parsed.file_path.as_ref().map(|p| p.to_string()),
            source_hash,
            parsed_at: SystemTime::now(),
            parse_duration_ms,
            has_errors: parsed.has_errors(),
            error_count: parsed.get_errors().len(),
        }
    }
    
    /// Check if this cache entry is still valid for the given source
    pub fn is_valid_for(&self, source: &str, current_hash: u64) -> bool {
        self.source_hash == current_hash && self.source == source
    }
    
    /// Convert back to ParsedSource for use in the parsing system
    pub fn to_parsed_source(&self) -> CacheResult<ParsedSource> {
        use crate::parser::{ParserFactory};
        

        let parser_factory = ParserFactory::new();
        let language = parser_factory.get_language(&self.language_id)
            .ok_or_else(|| CacheError::Deserialization(format!("Language {:?} not available", self.language_id)))?;
        
        let mut parser = tree_sitter::Parser::new();
        parser.set_language(&language)
            .map_err(|e| CacheError::Deserialization(format!("Failed to set language: {}", e)))?;
        
        let tree = parser.parse(&self.source, None)
            .ok_or_else(|| CacheError::Deserialization("Failed to re-parse source".to_string()))?;
        
        Ok(ParsedSource {
            source: self.source.clone().into(),
            tree,
            language_id: self.language_id,
            file_path: self.file_path.as_ref().map(|p| Arc::from(p.as_str())),
        })
    }
}

impl CacheValue for ParsedSourceCache {
    fn memory_size(&self) -> usize {
        self.tree_sexp.len() + self.source.len() + 
        self.file_path.as_ref().map_or(0, |p| p.len()) + 
        std::mem::size_of::<Self>()
    }
}

impl Cacheable for ParsedSourceCache {
    fn cache_priority(&self) -> u8 {
        // Higher priority for larger files that took longer to parse
        let size_factor = (self.source.len() / 1024).min(10) as u8; // Cap at 10
        let time_factor = (self.parse_duration_ms / 100).min(10) as u8; // Cap at 10
        (size_factor + time_factor).min(255)
    }
    
    fn memory_size(&self) -> usize {
        self.tree_sexp.len() + self.source.len() + 
        self.file_path.as_ref().map_or(0, |p| p.len()) + 
        std::mem::size_of::<Self>()
    }
    
    fn is_expired(&self) -> bool {
        // Consider expired if parsed more than 1 hour ago
        self.parsed_at.elapsed().unwrap_or_default() > Duration::from_secs(3600)
    }
    
    fn expires_at(&self) -> Option<SystemTime> {
        Some(self.parsed_at + Duration::from_secs(3600))
    }
    
    fn validate(&self) -> CacheResult<()> {
        if self.source.is_empty() {
            return Err(CacheError::InvalidConfig("Empty source code".to_string()));
        }
        if self.tree_sexp.is_empty() {
            return Err(CacheError::InvalidConfig("Empty tree representation".to_string()));
        }
        Ok(())
    }
    
    fn compress(&self) -> CacheResult<Vec<u8>> {
        let data = bincode::serialize(self)
            .map_err(|e| CacheError::Serialization(e.to_string()))?;
        
        let mut encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
        use std::io::Write;
        encoder.write_all(&data)
            .map_err(|e| CacheError::Compression(e.to_string()))?;
        
        encoder.finish()
            .map_err(|e| CacheError::Compression(e.to_string()))
    }
    
    fn decompress(data: &[u8]) -> CacheResult<Self> {
        use flate2::read::GzDecoder;
        use std::io::Read;
        
        let mut decoder = GzDecoder::new(data);
        let mut decompressed = Vec::new();
        decoder.read_to_end(&mut decompressed)
            .map_err(|e| CacheError::Compression(e.to_string()))?;
        
        bincode::deserialize(&decompressed)
            .map_err(|e| CacheError::Serialization(e.to_string()))
    }
}

/// File discovery cache entry.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FileDiscoveryCache {
    /// Discovered files
    pub files: Vec<PathBuf>,
    /// Discovery timestamp
    pub discovered_at: SystemTime,
    /// Directory modification time when discovered
    pub directory_mtime: SystemTime,
    /// Discovery options hash for validation
    pub options_hash: u64,
    /// Discovery duration in milliseconds
    pub discovery_duration_ms: u64,
    /// Total files found
    pub total_files: usize,
    /// Filtered files count
    pub filtered_files: usize,
}

impl FileDiscoveryCache {
    /// Check if this cache entry is still valid
    pub fn is_valid_for(&self, current_dir_mtime: SystemTime, options_hash: u64) -> bool {
        self.directory_mtime == current_dir_mtime && self.options_hash == options_hash
    }
}

impl CacheValue for FileDiscoveryCache {
    fn memory_size(&self) -> usize {
        self.files.iter().map(|p| p.as_os_str().len()).sum::<usize>() + 
        std::mem::size_of::<Self>()
    }
}

impl Cacheable for FileDiscoveryCache {
    fn cache_priority(&self) -> u8 {
        // Higher priority for large file discoveries
        (self.total_files / 100).min(255) as u8
    }
    
    fn memory_size(&self) -> usize {
        self.files.iter().map(|p| p.as_os_str().len()).sum::<usize>() + 
        std::mem::size_of::<Self>()
    }
    
    fn is_expired(&self) -> bool {
        // Consider expired if discovered more than 5 minutes ago
        self.discovered_at.elapsed().unwrap_or_default() > Duration::from_secs(300)
    }
    
    fn expires_at(&self) -> Option<SystemTime> {
        Some(self.discovered_at + Duration::from_secs(300))
    }
    
    fn validate(&self) -> CacheResult<()> {
        // Check if files still exist (sampling for performance)
        if !self.files.is_empty() {
            let sample_size = (self.files.len() / 10).max(1);
            for file in self.files.iter().step_by(sample_size) {
                if !file.exists() {
                    return Err(CacheError::InvalidConfig("Cached files no longer exist".to_string()));
                }
            }
        }
        Ok(())
    }
    
    fn compress(&self) -> CacheResult<Vec<u8>> {
        let data = bincode::serialize(self)
            .map_err(|e| CacheError::Serialization(e.to_string()))?;
        
        let mut encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
        use std::io::Write;
        encoder.write_all(&data)
            .map_err(|e| CacheError::Compression(e.to_string()))?;
        
        encoder.finish()
            .map_err(|e| CacheError::Compression(e.to_string()))
    }
    
    fn decompress(data: &[u8]) -> CacheResult<Self> {
        use flate2::read::GzDecoder;
        use std::io::Read;
        
        let mut decoder = GzDecoder::new(data);
        let mut decompressed = Vec::new();
        decoder.read_to_end(&mut decompressed)
            .map_err(|e| CacheError::Compression(e.to_string()))?;
        
        bincode::deserialize(&decompressed)
            .map_err(|e| CacheError::Serialization(e.to_string()))
    }
}

/// Configuration cache entry.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConfigCache {
    /// Parsed configuration
    pub config: Config,
    /// Configuration file hash
    pub config_hash: u64,
    /// File modification time
    pub file_mtime: SystemTime,
    /// Load timestamp
    pub loaded_at: SystemTime,
    /// Load duration in milliseconds
    pub load_duration_ms: u64,
}

impl ConfigCache {
    /// Check if this cache entry is still valid
    pub fn is_valid_for(&self, current_mtime: SystemTime, current_hash: u64) -> bool {
        self.file_mtime == current_mtime && self.config_hash == current_hash
    }
}

impl CacheValue for ConfigCache {
    fn memory_size(&self) -> usize {
        // Approximate size of serialized config
        serde_json::to_string(&self.config).map_or(1024, |s| s.len()) + 
        std::mem::size_of::<Self>()
    }
}

impl Cacheable for ConfigCache {
    fn cache_priority(&self) -> u8 {
        200 // High priority for config cache
    }
    
    fn memory_size(&self) -> usize {
        // Approximate size of serialized config
        serde_json::to_string(&self.config).map_or(1024, |s| s.len()) + 
        std::mem::size_of::<Self>()
    }
    
    fn is_expired(&self) -> bool {
        // Config cache expires after 10 minutes
        self.loaded_at.elapsed().unwrap_or_default() > Duration::from_secs(600)
    }
    
    fn expires_at(&self) -> Option<SystemTime> {
        Some(self.loaded_at + Duration::from_secs(600))
    }
    
    fn validate(&self) -> CacheResult<()> {
        // File existence check would require storing the path, skipping for now
        if false {
            // Check if config file was modified after caching
            if false { // Placeholder since we don't have config_path stored
                // Disabled since we don't have metadata available
                // if let Ok(modified) = metadata.modified() {
                //     if false { // Placeholder since we don't have config_path stored  
                //         return Err(CacheError::Storage("Config file was modified".to_string()));
                //     }
                // }
            }
        }
        Ok(())
    }
    
    fn compress(&self) -> CacheResult<Vec<u8>> {
        let data = bincode::serialize(self)
            .map_err(|e| CacheError::Serialization(e.to_string()))?;
        
        let mut encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
        use std::io::Write;
        encoder.write_all(&data)
            .map_err(|e| CacheError::Compression(e.to_string()))?;
        
        encoder.finish()
            .map_err(|e| CacheError::Compression(e.to_string()))
    }
    
    fn decompress(data: &[u8]) -> CacheResult<Self> {
        use flate2::read::GzDecoder;
        use std::io::Read;
        
        let mut decoder = GzDecoder::new(data);
        let mut decompressed = Vec::new();
        decoder.read_to_end(&mut decompressed)
            .map_err(|e| CacheError::Compression(e.to_string()))?;
        
        bincode::deserialize(&decompressed)
            .map_err(|e| CacheError::Serialization(e.to_string()))
    }
}

/// Hash computation cache entry.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HashCache {
    /// Computed hash value
    pub hash_value: u64,
    /// Input data hash for validation
    pub input_hash: u64,
    /// Computation timestamp
    pub computed_at: SystemTime,
    /// Computation duration in microseconds
    pub computation_duration_us: u64,
    /// Hash algorithm used
    pub algorithm: String,
}

impl CacheValue for HashCache {
    fn memory_size(&self) -> usize {
        self.algorithm.len() + std::mem::size_of::<Self>()
    }
}

/// Plugin metadata cache entry.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PluginCache {
    /// Plugin metadata
    pub metadata: PluginMetadata,
    /// Plugin file hash
    pub plugin_hash: u64,
    /// File modification time
    pub file_mtime: SystemTime,
    /// Load timestamp
    pub loaded_at: SystemTime,
    /// Load duration in milliseconds
    pub load_duration_ms: u64,
    /// Whether the plugin loaded successfully
    pub load_success: bool,
}

impl CacheValue for PluginCache {
    fn memory_size(&self) -> usize {
        serde_json::to_string(&self.metadata).map_or(512, |s| s.len()) + 
        std::mem::size_of::<Self>()
    }
}

/// AST rule application cache entry.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RuleApplicationCache {
    /// Formatted result
    pub formatted_result: Option<String>,
    /// Node type that was processed
    pub node_type: String,
    /// Content hash for validation
    pub content_hash: u64,
    /// Options hash for validation
    pub options_hash: u64,
    /// Rule name that was applied
    pub rule_name: String,
    /// Application timestamp
    pub applied_at: SystemTime,
    /// Application duration in microseconds
    pub application_duration_us: u64,
}

impl CacheValue for RuleApplicationCache {
    fn memory_size(&self) -> usize {
        self.formatted_result.as_ref().map_or(0, |s| s.len()) + 
        self.node_type.len() + self.rule_name.len() + 
        std::mem::size_of::<Self>()
    }
}

/// Cache manager for parsed source code results.
pub struct ParsedSourceCacheManager {
    cache_manager: Arc<CacheManager<PathKey, ParsedSourceCache>>,
}

impl ParsedSourceCacheManager {
    /// Create a new parsed source cache manager
    pub async fn new(
        _cache_dir: Option<PathBuf>,
        enable_persistent: bool,
    ) -> CacheResult<Self> {
        let mut config = CacheConfig::default();
        config.max_memory_entries = 1_000; // Fewer entries due to larger size
        config.default_ttl = Duration::from_secs(30 * 60); // 30 minutes
        config.max_ttl = Duration::from_secs(2 * 60 * 60); // 2 hours
        config.enable_persistent = enable_persistent;
        
        let cache_manager = CacheManager::new(config).await?;
        
        Ok(Self {
            cache_manager: Arc::new(cache_manager),
        })
    }
    
    /// Get cached parsed source
    pub async fn get_parsed_source(
        &self,
        file_path: &Path,
        source: &str,
        source_hash: u64,
    ) -> CacheResult<Option<ParsedSourceCache>> {
        let key = PathKey(file_path.to_path_buf());
        
        let Some(cached) = self.cache_manager.get(&key).await? else {
            return Ok(None);
        };
        
        if cached.is_valid_for(source, source_hash) {
            Ok(Some(cached))
        } else {
            // Invalid cache entry, remove it
            let _ = self.cache_manager.remove(&key).await;
            Ok(None)
        }
    }
    
    /// Cache parsed source result
    pub async fn cache_parsed_source(
        &self,
        file_path: PathBuf,
        parsed_source: &ParsedSource,
        source_hash: u64,
        parse_duration_ms: u64,
    ) -> CacheResult<()> {
        let key = PathKey(file_path);
        let cache_entry = ParsedSourceCache::from_parsed_source(
            parsed_source,
            source_hash,
            parse_duration_ms,
        );
        
        self.cache_manager.put(key, cache_entry, None).await
    }
    
    /// Get cache statistics
    pub async fn get_stats(&self) -> CacheResult<CacheStatistics> {
        self.cache_manager.stats().await.map_err(|_| CacheError::Storage("Failed to get statistics".into()))
    }
}

/// Cache manager for file discovery results.
pub struct FileDiscoveryCacheManager {
    cache_manager: Arc<CacheManager<StringKey, FileDiscoveryCache>>,
}

impl FileDiscoveryCacheManager {
    /// Create a new file discovery cache manager
    pub async fn new(
        _cache_dir: Option<PathBuf>,
        enable_persistent: bool,
    ) -> CacheResult<Self> {
        let mut config = CacheConfig::default();
        config.max_memory_entries = 500;
        config.default_ttl = Duration::from_secs(5 * 60); // 5 minutes
        config.max_ttl = Duration::from_secs(30 * 60); // 30 minutes
        config.enable_persistent = enable_persistent;
        
        let cache_manager = CacheManager::new(config).await?;
        
        Ok(Self {
            cache_manager: Arc::new(cache_manager),
        })
    }
    
    /// Get cached file discovery result
    pub async fn get_discovery_result(
        &self,
        directory: &Path,
        options_hash: u64,
    ) -> CacheResult<Option<FileDiscoveryCache>> {
        let key = StringKey(directory.to_string_lossy().to_string());
        
        let Some(cached) = self.cache_manager.get(&key).await? else {
            return Ok(None);
        };
        
        let current_mtime = get_directory_mtime(directory).await;
        
        if self.is_cache_valid(&cached, current_mtime, options_hash) {
            Ok(Some(cached))
        } else {
            // Invalid cache entry, remove it
            let _ = self.cache_manager.remove(&key).await;
            Ok(None)
        }
    }

    /// Check if file discovery cache is valid
    fn is_cache_valid(
        &self,
        cached: &FileDiscoveryCache,
        current_mtime: SystemTime,
        options_hash: u64,
    ) -> bool {
        cached.is_valid_for(current_mtime, options_hash)
    }
    
    /// Cache file discovery result
    pub async fn cache_discovery_result(
        &self,
        directory: PathBuf,
        files: Vec<PathBuf>,
        options_hash: u64,
        discovery_duration_ms: u64,
    ) -> CacheResult<()> {
        let directory_mtime = get_directory_mtime(&directory).await;
        
        let cache_entry = FileDiscoveryCache {
            files: files.clone(),
            discovered_at: SystemTime::now(),
            directory_mtime,
            options_hash,
            discovery_duration_ms,
            total_files: files.len(),
            filtered_files: files.len(), // Simplified for now
        };
        
        let key = StringKey(directory.to_string_lossy().to_string());
        self.cache_manager.put(key, cache_entry, None).await
    }
}

/// Helper function to get directory modification time.
async fn get_directory_mtime(directory: &Path) -> SystemTime {
    tokio::fs::metadata(directory).await
        .map(|m| m.modified().unwrap_or(SystemTime::UNIX_EPOCH))
        .unwrap_or(SystemTime::UNIX_EPOCH)
}

/// Helper function to get file modification time.
async fn get_file_mtime(file_path: &Path) -> SystemTime {
    tokio::fs::metadata(file_path).await
        .map(|m| m.modified().unwrap_or(SystemTime::UNIX_EPOCH))
        .unwrap_or(SystemTime::UNIX_EPOCH)
}

/// Cache manager for configuration loading.
pub struct ConfigCacheManager {
    cache_manager: Arc<CacheManager<PathKey, ConfigCache>>,
}

impl ConfigCacheManager {
    /// Create a new config cache manager
    pub async fn new(
        _cache_dir: Option<PathBuf>,
        enable_persistent: bool,
    ) -> CacheResult<Self> {
        let mut config = CacheConfig::default();
        config.max_memory_entries = 100;
        config.default_ttl = Duration::from_secs(10 * 60); // 10 minutes
        config.max_ttl = Duration::from_secs(60 * 60); // 1 hour
        config.enable_persistent = enable_persistent;
        
        let cache_manager = CacheManager::new(config).await?;
        
        Ok(Self {
            cache_manager: Arc::new(cache_manager),
        })
    }
    
    /// Get cached configuration
    pub async fn get_config(
        &self,
        config_path: &Path,
        config_hash: u64,
    ) -> CacheResult<Option<ConfigCache>> {
        let key = PathKey(config_path.to_path_buf());
        
        let Some(cached) = self.cache_manager.get(&key).await? else {
            return Ok(None);
        };
        
        self.validate_and_return_config_cache(cached, config_path, config_hash, &key).await
    }

    /// Validate config cache and return if valid, remove if invalid
    async fn validate_and_return_config_cache(
        &self,
        cached: ConfigCache,
        config_path: &Path,
        config_hash: u64,
        key: &PathKey,
    ) -> CacheResult<Option<ConfigCache>> {
        let current_mtime = get_file_mtime(config_path).await;
        
        if cached.is_valid_for(current_mtime, config_hash) {
            Ok(Some(cached))
        } else {
            // Invalid cache entry, remove it
            let _ = self.cache_manager.remove(key).await;
            Ok(None)
        }
    }
    
    /// Cache configuration result
    pub async fn cache_config(
        &self,
        config_path: PathBuf,
        config: Config,
        config_hash: u64,
        load_duration_ms: u64,
    ) -> CacheResult<()> {
        let file_mtime = get_file_mtime(&config_path).await;
        
        let cache_entry = ConfigCache {
            config,
            config_hash,
            file_mtime,
            loaded_at: SystemTime::now(),
            load_duration_ms,
        };
        
        let key = PathKey(config_path);
        self.cache_manager.put(key, cache_entry, None).await
    }
}

/// Unified cache coordinator for all specialized caches.
pub struct UnifiedCacheCoordinator {
    pub parsed_source: Option<ParsedSourceCacheManager>,
    pub file_discovery: Option<FileDiscoveryCacheManager>,
    pub config: Option<ConfigCacheManager>,
    pub enabled: bool,
}

impl UnifiedCacheCoordinator {
    /// Create a new unified cache coordinator
    pub async fn new(
        cache_dir: Option<PathBuf>,
        enable_persistent: bool,
    ) -> CacheResult<Self> {
        if !enable_persistent {
            return Ok(Self::disabled());
        }

        let components = Self::create_cache_components(&cache_dir, enable_persistent).await?;
        
        Ok(Self {
            parsed_source: components.0,
            file_discovery: components.1,
            config: components.2,
            enabled: true,
        })
    }

    /// Create a disabled cache coordinator
    fn disabled() -> Self {
        Self {
            parsed_source: None,
            file_discovery: None,
            config: None,
            enabled: false,
        }
    }

    /// Create all cache manager components
    async fn create_cache_components(
        cache_dir: &Option<PathBuf>,
        enable_persistent: bool,
    ) -> CacheResult<(
        Option<ParsedSourceCacheManager>,
        Option<FileDiscoveryCacheManager>,
        Option<ConfigCacheManager>,
    )> {
        let parsed_source = Self::create_parsed_source_manager(cache_dir, enable_persistent).await?;
        let file_discovery = Self::create_file_discovery_manager(cache_dir, enable_persistent).await?;
        let config = Self::create_config_manager(cache_dir, enable_persistent).await?;
        
        Ok((Some(parsed_source), Some(file_discovery), Some(config)))
    }
    
    async fn create_parsed_source_manager(
        cache_dir: &Option<PathBuf>,
        enable_persistent: bool,
    ) -> CacheResult<ParsedSourceCacheManager> {
        ParsedSourceCacheManager::new(
            cache_dir.as_ref().map(|d| d.join("parsed_source")),
            enable_persistent,
        ).await
    }
    
    async fn create_file_discovery_manager(
        cache_dir: &Option<PathBuf>,
        enable_persistent: bool,
    ) -> CacheResult<FileDiscoveryCacheManager> {
        FileDiscoveryCacheManager::new(
            cache_dir.as_ref().map(|d| d.join("file_discovery")),
            enable_persistent,
        ).await
    }
    
    async fn create_config_manager(
        cache_dir: &Option<PathBuf>,
        enable_persistent: bool,
    ) -> CacheResult<ConfigCacheManager> {
        ConfigCacheManager::new(
            cache_dir.as_ref().map(|d| d.join("config")),
            enable_persistent,
        ).await
    }
    
    /// Get comprehensive cache statistics
    pub async fn get_unified_stats(&self) -> HashMap<String, CacheStatistics> {
        let mut stats = HashMap::new();
        
        self.collect_parsed_source_stats(&mut stats).await;
        self.collect_file_discovery_stats(&mut stats).await;
        self.collect_config_stats(&mut stats).await;
        
        stats
    }

    /// Collect parsed source cache statistics
    async fn collect_parsed_source_stats(&self, stats: &mut HashMap<String, CacheStatistics>) {
        if let Some(ref cache) = self.parsed_source {
            if let Ok(cache_stats) = cache.get_stats().await {
                stats.insert("parsed_source".to_string(), cache_stats);
            }
        }
    }

    /// Collect file discovery cache statistics
    async fn collect_file_discovery_stats(&self, stats: &mut HashMap<String, CacheStatistics>) {
        if let Some(ref cache) = self.file_discovery {
            if let Ok(cache_stats) = cache.cache_manager.stats().await {
                stats.insert("file_discovery".to_string(), cache_stats);
            }
        }
    }

    /// Collect config cache statistics
    async fn collect_config_stats(&self, stats: &mut HashMap<String, CacheStatistics>) {
        if let Some(ref cache) = self.config {
            if let Ok(cache_stats) = cache.cache_manager.stats().await {
                stats.insert("config".to_string(), cache_stats);
            }
        }
    }
}

