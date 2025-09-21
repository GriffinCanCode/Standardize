//! Fast language detection using sherlock-io for lightning-fast language identification.
//! This module provides enhanced language detection capabilities that go beyond simple
//! file extension matching, using content analysis and advanced heuristics.

use crate::error::{StandardizeError, StandardizeResult};
use crate::parser::LanguageId;
use std::collections::HashMap;
use std::path::Path;
use std::process::Command;
use serde::{Deserialize, Serialize};
use tracing::debug;

/// Sherlock-io JSON response structure
#[derive(Debug, Deserialize, Serialize)]
pub struct SherlockResponse {
    pub languages: Vec<SherlockLanguage>,
}

#[derive(Debug, Deserialize, Serialize)]
pub struct SherlockLanguage {
    pub name: String,
    pub file_count: usize,
    pub files: Vec<String>,
    pub percentage: Option<f64>,
    pub color: Option<String>,
}

/// Language detector using sherlock-io for fast and accurate language identification.
pub struct SherlockLanguageDetector {
    /// Cache for recently detected languages to avoid repeated analysis
    cache: dashmap::DashMap<String, LanguageId>,
    /// Cache for directory-level analysis results
    directory_cache: dashmap::DashMap<String, HashMap<String, String>>, // path -> language mapping
}

impl SherlockLanguageDetector {
    /// Create a new sherlock-based language detector.
    pub fn new() -> Self {
        Self {
            cache: dashmap::DashMap::new(),
            directory_cache: dashmap::DashMap::new(),
        }
    }

    /// Detect the language of a file using sherlock-io and fallback methods.
    pub fn detect_language(&self, file_path: &str, content: Option<&str>) -> StandardizeResult<LanguageId> {
        // Check cache first for performance
        if let Some(cached_language) = self.cache.get(file_path) {
            debug!("Using cached language detection for: {}", file_path);
            return Ok(*cached_language);
        }

        // Try sherlock-io detection first
        if let Ok(language) = self.detect_with_sherlock(file_path) {
            self.cache.insert(file_path.to_string(), language);
            return Ok(language);
        }

        // Try content-based detection if content is provided
        if let Some(file_content) = content {
            if let Ok(language) = self.detect_from_content(file_content, file_path) {
                self.cache.insert(file_path.to_string(), language);
                return Ok(language);
            }
        }

        // Fallback to extension-based detection
        let language = self.detect_from_path(file_path)?;
        self.cache.insert(file_path.to_string(), language);
        Ok(language)
    }

    /// Detect language using sherlock-io CLI tool.
    fn detect_with_sherlock(&self, file_path: &str) -> StandardizeResult<LanguageId> {
        let path = Path::new(file_path);
        let dir_path = path.parent().unwrap_or(Path::new("."));
        let dir_path_str = dir_path.to_string_lossy().into_owned();

        // Check directory cache first
        if let Some(dir_results) = self.directory_cache.get(&dir_path_str) {
            if let Some(language_name) = dir_results.get(file_path) {
                return self.parse_sherlock_language(language_name);
            }
        }

        // Run sherlock-io on the directory
        let output = Command::new("sherlock")
            .arg(&dir_path_str)
            .arg("--format")
            .arg("json")
            .arg("--verbose") // Get detailed file breakdown
            .output()
            .map_err(|e| {
                debug!("Failed to run sherlock command: {}", e);
                StandardizeError::internal(format!("Sherlock-io not available: {}", e))
            })?;

        if !output.status.success() {
            debug!("Sherlock command failed with status: {}", output.status);
            return Err(StandardizeError::internal("Sherlock-io execution failed"));
        }

        let output_str = String::from_utf8_lossy(&output.stdout);
        let sherlock_response: SherlockResponse = serde_json::from_str(&output_str)
            .map_err(|e| {
                debug!("Failed to parse sherlock JSON output: {}", e);
                StandardizeError::internal(format!("Failed to parse sherlock output: {}", e))
            })?;

        // Build directory cache from results
        let mut file_language_map = HashMap::new();
        for language in &sherlock_response.languages {
            for file in &language.files {
                // Normalize the file path for consistent matching
                let normalized_file = if file.starts_with("./") {
                    &file[2..] // Remove "./"
                } else {
                    file
                };
                
                file_language_map.insert(normalized_file.to_string(), language.name.clone());
            }
        }

        // Cache the directory results
        self.directory_cache.insert(dir_path_str, file_language_map.clone());

        // Find our specific file
        let file_name = path.file_name()
            .and_then(|name| name.to_str())
            .unwrap_or(file_path);
        
        // Try different path variations
        let path_variations = vec![
            file_path.to_string(),
            format!("./{}", file_path),
            file_name.to_string(),
        ];

        for variation in path_variations {
            if let Some(language_name) = file_language_map.get(&variation) {
                return self.parse_sherlock_language(language_name);
            }
        }

        debug!("File {} not found in sherlock results", file_path);
        Err(StandardizeError::internal("File not found in sherlock results"))
    }

