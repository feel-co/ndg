use std::{
  env,
  fs,
  mem,
  path::{Path, PathBuf},
  str::FromStr,
};

use ndg_commonmark::syntax::validate_syntax_queries_path;
use ndg_macros::{ConfigTemplate, Configurable};
use rustc_hash::FxHashMap;
use serde::{Deserialize, Serialize};

use crate::{
  anchor,
  assets,
  error::ConfigError,
  index,
  markdown,
  meta,
  options,
  postprocess,
  search,
  sidebar,
  templates,
};

/// Default output directory for generated documentation.
pub const DEFAULT_OUTPUT_DIR: &str = "build";

/// Default site title.
pub const DEFAULT_TITLE: &str = "ndg documentation";

/// Default footer text.
pub const DEFAULT_FOOTER_TEXT: &str = "Generated with ndg";

/// Default revision string.
pub const DEFAULT_REVISION: &str = "local";

/// Default tab style for code blocks.
pub const DEFAULT_TAB_STYLE: &str = "none";

/// Select how NDG reports invalid local links.
#[derive(
  Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize,
)]
#[serde(rename_all = "lowercase")]
pub enum LinkValidation {
  /// Do not check local links.
  #[default]
  Off,
  /// Report issues without failing the command.
  Warn,
  /// Report issues and fail the command.
  Error,
}

impl FromStr for LinkValidation {
  type Err = String;

  fn from_str(value: &str) -> Result<Self, Self::Err> {
    match value {
      "off" => Ok(Self::Off),
      "warn" => Ok(Self::Warn),
      "error" => Ok(Self::Error),
      _ => {
        Err(format!(
          "Invalid link validation mode '{value}'; expected off, warn, or \
           error"
        ))
      },
    }
  }
}

/// Configuration for the NDG documentation generator.
///
/// [`Config`] holds all configuration options for controlling documentation
/// generation, including input/output directories, template customization,
/// search, syntax highlighting, and more. Fields are typically loaded from a
/// TOML or JSON config file, but can also be set via CLI arguments.
#[derive(
  Debug, Clone, Serialize, Deserialize, Configurable, ConfigTemplate,
)]
#[serde(default, deny_unknown_fields)]
#[expect(
  clippy::struct_excessive_bools,
  reason = "Configuration flags control independent features"
)]
pub struct Config {
  /// Input directory containing markdown files.
  #[config(key = "input_dir", allow_empty)]
  pub input_dir: Option<PathBuf>,

  /// Output directory for generated documentation.
  #[config(key = "output_dir")]
  pub output_dir: PathBuf,

  /// Path to options.json file (optional).
  #[config(key = "module_options", allow_empty)]
  #[template(example = PathBuf::from("options.json"))]
  pub module_options: Option<PathBuf>,

  /// Path to custom template file.
  #[config(key = "template_path", allow_empty)]
  #[template(example = PathBuf::from("templates/custom.html"))]
  pub template_path: Option<PathBuf>,

  /// Path to template directory containing all template files.
  #[config(key = "template_dir", allow_empty)]
  #[template(example = PathBuf::from("templates"))]
  pub template_dir: Option<PathBuf>,

  /// Paths to custom stylesheets.
  #[template(example = vec![PathBuf::from("assets/custom.css")])]
  pub stylesheet_paths: Vec<PathBuf>,

  /// Paths to custom JavaScript files.
  #[template(example = vec![PathBuf::from("assets/custom.js")])]
  pub script_paths: Vec<PathBuf>,

  /// Directory containing additional assets.
  #[config(key = "assets_dir", allow_empty)]
  #[template(example = PathBuf::from("assets"))]
  pub assets_dir: Option<PathBuf>,

  /// Options for copying custom assets.
  #[config(nested)]
  pub assets: Option<assets::AssetsConfig>,

  /// Path to manpage URL mappings JSON file.
  #[config(key = "manpage_urls_path", allow_empty)]
  #[template(example = PathBuf::from("manpage-urls.json"))]
  pub manpage_urls_path: Option<PathBuf>,

  /// Directory of Tree-sitter query overrides. Requires the `syntastica`
  /// build feature; the default Giallo backend does not use this setting.
  #[config(key = "syntax_queries_path", allow_empty)]
  #[template(example = PathBuf::from("queries"))]
  pub syntax_queries_path: Option<PathBuf>,

  /// Title for the documentation.
  #[config(key = "title")]
  pub title: String,

  /// Number of threads to use for parallel processing.
  #[config(key = "jobs", allow_empty)]
  #[template(example = 4usize)]
  pub jobs: Option<usize>,

  /// Whether to generate anchors for headings.
  #[config(key = "generate_anchors")]
  pub generate_anchors: bool,

  /// Whether to drop `.html` from links.
  ///
  /// If set, `dir/page.md` gives links like `dir/page/`.
  /// Generated pages (`options`, `search`, `lib`) also drop `.html`.
  #[config(key = "pretty_urls")]
  pub pretty_urls: bool,

  /// Check links to local pages, anchors, and assets.
  ///
  /// Defaults to `off`; set to `warn` to report issues or `error` to fail
  /// the build when issues are found.
  #[config(key = "link_validation")]
  pub link_validation: LinkValidation,

  /// Rebuild the local HTML preview when inputs change.
  #[config(key = "watch")]
  pub watch: bool,

  /// Search configuration
  #[config(nested)]
  pub search: Option<search::SearchConfig>,

  /// Text to be inserted in the footer.
  #[config(key = "footer_text")]
  pub footer_text: String,

