use std::{
  env::current_dir,
  fs,
  io::{self, Write},
  iter::once,
  path::{Path, PathBuf},
  process::ExitCode,
};

use log::info;
use misstep::{Result, ResultExt, bail, report};
#[cfg(feature = "nixdoc")]
use ndg::html::nixdoc::{PreparedNixdoc, prepare_nixdoc};
use ndg::{
  config,
  html::{
    options::OptionsSnapshot,
    search::{ProcessedDocument, generate_search_index_with_options},
    template,
  },
  manpage,
  pdf,
  utils::{
    self,
    assets::visit_asset_destinations,
    html::page_file,
    markdown::ProcessedMarkdown,
  },
};
use rayon::prelude::*;
use rustc_hash::{FxHashMap, FxHashSet};
#[cfg(feature = "serve")] use tokio::runtime::Runtime;

mod cli;
use cli::{Cli, Commands};
mod diagnostics;
mod link_check;
mod link_validation;
use config::{
  Config,
  config::LinkValidation,
  options::{FilterConfig, OptionsConfig},
};

#[cfg(feature = "nrd")] mod nrd;
#[cfg(feature = "serve")] mod serve;

fn main() -> ExitCode {
  misstep::install_panic_hook();

  match run() {
    Ok(status) => status,
    Err(error) => {
      let _ = writeln!(io::stderr().lock(), "{error:?}");
      ExitCode::FAILURE
    },
  }
}

fn run() -> Result<ExitCode> {
  #[cfg(feature = "nrd")]
  if nrd::invoked_as_nrd() {
    return nrd::run().map(|()| ExitCode::SUCCESS);
  }

  let cli = Cli::parse_args();

  env_logger::Builder::new()
    .filter_level(cli.verbose.log_level_filter())
    .write_style(env_logger::WriteStyle::Always)
    .init();

  let output_mode = output_mode(cli.command.as_ref());

  if let Some(command) = &cli.command {
    match command {
      Commands::Init {
        output,
        format,
        force,
      } => {
        if output.exists() && !force {
          bail!(
            "Configuration file already exists: {}. Use --force to overwrite.",
            output.display()
          );
        }

        if let Some(parent) = output.parent()
          && !parent.exists()
        {
          fs::create_dir_all(parent).with_context(|| {
            format!("Failed to create directory: {}", parent.display())
          })?;
          info!("Created directory: {}", parent.display());
        }

        Config::generate_default_config(format, output).with_context(|| {
          format!(
            "Failed to generate configuration file: {}",
            output.display()
          )
        })?;
        update_gitignore(output)?;

        info!(
          "Configuration file created successfully. Edit it to customize your \
           documentation generation."
        );
        return Ok(ExitCode::SUCCESS);
      },

      Commands::Export {
        output_dir,
        force,
        templates,
      } => {
        Config::export_templates(output_dir, *force, Some(templates.clone()))
          .with_context(|| {
          format!("Failed to export templates to {}", output_dir.display())
        })?;
        return Ok(ExitCode::SUCCESS);
      },

      Commands::Man {
        module_options,
        output_file,
        header,
        footer,
        title,
        section,
      } => {
        return manpage::generate_manpage(
          module_options,
          output_file.as_deref(),
          title.as_deref(),
          header.as_deref(),
          footer.as_deref(),
          *section,
        )
        .map(|()| ExitCode::SUCCESS);
      },

      Commands::Pdf {
        module_options,
        output_file,
        header,
        footer,
        title,
      } => {
        return pdf::generate_pdf(
          module_options,
          output_file.as_deref(),
          title.as_deref(),
          header.as_deref(),
          footer.as_deref(),
        )
        .map(|()| ExitCode::SUCCESS);
      },

      Commands::Diagnose { json } => return diagnostics::run(&cli, *json),

      // HTML and "all outputs" modes are handled below.
      Commands::Html { .. } => {},
    }
  }

  let project_root = project_root(&cli.config_files);
  let mut config = load_config(&cli)?;

  #[cfg(feature = "serve")]
  if config.watch
    && let Some(Commands::Html { serve_port, .. }) = &cli.command
  {
    let port = *serve_port;
    let runtime = Runtime::new()?;
    runtime.block_on(serve::watch_docs(cli, config, &project_root, port))?;
    return Ok(ExitCode::SUCCESS);
  }

  if output_mode.generate_html() {
    generate_documentation(
      &mut config,
      &project_root.join(".ndg-cache/markdown"),
    )?;
  }
  if output_mode.generate_man() {
    generate_man_output(&config)?;
  }
  if output_mode.generate_pdf() {
    generate_pdf_output(&config)?;
  }

  handle_open_flag(cli.command.as_ref(), &config.output_dir);

  // Handle --serve if enabled
  #[cfg(feature = "serve")]
  {
    let output_dir = config.output_dir.clone();
    if let Some(Commands::Html {
      serve: true,
      serve_port,
      ..
    }) = &cli.command
    {
      let runtime = Runtime::new()?;
      runtime.block_on(serve::serve_docs(&output_dir, *serve_port))?;
    }
  }

  Ok(ExitCode::SUCCESS)
}

