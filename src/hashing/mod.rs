//! High-performance hashing module for Standardize.
//!
//! This module provides a comprehensive hashing system designed for performance
//! and flexibility. It follows SOLID principles to ensure maintainability and
//! extensibility.
//!
//! # Design Principles
//!
//! - **Single Responsibility**: Each component has a focused purpose
//! - **Open/Closed**: Extensible through traits without modifying existing code
//! - **Liskov Substitution**: All strategies are interchangeable through traits
//! - **Interface Segregation**: Clean abstractions for different hashing needs
//! - **Dependency Inversion**: Core logic depends on abstractions, not implementations
//!
//! # Usage Examples
//!
//! ```rust
//! use standardize::hashing::{HashingManager, HashUseCase};
//!
//! // Quick content hashing
//! let manager = HashingManager::new();
//! let hash = manager.hash_content("Hello, world!", HashUseCase::CacheKey);
//!
//! // File hashing with integrity
//! let result = manager.hash_file("src/main.rs", HashUseCase::FileIntegrity).await?;
//!
//! // Configuration fingerprinting
//! let config_hash = manager.hash_config(&my_config, HashUseCase::ConfigFingerprint)?;
//! ```

pub mod traits;
pub mod strategies;
pub mod composite;
pub mod file;

// Re-export commonly used items
pub use traits::{
    ContentHasher, IntegrityHasher, StreamingHasher, StreamingHasherInstance,
    HashUseCase, HashAlgorithm, HashingPerformance,
};
pub use strategies::{
    AHashStrategy, XxHashStrategy, Blake3Strategy, DefaultStrategy,
    create_content_hasher, create_streaming_hasher, create_integrity_hasher,
};
pub use composite::{
    CompositeHash, CompositeHashBuilder, HashedCacheEntry,
};
pub use file::{
    FileHasher, BatchFileHasher, FileHashConfig, FileHashResult,
};

use crate::error::{StandardizeError, StandardizeResult};
use std::path::Path;
use std::sync::Arc;

/// Central hashing manager that provides a unified interface to all hashing operations.
/// Optimized with smart pointers for efficient sharing and caching.
///
/// This is the main entry point for hashing operations in Standardize. It automatically
/// selects optimal hashing strategies based on use case and provides a clean, simple API.
pub struct HashingManager {
    /// Cache of hasher instances for performance using Arc for sharing.
    content_hashers: std::collections::HashMap<HashAlgorithm, Arc<dyn ContentHasher>>,
    
    /// File hasher for large file operations.
    file_hasher: Arc<FileHasher>,
    
    /// Composite hash builder for complex scenarios.
    composite_builder: Arc<CompositeHashBuilder>,
}

impl HashingManager {
    /// Create a new hashing manager with default settings.
    pub fn new() -> Self {
        let mut content_hashers = std::collections::HashMap::with_capacity(4);
        
        // Pre-create commonly used hashers with Arc for sharing
        content_hashers.insert(HashAlgorithm::AHash, Arc::from(create_content_hasher(HashAlgorithm::AHash)));
        content_hashers.insert(HashAlgorithm::XxHash, Arc::from(create_content_hasher(HashAlgorithm::XxHash)));
        content_hashers.insert(HashAlgorithm::Blake3, Arc::from(create_content_hasher(HashAlgorithm::Blake3)));
        
        Self {
            content_hashers,
            file_hasher: Arc::new(FileHasher::new()),
            composite_builder: Arc::new(CompositeHashBuilder::new()),
        }
    }
    
    /// Create with optimal settings for specific use case.
    pub fn for_use_case(use_case: HashUseCase) -> Self {
        let mut manager = Self::new();
        manager.file_hasher = Arc::new(FileHasher::for_use_case(use_case));
        manager.composite_builder = Arc::new(CompositeHashBuilder::for_use_case(use_case));
        manager
    }
    
    /// Hash string content using optimal strategy for use case.
    pub fn hash_content(&self, content: &str, use_case: HashUseCase) -> u64 {
        let algorithm = HashAlgorithm::optimal_for(use_case);
        self.get_or_create_hasher(algorithm).hash_string(content)
    }
    
    /// Hash byte data using optimal strategy for use case.
    pub fn hash_bytes(&self, data: &[u8], use_case: HashUseCase) -> u64 {
        let algorithm = HashAlgorithm::optimal_for(use_case);
        self.get_or_create_hasher(algorithm).hash_bytes(data)
    }
    
    /// Hash a file asynchronously.
    pub async fn hash_file<P: AsRef<Path>>(
        &self,
        path: P,
        use_case: HashUseCase,
    ) -> StandardizeResult<FileHashResult> {
        // Use cached file hasher if appropriate, otherwise create optimized one
        let hasher = if use_case == HashUseCase::FileIntegrity {
            Arc::clone(&self.file_hasher)
        } else {
            Arc::new(FileHasher::for_use_case(use_case))
        };
        hasher.hash_file(path).await
    }
    
    /// Hash configuration data.
    pub fn hash_config<T: serde::Serialize>(
        &self,
        config: &T,
        use_case: HashUseCase,
    ) -> StandardizeResult<CompositeHash> {
        // Use cached builder if appropriate, otherwise create optimized one
        let builder = if use_case == HashUseCase::ConfigFingerprint {
            Arc::clone(&self.composite_builder)
        } else {
            Arc::new(CompositeHashBuilder::for_use_case(use_case))
        };
        builder.hash_config(config).map_err(|e| {
            StandardizeError::internal(format!("Failed to hash config: {}", e))
        })
    }
    
