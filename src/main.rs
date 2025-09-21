//! Standardize CLI application.

use clap::{Parser, Subcommand};
use standardize::{
    config::ConfigManager,
    core::{StandardizeEngine, EngineBuilder, FormatResult},
    error::StandardizeResult,
    plugin::PluginManager,
};
use std::path::PathBuf;
use tracing::{info, warn, error};

#[derive(Parser)]
#[command(
    name = "standardize",
    version = "0.1.0",
    about = "A high-performance, extensible code formatter for multiple programming languages",
    long_about = "Standardize is a modern code formatter that provides consistent, configurable, \
                  and intelligent formatting across Rust, Python, TypeScript, and JavaScript. \
                  Built with performance in mind using tree-sitter for parsing and Tokio for \
                  async processing."
)]
struct Cli {
    #[command(subcommand)]
    command: Commands,

    /// Configuration file path
    #[arg(short, long, global = true)]
    config: Option<PathBuf>,

    /// Enable verbose logging
    #[arg(short, long, global = true)]
    verbose: bool,

    /// Enable quiet mode (errors only)
    #[arg(short, long, global = true)]
    quiet: bool,
}

#[derive(Subcommand)]
enum Commands {
    /// Format source code files
    Format {
        /// Files or directories to format
        paths: Vec<String>,

        /// Check formatting without making changes
        #[arg(long)]
        check: bool,

        /// Write formatted output to stdout instead of files
        #[arg(long)]
        stdout: bool,

        /// Continue formatting even if errors occur
        #[arg(long)]
        continue_on_error: bool,
    },

    /// Check if files are properly formatted
    Check {
        /// Files or directories to check
        paths: Vec<String>,

        /// Exit with non-zero code if files need formatting
        #[arg(long)]
        fail_on_diff: bool,
    },

    /// Watch files for changes and format automatically
    Watch {
        /// Files or directories to watch
        paths: Vec<String>,

        /// Debounce delay in milliseconds
        #[arg(long, default_value = "500")]
        debounce: u64,
    },

    /// Initialize configuration in current directory
    Init {
        /// Configuration format (toml or json)
        #[arg(long, default_value = "toml")]
        format: String,

        /// Force overwrite existing configuration
        #[arg(long)]
        force: bool,
    },

    /// Plugin management commands
    Plugin {
        #[command(subcommand)]
        command: PluginCommands,
    },

    /// Install git pre-commit hook
    InstallHook {
        /// Git hook type
        #[arg(long, default_value = "pre-commit")]
        hook_type: String,

        /// Force overwrite existing hook
        #[arg(long)]
        force: bool,
    },

    /// Show version and build information
    Version {
        /// Show detailed version information
        #[arg(long)]
        detailed: bool,
    },
}

#[derive(Subcommand)]
enum PluginCommands {
    /// List installed plugins
    List,

    /// Install a plugin
    Install {
        /// Plugin path or name
        plugin: String,
    },

    /// Uninstall a plugin
    Uninstall {
        /// Plugin name
        plugin: String,
    },

    /// Show plugin information
    Info {
        /// Plugin name
        plugin: String,
    },
}

#[tokio::main]
async fn main() -> StandardizeResult<()> {
    let cli = Cli::parse();

    // Initialize logging
    init_logging(cli.verbose, cli.quiet)?;

    info!("Starting Standardize v{}", env!("CARGO_PKG_VERSION"));

    // Load configuration
    let config_manager = if let Some(config_path) = cli.config {
        ConfigManager::from_file(config_path)?
    } else {
        ConfigManager::discover()?
    };

    // Create engine
    let engine = EngineBuilder::new()
        .with_config(config_manager.config().clone())
        .build()?;

    // Execute command
    match cli.command {
        Commands::Format { paths, check, stdout, continue_on_error } => {
            handle_format_command(engine, paths, check, stdout, continue_on_error).await?;
        }
        
        Commands::Check { paths, fail_on_diff } => {
            handle_check_command(engine, paths, fail_on_diff).await?;
        }
        
        Commands::Watch { paths, debounce } => {
            handle_watch_command(engine, paths, debounce).await?;
        }
        
        Commands::Init { format, force } => {
            handle_init_command(format, force).await?;
        }
        
        Commands::Plugin { command } => {
            handle_plugin_command(command).await?;
        }
        
        Commands::InstallHook { hook_type, force } => {
            handle_install_hook_command(hook_type, force).await?;
        }
        
        Commands::Version { detailed } => {
            handle_version_command(detailed).await?;
        }
    }

    Ok(())
}