    /// Convert sherlock language name to our LanguageId.
    fn parse_sherlock_language(&self, language_name: &str) -> StandardizeResult<LanguageId> {
        match language_name.to_lowercase().as_str() {
            "rust" => Ok(LanguageId::Rust),
            "python" => Ok(LanguageId::Python),
            "typescript" => Ok(LanguageId::TypeScript),
            "javascript" => Ok(LanguageId::JavaScript),
            // Handle common variations
            "rs" => Ok(LanguageId::Rust),
            "py" => Ok(LanguageId::Python),
            "ts" => Ok(LanguageId::TypeScript),
            "js" => Ok(LanguageId::JavaScript),
            _ => {
                debug!("Unsupported language detected by sherlock: {}", language_name);
                Err(StandardizeError::unsupported_language_with_suggestions(
                    language_name.to_string(),
                    vec![
                        "rust".to_string(),
                        "python".to_string(),
                        "typescript".to_string(),
                        "javascript".to_string(),
                    ]
                ))
            }
        }
    }

    /// Detect language from file content using sherlock-io.
    fn detect_from_content(&self, content: &str, file_path: &str) -> StandardizeResult<LanguageId> {
        // TODO: Use sherlock-io for content analysis once we understand the API
        // For now, let's implement basic heuristics as a fallback
        
        // Check for shebang lines
        if content.starts_with("#!") {
            if let Some(language) = self.detect_from_shebang(content) {
                debug!("Detected language from shebang for {}: {:?}", file_path, language);
                return Ok(language);
            }
        }

        // Basic syntax pattern matching
        if let Some(language) = self.detect_from_syntax_patterns(content) {
            debug!("Detected language from syntax patterns for {}: {:?}", file_path, language);
            return Ok(language);
        }

        // If content analysis fails, fall back to path-based detection
        self.detect_from_path(file_path)
    }

    /// Detect language from file path (extension-based).
    fn detect_from_path(&self, file_path: &str) -> StandardizeResult<LanguageId> {
        LanguageId::from_path(file_path)
            .ok_or_else(|| {
                let extension = Path::new(file_path)
                    .extension()
                    .and_then(|ext| ext.to_str())
                    .unwrap_or("unknown");
                
                StandardizeError::unsupported_language_with_suggestions(
                    extension.to_string(),
                    vec![
                        "rust (*.rs)".to_string(),
                        "python (*.py, *.pyi)".to_string(),
                        "typescript (*.ts, *.tsx)".to_string(),
                        "javascript (*.js, *.jsx, *.mjs)".to_string(),
                    ]
                )
            })
    }

