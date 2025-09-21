//! Test script to verify sherlock-io integration works correctly

use std::process::Command;
use serde::{Deserialize, Serialize};

#[derive(Debug, Deserialize, Serialize)]
struct SherlockResponse {
    pub languages: Vec<SherlockLanguage>,
}

#[derive(Debug, Deserialize, Serialize)]
struct SherlockLanguage {
    pub name: String,
    pub file_count: usize,
    pub files: Vec<String>,
    pub percentage: Option<f64>,
    pub color: Option<String>,
}

fn main() {
    println!("Testing sherlock-io integration...");

    // Test with the current directory
    let output = Command::new("sherlock")
        .arg(".")
        .arg("--format")
        .arg("json")
        .arg("--verbose")
        .output();

    match output {
        Ok(output) => {
            if output.status.success() {
                println!("Sherlock command succeeded!");
                
                let output_str = String::from_utf8_lossy(&output.stdout);
                match serde_json::from_str::<SherlockResponse>(&output_str) {
                    Ok(response) => {
                        println!("Successfully parsed sherlock JSON response!");
                        println!("Found {} language(s):", response.languages.len());
                        
                        for language in &response.languages {
                            println!("  - {}: {} files", language.name, language.file_count);
                            for file in language.files.iter().take(3) {
                                println!("    * {}", file);
                            }
                            if language.files.len() > 3 {
                                println!("    ... and {} more", language.files.len() - 3);
                            }
                        }

                        // Test language mapping
                        for language in &response.languages {
                            let mapped_language = match language.name.to_lowercase().as_str() {
                                "rust" => "LanguageId::Rust",
                                "python" => "LanguageId::Python",
                                "typescript" => "LanguageId::TypeScript",
                                "javascript" => "LanguageId::JavaScript",
                                other => &format!("Unsupported: {}", other),
                            };
                            println!("  {} -> {}", language.name, mapped_language);
                        }
                    }
                    Err(e) => {
                        println!("Failed to parse JSON: {}", e);
                        println!("Raw output:\n{}", output_str);
                    }
                }
            } else {
                println!("Sherlock command failed with status: {}", output.status);
                println!("Stderr: {}", String::from_utf8_lossy(&output.stderr));
            }
        }
        Err(e) => {
            println!("Failed to run sherlock command: {}", e);
        }
    }
}
