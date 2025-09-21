//! Storage backend implementations for the caching system.
//!
//! This module provides various storage strategies optimized for different use cases,
//! from high-performance in-memory caches to persistent disk-based storage.

use super::{
    traits::{CacheStorage, CacheCapacity, CacheStatistics, Cacheable},
    entry::{CacheEntry, CacheKey, CacheValue},
    CacheConfig, CacheResult, CacheError,
};
use crate::error::ResultExt;
use dashmap::DashMap;
use serde::{Serialize, Deserialize};
use std::{
    collections::{HashMap, VecDeque},
    path::PathBuf,
    sync::{
        atomic::{AtomicUsize, Ordering},
        Arc, RwLock,
    },
    time::{Duration, SystemTime},
};
use tokio::{
    fs,
    sync::{RwLock as AsyncRwLock, Semaphore},
};
use tracing::{debug, warn};

/// High-performance in-memory cache storage using modern concurrent data structures.
pub struct MemoryStorage<K: CacheKey, V: CacheValue> {
    /// Primary storage using DashMap for excellent concurrent performance
    storage: DashMap<K, CacheEntry<V>>,
    
    /// Configuration
    config: CacheConfig,
    
    /// Current memory usage tracking
    memory_usage: AtomicUsize,
    
    /// Access tracking for eviction policies
    access_order: Arc<RwLock<VecDeque<K>>>,
    
    /// Statistics tracking
    stats: Arc<AsyncRwLock<CacheStatistics>>,
    
    /// Cleanup semaphore to prevent concurrent cleanup operations
    cleanup_semaphore: Semaphore,
}

impl<K: CacheKey + 'static, V: CacheValue + 'static> MemoryStorage<K, V> {
    /// Create a new memory storage with the given configuration
    pub fn new(config: CacheConfig) -> Self {
        let expected_capacity = config.max_memory_entries;
        
        Self {
            storage: DashMap::with_capacity_and_shard_amount(
                expected_capacity,
                config.concurrency_level,
            ),
            config,
            memory_usage: AtomicUsize::new(0),
            access_order: Arc::new(RwLock::new(VecDeque::with_capacity(expected_capacity))),
            stats: Arc::new(AsyncRwLock::new(CacheStatistics::new())),
            cleanup_semaphore: Semaphore::new(1),
        }
    }
    
    /// Update memory usage tracking
    fn update_memory_usage(&self, delta: isize) {
        if delta > 0 {
            self.memory_usage.fetch_add(delta as usize, Ordering::Relaxed);
        } else {
            self.memory_usage.fetch_sub((-delta) as usize, Ordering::Relaxed);
        }
    }
    
    /// Check if we need to evict entries
    fn needs_eviction(&self) -> bool {
        let current_entries = self.storage.len();
        let current_memory = self.memory_usage.load(Ordering::Relaxed);
        
        current_entries >= self.config.max_memory_entries ||
        current_memory >= self.config.max_memory_size
    }
    
    /// Perform LRU eviction
    async fn evict_lru_entries(&self, target_count: usize) -> CacheResult<usize> {
        let _permit = self.cleanup_semaphore.try_acquire()
            .map_err(|_| CacheError::Storage("Cleanup already in progress".into()))?;
        
        let evicted = self.remove_lru_entries(target_count).await
            .with_component_context("MemoryStorage", "lru_eviction")
            .with_metadata("target_count", target_count.to_string())
            .chain_err(|_| format!("Failed to evict {} LRU entries from memory storage", target_count))?;
        self.update_eviction_stats(evicted).await;
        
        debug!("Evicted {} LRU entries from memory cache", evicted);
        Ok(evicted)
    }

    /// Remove LRU entries and return count of removed entries.
    async fn remove_lru_entries(&self, target_count: usize) -> CacheResult<usize> {
        let mut access_order = self.access_order.write()
            .map_err(|_| CacheError::Storage("Failed to acquire access order lock".into()))
            .with_component_context("MemoryStorage", "access_order_lock")
            .chain_err(|_| "Failed to acquire access order lock for LRU tracking".to_string())?;
        
        let mut evicted = 0;
        while evicted < target_count && !access_order.is_empty() {
            if let Some(key) = access_order.pop_front() {
                if let Some((_, entry)) = self.storage.remove(&key) {
                    self.update_memory_usage(-(entry.memory_size() as isize));
                    evicted += 1;
                }
            }
        }
        
        Ok(evicted)
    }

