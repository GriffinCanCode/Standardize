//! Advanced cache manager that orchestrates all caching components.
//!
//! This module provides the main CacheManager that coordinates storage backends,
//! eviction policies, caching strategies, and metrics collection in a sophisticated
//! and extensible architecture following SOLID principles.

use super::{
    traits::{CachePolicy, CacheObserver, CacheStatistics},
    entry::{CacheKey, CacheValue, PathKey, FormattedCode},
    storage::{MemoryStorage, PersistentStorage},
    policies::EvictionPolicy,
    strategies::{CacheStrategy, WriteThrough, WriteBack, WriteAround, ReadThrough, StrategyStats},
    metrics::{CacheMetrics, MetricsObserver, PerformanceReport, TrendAnalysis},
    CacheConfig, CacheResult, CacheError, WriteStrategy,
};
use crate::error::ResultExt;
use std::{
    path::PathBuf,
    sync::Arc,
    time::{Duration, SystemTime},
    marker::PhantomData,
};
use tokio::{
    sync::{RwLock, Mutex},
    time::interval,
};
use tracing::{info, debug};
use serde::{Serialize, Deserialize};

/// Advanced cache manager with sophisticated orchestration capabilities.
pub struct CacheManager<K: CacheKey + 'static, V: CacheValue + 'static> {
    /// Storage strategy implementation
    storage_strategy: Box<dyn CacheStrategy<Key = K, Value = V> + Send + Sync>,
    
    /// Eviction policy for cache management
    eviction_policy: Arc<Mutex<EvictionPolicy<K>>>,
    
    /// Metrics collection and analysis
    metrics: Arc<CacheMetrics>,
    
    /// Configuration
    config: CacheConfig,
    
    /// Background task handles
    cleanup_handle: Option<tokio::task::JoinHandle<()>>,
    metrics_handle: Option<tokio::task::JoinHandle<()>>,
    
    /// Cache state
    is_running: Arc<RwLock<bool>>,
    
    /// Observers for cache events
    observers: Vec<Arc<dyn CacheObserver<Key = K, Value = V>>>,
    
    /// Type markers
    _key: PhantomData<K>,
    _value: PhantomData<V>,
}

impl<K: CacheKey + 'static, V: CacheValue + 'static> CacheManager<K, V> {
    /// Create a new cache manager with sophisticated configuration
    pub async fn new(config: CacheConfig) -> CacheResult<Self> {
        info!("Initializing advanced cache manager with config: {:?}", config);
        
        let metrics = Arc::new(CacheMetrics::new(config.max_memory_entries));
        let metrics_observer = Arc::new(MetricsObserver::new(Arc::clone(&metrics)));
        
        // Create storage backends based on configuration
        let storage_strategy = Self::create_storage_strategy(&config, Arc::clone(&metrics)).await
            .with_component_context("CacheManager", "storage_strategy_creation")
            .with_metadata("config_type", std::any::type_name::<CacheConfig>())
            .chain_err(|_| "Failed to create cache storage strategy".to_string())?;
        
        // Create eviction policy
        let eviction_policy = Self::create_eviction_policy(&config);
        
        let mut manager = Self {
            storage_strategy,
            eviction_policy: Arc::new(Mutex::new(eviction_policy)),
            metrics,
            config: config.clone(),
            cleanup_handle: None,
            metrics_handle: None,
            is_running: Arc::new(RwLock::new(false)),
            observers: vec![metrics_observer],
            _key: PhantomData,
            _value: PhantomData,
        };
        
        // Start background tasks
        manager.start_background_tasks().await;
        
        info!("Cache manager initialized successfully");
        Ok(manager)
    }
    
    /// Create storage strategy based on configuration
    async fn create_storage_strategy(
        config: &CacheConfig,
        _metrics: Arc<CacheMetrics>,
    ) -> CacheResult<Box<dyn CacheStrategy<Key = K, Value = V> + Send + Sync>> {
        let memory_storage = Arc::new(MemoryStorage::<K, V>::new(config.clone()));
        
        if config.enable_persistent {
            Self::create_persistent_strategy(config, memory_storage).await
        } else {
            Self::create_memory_only_strategy(memory_storage)
        }
    }
    
