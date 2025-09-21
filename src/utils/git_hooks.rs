//! Git hooks integration for automatic formatting.

use crate::error::{StandardizeError, StandardizeResult};
use std::path::{Path, PathBuf};
use tokio::fs;

/// Install a git hook for automatic formatting.
pub async fn install_git_hook(hook_type: &str, force: bool) -> StandardizeResult<()> {
    let git_dir = find_git_directory().await?;
    let hooks_dir = git_dir.join("hooks");
    let hook_path = hooks_dir.join(hook_type);

    // Create hooks directory if it doesn't exist
    if !hooks_dir.exists() {
        fs::create_dir_all(&hooks_dir).await?;
    }

    // Check if hook already exists
    if hook_path.exists() && !force {
        return Err(StandardizeError::config(format!(
            "Git hook {} already exists. Use --force to overwrite.",
            hook_type
        )));
    }

    // Generate hook script
    let hook_script = generate_hook_script(hook_type)?;
    
    // Write hook script
    fs::write(&hook_path, hook_script).await?;
    
    // Make hook executable on Unix systems
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mut perms = fs::metadata(&hook_path).await?.permissions();
        perms.set_mode(0o755); // rwxr-xr-x
        fs::set_permissions(&hook_path, perms).await?;
    }

    Ok(())
}

/// Uninstall a git hook.
pub async fn uninstall_git_hook(hook_type: &str) -> StandardizeResult<()> {
    let git_dir = find_git_directory().await?;
    let hook_path = git_dir.join("hooks").join(hook_type);

    if hook_path.exists() {
        fs::remove_file(&hook_path).await?;
    }

    Ok(())
}

/// Check if a git hook is installed.
pub async fn is_git_hook_installed(hook_type: &str) -> StandardizeResult<bool> {
    let git_dir = find_git_directory().await?;
    let hook_path = git_dir.join("hooks").join(hook_type);
    Ok(hook_path.exists())
}

/// Find the git directory (.git) starting from current directory.
async fn find_git_directory() -> StandardizeResult<PathBuf> {
    let mut current_dir = std::env::current_dir()?;
    
    loop {
        let git_dir = current_dir.join(".git");
        
        if git_dir.exists() {
            if git_dir.is_dir() {
                return Ok(git_dir);
            } else {
                // .git might be a file in case of git worktrees
                let git_file_content = fs::read_to_string(&git_dir).await?;
                if let Some(git_dir_line) = git_file_content.lines().find(|line| line.starts_with("gitdir: ")) {
                    let git_dir_path = git_dir_line.strip_prefix("gitdir: ").unwrap().trim();
                    let absolute_git_dir = if Path::new(git_dir_path).is_absolute() {
                        PathBuf::from(git_dir_path)
                    } else {
                        current_dir.join(git_dir_path)
                    };
                    return Ok(absolute_git_dir);
                }
            }
        }
        
        if let Some(parent) = current_dir.parent() {
            current_dir = parent.to_path_buf();
        } else {
            break;
        }
    }
    
    Err(StandardizeError::config("Not in a git repository"))
}

/// Generate git hook script content.
fn generate_hook_script(hook_type: &str) -> StandardizeResult<String> {
    match hook_type {
        "pre-commit" => Ok(generate_pre_commit_hook()),
        "pre-push" => Ok(generate_pre_push_hook()),
        "post-merge" => Ok(generate_post_merge_hook()),
        _ => Err(StandardizeError::config(format!(
            "Unsupported git hook type: {}",
            hook_type
        ))),
    }
}

/// Generate pre-commit hook script.
fn generate_pre_commit_hook() -> String {
    r#"#!/bin/sh
# Standardize pre-commit hook
# This hook runs standardize on staged files before commit

# Get list of staged files
staged_files=$(git diff --cached --name-only --diff-filter=ACM)

if [ -z "$staged_files" ]; then
    exit 0
fi

# Filter for supported file types
supported_files=""
for file in $staged_files; do
    case "$file" in
        *.rs|*.py|*.ts|*.tsx|*.js|*.jsx|*.mjs)
            if [ -f "$file" ]; then
                supported_files="$supported_files $file"
            fi
            ;;
    esac
