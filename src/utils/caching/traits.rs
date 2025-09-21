//! Core traits defining the caching system interfaces.
//!
//! This module defines the fundamental abstractions that enable a flexible,
//! extensible caching system following SOLID principles.

use std::time::{Duration, SystemTime};
use serde::{Serialize, Deserialize};
use super::{CacheError, CacheResult, CacheKey, CacheValue};

/// Core trait for cache storage operations.
/// 
/// Implements the primary cache interface following the Single Responsibility Principle.
/// All storage implementations must provide these fundamental operations.
#[async_trait::async_trait]
pub trait CacheStorage: Send + Sync {
    type Key: CacheKey;
    type Value: CacheValue;
    
    /// Retrieve a value by key
    async fn get(&self, key: &Self::Key) -> CacheResult<Option<Self::Value>>;
    
    /// Store a value with an optional TTL
    async fn put(&self, key: Self::Key, value: Self::Value, ttl: Option<Duration>) -> CacheResult<()>;
    
    /// Remove a value by key
    async fn remove(&self, key: &Self::Key) -> CacheResult<bool>;
    
    /// Check if a key exists
    async fn contains_key(&self, key: &Self::Key) -> CacheResult<bool>;
    
    /// Clear all entries
    async fn clear(&self) -> CacheResult<()>;
    
    /// Get the number of entries
    async fn len(&self) -> CacheResult<usize>;
    
    /// Check if the cache is empty
    async fn is_empty(&self) -> CacheResult<bool> {
        Ok(self.len().await? == 0)
    }
    
    /// Get cache capacity information
    async fn capacity(&self) -> CacheResult<CacheCapacity>;
    
    /// Get expired keys that need cleanup
    async fn expired_keys(&self) -> CacheResult<Vec<Self::Key>>;
    
    /// Batch operations for efficiency
    async fn get_batch(&self, keys: &[Self::Key]) -> CacheResult<Vec<(Self::Key, Option<Self::Value>)>>;
    async fn put_batch(&self, entries: Vec<(Self::Key, Self::Value, Option<Duration>)>) -> CacheResult<()>;
    async fn remove_batch(&self, keys: &[Self::Key]) -> CacheResult<usize>;
}

/// Trait for cache eviction policies.
/// 
/// Follows the Interface Segregation Principle by providing specific eviction interfaces.
pub trait CachePolicy: Send + Sync {
    type Key: CacheKey;
    
    /// Called when an item is accessed
    fn on_access(&mut self, key: &Self::Key, access_time: SystemTime);
    
    /// Called when an item is inserted
    fn on_insert(&mut self, key: &Self::Key, insert_time: SystemTime);
    
    /// Called when an item is updated
    fn on_update(&mut self, key: &Self::Key, update_time: SystemTime);
    
    /// Called when an item is removed
    fn on_remove(&mut self, key: &Self::Key);
    
    /// Select items for eviction when cache is full
    fn select_for_eviction(&mut self, required_space: usize) -> Vec<Self::Key>;
    
    /// Check if the policy supports the given capacity
    fn supports_capacity(&self, capacity: usize) -> bool;
    
    /// Get policy statistics
    fn stats(&self) -> PolicyStats;
    
    /// Reset the policy state
    fn reset(&mut self);
}

/// Trait for objects that can be cached.
/// 
/// Provides serialization, sizing, and validation capabilities.
pub trait Cacheable: Send + Sync + Clone {
    /// Calculate the memory size of this object
    fn memory_size(&self) -> usize;
    
    /// Check if this object has expired
    fn is_expired(&self) -> bool;
    
    /// Get the expiration time
    fn expires_at(&self) -> Option<SystemTime>;
    
    /// Validate the object integrity
    fn validate(&self) -> CacheResult<()>;
    
    /// Compress the object if beneficial
    fn compress(&self) -> CacheResult<Vec<u8>>;
    
    /// Decompress from bytes
    fn decompress(data: &[u8]) -> CacheResult<Self>
    where
        Self: Sized;
    
    /// Get cache priority (higher = more important to keep)
    fn cache_priority(&self) -> u8 {
        128 // Default medium priority
    }
}

/// Trait for cache observers/listeners.
/// 
/// Enables monitoring and reacting to cache events.
#[async_trait::async_trait]
pub trait CacheObserver: Send + Sync {
    type Key: CacheKey;
    type Value: CacheValue;
    
    /// Called when a cache hit occurs
    async fn on_hit(&self, key: &Self::Key, value: &Self::Value);
    
    /// Called when a cache miss occurs
    async fn on_miss(&self, key: &Self::Key);
    
    /// Called when an entry is evicted
    async fn on_evict(&self, key: &Self::Key, value: &Self::Value, reason: EvictionReason);
    
    /// Called when an entry expires
    async fn on_expire(&self, key: &Self::Key, value: &Self::Value);
    
    /// Called when a storage error occurs
    async fn on_error(&self, error: &CacheError);
    
    /// Called when cache statistics are updated
    async fn on_stats_update(&self, stats: &CacheStatistics);
}

/// Trait for cache warming strategies.
/// 
/// Allows implementing proactive caching policies.
#[async_trait::async_trait]
pub trait CacheWarmer: Send + Sync {
    type Key: CacheKey;
    type Value: CacheValue;
    
