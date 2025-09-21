//! Cache entry and key-value abstractions.
//!
//! This module defines the core data structures used throughout the caching system,
//! providing type safety and efficient serialization.

use crate::{
    error::{StandardizeError, StandardizeResult},
    hashing::{CompositeHash, CompositeHashBuilder, HashUseCase, utils as hash_utils},
};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fmt::{self, Debug, Display},
    hash::{Hash},
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use super::{CacheError, CacheResult, traits::Cacheable};

/// Trait for cache keys - must be hashable, serializable, and comparable.
pub trait CacheKey: 
    Clone + Debug + Display + Hash + Eq + Send + Sync + Serialize + for<'de> Deserialize<'de> 
{
    /// Get a string representation suitable for storage
    fn as_storage_key(&self) -> String;
    
    /// Create from storage key
    fn from_storage_key(key: &str) -> CacheResult<Self>
    where 
        Self: Sized;
    
    /// Get the estimated memory size
    fn memory_size(&self) -> usize;
}

/// Trait for cache values - must be serializable and clonable.
pub trait CacheValue: 
    Clone + Debug + Send + Sync + Serialize + for<'de> Deserialize<'de> 
{
    /// Get the estimated memory size
    fn memory_size(&self) -> usize;
    
    /// Validate the value integrity
    fn validate(&self) -> CacheResult<()> {
        Ok(()) // Default: always valid
    }
}

/// Standard string-based cache key implementation.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct StringKey(pub String);

impl Display for StringKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

impl CacheKey for StringKey {
    fn as_storage_key(&self) -> String {
        self.0.clone()
    }
    
    fn from_storage_key(key: &str) -> CacheResult<Self> {
        Ok(StringKey(key.to_string()))
    }
    
    fn memory_size(&self) -> usize {
        self.0.len() + std::mem::size_of::<String>()
    }
}

impl From<String> for StringKey {
    fn from(s: String) -> Self {
        StringKey(s)
    }
}

impl From<&str> for StringKey {
    fn from(s: &str) -> Self {
        StringKey(s.to_string())
    }
}

/// Path-based cache key for file system operations.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct PathKey(pub std::path::PathBuf);

impl Display for PathKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0.display())
    }
}

impl CacheKey for PathKey {
    fn as_storage_key(&self) -> String {
        self.0.to_string_lossy().to_string()
    }
    
    fn from_storage_key(key: &str) -> CacheResult<Self> {
        Ok(PathKey(std::path::PathBuf::from(key)))
    }
    
    fn memory_size(&self) -> usize {
        self.0.as_os_str().len() + std::mem::size_of::<std::path::PathBuf>()
    }
}

// Implementation for basic String type
impl CacheKey for String {
    fn as_storage_key(&self) -> String {
        self.clone()
    }
    
    fn from_storage_key(key: &str) -> CacheResult<Self> {
        Ok(key.to_string())
    }
    
    fn memory_size(&self) -> usize {
        self.len() + std::mem::size_of::<String>()
    }
}

/// Advanced cache entry with metadata and validation.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(bound = "")]
pub struct CacheEntry<V: CacheValue> {
    /// The cached value
    pub value: V,
    
    /// Entry creation timestamp
    pub created_at: SystemTime,
    
    /// Last accessed timestamp
    pub last_accessed: SystemTime,
    
    /// Last modified timestamp
    pub last_modified: SystemTime,
    
    /// Expiration time (if any)
    pub expires_at: Option<SystemTime>,
    
    /// Access count for LFU policies
    pub access_count: u64,
    
    /// Entry size in bytes
    pub size: usize,
    
    /// Composite hash for validation
    pub validation_hash: Option<CompositeHash>,
    
    /// Additional metadata
    pub metadata: BTreeMap<String, String>,
    
    /// Priority for eviction (higher = keep longer)
    pub priority: u8,
    
    /// Compression flag
    pub is_compressed: bool,
}


impl<V: CacheValue> CacheEntry<V> {
    /// Create a new cache entry
    pub fn new(value: V) -> Self {
        let now = SystemTime::now();
        let size = value.memory_size();
        
        Self {
            value,
            created_at: now,
            last_accessed: now,
            last_modified: now,
            expires_at: None,
            access_count: 0,
            size,
            validation_hash: None,
            metadata: BTreeMap::new(),
            priority: 128, // Default medium priority
            is_compressed: false,
        }
    }
    
    /// Create entry with TTL
    pub fn with_ttl(value: V, ttl: Duration) -> Self {
        let now = SystemTime::now();
        let mut entry = Self::new(value);
        entry.expires_at = Some(now + ttl);
        entry
    }
    
    /// Create entry with validation hash
    pub fn with_validation<K: CacheKey>(
        key: &K,
        value: V,
        config: &impl Serialize,
    ) -> StandardizeResult<Self> {
        let mut entry = Self::new(value);
        entry.validation_hash = Some(Self::create_validation_hash(key, &entry, config)?);
        Ok(entry)
    }
    
