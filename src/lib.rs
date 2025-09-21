//! # Standardize
//!
//! A high-performance, extensible code formatting tool for multiple programming languages.
//! Built with SOLID principles and modern Rust practices.

pub mod config;
pub mod core;
pub mod error;
pub mod formatting;
pub mod hashing;
pub mod language;
pub mod parser;
pub mod plugin;
pub mod utils;

pub use crate::{
    config::{Config, ConfigManager},
    core::{StandardizeEngine, FormatResult},
    error::{StandardizeError, StandardizeResult as Result},
    formatting::{FormatOptions, Formatter},
    hashing::{HashingManager, HashUseCase, HashAlgorithm},
};

use std::{path::Path, sync::Arc};

/// The main entry point for the Standardize formatting engine.
/// Optimized with smart pointers for efficient memory usage and sharing.
pub struct Standardize {
    engine: Arc<StandardizeEngine>,
}

impl Standardize {
    /// Create a new Standardize instance with the given configuration.
    pub fn new(config: Config) -> Result<Self> {
        let engine = StandardizeEngine::new(config)?;
        Ok(Self { 
            engine: Arc::new(engine),
        })
    }

    /// Format a single source file.
    pub async fn format_file(&self, file_path: impl AsRef<Path>) -> Result<FormatResult> {
        let path_str = file_path.as_ref().to_string_lossy();
        self.engine.format_file(&path_str).await
    }

    /// Format multiple files in parallel.
    /// Uses smart pointers to efficiently share file paths.
    pub async fn format_files(&self, file_paths: impl IntoIterator<Item = impl AsRef<Path>>) -> Result<Vec<FormatResult>> {
        let paths: Vec<String> = file_paths
            .into_iter()
            .map(|p| p.as_ref().to_string_lossy().into_owned())
            .collect();
        self.engine.format_files(paths).await
    }

    /// Check if files are properly formatted without making changes.
    pub async fn check_files(&self, file_paths: impl IntoIterator<Item = impl AsRef<Path>>) -> Result<Vec<FormatResult>> {
        let paths: Vec<String> = file_paths
            .into_iter()
            .map(|p| p.as_ref().to_string_lossy().into_owned())
            .collect();
        self.engine.check_files(paths).await
    }

    /// Get a reference to the underlying engine for advanced operations.
    pub fn engine(&self) -> &Arc<StandardizeEngine> {
        &self.engine
    }

    /// Check if the engine supports a specific language.
    pub fn supports_language(&self, language: &str) -> bool {
        self.engine
            .supported_languages()
            .iter()
            .any(|lang| lang.as_str() == language)
    }
}

impl Clone for Standardize {
    fn clone(&self) -> Self {
        Self {
            engine: Arc::clone(&self.engine),
        }
    }
}
