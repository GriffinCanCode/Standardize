//! Metrics and monitoring for the caching system.
//!
//! This module provides comprehensive metrics collection, reporting, and analysis
//! capabilities for cache performance monitoring and optimization.

use super::{
    traits::{CacheStatistics, CacheObserver, EvictionReason},
    entry::{CacheKey, CacheValue},
};
use serde::{Serialize, Deserialize};
use std::{
    collections::{HashMap, VecDeque},
    sync::{
        atomic::{AtomicU64, AtomicUsize, Ordering},
        Arc,
    },
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use tokio::sync::RwLock;

/// Comprehensive cache metrics collector and analyzer.
#[derive(Debug)]
pub struct CacheMetrics {
    /// Basic counters
    hits: AtomicU64,
    misses: AtomicU64,
    puts: AtomicU64,
    removes: AtomicU64,
    evictions: AtomicU64,
    expirations: AtomicU64,
    errors: AtomicU64,
    
    /// Memory tracking
    memory_usage: AtomicUsize,
    max_memory_usage: AtomicUsize,
    
    /// Performance metrics
    response_times: Arc<RwLock<VecDeque<Duration>>>,
    load_times: Arc<RwLock<VecDeque<Duration>>>,
    
    /// Detailed analytics
    access_patterns: Arc<RwLock<HashMap<String, AccessPattern>>>,
    eviction_reasons: Arc<RwLock<HashMap<EvictionReason, u64>>>,
    hourly_stats: Arc<RwLock<VecDeque<HourlyStats>>>,
    
    /// Configuration
    max_history_size: usize,
    collection_start: SystemTime,
}

impl CacheMetrics {
    /// Create a new metrics collector
    pub fn new(max_history_size: usize) -> Self {
        Self {
            hits: AtomicU64::new(0),
            misses: AtomicU64::new(0),
            puts: AtomicU64::new(0),
            removes: AtomicU64::new(0),
            evictions: AtomicU64::new(0),
            expirations: AtomicU64::new(0),
            errors: AtomicU64::new(0),
            memory_usage: AtomicUsize::new(0),
            max_memory_usage: AtomicUsize::new(0),
            response_times: Arc::new(RwLock::new(VecDeque::with_capacity(max_history_size))),
            load_times: Arc::new(RwLock::new(VecDeque::with_capacity(max_history_size))),
            access_patterns: Arc::new(RwLock::new(HashMap::new())),
            eviction_reasons: Arc::new(RwLock::new(HashMap::new())),
            hourly_stats: Arc::new(RwLock::new(VecDeque::with_capacity(24 * 7))), // Week of hourly stats
            max_history_size,
            collection_start: SystemTime::now(),
        }
    }
    
    /// Record a cache hit
    pub async fn record_hit(&self, key: &str, response_time: Duration) {
        self.hits.fetch_add(1, Ordering::Relaxed);
        self.record_response_time(response_time).await;
        self.update_access_pattern(key, true).await;
    }
    
    /// Record a cache miss
    pub async fn record_miss(&self, key: &str, load_time: Option<Duration>) {
        self.misses.fetch_add(1, Ordering::Relaxed);
        if let Some(load_time) = load_time {
            self.record_load_time(load_time).await;
        }
        self.update_access_pattern(key, false).await;
    }
    
    /// Record a put operation
    pub fn record_put(&self) {
        self.puts.fetch_add(1, Ordering::Relaxed);
    }
    
    /// Record a remove operation
    pub fn record_remove(&self) {
        self.removes.fetch_add(1, Ordering::Relaxed);
    }
    
    /// Record an eviction
    pub async fn record_eviction(&self, reason: EvictionReason) {
        self.evictions.fetch_add(1, Ordering::Relaxed);
        let mut reasons = self.eviction_reasons.write().await;
        *reasons.entry(reason).or_insert(0) += 1;
    }
    
    /// Record an expiration
    pub fn record_expiration(&self) {
        self.expirations.fetch_add(1, Ordering::Relaxed);
    }
    
    /// Record an error
    pub fn record_error(&self) {
        self.errors.fetch_add(1, Ordering::Relaxed);
    }
    
    /// Update memory usage
    pub fn update_memory_usage(&self, current: usize) {
        self.memory_usage.store(current, Ordering::Relaxed);
        
        // Update max if current is higher
        let mut max = self.max_memory_usage.load(Ordering::Relaxed);
        while current > max {
            match self.max_memory_usage.compare_exchange_weak(
                max, 
                current, 
                Ordering::Relaxed, 
                Ordering::Relaxed
            ) {
                Ok(_) => break,
                Err(actual) => max = actual,
            }
        }
    }
    
    /// Record response time
    async fn record_response_time(&self, duration: Duration) {
        let mut times = self.response_times.write().await;
        times.push_back(duration);
        if times.len() > self.max_history_size {
            times.pop_front();
        }
    }
    
    /// Record load time
    async fn record_load_time(&self, duration: Duration) {
        let mut times = self.load_times.write().await;
        times.push_back(duration);
        if times.len() > self.max_history_size {
            times.pop_front();
        }
    }
    
    /// Update access pattern for a key
    async fn update_access_pattern(&self, key: &str, was_hit: bool) {
        let mut patterns = self.access_patterns.write().await;
        let pattern = patterns.entry(key.to_string()).or_insert_with(|| AccessPattern::new());
        
        pattern.total_accesses += 1;
        if was_hit {
            pattern.hits += 1;
        }
        pattern.last_access = SystemTime::now();
        
        // Limit the number of tracked patterns
        if patterns.len() > self.max_history_size {
            // Remove least recently used patterns
            let cutoff = SystemTime::now() - Duration::from_secs(3600); // 1 hour
            patterns.retain(|_, pattern| pattern.last_access > cutoff);
        }
    }
    
    /// Update hourly statistics
    pub async fn update_hourly_stats(&self) {
        let now = SystemTime::now();
        let hour_bucket = self.calculate_hour_bucket(now);
        let current_stats = self.create_hourly_stats(hour_bucket, now);
        
        self.update_or_add_hourly_stats(current_stats, hour_bucket).await;
    }
    
    fn calculate_hour_bucket(&self, now: SystemTime) -> u64 {
        now.duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs() / 3600
    }
    
    fn create_hourly_stats(&self, hour_bucket: u64, timestamp: SystemTime) -> HourlyStats {
        HourlyStats {
            hour_bucket,
            hits: self.hits.load(Ordering::Relaxed),
            misses: self.misses.load(Ordering::Relaxed),
            puts: self.puts.load(Ordering::Relaxed),
            removes: self.removes.load(Ordering::Relaxed),
            evictions: self.evictions.load(Ordering::Relaxed),
            errors: self.errors.load(Ordering::Relaxed),
            memory_usage: self.memory_usage.load(Ordering::Relaxed),
            timestamp,
        }
    }
    
    async fn update_or_add_hourly_stats(&self, current_stats: HourlyStats, hour_bucket: u64) {
        let mut hourly = self.hourly_stats.write().await;
        
        self.update_existing_or_add_new_stats(&mut hourly, current_stats, hour_bucket);
        self.maintain_history_limit(&mut hourly);
    }
    
    fn update_existing_or_add_new_stats(
        &self,
        hourly: &mut VecDeque<HourlyStats>,
        current_stats: HourlyStats,
        hour_bucket: u64,
    ) {
        match hourly.back_mut() {
            Some(last_stats) if last_stats.hour_bucket == hour_bucket => {
                *last_stats = current_stats;
            }
            _ => {
                hourly.push_back(current_stats);
            }
        }
    }
    
    fn maintain_history_limit(&self, hourly: &mut VecDeque<HourlyStats>) {
        const MAX_HISTORY_HOURS: usize = 24 * 7; // Week of hourly data
        
        while hourly.len() > MAX_HISTORY_HOURS {
            hourly.pop_front();
        }
    }
    
    /// Get current statistics snapshot
    pub async fn get_statistics(&self) -> CacheStatistics {
        let hits = self.hits.load(Ordering::Relaxed);
        let misses = self.misses.load(Ordering::Relaxed);
        let (hit_rate, miss_rate) = self.calculate_hit_rates(hits, misses);
        let avg_response_time = self.calculate_average_response_time().await;
        
        CacheStatistics {
            hits,
            misses,
            puts: self.puts.load(Ordering::Relaxed),
            removes: self.removes.load(Ordering::Relaxed),
            evictions: self.evictions.load(Ordering::Relaxed),
            expirations: self.expirations.load(Ordering::Relaxed),
            errors: self.errors.load(Ordering::Relaxed),
            total_entries: 0, // Filled by caller
            memory_usage: self.memory_usage.load(Ordering::Relaxed),
            hit_rate,
            miss_rate,
            average_load_time: avg_response_time,
            throughput: 0.0, // Calculated separately
            last_updated: SystemTime::now(),
        }
    }
    
    fn calculate_hit_rates(&self, hits: u64, misses: u64) -> (f64, f64) {
        let total_requests = hits + misses;
        
        if total_requests > 0 {
            (hits as f64 / total_requests as f64, misses as f64 / total_requests as f64)
        } else {
            (0.0, 0.0)
        }
    }
    
    async fn calculate_average_response_time(&self) -> Duration {
        let times = self.response_times.read().await;
        
        if times.is_empty() {
            Duration::default()
        } else {
            let total: Duration = times.iter().sum();
            total / times.len() as u32
        }
    }
    
    /// Get detailed performance report
    pub async fn get_performance_report(&self) -> PerformanceReport {
        let stats = self.get_statistics().await;
        let response_percentiles = self.calculate_response_percentiles().await;
        let load_percentiles = self.calculate_load_percentiles().await;
        let top_patterns = self.get_top_access_patterns().await;
        let eviction_breakdown = self.get_eviction_breakdown().await;
        
        PerformanceReport {
            basic_stats: stats,
            response_time_percentiles: response_percentiles,
            load_time_percentiles: load_percentiles,
            top_access_patterns: top_patterns,
            eviction_breakdown,
            collection_duration: self.get_collection_duration(),
            max_memory_usage: self.max_memory_usage.load(Ordering::Relaxed),
        }
    }
    
    async fn calculate_response_percentiles(&self) -> Percentiles {
        let times = self.response_times.read().await;
        let mut times_vec: Vec<Duration> = times.iter().copied().collect();
        calculate_percentiles(&mut times_vec)
    }
    
    async fn calculate_load_percentiles(&self) -> Percentiles {
        let times = self.load_times.read().await;
        let mut times_vec: Vec<Duration> = times.iter().copied().collect();
        calculate_percentiles(&mut times_vec)
    }
    
    async fn get_top_access_patterns(&self) -> Vec<(String, AccessPattern)> {
        let patterns = self.access_patterns.read().await;
        let mut sorted_patterns: Vec<_> = patterns.iter().collect();
        sorted_patterns.sort_by(|a, b| b.1.total_accesses.cmp(&a.1.total_accesses));
        
        sorted_patterns.into_iter()
            .take(10)
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect()
    }
    
    async fn get_eviction_breakdown(&self) -> HashMap<EvictionReason, u64> {
        let reasons = self.eviction_reasons.read().await;
        reasons.clone()
    }
    
    fn get_collection_duration(&self) -> Duration {
        SystemTime::now()
            .duration_since(self.collection_start)
            .unwrap_or_default()
    }
    
    /// Get trend analysis over time
    pub async fn get_trends(&self) -> TrendAnalysis {
        let hourly = self.hourly_stats.read().await;
        
        if hourly.len() < 2 {
            return TrendAnalysis::default();
        }
        
        let recent_hours = self.get_recent_hours(&hourly);
        let trends = self.calculate_all_trends(&recent_hours);
        
        TrendAnalysis {
            hit_rate_trend: trends.0,
            memory_usage_trend: trends.1,
            error_rate_trend: trends.2,
            data_points: recent_hours.len(),
            analysis_period: Duration::from_secs(24 * 3600), // 24 hours
        }
    }
    
    fn get_recent_hours<'a>(&self, hourly: &'a VecDeque<HourlyStats>) -> Vec<&'a HourlyStats> {
        hourly.iter().rev().take(24).collect()
    }
    
    fn calculate_all_trends(&self, recent_hours: &[&HourlyStats]) -> (TrendDirection, TrendDirection, TrendDirection) {
        let hit_rate_trend = self.calculate_hit_rate_trend(recent_hours);
        let memory_trend = self.calculate_memory_trend(recent_hours);
        let error_rate_trend = self.calculate_error_rate_trend(recent_hours);
        
        (hit_rate_trend, memory_trend, error_rate_trend)
    }
    
    fn calculate_hit_rate_trend(&self, recent_hours: &[&HourlyStats]) -> TrendDirection {
        let hit_rates: Vec<f64> = recent_hours.iter().map(|h| {
            let total = h.hits + h.misses;
            if total > 0 { h.hits as f64 / total as f64 } else { 0.0 }
        }).collect();
        
        calculate_trend(hit_rates)
    }
    
    fn calculate_memory_trend(&self, recent_hours: &[&HourlyStats]) -> TrendDirection {
        let memory_values: Vec<f64> = recent_hours.iter().map(|h| h.memory_usage as f64).collect();
        calculate_trend(memory_values)
    }
    
    fn calculate_error_rate_trend(&self, recent_hours: &[&HourlyStats]) -> TrendDirection {
        let error_rates: Vec<f64> = recent_hours.iter().map(|h| {
            let total = h.hits + h.misses + h.puts + h.removes;
            if total > 0 { h.errors as f64 / total as f64 } else { 0.0 }
        }).collect();
        
        calculate_trend(error_rates)
    }
    
    /// Reset all metrics
    pub async fn reset(&self) {
        self.hits.store(0, Ordering::Relaxed);
        self.misses.store(0, Ordering::Relaxed);
        self.puts.store(0, Ordering::Relaxed);
        self.removes.store(0, Ordering::Relaxed);
        self.evictions.store(0, Ordering::Relaxed);
        self.expirations.store(0, Ordering::Relaxed);
        self.errors.store(0, Ordering::Relaxed);
        self.memory_usage.store(0, Ordering::Relaxed);
        self.max_memory_usage.store(0, Ordering::Relaxed);
        
        self.response_times.write().await.clear();
        self.load_times.write().await.clear();
        self.access_patterns.write().await.clear();
        self.eviction_reasons.write().await.clear();
        self.hourly_stats.write().await.clear();
    }
}