    /// Check if the entry has not expired
    fn check_not_expired(&self) -> CacheResult<()> {
        if let Some(expires_at) = self.expires_at {
            if SystemTime::now() > expires_at {
                return Err(CacheError::EntryExpired("Cache entry has expired".to_string()));
            }
        }
        Ok(())
    }

    /// Validate the cached value
    fn validate_value(value: &V) -> CacheResult<()> {
        // Simple validation - just check if the value is valid
        // You could add more sophisticated validation logic here
        if value.memory_size() > 0 {
            Ok(())
        } else {
            Err(CacheError::Validation("Invalid cache value".to_string()))
        }
    }

    fn create_validation_hash<K: CacheKey>(
        key: &K,
        entry: &CacheEntry<V>,
        config: &impl Serialize,
    ) -> StandardizeResult<CompositeHash> {
        let builder = CompositeHashBuilder::for_use_case(HashUseCase::CacheKey);
        
        let key_bytes = Self::serialize_key(key)?;
        let value_bytes = Self::serialize_value(&entry.value)?;
        let metadata = Self::build_metadata(&key_bytes, entry)?;
        
        // Convert Vec<u8> to &[u8] for the hash function
        let metadata_refs: BTreeMap<String, &[u8]> = metadata
            .iter()
            .map(|(k, v)| (k.clone(), v.as_slice()))
            .collect();
        
        let hash = builder.hash_with_metadata(&value_bytes, &metadata_refs);
        let config_hash = hash_utils::config_hash(config)?;
        
        Ok(hash.with_metadata("config".to_string(), config_hash))
    }
    
    fn serialize_key<K: CacheKey>(key: &K) -> StandardizeResult<Vec<u8>> {
        bincode::serialize(key)
            .map_err(|e| StandardizeError::internal(format!("Key serialization failed: {}", e)))
    }
    
    fn serialize_value(value: &V) -> StandardizeResult<Vec<u8>> {
        bincode::serialize(value)
            .map_err(|e| StandardizeError::internal(format!("Value serialization failed: {}", e)))
    }
    
    fn build_metadata(key_bytes: &[u8], entry: &CacheEntry<V>) -> StandardizeResult<BTreeMap<String, Vec<u8>>> {
        let created_bytes = entry.created_at
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs()
            .to_le_bytes();
            
        let mut metadata = BTreeMap::new();
        metadata.insert("key".to_string(), key_bytes.to_vec());
        metadata.insert("created".to_string(), created_bytes.to_vec());
        
        Ok(metadata)
    }
    
    /// Record an access to this entry
    pub fn record_access(&mut self) {
        self.last_accessed = SystemTime::now();
        self.access_count = self.access_count.saturating_add(1);
    }
    
    /// Update the entry value
    pub fn update_value(&mut self, new_value: V) {
        self.value = new_value;
        self.last_modified = SystemTime::now();
        self.size = self.value.memory_size();
        self.validation_hash = None; // Invalidate hash
    }
    
    /// Check if the entry has expired
    pub fn is_expired(&self) -> bool {
        if let Some(expires_at) = self.expires_at {
            SystemTime::now() > expires_at
        } else {
            false
        }
    }
    
    /// Get time until expiration
    pub fn time_to_expiry(&self) -> Option<Duration> {
        self.expires_at.and_then(|expires_at| {
            expires_at.duration_since(SystemTime::now()).ok()
        })
    }
    
    /// Get age of the entry
    pub fn age(&self) -> Duration {
        SystemTime::now().duration_since(self.created_at).unwrap_or_default()
    }
    
    /// Get time since last access
    pub fn time_since_access(&self) -> Duration {
        SystemTime::now().duration_since(self.last_accessed).unwrap_or_default()
    }
    
    /// Set metadata
    pub fn set_metadata<Key: ToString, Val: ToString>(&mut self, key: Key, value: Val) {
        self.metadata.insert(key.to_string(), value.to_string());
    }
    
    /// Get metadata
    pub fn get_metadata(&self, key: &str) -> Option<&String> {
        self.metadata.get(key)
    }
    
    /// Set priority (0-255, higher = more important)
    pub fn set_priority(&mut self, priority: u8) {
        self.priority = priority;
    }
    
    /// Validate entry against current state
    pub fn validate_against<K: CacheKey>(
        &self,
        key: &K,
        expected_value: &V,
        config: &impl Serialize,
    ) -> StandardizeResult<bool> {
        let stored_hash = self.validation_hash.as_ref().ok_or_else(|| {
            StandardizeError::internal("No validation hash present".to_string())
        })?;
        
        let validation_entry = Self::with_validation(key, expected_value.clone(), config)?;
        let validation_hash = validation_entry.validation_hash.as_ref().ok_or_else(|| {
            StandardizeError::internal("Failed to create validation hash".to_string())
        })?;
        
        Ok(stored_hash.is_valid(validation_hash))
    }
}