  /// Whether to enable syntax highlighting for code blocks.
  #[config(key = "highlight_code")]
  pub highlight_code: bool,

  /// Markdown rendering configuration.
  #[config(nested)]
  pub markdown: Option<markdown::MarkdownConfig>,

  /// GitHub revision for linking to source files.
  #[config(key = "revision")]
  pub revision: String,

  /// Files that are included via {=include=}, mapped to their parent input
  /// files
  #[serde(skip)]
  pub included_files: FxHashMap<PathBuf, PathBuf>,

  /// Included files rendered to explicit output files via `html:into-file`,
  /// mapped from source path to generated output path.
  #[serde(skip)]
  pub included_output_files: FxHashMap<PathBuf, PathBuf>,

  #[doc(hidden)]
  #[serde(skip)]
  pub path_origins: FxHashMap<String, PathBuf>,

  /// How to handle hard tabs in code blocks.
  #[config(key = "tab_style")]
  pub tab_style: String,

  /// Meta tag configuration (`OpenGraph` and additional tags).
  #[config(nested)]
  pub meta: Option<meta::MetaConfig>,

  /// Sidebar configuration.
  #[config(nested)]
  pub sidebar: Option<sidebar::SidebarConfig>,

  /// Postprocessing configuration for HTML/CSS/JS minification
  #[config(nested)]
  pub postprocess: Option<postprocess::PostprocessConfig>,

  /// Anchor configuration for option IDs and compatibility.
  #[config(nested)]
  pub anchor: Option<anchor::AnchorConfig>,

  /// Global module options configuration.
  #[config(nested)]
  pub options: Option<options::OptionsConfig>,

  /// Nix files or directories to extract nixdoc comments from.
  ///
  /// Each entry may be a `.nix` file or a directory. Directories are scanned
  /// recursively for `.nix` files. Entries with nixdoc comments (`/** ... */`)
  /// are extracted and rendered as a library reference page (`lib.html`).
  #[serde(default)]
  #[template(example = vec![PathBuf::from("lib")])]
  pub nixdoc_inputs: Vec<PathBuf>,

  /// Index page configuration.
  ///
  /// Controls how the site homepage (`index.html`) is generated, including
  /// whether to use `README.md` as the homepage and whether to generate a
  /// fallback index when no index file is provided.
  #[config(nested)]
  pub index: Option<index::IndexConfig>,

  /// User-defined variables available in all Tera templates.
  ///
  /// Variables defined here are injected into every template context and can
  /// be referenced as `{{ key }}`. Built-in variables (e.g. `site_title`,
  /// `content`) always take precedence and cannot be overridden.
  ///
  /// # Example
  ///
  /// ```toml
  /// # ndg.toml
  /// [vars]
  /// project_version = "1.2.3"
  /// repo_url = "https://github.com/org/repo"
  /// ```
  ///
  /// In templates: `{{ project_version }}`, `{{ repo_url }}`
  #[serde(default)]
  pub vars: FxHashMap<String, String>,
}

impl Default for Config {
  fn default() -> Self {
    Self {
      input_dir:             None,
      output_dir:            PathBuf::from(DEFAULT_OUTPUT_DIR),
      module_options:        None,
      template_path:         None,
      template_dir:          None,
      stylesheet_paths:      Vec::new(),
      script_paths:          Vec::new(),
      assets_dir:            None,
      assets:                None,
      manpage_urls_path:     None,
      syntax_queries_path:   None,
      title:                 DEFAULT_TITLE.to_string(),
      jobs:                  None,
      generate_anchors:      true,
      pretty_urls:           false,
      link_validation:       LinkValidation::Off,
      watch:                 false,
      search:                None,
      footer_text:           DEFAULT_FOOTER_TEXT.to_string(),
      highlight_code:        true,
      markdown:              None,
      revision:              DEFAULT_REVISION.to_string(),
      included_files:        FxHashMap::default(),
      included_output_files: FxHashMap::default(),
      path_origins:          FxHashMap::default(),
      tab_style:             DEFAULT_TAB_STYLE.to_string(),
      meta:                  None,
      sidebar:               None,
      postprocess:           None,
      anchor:                None,
      options:               None,
      nixdoc_inputs:         Vec::new(),
      index:                 None,
      vars:                  FxHashMap::default(),
    }
  }
}

impl Config {
  /// Returns whether search is enabled.
  ///
  /// Defaults to `true` when no `search` configuration is present.
  #[must_use]
  pub fn is_search_enabled(&self) -> bool {
    self.search.as_ref().is_none_or(|s| s.enable)
  }

  /// Returns the maximum heading level to index for search.
  #[must_use]
  pub fn search_max_heading_level(&self) -> u8 {
    self.search.as_ref().map_or(3, |s| s.max_heading_level)
  }

  /// Returns whether to use the legacy option ID format (hyphens instead of
  /// dots).
  #[must_use]
  pub fn use_legacy_option_id_format(&self) -> bool {
    self
      .anchor
      .as_ref()
      .is_some_and(|a| a.legacy_option_id_format)
  }

  /// Returns whether to generate compatibility anchors for old option IDs.
  #[must_use]
  pub fn generate_compatibility_anchors(&self) -> bool {
    self
      .anchor
      .as_ref()
      .is_some_and(|a| a.compatibility_anchors)
  }

  /// Returns the configured duplicate heading anchor policy.
  ///
  /// Defaults to `Error` when no `anchor` configuration is present,
  /// preserving the current fail-on-duplicate behaviour.
  #[must_use]
  pub fn duplicate_anchor_policy(&self) -> anchor::DuplicateAnchorPolicy {
    self
      .anchor
      .as_ref()
      .map_or(anchor::DuplicateAnchorPolicy::Error, |a| a.on_duplicate)
  }

