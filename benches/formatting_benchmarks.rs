//! Performance benchmarks for Standardize formatting operations.

use criterion::{black_box, criterion_group, criterion_main, Criterion, BenchmarkId};
use standardize::{
    config::Config,
    core::EngineBuilder,
    hashing::{HashingManager, HashAlgorithm, HashUseCase},
    parser::LanguageId,
};
use std::time::Duration;

/// Sample Rust code for benchmarking.
const RUST_SAMPLE: &str = r#"
use std::collections::HashMap;
use std::fs::File;
use std::io::{BufRead, BufReader};

#[derive(Debug, Clone)]
pub struct DataProcessor {
    data: HashMap<String, Vec<i32>>,
    config: ProcessorConfig,
}

impl DataProcessor {
    pub fn new(config: ProcessorConfig) -> Self {
        Self {
            data: HashMap::new(),
            config,
        }
    }

    pub fn load_data(&mut self, filename: &str) -> Result<(), Box<dyn std::error::Error>> {
        let file = File::open(filename)?;
        let reader = BufReader::new(file);
        
        for line in reader.lines() {
            let line = line?;
            let parts: Vec<&str> = line.split(',').collect();
            
            if parts.len() >= 2 {
                let key = parts[0].to_string();
                let value: i32 = parts[1].parse()?;
                
                self.data.entry(key).or_insert_with(Vec::new).push(value);
            }
        }
        
        Ok(())
    }

    pub fn process_data(&self) -> HashMap<String, f64> {
        let mut results = HashMap::new();
        
        for (key, values) in &self.data {
            let sum: i32 = values.iter().sum();
            let avg = sum as f64 / values.len() as f64;
            results.insert(key.clone(), avg);
        }
        
        results
    }
}

#[derive(Debug, Clone)]
pub struct ProcessorConfig {
    pub max_entries: usize,
    pub precision: u8,
}

impl Default for ProcessorConfig {
    fn default() -> Self {
        Self {
            max_entries: 1000,
            precision: 2,
        }
    }
}

fn main() {
    let config = ProcessorConfig::default();
    let mut processor = DataProcessor::new(config);
    
    match processor.load_data("data.csv") {
        Ok(()) => {
            let results = processor.process_data();
            println!("Processed {} entries", results.len());
        }
        Err(e) => {
            eprintln!("Error: {}", e);
        }
    }
}
"#;

/// Sample Python code for benchmarking.
const PYTHON_SAMPLE: &str = r#"
import json
import os
from typing import Dict, List, Optional, Union
from dataclasses import dataclass
from pathlib import Path

@dataclass
class DataProcessor:
    """A data processor for handling CSV-like data."""
    
    max_entries: int = 1000
    precision: int = 2
    
    def __init__(self, config_path: Optional[str] = None):
        self.data: Dict[str, List[int]] = {}
        self.results: Dict[str, float] = {}
        
        if config_path and Path(config_path).exists():
            self.load_config(config_path)
    
    def load_config(self, config_path: str) -> None:
        """Load configuration from JSON file."""
        try:
            with open(config_path, 'r') as f:
                config = json.load(f)
                self.max_entries = config.get('max_entries', 1000)
                self.precision = config.get('precision', 2)
        except (FileNotFoundError, json.JSONDecodeError) as e:
            print(f"Error loading config: {e}")
    
    def load_data(self, filename: str) -> bool:
        """Load data from CSV file."""
        try:
            with open(filename, 'r') as f:
                for line in f:
                    parts = line.strip().split(',')
                    
                    if len(parts) >= 2:
                        key = parts[0]
                        try:
                            value = int(parts[1])
                            if key not in self.data:
                                self.data[key] = []
                            self.data[key].append(value)
                        except ValueError:
                            continue
            return True
        except FileNotFoundError:
            print(f"File not found: {filename}")
            return False
    
    def process_data(self) -> Dict[str, float]:
        """Process loaded data and calculate averages."""
        results = {}
        
        for key, values in self.data.items():
            if values:
                avg = sum(values) / len(values)
                results[key] = round(avg, self.precision)
        
        self.results = results
        return results
    
    def save_results(self, output_path: str) -> bool:
        """Save processing results to JSON file."""
        try:
            with open(output_path, 'w') as f:
                json.dump(self.results, f, indent=2)
            return True
        except IOError as e:
            print(f"Error saving results: {e}")
            return False