    /// Update eviction statistics.
    async fn update_eviction_stats(&self, evicted_count: usize) {
        if evicted_count > 0 {
            let mut stats = self.stats.write().await;
            for _ in 0..evicted_count {
                stats.record_eviction();
            }
        }
    }
    
    /// Update access order for LRU tracking
    fn update_access_order(&self, key: &K) {
        if let Ok(mut access_order) = self.access_order.write() {
            // Remove key from current position (if exists)
            access_order.retain(|k| k != key);
            // Add to back (most recently used)
            access_order.push_back(key.clone());
            
            // Limit size to prevent unbounded growth
            let max_tracking = self.config.max_memory_entries;
            while access_order.len() > max_tracking {
                access_order.pop_front();
            }
        }
    }
    
    /// Clean up expired entries
    #[allow(dead_code)]
    async fn cleanup_expired(&self) -> CacheResult<usize> {
        let _permit = self.cleanup_semaphore.try_acquire()
            .map_err(|_| CacheError::Storage("Cleanup already in progress".into()))?;
        
        let expired_keys = self.find_expired_keys();
        let removed = self.remove_expired_entries(expired_keys).await;
        
        if removed > 0 {
            debug!("Cleaned up {} expired entries from memory cache", removed);
        }
        
        Ok(removed)
    }

    /// Find all expired entry keys.
    #[allow(dead_code)]
    fn find_expired_keys(&self) -> Vec<K> {
        let now = SystemTime::now();
        self.storage
            .iter()
            .filter(|entry| {
                let value = entry.value();
                value.is_expired() || value.expires_at.is_some_and(|expiry| expiry <= now)
            })
            .map(|entry| entry.key().clone())
            .collect()
    }

    /// Remove expired entries and return count removed.
    #[allow(dead_code)]
    async fn remove_expired_entries(&self, expired_keys: Vec<K>) -> usize {
        let mut removed = 0;
        for key in expired_keys {
            if let Some((_, entry)) = self.storage.remove(&key) {
                self.update_memory_usage(-(entry.memory_size() as isize));
                removed += 1;
                
                // Update statistics
                let mut stats = self.stats.write().await;
                stats.record_expiration();
            }
        }
        removed
    }
}

#[async_trait::async_trait]
impl<K: CacheKey + 'static, V: CacheValue + 'static> CacheStorage for MemoryStorage<K, V> {
    type Key = K;
    type Value = V;
    
    async fn get(&self, key: &Self::Key) -> CacheResult<Option<Self::Value>> {
        let mut stats = self.stats.write().await;
        let entry_result = self.get_entry(key, &mut stats).await;
        
        match entry_result {
            Some(value) => {
                stats.record_hit();
                Ok(Some(value))
            }
            None => {
                stats.record_miss();
                Ok(None)
            }
        }
    }
    
    async fn put(&self, key: Self::Key, value: Self::Value, ttl: Option<Duration>) -> CacheResult<()> {
        self.maybe_evict_entries().await?;
        let entry = self.create_cache_entry(value, ttl);
        let entry_size = entry.memory_size();
        
        let _was_update = self.insert_or_update_entry(key.clone(), entry, entry_size);
        
        self.update_access_order(&key);
        self.update_put_statistics().await;
        
        Ok(())
    }
    
    async fn remove(&self, key: &Self::Key) -> CacheResult<bool> {
        if let Some((_, entry)) = self.storage.remove(key) {
            self.update_memory_usage(-(entry.memory_size() as isize));
            
            // Remove from access order
            if let Ok(mut access_order) = self.access_order.write() {
                access_order.retain(|k| k != key);
            }
            
            let mut stats = self.stats.write().await;
            stats.record_remove();
            stats.total_entries = self.storage.len();
            stats.memory_usage = self.memory_usage.load(Ordering::Relaxed);
            
            Ok(true)
        } else {
            Ok(false)
        }
    }
    
    async fn contains_key(&self, key: &Self::Key) -> CacheResult<bool> {
        if let Some(entry) = self.storage.get(key) {
            if entry.is_expired() {
                // Remove expired entry
                drop(entry);
                self.storage.remove(key);
                Ok(false)
            } else {
                Ok(true)
            }
        } else {
            Ok(false)
        }
    }
    
