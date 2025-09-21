//! Advanced eviction policies for optimal cache management.
//!
//! This module implements sophisticated eviction algorithms that determine
//! which cache entries should be removed when space is needed.

use super::{
    traits::{CachePolicy, PolicyStats},
    entry::CacheKey,
};
use std::{
    collections::{HashMap, VecDeque, BTreeMap},
    time::{SystemTime, Duration},
    sync::atomic::{AtomicU64, Ordering},
};

/// Least Recently Used (LRU) eviction policy.
/// 
/// Evicts the least recently accessed items first.
#[derive(Debug)]
pub struct LruPolicy<K: CacheKey> {
    /// Access order tracking (front = oldest, back = newest)
    access_order: VecDeque<K>,
    /// Quick lookup for position in queue
    positions: HashMap<K, usize>,
    /// Statistics
    total_accesses: AtomicU64,
    total_evictions: AtomicU64,
    last_access_time: SystemTime,
}

impl<K: CacheKey> LruPolicy<K> {
    pub fn new() -> Self {
        Self {
            access_order: VecDeque::new(),
            positions: HashMap::new(),
            total_accesses: AtomicU64::new(0),
            total_evictions: AtomicU64::new(0),
            last_access_time: SystemTime::now(),
        }
    }
    
    /// Update internal data structures for efficiency
    fn rebuild_positions(&mut self) {
        self.positions.clear();
        for (index, key) in self.access_order.iter().enumerate() {
            self.positions.insert(key.clone(), index);
        }
    }
    
    /// Move key to most recent position
    fn move_to_back(&mut self, key: &K) {
        match self.positions.get(key).copied() {
            Some(pos) => self.move_existing_key_to_back(key, pos),
            None => self.add_new_key_to_back(key),
        }
    }
    
    fn move_existing_key_to_back(&mut self, key: &K, pos: usize) {
        self.access_order.remove(pos);
        self.access_order.push_back(key.clone());
        
        if self.should_rebuild_positions() {
            self.rebuild_positions();
        } else {
            self.update_positions_incrementally(key, pos);
        }
    }
    
    fn add_new_key_to_back(&mut self, key: &K) {
        self.access_order.push_back(key.clone());
        self.positions.insert(key.clone(), self.access_order.len() - 1);
    }
    
    fn should_rebuild_positions(&self) -> bool {
        self.positions.len() > self.access_order.len() * 2
    }
    
    fn update_positions_incrementally(&mut self, key: &K, removed_pos: usize) {
        for (_, p) in self.positions.iter_mut() {
            if *p > removed_pos {
                *p -= 1;
            }
        }
        self.positions.insert(key.clone(), self.access_order.len() - 1);
    }
}

impl<K: CacheKey> CachePolicy for LruPolicy<K> {
    type Key = K;
    
    fn on_access(&mut self, key: &Self::Key, access_time: SystemTime) {
        self.move_to_back(key);
        self.total_accesses.fetch_add(1, Ordering::Relaxed);
        self.last_access_time = access_time;
    }
    
    fn on_insert(&mut self, key: &Self::Key, _insert_time: SystemTime) {
        self.move_to_back(key);
    }
    
    fn on_update(&mut self, key: &Self::Key, _update_time: SystemTime) {
        self.move_to_back(key);
    }
    
    fn on_remove(&mut self, key: &Self::Key) {
        if let Some(pos) = self.positions.remove(key) {
            self.access_order.remove(pos);
            // Update positions
            for (_, p) in self.positions.iter_mut() {
                if *p > pos {
                    *p -= 1;
                }
            }
        }
    }
    
    fn select_for_eviction(&mut self, required_space: usize) -> Vec<Self::Key> {
        let evict_count = required_space.min(self.access_order.len());
        let evicted = self.evict_oldest_keys(evict_count);
        
        self.cleanup_after_eviction(evicted.len());
        evicted
    }
    
    fn supports_capacity(&self, _capacity: usize) -> bool {
        true // LRU works with any capacity
    }
    
