use std::{
  fmt::Write,
  fs,
  path::{Path, PathBuf},
};

use indexmap::{IndexMap, IndexSet};
use log::debug;
use misstep::{Result, ResultExt};
use ndg_commonmark::MarkdownProcessor;
use ndg_config::Config;
use ndg_manpage::types::NixOption;
use ndg_utils::{
  html::{
    calculate_root_relative_path,
    join_href,
    page_file,
    page_href,
    rewrite_pretty_content_urls,
  },
  markdown::create_processor,
  options::{
    DocumentationText,
    NixOptionDocument,
    OptionLocation,
    compare_option_locs,
    read_options_json,
  },
  postprocess,
};
use rustc_hash::{FxHashMap, FxHashSet};
use serde::Serialize;

use crate::{option_page_render, option_pages, template};

const OPTIONS_PER_CHUNK: usize = 100;

#[derive(Serialize)]
struct OptionsChunkManifest {
  option_chunks: IndexMap<String, usize>,
}

/// Module options for one HTML build, in input order.
pub struct OptionsSnapshot {
  pub(crate) entries: IndexMap<String, SelectedOption>,
  excluded_names:     Vec<String>,
}

pub(crate) struct SelectedOption {
  pub(crate) data:  NixOptionDocument,
  pub(crate) route: Option<option_pages::OptionRoute>,
}

impl OptionsSnapshot {
  /// Load the options and apply the configured filter and page rules.
  ///
  /// # Errors
  ///
  /// Returns an error if a read or parse operation fails.
  pub fn read(config: &Config, path: &Path) -> Result<Self> {
    let document = read_options_json(path)?;
    let filter = config
      .options
      .as_ref()
      .and_then(|options| options.filter.as_ref());
    let mut entries = IndexMap::with_capacity(document.len());
    let mut excluded_names = Vec::new();
    for (name, data) in document {
      let description = data
        .description
        .as_ref()
        .map_or("", DocumentationText::text);
      if filter.is_some_and(|filter| {
        !filter.matches(
          &name,
          &data.type_name,
          description,
          data.default.is_some(),
          !description.trim().is_empty(),
          data.is_hidden(),
        )
      }) {
        excluded_names.push(name);
      } else {
        let route = option_pages::option_route(config, &name);
        entries.insert(name, SelectedOption { data, route });
      }
    }
    Ok(Self {
      entries,
      excluded_names,
    })
  }

  /// Return the logical HTML destinations for the selected options.
  #[must_use]
  pub fn logical_pages(&self, config: &Config) -> Vec<PathBuf> {
    let mut paths = IndexSet::new();
    paths.insert(PathBuf::from("options.html"));
    if option_pages::pages_enabled(config) {
      paths.extend(
        self
          .entries
          .values()
          .filter_map(|entry| entry.route.as_ref())
          .map(|route| PathBuf::from(&route.path)),
      );
    } else if self.entries.len() > OPTIONS_PER_CHUNK {
      paths.insert(PathBuf::from("options-full.html"));
    }
    paths.into_iter().collect()
  }

  /// Return generated option anchors grouped by their logical page paths.
  ///
  /// When options are split into deferred fragments, the index and the full
  /// page both expose their anchors, including legacy IDs when enabled.
  #[must_use]
  pub fn link_anchors(&self, config: &Config) -> FxHashMap<&str, Vec<String>> {
    let mut anchors: FxHashMap<&str, Vec<String>> = FxHashMap::default();
    let full = !option_pages::pages_enabled(config)
      && self.entries.len() > OPTIONS_PER_CHUNK;
    for (name, entry) in &self.entries {
      let path = entry
        .route
        .as_ref()
        .map_or("options.html", |route| route.path.as_str());
      let ids = anchors.entry(path).or_default();
      let id = template::sanitize_option_id(name);
      let legacy = template::compatibility_option_id(config, name, &id);
      ids.push(id);
      ids.extend(legacy);
    }
    if full && let Some(ids) = anchors.get("options.html") {
      anchors.insert("options-full.html", ids.clone());
    }
    anchors
  }

  /// Return the relative paths of deferred option fragments.
  pub fn chunk_paths(&self, config: &Config) -> impl Iterator<Item = PathBuf> {
    let count = if option_pages::pages_enabled(config) {
      0
    } else {
      self.entries.len().div_ceil(OPTIONS_PER_CHUNK)
    };
    (1..count).map(|index| PathBuf::from(chunk_path(index)))
  }

