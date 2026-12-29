use std::{
  borrow::Cow,
  collections::hash_map::Entry,
  fs,
  mem::take,
  path::{Path, PathBuf},
  process,
  sync::Mutex,
  time::Duration,
};

use indicatif::{ParallelProgressIterator, ProgressBar, ProgressStyle};
use log::{info, warn};
use misstep::{Result, ResultExt, report};
use ndg_commonmark::{
  Header,
  MarkdownOptionsBuilder,
  MarkdownProcessor,
  collect_markdown_files,
  deduplicate_anchor_ids,
  processor::types::TabStyle,
  syntax::ADAPTIVE_THEME,
  utils::{extract_markdown_title_and_id, load_manpage_urls},
  validate_rendered_anchor_ids,
};
use ndg_config::{
  Config,
  anchor::DuplicateAnchorPolicy,
  config::LinkValidation,
};
use rayon::prelude::*;
use rustc_hash::{FxHashMap, FxHashSet};
use serde::{Deserialize, Serialize};
use toml::de::Error as TomlDeError;

use crate::output::output_path;

/// TOML frontmatter parsed from the `+++` delimited block at the start of a
/// markdown document.
///
/// Frontmatter must appear at the very beginning of the file, wrapped in
/// `+++` delimiters on their own lines. Any unrecognised keys are silently
/// ignored by the TOML deserialiser.
#[derive(Debug, Default, Clone, Serialize, Deserialize)]
pub struct PageFrontmatter {
  /// Overrides the page title extracted from the first H1 heading.
  pub title:       Option<String>,
  /// Per-page meta description. Injected as `<meta name="description">` and
  /// as `og:description` where OG tags are enabled.
  pub description: Option<String>,

  /// Per-page author. Injected as `<meta name="author">`.
  pub author: Option<String>,

  /// Name of the template file to use for this page (e.g. `"custom"` or
  /// `"custom.html"`). Falls back to the default template resolution if the
  /// named file cannot be found.
  pub template: Option<String>,

  /// When `false`, suppresses the table of contents for this page.
  pub toc: Option<bool>,

  /// Per-page tags. Injected as `<meta name="keywords">` and override the
  /// global `meta.tags.keywords` for this page.
  pub tags: Option<Vec<String>>,

  /// Arbitrary user-defined data. Accessible in templates as
  /// `{{ page.extra.key }}`.
  pub extra: Option<toml::Table>,
}

/// Error from parsing a page frontmatter block.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FrontmatterParseError {
  /// Explanation of why the frontmatter could not be parsed.
  pub message: String,
  /// One-based line in the source file.
  pub line:    Option<usize>,
  /// One-based column in the source file.
  pub column:  Option<usize>,
}

/// Read the frontmatter and return the remaining Markdown.
///
/// An opening `+++` must be on the first line. If it is absent, returns
/// `None` and the entire document. CRLF line endings are normalized to LF.
///
/// # Errors
///
/// Returns an error if the frontmatter is not valid TOML or has no end marker.
///
/// ```
/// let input = "+++\r\ntitle = 'Welcome'\r\n+++\r\n# Introduction";
/// let (frontmatter, body) = ndg_utils::parse_page_frontmatter(input)?;
/// let title = frontmatter.and_then(|page| page.title);
/// assert_eq!(title.as_deref(), Some("Welcome"));
/// assert_eq!(body, "# Introduction");
/// # Ok::<(), ndg_utils::FrontmatterParseError>(())
/// ```
pub fn parse_page_frontmatter(
  content: &str,
) -> Result<(Option<PageFrontmatter>, String), FrontmatterParseError> {
  let content = normalize_line_endings(content);
  let (frontmatter, body) = parse_frontmatter(&content)?;
  let body = if frontmatter.is_some() {
    body.to_owned()
  } else {
    content.into_owned()
  };
  Ok((frontmatter, body))
}

fn normalize_line_endings(content: &str) -> Cow<'_, str> {
  if content.contains("\r\n") {
    Cow::Owned(content.replace("\r\n", "\n"))
  } else {
    Cow::Borrowed(content)
  }
}

fn parse_frontmatter(
  content: &str,
) -> Result<(Option<PageFrontmatter>, &str), FrontmatterParseError> {
  let Some(after_open) = content.strip_prefix("+++\n") else {
    return Ok((None, content));
  };
  let (frontmatter, body) =
    if after_open == "+++" || after_open.starts_with("+++\n") {
      ("", &after_open[3..])
    } else {
      after_open.split_once("\n+++").ok_or_else(|| {
        FrontmatterParseError {
          message: "Frontmatter has no closing +++ marker".to_owned(),
          line:    Some(1),
          column:  Some(1),
        }
      })?
    };
  let parsed = toml::from_str(frontmatter).map_err(|error: TomlDeError| {
    let location = error.span().and_then(|span| frontmatter.get(..span.start));
    FrontmatterParseError {
      line:    location.map(|prefix| prefix.split('\n').count() + 1),
      column:  location.map(|prefix| {
        prefix
          .rsplit_once('\n')
          .map_or(prefix, |(_, line)| line)
          .chars()
          .count()
          + 1
      }),
      message: error.message().to_owned(),
    }
  })?;
  Ok((Some(parsed), body.strip_prefix('\n').unwrap_or(body)))
}