def main():
    processor = DataProcessor()
    
    if processor.load_data("data.csv"):
        results = processor.process_data()
        print(f"Processed {len(results)} entries")
        
        if processor.save_results("results.json"):
            print("Results saved successfully")
    else:
        print("Failed to load data")

if __name__ == "__main__":
    main()
"#;

/// Sample TypeScript code for benchmarking.
const TYPESCRIPT_SAMPLE: &str = r#"
interface DataProcessor {
    maxEntries: number;
    precision: number;
}

interface ProcessorConfig {
    maxEntries?: number;
    precision?: number;
}

class DataProcessor implements DataProcessor {
    private data: Map<string, number[]> = new Map();
    private results: Map<string, number> = new Map();
    
    constructor(
        public maxEntries: number = 1000,
        public precision: number = 2
    ) {}
    
    static fromConfig(config: ProcessorConfig): DataProcessor {
        return new DataProcessor(
            config.maxEntries ?? 1000,
            config.precision ?? 2
        );
    }
    
    async loadData(filename: string): Promise<boolean> {
        try {
            const fs = await import('fs');
            const content = await fs.promises.readFile(filename, 'utf-8');
            const lines = content.split('\n');
            
            for (const line of lines) {
                const parts = line.trim().split(',');
                
                if (parts.length >= 2) {
                    const key = parts[0];
                    const value = parseInt(parts[1], 10);
                    
                    if (!isNaN(value)) {
                        if (!this.data.has(key)) {
                            this.data.set(key, []);
                        }
                        this.data.get(key)!.push(value);
                    }
                }
            }
            
            return true;
        } catch (error) {
            console.error('Error loading data:', error);
            return false;
        }
    }
    
    processData(): Map<string, number> {
        const results = new Map<string, number>();
        
        for (const [key, values] of this.data.entries()) {
            if (values.length > 0) {
                const sum = values.reduce((acc, val) => acc + val, 0);
                const avg = sum / values.length;
                results.set(key, Number(avg.toFixed(this.precision)));
            }
        }
        
        this.results = results;
        return results;
    }
    
    async saveResults(outputPath: string): Promise<boolean> {
        try {
            const fs = await import('fs');
            const resultsObject = Object.fromEntries(this.results);
            const json = JSON.stringify(resultsObject, null, 2);
            
            await fs.promises.writeFile(outputPath, json, 'utf-8');
            return true;
        } catch (error) {
            console.error('Error saving results:', error);
            return false;
        }
    }
    
    getStats(): { entryCount: number; resultCount: number } {
        return {
            entryCount: this.data.size,
            resultCount: this.results.size
        };
    }
}

async function main(): Promise<void> {
    const config: ProcessorConfig = {
        maxEntries: 1000,
        precision: 2
    };
    
    const processor = DataProcessor.fromConfig(config);
    
    if (await processor.loadData('data.csv')) {
        const results = processor.processData();
        console.log(`Processed ${results.size} entries`);
        
        if (await processor.saveResults('results.json')) {
            console.log('Results saved successfully');
        }
    } else {
        console.log('Failed to load data');
    }
}

main().catch(console.error);
"#;

/// Benchmark single file formatting.
fn bench_single_file_formatting(c: &mut Criterion) {
    let rt = tokio::runtime::Runtime::new().unwrap();
    
    let mut group = c.benchmark_group("single_file_formatting");
    group.measurement_time(Duration::from_secs(10));
    
    let samples = [
        ("rust", RUST_SAMPLE, LanguageId::Rust),
        ("python", PYTHON_SAMPLE, LanguageId::Python),
        ("typescript", TYPESCRIPT_SAMPLE, LanguageId::TypeScript),
    ];
    
    for (name, content, _language_id) in samples.iter() {
        let config = Config::default();
        let engine = EngineBuilder::new()
            .with_config(config)
            .build()
            .unwrap();
        
        // Create a temporary file
        let temp_file = format!("/tmp/benchmark_{}.{}", name, match name {
            &"rust" => "rs",
            &"python" => "py", 
            &"typescript" => "ts",
            _ => "txt",
        });
        
        std::fs::write(&temp_file, content).unwrap();
        
        group.bench_with_input(
            BenchmarkId::new("format", name),
            &temp_file,
            |b, temp_file| {
                b.to_async(&rt).iter(|| async {
                    let result = engine.format_file(black_box(temp_file)).await;
                    black_box(result).unwrap()
                });
            },
        );
        
        // Clean up
        std::fs::remove_file(&temp_file).ok();
    }
    
    group.finish();
}

