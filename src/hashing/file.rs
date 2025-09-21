//! File-based hashing utilities for efficient processing of large files.

use super::traits::{StreamingHasher, HashAlgorithm, HashUseCase};
use super::strategies::create_streaming_hasher;
use crate::error::{StandardizeError, StandardizeResult};
use std::path::Path;
use tokio::fs::File;
use tokio::io::{AsyncReadExt, BufReader};

/// Configuration for file hashing operations.
#[derive(Debug, Clone)]
pub struct FileHashConfig {
    /// Buffer size for reading files (default: 64KB).
    pub buffer_size: usize,
    
    /// Maximum file size to process (default: 100MB).
    pub max_file_size: Option<u64>,
    
    /// Hashing algorithm to use.
    pub algorithm: HashAlgorithm,
    
    /// Whether to verify file hasn't changed during hashing.
    pub verify_integrity: bool,
}

impl Default for FileHashConfig {
    fn default() -> Self {
        Self {
            buffer_size: 64 * 1024, // 64KB
            max_file_size: Some(100 * 1024 * 1024), // 100MB
            algorithm: HashAlgorithm::AHash,
            verify_integrity: false,
        }
    }
}

impl FileHashConfig {
    /// Create config optimized for specific use case.
    pub fn for_use_case(use_case: HashUseCase) -> Self {
        let mut config = Self::default();
        
        config.algorithm = HashAlgorithm::optimal_for(use_case);
        
        match use_case {
            HashUseCase::FileIntegrity => {
                config.verify_integrity = true;
                config.algorithm = HashAlgorithm::Blake3;
            }
            HashUseCase::CacheKey => {
                config.buffer_size = 128 * 1024; // Larger buffer for speed
                config.max_file_size = Some(50 * 1024 * 1024); // 50MB limit for cache
            }
            _ => {}
        }
        
        config
    }
    
    /// Set buffer size for reading files.
    pub fn with_buffer_size(mut self, size: usize) -> Self {
        self.buffer_size = size;
        self
    }
    
    /// Set maximum file size limit.
    pub fn with_max_file_size(mut self, size: Option<u64>) -> Self {
        self.max_file_size = size;
        self
    }
    
    /// Enable integrity verification.
    pub fn with_integrity_verification(mut self) -> Self {
        self.verify_integrity = true;
        self
    }
}

/// File hashing result with metadata.
#[derive(Debug, Clone)]
pub struct FileHashResult {
    /// The computed hash.
    pub hash: u64,
    
    /// File size in bytes.
    pub file_size: u64,
    
    /// File modification time.
    pub modified_time: u64,
    
    /// Time taken to hash the file (milliseconds).
    pub processing_time: u64,
    
    /// Algorithm used for hashing.
    pub algorithm: HashAlgorithm,
}

impl FileHashResult {
    /// Check if this hash is still valid for the file.
    pub async fn is_valid_for_file<P: AsRef<Path>>(&self, path: P) -> StandardizeResult<bool> {
        let metadata = tokio::fs::metadata(path.as_ref()).await?;
        
        let current_modified = metadata
            .modified()
            .map_err(|e| StandardizeError::io(e))?
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        
        Ok(self.file_size == metadata.len() && self.modified_time == current_modified)
    }
}

/// High-performance file hasher with streaming capabilities.
pub struct FileHasher {
    config: FileHashConfig,
    streaming_hasher: Box<dyn StreamingHasher>,
}

impl FileHasher {
    /// Create a new file hasher with default configuration.
    pub fn new() -> Self {
        let config = FileHashConfig::default();
        let streaming_hasher = create_streaming_hasher(config.algorithm);
        
        Self {
            config,
            streaming_hasher,
        }
    }
    
    /// Create with custom configuration.
    pub fn with_config(config: FileHashConfig) -> Self {
        let streaming_hasher = create_streaming_hasher(config.algorithm);
        
        Self {
            config,
            streaming_hasher,
        }
    }
    
    /// Create optimized for specific use case.
    pub fn for_use_case(use_case: HashUseCase) -> Self {
        Self::with_config(FileHashConfig::for_use_case(use_case))
    }
    
