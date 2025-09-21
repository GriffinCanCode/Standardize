//! Configuration validation logic extracted from config.rs.
//!
//! This module contains all validation functions that were previously
//! in the inline validation module within config.rs (lines 98-254).

use crate::error::{StandardizeError, StandardizeResult, ResultExt};

/// Validates general configuration settings.
pub fn validate_general_config(config: &super::GeneralConfig) -> StandardizeResult<()> {
    validate_range("max_line_length", config.max_line_length, 40, 500)
        .with_component_context("GeneralConfig", "validation")
        .with_metadata("field", "max_line_length")
        .with_metadata("value", config.max_line_length.to_string())?;
        
    validate_range("indent_size", config.indent_size, 1, 8)
        .with_component_context("GeneralConfig", "validation")
        .with_metadata("field", "indent_size")
        .with_metadata("value", config.indent_size.to_string())?;
    
    if let Some(workers) = config.parallel_workers {
        validate_range("parallel_workers", workers, 1, 64)
            .with_component_context("GeneralConfig", "validation")
            .with_metadata("field", "parallel_workers")
            .with_metadata("value", workers.to_string())?;
    }
    
    Ok(())
}

/// Helper function to validate numeric ranges.
fn validate_range(field_name: &str, value: usize, min: usize, max: usize) -> StandardizeResult<()> {
    if value < min || value > max {
        return Err(StandardizeError::validation(
            format!("{} must be between {} and {}, got {}", field_name, min, max, value)
        ));
    }
    Ok(())
}

/// Helper function to validate numeric fields in JSON configuration.
fn validate_numeric_field(
    obj: &serde_json::Map<String, serde_json::Value>, 
    field_name: &str, 
    language: &str, 
    min: u64, 
    max: u64
) -> StandardizeResult<()> {
    let Some(field_value) = obj.get(field_name) else {
        return Ok(());
    };
    
    let Some(value) = field_value.as_u64() else {
        return Err(StandardizeError::validation(
            format!("{} {} must be a positive integer", language, field_name)
        ));
    };
    
    if value < min || value > max {
        return Err(StandardizeError::validation(
            format!("{} {} must be between {} and {}, got {}", language, field_name, min, max, value)
        ));
    }
    
    Ok(())
}

/// Helper function to validate enum fields in JSON configuration.
fn validate_enum_field(
    obj: &serde_json::Map<String, serde_json::Value>, 
    field_name: &str, 
    language: &str, 
    allowed_values: &[&str]
) -> StandardizeResult<()> {
    let Some(field_value) = obj.get(field_name) else {
        return Ok(());
    };
    
    let Some(value) = field_value.as_str() else {
        return Err(StandardizeError::validation(
            format!("{} {} must be a string", language, field_name)
        ));
    };
    
    if !allowed_values.contains(&value) {
        let allowed = allowed_values.join("', '");
        return Err(StandardizeError::validation(
            format!("{} {} must be one of ['{}'], got '{}'", language, field_name, allowed, value)
        ));
    }
    
    Ok(())
}

/// Validates Python-specific configuration.
pub fn validate_python_config(options: &serde_json::Value) -> StandardizeResult<()> {
    let Some(obj) = options.as_object() else {
        return Ok(());
    };
    
    validate_numeric_field(obj, "line_length", "Python", 40, 200)?;
    validate_enum_field(obj, "quote_style", "Python", &["single", "double"])?;
    
    Ok(())
}

/// Validates TypeScript/JavaScript-specific configuration.
pub fn validate_ts_js_config(options: &serde_json::Value, language: &str) -> StandardizeResult<()> {
    let Some(obj) = options.as_object() else {
        return Ok(());
    };
    
    validate_enum_field(obj, "trailing_commas", language, &["none", "es5", "all"])?;
    validate_enum_field(obj, "quote_props", language, &["as-needed", "consistent", "preserve"])?;
    
    Ok(())
}

/// Validates Rust-specific configuration.
pub fn validate_rust_config(options: &serde_json::Value) -> StandardizeResult<()> {
    let Some(obj) = options.as_object() else {
        return Ok(());
    };
    
    validate_enum_field(obj, "edition", "Rust", &["2015", "2018", "2021", "2024"])?;
    
    Ok(())
}

/// Validates language-specific configuration.
pub fn validate_language_config(language: &str, config: &super::LanguageConfig) -> StandardizeResult<()> {
    match language {
        "python" => validate_python_config(&config.options),
        "typescript" => validate_ts_js_config(&config.options, "TypeScript"),
        "javascript" => validate_ts_js_config(&config.options, "JavaScript"),
        "rust" => validate_rust_config(&config.options),
        _ => {
            // For unknown languages, just validate that options is a valid JSON object
            if !config.options.is_object() && !config.options.is_null() {
                return Err(StandardizeError::validation(
                    format!("Language '{}' options must be an object or null", language)
                ));
            }
            Ok(())
        }
    }
}

/// Validates plugin configuration against a schema if available.
pub fn validate_plugin_config(
    plugin_name: &str, 
    config: &serde_json::Value,
    schema: Option<&serde_json::Value>
) -> StandardizeResult<()> {
    let Some(schema) = schema else {
        return validate_basic_plugin_config(plugin_name, config);
    };
    
    // Use the plugin module's schema validation
    crate::plugin::validate_plugin_config_against_schema(config, schema, plugin_name)
}

/// Validates basic plugin configuration structure
fn validate_basic_plugin_config(
    plugin_name: &str,
    config: &serde_json::Value,
) -> StandardizeResult<()> {
    if !config.is_object() && !config.is_null() {
        return Err(StandardizeError::validation(
            format!("Plugin '{}' configuration must be an object or null", plugin_name)
        ));
    }
    Ok(())
}