impl<V: CacheValue> Cacheable for CacheEntry<V> {
    fn memory_size(&self) -> usize {
        self.size + 
        std::mem::size_of::<Self>() + 
        self.metadata.iter().map(|(k, v)| k.len() + v.len()).sum::<usize>()
    }
    
    fn is_expired(&self) -> bool {
        self.is_expired()
    }
    
    fn expires_at(&self) -> Option<SystemTime> {
        self.expires_at
    }
    
    fn validate(&self) -> CacheResult<()> {
        Self::check_not_expired(self)?;
        Self::validate_value(&self.value)
    }
    
    // These methods are not part of the Cacheable trait
    // fn check_not_expired(&self) -> CacheResult<()> {
    //     if self.is_expired() {
    //         Err(CacheError::EntryExpired("Entry has expired".to_string()))
    //     } else {
    //         Ok(())
    //     }
    // }
    //
    // fn validate_value(value: &V) -> CacheResult<()> {
    //     value.validate().map_err(|e| CacheError::Storage(e.to_string()))
    // }
    
    fn compress(&self) -> CacheResult<Vec<u8>> {
        // First serialize the data
        let serialized = bincode::serialize(self)
            .map_err(|e| CacheError::Serialization(e.to_string()))?;
        
        // Then compress with gzip
        use flate2::write::GzEncoder;
        use flate2::Compression;
        use std::io::Write;
        
        let mut encoder = GzEncoder::new(Vec::new(), Compression::default());
        encoder.write_all(&serialized)
            .map_err(|e| CacheError::Compression(e.to_string()))?;
        
        encoder.finish()
            .map_err(|e| CacheError::Compression(e.to_string()))
    }
    
    fn decompress(data: &[u8]) -> CacheResult<Self> {
        // First decompress with gzip
        use flate2::read::GzDecoder;
        use std::io::Read;
        
        let mut decoder = GzDecoder::new(data);
        let mut decompressed = Vec::new();
        decoder.read_to_end(&mut decompressed)
            .map_err(|e| CacheError::Compression(e.to_string()))?;
        
        // Then deserialize
        bincode::deserialize(&decompressed)
            .map_err(|e| CacheError::Serialization(e.to_string()))
    }
    
    fn cache_priority(&self) -> u8 {
        self.priority
    }
}

/// Formatted code cache value - main use case for this project.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FormattedCode {
    /// Original file content
    pub original_content: String,
    
    /// Formatted content
    pub formatted_content: String,
    
    /// File modification time at formatting
    pub file_mtime: SystemTime,
    
    /// Formatting configuration hash
    pub config_hash: String,
    
    /// Language identifier
    pub language: String,
    
    /// Formatting warnings/errors
    pub warnings: Vec<String>,
    
    /// Processing time in milliseconds
    pub processing_time: u64,
}

impl FormattedCode {
    pub fn new(
        original_content: String,
        formatted_content: String,
        file_mtime: SystemTime,
        config_hash: String,
        language: String,
        processing_time: u64,
    ) -> Self {
        Self {
            original_content,
            formatted_content,
            file_mtime,
            config_hash,
            language,
            warnings: Vec::new(),
            processing_time,
        }
    }
    
    pub fn with_warnings(mut self, warnings: Vec<String>) -> Self {
        self.warnings = warnings;
        self
    }
    
    /// Check if content was actually changed by formatting
    pub fn was_changed(&self) -> bool {
        self.original_content != self.formatted_content
    }
    
    /// Get the compression ratio if stored compressed
    pub fn compression_ratio(&self) -> f64 {
        let original_size = self.original_content.len();
        let formatted_size = self.formatted_content.len();
        
        if original_size > 0 {
            formatted_size as f64 / original_size as f64
        } else {
            1.0
        }
    }
}

impl CacheValue for FormattedCode {
    fn memory_size(&self) -> usize {
        self.original_content.len() +
        self.formatted_content.len() +
        self.config_hash.len() +
        self.language.len() +
        self.warnings.iter().map(|w| w.len()).sum::<usize>() +
        std::mem::size_of::<Self>()
    }
    
    fn validate(&self) -> CacheResult<()> {
        if self.original_content.is_empty() {
            return Err(CacheError::Storage("Original content cannot be empty".into()));
        }
        if self.language.is_empty() {
            return Err(CacheError::Storage("Language identifier cannot be empty".into()));
        }
        Ok(())
    }
}

// Implement CacheValue for common types
impl CacheValue for String {
    fn memory_size(&self) -> usize {
        self.len() + std::mem::size_of::<String>()
    }
}

impl CacheValue for Vec<u8> {
    fn memory_size(&self) -> usize {
        self.len() + std::mem::size_of::<Vec<u8>>()
    }
}

impl CacheValue for i32 {
    fn memory_size(&self) -> usize {
        std::mem::size_of::<i32>()
    }
}

impl CacheValue for i64 {
    fn memory_size(&self) -> usize {
        std::mem::size_of::<i64>()
    }
}

impl CacheValue for f64 {
    fn memory_size(&self) -> usize {
        std::mem::size_of::<f64>()
    }
}