    /// Detect language from shebang line.
    fn detect_from_shebang(&self, content: &str) -> Option<LanguageId> {
        if let Some(first_line) = content.lines().next() {
            if first_line.starts_with("#!") {
                if first_line.contains("python") || first_line.contains("python3") {
                    return Some(LanguageId::Python);
                }
                if first_line.contains("node") || first_line.contains("nodejs") {
                    return Some(LanguageId::JavaScript);
                }
            }
        }
        None
    }

    /// Detect language from basic syntax patterns.
    fn detect_from_syntax_patterns(&self, content: &str) -> Option<LanguageId> {
        // Simple heuristics - can be expanded
        let lines: Vec<&str> = content.lines().take(50).collect(); // Check first 50 lines
        
        // Count indicators for each language
        let mut scores = HashMap::new();
        
        for line in &lines {
            let trimmed = line.trim();
            
            // Rust indicators
            if trimmed.contains("fn ") || 
               trimmed.contains("impl ") || 
               trimmed.contains("struct ") ||
               trimmed.contains("enum ") ||
               trimmed.contains("use ") ||
               trimmed.contains("pub fn") ||
               trimmed.contains("let mut") ||
               trimmed.contains("&str") ||
               trimmed.contains("Option<") ||
               trimmed.contains("Result<") {
                *scores.entry(LanguageId::Rust).or_insert(0) += 1;
            }
            
            // Python indicators
            if trimmed.contains("def ") ||
               trimmed.contains("import ") ||
               trimmed.contains("from ") ||
               trimmed.contains("class ") ||
               trimmed.contains("if __name__") ||
               trimmed.ends_with(":") ||
               trimmed.contains("self.") ||
               trimmed.contains("elif ") {
                *scores.entry(LanguageId::Python).or_insert(0) += 1;
            }
            
            // TypeScript indicators
            if trimmed.contains("interface ") ||
               trimmed.contains("type ") ||
               trimmed.contains(": string") ||
               trimmed.contains(": number") ||
               trimmed.contains(": boolean") ||
               trimmed.contains("export interface") ||
               trimmed.contains("export type") ||
               trimmed.contains("export class") ||
               trimmed.contains("implements ") {
                *scores.entry(LanguageId::TypeScript).or_insert(0) += 1;
            }
            
            // JavaScript indicators (but not TypeScript-specific)
            if (trimmed.contains("function ") ||
                trimmed.contains("const ") ||
                trimmed.contains("let ") ||
                trimmed.contains("var ") ||
                trimmed.contains("export ") ||
                trimmed.contains("import ") ||
                trimmed.contains("require(") ||
                trimmed.contains("module.exports") ||
                trimmed.contains("console.log")) &&
               !trimmed.contains(": ") { // Less likely to be TypeScript
                *scores.entry(LanguageId::JavaScript).or_insert(0) += 1;
            }
        }
        
        // Return the language with the highest score
        scores.into_iter()
            .max_by_key(|(_, score)| *score)
            .and_then(|(lang, score)| if score > 0 { Some(lang) } else { None })
    }

    /// Clear the language detection cache.
    pub fn clear_cache(&self) {
        self.cache.clear();
        self.directory_cache.clear();
        debug!("Language detection cache cleared");
    }

    /// Get cache statistics.
    pub fn cache_stats(&self) -> (usize, usize) {
        let file_cache_len = self.cache.len();
        let dir_cache_len = self.directory_cache.len();
        (file_cache_len, dir_cache_len)
    }

