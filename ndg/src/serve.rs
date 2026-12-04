//! Serve generated HTML locally and publish successful watch rebuilds.

use std::{
  collections::BTreeMap,
  env::current_dir,
  fs,
  io::{self, Write},
  path::{Path, PathBuf},
  sync::{
    Arc,
    atomic::{AtomicU64, Ordering},
    mpsc::{Receiver, RecvTimeoutError, channel},
  },
  time::{Duration, Instant, SystemTime},
};

use axum::{
  Router,
  extract::Request,
  http::{HeaderValue, header::CACHE_CONTROL},
  middleware::{self, Next},
  routing::get,
};
use misstep::{Result, ResultExt, bail, report};
use ndg::{
  cli::{Cli, Commands},
  config::Config,
  html::template::clear_template_caches,
  utils::assets::visit_asset_destinations,
};
use rustc_hash::FxHashSet;
use tempfile::TempDir;
use tokio::{net::TcpListener, sync::RwLock, task::spawn_blocking};
use tower_http::services::ServeDir;
use walkdir::WalkDir;

use crate::{generate_documentation, load_config};

const POLL_INTERVAL: Duration = Duration::from_millis(250);
const REBUILD_DEBOUNCE: Duration = Duration::from_millis(400);
const REVISION_ROUTE: &str = "/__ndg/revision";

/// Serve existing files on the loopback interface without watching inputs.
pub async fn serve_docs(output_dir: &Path, port: u16) -> Result<()> {
  let listener = bind(port).await?;
  writeln!(
    io::stdout().lock(),
    "Starting web server on http://{}\nServing files from: {}",
    listener.local_addr()?,
    output_dir.display()
  )?;
  axum::serve(listener, site(output_dir))
    .await
    .context("Server error")
    .map_err(Into::into)
}

/// Build, serve, and reload the preview when project inputs change.
///
/// A build failure does not replace the last published site.
pub async fn watch_docs(
  cli: Cli,
  config: Config,
  root: &Path,
  port: u16,
) -> Result<()> {
  let listener = bind(port).await?;
  let url = format!("http://{}", listener.local_addr()?);
  let preview = Arc::new(Preview::new(&config.output_dir)?);
  let previous = preview.snapshot(&cli, &config, root)?;
  let staging = preview.stage(&cli, &config, root, 0)?;
  drop(preview.promote(staging, 0)?);

  let revision_preview = Arc::clone(&preview);
  let serving_preview = Arc::clone(&preview);
  let app = site(&preview.output)
    .route(
      REVISION_ROUTE,
      get(move || {
        let revision = revision_preview.revision.load(Ordering::Relaxed);
        async move { revision.to_string() }
      }),
    )
    .layer(middleware::from_fn(move |request: Request, next: Next| {
      let preview = Arc::clone(&serving_preview);
      async move {
        let _guard = preview.publish.read().await;
        let mut response = next.run(request).await;
        response
          .headers_mut()
          .insert(CACHE_CONTROL, HeaderValue::from_static("no-store"));
        response
      }
    }));

  writeln!(io::stdout().lock(), "Watching and serving {url}")?;
  if matches!(cli.command, Some(Commands::Html { open: true, .. }))
    && let Err(error) = open::that(&url)
  {
    log::error!("Failed to open browser: {error}");
  }

  let (stop, running) = channel();
  let root = root.to_path_buf();
  let worker = spawn_blocking(move || {
    preview.watch(&cli, config, &root, previous, &running);
  });
  let result = axum::serve(listener, app).await.context("Server error");
  drop(stop);
  worker.await.context("Preview worker stopped")?;
  result.map_err(Into::into)
}

async fn bind(port: u16) -> Result<TcpListener> {
  TcpListener::bind(("127.0.0.1", port))
    .await
    .with_context(|| {
      format!("Failed to bind local documentation server to port {port}")
    })
    .map_err(Into::into)
}

