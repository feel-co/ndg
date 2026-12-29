//! Trait-based syntax highlighting with Giallo and legacy Syntastica backends.
//!
//! The `giallo` feature is enabled by default. To use the deprecated
//! `syntastica` backend instead, disable default features before enabling
//! `syntastica`. Without either feature, Markdown renders without syntax
//! highlighting.

use std::path::Path;

pub mod error;
pub mod types;

// Re-export commonly used types
pub use error::{SyntaxError, SyntaxResult};
pub use types::{SyntaxConfig, SyntaxHighlighter, SyntaxManager};

#[cfg(all(feature = "giallo", feature = "syntastica"))]
compile_error!(
  "The 'giallo' and 'syntastica' features are mutually exclusive."
);

#[cfg(feature = "giallo")] mod giallo;
#[cfg(feature = "syntastica")] mod syntastica;
#[cfg(feature = "syntastica")] pub use syntastica::*;

/// Giallo theme that emits CSS `light-dark()` token colors following
/// `color-scheme`.
///
/// Syntastica does not provide this theme.
pub const ADAPTIVE_THEME: &str = "adaptive";

/// Check that the compiled backend accepts a Tree-sitter query directory.
///
/// This checks feature support only. It does not access the file system or
/// validate the queries.
///
/// # Errors
///
/// Returns an error unless the Syntastica backend is compiled in.
pub const fn validate_syntax_queries_path(_path: &Path) -> SyntaxResult<()> {
  if cfg!(feature = "syntastica") {
    Ok(())
  } else {
    Err(SyntaxError::UnsupportedQueries)
  }
}

/// Create a syntax manager using the enabled backend.
///
/// Pass `None` to use the backend's built-in grammars and queries. A query
/// directory is only supported by Syntastica; see
/// [`crate::MarkdownOptions::syntax_queries_path`] for its layout.
///
/// # Errors
///
/// Returns an error if the backend is unavailable, initialization fails, or
/// Tree-sitter queries are supplied without the Syntastica backend.
///
/// # Examples
///
/// ```
/// use ndg_commonmark::create_default_manager;
///
/// # fn main() -> Result<(), ndg_commonmark::SyntaxError> {
/// # if cfg!(any(feature = "giallo", feature = "syntastica")) {
/// let manager = create_default_manager(None)?;
/// let html = manager.highlight_code("let x = 1; in x", "nix", None)?;
/// # assert!(!html.is_empty());
/// # }
/// # Ok(())
/// # }
/// ```
pub fn create_default_manager(
  syntax_queries_dir: Option<&Path>,
) -> SyntaxResult<SyntaxManager> {
  if let Some(path) = syntax_queries_dir {
    validate_syntax_queries_path(path)?;
  }
  #[cfg(feature = "giallo")]
  {
    giallo::create_giallo_manager()
  }
  #[cfg(all(not(feature = "giallo"), feature = "syntastica"))]
  {
    create_syntastica_manager(syntax_queries_dir)
  }
  #[cfg(not(any(feature = "giallo", feature = "syntastica")))]
  {
    Err(SyntaxError::NoBackendAvailable)
  }
}

#[cfg(test)]
mod tests {
  use super::{types::*, *};

  #[test]
  fn test_syntax_config_default() {
    let config = SyntaxConfig::default();
    assert!(config.fallback_to_plain);
    assert!(config.language_aliases.contains_key("js"));
    assert_eq!(config.language_aliases["js"], "javascript");
  }

  #[test]
  fn test_language_resolution() {
    let manager =
      SyntaxManager::new(Box::new(NoopHighlighter), SyntaxConfig::default());

    assert_eq!(manager.resolve_language("js"), "javascript");
    assert_eq!(manager.resolve_language("py"), "python");
    assert_eq!(manager.resolve_language("ts"), "typescript");
    assert_eq!(manager.resolve_language("rust"), "rust");
    assert_eq!(manager.resolve_language("nix"), "nix");
  }

  #[test]
  fn test_modular_access_to_syntax_types() {
    // Test that we can access types from submodules
    use super::{
      error::{SyntaxError, SyntaxResult},
      types::SyntaxConfig,
    };

    // Test error type creation
    let error = SyntaxError::UnsupportedLanguage("test".to_string());
    assert!(matches!(error, SyntaxError::UnsupportedLanguage(_)));

    // Test result type
    let result: SyntaxResult<String> = Err(SyntaxError::NoBackendAvailable);
    assert!(result.is_err());

    // Test config creation
    let config = SyntaxConfig::default();
    assert!(config.fallback_to_plain);
    assert!(config.language_aliases.contains_key("js"));

    // Test that re-exports work at the module level
    let _config2: SyntaxConfig = SyntaxConfig::default();
    let _error2: SyntaxError = SyntaxError::BackendError("test".to_string());
  }

  struct NoopHighlighter;

  impl SyntaxHighlighter for NoopHighlighter {
    fn name(&self) -> &'static str {
      "noop"
    }

    fn supported_languages(&self) -> Vec<String> {
      Vec::new()
    }

    fn available_themes(&self) -> Vec<String> {
      Vec::new()
    }

    fn highlight(
      &self,
      _code: &str,
      _language: &str,
      _theme: Option<&str>,
    ) -> SyntaxResult<String> {
      Ok(String::new())
    }

    fn language_from_extension(&self, _extension: &str) -> Option<String> {
      None
    }
  }
}
