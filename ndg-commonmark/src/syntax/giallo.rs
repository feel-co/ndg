//! Adapt Giallo's bundled `TextMate` grammars and themes to HTML fragments.
//!
//! `dark-plus` is used when no theme is requested or the name is unknown.
//! [`ADAPTIVE_THEME`] emits CSS `light-dark()` colors for each token.
//! Plain text is escaped without adding style spans.

use std::{fmt::Write, iter::once, sync::LazyLock};

use giallo::{
  Color,
  FontStyle,
  HighlightOptions,
  Registry,
  Style,
  ThemeVariant,
};
use html_escape::encode_text;

use super::{
  ADAPTIVE_THEME,
  SyntaxError,
  SyntaxHighlighter,
  SyntaxManager,
  SyntaxResult,
};

const DEFAULT_THEME: &str = "dark-plus";
const ADAPTIVE_VARIANT: ThemeVariant<&str> = ThemeVariant::Dual {
  light: "github-light-high-contrast",
  dark:  "github-dark-default",
};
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
      .chain(once(ADAPTIVE_THEME))
      .map(String::from)
      .collect()
  }

  fn has_theme(&self, theme: &str) -> bool {
    theme == ADAPTIVE_THEME || self.0.contains_theme(theme)
  }

  fn supports_language(&self, language: &str) -> bool {
    is_plain(language) || self.0.contains_grammar(language)
  }

  fn language_from_extension(&self, extension: &str) -> Option<String> {
    self
      .supports_language(extension)
      .then(|| extension.to_ascii_lowercase())
  }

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
    let variant = if theme == ADAPTIVE_THEME {
      ADAPTIVE_VARIANT
    } else {
      ThemeVariant::Single(theme)
    };
    let options = HighlightOptions::new(language, variant);
    let highlighted = self
      .0
      .highlight(code, &options)
      .map_err(|error| SyntaxError::HighlightingFailed(error.to_string()))?;
    let (light, dark) = light_dark(&highlighted.theme);
    let default = (&light.default_style, &dark.default_style);
    let mut html = String::with_capacity(code.len());
    for (index, line) in highlighted.tokens.iter().enumerate() {
      if index != 0 {
        html.push('\n');
      }
      for token in line {
        render_token(&mut html, &token.text, light_dark(&token.style), default);
      }
    }
    Ok(html)
  }
}

const fn light_dark<T>(variant: &ThemeVariant<T>) -> (&T, &T) {
  match variant {
    ThemeVariant::Single(value) => (value, value),
    ThemeVariant::Dual { light, dark } => (light, dark),
  }
}

fn is_plain(language: &str) -> bool {
  ["text", "plain", "txt", "plaintext"]
    .iter()
    .any(|name| language.eq_ignore_ascii_case(name))
}

fn render_token(
  html: &mut String,
  text: &str,
  style: (&Style, &Style),
  default: (&Style, &Style),
) {
  let text = encode_text(text);
  if style == default {
    html.push_str(&text);
    return;
  }
  let (light, dark) = style;
  html.push_str("<span style=\"");
  if (light.foreground, dark.foreground)
    != (default.0.foreground, default.1.foreground)
  {
    push_color(html, "color", light.foreground, dark.foreground);
  }
  if (light.background, dark.background)
    != (default.0.background, default.1.background)
  {
    push_color(html, "background-color", light.background, dark.background);
  }
  let font = light.font_style;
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

fn push_color(html: &mut String, property: &str, light: Color, dark: Color) {
  let _ = if light == dark {
    write!(html, "{property}:{};", light.as_hex())
  } else {
    write!(
      html,
      "{property}:light-dark({},{});",
      light.as_hex(),
      dark.as_hex()
    )
  };
}

pub(super) fn create_giallo_manager() -> SyntaxResult<SyntaxManager> {
  let registry = REGISTRY
    .as_ref()
    .map_err(|error| SyntaxError::BackendError(error.to_string()))?;
  Ok(SyntaxManager::with_highlighter(Box::new(
    GialloHighlighter(registry),
  )))
}