    fn stats(&self) -> PolicyStats {
        let total_accesses = self.total_accesses.load(Ordering::Relaxed);
        let total_evictions = self.total_evictions.load(Ordering::Relaxed);
        
        PolicyStats {
            total_accesses,
            total_evictions,
            eviction_rate: if total_accesses > 0 {
                total_evictions as f64 / total_accesses as f64
            } else {
                0.0
            },
            average_access_interval: Duration::from_secs(60), // Placeholder
            policy_type: "LRU".to_string(),
        }
    }
    
    fn reset(&mut self) {
        self.access_order.clear();
        self.positions.clear();
        self.total_accesses.store(0, Ordering::Relaxed);
        self.total_evictions.store(0, Ordering::Relaxed);
        self.last_access_time = SystemTime::now();
    }
}

// Helper methods for LruPolicy
impl<K: CacheKey> LruPolicy<K> {
    fn evict_oldest_keys(&mut self, evict_count: usize) -> Vec<K> {
        let mut evicted = Vec::with_capacity(evict_count);
        
        for _ in 0..evict_count {
            if let Some(key) = self.access_order.pop_front() {
                self.positions.remove(&key);
                evicted.push(key);
            }
        }
        
        evicted
    }
    
    fn cleanup_after_eviction(&mut self, evicted_count: usize) {
        self.rebuild_positions();
        self.total_evictions.fetch_add(evicted_count as u64, Ordering::Relaxed);
    }
}

/// Time-To-Live (TTL) based eviction policy.
/// 
/// Evicts entries based on their expiration time.
#[derive(Debug)]
pub struct TtlPolicy<K: CacheKey> {
    /// Expiration times for keys
    expiration_times: BTreeMap<SystemTime, Vec<K>>,
    /// Key to expiration time mapping
    key_expiration: HashMap<K, SystemTime>,
    /// Default TTL for new entries
    default_ttl: Duration,
    /// Statistics
    total_expirations: AtomicU64,
    /// Total access count for statistics
    total_accesses: AtomicU64,
}

impl<K: CacheKey> TtlPolicy<K> {
    pub fn new(default_ttl: Duration) -> Self {
        Self {
            expiration_times: BTreeMap::new(),
            key_expiration: HashMap::new(),
            default_ttl,
            total_expirations: AtomicU64::new(0),
            total_accesses: AtomicU64::new(0),
        }
    }
    
    /// Set TTL for a specific key
    pub fn set_ttl(&mut self, key: &K, ttl: Duration) {
        let expires_at = SystemTime::now() + ttl;
        
        // Remove from old expiration time if exists
        if let Some(old_expires_at) = self.key_expiration.get(key) {
            if let Some(keys) = self.expiration_times.get_mut(old_expires_at) {
                keys.retain(|k| k != key);
                if keys.is_empty() {
                    self.expiration_times.remove(old_expires_at);
                }
            }
        }
        
        // Add to new expiration time
        self.expiration_times
            .entry(expires_at)
            .or_insert_with(Vec::new)
            .push(key.clone());
        
        self.key_expiration.insert(key.clone(), expires_at);
    }
    
    /// Get expired keys up to current time
    pub fn get_expired_keys(&mut self) -> Vec<K> {
        let now = SystemTime::now();
        let expired_times = self.find_expired_times(now);
        let expired = self.collect_expired_keys(expired_times);
        
        self.update_expiration_stats(expired.len());
        expired
    }
    
    fn find_expired_times(&self, now: SystemTime) -> Vec<SystemTime> {
        self.expiration_times
            .range(..=now)
            .map(|(time, _)| *time)
            .collect()
    }
    
    fn collect_expired_keys(&mut self, expired_times: Vec<SystemTime>) -> Vec<K> {
        let mut expired = Vec::new();
        
        for expires_at in expired_times {
            if let Some(keys) = self.expiration_times.remove(&expires_at) {
                for key in keys {
                    self.key_expiration.remove(&key);
                    expired.push(key);
                }
            }
        }
        
        expired
    }
    
