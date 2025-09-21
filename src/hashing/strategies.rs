//! Concrete hashing strategy implementations.

use super::traits::{
    ContentHasher, IntegrityHasher, StreamingHasher, StreamingHasherInstance,
    HashUseCase, HashAlgorithm, HashingPerformance,
};
use ahash::{AHasher, RandomState};
use blake3::Hasher as Blake3Hasher;
use std::collections::hash_map::DefaultHasher;
use std::hash::{BuildHasher, Hasher as StdHasher};
use xxhash_rust::xxh3::Xxh3;

/// AHash-based content hasher - optimized for speed and quality.
#[derive(Debug, Clone)]
pub struct AHashStrategy {
    random_state: RandomState,
}

impl AHashStrategy {
    /// Create a new AHash strategy with random seed.
    pub fn new() -> Self {
        Self {
            random_state: RandomState::new(),
        }
    }
    
    /// Create with a fixed seed for reproducible hashing.
    pub fn with_seed(seed: u64) -> Self {
        Self {
            random_state: RandomState::with_seeds(seed, seed, seed, seed),
        }
    }
}

impl Default for AHashStrategy {
    fn default() -> Self {
        Self::new()
    }
}

impl ContentHasher for AHashStrategy {
    fn hash_bytes(&self, data: &[u8]) -> u64 {
        let mut hasher = self.random_state.build_hasher();
        hasher.write(data);
        hasher.finish()
    }
    
    fn name(&self) -> &'static str {
        "AHash"
    }
    
    fn is_suitable_for(&self, use_case: HashUseCase) -> bool {
        matches!(
            use_case,
            HashUseCase::CacheKey | HashUseCase::ContentChange | HashUseCase::General
        )
    }
}

impl StreamingHasher for AHashStrategy {
    fn new_hasher(&self) -> Box<dyn StreamingHasherInstance> {
        Box::new(AHashStreamingInstance {
            hasher: self.random_state.build_hasher(),
            random_state: self.random_state.clone(),
        })
    }
    
    fn name(&self) -> &'static str {
        "AHash-Streaming"
    }
}

/// Streaming instance for AHash.
struct AHashStreamingInstance {
    hasher: AHasher,
    random_state: RandomState,
}

impl StreamingHasherInstance for AHashStreamingInstance {
    fn update(&mut self, data: &[u8]) {
        self.hasher.write(data);
    }
    
    fn finalize(self: Box<Self>) -> u64 {
        self.hasher.finish()
    }
    
    fn reset(&mut self) {
        self.hasher = self.random_state.build_hasher();
    }
}

/// xxHash-based strategy - excellent for configuration hashing.
#[derive(Debug, Clone)]
pub struct XxHashStrategy {
    seed: u64,
}

impl XxHashStrategy {
    /// Create with default seed.
    pub fn new() -> Self {
        Self { seed: 0 }
    }
    
    /// Create with custom seed for reproducible hashing.
    pub fn with_seed(seed: u64) -> Self {
        Self { seed }
    }
}

impl Default for XxHashStrategy {
    fn default() -> Self {
        Self::new()
    }
}

impl ContentHasher for XxHashStrategy {
    fn hash_bytes(&self, data: &[u8]) -> u64 {
        xxhash_rust::xxh3::xxh3_64_with_seed(data, self.seed)
    }
    
    fn name(&self) -> &'static str {
        "XxHash"
    }
    
    fn is_suitable_for(&self, use_case: HashUseCase) -> bool {
        matches!(
            use_case,
            HashUseCase::ConfigFingerprint | HashUseCase::PluginContent | HashUseCase::General
        )
    }
}

impl StreamingHasher for XxHashStrategy {
    fn new_hasher(&self) -> Box<dyn StreamingHasherInstance> {
        Box::new(XxHashStreamingInstance {
            hasher: Xxh3::with_seed(self.seed),
        })
    }
    
    fn name(&self) -> &'static str {
        "XxHash-Streaming"
    }
}

/// Streaming instance for xxHash.
struct XxHashStreamingInstance {
    hasher: Xxh3,
}

impl StreamingHasherInstance for XxHashStreamingInstance {
    fn update(&mut self, data: &[u8]) {
        self.hasher.update(data);
    }
    
    fn finalize(self: Box<Self>) -> u64 {
        self.hasher.digest()
    }
    
    fn reset(&mut self) {
        self.hasher.reset();
    }
}

/// Blake3-based strategy for cryptographic hashing and integrity.
#[derive(Debug, Clone)]
pub struct Blake3Strategy;

impl Blake3Strategy {
    /// Create a new Blake3 strategy.
    pub fn new() -> Self {
        Self
    }
}

impl Default for Blake3Strategy {
    fn default() -> Self {
        Self::new()
    }
}

impl ContentHasher for Blake3Strategy {
    fn hash_bytes(&self, data: &[u8]) -> u64 {
        let hash = blake3::hash(data);
        // Extract first 8 bytes as u64
        let bytes = hash.as_bytes();
        u64::from_le_bytes([
            bytes[0], bytes[1], bytes[2], bytes[3],
            bytes[4], bytes[5], bytes[6], bytes[7],
        ])
    }
    