fn load_config(cli: &Cli) -> Result<Config> {
  let mut config = Config::load(&cli.config_files, &cli.config_overrides)?;
  merge_cli_into_config(&mut config, cli);
  config
    .validate()
    .context("Invalid configuration after applying command-line arguments")?;

  #[cfg(not(feature = "nixdoc"))]
  if !config.nixdoc_inputs.is_empty() {
    bail!(
      "Configuration error: nixdoc inputs require an ndg build with the \
       `nixdoc` feature."
    );
  }

  if config.input_dir.is_none()
    && config.module_options.is_none()
    && config.nixdoc_inputs.is_empty()
  {
    bail!(
      "Configuration error: At least one supported content source must be \
       provided."
    );
  }
  Ok(config)
}

fn update_gitignore(config_path: &Path) -> Result<()> {
  const CACHE_ENTRY: &str = ".ndg-cache/";
  const CACHE_SECTION: &str = "# NDG generated cache\n.ndg-cache/\n";

  let root = config_path
    .parent()
    .filter(|path| !path.as_os_str().is_empty())
    .unwrap_or_else(|| Path::new("."));
  let path = root.join(".gitignore");
  let mut content = if path.exists() {
    fs::read_to_string(&path)
      .with_context(|| format!("Failed to read {}", path.display()))?
  } else {
    String::new()
  };

  if content.lines().any(|line| line.trim() == CACHE_ENTRY) {
    return Ok(());
  }
  if !content.is_empty() {
    if !content.ends_with('\n') {
      content.push('\n');
    }
    content.push('\n');
  }
  content.push_str(CACHE_SECTION);
  Ok(
    fs::write(&path, content)
      .with_context(|| format!("Failed to update {}", path.display()))?,
  )
}

fn project_root(config_files: &[PathBuf]) -> PathBuf {
  config_files
    .first()
    .and_then(|path| path.parent())
    .filter(|path| !path.as_os_str().is_empty())
    .map_or_else(
      || current_dir().unwrap_or_else(|_| PathBuf::from(".")),
      Path::to_path_buf,
    )
}

#[derive(Clone, Copy, Debug)]
enum OutputMode {
  All,
  Html,
  Man,
  Pdf,
}

const fn output_mode(command: Option<&Commands>) -> OutputMode {
  match command {
    None => OutputMode::All,
    Some(
      Commands::Html { .. }
      | Commands::Init { .. }
      | Commands::Export { .. }
      | Commands::Diagnose { .. },
    ) => OutputMode::Html,
    Some(Commands::Man { .. }) => OutputMode::Man,
    Some(Commands::Pdf { .. }) => OutputMode::Pdf,
  }
}

impl OutputMode {
  const fn generate_html(self) -> bool {
    matches!(self, Self::All | Self::Html)
  }

  const fn generate_man(self) -> bool {
    matches!(self, Self::All | Self::Man)
  }

  const fn generate_pdf(self) -> bool {
    matches!(self, Self::All | Self::Pdf)
  }
}

/// Handle the --open flag to open the generated documentation in browser.
fn handle_open_flag(command: Option<&Commands>, output_dir: &Path) {
  let should_open = matches!(command, Some(Commands::Html { open: true, .. }));
  if should_open {
    let index_path = output_dir.join("index.html");
    info!("Opening {} in browser", index_path.display());
    if let Err(e) = open::that(&index_path) {
      log::error!("Failed to open browser: {e}");
    }
  }
}