fn site(output: &Path) -> Router {
  Router::new().fallback_service(ServeDir::new(output))
}

struct Preview {
  output:   PathBuf,
  // Readers must not observe the gap between moving the old site away and
  // installing its replacement.
  publish:  RwLock<()>,
  revision: AtomicU64,
}

impl Preview {
  fn new(configured_output: &Path) -> Result<Self> {
    let filename = configured_output.file_name().ok_or_else(|| {
      report!(
        "Watch mode needs a dedicated output directory: {}",
        configured_output.display()
      )
    })?;
    let parent = configured_output
      .parent()
      .filter(|path| !path.as_os_str().is_empty())
      .unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(parent).with_context(|| {
      format!("Cannot create output parent {}", parent.display())
    })?;
    let output = parent.canonicalize()?.join(filename);
    Ok(Self {
      output,
      publish: RwLock::new(()),
      revision: AtomicU64::new(0),
    })
  }

  fn watch(
    &self,
    cli: &Cli,
    mut config: Config,
    root: &Path,
    mut previous: Snapshot,
    running: &Receiver<()>,
  ) {
    let output_dir = config.output_dir.clone();
    let mut pending_since = None;
    while running.recv_timeout(POLL_INTERVAL) == Err(RecvTimeoutError::Timeout)
    {
      let current = match self.snapshot(cli, &config, root) {
        Ok(snapshot) => snapshot,
        Err(error) => {
          log::error!("Cannot inspect watched inputs: {error:?}");
          continue;
        },
      };
      if current != previous {
        log_changes(&previous, &current);
        previous = current;
        pending_since = Some(Instant::now());
        continue;
      }
      if pending_since.is_none_or(|since| since.elapsed() < REBUILD_DEBOUNCE) {
        continue;
      }
      pending_since = None;
      let result = (|| -> Result<()> {
        let fresh = load_config(cli)?;
        if fresh.output_dir != output_dir {
          bail!("Changing output_dir requires restarting the watch server");
        }
        if input_paths(cli, &fresh).ne(input_paths(cli, &config)) {
          previous = self.snapshot(cli, &fresh, root)?;
        }
        config = fresh;
        let revision = self.revision.load(Ordering::Relaxed).wrapping_add(1);
        let staging = self.stage(cli, &config, root, revision)?;
        let installed = {
          let _guard = self.publish.blocking_write();
          self.promote(staging, revision)
        }?;
        // Remove the old site outside the publication lock.
        drop(installed);
        Ok(())
      })();
      match result {
        Ok(()) => log::info!("Rebuilt documentation; reloading browsers"),
        Err(error) => {
          log::error!(
            "Rebuild failed; serving last successful output: {error:?}"
          );
        },
      }
    }
  }

  fn stage(
    &self,
    cli: &Cli,
    config: &Config,
    root: &Path,
    revision: u64,
  ) -> Result<TempDir> {
    self.check_output(cli, config, root)?;
    let parent = self
      .output
      .parent()
      .ok_or_else(|| report!("Output directory has no parent"))?;
    let staging = tempfile::Builder::new()
      .prefix(".ndg-watch-")
      .tempdir_in(parent)
      .with_context(|| {
        format!("Cannot stage output beside {}", self.output.display())
      })?;
    let mut config = config.clone();
    config.output_dir = staging.path().join("next");
    clear_template_caches();
    generate_documentation(&mut config, &root.join(".ndg-cache/markdown"))?;
    let mut copied_html = FxHashSet::default();
    visit_asset_destinations(&config, |path, is_dir| {
      if !is_dir && path.extension().is_some_and(|ext| ext == "html") {
        copied_html.insert(config.output_dir.join(path));
      }
      Ok(())
    })?;
    // Do not modify HTML assets that were copied verbatim.
    inject_reload(&config.output_dir, revision, &copied_html)?;
    Ok(staging)
  }