    async fn clear(&self) -> CacheResult<()> {
        self.storage.clear();
        self.memory_usage.store(0, Ordering::Relaxed);
        
        if let Ok(mut access_order) = self.access_order.write() {
            access_order.clear();
        }
        
        let mut stats = self.stats.write().await;
        *stats = CacheStatistics::new();
        
        Ok(())
    }
    
    async fn len(&self) -> CacheResult<usize> {
        Ok(self.storage.len())
    }
    
    #[allow(dead_code)]
    async fn capacity(&self) -> CacheResult<CacheCapacity> {
        let current_entries = self.storage.len();
        let current_memory = self.memory_usage.load(Ordering::Relaxed);
        
        Ok(CacheCapacity {
            max_entries: Some(self.config.max_memory_entries),
            max_memory: Some(self.config.max_memory_size),
            current_entries,
            current_memory,
            available_entries: Some(self.config.max_memory_entries.saturating_sub(current_entries)),
            available_memory: Some(self.config.max_memory_size.saturating_sub(current_memory)),
        })
    }
    
    async fn expired_keys(&self) -> CacheResult<Vec<Self::Key>> {
        let now = SystemTime::now();
        let mut expired = Vec::new();
        
        for entry in self.storage.iter() {
            if entry.value().is_expired() || 
               entry.value().expires_at.is_some_and(|expiry| expiry <= now) {
                expired.push(entry.key().clone());
            }
        }
        
        Ok(expired)
    }
    
    async fn get_batch(&self, keys: &[Self::Key]) -> CacheResult<Vec<(Self::Key, Option<Self::Value>)>> {
        let mut results = Vec::with_capacity(keys.len());
        
        for key in keys {
            let value = self.get(key).await?;
            results.push((key.clone(), value));
        }
        
        Ok(results)
    }
    
    async fn put_batch(&self, entries: Vec<(Self::Key, Self::Value, Option<Duration>)>) -> CacheResult<()> {
        for (key, value, ttl) in entries {
            self.put(key, value, ttl).await?;
        }
        Ok(())
    }
    
    async fn remove_batch(&self, keys: &[Self::Key]) -> CacheResult<usize> {
        let mut removed = 0;
        for key in keys {
            if self.remove(key).await? {
                removed += 1;
            }
        }
        Ok(removed)
    }
}

// Helper methods for MemoryStorage
impl<K: CacheKey + 'static, V: CacheValue + 'static> MemoryStorage<K, V> {
    /// Get entry with proper expiration handling
    async fn get_entry(&self, key: &K, _stats: &mut tokio::sync::RwLockWriteGuard<'_, CacheStatistics>) -> Option<V> {
        let mut entry = self.storage.get_mut(key)?;
        
        if self.is_entry_expired(&entry) {
            self.handle_expired_entry(key, entry);
            return None;
        }
        
        self.update_entry_access(&mut entry, key)
    }
    
    /// Check if an entry has expired
    fn is_entry_expired(&self, entry: &CacheEntry<V>) -> bool {
        entry.is_expired()
    }
    
    /// Handle an expired entry by removing it
    fn handle_expired_entry(&self, key: &K, entry: dashmap::mapref::one::RefMut<K, CacheEntry<V>>) {
        drop(entry); // Release the lock
        self.storage.remove(key);
    }
    
    /// Update entry access and return value
    fn update_entry_access(&self, entry: &mut dashmap::mapref::one::RefMut<K, CacheEntry<V>>, key: &K) -> Option<V> {
        entry.record_access();
        let value = entry.value.clone();
        let _ = entry; // Release the lock early
        
        self.update_access_order(key);
        Some(value)
    }
    
    /// Check if eviction is needed
    async fn maybe_evict_entries(&self) -> CacheResult<()> {
        if self.needs_eviction() {
            let evict_count = (self.config.max_memory_entries as f64 * 0.1).ceil() as usize;
            self.evict_lru_entries(evict_count).await
                .with_component_context("MemoryStorage", "capacity_eviction")
                .with_metadata("evict_count", evict_count.to_string())
                .inspect_err(|e| warn!("Failed to evict entries during capacity management: {}", e))?;
        }
        Ok(())
    }
    