async fn handle_format_command(
    engine: StandardizeEngine,
    paths: Vec<String>,
    check: bool,
    stdout: bool,
    _continue_on_error: bool,
) -> StandardizeResult<()> {
    info!("Formatting {} paths", paths.len());

    // Expand paths to individual files
    let files = expand_paths(paths)?;
    
    if check {
        // Check mode - don't write changes
        let results = engine.check_files(files).await?;
        print_format_results(&results, true);
        
        let needs_formatting = results.iter().any(|r| r.changed);
        if needs_formatting {
            std::process::exit(1);
        }
    } else {
        // Format mode
        let results = engine.format_files(files).await?;
        
        if stdout {
            // Write to stdout instead of files
            for result in &results {
                if let Some(content) = &result.formatted_content {
                    println!("{}", content);
                } else if result.changed {
                    // Read the original file and print it
                    if let Ok(content) = tokio::fs::read_to_string(result.file_path.as_ref()).await {
                        println!("{}", content);
                    }
                }
            }
        } else {
            // Write back to files
            engine.write_files(results.clone()).await?;
            print_format_results(&results, false);
        }
    }

    Ok(())
}

async fn handle_check_command(
    engine: StandardizeEngine,
    paths: Vec<String>,
    fail_on_diff: bool,
) -> StandardizeResult<()> {
    info!("Checking {} paths", paths.len());

    let files = expand_paths(paths)?;
    let results = engine.check_files(files).await?;
    
    print_format_results(&results, true);
    
    let needs_formatting = results.iter().any(|r| r.changed);
    if needs_formatting && fail_on_diff {
        std::process::exit(1);
    }

    Ok(())
}

async fn handle_watch_command(
    engine: StandardizeEngine,
    paths: Vec<String>,
    debounce: u64,
) -> StandardizeResult<()> {
    use notify::{Watcher, RecursiveMode, Event, EventKind};
    use std::sync::mpsc;
    use std::time::Duration;

    info!("Watching {} paths for changes", paths.len());

    let (tx, rx) = mpsc::channel();
    let mut watcher = notify::recommended_watcher(tx)?;

    // Watch all specified paths
    for path in &paths {
        watcher.watch(std::path::Path::new(path), RecursiveMode::Recursive)?;
    }

    loop {
        match rx.recv_timeout(Duration::from_millis(debounce)) {
            Ok(Ok(Event { kind: EventKind::Modify(_), paths, .. })) |
            Ok(Ok(Event { kind: EventKind::Create(_), paths, .. })) => {
                let file_paths: Vec<String> = paths
                    .into_iter()
                    .filter_map(|p| p.to_str().map(String::from))
                    .filter(|p| is_supported_file(p))
                    .collect();

                if !file_paths.is_empty() {
                    info!("Detected changes in {} files, formatting...", file_paths.len());
                    
                    match engine.format_files(file_paths.clone()).await {
                        Ok(results) => {
                            engine.write_files(results.clone()).await?;
                            info!("Formatted {} files", results.len());
                        }
                        Err(e) => {
                            error!("Failed to format files: {}", e);
                        }
                    }
                }
            }
            Ok(Ok(_)) => {
                // Ignore other event types (access, delete, etc.)
            }
            Ok(Err(e)) => warn!("Watch error: {:?}", e),
            Err(mpsc::RecvTimeoutError::Timeout) => {
                // Normal timeout, continue watching
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                error!("Watch channel disconnected");
                break;
            }
        }
    }

    Ok(())
}

async fn handle_init_command(format: String, force: bool) -> StandardizeResult<()> {
    use standardize::config::Config;
    
    let config_path = match format.as_str() {
        "toml" => ".standardize.toml",
        "json" => ".standardize.json",
        _ => return Err(standardize::error::StandardizeError::config("Invalid format. Use 'toml' or 'json'")),
    };

    if std::path::Path::new(config_path).exists() && !force {
        return Err(standardize::error::StandardizeError::config(
            format!("Configuration file {} already exists. Use --force to overwrite.", config_path)
        ));
    }

    let config = Config::default();
    let content = match format.as_str() {
        "toml" => toml::to_string_pretty(&config)
            .map_err(|e| standardize::error::StandardizeError::config(format!("Failed to serialize TOML: {}", e)))?,
        "json" => serde_json::to_string_pretty(&config)
            .map_err(|e| standardize::error::StandardizeError::config(format!("Failed to serialize JSON: {}", e)))?,
        _ => unreachable!(),
    };

    tokio::fs::write(config_path, content).await?;
    println!("Initialized configuration file: {}", config_path);

    Ok(())
}