    async fn create_persistent_strategy(
        config: &CacheConfig,
        memory_storage: Arc<MemoryStorage<K, V>>,
    ) -> CacheResult<Box<dyn CacheStrategy<Key = K, Value = V> + Send + Sync>> {
        let cache_dir = Self::determine_cache_dir(config);
        let persistent_storage = Arc::new(
            PersistentStorage::<K, V>::new(cache_dir, config.clone()).await?
        );
        
        Self::create_strategy_for_type(config, memory_storage, persistent_storage)
    }
    
    fn determine_cache_dir(config: &CacheConfig) -> PathBuf {
        config.persist_directory
            .clone()
            .or_else(|| dirs::cache_dir().map(|d| d.join("standardize").join("advanced_cache")))
            .unwrap_or_else(|| std::env::temp_dir().join("standardize-advanced-cache"))
    }
    
    fn create_strategy_for_type(
        config: &CacheConfig,
        memory_storage: Arc<MemoryStorage<K, V>>,
        persistent_storage: Arc<PersistentStorage<K, V>>,
    ) -> CacheResult<Box<dyn CacheStrategy<Key = K, Value = V> + Send + Sync>> {
        let strategy: Box<dyn CacheStrategy<Key = K, Value = V> + Send + Sync> = match config.write_strategy {
            WriteStrategy::WriteThrough => {
                info!("Using WriteThrough strategy with persistent storage");
                Box::new(WriteThrough::new(memory_storage, persistent_storage))
            },
            WriteStrategy::WriteBack => {
                info!("Using WriteBack strategy with persistent storage");
                Box::new(WriteBack::new(
                    memory_storage, 
                    persistent_storage, 
                    Duration::from_secs(30)
                ))
            },
            WriteStrategy::WriteAround => {
                info!("Using WriteAround strategy");
                Box::new(WriteAround::new(memory_storage, persistent_storage))
            },
            WriteStrategy::ReadThrough => {
                info!("Using ReadThrough strategy");
                Box::new(ReadThrough::new(memory_storage, persistent_storage))
            },
        };
        
        Ok(strategy)
    }
    
    fn create_memory_only_strategy(
        memory_storage: Arc<MemoryStorage<K, V>>,
    ) -> CacheResult<Box<dyn CacheStrategy<Key = K, Value = V> + Send + Sync>> {
        info!("Using memory-only storage");
        let memory_clone = Arc::clone(&memory_storage);
        Ok(Box::new(WriteThrough::new(memory_storage, memory_clone)))
    }
    
    /// Create eviction policy based on configuration
    fn create_eviction_policy(_config: &CacheConfig) -> EvictionPolicy<K> {
        // For now, use adaptive policy as default for sophistication
        // In a real implementation, this would be configurable
        info!("Using adaptive eviction policy");
        EvictionPolicy::adaptive(1000)
    }
    
    /// Start background maintenance tasks
    async fn start_background_tasks(&mut self) {
        let is_running = Arc::clone(&self.is_running);
        *is_running.write().await = true;
        
        self.cleanup_handle = Some(Self::spawn_cleanup_task(&self.metrics, &is_running, self.config.cleanup_interval));
        self.metrics_handle = Some(Self::spawn_metrics_task(&self.metrics, &is_running));
    }
    
    fn spawn_cleanup_task(
        metrics: &Arc<CacheMetrics>,
        is_running: &Arc<RwLock<bool>>,
        cleanup_interval: Duration,
    ) -> tokio::task::JoinHandle<()> {
        let metrics = Arc::clone(metrics);
        let is_running_clone = Arc::clone(is_running);
        
        tokio::spawn(async move {
            Self::run_cleanup_loop(metrics, is_running_clone, cleanup_interval).await;
            info!("Background cleanup task stopped");
        })
    }
    
