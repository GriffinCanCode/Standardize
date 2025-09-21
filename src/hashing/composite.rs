//! Composite hashing for complex scenarios requiring multiple hash types.

use super::traits::{ContentHasher, IntegrityHasher, HashUseCase, HashAlgorithm};
use super::strategies::{create_content_hasher, create_integrity_hasher};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// A composite hash that combines multiple hashing strategies.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CompositeHash {
    /// Primary content hash for fast comparisons.
    pub primary: u64,
    
    /// Integrity hash for verification (optional).
    pub integrity: Option<Vec<u8>>,
    
    /// Additional metadata hashes.
    pub metadata: BTreeMap<String, u64>,
}

impl CompositeHash {
    /// Create a new empty composite hash.
    pub fn new(primary: u64) -> Self {
        Self {
            primary,
            integrity: None,
            metadata: BTreeMap::new(),
        }
    }
    
    /// Set integrity hash.
    pub fn with_integrity(mut self, integrity: Vec<u8>) -> Self {
        self.integrity = Some(integrity);
        self
    }
    
    /// Add metadata hash.
    pub fn with_metadata(mut self, key: String, hash: u64) -> Self {
        self.metadata.insert(key, hash);
        self
    }
    
    /// Check if this hash is valid against current values.
    pub fn is_valid(&self, other: &CompositeHash) -> bool {
        self.primary == other.primary &&
        self.integrity == other.integrity &&
        self.metadata == other.metadata
    }
    
    /// Get a simple u64 representation for cache keys.
    pub fn as_cache_key(&self) -> u64 {
        self.primary
    }
}

/// Builder for creating composite hashes with different strategies.
pub struct CompositeHashBuilder {
    content_hasher: Box<dyn ContentHasher>,
    integrity_hasher: Option<Box<dyn IntegrityHasher>>,
    metadata_hasher: Box<dyn ContentHasher>,
}

impl CompositeHashBuilder {
    /// Create a new builder with default strategies.
    pub fn new() -> Self {
        Self {
            content_hasher: create_content_hasher(HashAlgorithm::AHash),
            integrity_hasher: None,
            metadata_hasher: create_content_hasher(HashAlgorithm::XxHash),
        }
    }
    
    /// Create with optimal strategies for a specific use case.
    pub fn for_use_case(use_case: HashUseCase) -> Self {
        let primary_algo = HashAlgorithm::optimal_for(use_case);
        let metadata_algo = match use_case {
            HashUseCase::ConfigFingerprint => HashAlgorithm::XxHash,
            _ => HashAlgorithm::AHash,
        };
        
        let mut builder = Self {
            content_hasher: create_content_hasher(primary_algo),
            integrity_hasher: None,
            metadata_hasher: create_content_hasher(metadata_algo),
        };
        
        // Add integrity hasher for file integrity use case
        if matches!(use_case, HashUseCase::FileIntegrity) {
            builder = builder.with_integrity_checking();
        }
        
        builder
    }
    
    /// Enable integrity checking.
    pub fn with_integrity_checking(mut self) -> Self {
        self.integrity_hasher = Some(create_integrity_hasher());
        self
    }
    
    /// Set custom content hasher.
    pub fn with_content_hasher(mut self, hasher: Box<dyn ContentHasher>) -> Self {
        self.content_hasher = hasher;
        self
    }
    
    /// Set custom metadata hasher.
    pub fn with_metadata_hasher(mut self, hasher: Box<dyn ContentHasher>) -> Self {
        self.metadata_hasher = hasher;
        self
    }
    
    /// Hash content with metadata.
    pub fn hash_with_metadata(
        &self,
        content: &[u8],
        metadata: &BTreeMap<String, &[u8]>,
    ) -> CompositeHash {
        let primary = self.content_hasher.hash_bytes(content);
        
        let integrity = self.integrity_hasher.as_ref()
            .map(|hasher| hasher.hash_for_integrity(content));
        
        let metadata_hashes = metadata.iter()
            .map(|(key, value)| {
                let hash = self.metadata_hasher.hash_bytes(value);
                (key.clone(), hash)
            })
            .collect();
        
        CompositeHash {
            primary,
            integrity,
            metadata: metadata_hashes,
        }
    }
    