/// Rendered Markdown and its logical output path.
///
/// Source tracking fields are populated only when link validation is enabled.
#[derive(Clone)]
pub struct ProcessedMarkdown {
  pub html_content:        String,
  pub headers:             Vec<Header>,
  pub title:               Option<String>,
  pub source_path:         PathBuf,
  pub output_path:         String,
  pub is_included:         bool,
  pub frontmatter:         Option<PageFrontmatter>,
  /// Source files that supply inline content for this page.
  pub inline_sources:      Vec<PathBuf>,
  /// Other source files that claim this output path.
  pub conflicting_sources: Vec<PathBuf>,
}

const MARKDOWN_CACHE_SCHEMA: u8 = 6;

#[derive(Serialize, Deserialize)]
struct MarkdownCacheEntry {
  schema:           u8,
  source_digest:    String,
  dependencies:     Vec<(PathBuf, Option<String>)>,
  processor_digest: String,
  result:           ndg_commonmark::MarkdownResult,
  frontmatter:      Option<PageFrontmatter>,
}

#[derive(Serialize)]
struct MarkdownCacheEntryRef<'a> {
  schema:           u8,
  source_digest:    &'a str,
  dependencies:     Vec<(PathBuf, Option<String>)>,
  processor_digest: &'a str,
  result:           &'a ndg_commonmark::MarkdownResult,
  frontmatter:      Option<&'a PageFrontmatter>,
}

type DependencyDigests = Mutex<FxHashMap<PathBuf, Option<String>>>;

/// Processes all markdown files in the input directory and returns processed
/// data.
///
/// This function renders all markdown files, handles custom output paths,
/// and returns structured data for each file. Files that are included in other
/// files are marked but still returned (caller decides whether to skip them).
///
/// As a side effect, this function populates `config.included_files` with the
/// mapping of included files to their parent files.
///
/// # Arguments
///
/// * `config` - The loaded configuration for documentation generation.
/// * `processor` - Optional pre-created processor to reuse. If None, creates a
///   new one.
///
/// # Returns
///
/// A vector of `ProcessedMarkdown` entries.
///
/// # Errors
///
/// Returns an error if any file cannot be read or rendered.
///
/// # Panics
///
/// Panics if `config.input_dir` is `None` when processing markdown files.
pub fn process_markdown_files(
  config: &mut Config,
  processor: Option<&MarkdownProcessor>,
) -> Result<Vec<ProcessedMarkdown>> {
  process_markdown_files_impl(config, processor, None)
}

/// Processes markdown files, reusing project-local render entries when valid.
///
/// # Errors
///
/// Returns an error when Markdown sources cannot be collected, read, or
/// processed.
pub fn process_markdown_files_with_cache(
  config: &mut Config,
  processor: Option<&MarkdownProcessor>,
  cache_dir: &Path,
) -> Result<Vec<ProcessedMarkdown>> {
  process_markdown_files_impl(config, processor, Some(cache_dir))
}

