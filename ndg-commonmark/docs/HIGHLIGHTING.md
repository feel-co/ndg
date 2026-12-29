# Syntax Highlighting in ndg-commonmark

This guide shows how to highlight code in rendered Markdown or directly in a
Rust program. Giallo is the default backend. Syntastica is available for users
who need Tree-sitter query overrides.

## Quick Start

### Basic Usage with MarkdownProcessor

````rust
use ndg_commonmark::{MarkdownOptions, MarkdownProcessor};

let mut options = MarkdownOptions::default();
options.highlight_code = true;
options.highlight_theme = Some("dark-plus".to_string());

let processor = MarkdownProcessor::new(options);

let markdown = r#"
# Example

```rust
fn main() {
    println!("Hello, world!");
}
```

"#;

let result = processor.render(markdown);
println!("{}", result.html);
````

### Direct Syntax Manager Usage

```rust
use ndg_commonmark::syntax::create_default_manager;

let manager = create_default_manager(None)?;

let highlighted = manager.highlight_code(
    "fn main() { println!(\"Hello\"); }",
    "rust",
    None, // Use the selected backend's default theme.
)?;

println!("{}", highlighted);
```

## Configuration

### Feature Flags

- `giallo`: Giallo syntax highlighting, enabled by default.
- `syntastica`: Tree-sitter syntax highlighting, deprecated and scheduled for
  removal in a future release. Disable default features before enabling it:
  `giallo` and `syntastica` are mutually exclusive.
- `ndg-flavored`: NDG Markdown extensions, independent of either backend.

Without either backend feature, Markdown renders without syntax highlighting and
`create_default_manager(None)` returns `SyntaxError::NoBackendAvailable`.

To use Syntastica with the NDG Markdown extensions:

```bash
cargo add ndg-commonmark --no-default-features --features ndg-flavored,syntastica
```

### MarkdownOptions

Configure syntax highlighting through `MarkdownOptions`:

```rust
let mut options = MarkdownOptions::default();

// Enable/disable syntax highlighting
options.highlight_code = true;

// Specify a Giallo theme (leave unset to use the backend's default)
options.highlight_theme = Some("light-plus".to_string());
```

### SyntaxConfig

For advanced configuration, use `SyntaxConfig`:

```rust
use ndg_commonmark::syntax::create_default_manager;

let mut manager = create_default_manager(None)?;
let mut config = manager.config().clone();

// Set the default theme for Giallo
config.default_theme = Some("light-plus".to_string());

// Add custom language aliases
config.language_aliases.insert("my-ts".to_string(), "typescript".to_string());

// Return an error for unsupported languages instead of using plain text
config.fallback_to_plain = false;

manager.set_config(config);
```

### Tree-sitter Query Overrides

Query overrides are available only with the deprecated `syntastica` feature.
Leave the query path unset when using Giallo: it uses TextMate grammars and
rejects Tree-sitter query overrides.

Pass the query directory to `create_default_manager` when highlighting directly:

```rust
use std::path::Path;
use ndg_commonmark::syntax::create_default_manager;

let manager = create_default_manager(Some(Path::new("queries")))?;
```

With `MarkdownProcessor`, set `MarkdownOptions::syntax_queries_path` to the
query directory instead. Organize the files by language:

```text
queries/
  markdown/
    highlights.scm
    injections.scm
    locals.scm
```

Overrides are preprocessed with Neovim-like compatibility enabled. Each file
replaces the built-in query of the same type unless its first line is
`;; extends` (or `;;extends`), which appends the file to the built-in query.
Missing files fall back to the built-in queries.

## Supported Languages

Both backends include Nix support. Call
`manager.highlighter().supported_languages()` to list languages for the active
backend. Giallo uses [bundled TextMate grammars and themes].

[bundled TextMate grammars and themes]: https://github.com/getzola/giallo/blob/v0.6.0/README.md#built-in

### Language Aliases

Common aliases are automatically resolved:

| Alias   | Resolves To  |
| ------- | ------------ |
| `js`    | `javascript` |
| `ts`    | `typescript` |
| `py`    | `python`     |
| `rb`    | `ruby`       |
| `sh`    | `bash`       |
| `shell` | `bash`       |
| `yml`   | `yaml`       |
| `nixos` | `nix`        |
| `md`    | `markdown`   |

### File Extension Detection

Languages can be automatically detected from file extensions:

```rust
let manager = create_default_manager(None)?;

if let Some(lang) = manager.highlighter().language_from_filename("main.rs") {
    println!("Detected language: {lang}");
}
```

## Themes

Theme names depend on the active backend. Examples:

### Giallo Backend

- `dark-plus` (default)
- `light-plus`
- `github-dark`
- `adaptive` - light and dark token colors via CSS `light-dark()`

The `adaptive` theme emits CSS `light-dark()` values so code follows the page's
`color-scheme`. NDG uses it for HTML output
(`ndg_commonmark::syntax::ADAPTIVE_THEME`).

Giallo emits inline styles on token spans. `MarkdownProcessor` places them
inside NDG's existing `<pre class="highlight"><code class="language-NAME">`
wrapper. No separate syntax highlighting stylesheet is required.

### Syntastica Backend (Deprecated)

- `one-dark` (default)
- `one-light`
- `gruvbox-dark`
- `gruvbox-light`

### Using Themes

These theme names apply to Giallo:

```rust
// With MarkdownProcessor
let mut options = MarkdownOptions::default();
options.highlight_theme = Some("light-plus".to_string());

// With SyntaxManager
let highlighted = manager.highlight_code(code, "rust", Some("dark-plus"))?;
```

Use `manager.highlighter().available_themes()` to list discoverable themes or
`manager.highlighter().has_theme(name)` to check a specific name.

## Error Handling

Giallo falls back to its default theme for unknown theme names. Syntastica can
return `ThemeNotFound` instead. To handle backend errors:

```rust
use ndg_commonmark::syntax::SyntaxError;

match manager.highlight_code(code, "unknown-lang", None) {
    Ok(html) => println!("Success: {}", html),
    Err(SyntaxError::UnsupportedLanguage(lang)) => {
        eprintln!("Language '{lang}' not supported");
    }
    Err(SyntaxError::ThemeNotFound(theme)) => {
        eprintln!("Theme '{theme}' not found");
    }
    Err(SyntaxError::HighlightingFailed(msg)) => {
        eprintln!("Highlighting failed: {msg}");
    }
    Err(e) => eprintln!("Other error: {e}"),
}
```

## Performance Considerations

Reuse the same `MarkdownProcessor` or `SyntaxManager` for multiple documents or
code blocks instead of constructing one for each render.

## Advanced Usage

### Custom Highlighter Implementation

Implement the `SyntaxHighlighter` trait for custom backends:

```rust
use ndg_commonmark::syntax::{SyntaxHighlighter, SyntaxResult};

struct CustomHighlighter;

impl SyntaxHighlighter for CustomHighlighter {
    fn name(&self) -> &'static str {
        "Custom"
    }

    fn supported_languages(&self) -> Vec<String> {
        vec!["custom".to_string()]
    }

    fn available_themes(&self) -> Vec<String> {
        vec!["default".to_string()]
    }

    fn highlight(&self, code: &str, _language: &str, _theme: Option<&str>) -> SyntaxResult<String> {
        // Return an HTML fragment; the Markdown processor wraps it.
        Ok(html_escape::encode_text(code).into_owned())
    }

    fn language_from_extension(&self, extension: &str) -> Option<String> {
        match extension {
            "custom" => Some("custom".to_string()),
            _ => None,
        }
    }
}
```