  /// Returns whether to use README.md as the homepage when index.md is not
  /// present.
  #[must_use]
  pub fn use_readme_as_homepage(&self) -> bool {
    self.index.as_ref().is_some_and(|i| i.use_readme)
  }

  /// Returns whether to generate a fallback index.html when no index file is
  /// provided.
  #[must_use]
  pub fn generate_fallback_index(&self) -> bool {
    self.index.as_ref().is_none_or(|i| i.generate_fallback)
  }

  /// Validate configuration values and compile configured match patterns.
  ///
  /// # Errors
  ///
  /// Returns an error naming the invalid field and accepted values.
  pub fn validate(&mut self) -> Result<(), ConfigError> {
    self.validate_values().map_err(ConfigError::Config)
  }

  fn validate_values(&mut self) -> Result<(), String> {
    if self.jobs == Some(0) {
      return Err("`jobs` must be greater than zero".to_string());
    }

    if !matches!(self.tab_style.as_str(), "none" | "warn" | "normalize") {
      return Err(format!(
        "invalid `tab_style` value '{}'; expected `none`, `warn`, or \
         `normalize`",
        self.tab_style
      ));
    }

    if let Some(path) = &self.syntax_queries_path {
      validate_syntax_queries_path(path).map_err(|error| {
        format!(
          "invalid `syntax_queries_path` '{}': {error}",
          path.display()
        )
      })?;
    }

    if let Some(search) = &self.search {
      search.validate()?;
    }

    if let Some(sidebar) = &mut self.sidebar {
      sidebar.validate()?;
    }

    if let Some(options) = &mut self.options {
      options.validate()?;
    }

    Ok(())
  }

  fn validate_from(&mut self, origin: String) -> Result<(), ConfigError> {
    self
      .validate_values()
      .map_err(|message| ConfigError::Validation { origin, message })
  }

  /// Load configuration from a file (TOML or JSON).
  ///
  /// # Arguments
  ///
  /// * `path` - Path to the configuration file.
  ///
  /// # Errors
  ///
  /// Returns an error if the configuration is invalid, the file cannot be
  /// read or parsed, or the format is unsupported.
  pub fn from_file<P: AsRef<Path>>(path: P) -> Result<Self, ConfigError> {
    fn inner(path: &Path) -> Result<Config, ConfigError> {
      let content = fs::read_to_string(path).map_err(|source| {
        ConfigError::Read {
          path: path.to_path_buf(),
          source,
        }
      })?;

      let mut config = match path.extension().and_then(|ext| ext.to_str()) {
        Some(ext) => {
          match ext.to_lowercase().as_str() {
            "json" => {
              let mut deserializer =
                serde_json::Deserializer::from_str(&content);
              let config: Config = serde_path_to_error::deserialize(
                &mut deserializer,
              )
              .map_err(|source| {
                ConfigError::Json {
                  path: path.to_path_buf(),
                  source,
                }
              })?;
              deserializer.end().map_err(|source| {
                ConfigError::JsonSyntax {
                  path: path.to_path_buf(),
                  source,
                }
              })?;
              config
            },
            "toml" => {
              toml::from_str(&content).map_err(|source| {
                ConfigError::TomlFile {
                  path: path.to_path_buf(),
                  source,
                }
              })?
            },
            _ => {
              return Err(ConfigError::UnsupportedFormat {
                path: path.to_path_buf(),
              });
            },
          }
        },
        None => {
          return Err(ConfigError::MissingExtension {
            path: path.to_path_buf(),
          });
        },
      };
      config
        .validate_from(format!("configuration file '{}'", path.display()))?;
      Ok(config)
    }

    inner(path.as_ref())
  }

  /// Load and merge configuration files, then apply `KEY=VALUE` overrides.
  ///
  /// Files are merged in the order given. If none are listed, use the
  /// discovered configuration file or fall back to the defaults.
  ///
  /// # Errors
  ///
  /// Returns an error if a configuration file cannot be read or parsed, or
  /// if a field value or override is invalid.
  pub fn load(
    config_files: &[PathBuf],
    config_overrides: &[String],
  ) -> Result<Self, ConfigError> {
    Self::load_inner(config_files, config_overrides, false)
  }

  /// Load configuration and record the source of each configured path.
  ///
  /// # Errors
  ///
  /// Returns the same errors as [`Self::load`].
  ///
  /// ```
  /// let config = ndg_config::Config::load_with_path_origins(&[], &[])?;
  /// let source = config.path_origin("input_dir");
  /// # Ok::<(), ndg_config::ConfigError>(())
  /// ```
  pub fn load_with_path_origins(
    config_files: &[PathBuf],
    config_overrides: &[String],
  ) -> Result<Self, ConfigError> {
    Self::load_inner(config_files, config_overrides, true)
  }