fn process_markdown_files_impl(
  config: &mut Config,
  processor: Option<&MarkdownProcessor>,
  cache_dir: Option<&Path>,
) -> Result<Vec<ProcessedMarkdown>> {
  if let Some(ref input_dir) = config.input_dir {
    info!("Input directory: {}", input_dir.display());
    let mut files = collect_markdown_files(input_dir);
    files.sort();
    info!("Found {} markdown files", files.len());

    let mut output_map: FxHashMap<String, ProcessedMarkdown> =
      FxHashMap::default();
    let track_sources = config.link_validation != LinkValidation::Off;

    // Track custom outputs keyed by included file path
    let mut pending_custom_outputs: FxHashMap<PathBuf, Vec<String>> =
      FxHashMap::default();

    // Track generated output paths for included files with html:into-file.
    let mut included_output_files: FxHashMap<PathBuf, PathBuf> =
      FxHashMap::default();

    // Track all included files across all markdown files
    let mut all_included_files: FxHashMap<PathBuf, PathBuf> =
      FxHashMap::default();

    let base_processor = match processor {
      Some(processor) => Cow::Borrowed(processor),
      None => Cow::Owned(create_processor(config, None)?),
    };

    let cache = cache_dir.map(|dir| (dir, processor_digest(&base_processor)));
    let dependency_digests = DependencyDigests::default();
    let progress = ProgressBar::new(files.len() as u64);
    #[expect(
      clippy::expect_used,
      reason = "template string is a compile-time constant"
    )]
    let style = ProgressStyle::default_bar()
      .template(
        "{spinner:.green} [{elapsed_precise}] [{bar:40.cyan/blue}] \
         {pos}/{len} ({eta}) {msg}",
      )
      .expect("valid progress bar template string")
      .progress_chars("#>-");
    progress.set_style(style);
    progress.set_message("Processing markdown");
    progress.enable_steady_tick(Duration::from_millis(100));

    let rendered: Result<Vec<_>> = files
      .par_iter()
      .progress_with(progress.clone())
      .map(|file_path| {
        let raw_content = fs::read_to_string(file_path).with_context(|| {
          format!("Failed to read markdown file: {}", file_path.display())
        })?;
        let base_dir = file_path.parent().unwrap_or(input_dir.as_path());
        let entry_key = cache.as_ref().map(|(dir, processor_digest)| {
          (dir, processor_digest, digest(&raw_content))
        });
        if let Some((dir, processor_digest, source_digest)) = &entry_key
          && let Some(entry) = read_cache(
            dir,
            file_path,
            base_dir,
            source_digest,
            processor_digest,
            &dependency_digests,
          )
        {
          return Ok((entry.frontmatter, entry.result));
        }

        let content = normalize_line_endings(&raw_content);
        let (frontmatter, body) =
          parse_frontmatter(&content).unwrap_or_else(|error| {
            warn!("Failed to parse frontmatter: {}", error.message);
            (None, content.as_ref())
          });
        // Render without validation; duplicate-anchor policy (including
        // `[sidebar.toc]` exclusions) is applied after cache lookup so cached
        // and fresh renders behave identically.
        let result = base_processor
          .as_ref()
          .clone()
          .with_base_dir(base_dir)
          .render(body);
        if let Some((dir, processor_digest, source_digest)) = &entry_key {
          write_cache(
            dir,
            file_path,
            base_dir,
            source_digest,
            processor_digest,
            &result,
            frontmatter.as_ref(),
          );
        }
        Ok((frontmatter, result))
      })
      .collect();
    progress.finish_with_message("Markdown processing complete");

    let mut rendered = rendered?;
    // Apply duplicate-anchor policy per file after cache lookup so cached and
    // fresh renders behave identically.
    for (file_path, (_, result)) in files.iter().zip(rendered.iter_mut()) {
      apply_anchor_policy(config, file_path, result)?;
    }
    for (file_path, (_, result)) in files.iter().zip(&rendered) {
      let base_dir = file_path.parent().unwrap_or(input_dir.as_path());
      let includer_rel = file_path.strip_prefix(input_dir).ok();
      for inc in &result.included_files {
        let inc_path = base_dir.join(&inc.path);
        let Ok(inc_rel) = inc_path.strip_prefix(input_dir) else {
          continue;
        };
        if let Some(custom_output) = &inc.custom_output {
          let custom_path = Path::new(custom_output);
          output_path(&config.output_dir, custom_path).with_context(|| {
            format!("Invalid html:into-file output path: {custom_output}")
          })?;
          pending_custom_outputs
            .entry(inc_rel.to_path_buf())
            .or_default()
            .push(custom_output.clone());
          included_output_files
            .insert(inc_rel.to_path_buf(), custom_path.to_path_buf());
        }

        if let Some(includer_rel) = includer_rel {
          let first = all_included_files
            .entry(inc_rel.to_path_buf())
            .or_insert_with(|| includer_rel.to_path_buf());
          if includer_rel < first.as_path() {
            *first = includer_rel.to_path_buf();
          }
        }
      }
    }

    // Second pass: build output entries after resolving include relationships.
    for (file_path, (frontmatter, result)) in files.into_iter().zip(rendered) {
      let rel_path = file_path.strip_prefix(input_dir).with_context(|| {
        format!(
          "Failed to determine relative path for {}",
          file_path.display()
        )
      })?;
      let mut custom_outputs = pending_custom_outputs
        .remove(rel_path)
        .unwrap_or_default()
        .into_iter();
      let custom_output = custom_outputs.next();
      let is_included =
        custom_output.is_none() && all_included_files.contains_key(rel_path);
      let output_path = custom_output.unwrap_or_else(|| {
        let mut path = rel_path.with_extension("html");
        if config.use_readme_as_homepage()
          && rel_path
            .file_name()
            .is_some_and(|name| name.eq_ignore_ascii_case("readme.md"))
        {
          path.set_file_name("index.html");
        }
        path.to_string_lossy().into_owned()
      });

      let inline_sources = if track_sources {
        let base = file_path.parent().unwrap_or(input_dir.as_path());
        result
          .included_files
          .iter()
          .filter(|include| include.custom_output.is_none())
          .map(|include| base.join(&include.path))
          .collect()
      } else {
        Vec::new()
      };
      let mut entry = ProcessedMarkdown {
        html_content: result.html,
        headers: result.headers,
        title: result.title,
        source_path: file_path,
        output_path: String::new(),
        is_included,
        frontmatter,
        inline_sources,
        conflicting_sources: Vec::new(),
      };
      // Clone the rendered page only for additional destinations.
      for output_path in custom_outputs {
        insert_output(
          &mut output_map,
          ProcessedMarkdown {
            output_path,
            ..entry.clone()
          },
          track_sources,
        );
      }
      entry.output_path = output_path;
      insert_output(&mut output_map, entry, track_sources);
    }

    config.included_files = all_included_files;
    config.included_output_files = included_output_files;

    let mut results: Vec<_> = output_map.into_values().collect();

    // Sort for deterministic output
    results.sort_by(|a, b| a.output_path.cmp(&b.output_path));

    Ok(results)
  } else {
    info!("No input directory provided, skipping markdown processing");
    Ok(Vec::new())
  }
}