  /// Render and write the option pages for this snapshot.
  ///
  /// # Errors
  ///
  /// Returns an error if rendering or writing a page fails.
  pub fn write_html(&self, config: &Config) -> Result<()> {
    let pretty_pages = if config.pretty_urls {
      self.logical_pages(config).into_iter().collect()
    } else {
      FxHashSet::default()
    };
    self.write_html_with_pages(config, &pretty_pages)
  }

  /// Render and write the option pages with the site's logical page set.
  ///
  /// # Errors
  ///
  /// Returns an error if rendering or writing a page fails.
  pub fn write_html_with_pages(
    &self,
    config: &Config,
    pretty_pages: &FxHashSet<PathBuf>,
  ) -> Result<()> {
    let valid_options: FxHashSet<_> = self
      .entries
      .keys()
      .chain(&self.excluded_names)
      .cloned()
      .collect();
    let processor = create_processor(config, Some(valid_options))?;
    let mut options: IndexMap<_, _> = self
      .entries
      .iter()
      .map(|(name, entry)| {
        (
          name.clone(),
          render_option(name, &entry.data, config, &processor),
        )
      })
      .collect();
    let input_order = options
      .keys()
      .enumerate()
      .map(|(index, name)| (name.clone(), index))
      .collect();
    options.sort_by(|name_a, option_a, name_b, option_b| {
      compare_option_locs(&option_a.loc, &option_b.loc)
        .then_with(|| name_a.cmp(name_b))
    });

    if option_pages::pages_enabled(config) {
      let pages = option_pages::build_routed_option_pages(
        options.into_iter().map(|(name, option)| {
          let route = self
            .entries
            .get(&name)
            .and_then(|entry| entry.route.as_ref());
          (option, route)
        }),
      );
      write_split_options(
        config,
        &pages,
        &input_order,
        &processor,
        pretty_pages,
      )
    } else {
      write_chunked_options(
        config,
        &options,
        &input_order,
        &processor,
        pretty_pages,
      )
    }
  }
}

/// Process options from a JSON file and generate the options documentation
/// page.
///
/// Reads the options JSON file, parses all options, sorts and formats them,
/// and writes the rendered HTML to the output directory specified in the
/// config.
///
/// # Arguments
///
/// * `config` - The loaded configuration for documentation generation.
/// * `options_path` - Path to the options.json file.
///
/// # Errors
///
/// Returns an error if the file cannot be read, parsed, or written.
pub fn process_options(config: &Config, options_path: &Path) -> Result<()> {
  OptionsSnapshot::read(config, options_path)?.write_html(config)
}

fn render_option(
  key: &str,
  option_data: &NixOptionDocument,
  config: &Config,
  processor: &MarkdownProcessor,
) -> NixOption {
  let description =
    option_data
      .description
      .as_ref()
      .map_or_else(String::new, |description| {
        if description.is_markdown_documentation() {
          processor.render(description.text()).html
        } else {
          processor
            .render(&escape_html_in_markdown(description.text()))
            .html
        }
      });
  let related_packages = option_data
    .related_packages
    .as_ref()
    .map(|text| processor.render(text).html);

  let internal = option_data.is_hidden();
  let read_only = option_data.read_only;
  let mut option = NixOption {
    name: key.to_owned(),
    type_name: option_data.type_name.clone(),
    description,
    default: option_data.default.clone(),
    example: option_data.example.clone(),
    loc: option_data.loc.clone(),
    declared_in_url: option_data.declaration_url.clone(),
    related_packages,
    internal,
    read_only,
    ..Default::default()
  };

  if let Some(declaration) = option_data.declarations.first() {
    let (display, url) = format_location(declaration, &config.revision);
    option.declared_in = display;
    if url.is_some() {
      option.declared_in_url = url;
    }
  }

  for definition in &option_data.definitions {
    let (display, url) = format_location(definition, &config.revision);
    if let Some(display) = display {
      option.defined_in.push((display, url));
    }
  }

  if option.declared_in.is_none() && !option_data.loc.is_empty() {
    let location = option_data.loc.join(".");
    debug!("Set declared_in from loc: {location}");
    option.declared_in = Some(location);
  }

  if option.declared_in.is_none() {
    option.declared_in = Some("configuration.nix".to_string());
    debug!("Using fallback declared_in for {key}");
  }

  option
}