    fn update_expiration_stats(&self, expired_count: usize) {
        if expired_count > 0 {
            self.total_expirations.fetch_add(expired_count as u64, Ordering::Relaxed);
        }
    }
}

impl<K: CacheKey> CachePolicy for TtlPolicy<K> {
    type Key = K;
    
    fn on_access(&mut self, _key: &Self::Key, _access_time: SystemTime) {
        // TTL policy doesn't care about access patterns
    }
    
    fn on_insert(&mut self, key: &Self::Key, _insert_time: SystemTime) {
        self.set_ttl(key, self.default_ttl);
    }
    
    fn on_update(&mut self, key: &Self::Key, _update_time: SystemTime) {
        // Reset TTL on update
        self.set_ttl(key, self.default_ttl);
    }
    
    fn on_remove(&mut self, key: &Self::Key) {
        if let Some(expires_at) = self.key_expiration.remove(key) {
            if let Some(keys) = self.expiration_times.get_mut(&expires_at) {
                keys.retain(|k| k != key);
                if keys.is_empty() {
                    self.expiration_times.remove(&expires_at);
                }
            }
        }
    }
    
    fn select_for_eviction(&mut self, required_space: usize) -> Vec<Self::Key> {
        let mut expired = self.get_expired_keys();
        
        if expired.len() >= required_space {
            expired.truncate(required_space);
            return expired;
        }
        
        let additional_needed = required_space - expired.len();
        self.evict_additional_entries(&mut expired, additional_needed);
        expired
    }
    
    fn supports_capacity(&self, _capacity: usize) -> bool {
        true // TTL policy works with any capacity
    }
    
    fn stats(&self) -> PolicyStats {
        let total_accesses = self.total_accesses.load(Ordering::Relaxed);
        let total_expirations = self.total_expirations.load(Ordering::Relaxed);
        
        PolicyStats {
            total_accesses,
            total_evictions: total_expirations,
            eviction_rate: if total_accesses > 0 {
                total_expirations as f64 / total_accesses as f64
            } else {
                0.0
            },
            average_access_interval: Duration::from_secs(60), // Placeholder
            policy_type: "TTL".to_string(),
        }
    }
    
    fn reset(&mut self) {
        self.key_expiration.clear();
        self.expiration_times.clear();
        self.total_accesses.store(0, Ordering::Relaxed);
        self.total_expirations.store(0, Ordering::Relaxed);
    }
}

// Helper methods for TtlPolicy
impl<K: CacheKey> TtlPolicy<K> {
    fn evict_additional_entries(&mut self, expired: &mut Vec<K>, additional_needed: usize) {
        let mut remaining_needed = additional_needed;
        
        // Collect keys to evict first to avoid double mutable borrow
        let mut keys_to_evict = Vec::new();
        
        for (_, keys) in self.expiration_times.iter_mut() {
            if remaining_needed == 0 {
                break;
            }
            
            let take = remaining_needed.min(keys.len());
            for _ in 0..take {
                if let Some(key) = keys.pop() {
                    keys_to_evict.push(key);
                    remaining_needed -= 1;
                }
            }
        }
        
        // Add evicted keys to expired list
        expired.extend(keys_to_evict);
    }
    
    #[allow(dead_code)]
    fn evict_from_bucket(&mut self, keys: &mut Vec<K>, expired: &mut Vec<K>, needed: usize) -> usize {
        let take = needed.min(keys.len());
        
        for _ in 0..take {
            if let Some(key) = keys.pop() {
                self.key_expiration.remove(&key);
                expired.push(key);
            }
        }
        
        take
    }
    
    fn supports_capacity(&self, _capacity: usize) -> bool {
        true
    }
    
    fn stats(&self) -> PolicyStats {
        let total_expirations = self.total_expirations.load(Ordering::Relaxed);
        
        PolicyStats {
            total_accesses: 0, // TTL doesn't track accesses
            total_evictions: total_expirations,
            eviction_rate: 0.0,
            average_access_interval: self.default_ttl,
            policy_type: "TTL".to_string(),
        }
    }
    