fn insert_output(
  outputs: &mut FxHashMap<String, ProcessedMarkdown>,
  mut page: ProcessedMarkdown,
  track_sources: bool,
) {
  match outputs.entry(page.output_path.clone()) {
    Entry::Occupied(mut output) => {
      let previous = output.get_mut();
      if track_sources && !previous.is_included {
        if page.is_included {
          return;
        }
        page.conflicting_sources = take(&mut previous.conflicting_sources);
        if page.source_path != previous.source_path {
          page
            .conflicting_sources
            .push(take(&mut previous.source_path));
        }
      }
      *previous = page;
    },
    Entry::Vacant(output) => {
      output.insert(page);
    },
  }
}

/// Validate or deduplicate heading anchors for a single rendered page.
///
/// The configured `[anchor] on_duplicate` policy decides whether duplicates
/// fail the build (`error`), log a warning (`warn`), or are made unique with
/// `-1`, `-2`, ... suffixes (`deduplicate`).
fn apply_anchor_policy(
  config: &Config,
  file_path: &Path,
  result: &mut ndg_commonmark::MarkdownResult,
) -> Result<()> {
  let policy = config.duplicate_anchor_policy();
  match policy {
    DuplicateAnchorPolicy::Error => {
      validate_rendered_anchor_ids(&result.headers, &result.html).map_err(|e| {
        report!("Duplicate anchor IDs in {}:\n{e}", file_path.display())
      })
    },
    DuplicateAnchorPolicy::Warn => {
      if let Err(e) =
        validate_rendered_anchor_ids(&result.headers, &result.html)
      {
        warn!("Duplicate anchor IDs in {}:\n{e}", file_path.display());
      }
      Ok(())
    },
    DuplicateAnchorPolicy::Deduplicate => {
      let renames =
        deduplicate_anchor_ids(&mut result.headers, &mut result.html);
      for (old, new) in &renames {
        info!(
          "Deduplicated anchor ID '{old}' -> '{new}' in {}",
          file_path.display()
        );
      }
      Ok(())
    },
  }
}

fn digest(content: impl AsRef<[u8]>) -> String {
  blake3::hash(content.as_ref()).to_hex().to_string()
}

fn digest_file(path: &Path) -> Option<String> {
  fs::read(path).ok().map(digest)
}

fn digest_tree(path: Option<&Path>) -> String {
  let Some(path) = path else {
    return String::new();
  };
  if path.is_file() {
    return digest_file(path).unwrap_or_default();
  }
  let mut files: Vec<_> = walkdir::WalkDir::new(path)
    .into_iter()
    .filter_map(Result::ok)
    .filter(|entry| !entry.file_type().is_dir())
    .map(walkdir::DirEntry::into_path)
    .collect();
  files.sort();
  let mut hasher = blake3::Hasher::new();
  for file in files {
    hasher.update(file.to_string_lossy().as_bytes());
    if let Ok(content) = fs::read(&file) {
      hasher.update(&content);
    }
  }
  hasher.finalize().to_hex().to_string()
}

fn processor_digest(processor: &MarkdownProcessor) -> String {
  processor_digest_for_build(
    processor,
    env!("CARGO_PKG_VERSION"),
    processor.syntax_highlighting_backend(),
  )
}

