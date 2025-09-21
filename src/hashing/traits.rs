//! Core hashing traits and interfaces.


/// Helper trait to make ContentHasher cloneable.
pub trait CloneContentHasher {
    fn clone_box(&self) -> Box<dyn ContentHasher>;
}

impl<T> CloneContentHasher for T
where
    T: ContentHasher + Clone + 'static,
{
    fn clone_box(&self) -> Box<dyn ContentHasher> {
        Box::new(self.clone())
    }
}

impl Clone for Box<dyn ContentHasher> {
    fn clone(&self) -> Self {
        self.clone_box()
    }
}

/// Trait for content hashing strategies.
/// 
/// This trait defines the interface for all hashing strategies used throughout
/// the system. Each implementation should focus on a specific use case while
/// maintaining consistent behavior.
pub trait ContentHasher: Send + Sync + CloneContentHasher {
    /// Hash raw bytes to a 64-bit value.
    fn hash_bytes(&self, data: &[u8]) -> u64;
    
    /// Hash string content to a 64-bit value.
    fn hash_string(&self, content: &str) -> u64 {
        self.hash_bytes(content.as_bytes())
    }
    
    /// Get the name of this hasher for debugging/logging.
    fn name(&self) -> &'static str;
    
    /// Check if this hasher is suitable for the given use case.
    fn is_suitable_for(&self, use_case: HashUseCase) -> bool;
}

/// Trait for cryptographic hashing when integrity is required.
pub trait IntegrityHasher: Send + Sync {
    /// Hash bytes to a fixed-size digest for integrity verification.
    fn hash_for_integrity(&self, data: &[u8]) -> Vec<u8>;
    
    /// Get the digest size in bytes.
    fn digest_size(&self) -> usize;
    
    /// Get the name of this hasher.
    fn name(&self) -> &'static str;
}

/// Trait for streaming/incremental hashing of large data.
pub trait StreamingHasher: Send + Sync {
    /// Create a new streaming hasher instance.
    fn new_hasher(&self) -> Box<dyn StreamingHasherInstance>;
    
    /// Get the name of this hasher.
    fn name(&self) -> &'static str;
}

/// Instance of a streaming hasher for processing data incrementally.
pub trait StreamingHasherInstance: Send {
    /// Update the hash with new data.
    fn update(&mut self, data: &[u8]);
    
    /// Finalize the hash and return the result.
    fn finalize(self: Box<Self>) -> u64;
    
    /// Reset the hasher to initial state.
    fn reset(&mut self);
}

/// Different use cases for hashing to optimize strategy selection.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum HashUseCase {
    /// Fast cache key generation.
    CacheKey,
    
    /// Content change detection.
    ContentChange,
    
    /// Configuration fingerprinting.
    ConfigFingerprint,
    
    /// File integrity verification.
    FileIntegrity,
    
    /// Plugin content hashing.
    PluginContent,
    
    /// General purpose hashing.
    General,
}

/// Hash algorithm identifier for strategy selection.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum HashAlgorithm {
    /// AHash - fastest for most use cases.
    AHash,
    
    /// xxHash - alternative fast option.
    XxHash,
    
    /// Blake3 - fast cryptographic hash.
    Blake3,
    
    /// Default system hasher (fallback).
    Default,
}

impl HashAlgorithm {
    /// Get the optimal algorithm for a specific use case.
    pub fn optimal_for(use_case: HashUseCase) -> Self {
        match use_case {
            HashUseCase::CacheKey => Self::AHash,
            HashUseCase::ContentChange => Self::AHash,
            HashUseCase::ConfigFingerprint => Self::XxHash,
            HashUseCase::FileIntegrity => Self::Blake3,
            HashUseCase::PluginContent => Self::XxHash,
            HashUseCase::General => Self::AHash,
        }
    }
    
    /// Check if this algorithm is cryptographically secure.
    pub fn is_cryptographic(self) -> bool {
        matches!(self, Self::Blake3)
    }
}

/// Performance characteristics of a hashing strategy.
#[derive(Debug, Clone)]
pub struct HashingPerformance {
    /// Relative speed (higher is faster).
    pub speed_score: u8,
    
    /// Memory usage (lower is better).
    pub memory_usage: u8,
    
    /// Quality of hash distribution (higher is better).
    pub distribution_quality: u8,
    
    /// Suitable for cryptographic use.
    pub cryptographic: bool,
}

impl HashingPerformance {
    /// Calculate overall performance score.
    pub fn overall_score(&self) -> u16 {
        (self.speed_score as u16 * 3) + 
        (self.distribution_quality as u16 * 2) + 
        ((10 - self.memory_usage) as u16)
    }
}
