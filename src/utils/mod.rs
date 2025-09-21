//! Utility modules for Standardize.

pub mod git_hooks;
pub mod file_discovery;
pub mod caching;
pub mod language_detection;

use crate::error::StandardizeResult;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// Check if a path is a supported source file.
pub fn is_supported_file<P: AsRef<Path>>(path: P) -> bool {
    use crate::parser::LanguageId;
    
    let path = path.as_ref();
    path.is_file() && LanguageId::from_path(&path.to_string_lossy()).is_some()
}

/// Get the file size in bytes.
pub fn get_file_size<P: AsRef<Path>>(path: P) -> StandardizeResult<u64> {
    let metadata = std::fs::metadata(path)?;
    Ok(metadata.len())
}

/// Check if a directory should be ignored (e.g., .git, node_modules).
pub fn should_ignore_directory(dir_name: &str) -> bool {
    matches!(
        dir_name,
        ".git" 
        | "node_modules" 
        | "target" 
        | "__pycache__" 
        | ".mypy_cache"
        | ".pytest_cache"
        | "dist"
        | "build"
        | ".venv"
        | "venv"
        | ".idea"
        | ".vscode"
    )
}

/// Format file size in human-readable format.
pub fn format_file_size(size: u64) -> String {
    const UNITS: &[&str] = &["B", "KB", "MB", "GB", "TB"];
    let mut size = size as f64;
    let mut unit_index = 0;
    
    while size >= 1024.0 && unit_index < UNITS.len() - 1 {
        size /= 1024.0;
        unit_index += 1;
    }
    
    if unit_index == 0 {
        format!("{} {}", size as u64, UNITS[unit_index])
    } else {
        format!("{:.1} {}", size, UNITS[unit_index])
    }
}

/// Format duration in human-readable format.
pub fn format_duration(duration: std::time::Duration) -> String {
    let total_ms = duration.as_millis();
    
    if total_ms < 1000 {
        format!("{}ms", total_ms)
    } else if total_ms < 60_000 {
        format!("{:.1}s", total_ms as f64 / 1000.0)
    } else {
        let minutes = total_ms / 60_000;
        let seconds = (total_ms % 60_000) as f64 / 1000.0;
        format!("{}m{:.1}s", minutes, seconds)
    }
}

/// Create a backup of a file before modifying it.
/// Returns the backup file path as Arc<str> for efficient sharing.
pub fn create_backup<P: AsRef<Path>>(original_path: P) -> StandardizeResult<(PathBuf, Arc<str>)> {
    let original_path = original_path.as_ref();
    let backup_path = original_path.with_extension(
        format!("{}.backup", 
            original_path
                .extension()
                .and_then(|ext| ext.to_str())
                .unwrap_or("")
        )
    );
    
    std::fs::copy(original_path, &backup_path)?;
    let backup_path_str = Arc::from(backup_path.to_string_lossy().into_owned().into_boxed_str());
    Ok((backup_path, backup_path_str))
}

/// Remove a backup file.
pub fn remove_backup<P: AsRef<Path>>(backup_path: P) -> StandardizeResult<()> {
    std::fs::remove_file(backup_path)?;
    Ok(())
}

/// Calculate a fast hash of file content for change detection.
pub fn calculate_content_hash(content: &str) -> u64 {
    use crate::hashing::utils;
    utils::content_hash(content)
}

/// Calculate a hash optimized for cache keys.
pub fn calculate_cache_hash(content: &str) -> u64 {
    use crate::hashing::utils;
    utils::quick_hash(content)
}

/// Calculate configuration fingerprint hash.
pub fn calculate_config_hash<T: serde::Serialize>(config: &T) -> crate::error::StandardizeResult<u64> {
    use crate::hashing::utils;
    utils::config_hash(config)
}

/// Check if we have write permission for a file.
pub fn can_write_file<P: AsRef<Path>>(path: P) -> bool {
    use std::fs::OpenOptions;
    
    OpenOptions::new()
        .write(true)
        .open(path)
        .is_ok()
}

/// Normalize path separators for cross-platform compatibility.
/// Returns Arc<str> for efficient sharing of normalized paths.
pub fn normalize_path<P: AsRef<Path>>(path: P) -> Arc<str> {
    let normalized = path.as_ref()
        .to_string_lossy()
        .replace('\\', "/");
    Arc::from(normalized.into_boxed_str())
}

/// Normalize path separators for cross-platform compatibility (String version).
/// Use normalize_path for better memory efficiency.
pub fn normalize_path_string<P: AsRef<Path>>(path: P) -> String {
    path.as_ref()
        .to_string_lossy()
        .replace('\\', "/")
}