/// Merge CLI command options into the configuration
fn merge_cli_into_config(config: &mut Config, cli: &Cli) {
  // Handle options from the Html subcommand if present
  if let Some(Commands::Html {
    input_dir,
    output_dir,
    jobs,
    template,
    template_dir,
    stylesheet,
    script,
    title,
    footer,
    module_options,
    option_filter_prefix,
    option_filter_type,
    option_filter_search,
    options_has_default,
    options_has_description,
    options_hide_internal,
    manpage_urls,
    highlight_code,
    revision,
    #[cfg(feature = "serve")]
      serve: _,
    #[cfg(feature = "serve")]
      serve_port: _,
    #[cfg(feature = "serve")]
    watch,
    open: _,
  }) = &cli.command
  {
    #[cfg(feature = "serve")]
    {
      config.watch |= *watch;
    }
    if let Some(input_dir) = input_dir {
      config.input_dir = Some(input_dir.clone());
    }
    if let Some(output_dir) = output_dir {
      config.output_dir.clone_from(output_dir);
    }
    config.jobs = jobs.or(config.jobs);
    if let Some(template) = template {
      config.template_path = Some(template.clone());
    }
    if let Some(template_dir) = template_dir {
      config.template_dir = Some(template_dir.clone());
    }
    if !stylesheet.is_empty() {
      config.stylesheet_paths.extend(stylesheet.iter().cloned());
    }
    if !script.is_empty() {
      config.script_paths.extend(script.iter().cloned());
    }
    if let Some(title) = title {
      config.title.clone_from(title);
    }
    if let Some(footer) = footer {
      config.footer_text.clone_from(footer);
    }
    if let Some(module_options) = module_options {
      config.module_options = Some(module_options.clone());
    }
    if option_filter_prefix.is_some()
      || option_filter_type.is_some()
      || option_filter_search.is_some()
      || *options_has_default
      || *options_has_description
      || *options_hide_internal
    {
      let filter = config
        .options
        .get_or_insert_with(OptionsConfig::default)
        .filter
        .get_or_insert_with(FilterConfig::default);

      if let Some(prefix) = option_filter_prefix {
        filter.prefix = Some(prefix.clone());
      }
      if let Some(type_name) = option_filter_type {
        filter.type_name = Some(type_name.clone());
      }
      if let Some(search) = option_filter_search {
        filter.search = Some(search.clone());
      }
      if *options_has_default {
        filter.has_default = true;
      }
      if *options_has_description {
        filter.has_description = true;
      }
      if *options_hide_internal {
        filter.include_internal = false;
      }
    }
    if let Some(manpage_urls) = manpage_urls {
      config.manpage_urls_path = Some(manpage_urls.clone());
    }
    if *highlight_code {
      config.highlight_code = true;
    }
    if let Some(revision) = revision {
      config.revision.clone_from(revision);
    }
  }
}

fn generate_man_output(config: &Config) -> Result<()> {
  let Some(module_options) = config.module_options.as_deref() else {
    bail!(
      "Configuration error: module options are required for man output. Set \
       'module_options' in config or use 'ndg man -j <options.json>'."
    );
  };

  let output_file = config.output_dir.join("options.5");
  manpage::generate_manpage(
    module_options,
    Some(output_file.as_path()),
    Some(&config.title),
    None,
    Some(&config.footer_text),
    5,
  )
}

fn generate_pdf_output(config: &Config) -> Result<()> {
  let Some(module_options) = config.module_options.as_deref() else {
    bail!(
      "Configuration error: module options are required for PDF output. Set \
       'module_options' in config or use 'ndg pdf -j <options.json>'."
    );
  };

  let output_file = config.output_dir.join("options.pdf");
  pdf::generate_pdf(
    module_options,
    Some(output_file.as_path()),
    Some(&config.title),
    None,
    Some(&config.footer_text),
  )
}

fn has_root_homepage(processed_markdown: &[ProcessedMarkdown]) -> bool {
  processed_markdown
    .iter()
    .any(|item| Path::new(&item.output_path) == Path::new("index.html"))
}

