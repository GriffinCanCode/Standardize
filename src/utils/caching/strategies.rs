//! Caching strategies for different use cases and performance requirements.
//!
//! This module implements various caching patterns like write-through, write-back,
//! read-through, etc., to optimize for different scenarios.

use super::{
    traits::{CacheStorage, CacheObserver},
    entry::{CacheKey, CacheValue},
    CacheResult, CacheError,
};
use std::{
    sync::Arc,
    time::{Duration, SystemTime},
    collections::HashMap,
};
use tokio::{
    sync::{RwLock, Mutex},
    time::sleep,
};
use tracing::{debug, warn, error};

/// Trait for cache strategies that define how data flows between cache and storage.
#[async_trait::async_trait]
pub trait CacheStrategy: Send + Sync {
    type Key: CacheKey;
    type Value: CacheValue;
    
    /// Get a value from cache or underlying storage
    async fn get(&self, key: &Self::Key) -> CacheResult<Option<Self::Value>>;
    
    /// Put a value into cache and/or storage
    async fn put(&self, key: Self::Key, value: Self::Value, ttl: Option<Duration>) -> CacheResult<()>;
    
    /// Remove a value from cache and storage
    async fn remove(&self, key: &Self::Key) -> CacheResult<bool>;
    
    /// Check if a key exists
    async fn contains_key(&self, key: &Self::Key) -> CacheResult<bool>;
    
    /// Clear all cached data
    async fn clear(&self) -> CacheResult<()>;
    
    /// Flush any pending operations
    async fn flush(&self) -> CacheResult<()>;
    
    /// Get strategy statistics
    async fn stats(&self) -> StrategyStats;
}

/// Statistics for cache strategy performance monitoring.
#[derive(Debug, Clone, Default)]
pub struct StrategyStats {
    pub cache_hits: u64,
    pub cache_misses: u64,
    pub storage_reads: u64,
    pub storage_writes: u64,
    pub pending_writes: usize,
    pub average_response_time: Duration,
    pub error_count: u64,
    pub strategy_type: String,
}

/// Write-through strategy: writes go to both cache and storage synchronously.
pub struct WriteThrough<K: CacheKey, V: CacheValue, C: CacheStorage<Key = K, Value = V>, S: CacheStorage<Key = K, Value = V>> {
    cache: Arc<C>,
    storage: Arc<S>,
    stats: Arc<RwLock<StrategyStats>>,
    observers: Vec<Arc<dyn CacheObserver<Key = K, Value = V>>>,
}