fn processor_digest_for_build(
  processor: &MarkdownProcessor,
  version: &str,
  backend: Option<&str>,
) -> String {
  let options = processor.options();
  digest(format!(
    "{MARKDOWN_CACHE_SCHEMA}|{version}|{options:?}|{backend:?}|{}|{}|{}|{}",
    digest_tree(options.syntax_queries_path.as_deref().map(Path::new)),
    cfg!(feature = "commonmark-ndg"),
    cfg!(feature = "commonmark-nixpkgs"),
    cfg!(feature = "commonmark-nixpkgs") || cfg!(feature = "commonmark-ndg"),
  ))
}

fn cache_path(cache_dir: &Path, source: &Path) -> PathBuf {
  cache_dir.join(format!(
    "{}.json",
    digest(source.to_string_lossy().as_bytes())
  ))
}

fn read_cache(
  cache_dir: &Path,
  source: &Path,
  base_dir: &Path,
  source_digest: &str,
  processor_digest: &str,
  dependency_digests: &DependencyDigests,
) -> Option<MarkdownCacheEntry> {
  let entry: MarkdownCacheEntry =
    serde_json::from_slice(&fs::read(cache_path(cache_dir, source)).ok()?)
      .ok()?;
  if entry.schema != MARKDOWN_CACHE_SCHEMA
    || entry.source_digest != source_digest
    || entry.processor_digest != processor_digest
  {
    return None;
  }
  entry
    .dependencies
    .iter()
    .all(|(path, expected)| {
      dependency_matches(
        &base_dir.join(path),
        expected.as_deref(),
        dependency_digests,
      )
    })
    .then_some(entry)
}

fn dependency_matches(
  path: &Path,
  expected: Option<&str>,
  digests: &DependencyDigests,
) -> bool {
  // ponytail: first reads are serialized; shard if unique includes dominate.
  let Ok(mut digests) = digests.lock() else {
    return false;
  };
  digests
    .entry(path.to_owned())
    .or_insert_with(|| digest_file(path))
    .as_deref()
    == expected
}

fn write_cache(
  cache_dir: &Path,
  source: &Path,
  base_dir: &Path,
  source_digest: &str,
  processor_digest: &str,
  result: &ndg_commonmark::MarkdownResult,
  frontmatter: Option<&PageFrontmatter>,
) {
  let dependencies = result
    .included_files
    .iter()
    .map(|include| {
      let path = PathBuf::from(&include.path);
      let digest = digest_file(&base_dir.join(&path));
      (path, digest)
    })
    .collect();
  let entry = MarkdownCacheEntryRef {
    schema: MARKDOWN_CACHE_SCHEMA,
    source_digest,
    dependencies,
    processor_digest,
    result,
    frontmatter,
  };
  let Ok(data) = serde_json::to_vec(&entry) else {
    return;
  };
  if fs::create_dir_all(cache_dir).is_err() {
    return;
  }
  let path = cache_path(cache_dir, source);
  let temp = path.with_extension(format!("{}.tmp", process::id()));
  if fs::write(&temp, data).is_ok() {
    let _ = fs::rename(temp, path);
  }
}

/// Creates a markdown processor from the NDG configuration.
///
/// # Arguments
/// * `config` - The loaded configuration for documentation generation.
/// * `valid_options` - Optional set of valid option names for validation.
///
/// # Errors
///
/// Returns an error when configured manpage URL mappings cannot be read or
/// parsed.
#[expect(
  clippy::implicit_hasher,
  reason = "Standard FxHashSet sufficient for this use case"
)]
pub fn create_processor(
  config: &Config,
  valid_options: Option<FxHashSet<String>>,
) -> Result<MarkdownProcessor> {
  let tab_style = match config.tab_style.as_str() {
    "warn" => TabStyle::Warn,
    "normalize" => TabStyle::Normalize,
    _ => TabStyle::None,
  };

  let mut builder = MarkdownOptionsBuilder::new()
    .gfm(true)
    .highlight_code(config.highlight_code)
    .highlight_theme(Some(ADAPTIVE_THEME))
    .extensions(
      config
        .markdown
        .as_ref()
        .map_or_else(Vec::new, |markdown| markdown.extensions.clone()),
    )
    .tab_style(tab_style);

  if let Some(mappings_path) = &config.manpage_urls_path {
    let mappings = load_manpage_urls(mappings_path).with_context(|| {
      format!(
        "Failed to load manpage URL mappings from {}",
        mappings_path.display()
      )
    })?;
    builder = builder.manpage_urls(Some(mappings));
  }

  if let Some(queries_path) = &config.syntax_queries_path {
    builder = builder
      .syntax_queries_path(Some(queries_path.to_string_lossy().into_owned()));
  }

  if let Some(options) = valid_options {
    builder = builder.valid_options(Some(options));
  }

  Ok(MarkdownProcessor::new(builder.build()))
}

