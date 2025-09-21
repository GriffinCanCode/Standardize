# Standardize Usage Examples

## Basic Usage

### Format a single file
```bash
standardize format src/main.rs
```

### Format multiple files
```bash
standardize format src/main.rs src/lib.rs
```

### Format entire directory
```bash
standardize format src/
```

### Format current directory
```bash
standardize format .
```

## Check Mode

Check if files are properly formatted without making changes:

```bash
# Check a single file
standardize check src/main.rs

# Check multiple files
standardize check src/

# Fail with exit code 1 if formatting is needed
standardize check src/ --fail-on-diff
```

## Watch Mode

Automatically format files when they change:

```bash
# Watch current directory
standardize watch .

# Watch specific directory with custom debounce
standardize watch src/ --debounce 1000
```

## Configuration

### Initialize configuration
```bash
# Create .standardize.toml
standardize init

# Create .standardize.json
standardize init --format json

# Force overwrite existing config
standardize init --force
```

### Use custom configuration file
```bash
standardize format src/ --config ./my-config.toml
```

## Git Integration

### Install pre-commit hook
```bash
standardize install-hook

# Install different hook type
standardize install-hook --hook-type pre-push

# Force overwrite existing hook
standardize install-hook --force
```

## Plugin Management

### List installed plugins
```bash
standardize plugin list
```

### Install a plugin
```bash
standardize plugin install my-plugin.so
```

### Get plugin information
```bash
standardize plugin info rust_formatter
```

## Advanced Options

### Output to stdout instead of files
```bash
standardize format src/main.rs --stdout
```

### Continue on errors
```bash
standardize format src/ --continue-on-error
```

### Verbose logging
```bash
standardize format src/ --verbose
```

### Quiet mode (errors only)
```bash
standardize format src/ --quiet
```

## Configuration Examples

### Minimal configuration
```toml
[general]
max_line_length = 80
indent_style = "tabs"

[rust]
enabled = true
edition = "2021"
```

### Comprehensive configuration
```toml
[general]
max_line_length = 120
indent_style = "spaces"
indent_size = 2
format_on_save = true
incremental = true
respect_gitignore = true
parallel_workers = 8

[rust]
enabled = true
edition = "2021"
format_strings = true
normalize_doc_attributes = true
merge_derives = true

[python]
enabled = true
line_length = 88
quote_style = "double"
normalize_quotes = true
skip_string_normalization = false

[typescript]
enabled = true
semicolons = false
trailing_commas = "all"
quote_props = "as-needed"
bracket_spacing = true

[javascript]
enabled = true
semicolons = false
trailing_commas = "all"
quote_props = "as-needed"
bracket_spacing = true
```

## Integration Examples

### VS Code settings.json
```json
{
  "editor.formatOnSave": true,
  "editor.defaultFormatter": "standardize",
  "[rust]": {
    "editor.defaultFormatter": "standardize"
  },
  "[python]": {
    "editor.defaultFormatter": "standardize"
  },
  "[typescript]": {
    "editor.defaultFormatter": "standardize"
  }
}
```

### GitHub Actions
```yaml
name: Format Check
on: [push, pull_request]

jobs:
  format-check:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@v3
      - name: Install Standardize
        run: cargo install standardize
      - name: Check formatting
        run: standardize check . --fail-on-diff
```

### Pre-commit configuration (.pre-commit-config.yaml)
```yaml
repos:
  - repo: local
    hooks:
      - id: standardize
        name: Standardize Format Check
        entry: standardize check --fail-on-diff
        language: system
        types: [text]
        files: \.(rs|py|ts|tsx|js|jsx)$
```

## Performance Tips

1. **Use incremental formatting**: Enable `incremental = true` for better performance on large codebases
2. **Configure parallel workers**: Set `parallel_workers` based on your system's CPU cores
3. **Use watch mode**: For active development, use watch mode to automatically format on save
4. **Respect .gitignore**: Keep `respect_gitignore = true` to avoid formatting generated files
5. **Cache warm-up**: The first run may be slower due to cache initialization

## Troubleshooting

### Common Issues

1. **"Language not supported"**: Check that the file extension is supported (.rs, .py, .ts, .tsx, .js, .jsx)
2. **"Permission denied"**: Make sure you have write permissions to the files
3. **"Configuration error"**: Check your .standardize.toml syntax
4. **"Plugin not found"**: Verify plugin installation and compatibility

### Debug Mode

Enable verbose logging for troubleshooting:
```bash
standardize format src/ --verbose
```

### Version Information

Check version and build information:
```bash
standardize version --detailed
```