impl<K: CacheKey + 'static, V: CacheValue + 'static, C: CacheStorage<Key = K, Value = V> + 'static, S: CacheStorage<Key = K, Value = V> + 'static> 
WriteThrough<K, V, C, S> {
    pub fn new(cache: Arc<C>, storage: Arc<S>) -> Self {
        Self {
            cache,
            storage,
            stats: Arc::new(RwLock::new(StrategyStats {
                strategy_type: "WriteThrough".to_string(),
                ..Default::default()
            })),
            observers: Vec::new(),
        }
    }
    
    pub fn with_observer(mut self, observer: Arc<dyn CacheObserver<Key = K, Value = V>>) -> Self {
        self.observers.push(observer);
        self
    }
    
    async fn notify_hit(&self, key: &K, value: &V) {
        for observer in &self.observers {
            observer.on_hit(key, value).await;
        }
    }
    
    async fn notify_miss(&self, key: &K) {
        for observer in &self.observers {
            observer.on_miss(key).await;
        }
    }
    
    async fn notify_error(&self, error: &CacheError) {
        for observer in &self.observers {
            observer.on_error(error).await;
        }
    }

    /// Try cache get and return value if found, handling stats and notifications.
    async fn try_cache_get(&self, key: &K) -> Option<V> {
        match self.cache.get(key).await {
            Ok(Some(value)) => {
                let mut stats = self.stats.write().await;
                stats.cache_hits += 1;
                self.notify_hit(key, &value).await;
                Some(value)
            }
            Ok(None) => {
                self.notify_miss(key).await;
                None
            }
            Err(e) => {
                warn!("Cache read error: {}", e);
                self.notify_error(&e).await;
                None
            }
        }
    }

    /// Try storage get with cache promotion and stats tracking.
    async fn try_storage_get(&self, key: &K, start: SystemTime) -> CacheResult<Option<V>> {
        match self.storage.get(key).await {
            Ok(Some(value)) => {
                self.update_storage_read_stats(start).await;
                self.promote_to_cache(key.clone(), value.clone()).await;
                Ok(Some(value))
            }
            Ok(None) => {
                self.record_storage_miss().await;
                Ok(None)
            }
            Err(e) => {
                let mut stats = self.stats.write().await;
                stats.error_count += 1;
                self.notify_error(&e).await;
                Err(e)
            }
        }
    }

    /// Update statistics for storage reads.
    async fn update_storage_read_stats(&self, start: SystemTime) {
        let mut stats = self.stats.write().await;
        stats.cache_misses += 1;
        stats.storage_reads += 1;
        
        if let Ok(elapsed) = start.elapsed() {
            let total_ops = stats.cache_hits + stats.cache_misses;
            if total_ops > 0 {
                stats.average_response_time = Duration::from_millis(
                    (stats.average_response_time.as_millis() as u64 * (total_ops - 1) +
                     elapsed.as_millis() as u64) / total_ops
                );
            }
        }
    }

    /// Record storage miss in statistics.
    async fn record_storage_miss(&self) {
        let mut stats = self.stats.write().await;
        stats.cache_misses += 1;
        stats.storage_reads += 1;
    }

    /// Promote value to cache asynchronously.
    async fn promote_to_cache(&self, key: K, value: V) {
        let cache_clone = Arc::clone(&self.cache);
        tokio::spawn(async move {
            if let Err(e) = cache_clone.put(key, value, None).await {
                debug!("Failed to promote to cache: {}", e);
            }
        });
    }
}

#[async_trait::async_trait]
impl<K: CacheKey + 'static, V: CacheValue + 'static, C: CacheStorage<Key = K, Value = V> + 'static, S: CacheStorage<Key = K, Value = V> + 'static> 
CacheStrategy for WriteThrough<K, V, C, S> {
    type Key = K;
    type Value = V;
    
    async fn get(&self, key: &Self::Key) -> CacheResult<Option<Self::Value>> {
        let start = SystemTime::now();
        
        match self.try_cache_get(key).await {
            Some(value) => Ok(Some(value)),
            None => self.try_storage_get(key, start).await,
        }
    }
    
    async fn put(&self, key: Self::Key, value: Self::Value, ttl: Option<Duration>) -> CacheResult<()> {
        let start = SystemTime::now();
        
        let cache_result = self.cache.put(key.clone(), value.clone(), ttl).await;
        let storage_result = self.storage.put(key, value, ttl).await;
        
        self.handle_put_results(cache_result, storage_result, start).await
    }
    
    async fn remove(&self, key: &Self::Key) -> CacheResult<bool> {
        // Remove from both cache and storage
        let cache_result = self.cache.remove(key).await;
        let storage_result = self.storage.remove(key).await;
        
        match (cache_result, storage_result) {
            (Ok(cache_removed), Ok(storage_removed)) => Ok(cache_removed || storage_removed),
            (Err(_), Ok(storage_removed)) => Ok(storage_removed),
            (Ok(cache_removed), Err(_)) => Ok(cache_removed),
            (Err(e), Err(_)) => Err(e),
        }
    }
    
    async fn contains_key(&self, key: &Self::Key) -> CacheResult<bool> {
        // Check cache first
        if self.cache.contains_key(key).await.unwrap_or(false) {
            return Ok(true);
        }
        
        // Check storage
        self.storage.contains_key(key).await
    }
    
    async fn clear(&self) -> CacheResult<()> {
        // Clear both cache and storage
        let cache_result = self.cache.clear().await;
        let storage_result = self.storage.clear().await;
        
        match (cache_result, storage_result) {
            (Ok(()), Ok(())) => Ok(()),
            (Err(e), _) | (_, Err(e)) => Err(e),
        }
    }
    
    async fn flush(&self) -> CacheResult<()> {
        // Write-through doesn't need flushing as writes are synchronous
        Ok(())
    }
    
    async fn stats(&self) -> StrategyStats {
        self.stats.read().await.clone()
    }
}

