use std::{fs, path::Path};

use log::info;
use misstep::{Result, ResultExt, bail};
use ndg_config::Config;
use ndg_nixdoc::NixDocEntry;
use ndg_utils::{html::page_file, write_legacy_redirect};

use crate::{libdoc, search, template};

/// Nonempty library documentation ready to render.
pub struct PreparedNixdoc(Vec<NixDocEntry>);

/// Extract library documentation before planning output paths.
///
/// Returns `None` when there are no documented entries.
///
/// # Errors
///
/// Returns an error if all configured inputs fail to load.
pub fn prepare_nixdoc(config: &Config) -> Result<Option<PreparedNixdoc>> {
  if config.nixdoc_inputs.is_empty() {
    info!("No nixdoc inputs configured, skipping lib generation");
    return Ok(None);
  }

  info!("Processing nixdoc inputs...");
  let mut all_entries: Vec<NixDocEntry> = Vec::new();
  let mut error_count = 0usize;

  for input in &config.nixdoc_inputs {
    let result = if input.is_dir() {
      ndg_nixdoc::extract_from_dir(input)
    } else {
      ndg_nixdoc::extract_from_file(input)
    };
    match result {
      Ok(entries) => all_entries.extend(entries),
      Err(e) => {
        log::warn!("Failed to extract nixdoc from {}: {e}", input.display());
        error_count += 1;
      },
    }
  }

  if error_count > 0 && error_count == config.nixdoc_inputs.len() {
    bail!(
      "All {} nixdoc input(s) failed to parse",
      config.nixdoc_inputs.len()
    );
  }

  if all_entries.is_empty() {
    log::warn!("No nixdoc entries found in configured inputs");
    return Ok(None);
  }

  Ok(Some(PreparedNixdoc(all_entries)))
}

impl PreparedNixdoc {
  /// Return the rendered anchor ID of each entry on `lib.html`.
  pub fn link_anchors(&self) -> impl Iterator<Item = String> + '_ {
    self
      .0
      .iter()
      .map(|entry| libdoc::entry_id(&entry.attr_path))
  }

  /// Write the library reference and retain its rendered HTML for indexing.
  ///
  /// # Errors
  ///
  /// Returns an error on template rendering or output I/O failure.
  pub fn write(self, config: &Config) -> Result<search::ProcessedDocument> {
    let page = libdoc::LibDocPage::new(&self.0, &config.revision);
    let entries_html = page.entries_html();
    let toc_html = page.toc_html();
    let lib_html = template::render_lib(config, &entries_html, &toc_html)
      .context("Failed to render lib page")?;

    let logical_path = Path::new("lib.html");
    let lib_path = config
      .output_dir
      .join(page_file(logical_path, config.pretty_urls));
    if let Some(parent) = lib_path.parent() {
      fs::create_dir_all(parent).with_context(|| {
        format!("Failed to create lib directory: {}", parent.display())
      })?;
    }
    fs::write(&lib_path, &lib_html).with_context(|| {
      format!("Failed to write lib.html to {}", lib_path.display())
    })?;
    write_legacy_redirect(config, logical_path)?;

    info!("Generated lib.html with {} entries", self.0.len());

    Ok(search::ProcessedDocument {
      source_path:  logical_path.to_path_buf(),
      html_content: lib_html,
      headers:      vec![],
      title:        Some(format!("{} Library Reference", config.title)),
      html_path:    String::from("lib.html"),
    })
  }
}
