//! File discovery and filtering utilities.

use crate::error::{StandardizeError, StandardizeResult};
use crate::parser::LanguageId;
use ignore::WalkBuilder;
use std::path::{Path, PathBuf};

/// File discovery options.
#[derive(Debug, Clone)]
pub struct DiscoveryOptions {
    /// Whether to respect .gitignore files.
    pub respect_gitignore: bool,
    
    /// Whether to follow symbolic links.
    pub follow_links: bool,
    
    /// Maximum file size to process (in bytes).
    pub max_file_size: Option<u64>,
    
    /// Additional patterns to ignore.
    pub ignore_patterns: Vec<String>,
    
    /// Specific languages to include (if empty, include all).
    pub include_languages: Vec<LanguageId>,
    
    /// Languages to exclude.
    pub exclude_languages: Vec<LanguageId>,
}

impl Default for DiscoveryOptions {
    fn default() -> Self {
        Self {
            respect_gitignore: true,
            follow_links: false,
            max_file_size: Some(10 * 1024 * 1024), // 10MB
            ignore_patterns: vec![
                "*.min.js".to_string(),
                "*.min.css".to_string(),
                "*.bundle.js".to_string(),
                "*.d.ts".to_string(),
            ],
            include_languages: Vec::new(),
            exclude_languages: Vec::new(),
        }
    }
}

/// File discovery engine for finding source files.
pub struct FileDiscovery {
    options: DiscoveryOptions,
}

impl FileDiscovery {
    /// Create a new file discovery engine.
    pub fn new(options: DiscoveryOptions) -> Self {
        Self { options }
    }

    /// Create with default options.
    pub fn with_defaults() -> Self {
        Self::new(DiscoveryOptions::default())
    }

    /// Discover files in the given paths.
    pub fn discover<P: AsRef<Path>>(&self, paths: Vec<P>) -> StandardizeResult<Vec<PathBuf>> {
        let mut all_files = Vec::new();

        for path in paths {
            let path = path.as_ref();
            
            if path.is_file() {
                if self.should_include_file(path)? {
                    all_files.push(path.to_path_buf());
                }
            } else if path.is_dir() {
                let files = self.discover_in_directory(path)?;
                all_files.extend(files);
            } else {
                return Err(StandardizeError::io(std::io::Error::new(
                    std::io::ErrorKind::NotFound,
                    format!("Path does not exist: {}", path.display()),
                )));
            }
        }

        // Remove duplicates and sort
        all_files.sort();
        all_files.dedup();

        Ok(all_files)
    }

    /// Discover files in a specific directory.
    fn discover_in_directory<P: AsRef<Path>>(&self, dir: P) -> StandardizeResult<Vec<PathBuf>> {
        let dir = dir.as_ref();
        let mut builder = WalkBuilder::new(dir);

        // Configure walk builder
        builder
            .follow_links(self.options.follow_links)
            .git_ignore(self.options.respect_gitignore)
            .git_global(self.options.respect_gitignore)
            .git_exclude(self.options.respect_gitignore);

        // Add custom ignore patterns
        for pattern in &self.options.ignore_patterns {
            builder.add_ignore(pattern);
        }

        let mut files = Vec::new();

        for result in builder.build() {
            match result {
                Ok(entry) => {
                    let path = entry.path();
                    
                    if path.is_file() && self.should_include_file(path)? {
                        files.push(path.to_path_buf());
                    }
                }
                Err(e) => {
                    tracing::warn!("Error walking directory: {}", e);
                }
            }
        }

        Ok(files)
    }

    /// Check if a file should be included based on options.
    fn should_include_file<P: AsRef<Path>>(&self, path: P) -> StandardizeResult<bool> {
        let path = path.as_ref();

        // Check file size
        if let Some(max_size) = self.options.max_file_size {
            if let Ok(metadata) = std::fs::metadata(path) {
                if metadata.len() > max_size {
                    return Ok(false);
                }
            }
        }

        // Use extension-based language detection
        let language_id = match LanguageId::from_path(&path.to_string_lossy()) {
            Some(lang) => lang,
            None => return Ok(false), // Not a supported file type
        };

        // Check include/exclude languages
        if !self.options.include_languages.is_empty() {
            if !self.options.include_languages.contains(&language_id) {
                return Ok(false);
            }
        }

        if self.options.exclude_languages.contains(&language_id) {
            return Ok(false);
        }

        // Check ignore patterns
        let path_str = path.to_string_lossy();
        for pattern in &self.options.ignore_patterns {
            if path_matches_pattern(&path_str, pattern) {
                return Ok(false);
            }
        }

        Ok(true)
    }

    /// Get discovery statistics.
    pub fn get_stats<P: AsRef<Path>>(&self, paths: Vec<P>) -> StandardizeResult<DiscoveryStats> {
        let files = self.discover(paths)?;
        let mut stats = DiscoveryStats::default();

        stats.total_files = files.len();

        let mut total_size = 0;
        let mut language_counts = std::collections::HashMap::new();

        for file in files {
            // Count by language
            if let Some(language_id) = LanguageId::from_path(&file.to_string_lossy()) {
                *language_counts.entry(language_id).or_insert(0) += 1;
            }

            // Add to total size
            if let Ok(metadata) = std::fs::metadata(&file) {
                total_size += metadata.len();
            }
        }

        stats.total_size_bytes = total_size;
        stats.files_by_language = language_counts;

        Ok(stats)
    }
}