    /// Create composite hash with content and metadata.
    pub fn hash_with_metadata(
        &self,
        content: &[u8],
        metadata: &std::collections::BTreeMap<String, &[u8]>,
        _use_case: HashUseCase,
    ) -> CompositeHash {
        // Use cached builder for better performance
        let builder = Arc::clone(&self.composite_builder);
        builder.hash_with_metadata(content, metadata)
    }
    
    /// Get performance characteristics for an algorithm.
    pub fn get_performance(&self, algorithm: HashAlgorithm) -> HashingPerformance {
        algorithm.performance()
    }
    
    /// Compare performance of different algorithms.
    pub fn compare_algorithms(&self, algorithms: &[HashAlgorithm]) -> Vec<(HashAlgorithm, HashingPerformance)> {
        algorithms.iter()
            .map(|&algo| (algo, algo.performance()))
            .collect()
    }
    
    /// Get hasher instance, creating if needed.
    /// Returns Arc for efficient sharing without cloning the hasher itself.
    fn get_or_create_hasher(&self, algorithm: HashAlgorithm) -> Arc<dyn ContentHasher> {
        match self.content_hashers.get(&algorithm) {
            Some(hasher) => Arc::clone(hasher),
            None => {
                // Fallback to creating new instance wrapped in Arc
                Arc::from(create_content_hasher(algorithm))
            }
        }
    }
}

impl Default for HashingManager {
    fn default() -> Self {
        Self::new()
    }
}

/// Convenience functions for common hashing operations.
pub mod utils {
    use super::*;
    
    /// Quick hash for cache keys - optimized for speed.
    pub fn quick_hash(content: &str) -> u64 {
        create_content_hasher(HashAlgorithm::AHash).hash_string(content)
    }
    
    /// Hash for content change detection.
    pub fn content_hash(content: &str) -> u64 {
        create_content_hasher(HashAlgorithm::AHash).hash_string(content)
    }
    
    /// Hash for configuration fingerprinting.
    pub fn config_hash<T: serde::Serialize>(config: &T) -> StandardizeResult<u64> {
        let json = serde_json::to_string(config)
            .map_err(|e| StandardizeError::internal(format!("Serialization failed: {}", e)))?;
        Ok(create_content_hasher(HashAlgorithm::XxHash).hash_string(&json))
    }
    
    /// Create integrity hash for security.
    pub fn integrity_hash(data: &[u8]) -> Vec<u8> {
        create_integrity_hasher().hash_for_integrity(data)
    }
    
    /// Hash file path for deduplication.
    pub fn path_hash<P: AsRef<Path>>(path: P) -> u64 {
        let path_str = path.as_ref().to_string_lossy();
        create_content_hasher(HashAlgorithm::AHash).hash_string(&path_str)
    }
}

/// Benchmarking utilities for performance testing.
#[cfg(feature = "benchmarking")]
pub mod benchmarks {
    use super::*;
    use std::time::Instant;
    
    /// Benchmark different hashing algorithms on sample data.
    pub fn benchmark_algorithms(data: &[u8]) -> Vec<(HashAlgorithm, std::time::Duration)> {
        let algorithms = [
            HashAlgorithm::AHash,
            HashAlgorithm::XxHash,
            HashAlgorithm::Blake3,
            HashAlgorithm::Default,
        ];
        
        algorithms.iter().map(|&algo| {
            let hasher = create_content_hasher(algo);
            let start = Instant::now();
            
            // Hash the data multiple times for more accurate measurement
            for _ in 0..1000 {
                let _ = hasher.hash_bytes(data);
            }
            
            let duration = start.elapsed();
            (algo, duration)
        }).collect()
    }
    
    /// Benchmark file hashing performance.
    pub async fn benchmark_file_hashing<P: AsRef<Path>>(
        path: P,
    ) -> StandardizeResult<Vec<(HashAlgorithm, std::time::Duration)>> {
        let algorithms = [HashAlgorithm::AHash, HashAlgorithm::XxHash, HashAlgorithm::Blake3];
        let mut results = Vec::new();
        
        for &algo in &algorithms {
            let config = FileHashConfig {
                algorithm: algo,
                ..Default::default()
            };
            let hasher = FileHasher::with_config(config);
            
            let start = Instant::now();
            let _ = hasher.hash_file(&path).await?;
            let duration = start.elapsed();
            
            results.push((algo, duration));
        }
        
        Ok(results)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    
    #[test]
    fn test_hashing_manager_creation() {
        let manager = HashingManager::new();
        let hash = manager.hash_content("test", HashUseCase::CacheKey);
        assert!(hash > 0);
    }
    
    #[test]
    fn test_quick_hash_utility() {
        let hash1 = utils::quick_hash("test");
        let hash2 = utils::quick_hash("test");
        let hash3 = utils::quick_hash("different");
        
        assert_eq!(hash1, hash2);
        assert_ne!(hash1, hash3);
    }
    
    #[test]
    fn test_algorithm_performance_comparison() {
        let manager = HashingManager::new();
        let algorithms = [HashAlgorithm::AHash, HashAlgorithm::XxHash];
        let comparison = manager.compare_algorithms(&algorithms);
        
        assert_eq!(comparison.len(), 2);
    }
    
    #[test]
    fn test_config_hashing() {
        use serde_json::json;
        
        let config = json!({
            "key1": "value1",
            "key2": 42
        });
        
        let hash1 = utils::config_hash(&config).unwrap();
        let hash2 = utils::config_hash(&config).unwrap();
        
        assert_eq!(hash1, hash2);
    }
}