  fn check_output(
    &self,
    cli: &Cli,
    config: &Config,
    root: &Path,
  ) -> Result<()> {
    match self.output.symlink_metadata() {
      Ok(metadata) if metadata.is_dir() => {},
      Ok(_) => {
        bail!(
          "Watch output must be a directory, not a file or symlink: {}",
          self.output.display()
        )
      },
      Err(error) if error.kind() == io::ErrorKind::NotFound => {},
      Err(error) => {
        return Err(error)
          .with_context(|| {
            format!("Cannot inspect output {}", self.output.display())
          })
          .map_err(Into::into);
      },
    }
    let cwd = current_dir()?;
    let discovered = cli
      .config_files
      .is_empty()
      .then(Config::find_config_file)
      .flatten();
    for path in [root, cwd.as_path()]
      .into_iter()
      .chain(discovered.as_deref())
      .chain(input_paths(cli, config).map(|(path, _)| path))
    {
      if let Ok(path) = path.canonicalize()
        && path.starts_with(&self.output)
      {
        bail!(
          "Watch output directory {} contains an input: {}",
          self.output.display(),
          path.display()
        );
      }
    }
    if let Some(assets) = &config.assets_dir
      && let Ok(assets) = assets.canonicalize()
      && self.output.starts_with(&assets)
    {
      bail!(
        "Watch output directory {} is inside the assets directory {}",
        self.output.display(),
        assets.display()
      );
    }
    Ok(())
  }

  fn promote(&self, staging: TempDir, revision: u64) -> Result<TempDir> {
    let backup = staging.path().join("previous");
    let replaced = match fs::rename(&self.output, &backup) {
      Ok(()) => true,
      Err(error) if error.kind() == io::ErrorKind::NotFound => false,
      Err(error) => {
        return Err(error)
          .with_context(|| {
            format!("Cannot move previous output {}", self.output.display())
          })
          .map_err(Into::into);
      },
    };
    if let Err(error) = fs::rename(staging.path().join("next"), &self.output) {
      if replaced && let Err(restore_error) = fs::rename(&backup, &self.output)
      {
        let recovery_path = staging.keep();
        let backup = recovery_path.join("previous");
        bail!(
          "Cannot install new output: {error}; cannot restore previous \
           output: {restore_error}. Backup: {}",
          backup.display()
        );
      }
      return Err(error)
        .with_context(|| {
          format!(
            "Cannot install generated output at {}",
            self.output.display()
          )
        })
        .map_err(Into::into);
    }
    self.revision.store(revision, Ordering::Relaxed);
    Ok(staging)
  }

  fn snapshot(
    &self,
    cli: &Cli,
    config: &Config,
    root: &Path,
  ) -> Result<Snapshot> {
    let cache = root.join(".ndg-cache");
    let cache = cache.canonicalize().unwrap_or(cache);
    let mut files = BTreeMap::new();
    let mut scan = |path: &Path, kind, follow_links| {
      collect(
        path,
        kind,
        follow_links,
        &[&self.output, &cache],
        &mut files,
      )
    };
    for (path, kind) in input_paths(cli, config) {
      let follow_links = config.assets_dir.as_deref() == Some(path)
        && config
          .assets
          .as_ref()
          .is_some_and(|assets| assets.follow_symlinks);
      scan(path, kind, follow_links)?;
    }
    if cli.config_files.is_empty()
      && let Some(path) = Config::find_config_file()
    {
      scan(&path, InputKind::Config, false)?;
    }
    for stylesheet in &config.stylesheet_paths {
      if stylesheet.extension().is_some_and(|ext| {
        ext.eq_ignore_ascii_case("scss") || ext.eq_ignore_ascii_case("sass")
      }) && let Some(parent) = stylesheet.parent()
      {
        let parent = if parent.as_os_str().is_empty() {
          Path::new(".")
        } else {
          parent
        };
        scan(parent, InputKind::Sass, false)?;
      }
    }
    Ok(files)
  }
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
enum InputKind {
  Content,
  Sass,
  Asset,
  Template,
  Config,
}

type Snapshot = BTreeMap<PathBuf, (InputKind, SystemTime, u64)>;

fn input_paths<'a>(
  cli: &'a Cli,
  config: &'a Config,
) -> impl Iterator<Item = (&'a Path, InputKind)> {
  config
    .input_dir
    .iter()
    .chain(&config.nixdoc_inputs)
    .chain(&config.module_options)
    .chain(&config.manpage_urls_path)
    .chain(&config.syntax_queries_path)
    .map(|path| (path.as_path(), InputKind::Content))
    .chain(
      config
        .assets_dir
        .iter()
        .chain(&config.script_paths)
        .chain(&config.stylesheet_paths)
        .map(PathBuf::as_path)
        .chain(
          config
            .meta
            .iter()
            .flat_map(|meta| &meta.favicon)
            .map(|entry| entry.href.as_path()),
        )
        .map(|path| (path, InputKind::Asset)),
    )
    .chain(
      config
        .template_dir
        .iter()
        .chain(&config.template_path)
        .map(|path| (path.as_path(), InputKind::Template)),
    )
    .chain(
      cli
        .config_files
        .iter()
        .map(|path| (path.as_path(), InputKind::Config)),
    )
}