    /// Hash a file asynchronously with streaming for large files.
    pub async fn hash_file<P: AsRef<Path>>(&self, path: P) -> StandardizeResult<FileHashResult> {
        let path = path.as_ref();
        let start_time = std::time::Instant::now();
        
        // Get file metadata
        let metadata = tokio::fs::metadata(path).await?;
        let file_size = metadata.len();
        
        // Check file size limit
        if let Some(max_size) = self.config.max_file_size {
            if file_size > max_size {
                return Err(StandardizeError::validation(
                    format!("File too large: {} bytes (max: {} bytes)", file_size, max_size),
                ));
            }
        }
        
        let modified_time = metadata
            .modified()
            .map_err(|e| StandardizeError::io(e))?
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        
        // Open file for reading
        let file = File::open(path).await?;
        let mut reader = BufReader::with_capacity(self.config.buffer_size, file);
        
        // Initialize streaming hasher
        let mut hasher = self.streaming_hasher.new_hasher();
        let mut buffer = vec![0u8; self.config.buffer_size];
        
        // Stream file data through hasher
        loop {
            let bytes_read = reader.read(&mut buffer).await?;
            if bytes_read == 0 {
                break; // End of file
            }
            
            hasher.update(&buffer[..bytes_read]);
        }
        
        // Verify integrity if requested
        if self.config.verify_integrity {
            let current_metadata = tokio::fs::metadata(path).await?;
            if current_metadata.len() != file_size {
                return Err(StandardizeError::validation(
                    "File was modified during hashing".to_string(),
                ));
            }
        }
        
        let hash = hasher.finalize();
        let processing_time = start_time.elapsed().as_millis() as u64;
        
        Ok(FileHashResult {
            hash,
            file_size,
            modified_time,
            processing_time,
            algorithm: self.config.algorithm,
        })
    }
    
    /// Hash file content directly from string (for small files).
    pub fn hash_content(&self, content: &str) -> u64 {
        let mut hasher = self.streaming_hasher.new_hasher();
        hasher.update(content.as_bytes());
        hasher.finalize()
    }
    
    /// Hash multiple files in parallel.
    pub async fn hash_files<P: AsRef<Path>>(
        &self,
        paths: Vec<P>,
    ) -> Vec<StandardizeResult<FileHashResult>> {
        use futures::future::join_all;
        
        let futures = paths.into_iter().map(|path| self.hash_file(path));
        join_all(futures).await
    }
}

impl Default for FileHasher {
    fn default() -> Self {
        Self::new()
    }
}

/// Batch file hashing for processing many files efficiently.
pub struct BatchFileHasher {
    file_hasher: FileHasher,
    batch_size: usize,
}

impl BatchFileHasher {
    /// Create a new batch hasher.
    pub fn new(config: FileHashConfig, batch_size: usize) -> Self {
        Self {
            file_hasher: FileHasher::with_config(config),
            batch_size,
        }
    }
    
    /// Create with optimal settings for the system.
    pub fn with_optimal_settings(use_case: HashUseCase) -> Self {
        let batch_size = std::thread::available_parallelism()
            .map(|p| p.get() * 2)
            .unwrap_or(8);
        
        Self::new(FileHashConfig::for_use_case(use_case), batch_size)
    }
    
    /// Hash files in batches with progress reporting.
    pub async fn hash_files_with_progress<P: AsRef<Path> + Clone, F>(
        &self,
        paths: Vec<P>,
        mut progress_callback: F,
    ) -> Vec<StandardizeResult<FileHashResult>>
    where
        F: FnMut(usize, usize), // (completed, total)
    {
        let total = paths.len();
        let mut results = Vec::with_capacity(total);
        
        for batch in paths.chunks(self.batch_size) {
            let batch_results = self.file_hasher.hash_files(batch.to_vec()).await;
            
            for result in batch_results {
                results.push(result);
                progress_callback(results.len(), total);
            }
        }
        
        results
    }
}

/// Utility functions for common file hashing operations.
pub mod utils {
    use super::*;
    
    /// Quick hash of a file for cache key generation.
    pub async fn quick_hash_file<P: AsRef<Path>>(path: P) -> StandardizeResult<u64> {
        let hasher = FileHasher::for_use_case(HashUseCase::CacheKey);
        let result = hasher.hash_file(path).await?;
        Ok(result.hash)
    }
    
    /// Hash file with integrity verification.
    pub async fn hash_file_with_integrity<P: AsRef<Path>>(
        path: P,
    ) -> StandardizeResult<FileHashResult> {
        let hasher = FileHasher::for_use_case(HashUseCase::FileIntegrity);
        hasher.hash_file(path).await
    }
    
    /// Hash string content optimally.
    pub fn hash_string_content(content: &str, use_case: HashUseCase) -> u64 {
        let hasher = FileHasher::for_use_case(use_case);
        hasher.hash_content(content)
    }
    
    /// Check if a file has changed since last hash.
    pub async fn has_file_changed<P: AsRef<Path>>(
        path: P,
        last_hash_result: &FileHashResult,
    ) -> StandardizeResult<bool> {
        let is_valid = last_hash_result.is_valid_for_file(path.as_ref()).await?;
        Ok(!is_valid)
    }
}