    /// Create a cache entry with optional TTL
    fn create_cache_entry(&self, value: V, ttl: Option<Duration>) -> CacheEntry<V> {
        match ttl {
            Some(ttl) => CacheEntry::with_ttl(value, ttl),
            None => CacheEntry::new(value),
        }
    }
    
    /// Insert or update an entry in storage
    fn insert_or_update_entry(&self, key: K, entry: CacheEntry<V>, entry_size: usize) -> bool {
        if let Some(mut existing) = self.storage.get_mut(&key) {
            let old_size = existing.memory_size();
            existing.update_value(entry.value.clone());
            self.update_memory_usage(entry_size as isize - old_size as isize);
            true
        } else {
            self.storage.insert(key, entry);
            self.update_memory_usage(entry_size as isize);
            false
        }
    }
    
    /// Update statistics after putting an entry
    async fn update_put_statistics(&self) {
        let mut stats = self.stats.write().await;
        stats.record_put();
        stats.total_entries = self.storage.len();
        stats.memory_usage = self.memory_usage.load(Ordering::Relaxed);
    }
}

/// Persistent storage backend for long-term caching.
pub struct PersistentStorage<K: CacheKey, V: CacheValue> {
    /// Base directory for cache files
    cache_dir: PathBuf,
    
    /// Configuration
    config: CacheConfig,
    
    /// Index of cache entries (key -> metadata)
    index: AsyncRwLock<HashMap<K, CacheMetadata>>,
    
    /// Statistics
    stats: Arc<AsyncRwLock<CacheStatistics>>,
    
    /// Type marker for V
    _phantom: std::marker::PhantomData<V>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct CacheMetadata {
    file_path: PathBuf,
    created_at: SystemTime,
    last_accessed: SystemTime,
    expires_at: Option<SystemTime>,
    size: usize,
    is_compressed: bool,
}

impl<K: CacheKey + 'static, V: CacheValue + 'static> PersistentStorage<K, V> {
    /// Create a new persistent storage
    pub async fn new(cache_dir: PathBuf, config: CacheConfig) -> CacheResult<Self> {
        // Ensure cache directory exists
        fs::create_dir_all(&cache_dir).await?;
        
        let storage = Self {
            cache_dir,
            config,
            index: AsyncRwLock::new(HashMap::new()),
            stats: Arc::new(AsyncRwLock::new(CacheStatistics::new())),
            _phantom: std::marker::PhantomData,
        };
        
        // Load existing index
        storage.load_index().await?;
        
        Ok(storage)
    }
    
    /// Load index from disk
    async fn load_index(&self) -> CacheResult<()> {
        let index_path = self.cache_dir.join("index.json");
        
        if !index_path.exists() {
            return Ok(());
        }
        
        let content = fs::read_to_string(&index_path).await?;
        let loaded_index: HashMap<K, CacheMetadata> = serde_json::from_str(&content)
            .map_err(|e| CacheError::Serialization(e.to_string()))?;
        
        let mut index = self.index.write().await;
        *index = loaded_index;
        
        debug!("Loaded {} entries from persistent cache index", index.len());
        Ok(())
    }
    
    /// Save index to disk
    async fn save_index(&self) -> CacheResult<()> {
        let index_path = self.cache_dir.join("index.json");
        let index = self.index.read().await;
        
        let content = serde_json::to_string_pretty(&*index)
            .map_err(|e| CacheError::Serialization(e.to_string()))?;
        
        fs::write(&index_path, content).await?;
        Ok(())
    }
    
    /// Get the file path for a cache key
    fn get_file_path(&self, key: &K) -> PathBuf {
        let key_hash = {
            use std::hash::Hasher;
            let mut hasher = std::collections::hash_map::DefaultHasher::new();
            key.hash(&mut hasher);
            hasher.finish()
        };
        
        let filename = format!("{:016x}.cache", key_hash);
        self.cache_dir.join(filename)
    }
    