/// Benchmark multiple files formatting.
fn bench_multiple_files_formatting(c: &mut Criterion) {
    let rt = tokio::runtime::Runtime::new().unwrap();
    
    let mut group = c.benchmark_group("multiple_files_formatting");
    group.measurement_time(Duration::from_secs(15));
    
    let config = Config::default();
    let engine = EngineBuilder::new()
        .with_config(config)
        .build()
        .unwrap();
    
    // Create multiple temporary files
    let file_counts = [1, 5, 10, 20];
    
    for &file_count in file_counts.iter() {
        let temp_files: Vec<String> = (0..file_count)
            .map(|i| {
                let temp_file = format!("/tmp/benchmark_multi_{}.rs", i);
                std::fs::write(&temp_file, RUST_SAMPLE).unwrap();
                temp_file
            })
            .collect();
        
        group.bench_with_input(
            BenchmarkId::new("format", file_count),
            &temp_files,
            |b, files| {
                b.to_async(&rt).iter(|| async {
                    let result = engine.format_files(black_box(files.clone())).await;
                    black_box(result).unwrap()
                });
            },
        );
        
        // Clean up
        for temp_file in temp_files {
            std::fs::remove_file(&temp_file).ok();
        }
    }
    
    group.finish();
}

/// Benchmark parsing performance.
fn bench_parsing(c: &mut Criterion) {
    let mut group = c.benchmark_group("parsing");
    group.measurement_time(Duration::from_secs(10));
    
    let samples = [
        ("rust", RUST_SAMPLE, LanguageId::Rust),
        ("python", PYTHON_SAMPLE, LanguageId::Python),
        ("typescript", TYPESCRIPT_SAMPLE, LanguageId::TypeScript),
    ];
    
    for (name, content, language_id) in samples.iter() {
        let parser_factory = standardize::parser::ParserFactory::new();
        
        group.bench_with_input(
            BenchmarkId::new("parse", name),
            content,
            |b, content| {
                b.iter(|| {
                    let mut parser = parser_factory.create_parser(*language_id).unwrap();
                    let result = parser.parse(black_box(content), None);
                    black_box(result).unwrap()
                });
            },
        );
    }
    
    group.finish();
}

/// Benchmark different content sizes.
fn bench_content_sizes(c: &mut Criterion) {
    let rt = tokio::runtime::Runtime::new().unwrap();
    
    let mut group = c.benchmark_group("content_sizes");
    group.measurement_time(Duration::from_secs(10));
    
    let config = Config::default();
    let engine = EngineBuilder::new()
        .with_config(config)
        .build()
        .unwrap();
    
    // Create content of different sizes
    let base_content = RUST_SAMPLE;
    let sizes = [1, 2, 5, 10]; // Multipliers
    
    for &size_multiplier in sizes.iter() {
        let content = base_content.repeat(size_multiplier);
        let temp_file = format!("/tmp/benchmark_size_{}.rs", size_multiplier);
        std::fs::write(&temp_file, &content).unwrap();
        
        group.bench_with_input(
            BenchmarkId::new("format", format!("{}x", size_multiplier)),
            &temp_file,
            |b, temp_file| {
                b.to_async(&rt).iter(|| async {
                    let result = engine.format_file(black_box(temp_file)).await;
                    black_box(result).unwrap()
                });
            },
        );
        
        std::fs::remove_file(&temp_file).ok();
    }
    
    group.finish();
}