fn collect(
  path: &Path,
  kind: InputKind,
  follow_links: bool,
  excluded: &[&Path],
  files: &mut Snapshot,
) -> Result<()> {
  let canonical = match path.canonicalize() {
    Ok(path) => path,
    Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
    Err(error) => {
      return Err(error)
        .with_context(|| {
          format!("Cannot resolve watched path {}", path.display())
        })
        .map_err(Into::into);
    },
  };
  let entries = WalkDir::new(canonical)
    .follow_links(follow_links)
    .into_iter()
    .filter_entry(|entry| {
      let path = entry.path();
      let name = entry.file_name();
      !excluded.iter().any(|excluded| path.starts_with(excluded))
        && !matches!(
          name.to_str(),
          Some(".git" | ".jj" | ".ndg-cache" | "target")
        )
        && !name.to_string_lossy().starts_with(".ndg-watch-")
    });
  for entry in entries {
    let entry = match entry {
      Ok(entry) => entry,
      Err(error)
        if error.loop_ancestor().is_some()
          || error
            .io_error()
            .is_some_and(|io| io.kind() == io::ErrorKind::NotFound) =>
      {
        continue;
      },
      Err(error) => {
        return Err(error)
          .context("Cannot inspect watched inputs")
          .map_err(Into::into);
      },
    };
    #[expect(
      clippy::filetype_is_file,
      reason = "Skip special files and symlinks not followed by the walker"
    )]
    if !entry.file_type().is_file()
      || (kind == InputKind::Sass
        && !entry.path().extension().is_some_and(|ext| {
          ["scss", "sass", "css"]
            .iter()
            .any(|suffix| ext.eq_ignore_ascii_case(suffix))
        }))
    {
      continue;
    }
    if let Some((old_kind, ..)) = files.get_mut(entry.path()) {
      *old_kind = (*old_kind).max(kind);
    } else {
      let metadata = match entry.metadata() {
        Ok(metadata) => metadata,
        Err(error)
          if error
            .io_error()
            .is_some_and(|io| io.kind() == io::ErrorKind::NotFound) =>
        {
          continue;
        },
        Err(error) => {
          return Err(error)
            .context("Cannot inspect watched input")
            .map_err(Into::into);
        },
      };
      files.insert(
        entry.into_path(),
        (kind, metadata.modified()?, metadata.len()),
      );
    }
  }
  Ok(())
}

fn log_changes(previous: &Snapshot, current: &Snapshot) {
  for (path, state @ (kind, ..)) in current {
    if previous.get(path) != Some(state) {
      log::debug!("Changed {kind:?}: {}", path.display());
    }
  }
  for (path, (kind, ..)) in previous {
    if !current.contains_key(path) {
      log::debug!("Removed {kind:?}: {}", path.display());
    }
  }
}