    fn reset(&mut self) {
        self.expiration_times.clear();
        self.key_expiration.clear();
        self.total_expirations.store(0, Ordering::Relaxed);
    }
}

/// Least Frequently Used (LFU) eviction policy.
/// 
/// Evicts entries with the lowest access frequency.
#[derive(Debug)]
pub struct LfuPolicy<K: CacheKey> {
    /// Access frequency for each key
    frequencies: HashMap<K, u64>,
    /// Frequency buckets for efficient eviction
    frequency_buckets: BTreeMap<u64, Vec<K>>,
    /// Minimum frequency for efficient tracking
    min_frequency: u64,
    /// Statistics
    total_accesses: AtomicU64,
    total_evictions: AtomicU64,
}

impl<K: CacheKey> LfuPolicy<K> {
    pub fn new() -> Self {
        Self {
            frequencies: HashMap::new(),
            frequency_buckets: BTreeMap::new(),
            min_frequency: 1,
            total_accesses: AtomicU64::new(0),
            total_evictions: AtomicU64::new(0),
        }
    }
    
    /// Increment frequency for a key
    fn increment_frequency(&mut self, key: &K) {
        let old_freq = self.frequencies.get(key).copied().unwrap_or(0);
        let new_freq = old_freq + 1;
        
        // Update frequency
        self.frequencies.insert(key.clone(), new_freq);
        
        // Remove from old frequency bucket
        if old_freq > 0 {
            if let Some(bucket) = self.frequency_buckets.get_mut(&old_freq) {
                bucket.retain(|k| k != key);
                if bucket.is_empty() && old_freq == self.min_frequency {
                    self.frequency_buckets.remove(&old_freq);
                    self.update_min_frequency();
                }
            }
        }
        
        // Add to new frequency bucket
        self.frequency_buckets
            .entry(new_freq)
            .or_insert_with(Vec::new)
            .push(key.clone());
        
        // Update minimum frequency
        if old_freq == 0 {
            self.min_frequency = self.min_frequency.min(new_freq);
        }
    }
    
    /// Update minimum frequency after bucket removal
    fn update_min_frequency(&mut self) {
        self.min_frequency = self.frequency_buckets
            .keys()
            .next()
            .copied()
            .unwrap_or(1);
    }
}

impl<K: CacheKey> CachePolicy for LfuPolicy<K> {
    type Key = K;
    
    fn on_access(&mut self, key: &Self::Key, _access_time: SystemTime) {
        self.increment_frequency(key);
        self.total_accesses.fetch_add(1, Ordering::Relaxed);
    }
    
    fn on_insert(&mut self, key: &Self::Key, _insert_time: SystemTime) {
        self.increment_frequency(key);
    }
    
    fn on_update(&mut self, key: &Self::Key, _update_time: SystemTime) {
        self.increment_frequency(key);
    }
    
    fn on_remove(&mut self, key: &Self::Key) {
        if let Some(freq) = self.frequencies.remove(key) {
            if let Some(bucket) = self.frequency_buckets.get_mut(&freq) {
                bucket.retain(|k| k != key);
                if bucket.is_empty() {
                    self.frequency_buckets.remove(&freq);
                    if freq == self.min_frequency {
                        self.update_min_frequency();
                    }
                }
            }
        }
    }
    
    fn select_for_eviction(&mut self, required_space: usize) -> Vec<Self::Key> {
        let mut evicted = Vec::with_capacity(required_space);
        let mut remaining = required_space;
        
        let empty_frequencies = self.evict_from_frequency_buckets(&mut evicted, &mut remaining);
        self.cleanup_empty_buckets(empty_frequencies);
        
        self.update_min_frequency();
        self.total_evictions.fetch_add(evicted.len() as u64, Ordering::Relaxed);
        
        evicted
    }
    
    fn supports_capacity(&self, _capacity: usize) -> bool {
        true // LFU policy works with any capacity
    }
    