// Helper methods for WriteThrough
impl<K: CacheKey + 'static, V: CacheValue + 'static, C: CacheStorage<Key = K, Value = V> + 'static, S: CacheStorage<Key = K, Value = V> + 'static> 
WriteThrough<K, V, C, S> {
    async fn handle_put_results(
        &self,
        cache_result: CacheResult<()>,
        storage_result: CacheResult<()>,
        start: SystemTime,
    ) -> CacheResult<()> {
        let mut stats = self.stats.write().await;
        
        match (&cache_result, &storage_result) {
            (Ok(()), Ok(())) => self.handle_both_success(&mut stats, start),
            (Err(cache_err), Ok(())) => self.handle_cache_failure_storage_success(&mut stats, cache_err).await,
            (Ok(()), Err(storage_err)) => self.handle_cache_success_storage_failure(&mut stats, storage_err).await,
            (Err(cache_err), Err(storage_err)) => self.handle_both_failure(&mut stats, cache_err, storage_err).await,
        }
    }
    
    fn handle_both_success(&self, stats: &mut tokio::sync::RwLockWriteGuard<'_, StrategyStats>, start: SystemTime) -> CacheResult<()> {
        stats.storage_writes += 1;
        if let Ok(elapsed) = start.elapsed() {
            stats.average_response_time = Duration::from_millis(
                (stats.average_response_time.as_millis() as u64 * stats.storage_writes.saturating_sub(1) +
                 elapsed.as_millis() as u64) / stats.storage_writes
            );
        }
        Ok(())
    }
    
    async fn handle_cache_failure_storage_success(&self, stats: &mut tokio::sync::RwLockWriteGuard<'_, StrategyStats>, cache_err: &CacheError) -> CacheResult<()> {
        warn!("Cache write failed, but storage succeeded: {}", cache_err);
        stats.error_count += 1;
        stats.storage_writes += 1;
        self.notify_error(cache_err).await;
        Ok(()) // Storage success is good enough
    }
    
    async fn handle_cache_success_storage_failure(&self, stats: &mut tokio::sync::RwLockWriteGuard<'_, StrategyStats>, storage_err: &CacheError) -> CacheResult<()> {
        error!("Storage write failed: {}", storage_err);
        stats.error_count += 1;
        self.notify_error(storage_err).await;
        Err(storage_err.clone())
    }
    
    async fn handle_both_failure(&self, stats: &mut tokio::sync::RwLockWriteGuard<'_, StrategyStats>, cache_err: &CacheError, storage_err: &CacheError) -> CacheResult<()> {
        error!("Both cache and storage writes failed: cache={}, storage={}", cache_err, storage_err);
        stats.error_count += 1;
        self.notify_error(storage_err).await;
        Err(storage_err.clone())
    }
}

/// Write-back strategy: writes go to cache immediately, storage asynchronously.
pub struct WriteBack<K: CacheKey, V: CacheValue, C: CacheStorage<Key = K, Value = V>, S: CacheStorage<Key = K, Value = V>> {
    cache: Arc<C>,
    storage: Arc<S>,
    stats: Arc<RwLock<StrategyStats>>,
    pending_writes: Arc<Mutex<HashMap<K, PendingWrite<V>>>>,
    flush_interval: Duration,
    #[allow(dead_code)]
    observers: Vec<Arc<dyn CacheObserver<Key = K, Value = V>>>,
}