/// Extracts the page title from a markdown file.
///
/// This attempts to extract the first heading as the title, falling back to the
/// file name if no heading is found or the file cannot be read.
///
/// # Arguments
///
/// * `file_path` - The path to the markdown file.
/// * `html_path` - The corresponding HTML output path (used for fallback).
///
/// # Returns
///
/// The extracted title or the file stem as a fallback.
#[must_use]
pub fn extract_page_title(file_path: &Path, html_path: &Path) -> String {
  let default_title = html_path
    .file_stem()
    .unwrap_or_default()
    .to_string_lossy()
    .to_string();

  match fs::read_to_string(file_path) {
    Ok(content) => {
      extract_markdown_title_and_id(&content)
        .map_or(default_title, |(title, _)| title)
    },
    Err(e) => {
      log::warn!(
        "Failed to read {} for title extraction: {e}",
        file_path.display()
      );
      default_title
    },
  }
}

#[cfg(test)]
#[expect(clippy::expect_used, reason = "Fine in tests")]
mod tests {
  #![allow(clippy::unwrap_used, reason = "Tests can unwrap")]

  use ndg_commonmark::{
    IncludedFile,
    MarkdownResult,
    syntax::validate_syntax_queries_path,
  };
  use ndg_config::sidebar::{SidebarConfig, SidebarTocConfig, TitleMatch};
  use tempfile::TempDir;

  use super::*;

  fn read_cache(
    cache_dir: &Path,
    source: &Path,
    base_dir: &Path,
    source_digest: &str,
    processor_digest: &str,
  ) -> Option<MarkdownCacheEntry> {
    super::read_cache(
      cache_dir,
      source,
      base_dir,
      source_digest,
      processor_digest,
      &DependencyDigests::default(),
    )
  }

  #[test]
  fn cache_rejects_changed_inputs() {
    let temp = TempDir::new().unwrap();
    let base = temp.path().join("docs");
    let cache = temp.path().join("cache");
    let source = base.join("page.md");
    let include = base.join("part.md");
    fs::create_dir_all(&base).unwrap();
    fs::write(&source, "# Page").unwrap();
    fs::write(&include, "included v1").unwrap();

    let result = MarkdownResult {
      html:           String::new(),
      headers:        Vec::new(),
      title:          None,
      included_files: vec![IncludedFile {
        path:          "part.md".to_string(),
        custom_output: None,
      }],
    };
    let source_digest = digest("# Page");
    write_cache(
      &cache,
      &source,
      &base,
      &source_digest,
      "processor-a",
      &result,
      None,
    );

    assert!(
      read_cache(&cache, &source, &base, &source_digest, "processor-a")
        .is_some(),
      "unchanged inputs should reuse the cache"
    );
    assert!(
      read_cache(&cache, &source, &base, &digest("# Changed"), "processor-a")
        .is_none(),
      "changed Markdown should invalidate the cache"
    );

    fs::write(&include, "included v2").unwrap();
    assert!(
      read_cache(&cache, &source, &base, &source_digest, "processor-a")
        .is_none(),
      "changed includes should invalidate the cache"
    );

    fs::write(&include, "included v1").unwrap();
    assert!(
      read_cache(&cache, &source, &base, &source_digest, "processor-b")
        .is_none(),
      "changed processor options should invalidate the cache"
    );
  }

  #[test]
  fn cache_rejects_a_dependency_that_appears() {
    let temp = TempDir::new().unwrap();
    let base = temp.path().join("docs");
    let cache = temp.path().join("cache");
    let source = base.join("page.md");
    fs::create_dir_all(&base).unwrap();

    let result = MarkdownResult {
      html:           String::new(),
      headers:        Vec::new(),
      title:          None,
      included_files: vec![IncludedFile {
        path:          "missing.md".to_string(),
        custom_output: None,
      }],
    };
    let source_digest = digest("# Page");
    write_cache(
      &cache,
      &source,
      &base,
      &source_digest,
      "processor",
      &result,
      None,
    );

    assert!(
      read_cache(&cache, &source, &base, &source_digest, "processor").is_some()
    );
    fs::write(base.join("missing.md"), "now available").unwrap();
    assert!(
      read_cache(&cache, &source, &base, &source_digest, "processor").is_none(),
      "creating a previously missing include should invalidate the cache"
    );
  }