async fn handle_plugin_command(command: PluginCommands) -> StandardizeResult<()> {
    let plugin_manager = PluginManager::new();

    match command {
        PluginCommands::List => {
            // Load built-in plugins for demonstration
            let plugins = plugin_manager.list_plugins();
            
            if plugins.is_empty() {
                println!("No plugins installed");
            } else {
                println!("Installed plugins:");
                for plugin in plugins {
                    println!("  {} v{} - {}", plugin.name, plugin.version, plugin.description);
                    println!("    Languages: {}", plugin.supported_languages.join(", "));
                    println!("    Capabilities: {:?}", plugin.capabilities);
                    println!();
                }
            }
        }
        
        PluginCommands::Install { plugin } => {
            println!("Plugin installation not yet implemented: {}", plugin);
        }
        
        PluginCommands::Uninstall { plugin } => {
            println!("Plugin uninstallation not yet implemented: {}", plugin);
        }
        
        PluginCommands::Info { plugin } => {
            if let Some(metadata) = plugin_manager.get_plugin_metadata(&plugin) {
                println!("Plugin: {}", metadata.name);
                println!("Version: {}", metadata.version);
                println!("Description: {}", metadata.description);
                println!("Author: {}", metadata.author);
                println!("Languages: {}", metadata.supported_languages.join(", "));
                println!("Capabilities: {:?}", metadata.capabilities);
            } else {
                println!("Plugin '{}' not found", plugin);
            }
        }
    }

    Ok(())
}

async fn handle_install_hook_command(hook_type: String, force: bool) -> StandardizeResult<()> {
    use standardize::utils::git_hooks::install_git_hook;
    
    install_git_hook(&hook_type, force).await?;
    println!("Installed {} git hook", hook_type);

    Ok(())
}

async fn handle_version_command(detailed: bool) -> StandardizeResult<()> {
    println!("standardize {}", env!("CARGO_PKG_VERSION"));
    
    if detailed {
        println!("Built from: {}", env!("CARGO_PKG_REPOSITORY"));
        println!("Build date: {}", option_env!("VERGEN_BUILD_DATE").unwrap_or("unknown"));
        println!("Git commit: {}", option_env!("VERGEN_GIT_SHA").unwrap_or("unknown"));
        println!("Rust version: {}", option_env!("VERGEN_RUSTC_SEMVER").unwrap_or("unknown"));
        
        // Show supported languages
        let engine = EngineBuilder::new().build()?;
        let languages = engine.supported_languages();
        println!("Supported languages: {:?}", languages);
    }

    Ok(())
}

fn init_logging(verbose: bool, quiet: bool) -> StandardizeResult<()> {
    use tracing_subscriber::{EnvFilter, fmt};

    let filter = if quiet {
        EnvFilter::new("error")
    } else if verbose {
        EnvFilter::new("debug")
    } else {
        EnvFilter::new("info")
    };

    fmt()
        .with_env_filter(filter)
        .with_target(false)
        .init();

    Ok(())
}

fn expand_paths(paths: Vec<String>) -> StandardizeResult<Vec<String>> {
    use walkdir::WalkDir;
    
    let mut files = Vec::new();
    
    for path in paths {
        let path = std::path::Path::new(&path);
        
        if path.is_file() {
            if is_supported_file(&path.to_string_lossy()) {
                files.push(path.to_string_lossy().to_string());
            }
        } else if path.is_dir() {
            for entry in WalkDir::new(path)
                .follow_links(true)
                .into_iter()
                .filter_map(|e| e.ok())
            {
                let entry_path = entry.path();
                if entry_path.is_file() && is_supported_file(&entry_path.to_string_lossy()) {
                    files.push(entry_path.to_string_lossy().to_string());
                }
            }
        }
    }
    
    Ok(files)
}

fn is_supported_file(path: &str) -> bool {
    use standardize::parser::LanguageId;
    
    LanguageId::from_path(path).is_some()
}

fn print_format_results(results: &[FormatResult], check_mode: bool) {
    let mut changed_count = 0;
    let mut total_time = 0;

    for result in results {
        if result.changed {
            changed_count += 1;
            if check_mode {
                println!("would format {}", result.file_path);
            } else {
                println!("formatted {}", result.file_path);
            }
        }
        
        // Print warnings if any
        for warning in &result.warnings {
            warn!("{}: {}", result.file_path, warning);
        }
        
        total_time += result.processing_time;
    }

    if check_mode {
        if changed_count > 0 {
            println!("{} files would be formatted", changed_count);
        } else {
            println!("All files are properly formatted");
        }
    } else {
        println!("Formatted {} of {} files in {}ms", changed_count, results.len(), total_time);
    }
}