    fn stats(&self) -> PolicyStats {
        let total_accesses = self.total_accesses.load(Ordering::Relaxed);
        let total_evictions = self.total_evictions.load(Ordering::Relaxed);
        
        PolicyStats {
            total_accesses,
            total_evictions,
            eviction_rate: if total_accesses > 0 {
                total_evictions as f64 / total_accesses as f64
            } else {
                0.0
            },
            average_access_interval: Duration::from_secs(60), // Placeholder
            policy_type: "LFU".to_string(),
        }
    }
    
    fn reset(&mut self) {
        self.frequencies.clear();
        self.frequency_buckets.clear();
        self.min_frequency = 1;
        self.total_accesses.store(0, Ordering::Relaxed);
        self.total_evictions.store(0, Ordering::Relaxed);
    }
}

// Helper methods for LfuPolicy  
impl<K: CacheKey> LfuPolicy<K> {
    fn evict_from_frequency_buckets(&mut self, evicted: &mut Vec<K>, remaining: &mut usize) -> Vec<u64> {
        let mut empty_frequencies = Vec::new();
        
        for (freq, keys) in self.frequency_buckets.iter_mut() {
            if *remaining == 0 {
                break;
            }
            
            // Inline the evict_from_frequency_bucket logic to avoid double mutable borrow
            let take = (*remaining).min(keys.len());
            
            for _ in 0..take {
                if let Some(key) = keys.pop() {
                    evicted.push(key);
                    *remaining -= 1;
                }
            }
            
            if keys.is_empty() {
                empty_frequencies.push(*freq);
            }
        }
        
        empty_frequencies
    }
    
    #[allow(dead_code)]
    fn evict_from_frequency_bucket(&mut self, keys: &mut Vec<K>, evicted: &mut Vec<K>, remaining: &mut usize) {
        let take = (*remaining).min(keys.len());
        
        for _ in 0..take {
            if let Some(key) = keys.pop() {
                self.frequencies.remove(&key);
                evicted.push(key);
                *remaining -= 1;
            }
        }
    }
    
    fn cleanup_empty_buckets(&mut self, empty_frequencies: Vec<u64>) {
        for freq in empty_frequencies {
            self.frequency_buckets.remove(&freq);
        }
    }
    
    fn supports_capacity(&self, _capacity: usize) -> bool {
        true
    }
    
    fn stats(&self) -> PolicyStats {
        let total_accesses = self.total_accesses.load(Ordering::Relaxed);
        let total_evictions = self.total_evictions.load(Ordering::Relaxed);
        
        PolicyStats {
            total_accesses,
            total_evictions,
            eviction_rate: if total_accesses > 0 {
                total_evictions as f64 / total_accesses as f64
            } else {
                0.0
            },
            average_access_interval: Duration::from_secs(30), // Placeholder
            policy_type: "LFU".to_string(),
        }
    }
    
    fn reset(&mut self) {
        self.frequencies.clear();
        self.frequency_buckets.clear();
        self.min_frequency = 1;
        self.total_accesses.store(0, Ordering::Relaxed);
        self.total_evictions.store(0, Ordering::Relaxed);
    }
}

/// Adaptive Replacement Cache (ARC) policy.
/// 
/// Balances between LRU and LFU based on workload patterns.
#[derive(Debug)]
pub struct AdaptivePolicy<K: CacheKey> {
    /// LRU list for recently accessed items
    lru_list: LruPolicy<K>,
    /// LFU tracker for frequently accessed items
    lfu_list: LfuPolicy<K>,
    /// Adaptation parameter (0.0 = pure LRU, 1.0 = pure LFU)
    adaptation_factor: f64,
    /// Recent hit pattern to adjust adaptation
    recent_hits: VecDeque<bool>, // true = LRU hit, false = LFU hit
    /// Maximum history length for adaptation
    max_history: usize,
}

impl<K: CacheKey> AdaptivePolicy<K> {
    pub fn new(max_history: usize) -> Self {
        Self {
            lru_list: LruPolicy::new(),
            lfu_list: LfuPolicy::new(),
            adaptation_factor: 0.5, // Start balanced
            recent_hits: VecDeque::with_capacity(max_history),
            max_history,
        }
    }
    