#[derive(Debug, Clone)]
struct PendingWrite<V> {
    value: V,
    ttl: Option<Duration>,
    #[allow(dead_code)]
    timestamp: SystemTime,
    attempts: usize,
}

#[allow(dead_code)]
impl<K: CacheKey + 'static, V: CacheValue + 'static, C: CacheStorage<Key = K, Value = V> + 'static, S: CacheStorage<Key = K, Value = V> + 'static>
WriteBack<K, V, C, S> {
    pub fn new(cache: Arc<C>, storage: Arc<S>, flush_interval: Duration) -> Self {
        let write_back = Self {
            cache,
            storage,
            stats: Arc::new(RwLock::new(StrategyStats {
                strategy_type: "WriteBack".to_string(),
                ..Default::default()
            })),
            pending_writes: Arc::new(Mutex::new(HashMap::new())),
            flush_interval,
            observers: Vec::new(),
        };
        
        // Start background flush task
        write_back.start_flush_task();
        write_back
    }

    /// Extract pending writes for flushing.
    async fn extract_pending_writes(
        pending_writes: &Arc<Mutex<HashMap<K, PendingWrite<V>>>>
    ) -> HashMap<K, PendingWrite<V>> {
        let mut pending = pending_writes.lock().await;
        std::mem::take(&mut *pending)
    }

    /// Flush a batch of writes to storage with retry logic.
    async fn flush_writes_batch(
        writes_to_flush: HashMap<K, PendingWrite<V>>,
        storage: &Arc<S>,
        stats: &Arc<RwLock<StrategyStats>>,
        pending_writes: &Arc<Mutex<HashMap<K, PendingWrite<V>>>>
    ) {
        for (key, pending_write) in writes_to_flush {
            Self::flush_single_write(key, pending_write, storage, stats, pending_writes).await;
        }
    }
    
    async fn flush_single_write(
        key: K,
        pending_write: PendingWrite<V>,
        storage: &Arc<S>,
        stats: &Arc<RwLock<StrategyStats>>,
        pending_writes: &Arc<Mutex<HashMap<K, PendingWrite<V>>>>
    ) {
        match storage.put(key.clone(), pending_write.value.clone(), pending_write.ttl).await {
            Ok(()) => Self::record_successful_flush(stats).await,
            Err(e) => Self::handle_flush_error(key, pending_write, e, pending_writes, stats).await,
        }
    }
    
    async fn record_successful_flush(stats: &Arc<RwLock<StrategyStats>>) {
        let mut stats_guard = stats.write().await;
        stats_guard.storage_writes += 1;
    }
    
    async fn handle_flush_error(
        key: K,
        pending_write: PendingWrite<V>,
        e: CacheError,
        pending_writes: &Arc<Mutex<HashMap<K, PendingWrite<V>>>>,
        stats: &Arc<RwLock<StrategyStats>>
    ) {
        warn!("Failed to flush write for key {}: {}", key, e);
        Self::handle_flush_failure(key, pending_write, pending_writes, stats).await;
    }

    /// Handle flush failure with retry logic.
    async fn handle_flush_failure(
        key: K,
        mut pending_write: PendingWrite<V>,
        pending_writes: &Arc<Mutex<HashMap<K, PendingWrite<V>>>>,
        stats: &Arc<RwLock<StrategyStats>>
    ) {
        if pending_write.attempts < 3 {
            pending_write.attempts += 1;
            let mut pending = pending_writes.lock().await;
            pending.insert(key, pending_write);
        } else {
            error!("Giving up on write for key {} after {} attempts", key, pending_write.attempts);
            let mut stats_guard = stats.write().await;
            stats_guard.error_count += 1;
        }
    }
    
    fn start_flush_task(&self) {
        let storage = Arc::clone(&self.storage);
        let pending_writes = Arc::clone(&self.pending_writes);
        let stats = Arc::clone(&self.stats);
        let interval = self.flush_interval;
        
        tokio::spawn(async move {
            loop {
                sleep(interval).await;
                
                let writes_to_flush = Self::extract_pending_writes(&pending_writes).await;
                if !writes_to_flush.is_empty() {
                    debug!("Flushing {} pending writes to storage", writes_to_flush.len());
                    Self::flush_writes_batch(writes_to_flush, &storage, &stats, &pending_writes).await;
                }
            }
        });
    }
}

