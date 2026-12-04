//! Adapt Giallo's bundled `TextMate` grammars and themes to HTML fragments.
//!
//! `dark-plus` is used when no theme is requested or the name is unknown.
//! Plain text is escaped without adding style spans.

use std::{fmt::Write, iter::once, sync::LazyLock};

use giallo::{FontStyle, HighlightOptions, Registry, Style, ThemeVariant};
use html_escape::encode_text;

use super::{SyntaxError, SyntaxHighlighter, SyntaxManager, SyntaxResult};

const DEFAULT_THEME: &str = "dark-plus";
const THEMES: &[&str] = &[
  DEFAULT_THEME,
  "light-plus",
  "github-dark",
  "github-light",
  "one-dark-pro",
  "nord",
  "dracula",
  "vitesse-black",
];
static REGISTRY: LazyLock<Result<Registry, giallo::Error>> =
  LazyLock::new(Registry::builtin);

struct GialloHighlighter(&'static Registry);

impl SyntaxHighlighter for GialloHighlighter {
  fn name(&self) -> &'static str {
    "Giallo"
  }

  fn supported_languages(&self) -> Vec<String> {
    let mut languages: Vec<_> = self
      .0
      .get_grammar_names()
      .into_iter()
      .flat_map(|grammar| {
        once(grammar.name).chain(grammar.aliases.iter().map(String::as_str))
      })
      .chain(once("text"))
      .map(str::to_ascii_lowercase)
      .collect();
    languages.sort_unstable();
    languages.dedup();
    languages
  }

  fn available_themes(&self) -> Vec<String> {
    // Giallo exposes theme lookup but not enumeration.
    THEMES
      .iter()
      .copied()
      .filter(|name| self.0.contains_theme(name))
      .map(String::from)
      .collect()
  }

  fn has_theme(&self, theme: &str) -> bool {
    self.0.contains_theme(theme)
  }

  fn supports_language(&self, language: &str) -> bool {
    is_plain(language) || self.0.contains_grammar(language)
  }

  fn language_from_extension(&self, extension: &str) -> Option<String> {
    self
      .supports_language(extension)
      .then(|| extension.to_ascii_lowercase())
  }

  #[expect(
    clippy::unreachable,
    reason = "the request selects exactly one theme"
  )]
  fn highlight(
    &self,
    code: &str,
    language: &str,
    theme: Option<&str>,
  ) -> SyntaxResult<String> {
    if is_plain(language) {
      return Ok(encode_text(code).into_owned());
    }
    let theme = theme
      .filter(|name| self.has_theme(name))
      .unwrap_or(DEFAULT_THEME);
    let options = HighlightOptions::new(language, ThemeVariant::Single(theme));
    let highlighted = self
      .0
      .highlight(code, &options)
      .map_err(|error| SyntaxError::HighlightingFailed(error.to_string()))?;
    let ThemeVariant::Single(theme) = highlighted.theme else {
      unreachable!("a single theme was requested");
    };
    let mut html = String::with_capacity(code.len());
    for (index, line) in highlighted.tokens.iter().enumerate() {
      if index != 0 {
        html.push('\n');
      }
      for token in line {
        if let ThemeVariant::Single(style) = token.style {
          render_token(&mut html, &token.text, &style, &theme.default_style);
        }
      }
    }
    Ok(html)
  }
}

fn is_plain(language: &str) -> bool {
  ["text", "plain", "txt", "plaintext"]
    .iter()
    .any(|name| language.eq_ignore_ascii_case(name))
}

fn render_token(html: &mut String, text: &str, style: &Style, default: &Style) {
  let text = encode_text(text);
  if style == default {
    html.push_str(&text);
    return;
  }
  html.push_str("<span style=\"");
  if style.foreground != default.foreground {
    let _ = write!(html, "color:{};", style.foreground.as_hex());
  }
  if style.background != default.background {
    let _ = write!(html, "background-color:{};", style.background.as_hex());
  }
  let font = style.font_style;
  if font.contains(FontStyle::BOLD) {
    html.push_str("font-weight:bold;");
  }
  if font.contains(FontStyle::ITALIC) {
    html.push_str("font-style:italic;");
  }
  match (
    font.contains(FontStyle::UNDERLINE),
    font.contains(FontStyle::STRIKETHROUGH),
  ) {
    (true, true) => html.push_str("text-decoration:underline line-through;"),
    (true, false) => html.push_str("text-decoration:underline;"),
    (false, true) => html.push_str("text-decoration:line-through;"),
    (false, false) => {},
  }
  let _ = write!(html, "\">{text}</span>");
}

pub(super) fn create_giallo_manager() -> SyntaxResult<SyntaxManager> {
  let registry = REGISTRY
    .as_ref()
    .map_err(|error| SyntaxError::BackendError(error.to_string()))?;
  Ok(SyntaxManager::with_highlighter(Box::new(
    GialloHighlighter(registry),
  )))
}