fn write_chunked_options(
  config: &Config,
  options: &IndexMap<String, NixOption>,
  input_order: &FxHashMap<String, usize>,
  processor: &MarkdownProcessor,
  pretty_pages: &FxHashSet<PathBuf>,
) -> Result<()> {
  let logical = Path::new("options.html");
  let options_toc = template::render_options_toc_with_order(
    config,
    options,
    Some(input_order),
  )?;
  let heading = format!("{} Options", config.title);
  if options.len() <= OPTIONS_PER_CHUNK {
    let options_html = render_options_content(
      config,
      logical,
      options.values(),
      processor,
      pretty_pages,
    );
    let html = template::render_options_body(
      config,
      logical,
      &heading,
      "Options",
      &options_html,
      &options_toc,
      template::OptionsSidebarHtml::default(),
    )?;
    return write_options_html(config, "options.html", html);
  }

  let chunk_count = options.len().div_ceil(OPTIONS_PER_CHUNK);

  let mut full_options_html = String::new();
  let mut rendered_chunks = Vec::with_capacity(chunk_count);
  let mut option_chunks = IndexMap::new();

  for (chunk_index, start) in
    (0..options.len()).step_by(OPTIONS_PER_CHUNK).enumerate()
  {
    let chunk = options.iter().skip(start).take(OPTIONS_PER_CHUNK);
    let chunk_html = render_options_content(
      config,
      logical,
      chunk.clone().map(|(_, option)| option),
      processor,
      pretty_pages,
    );
    full_options_html.push_str(&chunk_html);

    if chunk_index == 0 {
      rendered_chunks.push(chunk_html);
      continue;
    }

    let path = chunk_path(chunk_index);
    for (name, _) in chunk {
      option_chunks.insert(template::sanitize_option_id(name), chunk_index - 1);
    }
    write_options_file(config, Path::new(&path), chunk_html)?;
    rendered_chunks.push(path);
  }

  let root_prefix = calculate_root_relative_path(logical, config.pretty_urls);
  let full_href = join_href(
    &root_prefix,
    &page_href("options-full.html", config.pretty_urls),
  );
  let options_html = generate_chunk_loader_html(
    rendered_chunks,
    option_chunks,
    &root_prefix,
    &full_href,
  )?;
  let fallback_html = template::render_options_body(
    config,
    Path::new("options-full.html"),
    &heading,
    "Options",
    &full_options_html,
    &options_toc,
    template::OptionsSidebarHtml::default(),
  )?;
  write_options_html(config, "options-full.html", fallback_html)?;
  let html = template::render_options_body(
    config,
    logical,
    &heading,
    "Options",
    &options_html,
    &options_toc,
    template::OptionsSidebarHtml::default(),
  )?;
  write_options_html(config, "options.html", html)
}

fn chunk_path(index: usize) -> String {
  format!("assets/options-chunk-{index:04}.html")
}

pub(crate) fn render_options_content<'a>(
  config: &Config,
  logical: &Path,
  options: impl ExactSizeIterator<Item = &'a NixOption>,
  processor: &MarkdownProcessor,
  pretty_pages: &FxHashSet<PathBuf>,
) -> String {
  let html = template::generate_options_html(options, config, processor);
  if config.pretty_urls {
    rewrite_pretty_content_urls(&html, logical, pretty_pages)
  } else {
    html
  }
}

fn generate_chunk_loader_html(
  mut chunks: Vec<String>,
  option_chunks: IndexMap<String, usize>,
  root_prefix: &str,
  full_href: &str,
) -> Result<String> {
  let first_chunk = chunks.remove(0);
  let manifest =
    serde_json::to_string(&OptionsChunkManifest { option_chunks })?;
  let mut html = first_chunk;
  html.push_str("<div class=\"options-chunk-loader\">\n");
  for (index, path) in chunks.into_iter().enumerate() {
    let _ = writeln!(
      html,
      "  <div class=\"options-chunk\" data-options-chunk=\"{index}\" \
       data-src=\"{root_prefix}{path}\"></div>"
    );
  }
  html.push_str(
    "  <p class=\"options-chunk-status\" role=\"status\">More options load as \
     you scroll.</p>\n</div>\n",
  );
  let _ = writeln!(
    html,
    "<script type=\"application/json\" \
     id=\"options-chunk-manifest\">{manifest}</script>"
  );
  let full_href = html_escape::encode_double_quoted_attribute(full_href);
  let _ = writeln!(
    html,
    "<noscript><p class=\"options-chunk-noscript\"><a \
     href=\"{full_href}\">Open the complete options page</a>.</p></noscript>"
  );
  Ok(html)
}

