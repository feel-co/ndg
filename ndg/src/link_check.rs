//! Check Markdown references against the pages and assets a build publishes.

use std::{
  fs,
  io,
  iter::once,
  path::{Path, PathBuf},
};

use misstep::{Result, ResultExt, bail};
use ndg::{
  html::options::OptionsSnapshot,
  utils::{
    assets::visit_asset_destinations,
    markdown::ProcessedMarkdown,
    parse_page_frontmatter,
    process_markdown_files,
  },
};
use ndg_commonmark::source_references;
use ndg_config::{Config, config::LinkValidation};
use rustc_hash::FxHashSet;

#[cfg(feature = "nixdoc")]
use crate::{PreparedNixdoc, prepare_nixdoc};
use crate::{
  diagnostics::{Diagnostic, Severity, write_diagnostic},
  generated_pages,
  link_validation::{Site, anchors},
};

pub fn diagnose(config: &mut Config) -> Result<Vec<Diagnostic>> {
  let markdown = process_markdown_files(config, None)?;
  let options = config
    .module_options
    .as_deref()
    .map(|path| OptionsSnapshot::read(config, path))
    .transpose()?;
  #[cfg(feature = "nixdoc")]
  let (has_nixdoc, nixdoc_anchors) = {
    let nixdoc = prepare_nixdoc(config)?;
    (
      nixdoc.is_some(),
      nixdoc
        .iter()
        .flat_map(PreparedNixdoc::link_anchors)
        .collect(),
    )
  };
  #[cfg(not(feature = "nixdoc"))]
  let (has_nixdoc, nixdoc_anchors) = (false, Vec::new());
  let routes = generated_pages(config, &markdown, options.as_ref(), has_nixdoc);
  collect_links(config, &markdown, &routes, options.as_ref(), nixdoc_anchors)
}

pub fn validate_build(
  config: &Config,
  markdown: &[ProcessedMarkdown],
  routes: &[PathBuf],
  options: Option<&OptionsSnapshot>,
  nixdoc_anchors: Vec<String>,
) -> Result<()> {
  let issues =
    collect_links(config, markdown, routes, options, nixdoc_anchors)?;
  let mut output = io::stderr().lock();
  for issue in &issues {
    write_diagnostic(&mut output, issue)?;
  }
  if issues.iter().any(Diagnostic::is_error) {
    bail!("Local link validation failed");
  }
  Ok(())
}

fn collect_links(
  config: &Config,
  markdown: &[ProcessedMarkdown],
  routes: &[PathBuf],
  options: Option<&OptionsSnapshot>,
  nixdoc_anchors: Vec<String>,
) -> Result<Vec<Diagnostic>> {
  let mut site = Site::default();
  let pages = || markdown.iter().filter(|page| !page.is_included);
  let severity = if config.link_validation == LinkValidation::Warn {
    Severity::Warning
  } else {
    Severity::Error
  };
  let mut issues = Vec::new();
  for page in pages() {
    let logical = Path::new(&page.output_path);
    let ids = anchors(&page.html_content);
    for header in &page.headers {
      if ids.contains(&header.id) {
        site.add_global_anchor(logical, &header.id);
      }
    }
    site.add_page(logical, config.pretty_urls, ids);
    for source in &page.conflicting_sources {
      site.add_page(logical, config.pretty_urls, FxHashSet::default());
      issues.push(Diagnostic::new(
        severity,
        "link.ambiguous",
        format!(
          "Multiple sources produce '{}': {} and {}",
          logical.display(),
          source.display(),
          page.source_path.display()
        ),
        &page.source_path,
      ));
    }
  }
  let mut generated = options
    .map(|options| options.link_anchors(config))
    .unwrap_or_default();
  generated.insert("lib.html", nixdoc_anchors);
  for route in routes {
    let ids = generated
      .remove(route.to_str().unwrap_or_default())
      .unwrap_or_default();
    site.add_page(route, config.pretty_urls, ids.into_iter().collect());
  }
  for chunk in options
    .into_iter()
    .flat_map(|options| options.chunk_paths(config))
  {
    site.add_asset(&chunk);
  }
  if config.is_search_enabled() {
    site.add_asset(Path::new("assets/search-data.json"));
  }
  visit_asset_destinations(config, |path, is_dir| {
    if !is_dir {
      site.add_asset(path);
    }
    Ok(())
  })?;
  for page in pages() {
    for source in once(&page.source_path).chain(&page.inline_sources) {
      if source != &page.source_path
        && source
          .extension()
          .is_some_and(|ext| ext.eq_ignore_ascii_case("json"))
      {
        continue;
      }
      check_source_links(severity, &site, page, source, &mut issues)?;
    }
  }
  Ok(issues)
}

fn check_source_links(
  severity: Severity,
  site: &Site,
  page: &ProcessedMarkdown,
  source: &Path,
  issues: &mut Vec<Diagnostic>,
) -> Result<()> {
  let is_page_source = source == page.source_path;
  let raw = match fs::read_to_string(source) {
    Ok(raw) => raw,
    Err(error)
      if !is_page_source && error.kind() == io::ErrorKind::NotFound =>
    {
      return Ok(());
    },
    Err(error) => {
      return Err(error)
        .with_context(|| {
          format!("Cannot read link source {}", source.display())
        })
        .map_err(Into::into);
    },
  };
  let parsed = is_page_source
    .then(|| parse_page_frontmatter(&raw))
    .and_then(Result::ok);
  let body = parsed
    .as_ref()
    .map_or(raw.as_str(), |(_, body)| body.as_str());
  // References are indexed in the body; report lines in the original file.
  let offset = raw.split('\n').count() - body.split('\n').count();
  let logical = Path::new(&page.output_path);
  for reference in source_references(body) {
    if let Some(problem) = site.check(&reference.url, reference.kind, logical) {
      let mut issue =
        Diagnostic::new(severity, problem.code, problem.message, source);
      issue.location = (Some(reference.line + offset), Some(reference.column));
      issues.push(issue);
    }
  }
  Ok(())
}