/// Statistics about file discovery.
#[derive(Debug, Default)]
pub struct DiscoveryStats {
    /// Total number of files found.
    pub total_files: usize,
    
    /// Total size of all files in bytes.
    pub total_size_bytes: u64,
    
    /// Number of files by language.
    pub files_by_language: std::collections::HashMap<LanguageId, usize>,
}

impl DiscoveryStats {
    /// Print formatted statistics.
    pub fn print(&self) {
        println!("File Discovery Statistics:");
        println!("  Total files: {}", self.total_files);
        println!("  Total size: {}", crate::utils::format_file_size(self.total_size_bytes));
        
        if !self.files_by_language.is_empty() {
            println!("  Files by language:");
            let mut sorted_languages: Vec<_> = self.files_by_language.iter().collect();
            sorted_languages.sort_by_key(|(_, count)| std::cmp::Reverse(**count));
            
            for (language, count) in sorted_languages {
                println!("    {}: {}", language.as_str(), count);
            }
        }
    }
}

/// Check if a path matches a glob pattern.
fn path_matches_pattern(path: &str, pattern: &str) -> bool {
    // Simple pattern matching - in a full implementation, you'd use a proper glob library
    if pattern.starts_with('*') && pattern.len() > 1 {
        let suffix = &pattern[1..];
        path.ends_with(suffix)
    } else if pattern.ends_with('*') && pattern.len() > 1 {
        let prefix = &pattern[..pattern.len() - 1];
        path.starts_with(prefix)
    } else {
        path == pattern
    }
}

/// Batch file discovery for processing large numbers of files efficiently.
pub struct BatchFileDiscovery {
    discovery: FileDiscovery,
    batch_size: usize,
}

impl BatchFileDiscovery {
    /// Create a new batch discovery engine.
    pub fn new(options: DiscoveryOptions, batch_size: usize) -> Self {
        Self {
            discovery: FileDiscovery::new(options),
            batch_size,
        }
    }

    /// Discover files in batches.
    pub fn discover_batches<P: AsRef<Path>>(
        &self,
        paths: Vec<P>,
    ) -> StandardizeResult<Vec<Vec<PathBuf>>> {
        let all_files = self.discovery.discover(paths)?;
        
        Ok(all_files
            .chunks(self.batch_size)
            .map(|chunk| chunk.to_vec())
            .collect())
    }

    /// Get the optimal batch size based on system resources.
    pub fn optimal_batch_size() -> usize {
        // Base batch size on number of available CPU cores
        let cpu_count = std::thread::available_parallelism()
            .map(|p| p.get())
            .unwrap_or(4);
        
        // Use 4x CPU count as a reasonable batch size
        cpu_count * 4
    }
}

/// File filter for custom filtering logic.
pub trait FileFilter: Send + Sync {
    /// Check if a file should be included.
    fn should_include(&self, path: &Path) -> bool;
    
    /// Get a description of this filter.
    fn description(&self) -> &str;
}

/// Size-based file filter.
pub struct SizeFilter {
    max_size: u64,
}

impl SizeFilter {
    pub fn new(max_size: u64) -> Self {
        Self { max_size }
    }
}

impl FileFilter for SizeFilter {
    fn should_include(&self, path: &Path) -> bool {
        std::fs::metadata(path)
            .map(|m| m.len() <= self.max_size)
            .unwrap_or(false)
    }

    fn description(&self) -> &str {
        "Size filter"
    }
}

/// Language-based file filter.
pub struct LanguageFilter {
    allowed_languages: Vec<LanguageId>,
}

impl LanguageFilter {
    pub fn new(allowed_languages: Vec<LanguageId>) -> Self {
        Self { allowed_languages }
    }
}

impl FileFilter for LanguageFilter {
    fn should_include(&self, path: &Path) -> bool {
        LanguageId::from_path(&path.to_string_lossy())
            .map(|lang| self.allowed_languages.contains(&lang))
            .unwrap_or(false)
    }

    fn description(&self) -> &str {
        "Language filter"
    }
}

/// Composite filter that combines multiple filters.
pub struct CompositeFilter {
    filters: Vec<Box<dyn FileFilter>>,
}

impl CompositeFilter {
    pub fn new() -> Self {
        Self {
            filters: Vec::new(),
        }
    }

    pub fn add_filter<F: FileFilter + 'static>(mut self, filter: F) -> Self {
        self.filters.push(Box::new(filter));
        self
    }
}

impl FileFilter for CompositeFilter {
    fn should_include(&self, path: &Path) -> bool {
        self.filters.iter().all(|filter| filter.should_include(path))
    }

    fn description(&self) -> &str {
        "Composite filter"
    }
}

impl Default for CompositeFilter {
    fn default() -> Self {
        Self::new()
    }
}