fn generated_pages(
  config: &Config,
  markdown: &[ProcessedMarkdown],
  options: Option<&OptionsSnapshot>,
  has_nixdoc: bool,
) -> Vec<PathBuf> {
  let mut pages =
    options.map_or_else(Vec::new, |options| options.logical_pages(config));
  if config.is_search_enabled() {
    pages.push(PathBuf::from("search.html"));
  }
  if has_nixdoc {
    pages.push(PathBuf::from("lib.html"));
  }
  if !has_root_homepage(markdown)
    && config.generate_fallback_index()
    && (options.is_some() || has_nixdoc || !markdown.is_empty())
  {
    pages.push(PathBuf::from("index.html"));
  }
  pages
}

fn validate_pretty_outputs(
  config: &Config,
  pages: &[PathBuf],
  chunks: impl IntoIterator<Item = PathBuf>,
) -> Result<()> {
  // Page paths carry their logical name; generated asset paths do not.
  let mut destinations = FxHashMap::default();
  for logical in pages {
    utils::output_path(Path::new(""), logical)?;
    let physical = page_file(logical, true);
    for path in once(physical.clone())
      .chain((physical != *logical).then(|| logical.clone()))
    {
      if let Some(Some(previous)) =
        destinations.insert(path.clone(), Some(logical.as_path()))
      {
        bail!(
          "output path collision at '{}': '{}' and '{}'",
          path.display(),
          previous.display(),
          logical.display()
        );
      }
    }
  }
  for path in chunks {
    if let Some(previous) = destinations.insert(path.clone(), None) {
      bail!(
        "output path collision at '{}': '{}' and an options chunk",
        path.display(),
        previous.unwrap_or(&path).display()
      );
    }
  }
  let mut directories = FxHashMap::default();
  for path in destinations.keys() {
    for parent in path.ancestors().skip(1) {
      if destinations.contains_key(parent) {
        bail!(
          "output path collision: '{}' must be both a file and a directory \
           for '{}'",
          parent.display(),
          path.display()
        );
      }
      if directories.insert(parent, path).is_some() {
        break;
      }
    }
  }

  visit_asset_destinations(config, |path, is_dir| {
    if let Some(logical) = destinations.get(path)
      && (is_dir || logical.is_some())
    {
      bail!(
        "output path collision at '{}': '{}' and an asset",
        path.display(),
        logical.unwrap_or(path).display()
      );
    }
    let conflict = path
      .ancestors()
      .skip(1)
      .find(|parent| destinations.contains_key(*parent))
      .map(|parent| (parent, path))
      .or_else(|| {
        if is_dir {
          None
        } else {
          directories.get(path).map(|child| (path, child.as_path()))
        }
      });
    if let Some((parent, child)) = conflict {
      bail!(
        "output path collision: '{}' must be both a file and a directory for \
         '{}'",
        parent.display(),
        child.display()
      );
    }
    Ok(())
  })
}

/// Main documentation generation process
fn generate_documentation(config: &mut Config, cache_dir: &Path) -> Result<()> {
  let pool = rayon::ThreadPoolBuilder::new()
    .num_threads(config.jobs.unwrap_or_else(num_cpus::get))
    .build()?;
  pool.install(|| build_html(config, cache_dir))
}