  #[test]
  fn cache_rejects_entries_from_previous_schema() {
    let temp = TempDir::new().unwrap();
    let base = temp.path().join("docs");
    let cache = temp.path().join("cache");
    let source = base.join("page.md");
    fs::create_dir_all(&base).unwrap();

    let result = MarkdownResult {
      html:           String::new(),
      headers:        Vec::new(),
      title:          None,
      included_files: Vec::new(),
    };
    let source_digest = digest("# Page");
    write_cache(
      &cache,
      &source,
      &base,
      &source_digest,
      "processor",
      &result,
      None,
    );

    let path = cache_path(&cache, &source);
    let mut entry: serde_json::Value =
      serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    entry["schema"] = serde_json::json!(MARKDOWN_CACHE_SCHEMA - 1);
    fs::write(&path, serde_json::to_vec(&entry).unwrap()).unwrap();

    assert!(
      read_cache(&cache, &source, &base, &source_digest, "processor").is_none(),
      "entries from the previous schema must be re-rendered"
    );
  }

  #[test]
  fn processor_digest_tracks_highlighting_backend() {
    let processor =
      create_processor(&Config::default(), None).expect("create processor");
    let version = env!("CARGO_PKG_VERSION");
    let plain = processor_digest_for_build(&processor, version, None);
    let giallo =
      processor_digest_for_build(&processor, version, Some("Giallo"));
    let syntastica =
      processor_digest_for_build(&processor, version, Some("Syntastica"));

    assert_ne!(plain, giallo);
    assert_ne!(plain, syntastica);
    assert_ne!(giallo, syntastica);
  }

  #[test]
  fn processor_digest_tracks_query_files() {
    let temp = TempDir::new().unwrap();
    if validate_syntax_queries_path(temp.path()).is_err() {
      return;
    }
    let rust_queries = temp.path().join("rust");
    fs::create_dir(&rust_queries).unwrap();
    let highlights = rust_queries.join("highlights.scm");
    fs::write(&highlights, "(integer_literal) @number").unwrap();
    let config = Config {
      syntax_queries_path: Some(temp.path().to_path_buf()),
      ..Config::default()
    };
    let processor = create_processor(&config, None).unwrap();
    assert_eq!(processor.syntax_highlighting_backend(), Some("Syntastica"));
    let before = processor_digest(&processor);

    fs::write(&highlights, "(integer_literal) @constant").unwrap();

    assert_ne!(
      before,
      processor_digest(&processor),
      "changed syntax queries should invalidate the cache"
    );
  }

  #[test]
  fn processor_digest_tracks_ndg_version() {
    let processor =
      create_processor(&Config::default(), None).expect("create processor");

    assert_ne!(
      processor_digest_for_build(&processor, "2.9.0", None),
      processor_digest_for_build(&processor, "2.10.0", None),
      "upgrading NDG should invalidate the cache"
    );
  }

  #[test]
  fn create_processor_rejects_invalid_manpage_url_mappings() {
    let temp = TempDir::new().expect("create tempdir");
    let mappings = temp.path().join("manpage-urls.json");
    fs::write(&mappings, "{").expect("write invalid mappings");
    let config = Config {
      manpage_urls_path: Some(mappings),
      ..Config::default()
    };

    assert!(create_processor(&config, None).is_err());
  }

  fn duplicate_result() -> MarkdownResult {
    MarkdownResult {
      html:           "<h3 id=\"inputs\">Inputs</h3><h3 \
                       id=\"inputs\">Inputs</h3>"
        .to_string(),
      headers:        vec![
        Header {
          text:  "Inputs".to_string(),
          level: 3,
          id:    "inputs".to_string(),
        },
        Header {
          text:  "Inputs".to_string(),
          level: 3,
          id:    "inputs".to_string(),
        },
      ],
      title:          None,
      included_files: Vec::new(),
    }
  }

  fn config_with_toc_exclude(policy: DuplicateAnchorPolicy) -> Config {
    use ndg_config::anchor::AnchorConfig;
    let mut sidebar = SidebarConfig {
      toc: SidebarTocConfig {
        exclude: vec![TitleMatch {
          regex: Some("^(Inputs|Type|Examples)$".to_string()),
          ..Default::default()
        }],
      },
      ..Default::default()
    };
    sidebar.validate().unwrap();
    Config {
      sidebar: Some(sidebar),
      anchor: Some(AnchorConfig {
        on_duplicate: policy,
        ..Default::default()
      }),
      ..Config::default()
    }
  }

  #[test]
  fn toc_excluded_duplicates_fail_with_error_policy() {
    let config = config_with_toc_exclude(DuplicateAnchorPolicy::Error);
    let mut result = duplicate_result();
    assert!(
      apply_anchor_policy(&config, Path::new("page.md"), &mut result).is_err()
    );
  }

  #[test]
  fn deduplicate_policy_makes_anchors_unique() {
    let config = config_with_toc_exclude(DuplicateAnchorPolicy::Deduplicate);
    let mut result = duplicate_result();
    apply_anchor_policy(&config, Path::new("page.md"), &mut result).unwrap();
    assert_eq!(result.headers[0].id, "inputs");
    assert_eq!(result.headers[1].id, "inputs-1");
    assert!(result.html.contains("id=\"inputs-1\""));
  }