    fn name(&self) -> &'static str {
        "Blake3"
    }
    
    fn is_suitable_for(&self, use_case: HashUseCase) -> bool {
        matches!(use_case, HashUseCase::FileIntegrity | HashUseCase::General)
    }
}

impl IntegrityHasher for Blake3Strategy {
    fn hash_for_integrity(&self, data: &[u8]) -> Vec<u8> {
        blake3::hash(data).as_bytes().to_vec()
    }
    
    fn digest_size(&self) -> usize {
        32 // Blake3 produces 32-byte hashes
    }
    
    fn name(&self) -> &'static str {
        "Blake3-Integrity"
    }
}

impl StreamingHasher for Blake3Strategy {
    fn new_hasher(&self) -> Box<dyn StreamingHasherInstance> {
        Box::new(Blake3StreamingInstance {
            hasher: Blake3Hasher::new(),
        })
    }
    
    fn name(&self) -> &'static str {
        "Blake3-Streaming"
    }
}

/// Streaming instance for Blake3.
struct Blake3StreamingInstance {
    hasher: Blake3Hasher,
}

impl StreamingHasherInstance for Blake3StreamingInstance {
    fn update(&mut self, data: &[u8]) {
        self.hasher.update(data);
    }
    
    fn finalize(self: Box<Self>) -> u64 {
        let hash = self.hasher.finalize();
        let bytes = hash.as_bytes();
        u64::from_le_bytes([
            bytes[0], bytes[1], bytes[2], bytes[3],
            bytes[4], bytes[5], bytes[6], bytes[7],
        ])
    }
    
    fn reset(&mut self) {
        self.hasher = Blake3Hasher::new();
    }
}

/// Default Rust hasher strategy (fallback).
#[derive(Debug, Clone)]
pub struct DefaultStrategy;

impl DefaultStrategy {
    /// Create a new default strategy.
    pub fn new() -> Self {
        Self
    }
}

impl Default for DefaultStrategy {
    fn default() -> Self {
        Self::new()
    }
}

impl ContentHasher for DefaultStrategy {
    fn hash_bytes(&self, data: &[u8]) -> u64 {
        let mut hasher = DefaultHasher::new();
        hasher.write(data);
        hasher.finish()
    }
    
    fn name(&self) -> &'static str {
        "Default"
    }
    
    fn is_suitable_for(&self, _use_case: HashUseCase) -> bool {
        // Always suitable as fallback
        true
    }
}

impl StreamingHasher for DefaultStrategy {
    fn new_hasher(&self) -> Box<dyn StreamingHasherInstance> {
        Box::new(DefaultStreamingInstance {
            hasher: DefaultHasher::new(),
        })
    }
    
    fn name(&self) -> &'static str {
        "Default-Streaming"
    }
}

/// Streaming instance for Default hasher.
struct DefaultStreamingInstance {
    hasher: DefaultHasher,
}

impl StreamingHasherInstance for DefaultStreamingInstance {
    fn update(&mut self, data: &[u8]) {
        self.hasher.write(data);
    }
    
    fn finalize(self: Box<Self>) -> u64 {
        self.hasher.finish()
    }
    
    fn reset(&mut self) {
        self.hasher = DefaultHasher::new();
    }
}

/// Get performance characteristics for each algorithm.
impl HashAlgorithm {
    /// Get performance characteristics.
    pub fn performance(&self) -> HashingPerformance {
        match self {
            HashAlgorithm::AHash => HashingPerformance {
                speed_score: 9,
                memory_usage: 2,
                distribution_quality: 9,
                cryptographic: false,
            },
            HashAlgorithm::XxHash => HashingPerformance {
                speed_score: 10,
                memory_usage: 1,
                distribution_quality: 8,
                cryptographic: false,
            },
            HashAlgorithm::Blake3 => HashingPerformance {
                speed_score: 7,
                memory_usage: 3,
                distribution_quality: 10,
                cryptographic: true,
            },
            HashAlgorithm::Default => HashingPerformance {
                speed_score: 5,
                memory_usage: 2,
                distribution_quality: 6,
                cryptographic: false,
            },
        }
    }
}

/// Create hasher instances for each algorithm.
pub fn create_content_hasher(algorithm: HashAlgorithm) -> Box<dyn ContentHasher> {
    match algorithm {
        HashAlgorithm::AHash => Box::new(AHashStrategy::new()),
        HashAlgorithm::XxHash => Box::new(XxHashStrategy::new()),
        HashAlgorithm::Blake3 => Box::new(Blake3Strategy::new()),
        HashAlgorithm::Default => Box::new(DefaultStrategy::new()),
    }
}

/// Create streaming hasher instances.
pub fn create_streaming_hasher(algorithm: HashAlgorithm) -> Box<dyn StreamingHasher> {
    match algorithm {
        HashAlgorithm::AHash => Box::new(AHashStrategy::new()),
        HashAlgorithm::XxHash => Box::new(XxHashStrategy::new()),
        HashAlgorithm::Blake3 => Box::new(Blake3Strategy::new()),
        HashAlgorithm::Default => Box::new(DefaultStrategy::new()),
    }
}

/// Create integrity hasher (only Blake3 supported).
pub fn create_integrity_hasher() -> Box<dyn IntegrityHasher> {
    Box::new(Blake3Strategy::new())
}