#[async_trait::async_trait]
impl<K: CacheKey + 'static, V: CacheValue + 'static, C: CacheStorage<Key = K, Value = V> + 'static, S: CacheStorage<Key = K, Value = V> + 'static>
CacheStrategy for WriteBack<K, V, C, S> {
    type Key = K;
    type Value = V;
    
    async fn get(&self, key: &Self::Key) -> CacheResult<Option<Self::Value>> {
        match self.try_cache_get(key).await {
            Some(value) => Ok(Some(value)),
            None => self.try_storage_get_with_promotion(key).await,
        }
    }
    
    async fn clear(&self) -> CacheResult<()> {
        // Clear both cache and pending writes, then clear storage
        self.cache.clear().await?;
        {
            let mut pending = self.pending_writes.lock().await;
            pending.clear();
        }
        self.storage.clear().await?;
        Ok(())
    }
    
    async fn flush(&self) -> CacheResult<()> {
        // Flush all pending writes to storage
        let pending_writes = {
            let mut pending = self.pending_writes.lock().await;
            std::mem::take(&mut *pending)
        };
        
        for (key, pending_write) in pending_writes {            
            if let Err(e) = self.storage.put(key.clone(), pending_write.value, pending_write.ttl).await {
                // If flush fails, we can't recover the value since it was moved, so just create a generic error
                return Err(e);
            }
        }
        
        // Flush operations are handled by the strategy itself
        // Arc doesn't have a flush method, so we don't need to flush the underlying storages
        Ok(())
    }
    
    async fn stats(&self) -> StrategyStats {
        let stats = self.stats.read().await;
        stats.clone()
    }
    
    async fn put(&self, key: <WriteBack<K, V, C, S> as CacheStrategy>::Key, value: <WriteBack<K, V, C, S> as CacheStrategy>::Value, ttl: Option<Duration>) -> CacheResult<()> {
        // Write to cache immediately
        self.cache.put(key.clone(), value.clone(), ttl).await?;
        
        // Schedule storage write
        {
            let mut pending = self.pending_writes.lock().await;
            pending.insert(key, PendingWrite {
                value,
                ttl,
                timestamp: SystemTime::now(),
                attempts: 0,
            });
            
            let mut stats = self.stats.write().await;
            stats.pending_writes = pending.len();
        }
        
        Ok(())
    }
    
    async fn remove(&self, key: &<WriteBack<K, V, C, S> as CacheStrategy>::Key) -> CacheResult<bool> {
        // Remove from cache
        let cache_removed = self.cache.remove(key).await.unwrap_or(false);
        
        // Remove from pending writes
        {
            let mut pending = self.pending_writes.lock().await;
            pending.remove(key);
        }
        
        // Schedule storage removal
        let key_clone = key.clone();
        let storage = Arc::clone(&self.storage);
        tokio::spawn(async move {
            if let Err(e) = storage.remove(&key_clone).await {
                warn!("Failed to remove key {} from storage: {}", key_clone, e);
            }
        });
        
        Ok(cache_removed)
    }
    
    async fn contains_key(&self, key: &<WriteBack<K, V, C, S> as CacheStrategy>::Key) -> CacheResult<bool> {
        // Check cache first (most up-to-date)
        if self.cache.contains_key(key).await.unwrap_or(false) {
            return Ok(true);
        }
        
        // Check pending writes
        {
            let pending = self.pending_writes.lock().await;
            if pending.contains_key(key) {
                return Ok(true);
            }
        }
        
        // Check storage
        self.storage.contains_key(key).await
    }
    
}