    async fn run_cleanup_loop(
        metrics: Arc<CacheMetrics>,
        is_running: Arc<RwLock<bool>>,
        cleanup_interval: Duration,
    ) {
        let mut interval = interval(cleanup_interval);
        
        while *is_running.read().await {
            interval.tick().await;
            debug!("Running background cleanup");
            metrics.update_hourly_stats().await;
            
            // Additional cleanup operations can be added here:
            // - Expired entry removal
            // - Memory defragmentation
            // - Metrics aggregation
        }
    }
    
    fn spawn_metrics_task(
        metrics: &Arc<CacheMetrics>,
        is_running: &Arc<RwLock<bool>>,
    ) -> tokio::task::JoinHandle<()> {
        let metrics = Arc::clone(metrics);
        let is_running_clone = Arc::clone(is_running);
        
        tokio::spawn(async move {
            Self::run_metrics_loop(metrics, is_running_clone).await;
            info!("Background metrics task stopped");
        })
    }
    
    async fn run_metrics_loop(
        metrics: Arc<CacheMetrics>,
        is_running: Arc<RwLock<bool>>,
    ) {
        let mut interval = interval(Duration::from_secs(300)); // 5 minutes
        
        while *is_running.read().await {
            interval.tick().await;
            Self::log_cache_statistics(&metrics).await;
        }
    }
    
    async fn log_cache_statistics(metrics: &Arc<CacheMetrics>) {
        let stats = metrics.get_statistics().await;
        info!(
            "Cache Stats - Hits: {}, Misses: {}, Hit Rate: {:.2}%, Memory: {} bytes",
            stats.hits,
            stats.misses,
            stats.hit_rate * 100.0,
            stats.memory_usage
        );
    }
    
    /// Stop background tasks
    async fn stop_background_tasks(&mut self) {
        *self.is_running.write().await = false;
        
        if let Some(handle) = self.cleanup_handle.take() {
            handle.abort();
        }
        
        if let Some(handle) = self.metrics_handle.take() {
            handle.abort();
        }
        
        info!("Background tasks stopped");
    }
    
    /// Add a cache observer
    pub fn add_observer(&mut self, observer: Arc<dyn CacheObserver<Key = K, Value = V>>) {
        self.observers.push(observer);
    }
    
    /// Get a value from the cache
    pub async fn get(&self, key: &K) -> CacheResult<Option<V>> {
        let start = SystemTime::now();
        
        self.update_eviction_policy_on_access(key, start).await;
        let result = self.storage_strategy.get(key).await;
        
        self.handle_get_result(&result, key, start).await;
        result
    }
    
    async fn update_eviction_policy_on_access(&self, key: &K, start: SystemTime) {
        let mut policy = self.eviction_policy.lock().await;
        policy.on_access(key, start);
    }
    
    async fn handle_get_result(&self, result: &CacheResult<Option<V>>, key: &K, start: SystemTime) {
        let response_time = start.elapsed().unwrap_or_default();
        
        match result {
            Ok(Some(value)) => self.handle_cache_hit(key, value, response_time).await,
            Ok(None) => self.handle_cache_miss(key, response_time).await,
            Err(error) => self.handle_cache_error(error).await,
        }
    }
    
    async fn handle_cache_hit(&self, key: &K, value: &V, response_time: Duration) {
        self.metrics.record_hit(&key.to_string(), response_time).await;
        self.notify_observers_on_hit(key, value).await;
    }
    
    async fn handle_cache_miss(&self, key: &K, response_time: Duration) {
        self.metrics.record_miss(&key.to_string(), Some(response_time)).await;
        self.notify_observers_on_miss(key).await;
    }
    
    async fn handle_cache_error(&self, error: &CacheError) {
        self.metrics.record_error();
        self.notify_observers_on_error(error).await;
    }
    
    async fn notify_observers_on_hit(&self, key: &K, value: &V) {
        for observer in &self.observers {
            observer.on_hit(key, value).await;
        }
    }
    
    async fn notify_observers_on_miss(&self, key: &K) {
        for observer in &self.observers {
            observer.on_miss(key).await;
        }
    }
    