    /// Clean up expired files
    #[allow(dead_code)]
    async fn cleanup_expired_files(&self) -> CacheResult<usize> {
        let now = SystemTime::now();
        let mut to_remove = Vec::new();
        
        {
            let index = self.index.read().await;
            for (key, metadata) in index.iter() {
                if let Some(expires_at) = metadata.expires_at {
                    if expires_at <= now {
                        to_remove.push(key.clone());
                    }
                }
            }
        }
        
        let mut removed = 0;
        for key in to_remove {
            if self.remove(&key).await? {
                removed += 1;
            }
        }
        
        Ok(removed)
    }
}

#[async_trait::async_trait]
impl<K: CacheKey + 'static, V: CacheValue + 'static> CacheStorage for PersistentStorage<K, V> {
    type Key = K;
    type Value = V;
    
    async fn get(&self, key: &<PersistentStorage<K, V> as CacheStorage>::Key) -> CacheResult<Option<<PersistentStorage<K, V> as CacheStorage>::Value>> {
        let metadata = self.get_metadata(key).await;
        
        let metadata = match metadata {
            Some(meta) => meta,
            None => {
                self.record_miss().await;
                return Ok(None);
            }
        };
        
        if self.is_metadata_expired(&metadata) {
            return self.handle_expired_metadata(key).await;
        }
        
        let content = self.read_cache_file(key, &metadata).await?;
        let entry = self.deserialize_entry(&content, &metadata)?;
        
        self.update_access_time(key).await;
        self.record_hit().await;
        
        Ok(Some(entry.value))
    }
    
    async fn put(&self, key: <PersistentStorage<K, V> as CacheStorage>::Key, value: <PersistentStorage<K, V> as CacheStorage>::Value, ttl: Option<Duration>) -> CacheResult<()> {
        let entry = CacheEntry::new(value);
        let content = bincode::serialize(&entry)
            .map_err(|e| CacheError::Serialization(e.to_string()))?;
        
        let file_path = self.get_file_path(&key);
        let metadata = CacheMetadata {
            file_path: file_path.clone(),
            size: content.len(),
            created_at: SystemTime::now(),
            last_accessed: SystemTime::now(),
            expires_at: ttl.map(|d| SystemTime::now() + d),
            is_compressed: false,
        };
        
        // Write data to file
        fs::write(&file_path, &content).await
            .map_err(|e| CacheError::Io(std::sync::Arc::new(e)))?;
        
        // Update index
        {
            let mut index = self.index.write().await;
            index.insert(key, metadata);
        }
        
        Ok(())
    }
    
    async fn remove(&self, key: &<PersistentStorage<K, V> as CacheStorage>::Key) -> CacheResult<bool> {
        let mut index = self.index.write().await;
        
        if let Some(metadata) = index.remove(key) {
            // Remove file
            if let Err(e) = fs::remove_file(&metadata.file_path).await {
                warn!("Failed to remove cache file {:?}: {}", metadata.file_path, e);
            }
            Ok(true)
        } else {
            Ok(false)
        }
    }
    
    async fn contains_key(&self, key: &<PersistentStorage<K, V> as CacheStorage>::Key) -> CacheResult<bool> {
        let index = self.index.read().await;
        Ok(index.contains_key(key))
    }
    
    async fn clear(&self) -> CacheResult<()> {
        let mut index = self.index.write().await;
        
        for metadata in index.values() {
            if let Err(e) = fs::remove_file(&metadata.file_path).await {
                warn!("Failed to remove cache file {:?}: {}", metadata.file_path, e);
            }
        }
        
        index.clear();
        Ok(())
    }
    
    async fn len(&self) -> CacheResult<usize> {
        let index = self.index.read().await;
        Ok(index.len())
    }
    
    #[allow(dead_code)]
    async fn capacity(&self) -> CacheResult<CacheCapacity> {
        let index = self.index.read().await;
        let current_entries = index.len();
        let current_memory: usize = index.values().map(|m| m.size).sum();
        
        Ok(CacheCapacity {
            max_entries: Some(self.config.max_memory_entries),
            max_memory: Some(self.config.max_memory_size * 1024 * 1024),
            current_entries,
            current_memory,
            available_entries: Some(self.config.max_memory_entries.saturating_sub(current_entries)),
            available_memory: Some((self.config.max_memory_size * 1024 * 1024).saturating_sub(current_memory)),
        })
    }
    
    async fn expired_keys(&self) -> CacheResult<Vec<Self::Key>> {
        let index = self.index.read().await;
        let now = SystemTime::now();
        
        let expired: Vec<Self::Key> = index
            .iter()
            .filter_map(|(key, metadata)| {
                if metadata.expires_at.map_or(false, |expires| now > expires) {
                    Some(key.clone())
                } else {
                    None
                }
            })
            .collect();
        
        Ok(expired)
    }
    