// Implementation methods for WriteBack strategy
impl<K: CacheKey + 'static, V: CacheValue + 'static, C: CacheStorage<Key = K, Value = V> + 'static, S: CacheStorage<Key = K, Value = V> + 'static>
WriteBack<K, V, C, S> {
    async fn try_cache_get(&self, key: &K) -> Option<V> {
        match self.cache.get(key).await {
            Ok(Some(value)) => {
                self.record_cache_hit().await;
                Some(value)
            }
            Ok(None) => None,
            Err(e) => {
                warn!("Cache read error: {}", e);
                None
            }
        }
    }
    
    async fn try_storage_get_with_promotion(&self, key: &K) -> CacheResult<Option<V>> {
        match self.storage.get(key).await {
            Ok(Some(value)) => {
                self.record_storage_hit().await;
                self.promote_to_cache(key, &value).await;
                Ok(Some(value))
            }
            Ok(None) => {
                self.record_storage_miss().await;
                Ok(None)
            }
            Err(e) => {
                self.record_storage_error().await;
                Err(e)
            }
        }
    }
    
    async fn record_cache_hit(&self) {
        let mut stats = self.stats.write().await;
        stats.cache_hits += 1;
    }
    
    async fn record_storage_hit(&self) {
        let mut stats = self.stats.write().await;
        stats.cache_misses += 1;
        stats.storage_reads += 1;
    }
    
    async fn record_storage_miss(&self) {
        let mut stats = self.stats.write().await;
        stats.cache_misses += 1;
        stats.storage_reads += 1;
    }
    
    async fn record_storage_error(&self) {
        let mut stats = self.stats.write().await;
        stats.error_count += 1;
    }
    
    async fn promote_to_cache(&self, key: &K, value: &V) {
        let _ = self.cache.put(key.clone(), value.clone(), None).await;
    }
    
    async fn put(&self, key: <WriteBack<K, V, C, S> as CacheStrategy>::Key, value: <WriteBack<K, V, C, S> as CacheStrategy>::Value, ttl: Option<Duration>) -> CacheResult<()> {
        // Write to cache immediately
        self.cache.put(key.clone(), value.clone(), ttl).await?;
        
        // Schedule storage write
        {
            let mut pending = self.pending_writes.lock().await;
            pending.insert(key, PendingWrite {
                value,
                ttl,
                timestamp: SystemTime::now(),
                attempts: 0,
            });
            
            let mut stats = self.stats.write().await;
            stats.pending_writes = pending.len();
        }
        
        Ok(())
    }
    
    async fn remove(&self, key: &<WriteBack<K, V, C, S> as CacheStrategy>::Key) -> CacheResult<bool> {
        // Remove from cache
        let cache_removed = self.cache.remove(key).await.unwrap_or(false);
        
        // Remove from pending writes
        {
            let mut pending = self.pending_writes.lock().await;
            pending.remove(key);
        }
        
        // Remove from storage asynchronously
        let storage = Arc::clone(&self.storage);
        let key_clone = key.clone();
        tokio::spawn(async move {
            if let Err(e) = storage.remove(&key_clone).await {
                warn!("Failed to remove key {} from storage: {}", key_clone, e);
            }
        });
        
        Ok(cache_removed)
    }
    
    async fn contains_key(&self, key: &<WriteBack<K, V, C, S> as CacheStrategy>::Key) -> CacheResult<bool> {
        // Check cache first (most up-to-date)
        if self.cache.contains_key(key).await.unwrap_or(false) {
            return Ok(true);
        }
        
        // Check pending writes
        {
            let pending = self.pending_writes.lock().await;
            if pending.contains_key(key) {
                return Ok(true);
            }
        }
        
        // Check storage
        self.storage.contains_key(key).await
    }
    
    async fn clear(&self) -> CacheResult<()> {
        // Clear cache
        self.cache.clear().await?;
        
        // Clear pending writes
        {
            let mut pending = self.pending_writes.lock().await;
            pending.clear();
        }
        
        // Clear storage asynchronously
        let storage = Arc::clone(&self.storage);
        tokio::spawn(async move {
            if let Err(e) = storage.clear().await {
                warn!("Failed to clear storage: {}", e);
            }
        });
        
        Ok(())
    }
    
    async fn flush(&self) -> CacheResult<()> {
        let writes_to_flush = {
            let mut pending = self.pending_writes.lock().await;
            let current_writes = std::mem::take(&mut *pending);
            current_writes
        };
        
        for (key, pending_write) in writes_to_flush {
            self.storage.put(key, pending_write.value, pending_write.ttl).await?;
        }
        
        let mut stats = self.stats.write().await;
        stats.pending_writes = 0;
        
        Ok(())
    }
    
    async fn stats(&self) -> StrategyStats {
        let mut stats = self.stats.read().await.clone();
        let pending = self.pending_writes.lock().await;
        stats.pending_writes = pending.len();
        stats
    }
}