/// Observer implementation for automatic metrics collection
#[derive(Debug)]
pub struct MetricsObserver<K, V> {
    metrics: Arc<CacheMetrics>,
    _key: std::marker::PhantomData<K>,
    _value: std::marker::PhantomData<V>,
}

impl<K, V> MetricsObserver<K, V> {
    pub fn new(metrics: Arc<CacheMetrics>) -> Self {
        Self { 
            metrics,
            _key: std::marker::PhantomData,
            _value: std::marker::PhantomData,
        }
    }
}

#[async_trait::async_trait]
impl<K, V> CacheObserver for MetricsObserver<K, V>
where
    K: CacheKey,
    V: CacheValue,
{
    type Key = K;
    type Value = V;
    
    async fn on_hit(&self, key: &Self::Key, _value: &Self::Value) {
        self.metrics.record_hit(&key.as_storage_key(), Duration::default()).await;
    }
    
    async fn on_miss(&self, key: &Self::Key) {
        self.metrics.record_miss(&key.as_storage_key(), None).await;
    }
    
    async fn on_evict(&self, _key: &Self::Key, _value: &Self::Value, reason: EvictionReason) {
        self.metrics.record_eviction(reason).await;
    }
    
    async fn on_expire(&self, _key: &Self::Key, _value: &Self::Value) {
        self.metrics.record_expiration();
    }
    
    async fn on_error(&self, _error: &super::CacheError) {
        self.metrics.record_error();
    }
    
    async fn on_stats_update(&self, _stats: &CacheStatistics) {
        self.metrics.update_hourly_stats().await;
    }
}