    async fn notify_observers_on_error(&self, error: &CacheError) {
        for observer in &self.observers {
            observer.on_error(error).await;
        }
    }
    
    /// Put a value into the cache
    pub async fn put(&self, key: K, value: V, ttl: Option<Duration>) -> CacheResult<()> {
        let start = SystemTime::now();
        
        self.update_eviction_policy_on_insert(&key, start).await;
        let result = self.storage_strategy.put(key, value, ttl).await;
        
        self.handle_put_result(&result).await;
        result
    }
    
    async fn update_eviction_policy_on_insert(&self, key: &K, start: SystemTime) {
        let mut policy = self.eviction_policy.lock().await;
        policy.on_insert(key, start);
    }
    
    async fn handle_put_result(&self, result: &CacheResult<()>) {
        match result {
            Ok(()) => self.metrics.record_put(),
            Err(error) => {
                self.metrics.record_error();
                self.notify_observers_on_error(error).await;
            }
        }
    }
    
    /// Remove a value from the cache
    pub async fn remove(&self, key: &K) -> CacheResult<bool> {
        self.update_eviction_policy_on_remove(key).await;
        let result = self.storage_strategy.remove(key).await;
        
        self.handle_remove_result(&result);
        result
    }
    
    async fn update_eviction_policy_on_remove(&self, key: &K) {
        let mut policy = self.eviction_policy.lock().await;
        policy.on_remove(key);
    }
    
    fn handle_remove_result(&self, result: &CacheResult<bool>) {
        match result {
            Ok(_) => self.metrics.record_remove(),
            Err(_) => self.metrics.record_error(),
        }
    }
    
    /// Check if a key exists in the cache
    pub async fn contains_key(&self, key: &K) -> CacheResult<bool> {
        self.storage_strategy.contains_key(key).await
    }
    
    /// Clear all cache entries
    pub async fn clear(&self) -> CacheResult<()> {
        let result = self.storage_strategy.clear().await;
        
        if result.is_ok() {
            self.reset_eviction_policy().await;
            self.metrics.reset().await;
        }
        
        result
    }
    
    async fn reset_eviction_policy(&self) {
        let mut policy = self.eviction_policy.lock().await;
        policy.reset();
    }
    
    /// Flush any pending operations
    pub async fn flush(&self) -> CacheResult<()> {
        self.storage_strategy.flush().await
    }
    
    /// Get cache statistics
    pub async fn stats(&self) -> CacheResult<CacheStatistics> {
        let mut stats = self.metrics.get_statistics().await;
        
        // Get strategy stats and merge
        let strategy_stats = self.storage_strategy.stats().await;
        stats.throughput = strategy_stats.cache_hits as f64 + strategy_stats.cache_misses as f64;
        
        Ok(stats)
    }
    
    /// Get detailed performance report
    pub async fn performance_report(&self) -> CacheResult<PerformanceReport> {
        Ok(self.metrics.get_performance_report().await)
    }
    
    /// Get trend analysis
    pub async fn trend_analysis(&self) -> CacheResult<TrendAnalysis> {
        Ok(self.metrics.get_trends().await)
    }
    
    /// Get strategy statistics
    pub async fn strategy_stats(&self) -> StrategyStats {
        self.storage_strategy.stats().await
    }
    
    /// Perform manual cache optimization
    pub async fn optimize(&self) -> CacheResult<OptimizationReport> {
        info!("Starting cache optimization");
        
        let start_time = SystemTime::now();
        let initial_stats = self.collect_initial_stats().await?;
        
        let (expired_count, evicted_count) = self.perform_optimization_operations().await;
        
        let final_stats = self.collect_final_stats().await?;
        let optimization_time = start_time.elapsed().unwrap_or_default();
        
        let report = self.create_optimization_report(
            initial_stats,
            final_stats,
            expired_count,
            evicted_count,
            optimization_time,
        );
        
        info!("Cache optimization completed: {:?}", report);
        Ok(report)
    }
    
    async fn collect_initial_stats(&self) -> CacheResult<CacheStatistics> {
        self.stats().await
            .with_component_context("CacheManager", "stats_collection")
            .chain_err(|_| "Failed to collect initial cache statistics".to_string())
            .map_err(|e| CacheError::Storage(e.to_string()))
    }
    