/// Write-around strategy: writes bypass cache and go directly to storage.
pub struct WriteAround<K: CacheKey, V: CacheValue, C: CacheStorage<Key = K, Value = V>, S: CacheStorage<Key = K, Value = V>> {
    cache: Arc<C>,
    storage: Arc<S>,
    stats: Arc<RwLock<StrategyStats>>,
}

impl<K: CacheKey + 'static, V: CacheValue + 'static, C: CacheStorage<Key = K, Value = V> + 'static, S: CacheStorage<Key = K, Value = V> + 'static>
WriteAround<K, V, C, S> {
    pub fn new(cache: Arc<C>, storage: Arc<S>) -> Self {
        Self {
            cache,
            storage,
            stats: Arc::new(RwLock::new(StrategyStats {
                strategy_type: "WriteAround".to_string(),
                ..Default::default()
            })),
        }
    }
}

#[async_trait::async_trait]
impl<K: CacheKey + 'static, V: CacheValue + 'static, C: CacheStorage<Key = K, Value = V> + 'static, S: CacheStorage<Key = K, Value = V> + 'static>
CacheStrategy for WriteAround<K, V, C, S> {
    type Key = K;
    type Value = V;
    
    async fn get(&self, key: &Self::Key) -> CacheResult<Option<Self::Value>> {
        // Try cache first
        if let Ok(Some(value)) = self.cache.get(key).await {
            let mut stats = self.stats.write().await;
            stats.cache_hits += 1;
            return Ok(Some(value));
        }
        
        // Try storage
        match self.storage.get(key).await {
            Ok(Some(value)) => {
                let mut stats = self.stats.write().await;
                stats.cache_misses += 1;
                stats.storage_reads += 1;
                
                // Don't promote to cache in write-around strategy
                Ok(Some(value))
            }
            Ok(None) => {
                let mut stats = self.stats.write().await;
                stats.cache_misses += 1;
                stats.storage_reads += 1;
                Ok(None)
            }
            Err(e) => {
                let mut stats = self.stats.write().await;
                stats.error_count += 1;
                Err(e)
            }
        }
    }
    
    async fn put(&self, key: Self::Key, value: Self::Value, ttl: Option<Duration>) -> CacheResult<()> {
        // Write directly to storage, bypass cache
        self.storage.put(key, value, ttl).await?;
        
        let mut stats = self.stats.write().await;
        stats.storage_writes += 1;
        
        Ok(())
    }
    
    async fn remove(&self, key: &Self::Key) -> CacheResult<bool> {
        // Remove from both cache and storage
        let cache_removed = self.cache.remove(key).await.unwrap_or(false);
        let storage_removed = self.storage.remove(key).await.unwrap_or(false);
        
        Ok(cache_removed || storage_removed)
    }
    
    async fn contains_key(&self, key: &Self::Key) -> CacheResult<bool> {
        // Check storage first since cache might not have latest data
        if self.storage.contains_key(key).await.unwrap_or(false) {
            return Ok(true);
        }
        
        self.cache.contains_key(key).await
    }
    
    async fn clear(&self) -> CacheResult<()> {
        let cache_result = self.cache.clear().await;
        let storage_result = self.storage.clear().await;
        
        match (cache_result, storage_result) {
            (Ok(()), Ok(())) => Ok(()),
            (Err(e), _) | (_, Err(e)) => Err(e),
        }
    }
    
    async fn flush(&self) -> CacheResult<()> {
        // No pending operations in write-around
        Ok(())
    }
    
    async fn stats(&self) -> StrategyStats {
        self.stats.read().await.clone()
    }
}