/// Access pattern tracking for individual keys
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AccessPattern {
    pub total_accesses: u64,
    pub hits: u64,
    pub hit_rate: f64,
    pub last_access: SystemTime,
    pub first_access: SystemTime,
}

impl AccessPattern {
    fn new() -> Self {
        let now = SystemTime::now();
        Self {
            total_accesses: 0,
            hits: 0,
            hit_rate: 0.0,
            last_access: now,
            first_access: now,
        }
    }
}

/// Hourly statistics snapshot
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HourlyStats {
    pub hour_bucket: u64,
    pub hits: u64,
    pub misses: u64,
    pub puts: u64,
    pub removes: u64,
    pub evictions: u64,
    pub errors: u64,
    pub memory_usage: usize,
    pub timestamp: SystemTime,
}

/// Comprehensive performance report
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PerformanceReport {
    pub basic_stats: CacheStatistics,
    pub response_time_percentiles: Percentiles,
    pub load_time_percentiles: Percentiles,
    pub top_access_patterns: Vec<(String, AccessPattern)>,
    pub eviction_breakdown: HashMap<EvictionReason, u64>,
    pub collection_duration: Duration,
    pub max_memory_usage: usize,
}

/// Response time percentiles
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Percentiles {
    pub p50: Duration,
    pub p95: Duration,
    pub p99: Duration,
    pub p999: Duration,
    pub max: Duration,
    pub min: Duration,
}