done

if [ -z "$supported_files" ]; then
    exit 0
fi

# Check if standardize is available
if ! command -v standardize >/dev/null 2>&1; then
    echo "Error: standardize is not installed or not in PATH"
    echo "Please install standardize: cargo install standardize"
    exit 1
fi

echo "Running standardize on staged files..."

# Check formatting
if ! standardize check $supported_files --fail-on-diff; then
    echo ""
    echo "Some files are not properly formatted."
    echo "Run 'standardize format $supported_files' to fix formatting,"
    echo "then stage the changes and commit again."
    exit 1
fi

echo "All staged files are properly formatted."
exit 0
"#.to_string()
}

/// Generate pre-push hook script.
fn generate_pre_push_hook() -> String {
    r#"#!/bin/sh
# Standardize pre-push hook
# This hook runs standardize on all tracked files before push

echo "Running standardize check before push..."

# Find all supported files in the repository
supported_files=$(find . -name "*.rs" -o -name "*.py" -o -name "*.ts" -o -name "*.tsx" -o -name "*.js" -o -name "*.jsx" -o -name "*.mjs" | grep -v node_modules | grep -v target | grep -v __pycache__)

if [ -z "$supported_files" ]; then
    exit 0
fi

# Check if standardize is available
if ! command -v standardize >/dev/null 2>&1; then
    echo "Warning: standardize is not installed or not in PATH"
    echo "Skipping format check..."
    exit 0
fi

# Check formatting
if ! standardize check $supported_files; then
    echo ""
    echo "Some files are not properly formatted."
    echo "Run 'standardize format .' to fix formatting before pushing."
    echo "Use --no-verify to skip this check."
    exit 1
fi

echo "All files are properly formatted."
exit 0
"#.to_string()
}

/// Generate post-merge hook script.
fn generate_post_merge_hook() -> String {
    r#"#!/bin/sh
# Standardize post-merge hook
# This hook can optionally format files after merge

# Uncomment the following lines to automatically format files after merge
# echo "Auto-formatting files after merge..."
# standardize format .

exit 0
"#.to_string()
}

/// Get the current git branch name.
pub async fn get_current_branch() -> StandardizeResult<String> {
    use tokio::process::Command;
    
    let output = Command::new("git")
        .args(["branch", "--show-current"])
        .output()
        .await?;
    
    if output.status.success() {
        let branch = String::from_utf8(output.stdout)
            .map_err(|e| StandardizeError::internal(format!("Invalid UTF-8 in git output: {}", e)))?
            .trim()
            .to_string();
        Ok(branch)
    } else {
        Err(StandardizeError::internal("Failed to get current git branch"))
    }
}

/// Get the list of staged files.
pub async fn get_staged_files() -> StandardizeResult<Vec<String>> {
    use tokio::process::Command;
    
    let output = Command::new("git")
        .args(["diff", "--cached", "--name-only", "--diff-filter=ACM"])
        .output()
        .await?;
    
    if output.status.success() {
        let files = String::from_utf8(output.stdout)
            .map_err(|e| StandardizeError::internal(format!("Invalid UTF-8 in git output: {}", e)))?
            .lines()
            .filter(|line| !line.is_empty())
            .map(|line| line.to_string())
            .collect();
        Ok(files)
    } else {
        Err(StandardizeError::internal("Failed to get staged files"))
    }
}

/// Stage files in git.
pub async fn stage_files(files: Vec<String>) -> StandardizeResult<()> {
    use tokio::process::Command;
    
    if files.is_empty() {
        return Ok(());
    }
    
    let output = Command::new("git")
        .arg("add")
        .args(files)
        .output()
        .await?;
    
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(StandardizeError::internal(format!("Failed to stage files: {}", stderr)));
    }
    
    Ok(())
}