    /// Update adaptation factor based on recent hit patterns
    fn update_adaptation(&mut self) {
        if self.recent_hits.len() < 10 {
            return; // Not enough data
        }
        
        let lru_hits = self.recent_hits.iter().filter(|&&hit| hit).count();
        let total_hits = self.recent_hits.len();
        
        if total_hits > 0 {
            let lru_ratio = lru_hits as f64 / total_hits as f64;
            // Adjust adaptation factor towards better performing strategy
            self.adaptation_factor = self.adaptation_factor * 0.9 + lru_ratio * 0.1;
            // Keep within bounds
            self.adaptation_factor = self.adaptation_factor.max(0.1).min(0.9);
        }
    }
    
    /// Record a hit type for adaptation
    fn record_hit(&mut self, is_lru_hit: bool) {
        self.recent_hits.push_back(is_lru_hit);
        if self.recent_hits.len() > self.max_history {
            self.recent_hits.pop_front();
        }
        self.update_adaptation();
    }
}

impl<K: CacheKey> CachePolicy for AdaptivePolicy<K> {
    type Key = K;
    
    fn on_access(&mut self, key: &Self::Key, access_time: SystemTime) {
        self.lru_list.on_access(key, access_time);
        self.lfu_list.on_access(key, access_time);
        self.record_hit(true); // Assume LRU hit for simplicity
    }
    
    fn on_insert(&mut self, key: &Self::Key, insert_time: SystemTime) {
        self.lru_list.on_insert(key, insert_time);
        self.lfu_list.on_insert(key, insert_time);
    }
    
    fn on_update(&mut self, key: &Self::Key, update_time: SystemTime) {
        self.lru_list.on_update(key, update_time);
        self.lfu_list.on_update(key, update_time);
    }
    
    fn on_remove(&mut self, key: &Self::Key) {
        self.lru_list.on_remove(key);
        self.lfu_list.on_remove(key);
    }
    
    fn select_for_eviction(&mut self, required_space: usize) -> Vec<Self::Key> {
        let (lru_count, lfu_count) = self.calculate_eviction_split(required_space);
        let mut evicted = Vec::with_capacity(required_space);
        
        self.evict_from_lru(&mut evicted, lru_count);
        self.evict_from_lfu(&mut evicted, lfu_count, required_space);
        
        evicted
    }
    
    fn supports_capacity(&self, capacity: usize) -> bool {
        self.lru_list.supports_capacity(capacity) && self.lfu_list.supports_capacity(capacity)
    }
    
    fn stats(&self) -> PolicyStats {
        let lru_stats = self.lru_list.stats();
        let lfu_stats = self.lfu_list.stats();
        
        PolicyStats {
            total_accesses: lru_stats.total_accesses,
            total_evictions: lru_stats.total_evictions + lfu_stats.total_evictions,
            eviction_rate: (lru_stats.eviction_rate + lfu_stats.eviction_rate) / 2.0,
            average_access_interval: lru_stats.average_access_interval,
            policy_type: format!("ARC({})", self.adaptation_factor),
        }
    }
    
    fn reset(&mut self) {
        self.lru_list.reset();
        self.lfu_list.reset();
        self.adaptation_factor = 0.5;
        self.recent_hits.clear();
    }
}

// Helper methods for AdaptivePolicy
impl<K: CacheKey> AdaptivePolicy<K> {
    fn calculate_eviction_split(&self, required_space: usize) -> (usize, usize) {
        let lru_count = ((required_space as f64) * self.adaptation_factor).ceil() as usize;
        let lfu_count = required_space - lru_count;
        
        (lru_count, lfu_count)
    }
    
    fn evict_from_lru(&mut self, evicted: &mut Vec<K>, lru_count: usize) {
        if lru_count > 0 {
            let mut lru_evicted = self.lru_list.select_for_eviction(lru_count);
            evicted.append(&mut lru_evicted);
        }
    }
    
    fn evict_from_lfu(&mut self, evicted: &mut Vec<K>, lfu_count: usize, required_space: usize) {
        if lfu_count > 0 && evicted.len() < required_space {
            let remaining = required_space - evicted.len();
            let mut lfu_evicted = self.lfu_list.select_for_eviction(remaining);
            evicted.append(&mut lfu_evicted);
        }
    }
}