    async fn get_batch(&self, keys: &[Self::Key]) -> CacheResult<Vec<(Self::Key, Option<Self::Value>)>> {
        let mut results = Vec::with_capacity(keys.len());
        
        for key in keys {
            let value = self.get(key).await?;
            results.push((key.clone(), value));
        }
        
        Ok(results)
    }
    
    async fn put_batch(&self, entries: Vec<(Self::Key, Self::Value, Option<Duration>)>) -> CacheResult<()> {
        for (key, value, ttl) in entries {
            self.put(key, value, ttl).await?;
        }
        Ok(())
    }
    
    async fn remove_batch(&self, keys: &[Self::Key]) -> CacheResult<usize> {
        let mut removed = 0;
        for key in keys {
            if self.remove(key).await? {
                removed += 1;
            }
        }
        Ok(removed)
    }
}

// Helper methods for PersistentStorage
impl<K: CacheKey + 'static, V: CacheValue + 'static> PersistentStorage<K, V> {
    async fn get_metadata(&self, key: &K) -> Option<CacheMetadata> {
        let index = self.index.read().await;
        index.get(key).cloned()
    }
    
    fn is_metadata_expired(&self, metadata: &CacheMetadata) -> bool {
        metadata.expires_at.map_or(false, |expires_at| SystemTime::now() > expires_at)
    }
    
    async fn handle_expired_metadata(&self, key: &K) -> CacheResult<Option<V>> {
        self.remove(key).await?;
        self.record_miss().await;
        Ok(None)
    }
    
    async fn read_cache_file(&self, key: &K, metadata: &CacheMetadata) -> CacheResult<Vec<u8>> {
        match fs::read(&metadata.file_path).await {
            Ok(content) => Ok(content),
            Err(e) => {
                warn!("Failed to read cache file {:?}: {}", metadata.file_path, e);
                self.remove(key).await?;
                self.record_miss().await;
                Err(CacheError::Io(std::sync::Arc::new(e)))
            }
        }
    }
    
    fn deserialize_entry(&self, content: &[u8], metadata: &CacheMetadata) -> CacheResult<CacheEntry<V>> {
        if metadata.is_compressed {
            CacheEntry::decompress(content)
        } else {
            bincode::deserialize(content)
                .map_err(|e| CacheError::Serialization(e.to_string()))
        }
    }
    
    async fn update_access_time(&self, key: &K) {
        let mut index = self.index.write().await;
        if let Some(meta) = index.get_mut(key) {
            meta.last_accessed = SystemTime::now();
        }
    }
    
    async fn record_hit(&self) {
        let mut stats = self.stats.write().await;
        stats.record_hit();
    }
    
    async fn record_miss(&self) {
        let mut stats = self.stats.write().await;
        stats.record_miss();
    }
    
    #[allow(dead_code)]
    async fn put_helper(&self, key: K, value: V, ttl: Option<Duration>) -> CacheResult<()> {
        let entry = if let Some(ttl) = ttl {
            CacheEntry::with_ttl(value, ttl)
        } else {
            CacheEntry::new(value)
        };
        
        let file_path = self.get_file_path(&key);
        
        // Serialize entry
        let should_compress = entry.memory_size() > self.config.compression_threshold;
        let data = if should_compress {
            entry.compress()?
        } else {
            bincode::serialize(&entry)
                .map_err(|e| CacheError::Serialization(e.to_string()))?
        };
        
        // Write to file
        fs::write(&file_path, &data).await?;
        
        // Update index
        let metadata = CacheMetadata {
            file_path,
            created_at: entry.created_at,
            last_accessed: entry.last_accessed,
            expires_at: entry.expires_at,
            size: data.len(),
            is_compressed: should_compress,
        };
        
        {
            let mut index = self.index.write().await;
            index.insert(key, metadata);
        }
        
        // Save index periodically (not on every write for performance)
        if self.stats.read().await.puts % 100 == 0 {
            self.save_index().await?;
        }
        
        let mut stats = self.stats.write().await;
        stats.record_put();
        
        Ok(())
    }
    