  fn load_inner(
    config_files: &[PathBuf],
    config_overrides: &[String],
    track_paths: bool,
  ) -> Result<Self, ConfigError> {
    let read = |path: &Path| -> Result<Self, ConfigError> {
      let mut config = Self::from_file(path)?;
      if track_paths {
        config.record_path_origins(path);
      }
      Ok(config)
    };
    let mut config = if let Some((first, rest)) = config_files.split_first() {
      let mut merged_config = read(first)?;
      for path in rest {
        merged_config.merge(read(path)?);
      }

      if !rest.is_empty() {
        log::info!("Loaded and merged {} config files", config_files.len());
      }

      merged_config
    } else if let Some(discovered_config) = Self::find_config_file() {
      // Found a config file in a standard location
      log::info!(
        "Using discovered config file: {}",
        discovered_config.display()
      );
      read(&discovered_config)?
    } else {
      Self::default()
    };

    // Apply config overrides from --config KEY=VALUE flags
    if !config_overrides.is_empty() {
      config.apply_overrides(config_overrides)?;
      if track_paths {
        for key in config_overrides
          .iter()
          .filter_map(|value| value.split_once('=').map(|(key, _)| key.trim()))
        {
          if let Some(source) = config.path_origins.get_mut(key) {
            *source = PathBuf::from("<command line>");
          }
        }
      }
    }

    let origin = if config_overrides.is_empty() {
      "merged configuration".to_string()
    } else {
      "`--config` command-line overrides".to_string()
    };
    config.validate_from(origin)?;

    Ok(config)
  }

  /// Apply configuration overrides from KEY=VALUE strings.
  ///
  /// This method parses and applies configuration overrides specified via
  /// `--config KEY=VALUE` CLI flags. Each override must be in the format
  /// `KEY=VALUE` where KEY is a valid configuration field name.
  ///
  /// # Arguments
  ///
  /// * `overrides` - Vector of KEY=VALUE strings to apply
  ///
  /// # Errors
  ///
  /// Returns an error if:
  ///
  /// - An override string is not in KEY=VALUE format
  /// - A key is not recognized
  /// - A value cannot be parsed as the expected type
  ///
  /// # Example
  ///
  /// ```rust, ignore
  /// config.apply_overrides(&vec![
  ///     "search.enable=false".to_string(),
  ///     "title=My Documentation".to_string(),
  /// ])?;
  /// ```
  pub fn apply_overrides(
    &mut self,
    overrides: &[String],
  ) -> Result<(), ConfigError> {
    for override_str in overrides {
      let result = (|| {
        let (key, value) = override_str.split_once('=').ok_or_else(|| {
          ConfigError::Config(
            "Expected KEY=VALUE with a non-empty configuration key".to_string(),
          )
        })?;

        if key.trim().is_empty() {
          return Err(ConfigError::Config(
            "Expected KEY=VALUE with a non-empty configuration key".to_string(),
          ));
        }

        self.apply_override(key.trim(), value.trim())?;
        self.validate_values().map_err(ConfigError::Config)
      })();

      result.map_err(|source| {
        ConfigError::Override {
          value:  override_str.clone(),
          source: Box::new(source),
        }
      })?;
    }

    Ok(())
  }

  /// Return the recorded source for a path key, such as `script_paths.0`.
  ///
  /// Sources are configuration file paths or the marker `<command line>`.
  /// Use [`Self::load_with_path_origins`] to request source tracking.
  #[must_use]
  pub fn path_origin(&self, key: &str) -> Option<&Path> {
    self.path_origins.get(key).map(PathBuf::as_path)
  }

  fn record_path_origins(&mut self, source: &Path) {
    self.path_origins = self
      .configured_paths()
      .into_iter()
      .map(|(key, ..)| (key, source.to_path_buf()))
      .collect();
  }

  /// Merge another configuration into this one, giving it precedence.
  ///
  /// Lists append and optional values replace only when set. Other fields
  /// take the incoming value. Recorded origins for appended paths follow
  /// the paths to their new indices.
  pub fn merge(&mut self, other: Self) {
    let mut other = other;
    if other.meta.is_some() {
      self
        .path_origins
        .retain(|key, _| !key.starts_with("meta.favicon."));
    }
    let mut origins = mem::take(&mut self.path_origins);
    // Shift origins for appended lists before the generated merge grows them.
    let offsets = [
      ("stylesheet_paths.", self.stylesheet_paths.len()),
      ("script_paths.", self.script_paths.len()),
      ("nixdoc_inputs.", self.nixdoc_inputs.len()),
    ];
    for (key, source) in mem::take(&mut other.path_origins) {
      let shifted = offsets.into_iter().find_map(|(field, offset)| {
        if offset == 0 {
          return None;
        }
        let index = key.strip_prefix(field)?.parse::<usize>().ok()?;
        Some(format!("{field}{}", offset + index))
      });
      origins.insert(shifted.unwrap_or(key), source);
    }
    self.merge_fields(other);
    // The generated merge replaces the runtime-only path origin map.
    self.path_origins = origins;
  }

  /// Get the template directory path, if available.
  ///
  /// # Returns
  ///
  /// Directory path that contains template files. Priority order:
  ///
  /// 1. Explicit `template_dir` configuration
  /// 2. If `template_path` is a directory, use that
  /// 3. [`None`] otherwise (single file templates don't provide a directory)
  #[must_use]
  pub fn get_template_path(&self) -> Option<PathBuf> {
    // Explicit template directory has highest priority
    if let Some(ref dir) = self.template_dir {
      return Some(dir.clone());
    }

    // Check if template_path is a directory
    if let Some(ref path) = self.template_path
      && path.is_dir()
    {
      return Some(path.clone());
    }

    None
  }

  /// Get the path to a specific template file by name.
  ///
  /// # Returns
  ///
  /// Path to the requested template file if it can be found in:
  ///
  /// 1. The template directory (if configured)
  /// 2. As a single file via `template_path` (if the filename matches)
  ///
  /// This method does not check if the returned path exists.
  #[must_use]
  pub fn get_template_file(&self, name: &str) -> Option<PathBuf> {
    // If we have a template directory, check for the file there
    if let Some(dir) = self.get_template_path() {
      return Some(dir.join(name));
    }

    // Check if template_path is a single file matching the requested name
    if let Some(ref path) = self.template_path
      && path.is_file()
      && let Some(filename) = path.file_name()
      && filename == name
    {
      return Some(path.clone());
    }

    None
  }