fn inject_reload(
  directory: &Path,
  revision: u64,
  copied_html: &FxHashSet<PathBuf>,
) -> Result<()> {
  for entry in fs::read_dir(directory).with_context(|| {
    format!("Cannot read generated output {}", directory.display())
  })? {
    let entry = entry?;
    let path = entry.path();
    if entry.file_type()?.is_dir() {
      inject_reload(&path, revision, copied_html)?;
    } else if path.extension().is_some_and(|ext| ext == "html")
      && !copied_html.contains(&path)
    {
      let mut file = fs::OpenOptions::new()
        .append(true)
        .open(&path)
        .with_context(|| {
          format!("Cannot open generated HTML {}", path.display())
        })?;
      write!(
        file,
        "<script>setInterval(async()=>{{try{{const r=await \
         fetch('{REVISION_ROUTE}',{{cache:'no-store'}});if(r.ok&&(await \
         r.text())!=='{revision}')location.reload()}}catch{{}}}},750)</script>"
      )
      .with_context(|| {
        format!("Cannot add reload script to {}", path.display())
      })?;
    }
  }
  Ok(())
}

#[cfg(test)]
mod tests {
  use pound::Parse;

  use super::*;

  #[cfg(feature = "syntastica")]
  #[test]
  fn test_watch_detects_highlight_query_changes() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let root = temp.path();
    let queries = root.join("queries");
    let language = queries.join("rust");
    fs::create_dir_all(&language)?;
    let highlights = language.join("highlights.scm");
    let config = Config {
      syntax_queries_path: Some(queries),
      output_dir: root.join("out"),
      ..Config::default()
    };
    let mut cli = Cli::try_parse_from(["html", "--watch"])?;
    let config_path = root.join("ndg.toml");
    fs::write(&config_path, "syntax_queries_path = 'queries'\n")?;
    cli.config_files.push(config_path);
    let preview = Preview::new(&config.output_dir)?;
    let before = preview.snapshot(&cli, &config, root)?;

    fs::write(&highlights, "(integer_literal) @number")?;
    let highlights = highlights.canonicalize()?;
    let after = preview.snapshot(&cli, &config, root)?;

    assert!(!before.contains_key(&highlights));
    assert_eq!(
      after.get(&highlights).map(|(kind, ..)| *kind),
      Some(InputKind::Content)
    );
    Ok(())
  }

  #[test]
  fn test_watch_publishes_edits_but_keeps_output_on_failure() -> Result<()> {
    let root = tempfile::tempdir()?;
    let root = root.path();
    let input = root.join("docs");
    fs::create_dir(&input)?;
    let source = input.join("index.md");
    let template = root.join("default.html");
    fs::write(&source, "# Initial")?;
    fs::write(&template, "<main>{{ content | safe }}</main>")?;
    let config = Config {
      input_dir: Some(input),
      output_dir: root.join("out"),
      template_path: Some(template.clone()),
      jobs: Some(1),
      ..Config::default()
    };
    let cli = Cli::try_parse_from(["html", "--watch"])?;
    let preview = Preview::new(&config.output_dir)?;
    let output = config.output_dir.join("index.html");
    for (revision, title) in [(0, "Initial"), (1, "Updated")] {
      fs::write(&source, format!("# {title}"))?;
      let staged = preview.stage(&cli, &config, root, revision)?;
      drop(preview.promote(staged, revision)?);
      assert!(fs::read_to_string(&output)?.contains(title));
    }

    let good_page = fs::read(&output)?;
    fs::write(&template, "{% definitely_invalid")?;
    assert!(preview.stage(&cli, &config, root, 2).is_err());
    assert_eq!(fs::read(output)?, good_page);
    assert_eq!(preview.revision.load(Ordering::Relaxed), 1);
    Ok(())
  }
}