fn write_split_options(
  config: &Config,
  page_set: &option_pages::OptionPageSet,
  input_order: &FxHashMap<String, usize>,
  processor: &MarkdownProcessor,
  pretty_pages: &FxHashSet<PathBuf>,
) -> Result<()> {
  let index_html = option_page_render::render_options_index(
    config,
    page_set,
    processor,
    pretty_pages,
  )?;
  write_options_html(config, "options.html", index_html)?;

  for page in &page_set.pages {
    let html = option_page_render::render_option_page(
      config,
      page,
      &page_set.pages,
      input_order,
      processor,
      pretty_pages,
    )?;
    write_options_html(config, &page.path, html)?;
  }

  Ok(())
}

/// Write an options page to a logical path
fn write_options_html(
  config: &Config,
  logical_path: &str,
  html: String,
) -> Result<()> {
  write_options_file(
    config,
    &page_file(Path::new(logical_path), config.pretty_urls),
    html,
  )?;
  ndg_utils::write_legacy_redirect(config, Path::new(logical_path))
}

/// Write an options page to a relative path
fn write_options_file(
  config: &Config,
  relative_path: &Path,
  html: String,
) -> Result<()> {
  let processed_html = if let Some(ref postprocess) = config.postprocess {
    postprocess::process_html(&html, postprocess)?
  } else {
    html
  };

  let output_path = config.output_dir.join(relative_path);
  if let Some(parent) = output_path.parent() {
    fs::create_dir_all(parent).with_context(|| {
      format!("Failed to create options directory: {}", parent.display())
    })?;
  }

  fs::write(&output_path, processed_html).with_context(|| {
    format!("Failed to write options file: {}", output_path.display())
  })?;

  Ok(())
}

/// Format location with URL handling based on nixos-render-docs.
///
/// Converts a location value from the options JSON into a display string and
/// an optional URL, supporting both local and GitHub-based references.
///
/// # Arguments
///
/// * `loc_value` - The JSON value representing the location.
/// * `revision` - The git revision for GitHub links.
///
/// # Returns
///
/// A tuple of (display string, URL).
fn format_location(
  location: &OptionLocation,
  revision: &str,
) -> (Option<String>, Option<String>) {
  match location {
    // Handle string path
    OptionLocation::Path(path) => {
      let path_str = path.as_str();

      if path_str.starts_with('/') {
        let url = format!("file://{path_str}");
        if path_str.contains("nixops") && path_str.contains("/nix/") {
          let suffix_index = path_str.find("/nix/").map_or(0, |i| i + 5);
          let suffix = &path_str[suffix_index..];
          (Some(format!("<nixops/{suffix}>")), Some(url))
        } else {
          (Some(path_str.to_string()), Some(url))
        }
      } else {
        // Path is relative to nixpkgs repo
        let url = if revision == "local" {
          format!("https://github.com/NixOS/nixpkgs/blob/master/{path_str}")
        } else {
          format!("https://github.com/NixOS/nixpkgs/blob/{revision}/{path_str}")
        };

        // Format display name
        let display = format!("<nixpkgs/{path_str}>");
        (Some(display), Some(url))
      }
    },

    // Handle object with name and url
    OptionLocation::Link { name, url } => (name.clone(), url.clone()),
  }
}

/// Escape HTML tags in markdown text before it's processed by the markdown
/// processor, but preserve code blocks.
///
/// This function ensures that angle brackets are escaped outside of code
/// blocks, preventing accidental HTML injection in documentation.
///
/// # Arguments
///
/// * `text` - The markdown text to escape.
///
/// # Returns
///
/// The escaped string, safe for markdown rendering.
fn escape_html_in_markdown(text: &str) -> String {
  // Split the text on backticks (`) to separate code blocks from regular text
  let mut result = String::with_capacity(text.len());

  // Track code block state
  let mut in_code_block = false;
  let mut in_inline_code = false;
  let mut backquote_counter = 0;

  for c in text.chars() {
    if c == '`' {
      // Manage backtick counting for code blocks
      backquote_counter += 1;

      if backquote_counter == 3 && !in_inline_code {
        // Toggle fenced code block state
        in_code_block = !in_code_block;
        backquote_counter = 0; // reset counter after handling triple backticks
      } else if backquote_counter == 1 && !in_code_block {
        // Toggle inline code state
        in_inline_code = !in_inline_code;
      }

      result.push(c);
    } else {
      // Reset backtick counter when not a backtick
      if backquote_counter > 0 && backquote_counter < 3 {
        // We've seen some backticks but not enough for a code block
        // These are either inline code delimiters or just literal backticks
        backquote_counter = 0;
      }

      // Handle character based on context
      if c == '<' && !in_code_block && !in_inline_code {
        result.push_str("&lt;");
      } else if c == '>' && !in_code_block && !in_inline_code {
        result.push_str("&gt;");
      } else {
        result.push(c);
      }
    }
  }

  result
}