    /// Warm the cache with predicted entries
    async fn warm_cache<S>(&self, storage: &S) -> CacheResult<usize>
    where
        S: CacheStorage<Key = Self::Key, Value = Self::Value>;
    
    /// Predict which keys should be cached
    async fn predict_keys(&self) -> CacheResult<Vec<Self::Key>>;
    
    /// Check if a key should be preloaded
    fn should_preload(&self, key: &Self::Key) -> bool;
}

/// Trait for cache serialization strategies.
/// 
/// Abstracts different serialization approaches.
pub trait CacheSerializer: Send + Sync {
    type Value;
    
    /// Serialize a value to bytes
    fn serialize(&self, value: &Self::Value) -> CacheResult<Vec<u8>>;
    
    /// Deserialize bytes to a value
    fn deserialize(&self, data: &[u8]) -> CacheResult<Self::Value>;
    
    /// Get the serialization format identifier
    fn format_id(&self) -> &'static str;
    
    /// Check if compression is recommended for this value
    fn should_compress(&self, value: &Self::Value) -> bool;
}

/// Cache capacity information.
#[derive(Debug, Clone)]
pub struct CacheCapacity {
    pub max_entries: Option<usize>,
    pub max_memory: Option<usize>,
    pub current_entries: usize,
    pub current_memory: usize,
    pub available_entries: Option<usize>,
    pub available_memory: Option<usize>,
}

impl CacheCapacity {
    /// Check if the cache is full
    pub fn is_full(&self) -> bool {
        self.is_entries_full() || self.is_memory_full()
    }
    
    fn is_entries_full(&self) -> bool {
        self.max_entries.map_or(false, |max| self.current_entries >= max)
    }
    
    fn is_memory_full(&self) -> bool {
        self.max_memory.map_or(false, |max| self.current_memory >= max)
    }
    
    /// Calculate capacity utilization (0.0 to 1.0)
    pub fn utilization(&self) -> f64 {
        let entry_util = self.calculate_entry_utilization();
        let memory_util = self.calculate_memory_utilization();
        
        entry_util.max(memory_util)
    }
    
    fn calculate_entry_utilization(&self) -> f64 {
        self.max_entries
            .map(|max| self.current_entries as f64 / max as f64)
            .unwrap_or(0.0)
    }
    
    fn calculate_memory_utilization(&self) -> f64 {
        self.max_memory
            .map(|max| self.current_memory as f64 / max as f64)
            .unwrap_or(0.0)
    }
}

/// Policy statistics for monitoring eviction behavior.
#[derive(Debug, Clone, Default)]
pub struct PolicyStats {
    pub total_accesses: u64,
    pub total_evictions: u64,
    pub eviction_rate: f64,
    pub average_access_interval: Duration,
    pub policy_type: String,
}

/// Cache statistics for comprehensive monitoring.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CacheStatistics {
    pub hits: u64,
    pub misses: u64,
    pub puts: u64,
    pub removes: u64,
    pub evictions: u64,
    pub expirations: u64,
    pub errors: u64,
    pub total_entries: usize,
    pub memory_usage: usize,
    pub average_load_time: Duration,
    pub hit_rate: f64,
    pub miss_rate: f64,
    pub throughput: f64,
    pub last_updated: SystemTime,
}

impl CacheStatistics {
    pub fn new() -> Self {
        Self {
            last_updated: SystemTime::now(),
            ..Default::default()
        }
    }
    
    pub fn record_hit(&mut self) {
        self.hits += 1;
        self.update_rates();
    }
    
    pub fn record_miss(&mut self) {
        self.misses += 1;
        self.update_rates();
    }
    
    pub fn record_put(&mut self) {
        self.puts += 1;
    }
    
    pub fn record_remove(&mut self) {
        self.removes += 1;
    }
    
    pub fn record_eviction(&mut self) {
        self.evictions += 1;
    }
    
    pub fn record_expiration(&mut self) {
        self.expirations += 1;
    }
    
    pub fn record_error(&mut self) {
        self.errors += 1;
    }
    
    fn update_rates(&mut self) {
        let total_requests = self.hits + self.misses;
        
        if total_requests > 0 {
            let total_f64 = total_requests as f64;
            self.hit_rate = self.hits as f64 / total_f64;
            self.miss_rate = self.misses as f64 / total_f64;
        }
        
        self.last_updated = SystemTime::now();
    }
}

impl Default for CacheStatistics {
    fn default() -> Self {
        Self {
            hits: 0,
            misses: 0,
            puts: 0,
            removes: 0,
            evictions: 0,
            expirations: 0,
            errors: 0,
            total_entries: 0,
            memory_usage: 0,
            average_load_time: Duration::default(),
            hit_rate: 0.0,
            miss_rate: 0.0,
            throughput: 0.0,
            last_updated: SystemTime::now(),
        }
    }
}

/// Reasons for cache entry eviction.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum EvictionReason {
    /// Entry was explicitly removed
    Explicit,
    /// Entry expired based on TTL
    Expired,
    /// Entry was evicted due to capacity constraints
    CapacityEviction,
    /// Entry was evicted by policy (LRU, LFU, etc.)
    PolicyEviction,
    /// Entry was invalidated due to dependency
    Invalidated,
    /// Storage error caused eviction
    StorageError,
}