  /// Search for config files in common locations.
  ///
  /// This performs a fresh filesystem lookup on every call, and the result is
  /// not cached so that tests calling from different working directories each
  /// see the correct config for their directory.
  #[must_use]
  pub fn find_config_file() -> Option<PathBuf> {
    let config_filenames = [
      "ndg.toml",
      "ndg.json",
      ".ndg.toml",
      ".ndg.json",
      ".config/ndg.toml",
      ".config/ndg.json",
    ];

    let current_dir = env::current_dir().ok()?;
    for filename in &config_filenames {
      let config_path = current_dir.join(filename);
      if config_path.exists() {
        return Some(config_path);
      }
    }

    if let Ok(xdg_config_home) = env::var("XDG_CONFIG_HOME") {
      let xdg_config_dir = PathBuf::from(xdg_config_home).join("ndg");
      for filename in &["config.toml", "config.json"] {
        let config_path = xdg_config_dir.join(filename);
        if config_path.exists() {
          return Some(config_path);
        }
      }
    }

    if let Ok(home) = env::var("HOME") {
      let home_config_dir = PathBuf::from(home).join(".config").join("ndg");
      for filename in &["config.toml", "config.json"] {
        let config_path = home_config_dir.join(filename);
        if config_path.exists() {
          return Some(config_path);
        }
      }
    }

    None
  }

  /// Validate filenames used when copying custom scripts into `assets/`.
  ///
  /// This checks destinations without reading source files, so rendering can
  /// enforce the same rules as asset copying.
  ///
  /// # Errors
  ///
  /// Returns an error if a script has no filename or two scripts would share
  /// the same destination filename.
  ///
  /// # Examples
  ///
  /// ```
  /// let config = ndg_config::Config::default();
  /// config.validate_script_destinations()?;
  /// # Ok::<(), ndg_config::ConfigError>(())
  /// ```
  pub fn validate_script_destinations(&self) -> Result<(), ConfigError> {
    self
      .script_destination_error()
      .map_or(Ok(()), |(_, message)| Err(ConfigError::Config(message)))
  }

  /// Return the first invalid script destination and its zero-based index.
  ///
  /// ```
  /// assert!(
  ///   ndg_config::Config::default()
  ///     .script_destination_error()
  ///     .is_none()
  /// );
  /// ```
  #[must_use]
  pub fn script_destination_error(&self) -> Option<(usize, String)> {
    let mut destinations = FxHashMap::default();
    for (index, script_path) in self.script_paths.iter().enumerate() {
      let Some(filename) = script_path.file_name() else {
        return Some((
          index,
          format!(
            "Invalid script_paths entry '{}': expected a path with a filename",
            script_path.display()
          ),
        ));
      };
      if let Some(previous) = destinations.insert(filename, script_path) {
        return Some((
          index,
          format!(
            "script_paths entries '{}' and '{}' both copy to 'assets/{}'; \
             script filenames must be unique",
            previous.display(),
            script_path.display(),
            filename.to_string_lossy()
          ),
        ));
      }
    }
    None
  }

  /// Validate configured paths and custom script destinations.
  ///
  /// This does not report errors for `input_dir`. Use
  /// [`Self::configured_path_errors`] to check it as well.
  ///
  /// # Errors
  ///
  /// Returns an error if a checked path or script destination is invalid.
  pub fn validate_paths(&self) -> Result<(), ConfigError> {
    self.validate_script_destinations()?;
    let errors: Vec<_> = self
      .configured_path_errors()
      .into_iter()
      .filter(|(key, _)| key != "input_dir")
      .map(|(_, message)| message)
      .collect();
    if errors.is_empty() {
      Ok(())
    } else {
      Err(ConfigError::Config(format!(
        "Configuration path validation errors:\n{}",
        errors.join("\n")
      )))
    }
  }

  /// Return invalid paths as configuration keys and error messages.
  ///
  /// List indices in keys such as `stylesheet_paths.0` are zero-based.
  /// Use [`Self::path_origin`] to look up the source of a reported key.
  ///
  /// ```
  /// let config = ndg_config::Config::default();
  /// assert!(config.configured_path_errors().is_empty());
  /// ```
  #[must_use]
  pub fn configured_path_errors(&self) -> Vec<(String, String)> {
    self
      .configured_paths()
      .into_iter()
      .filter_map(|(key, path, expected)| {
        let problem = match (path.metadata(), expected) {
          (Err(error), _) => error.to_string(),
          (Ok(meta), Some("file")) if !meta.is_file() => {
            "expected a file".to_owned()
          },
          (Ok(meta), Some("directory")) if !meta.is_dir() => {
            "expected a directory".to_owned()
          },
          _ => return None,
        };
        let message =
          format!("Invalid {key} path '{}': {problem}", path.display());
        Some((key, message))
      })
      .collect()
  }