  #[test]
  fn warn_policy_keeps_duplicates() {
    let config = config_with_toc_exclude(DuplicateAnchorPolicy::Warn);
    let mut result = duplicate_result();
    apply_anchor_policy(&config, Path::new("page.md"), &mut result).unwrap();
    assert_eq!(result.headers[1].id, "inputs");
  }

  /// Replicates <https://github.com/feel-co/ndg/issues/272#issuecomment-5476940549>:
  /// repeated `Inputs`/`Type`/`Examples` sections must fail by default even
  /// when excluded from the TOC, and follow explicit duplicate policies.
  #[test]
  fn issue_272_duplicate_sections_end_to_end() {
    use ndg_config::anchor::AnchorConfig;

    const DOC: &str = "# Module\n\n### Inputs\n\nFirst.\n\n### \
                       Type\n\nSecond.\n\n### Examples\n\nThird.\n\n### \
                       Inputs\n\nFourth.\n\n### Type\n\nFifth.\n\n### \
                       Examples\n\nSixth.\n";

    fn run(
      policy: Option<DuplicateAnchorPolicy>,
      exclude: bool,
    ) -> Result<usize> {
      let temp = TempDir::new().unwrap();
      let input = temp.path().join("docs");
      fs::create_dir_all(&input).unwrap();
      fs::write(input.join("module-schema.md"), DOC).unwrap();
      let mut config = Config {
        input_dir: Some(input),
        anchor: policy.map(|on_duplicate| {
          AnchorConfig {
            on_duplicate,
            ..Default::default()
          }
        }),
        ..Config::default()
      };
      if exclude {
        let mut sidebar = SidebarConfig {
          toc: SidebarTocConfig {
            exclude: vec![TitleMatch {
              regex: Some("^(Inputs|Type|Examples)$".to_string()),
              ..Default::default()
            }],
          },
          ..Default::default()
        };
        sidebar.validate().unwrap();
        config.sidebar = Some(sidebar);
      }
      process_markdown_files(&mut config, None)
        .map(|pages| pages.iter().map(|page| page.headers.len()).sum())
    }

    assert!(run(None, false).is_err(), "duplicates must fail by default");
    assert!(
      run(None, true).is_err(),
      "TOC exclusions do not alter anchors"
    );
    assert!(run(Some(DuplicateAnchorPolicy::Warn), true).is_ok());
    let pages = {
      let temp = TempDir::new().unwrap();
      let input = temp.path().join("docs");
      fs::create_dir_all(&input).unwrap();
      fs::write(input.join("module-schema.md"), DOC).unwrap();
      let mut config = Config {
        input_dir: Some(input),
        anchor: Some(AnchorConfig {
          on_duplicate: DuplicateAnchorPolicy::Deduplicate,
          ..Default::default()
        }),
        ..Config::default()
      };
      process_markdown_files(&mut config, None).unwrap()
    };
    let ids: Vec<&str> = pages[0]
      .headers
      .iter()
      .map(|header| header.id.as_str())
      .collect();
    assert_eq!(ids, vec![
      "module",
      "inputs",
      "type",
      "examples",
      "inputs-1",
      "type-1",
      "examples-1"
    ]);
    validate_rendered_anchor_ids(&pages[0].headers, &pages[0].html_content)
      .unwrap();
  }

  #[test]
  fn deduplicate_keeps_toc_links_in_sync_with_rendered_ids_and_cache() {
    let temp = TempDir::new().unwrap();
    let input = temp.path().join("docs");
    fs::create_dir_all(&input).unwrap();
    fs::write(
      input.join("page.md"),
      "<span id=\"inputs\"></span>\n\n## Inputs\n\n## Inputs\n\n## Reserved \
       {#inputs-1}\n",
    )
    .unwrap();
    let mut config =
      config_with_toc_exclude(DuplicateAnchorPolicy::Deduplicate);
    config.input_dir = Some(input);
    let cache = temp.path().join("cache");

    for _ in 0..2 {
      let pages =
        process_markdown_files_with_cache(&mut config, None, &cache).unwrap();
      let page = &pages[0];
      assert_eq!(
        page
          .headers
          .iter()
          .map(|header| header.id.as_str())
          .collect::<Vec<_>>(),
        ["inputs-2", "inputs-3", "inputs-1"]
      );
      for id in ["inputs-2", "inputs-3", "inputs-1"] {
        assert!(page.html_content.contains(&format!("id=\"{id}\"")));
      }
      validate_rendered_anchor_ids(&page.headers, &page.html_content).unwrap();
    }
  }
}