fn build_html(config: &mut Config, cache_dir: &Path) -> Result<()> {
  info!("Starting documentation generation...");

  // Validate required paths after CLI merge
  if let Some(ref input_dir) = config.input_dir
    && !input_dir.exists()
  {
    bail!("Input directory does not exist: {}", input_dir.display());
  }

  // Validate other paths (module_options, template_path, etc.)
  config
    .validate_paths()
    .map_err(|e| report!("Configuration error: {e}"))?;

  let processor = config
    .input_dir
    .as_ref()
    .map(|_| utils::create_processor(config, None))
    .transpose()?;

  // Process markdown files and collect included files in one pass.
  // As a side effect, this populates config.included_files so that the
  // sidebar navigation can correctly filter out included files.
  info!("Processing markdown files...");
  let mut processed_markdown = utils::process_markdown_files_with_cache(
    config,
    processor.as_ref(),
    cache_dir,
  )?;
  info!("Processed {} markdown files", processed_markdown.len());

  let options = config
    .module_options
    .as_deref()
    .map(|path| OptionsSnapshot::read(config, path))
    .transpose()?;
  #[cfg(feature = "nixdoc")]
  let nixdoc = prepare_nixdoc(config)?;
  #[cfg(not(feature = "nixdoc"))]
  let (has_nixdoc, nixdoc_anchors) = (false, Vec::new());
  #[cfg(feature = "nixdoc")]
  let (has_nixdoc, nixdoc_anchors) = (
    nixdoc.is_some(),
    if config.link_validation == LinkValidation::Off {
      Vec::new()
    } else {
      nixdoc
        .iter()
        .flat_map(PreparedNixdoc::link_anchors)
        .collect()
    },
  );
  let generated =
    if config.pretty_urls || config.link_validation != LinkValidation::Off {
      generated_pages(config, &processed_markdown, options.as_ref(), has_nixdoc)
    } else {
      Vec::new()
    };
  if config.link_validation != LinkValidation::Off {
    link_check::validate_build(
      config,
      &processed_markdown,
      &generated,
      options.as_ref(),
      nixdoc_anchors,
    )?;
  }
  let pretty_pages = if config.pretty_urls {
    let routes: Vec<_> = processed_markdown
      .iter()
      .filter(|page| !page.is_included)
      .map(|page| PathBuf::from(&page.output_path))
      .chain(generated)
      .collect();
    validate_pretty_outputs(
      config,
      &routes,
      options
        .iter()
        .flat_map(|options| options.chunk_paths(config)),
    )?;
    routes.into_iter().collect()
  } else {
    FxHashSet::default()
  };

  let xref_registry = utils::build_anchor_registry(&processed_markdown);
  utils::apply_cross_page_link_rewrites(
    &mut processed_markdown,
    &xref_registry,
  );

  fs::create_dir_all(&config.output_dir)?;
  info!("Output directory: {}", config.output_dir.display());

  // Collect all output directories upfront (sequential, then parallelize
  // writes)
  let output_dirs: FxHashSet<PathBuf> = processed_markdown
    .iter()
    .filter(|item| !item.is_included)
    .map(|item| {
      utils::output_path(
        &config.output_dir,
        &page_file(Path::new(&item.output_path), config.pretty_urls),
      )?
      .parent()
      .map(Path::to_path_buf)
      .ok_or_else(|| report!("output path has no parent: {}", item.output_path))
    })
    .collect::<Result<_>>()?;

  for dir in output_dirs {
    fs::create_dir_all(&dir).with_context(|| {
      format!("Failed to create output directory: {}", dir.display())
    })?;
  }

  // Render templates and write HTML files in parallel
  let render_items: Vec<_> = processed_markdown
    .iter()
    .filter(|item| !item.is_included)
    .collect();

  if !render_items.is_empty() {
    render_items.into_par_iter().try_for_each(|item| {
      template::render_and_write(config, item, &pretty_pages)
    })?;
  }

  // Extract source file paths for later use
  let markdown_files: Vec<PathBuf> = processed_markdown
    .iter()
    .map(|item| item.source_path.clone())
    .collect();

  // Process options if provided
  let options = if let Some(options) = options {
    options.write_html_with_pages(config, &pretty_pages)?;
    config.is_search_enabled().then_some(options)
  } else {
    info!("Module options were not set, skipping options processing");
    None
  };

  #[cfg(feature = "nixdoc")]
  let nixdoc_doc = nixdoc.map(|library| library.write(config)).transpose()?;
  #[cfg(not(feature = "nixdoc"))]
  let nixdoc_doc = None;
  let nixdoc_processed = nixdoc_doc.is_some();

  // Check if we need to create a fallback index.html
  let index_path = config.output_dir.join("index.html");
  let has_homepage = has_root_homepage(&processed_markdown);
  if !index_path.exists()
    && !has_homepage
    && config.generate_fallback_index()
    && (config.module_options.is_some()
      || nixdoc_processed
      || !markdown_files.is_empty())
  {
    info!("Creating fallback index.html");
    let fallback_content =
      utils::create_fallback_index(config, &markdown_files);
    let html = template::render(
      config,
      &fallback_content,
      &config.title,
      &[],
      Path::new("index.html"),
      None,
    )?;
    fs::write(&index_path, html).with_context(|| {
      format!("Failed to write index.html to {}", index_path.display())
    })?;
  }

  // Generate search index if enabled, regardless of whether there are markdown
  // files. Even if there's only an options.html, search can continue to
  // function.
  if config.is_search_enabled() {
    // Filter out included files - they should not appear as standalone entries
    // in search results. Their content is indexed as part of the parent
    // document.
    let searchable_docs: Vec<ProcessedDocument> = processed_markdown
      .iter()
      .filter(|item| !item.is_included)
      .map(|item| {
        ProcessedDocument {
          source_path:  item.source_path.clone(),
          html_content: item.html_content.clone(),
          headers:      item.headers.clone(),
          title:        item.title.clone(),
          html_path:    item.output_path.clone(),
        }
      })
      .chain(nixdoc_doc)
      .collect();

    generate_search_index_with_options(
      config,
      &searchable_docs,
      options.as_ref(),
    )?;
  }

  // Copy assets
  utils::copy_assets(config)?;

  info!(
    "Documentation generated successfully in {}",
    config.output_dir.display()
  );

  Ok(())
}
#[cfg(test)]
mod tests {
  #![allow(clippy::unwrap_used, reason = "Tests can unwrap")]