  fn configured_paths(&self) -> Vec<(String, &Path, Option<&'static str>)> {
    let mut paths = Vec::new();
    for (key, path, expected) in [
      ("input_dir", &self.input_dir, Some("directory")),
      ("module_options", &self.module_options, Some("file")),
      ("template_path", &self.template_path, None),
      ("template_dir", &self.template_dir, Some("directory")),
      ("assets_dir", &self.assets_dir, Some("directory")),
      ("manpage_urls_path", &self.manpage_urls_path, Some("file")),
      (
        "syntax_queries_path",
        &self.syntax_queries_path,
        Some("directory"),
      ),
    ] {
      if let Some(path) = path {
        paths.push((key.to_owned(), path.as_path(), expected));
      }
    }
    for (key, values, expected) in [
      ("stylesheet_paths", &self.stylesheet_paths, Some("file")),
      ("script_paths", &self.script_paths, Some("file")),
      ("nixdoc_inputs", &self.nixdoc_inputs, None),
    ] {
      paths.extend(values.iter().enumerate().map(|(index, path)| {
        (format!("{key}.{index}"), path.as_path(), expected)
      }));
    }
    if let Some(meta) = &self.meta {
      paths.extend(meta.favicon.iter().enumerate().map(|(index, entry)| {
        (
          format!("meta.favicon.{index}.href"),
          entry.href.as_path(),
          Some("file"),
        )
      }));
    }
    paths
  }

  /// Generate a default configuration file with commented explanations
  ///
  /// # Errors
  ///
  /// Returns an error if the template cannot be retrieved or the file cannot be
  /// written.
  pub fn generate_default_config(
    format: &str,
    path: &Path,
  ) -> Result<(), ConfigError> {
    let config_content = templates::get_template(format)
      .map_err(|e| ConfigError::Template(e.to_string()))?;

    fs::write(path, config_content).map_err(|e| {
      ConfigError::Config(format!(
        "Failed to write default config to {}: {}",
        path.display(),
        e
      ))
    })?;

    log::info!("Created default configuration file: {}", path.display());
    Ok(())
  }

  /// Export embedded templates to a directory for customization
  ///
  /// # Errors
  ///
  /// Returns an error if the output directory cannot be created or a template
  /// cannot be written.
  pub fn export_templates(
    output_dir: &Path,
    force: bool,
    templates: Option<Vec<String>>,
  ) -> Result<(), ConfigError> {
    // Create output directory if it doesn't exist
    fs::create_dir_all(output_dir).map_err(|e| {
      ConfigError::Config(format!(
        "Failed to create template directory: {}: {}",
        output_dir.display(),
        e
      ))
    })?;

    // Get all embedded template sources
    let all_templates = Self::get_template_sources();
    let templates_to_export = if let Some(specified) = templates {
      if specified.is_empty() {
        all_templates
      } else {
        all_templates
          .into_iter()
          .filter(|(name, _)| {
            specified
              .iter()
              .any(|t| name.ends_with(&format!(".{t}")) || *t == "all")
          })
          .collect()
      }
    } else {
      all_templates
    };

    for (filename, content) in templates_to_export {
      let file_path = output_dir.join(filename);

      // Check if file exists and force flag
      if file_path.exists() && !force {
        log::warn!(
          "File {} already exists. Use --force to overwrite.",
          file_path.display()
        );
        continue;
      }

      fs::write(&file_path, content).map_err(|e| {
        ConfigError::Config(format!(
          "Failed to write template file: {}: {}",
          file_path.display(),
          e
        ))
      })?;
      log::info!("Exported template: {}", file_path.display());
    }

    Ok(())
  }

  /// Get mapping of template filenames to their embedded content
  fn get_template_sources() -> FxHashMap<&'static str, &'static str> {
    ndg_templates::all_templates()
  }
}

