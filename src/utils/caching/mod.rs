//! Advanced caching system with sophisticated strategies.
//!
//! This module provides a comprehensive, modular caching solution designed with SOLID principles.
//! It supports multiple storage backends, advanced eviction policies, and high-performance operations.

pub mod traits;
pub mod entry;
pub mod storage;
pub mod policies;
pub mod strategies;
pub mod manager;
pub mod metrics;
pub mod specialized;

// Re-export main types for convenient usage
pub use entry::{CacheEntry, CacheKey, CacheValue};
pub use manager::{CacheManager, FormattedCodeCacheManager};
pub use metrics::CacheMetrics;
pub use traits::CacheStatistics;
pub use policies::{EvictionPolicy, LruPolicy, TtlPolicy, AdaptivePolicy};
pub use storage::{MemoryStorage, PersistentStorage, HybridStorage};
pub use strategies::{CacheStrategy, WriteThrough, WriteBack, WriteAround, ReadThrough};
pub use traits::{CacheStorage, CachePolicy, Cacheable, CacheObserver};
pub use specialized::{
    ParsedSourceCache, FileDiscoveryCache, ConfigCache, HashCache, PluginCache, RuleApplicationCache,
    ParsedSourceCacheManager, FileDiscoveryCacheManager, ConfigCacheManager, UnifiedCacheCoordinator,
};

/// Cache configuration for customizing behavior.
#[derive(Debug, Clone)]
pub struct CacheConfig {
    /// Maximum number of entries in memory
    pub max_memory_entries: usize,
    /// Maximum memory usage in bytes
    pub max_memory_size: usize,
    /// Default time-to-live for entries
    pub default_ttl: std::time::Duration,
    /// Maximum time-to-live allowed
    pub max_ttl: std::time::Duration,
    /// Enable persistent storage
    pub enable_persistent: bool,
    /// Persistent storage directory
    pub persist_directory: Option<std::path::PathBuf>,
    /// Compression threshold (bytes)
    pub compression_threshold: usize,
    /// Enable metrics collection
    pub enable_metrics: bool,
    /// Cleanup interval for expired entries
    pub cleanup_interval: std::time::Duration,
    /// Write strategy for persistent storage
    pub write_strategy: WriteStrategy,
    /// Concurrency level for sharded storage
    pub concurrency_level: usize,
}

impl Default for CacheConfig {
    fn default() -> Self {
        Self {
            max_memory_entries: 10_000,
            max_memory_size: 128 * 1024 * 1024, // 128 MB
            default_ttl: std::time::Duration::from_secs(24 * 60 * 60), // 24 hours
            max_ttl: std::time::Duration::from_secs(7 * 24 * 60 * 60), // 7 days
            enable_persistent: false,
            persist_directory: None,
            compression_threshold: 1024, // 1 KB
            enable_metrics: true,
            cleanup_interval: std::time::Duration::from_secs(300), // 5 minutes
            write_strategy: WriteStrategy::WriteThrough,
            concurrency_level: std::thread::available_parallelism()
                .map(|p| p.get())
                .unwrap_or(8),
        }
    }
}

/// Write strategies for cache operations.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WriteStrategy {
    /// Write to cache and storage synchronously
    WriteThrough,
    /// Write to cache immediately, storage asynchronously
    WriteBack,
    /// Write to storage only, bypass cache
    WriteAround,
    /// Read from storage on cache miss
    ReadThrough,
}

/// Error types for caching operations.
#[derive(Debug, Clone, thiserror::Error)]
pub enum CacheError {
    #[error("Storage error: {0}")]
    Storage(String),
    
    #[error("Serialization error: {0}")]
    Serialization(String),
    
    #[error("Deserialization error: {0}")]
    Deserialization(String),
    
    #[error("Key not found: {0}")]
    KeyNotFound(String),
    
    #[error("Entry expired: {0}")]
    EntryExpired(String),
    
    #[error("Cache full, eviction failed")]
    CacheFull,
    
    #[error("Invalid configuration: {0}")]
    InvalidConfig(String),
    
    #[error("Compression error: {0}")]
    Compression(String),
    
    #[error("Validation error: {0}")]
    Validation(String),
    
    #[error("IO error: {0}")]
    Io(std::sync::Arc<std::io::Error>),
}

pub type CacheResult<T> = Result<T, CacheError>;

impl From<std::io::Error> for CacheError {
    fn from(err: std::io::Error) -> Self {
        Self::Io(std::sync::Arc::new(err))
    }
}

impl From<crate::error::StandardizeError> for CacheError {
    fn from(err: crate::error::StandardizeError) -> Self {
        Self::Storage(format!("StandardizeError: {}", err))
    }
}