/// Benchmark with and without caching.
fn bench_caching_performance(c: &mut Criterion) {
    let rt = tokio::runtime::Runtime::new().unwrap();
    
    let mut group = c.benchmark_group("caching");
    group.measurement_time(Duration::from_secs(10));
    
    // Create engines with different caching configurations
    let config_no_cache = Config::default();
    let engine_no_cache = EngineBuilder::new()
        .with_config(config_no_cache)
        .build()
        .unwrap();
    
    let config_with_cache = Config::default();
    let engine_with_cache = EngineBuilder::new()
        .with_config(config_with_cache)
        .build()
        .unwrap();
    
    let temp_file = "/tmp/benchmark_cache.rs";
    std::fs::write(temp_file, RUST_SAMPLE).unwrap();
    
    group.bench_function("no_cache", |b| {
        b.to_async(&rt).iter(|| async {
            let result = engine_no_cache.format_file(black_box(temp_file)).await;
            black_box(result).unwrap()
        });
    });
    
    group.bench_function("with_cache_cold", |b| {
        b.to_async(&rt).iter(|| async {
            let result = engine_with_cache.format_file(black_box(temp_file)).await;
            black_box(result).unwrap()
        });
    });
    
    // Pre-warm the cache
    rt.block_on(async {
        engine_with_cache.format_file(temp_file).await.unwrap();
    });
    
    group.bench_function("with_cache_warm", |b| {
        b.to_async(&rt).iter(|| async {
            let result = engine_with_cache.format_file(black_box(temp_file)).await;
            black_box(result).unwrap()
        });
    });
    
    std::fs::remove_file(temp_file).ok();
    group.finish();
}

/// Benchmark hashing performance across different algorithms.
fn bench_hashing_performance(c: &mut Criterion) {
    let mut group = c.benchmark_group("hashing");
    group.measurement_time(Duration::from_secs(5));
    
    let manager = HashingManager::new();
    let test_content = RUST_SAMPLE;
    let test_bytes = test_content.as_bytes();
    
    // Test different algorithms for content hashing
    let algorithms = [
        HashAlgorithm::AHash,
        HashAlgorithm::XxHash,
        HashAlgorithm::Blake3,
        HashAlgorithm::Default,
    ];
    
    for algorithm in algorithms.iter() {
        group.bench_with_input(
            BenchmarkId::new("content_hash", format!("{:?}", algorithm)),
            &(*algorithm, test_content),
            |b, (algo, content)| {
                b.iter(|| {
                    let hash = manager.hash_content(black_box(content), HashUseCase::CacheKey);
                    black_box(hash)
                });
            },
        );
    }
    
    // Test different use cases
    let use_cases = [
        HashUseCase::CacheKey,
        HashUseCase::ContentChange,
        HashUseCase::ConfigFingerprint,
        HashUseCase::FileIntegrity,
    ];
    
    for use_case in use_cases.iter() {
        group.bench_with_input(
            BenchmarkId::new("use_case", format!("{:?}", use_case)),
            &(*use_case, test_content),
            |b, (use_case, content)| {
                b.iter(|| {
                    let hash = manager.hash_content(black_box(content), *use_case);
                    black_box(hash)
                });
            },
        );
    }
    
    // Test configuration hashing
    let config = Config::default();
    group.bench_function("config_hash", |b| {
        b.iter(|| {
            let result = manager.hash_config(black_box(&config), HashUseCase::ConfigFingerprint);
            black_box(result).unwrap()
        });
    });
    
    group.finish();
}

/// Benchmark file hashing for different file sizes.
fn bench_file_hashing(c: &mut Criterion) {
    let rt = tokio::runtime::Runtime::new().unwrap();
    let mut group = c.benchmark_group("file_hashing");
    group.measurement_time(Duration::from_secs(10));
    
    let manager = HashingManager::new();
    
    // Create test files of different sizes
    let sizes = [1, 5, 20, 100]; // KB multipliers
    let base_content = RUST_SAMPLE;
    
    for &size_kb in sizes.iter() {
        let content = base_content.repeat(size_kb * 10); // Approximate KB
        let temp_file = format!("/tmp/hash_bench_{}k.rs", size_kb);
        std::fs::write(&temp_file, &content).unwrap();
        
        group.bench_with_input(
            BenchmarkId::new("file_hash", format!("{}KB", size_kb)),
            &temp_file,
            |b, temp_file| {
                b.to_async(&rt).iter(|| async {
                    let result = manager.hash_file(black_box(temp_file), HashUseCase::CacheKey).await;
                    black_box(result).unwrap()
                });
            },
        );
        
        std::fs::remove_file(&temp_file).ok();
    }
    
    group.finish();
}

criterion_group!(
    benches,
    bench_single_file_formatting,
    bench_multiple_files_formatting,
    bench_parsing,
    bench_content_sizes,
    bench_caching_performance,
    bench_hashing_performance,
    bench_file_hashing
);
criterion_main!(benches);