/// Trend analysis over time
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct TrendAnalysis {
    pub hit_rate_trend: TrendDirection,
    pub memory_usage_trend: TrendDirection,
    pub error_rate_trend: TrendDirection,
    pub data_points: usize,
    pub analysis_period: Duration,
}

/// Trend direction indicator
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TrendDirection {
    Increasing,
    Decreasing,
    Stable,
    Insufficient,
}

impl Default for TrendDirection {
    fn default() -> Self {
        Self::Insufficient
    }
}

/// Calculate percentiles from a slice of durations
fn calculate_percentiles(durations: &mut [Duration]) -> Percentiles {
    if durations.is_empty() {
        return Percentiles::default();
    }
    
    durations.sort_unstable();
    let len = durations.len();
    
    Percentiles {
        min: durations[0],
        max: durations[len - 1],
        p50: durations[len * 50 / 100],
        p95: durations[len * 95 / 100],
        p99: durations[len * 99 / 100],
        p999: durations[len * 999 / 1000],
    }
}

/// Calculate trend from a series of values
fn calculate_trend(values: Vec<f64>) -> TrendDirection {
    if values.len() < 3 {
        return TrendDirection::Insufficient;
    }
    
    // Simple linear regression slope
    let n = values.len() as f64;
    let sum_x: f64 = (0..values.len()).map(|i| i as f64).sum();
    let sum_y: f64 = values.iter().sum();
    let sum_xy: f64 = values.iter().enumerate().map(|(i, &y)| i as f64 * y).sum();
    let sum_x2: f64 = (0..values.len()).map(|i| (i as f64).powi(2)).sum();
    
    let slope = (n * sum_xy - sum_x * sum_y) / (n * sum_x2 - sum_x.powi(2));
    
    const STABILITY_THRESHOLD: f64 = 0.01;
    
    if slope.abs() < STABILITY_THRESHOLD {
        TrendDirection::Stable
    } else if slope > 0.0 {
        TrendDirection::Increasing
    } else {
        TrendDirection::Decreasing
    }
}