#[cfg(test)]
mod tests {
  #![allow(
    clippy::useless_vec,
    clippy::unwrap_used,
    clippy::field_reassign_with_default,
    reason = "Fine in tests"
  )]

  use std::slice::from_ref;

  use tempfile::TempDir;

  use super::*;

  #[test]
  fn test_config_merge_option_fields() {
    let mut base = Config::default();
    base.input_dir = Some(PathBuf::from("base-input"));
    base.module_options = None;

    let mut override_config = Config::default();
    override_config.input_dir = None; // should not replace
    override_config.module_options = Some(PathBuf::from("override-options"));

    base.merge(override_config);

    // input_dir should remain from base (override had None)
    assert_eq!(base.input_dir, Some(PathBuf::from("base-input")));
    // module_options should come from override
    assert_eq!(base.module_options, Some(PathBuf::from("override-options")));
  }

  #[test]
  fn test_config_merge_vec_fields_append() {
    let mut base = Config::default();
    base.stylesheet_paths = vec![PathBuf::from("base.css")];
    base.script_paths = vec![PathBuf::from("base.js")];

    let mut override_config = Config::default();
    override_config.stylesheet_paths = vec![PathBuf::from("override.css")];
    override_config.script_paths = vec![PathBuf::from("override.js")];

    base.merge(override_config);

    // Vecs should be appended, not replaced
    assert_eq!(base.stylesheet_paths.len(), 2);
    assert_eq!(base.stylesheet_paths[0], PathBuf::from("base.css"));
    assert_eq!(base.stylesheet_paths[1], PathBuf::from("override.css"));

    assert_eq!(base.script_paths.len(), 2);
    assert_eq!(base.script_paths[0], PathBuf::from("base.js"));
    assert_eq!(base.script_paths[1], PathBuf::from("override.js"));
  }

  #[test]
  fn test_config_merge_boolean_fields() {
    let mut base = Config::default();
    base.search = Some(search::SearchConfig {
      enable: true,
      ..Default::default()
    });
    base.highlight_code = false;

    let mut override_config = Config::default();
    override_config.search = Some(search::SearchConfig {
      enable: false,
      ..Default::default()
    });
    override_config.highlight_code = true;

    base.merge(override_config);

    // Boolean fields should take override's value
    assert!(!base.is_search_enabled());
    assert!(base.highlight_code);
  }

  #[test]
  fn test_apply_overrides_boolean() {
    let mut config = Config::default();

    config
      .apply_overrides(&vec![
        "search.enable=false".to_string(),
        "highlight_code=yes".to_string(),
      ])
      .unwrap();

    assert!(!config.is_search_enabled());
    assert!(config.highlight_code);
  }

  #[test]
  fn test_apply_overrides_string() {
    let mut config = Config::default();

    config
      .apply_overrides(&vec![
        "title=Test Documentation".to_string(),
        "footer_text=Custom Footer".to_string(),
      ])
      .unwrap();

    assert_eq!(config.title, "Test Documentation");
    assert_eq!(config.footer_text, "Custom Footer");
  }

  #[test]
  fn test_apply_overrides_path() {
    let mut config = Config::default();

    config
      .apply_overrides(&vec![
        "output_dir=/tmp/output".to_string(),
        "input_dir=/tmp/input".to_string(),
      ])
      .unwrap();

    assert_eq!(config.output_dir, PathBuf::from("/tmp/output"));
    assert_eq!(config.input_dir, Some(PathBuf::from("/tmp/input")));
  }

  #[test]
  fn test_apply_overrides_numeric() {
    let mut config = Config::default();

    config.apply_overrides(&vec!["jobs=8".to_string()]).unwrap();

    assert_eq!(config.jobs, Some(8));
  }

  #[test]
  fn test_apply_overrides_invalid_format() {
    let mut config = Config::default();

    let result = config.apply_overrides(&vec!["no_equals_sign".to_string()]);

    assert!(result.is_err());
    assert!(
      result
        .unwrap_err()
        .to_string()
        .contains("Expected KEY=VALUE")
    );
  }

  #[test]
  fn test_apply_overrides_unknown_key() {
    let mut config = Config::default();

    let result = config.apply_overrides(&vec!["unknown_key=value".to_string()]);

    assert!(result.is_err());
    assert!(
      result
        .unwrap_err()
        .to_string()
        .contains("Unknown configuration key")
    );
  }

  #[test]
  fn test_apply_overrides_invalid_boolean() {
    let mut config = Config::default();

    let result =
      config.apply_overrides(&vec!["search.enable=maybe".to_string()]);

    assert!(result.is_err());
    assert!(result.unwrap_err().to_string().contains("Invalid boolean"));
  }

  #[test]
  fn test_apply_overrides_invalid_numeric() {
    let mut config = Config::default();

    let result = config.apply_overrides(&vec!["jobs=not_a_number".to_string()]);

    assert!(result.is_err());
    assert!(result.unwrap_err().to_string().contains("Invalid value"));
  }

  // Regression tests for proc-macro-based config system

  #[test]
  fn test_apply_override_string_field() {
    let mut config = Config::default();
    config.apply_override("title", "My Docs").unwrap();
    assert_eq!(config.title, "My Docs");
  }

  #[test]
  fn test_apply_override_bool_field() {
    let mut config = Config::default();

    // Test various boolean formats
    config.apply_override("generate_anchors", "false").unwrap();
    assert!(!config.generate_anchors);

    config.apply_override("generate_anchors", "yes").unwrap();
    assert!(config.generate_anchors);

    config.apply_override("generate_anchors", "0").unwrap();
    assert!(!config.generate_anchors);
  }

  #[test]
  fn test_apply_override_usize_field() {
    let mut config = Config::default();
    config
      .apply_override("search.max_heading_level", "5")
      .unwrap();
    assert_eq!(config.search.as_ref().unwrap().max_heading_level, 5);
  }

  #[test]
  fn test_apply_override_pathbuf_field() {
    let mut config = Config::default();
    config
      .apply_override("output_dir", "/custom/output")
      .unwrap();
    assert_eq!(config.output_dir, PathBuf::from("/custom/output"));
  }

  #[test]
  fn test_apply_override_option_pathbuf_with_empty() {
    let mut config = Config::default();
    config.input_dir = Some(PathBuf::from("/existing"));

    // Empty string should set to None
    config.apply_override("input_dir", "").unwrap();
    assert!(config.input_dir.is_none());

    // Non-empty should set to Some
    config.apply_override("input_dir", "/new/path").unwrap();
    assert_eq!(config.input_dir, Some(PathBuf::from("/new/path")));
  }

  #[test]
  fn test_apply_override_nested_config() {
    let mut config = Config::default();

    // Enable search via nested key
    config.apply_override("search.enable", "false").unwrap();
    assert!(config.search.is_some());
    assert!(!config.search.as_ref().unwrap().enable);

    // Set nested numeric field
    config
      .apply_override("search.max_heading_level", "2")
      .unwrap();
    assert_eq!(config.search.as_ref().unwrap().max_heading_level, 2);

    // Set nested float field
    config.apply_override("search.boost", "1.5").unwrap();
    assert_eq!(config.search.as_ref().unwrap().boost, Some(1.5));
  }

  #[test]
  fn test_apply_override_postprocess_nested() {
    let mut config = Config::default();

    config
      .apply_override("postprocess.minify_html", "true")
      .unwrap();
    assert!(config.postprocess.is_some());
    assert!(config.postprocess.as_ref().unwrap().minify_html);

    config
      .apply_override("postprocess.minify_css", "true")
      .unwrap();
    assert!(config.postprocess.as_ref().unwrap().minify_css);
  }

  #[test]
  fn test_merge_fields_basic() {
    let mut config = Config::default();
    config.title = "Original".to_string();
    config.generate_anchors = false;

    let other = Config {
      title: "New Title".to_string(),
      generate_anchors: true,
      ..Default::default()
    };

    config.merge_fields(other);

    assert_eq!(config.title, "New Title");
    assert!(config.generate_anchors);
  }

  #[test]
  fn test_merge_fields_option_replacement() {
    let mut config = Config::default();
    assert!(config.search.is_none());

    let other = Config {
      search: Some(search::SearchConfig {
        enable: false,
        ..Default::default()
      }),
      ..Default::default()
    };

    config.merge_fields(other);

    assert!(config.search.is_some());
    assert!(!config.search.as_ref().unwrap().enable);
  }

  #[test]
  fn test_merge_fields_vec_extension() {
    let mut config = Config::default();
    config.stylesheet_paths.push(PathBuf::from("style1.css"));

    let other = Config {
      stylesheet_paths: vec![
        PathBuf::from("style2.css"),
        PathBuf::from("style3.css"),
      ],
      ..Default::default()
    };

    config.merge_fields(other);

    assert_eq!(config.stylesheet_paths.len(), 3);
    assert!(
      config
        .stylesheet_paths
        .contains(&PathBuf::from("style1.css"))
    );
    assert!(
      config
        .stylesheet_paths
        .contains(&PathBuf::from("style2.css"))
    );
  }

  #[test]
  fn test_f32_parsing() {
    let mut config = Config::default();
    config.apply_override("search.boost", "2.5").unwrap();

    assert!(config.search.is_some());
    assert_eq!(config.search.unwrap().boost, Some(2.5));
  }

  #[test]
  fn test_u8_parsing() {
    let mut config = Config::default();
    config
      .apply_override("search.max_heading_level", "6")
      .unwrap();

    assert!(config.search.is_some());
    assert_eq!(config.search.unwrap().max_heading_level, 6);
  }

  #[test]
  fn test_apply_override_creates_nested_config() {
    let mut config = Config::default();

    // Search config should be created on first nested override
    assert!(config.search.is_none());
    config.apply_override("search.enable", "true").unwrap();
    assert!(config.search.is_some());

    // Postprocess config should be created on first nested override
    assert!(config.postprocess.is_none());
    config
      .apply_override("postprocess.minify_html", "true")
      .unwrap();
    assert!(config.postprocess.is_some());
  }

  #[test]
  fn test_error_message_for_invalid_f32() {
    let mut config = Config::default();

    let result = config.apply_override("search.boost", "not_a_number");
    assert!(result.is_err());
    let err_msg = result.unwrap_err().to_string();
    assert!(err_msg.contains("Invalid value"));
    assert!(err_msg.contains("search.boost") || err_msg.contains("boost"));
  }

  #[test]
  fn test_option_usize_with_empty() {
    let mut config = Config::default();
    config.apply_override("jobs", "").unwrap();
    assert!(config.jobs.is_none());

    config.apply_override("jobs", "4").unwrap();
    assert_eq!(config.jobs, Some(4));
  }

  #[test]
  fn test_config_file_rejects_unknown_nested_key_with_source() {
    let temp = TempDir::new().unwrap();
    let path = temp.path().join("ndg.json");
    fs::write(&path, r#"{"search":{"max_heading_levle":4}}"#).unwrap();

    let error = Config::from_file(&path).unwrap_err();
    let message = error.to_string();

    assert!(message.contains(&path.display().to_string()));
    assert!(message.contains("search"));
    assert!(message.contains("max_heading_levle"));
    assert!(message.contains("unknown field"));
  }

  #[test]
  fn test_config_file_reports_validation_origin() {
    let temp = TempDir::new().unwrap();
    let path = temp.path().join("ndg.toml");
    fs::write(&path, "jobs = 0\n").unwrap();

    let error = Config::from_file(&path).unwrap_err();
    let message = error.to_string();

    assert!(message.contains(&path.display().to_string()));
    assert!(message.contains("`jobs` must be greater than zero"));
  }

  #[test]
  fn test_config_load_checks_syntax_query_backend() {
    let temp = TempDir::new().unwrap();
    let path = temp.path().join("ndg.toml");
    fs::write(&path, "syntax_queries_path = 'queries'\n").unwrap();
    let queries = Path::new("queries");
    let loaded = Config::load_with_path_origins(from_ref(&path), &[]);

    if validate_syntax_queries_path(queries).is_ok() {
      let config = loaded.unwrap();
      assert_eq!(config.syntax_queries_path.as_deref(), Some(queries));
      assert_eq!(
        config.path_origin("syntax_queries_path"),
        Some(path.as_path())
      );
    } else {
      let error = loaded.unwrap_err().to_string();
      assert!(error.contains(&path.display().to_string()));
      assert!(error.contains("`syntax_queries_path` 'queries'"));
      assert!(error.contains("'syntastica'"));
    }
  }

  #[test]
  fn test_config_validate_rejects_silent_fallback_values() {
    let mut config = Config {
      tab_style: "quietly-ignore".to_string(),
      ..Default::default()
    };

    let error = config.validate().unwrap_err();

    assert!(error.to_string().contains("`tab_style`"));
    assert!(error.to_string().contains("normalize"));
  }

  #[test]
  fn test_config_override_validation_reports_exact_argument() {
    let mut config = Config::default();
    let overrides = ["jobs=0".to_string()];

    let error = config.apply_overrides(&overrides).unwrap_err();
    let message = error.to_string();

    assert!(message.contains("--config"));
    assert!(message.contains("jobs=0"));
    assert!(message.contains("`jobs` must be greater than zero"));
  }
}