    #[allow(dead_code)]
    async fn remove_helper(&self, key: &K) -> CacheResult<bool> {
        let metadata = {
            let mut index = self.index.write().await;
            index.remove(key)
        };
        
        if let Some(metadata) = metadata {
            // Remove file
            if let Err(e) = fs::remove_file(&metadata.file_path).await {
                warn!("Failed to remove cache file {:?}: {}", metadata.file_path, e);
            }
            
            let mut stats = self.stats.write().await;
            stats.record_remove();
            
            Ok(true)
        } else {
            Ok(false)
        }
    }
    
    async fn contains_key(&self, key: &<PersistentStorage<K, V> as CacheStorage>::Key) -> CacheResult<bool> {
        let index = self.index.read().await;
        if let Some(metadata) = index.get(key) {
            // Check if expired
            if let Some(expires_at) = metadata.expires_at {
                if SystemTime::now() > expires_at {
                    return Ok(false);
                }
            }
            Ok(true)
        } else {
            Ok(false)
        }
    }
    
    async fn clear(&self) -> CacheResult<()> {
        // Remove all files
        {
            let index = self.index.read().await;
            for metadata in index.values() {
                if let Err(e) = fs::remove_file(&metadata.file_path).await {
                    warn!("Failed to remove cache file {:?}: {}", metadata.file_path, e);
                }
            }
        }
        
        // Clear index
        {
            let mut index = self.index.write().await;
            index.clear();
        }
        
        // Save empty index
        self.save_index().await?;
        
        let mut stats = self.stats.write().await;
        *stats = CacheStatistics::new();
        
        Ok(())
    }
    
    async fn len(&self) -> CacheResult<usize> {
        let index = self.index.read().await;
        Ok(index.len())
    }
    
    #[allow(dead_code)]
    async fn capacity(&self) -> CacheResult<CacheCapacity> {
        let index = self.index.read().await;
        let total_size: usize = index.values().map(|m| m.size).sum();
        
        Ok(CacheCapacity {
            max_entries: None, // No hard limit for persistent storage
            max_memory: None,
            current_entries: index.len(),
            current_memory: total_size,
            available_entries: None,
            available_memory: None,
        })
    }
    
    async fn expired_keys(&self) -> CacheResult<Vec<<PersistentStorage<K, V> as CacheStorage>::Key>> {
        let now = SystemTime::now();
        let index = self.index.read().await;
        
        let expired: Vec<_> = index
            .iter()
            .filter_map(|(key, metadata)| {
                if let Some(expires_at) = metadata.expires_at {
                    if expires_at <= now {
                        return Some(key.clone());
                    }
                }
                None
            })
            .collect();
        
        Ok(expired)
    }
    
    #[allow(dead_code)]
    async fn get_batch(&self, keys: &[<PersistentStorage<K, V> as CacheStorage>::Key]) -> CacheResult<Vec<(<PersistentStorage<K, V> as CacheStorage>::Key, Option<<PersistentStorage<K, V> as CacheStorage>::Value>)>> {
        let mut results = Vec::with_capacity(keys.len());
        
        for key in keys {
            let value = self.get(key).await?;
            results.push((key.clone(), value));
        }
        
        Ok(results)
    }
    
    #[allow(dead_code)]
    async fn put_batch(&self, entries: Vec<(<PersistentStorage<K, V> as CacheStorage>::Key, <PersistentStorage<K, V> as CacheStorage>::Value, Option<Duration>)>) -> CacheResult<()> {
        for (key, value, ttl) in entries {
            self.put(key, value, ttl).await?;
        }
        Ok(())
    }
    
    #[allow(dead_code)]
    async fn remove_batch(&self, keys: &[<PersistentStorage<K, V> as CacheStorage>::Key]) -> CacheResult<usize> {
        let mut removed = 0;
        for key in keys {
            if self.remove(key).await? {
                removed += 1;
            }
        }
        Ok(removed)
    }
}

/// Hybrid storage combining memory and persistent storage for optimal performance.
pub struct HybridStorage<K: CacheKey, V: CacheValue> {
    memory: MemoryStorage<K, V>,
    persistent: PersistentStorage<K, V>,
    #[allow(dead_code)]
    config: CacheConfig,
}

impl<K: CacheKey + 'static, V: CacheValue + 'static> HybridStorage<K, V> {
    pub async fn new(cache_dir: PathBuf, config: CacheConfig) -> CacheResult<Self> {
        let memory = MemoryStorage::new(config.clone());
        let persistent = PersistentStorage::<K, V>::new(cache_dir, config.clone()).await?;
        
        Ok(Self {
            memory,
            persistent,
            config,
        })
    }
    