    /// Hash file content with file metadata.
    pub fn hash_file_content(
        &self,
        content: &[u8],
        file_path: &str,
        modified_time: u64,
        file_size: u64,
    ) -> CompositeHash {
        let mtime_bytes = modified_time.to_le_bytes();
        let size_bytes = file_size.to_le_bytes();
        
        let mut metadata = BTreeMap::new();
        metadata.insert("path".to_string(), file_path.as_bytes());
        metadata.insert("mtime".to_string(), &mtime_bytes);
        metadata.insert("size".to_string(), &size_bytes);
        
        self.hash_with_metadata(content, &metadata)
    }
    
    /// Hash configuration data.
    pub fn hash_config<T: serde::Serialize>(
        &self,
        config: &T,
    ) -> Result<CompositeHash, serde_json::Error> {
        let config_json = serde_json::to_vec(config)?;
        let primary = self.content_hasher.hash_bytes(&config_json);
        
        let integrity = self.integrity_hasher.as_ref()
            .map(|hasher| hasher.hash_for_integrity(&config_json));
        
        Ok(CompositeHash {
            primary,
            integrity,
            metadata: BTreeMap::new(),
        })
    }
}

impl Default for CompositeHashBuilder {
    fn default() -> Self {
        Self::new()
    }
}

/// Cache entry with composite hash for validation.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HashedCacheEntry<T> {
    /// The cached data.
    pub data: T,
    
    /// Composite hash for validation.
    pub hash: CompositeHash,
    
    /// Timestamp when cached.
    pub cached_at: u64,
}

impl<T> HashedCacheEntry<T> {
    /// Create a new hashed cache entry.
    pub fn new(data: T, hash: CompositeHash) -> Self {
        use std::time::{SystemTime, UNIX_EPOCH};
        
        Self {
            data,
            hash,
            cached_at: SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_secs(),
        }
    }
    
    /// Check if this entry is still valid.
    pub fn is_valid(&self, current_hash: &CompositeHash) -> bool {
        self.hash.is_valid(current_hash)
    }
    
    /// Check if this entry has expired.
    pub fn is_expired(&self, max_age_seconds: u64) -> bool {
        use std::time::{SystemTime, UNIX_EPOCH};
        
        let current_time = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
            
        current_time - self.cached_at > max_age_seconds
    }
}

/// Utility functions for common hashing scenarios.
pub mod utils {
    use super::*;
    
    /// Hash file content for cache key generation.
    pub fn hash_file_for_cache(
        content: &str,
        file_path: &str,
        modified_time: u64,
    ) -> CompositeHash {
        CompositeHashBuilder::for_use_case(HashUseCase::CacheKey)
            .hash_file_content(
                content.as_bytes(),
                file_path,
                modified_time,
                content.len() as u64,
            )
    }
    
    /// Hash configuration for fingerprinting.
    pub fn hash_config_for_fingerprint<T: serde::Serialize>(
        config: &T,
    ) -> Result<CompositeHash, serde_json::Error> {
        CompositeHashBuilder::for_use_case(HashUseCase::ConfigFingerprint)
            .hash_config(config)
    }
    
    /// Hash file content with integrity checking.
    pub fn hash_file_for_integrity(
        content: &[u8],
        file_path: &str,
        modified_time: u64,
    ) -> CompositeHash {
        CompositeHashBuilder::for_use_case(HashUseCase::FileIntegrity)
            .hash_file_content(content, file_path, modified_time, content.len() as u64)
    }
    
    /// Fast content change detection hash.
    pub fn hash_for_change_detection(content: &str) -> u64 {
        create_content_hasher(HashAlgorithm::AHash).hash_string(content)
    }
}