  use ndg::config::assets::AssetsConfig;
  use tempfile::tempdir;

  use super::*;

  fn processed(output_path: &str) -> ProcessedMarkdown {
    ProcessedMarkdown {
      html_content:        String::new(),
      headers:             Vec::new(),
      title:               None,
      source_path:         PathBuf::from("source.md"),
      output_path:         output_path.to_string(),
      is_included:         false,
      frontmatter:         None,
      inline_sources:      Vec::new(),
      conflicting_sources: Vec::new(),
    }
  }

  #[test]
  fn nested_index_page_is_not_root_homepage() {
    let processed_markdown = vec![processed("hooks/index.html")];

    assert!(!has_root_homepage(&processed_markdown));
  }

  #[test]
  fn root_index_page_is_homepage() {
    let processed_markdown = vec![processed("index.html")];

    assert!(has_root_homepage(&processed_markdown));
  }

  #[test]
  fn pretty_urls_ignore_assets_beyond_copy_depth() {
    let temp = tempdir().unwrap();
    let assets_dir = temp.path().join("custom-assets");
    fs::create_dir_all(assets_dir.join("guide")).unwrap();
    fs::write(assets_dir.join("guide/index.html"), "asset").unwrap();
    let mut config = Config {
      assets_dir: Some(assets_dir),
      assets: Some(AssetsConfig {
        max_depth: Some(1),
        ..AssetsConfig::default()
      }),
      ..Config::default()
    };

    let pages = ["assets/guide.html".into()];
    let limited = validate_pretty_outputs(&config, &pages, []);
    assert!(limited.is_ok(), "{limited:?}");

    config.assets = None;
    let collision = validate_pretty_outputs(&config, &pages, []).unwrap_err();
    assert!(collision.to_string().contains("assets/guide/index.html"));
  }

  #[test]
  fn init_creates_or_updates_gitignore_idempotently() {
    let temp = tempdir().unwrap();
    let new_project = temp.path().join("new");
    fs::create_dir(&new_project).unwrap();
    update_gitignore(&new_project.join("ndg.toml")).unwrap();
    assert_eq!(
      fs::read_to_string(new_project.join(".gitignore")).unwrap(),
      "# NDG generated cache\n.ndg-cache/\n"
    );

    let existing_project = temp.path().join("existing");
    fs::create_dir(&existing_project).unwrap();
    let gitignore = existing_project.join(".gitignore");
    fs::write(&gitignore, "result\n").unwrap();
    let config = existing_project.join("custom.toml");
    update_gitignore(&config).unwrap();
    update_gitignore(&config).unwrap();
    assert_eq!(
      fs::read_to_string(gitignore).unwrap(),
      "result\n\n# NDG generated cache\n.ndg-cache/\n"
    );
    assert_eq!(project_root(&[config]), existing_project);
  }
}