    async fn perform_optimization_operations(&self) -> (usize, usize) {
        // Get expired keys and remove them
        let expired_count = 0; // Would need to implement this in storage
        
        // Force eviction of low-value entries if needed
        let evicted_count = 0; // Would need to implement this
        
        // Defragment memory if applicable
        // This would be storage-backend specific
        
        (expired_count, evicted_count)
    }
    
    async fn collect_final_stats(&self) -> CacheResult<CacheStatistics> {
        self.stats().await
            .with_component_context("CacheManager", "final_stats_collection")
            .chain_err(|_| "Failed to collect final cache statistics after optimization".to_string())
            .map_err(|e| CacheError::Storage(e.to_string()))
    }
    
    fn create_optimization_report(
        &self,
        initial_stats: CacheStatistics,
        final_stats: CacheStatistics,
        expired_count: usize,
        evicted_count: usize,
        optimization_time: Duration,
    ) -> OptimizationReport {
        OptimizationReport {
            expired_entries_removed: expired_count,
            entries_evicted: evicted_count,
            memory_freed: initial_stats.memory_usage.saturating_sub(final_stats.memory_usage),
            optimization_time,
            hit_rate_improvement: final_stats.hit_rate - initial_stats.hit_rate,
        }
    }
    
    /// Get cache configuration
    pub fn config(&self) -> &CacheConfig {
        &self.config
    }
    
    /// Update cache configuration (where possible)
    pub async fn update_config(&mut self, new_config: CacheConfig) -> CacheResult<()> {
        // Some configuration changes may require cache restart
        // For now, we'll update what we can
        
        if new_config.cleanup_interval != self.config.cleanup_interval {
            // Restart background tasks with new interval
            self.stop_background_tasks().await;
            self.config = new_config;
            self.start_background_tasks().await;
        } else {
            self.config = new_config;
        }
        
        info!("Cache configuration updated");
        Ok(())
    }
}

impl<K: CacheKey + 'static, V: CacheValue + 'static> Drop for CacheManager<K, V> {
    fn drop(&mut self) {
        // Stop background tasks when dropped
        if let Some(handle) = self.cleanup_handle.take() {
            handle.abort();
        }
        if let Some(handle) = self.metrics_handle.take() {
            handle.abort();
        }
    }
}

/// Specific implementation for formatted code caching (main use case)
pub type FormattedCodeCacheManager = CacheManager<PathKey, FormattedCode>;

impl FormattedCodeCacheManager {
    /// Create a cache manager optimized for formatted code
    pub async fn for_formatted_code(
        cache_dir: Option<PathBuf>,
        enable_persistent: bool,
    ) -> CacheResult<Self> {
        let config = CacheConfig {
            max_memory_entries: 5_000,
            max_memory_size: 256 * 1024 * 1024, // 256 MB
            default_ttl: Duration::from_secs(24 * 60 * 60), // 24 hours
            max_ttl: Duration::from_secs(7 * 24 * 60 * 60), // 7 days
            enable_persistent,
            persist_directory: cache_dir,
            compression_threshold: 4 * 1024, // 4 KB
            enable_metrics: true,
            cleanup_interval: Duration::from_secs(300), // 5 minutes
            write_strategy: WriteStrategy::WriteBack, // Optimal for code formatting
            concurrency_level: std::thread::available_parallelism()
                .map(|p| p.get())
                .unwrap_or(8),
        };
        
        Self::new(config).await
    }
    
    /// Cache formatted code with validation
    pub async fn cache_formatted_code(
        &self,
        file_path: PathBuf,
        original_content: String,
        formatted_content: String,
        config_hash: String,
        language: String,
        processing_time: u64,
    ) -> CacheResult<()> {
        let cache_value = FormattedCode::new(
            original_content,
            formatted_content,
            SystemTime::now(),
            config_hash,
            language,
            processing_time,
        );
        
        let key = PathKey(file_path);
        let ttl = Some(self.config.default_ttl);
        
        self.put(key, cache_value, ttl).await
    }
    