    /// Preload language detection for a directory using sherlock-io.
    /// This is useful for bulk operations to avoid repeated sherlock calls.
    pub fn preload_directory(&self, dir_path: &str) -> StandardizeResult<()> {
        debug!("Preloading language detection for directory: {}", dir_path);
        
        let output = Command::new("sherlock")
            .arg(dir_path)
            .arg("--format")
            .arg("json")
            .arg("--verbose")
            .output()
            .map_err(|e| {
                debug!("Failed to run sherlock command for preloading: {}", e);
                StandardizeError::internal(format!("Sherlock-io not available: {}", e))
            })?;

        if !output.status.success() {
            debug!("Sherlock command failed with status: {}", output.status);
            return Err(StandardizeError::internal("Sherlock-io execution failed"));
        }

        let output_str = String::from_utf8_lossy(&output.stdout);
        let sherlock_response: SherlockResponse = serde_json::from_str(&output_str)
            .map_err(|e| {
                debug!("Failed to parse sherlock JSON output: {}", e);
                StandardizeError::internal(format!("Failed to parse sherlock output: {}", e))
            })?;

        // Build directory cache from results
        let mut file_language_map = HashMap::new();
        for language in &sherlock_response.languages {
            for file in &language.files {
                let normalized_file = if file.starts_with("./") {
                    &file[2..]
                } else {
                    file
                };
                file_language_map.insert(normalized_file.to_string(), language.name.clone());
            }
        }

        // Cache the directory results
        let file_count = file_language_map.len();
        self.directory_cache.insert(dir_path.to_string(), file_language_map);
        debug!("Preloaded {} files for directory {}", file_count, dir_path);
        
        Ok(())
    }
}

impl Default for SherlockLanguageDetector {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_detect_rust_from_content() {
        let detector = SherlockLanguageDetector::new();
        let rust_content = r#"
fn main() {
    let x: i32 = 42;
    println!("Hello, world!");
}
        "#;
        
        let result = detector.detect_language("test.unknown", Some(rust_content));
        assert!(result.is_ok());
        assert_eq!(result.unwrap(), LanguageId::Rust);
    }

    #[test]
    fn test_detect_python_from_content() {
        let detector = SherlockLanguageDetector::new();
        let python_content = r#"
def main():
    import os
    print("Hello, world!")

if __name__ == "__main__":
    main()
        "#;
        
        let result = detector.detect_language("test.unknown", Some(python_content));
        assert!(result.is_ok());
        assert_eq!(result.unwrap(), LanguageId::Python);
    }

    #[test]
    fn test_detect_from_extension() {
        let detector = SherlockLanguageDetector::new();
        
        assert_eq!(detector.detect_language("test.rs", None).unwrap(), LanguageId::Rust);
        assert_eq!(detector.detect_language("test.py", None).unwrap(), LanguageId::Python);
        assert_eq!(detector.detect_language("test.ts", None).unwrap(), LanguageId::TypeScript);
        assert_eq!(detector.detect_language("test.js", None).unwrap(), LanguageId::JavaScript);
    }

    #[test]
    fn test_detect_from_shebang() {
        let detector = SherlockLanguageDetector::new();
        let python_shebang = "#!/usr/bin/env python3\nprint('Hello')";
        let js_shebang = "#!/usr/bin/env node\nconsole.log('Hello')";
        
        let py_result = detector.detect_language("script", Some(python_shebang));
        assert_eq!(py_result.unwrap(), LanguageId::Python);
        
        let js_result = detector.detect_language("script", Some(js_shebang));
        assert_eq!(js_result.unwrap(), LanguageId::JavaScript);
    }

    #[test]
    fn test_cache_functionality() {
        let detector = SherlockLanguageDetector::new();
        
        // First detection should cache the result
        let result1 = detector.detect_language("test.rs", None);
        assert!(result1.is_ok());
        
        // Second detection should use cache
        let result2 = detector.detect_language("test.rs", None);
        assert!(result2.is_ok());
        assert_eq!(result1.unwrap(), result2.unwrap());
        
        // Verify cache has entries
        let (file_cache_size, _) = detector.cache_stats();
        assert_eq!(file_cache_size, 1);
        
        // Clear cache
        detector.clear_cache();
        let (file_cache_size_after_clear, dir_cache_size_after_clear) = detector.cache_stats();
        assert_eq!(file_cache_size_after_clear, 0);
        assert_eq!(dir_cache_size_after_clear, 0);
    }
}