/// Read-through strategy: reads from storage on cache miss and populates cache.
pub struct ReadThrough<K: CacheKey, V: CacheValue, C: CacheStorage<Key = K, Value = V>, S: CacheStorage<Key = K, Value = V>> {
    cache: Arc<C>,
    storage: Arc<S>,
    stats: Arc<RwLock<StrategyStats>>,
}

impl<K: CacheKey + 'static, V: CacheValue + 'static, C: CacheStorage<Key = K, Value = V> + 'static, S: CacheStorage<Key = K, Value = V> + 'static>
ReadThrough<K, V, C, S> {
    pub fn new(cache: Arc<C>, storage: Arc<S>) -> Self {
        Self {
            cache,
            storage,
            stats: Arc::new(RwLock::new(StrategyStats {
                strategy_type: "ReadThrough".to_string(),
                ..Default::default()
            })),
        }
    }
}

#[async_trait::async_trait]
impl<K: CacheKey + 'static, V: CacheValue + 'static, C: CacheStorage<Key = K, Value = V> + 'static, S: CacheStorage<Key = K, Value = V> + 'static>
CacheStrategy for ReadThrough<K, V, C, S> {
    type Key = K;
    type Value = V;
    
    async fn get(&self, key: &Self::Key) -> CacheResult<Option<Self::Value>> {
        // Always try cache first
        match self.cache.get(key).await {
            Ok(Some(value)) => {
                let mut stats = self.stats.write().await;
                stats.cache_hits += 1;
                return Ok(Some(value));
            }
            Ok(None) => {
                // Cache miss - read through to storage
            }
            Err(e) => {
                warn!("Cache read error: {}", e);
            }
        }
        
        // Read from storage and populate cache
        match self.storage.get(key).await {
            Ok(Some(value)) => {
                let mut stats = self.stats.write().await;
                stats.cache_misses += 1;
                stats.storage_reads += 1;
                
                // Populate cache
                if let Err(e) = self.cache.put(key.clone(), value.clone(), None).await {
                    debug!("Failed to populate cache: {}", e);
                }
                
                Ok(Some(value))
            }
            Ok(None) => {
                let mut stats = self.stats.write().await;
                stats.cache_misses += 1;
                stats.storage_reads += 1;
                Ok(None)
            }
            Err(e) => {
                let mut stats = self.stats.write().await;
                stats.error_count += 1;
                Err(e)
            }
        }
    }
    
    async fn put(&self, key: Self::Key, value: Self::Value, ttl: Option<Duration>) -> CacheResult<()> {
        // Write to cache only (storage is read-only in this pattern)
        self.cache.put(key, value, ttl).await
    }
    
    async fn remove(&self, key: &Self::Key) -> CacheResult<bool> {
        // Remove from cache only
        self.cache.remove(key).await
    }
    
    async fn contains_key(&self, key: &Self::Key) -> CacheResult<bool> {
        // Check cache first
        if self.cache.contains_key(key).await.unwrap_or(false) {
            return Ok(true);
        }
        
        // Check storage
        self.storage.contains_key(key).await
    }
    
    async fn clear(&self) -> CacheResult<()> {
        // Clear cache only
        self.cache.clear().await
    }
    
    async fn flush(&self) -> CacheResult<()> {
        // No writes to flush
        Ok(())
    }
    
    async fn stats(&self) -> StrategyStats {
        self.stats.read().await.clone()
    }
}