    /// Promote from persistent to memory cache
    async fn promote_to_memory(&self, key: K, value: V, ttl: Option<Duration>) -> CacheResult<()> {
        self.memory.put(key, value, ttl).await
    }
}

#[async_trait::async_trait]
impl<K: CacheKey + 'static, V: CacheValue + 'static> CacheStorage for HybridStorage<K, V> {
    type Key = K;
    type Value = V;
    
    async fn get(&self, key: &Self::Key) -> CacheResult<Option<Self::Value>> {
        // Try memory first
        if let Some(value) = self.memory.get(key).await? {
            return Ok(Some(value));
        }
        
        // Try persistent
        if let Some(value) = self.persistent.get(key).await? {
            // Promote to memory for faster future access
            self.promote_to_memory(key.clone(), value.clone(), None).await?;
            return Ok(Some(value));
        }
        
        Ok(None)
    }
    
    async fn put(&self, key: Self::Key, value: Self::Value, ttl: Option<Duration>) -> CacheResult<()> {
        // Store in both memory and persistent
        let memory_future = self.memory.put(key.clone(), value.clone(), ttl);
        let persistent_future = self.persistent.put(key, value, ttl);
        
        // Execute both concurrently
        let (memory_result, persistent_result) = tokio::join!(memory_future, persistent_future);
        
        memory_result?;
        persistent_result?;
        
        Ok(())
    }
    
    async fn remove(&self, key: &Self::Key) -> CacheResult<bool> {
        let memory_removed = self.memory.remove(key).await?;
        let persistent_removed = self.persistent.remove(key).await?;
        
        Ok(memory_removed || persistent_removed)
    }
    
    async fn contains_key(&self, key: &Self::Key) -> CacheResult<bool> {
        if self.memory.contains_key(key).await? {
            Ok(true)
        } else {
            self.persistent.contains_key(key).await
        }
    }
    
    async fn clear(&self) -> CacheResult<()> {
        let memory_future = self.memory.clear();
        let persistent_future = self.persistent.clear();
        
        let (memory_result, persistent_result) = tokio::join!(memory_future, persistent_future);
        
        memory_result?;
        persistent_result?;
        
        Ok(())
    }
    
    async fn len(&self) -> CacheResult<usize> {
        // Return unique keys across both storages
        // For simplicity, we'll use the max of the two
        let memory_len = self.memory.len().await?;
        let persistent_len = self.persistent.len().await?;
        Ok(memory_len.max(persistent_len))
    }
    
    #[allow(dead_code)]
    async fn capacity(&self) -> CacheResult<CacheCapacity> {
        self.memory.capacity().await
    }
    
    async fn expired_keys(&self) -> CacheResult<Vec<Self::Key>> {
        let memory_expired = self.memory.expired_keys().await?;
        let persistent_expired = self.persistent.expired_keys().await?;
        
        // Combine and deduplicate
        let mut all_expired = memory_expired;
        for key in persistent_expired {
            if !all_expired.contains(&key) {
                all_expired.push(key);
            }
        }
        
        Ok(all_expired)
    }
    
    async fn get_batch(&self, keys: &[Self::Key]) -> CacheResult<Vec<(Self::Key, Option<Self::Value>)>> {
        let mut results = Vec::with_capacity(keys.len());
        
        for key in keys {
            let value = self.get(key).await?;
            results.push((key.clone(), value));
        }
        
        Ok(results)
    }
    
    async fn put_batch(&self, entries: Vec<(Self::Key, Self::Value, Option<Duration>)>) -> CacheResult<()> {
        for (key, value, ttl) in entries {
            self.put(key, value, ttl).await?;
        }
        Ok(())
    }
    
    async fn remove_batch(&self, keys: &[Self::Key]) -> CacheResult<usize> {
        let mut removed = 0;
        for key in keys {
            if self.remove(key).await? {
                removed += 1;
            }
        }
        Ok(removed)
    }
}