    /// Get formatted code if valid
    pub async fn get_formatted_code(
        &self,
        file_path: &PathBuf,
        current_config_hash: &str,
    ) -> CacheResult<Option<FormattedCode>> {
        let key = PathKey(file_path.clone());
        let cached = self.get(&key).await?;
        
        match cached {
            Some(cached_code) => self.validate_cached_code(cached_code, current_config_hash, &key).await,
            None => Ok(None),
        }
    }
    
    async fn validate_cached_code(
        &self,
        cached_code: FormattedCode,
        current_config_hash: &str,
        key: &PathKey,
    ) -> CacheResult<Option<FormattedCode>> {
        if self.is_config_hash_valid(&cached_code, current_config_hash) {
            Ok(Some(cached_code))
        } else {
            self.remove_stale_entry(key).await?;
            Ok(None)
        }
    }
    
    fn is_config_hash_valid(&self, cached_code: &FormattedCode, current_config_hash: &str) -> bool {
        cached_code.config_hash == current_config_hash
    }
    
    async fn remove_stale_entry(&self, key: &PathKey) -> CacheResult<()> {
        self.remove(key).await
            .with_component_context("CacheManager", "key_removal")
            .with_metadata("key", &format!("{:?}", key))
            .inspect_err(|e| tracing::warn!("Failed to remove cache key during cleanup: {}", e))?;
        Ok(())
    }
}

/// Cache optimization report
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OptimizationReport {
    pub expired_entries_removed: usize,
    pub entries_evicted: usize,
    pub memory_freed: usize,
    pub optimization_time: Duration,
    pub hit_rate_improvement: f64,
}

/// Builder for creating cache managers with custom configuration
pub struct CacheManagerBuilder<K: CacheKey + 'static, V: CacheValue + 'static> {
    config: CacheConfig,
    observers: Vec<Arc<dyn CacheObserver<Key = K, Value = V>>>,
    _key: PhantomData<K>,
    _value: PhantomData<V>,
}

impl<K: CacheKey + 'static, V: CacheValue + 'static> CacheManagerBuilder<K, V> {
    pub fn new() -> Self {
        Self {
            config: CacheConfig::default(),
            observers: Vec::new(),
            _key: PhantomData,
            _value: PhantomData,
        }
    }
    
    pub fn with_config(mut self, config: CacheConfig) -> Self {
        self.config = config;
        self
    }
    
    pub fn with_memory_limit(mut self, max_entries: usize, max_bytes: usize) -> Self {
        self.config.max_memory_entries = max_entries;
        self.config.max_memory_size = max_bytes;
        self
    }
    
    pub fn with_ttl(mut self, default_ttl: Duration, max_ttl: Duration) -> Self {
        self.config.default_ttl = default_ttl;
        self.config.max_ttl = max_ttl;
        self
    }
    
    pub fn with_persistent_cache(mut self, cache_dir: PathBuf) -> Self {
        self.config.enable_persistent = true;
        self.config.persist_directory = Some(cache_dir);
        self
    }
    
    pub fn with_write_strategy(mut self, strategy: WriteStrategy) -> Self {
        self.config.write_strategy = strategy;
        self
    }
    
    pub fn with_observer(mut self, observer: Arc<dyn CacheObserver<Key = K, Value = V>>) -> Self {
        self.observers.push(observer);
        self
    }
    
    pub async fn build(self) -> CacheResult<CacheManager<K, V>> {
        let mut manager = CacheManager::new(self.config).await
            .with_component_context("CacheManager", "clone_creation")
            .chain_err(|_| "Failed to create cloned cache manager".to_string())?;
        
        for observer in self.observers {
            manager.add_observer(observer);
        }
        
        Ok(manager)
    }
}

impl<K: CacheKey + 'static, V: CacheValue + 'static> Default for CacheManagerBuilder<K, V> {
    fn default() -> Self {
        Self::new()
    }
}

// From<CacheError> implementation is in error.rs to avoid conflicts