/// Combined eviction policy that uses multiple strategies.
#[derive(Debug)]
pub enum EvictionPolicy<K: CacheKey> {
    Lru(LruPolicy<K>),
    Ttl(TtlPolicy<K>),
    Lfu(LfuPolicy<K>),
    Adaptive(AdaptivePolicy<K>),
}

impl<K: CacheKey> EvictionPolicy<K> {
    pub fn lru() -> Self {
        Self::Lru(LruPolicy::new())
    }
    
    pub fn ttl(default_ttl: Duration) -> Self {
        Self::Ttl(TtlPolicy::new(default_ttl))
    }
    
    pub fn lfu() -> Self {
        Self::Lfu(LfuPolicy::new())
    }
    
    pub fn adaptive(max_history: usize) -> Self {
        Self::Adaptive(AdaptivePolicy::new(max_history))
    }
}

impl<K: CacheKey> CachePolicy for EvictionPolicy<K> {
    type Key = K;
    
    fn on_access(&mut self, key: &Self::Key, access_time: SystemTime) {
        match self {
            Self::Lru(policy) => policy.on_access(key, access_time),
            Self::Ttl(policy) => policy.on_access(key, access_time),
            Self::Lfu(policy) => policy.on_access(key, access_time),
            Self::Adaptive(policy) => policy.on_access(key, access_time),
        }
    }
    
    fn on_insert(&mut self, key: &Self::Key, insert_time: SystemTime) {
        match self {
            Self::Lru(policy) => policy.on_insert(key, insert_time),
            Self::Ttl(policy) => policy.on_insert(key, insert_time),
            Self::Lfu(policy) => policy.on_insert(key, insert_time),
            Self::Adaptive(policy) => policy.on_insert(key, insert_time),
        }
    }
    
    fn on_update(&mut self, key: &Self::Key, update_time: SystemTime) {
        match self {
            Self::Lru(policy) => policy.on_update(key, update_time),
            Self::Ttl(policy) => policy.on_update(key, update_time),
            Self::Lfu(policy) => policy.on_update(key, update_time),
            Self::Adaptive(policy) => policy.on_update(key, update_time),
        }
    }
    
    fn on_remove(&mut self, key: &Self::Key) {
        match self {
            Self::Lru(policy) => policy.on_remove(key),
            Self::Ttl(policy) => policy.on_remove(key),
            Self::Lfu(policy) => policy.on_remove(key),
            Self::Adaptive(policy) => policy.on_remove(key),
        }
    }
    
    fn select_for_eviction(&mut self, required_space: usize) -> Vec<Self::Key> {
        match self {
            Self::Lru(policy) => policy.select_for_eviction(required_space),
            Self::Ttl(policy) => policy.select_for_eviction(required_space),
            Self::Lfu(policy) => policy.select_for_eviction(required_space),
            Self::Adaptive(policy) => policy.select_for_eviction(required_space),
        }
    }
    
    fn supports_capacity(&self, capacity: usize) -> bool {
        match self {
            Self::Lru(policy) => policy.supports_capacity(capacity),
            Self::Ttl(policy) => policy.supports_capacity(capacity),
            Self::Lfu(policy) => policy.supports_capacity(capacity),
            Self::Adaptive(policy) => policy.supports_capacity(capacity),
        }
    }
    
    fn stats(&self) -> PolicyStats {
        match self {
            Self::Lru(policy) => policy.stats(),
            Self::Ttl(policy) => policy.stats(),
            Self::Lfu(policy) => policy.stats(),
            Self::Adaptive(policy) => policy.stats(),
        }
    }
    
    fn reset(&mut self) {
        match self {
            Self::Lru(policy) => policy.reset(),
            Self::Ttl(policy) => policy.reset(),
            Self::Lfu(policy) => policy.reset(),
            Self::Adaptive(policy) => policy.reset(),
        }
    }
}
