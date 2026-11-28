use std::{
  fs,
  io::{self, Write},
  path::Path,
  process::ExitCode,
};

use misstep::Result;
use ndg_commonmark::{collect_markdown_files, validate_rendered_anchor_ids};
use ndg_config::{Config, ConfigError, anchor::DuplicateAnchorPolicy};
use serde_json::json;

use crate::cli::Cli;

const COMMAND_LINE: &str = "<command line>";

struct Diagnostic {
  severity: &'static str,
  code:     &'static str,
  message:  String,
  path:     String,
  location: (Option<usize>, Option<usize>),
}

impl Diagnostic {
  fn error(
    code: &'static str,
    message: impl Into<String>,
    path: impl AsRef<Path>,
  ) -> Self {
    Self {
      severity: "error",
      code,
      message: message.into(),
      path: path.as_ref().display().to_string(),
      location: (None, None),
    }
  }
}

pub fn run(cli: &Cli, json_output: bool) -> Result<ExitCode> {
  let mut diagnostics = Vec::new();
  match Config::load_with_path_origins(&cli.config_files, &cli.config_overrides)
  {
    Ok(config) => {
      check_configured_paths(&config, cli, &mut diagnostics);
      if let Some(input_dir) =
        config.input_dir.as_deref().filter(|dir| dir.is_dir())
      {
        check_markdown(input_dir, &config, &mut diagnostics);
      }
    },
    Err(error) => diagnostics.push(config_error_diagnostic(error)),
  }
  print_diagnostics(&diagnostics, json_output)?;
  Ok(
    if diagnostics
      .iter()
      .any(|diagnostic| diagnostic.severity == "error")
    {
      ExitCode::FAILURE
    } else {
      ExitCode::SUCCESS
    },
  )
}

fn config_error_diagnostic(error: ConfigError) -> Diagnostic {
  let message = error.to_string();
  match error {
    ConfigError::Read { path, .. } => {
      Diagnostic::error("config.read", message, path)
    },
    ConfigError::Json { path, source } => {
      let mut issue = Diagnostic::error("config.parse", message, path);
      issue.location = json_location(source.inner());
      issue
    },
    ConfigError::JsonSyntax { path, source } => {
      let mut issue = Diagnostic::error("config.parse", message, path);
      issue.location = json_location(&source);
      issue
    },
    ConfigError::TomlFile { path, source } => {
      let position = source.span().and_then(|span| {
        let text = fs::read_to_string(&path).ok()?;
        let prefix = text.get(..span.start)?;
        Some((
          prefix.split('\n').count(),
          prefix.rsplit('\n').next()?.chars().count() + 1,
        ))
      });
      let mut issue = Diagnostic::error("config.parse", source.message(), path);
      issue.location = position
        .map_or((None, None), |(line, column)| (Some(line), Some(column)));
      issue
    },
    ConfigError::UnsupportedFormat { path }
    | ConfigError::MissingExtension { path } => {
      Diagnostic::error("config.format", message, path)
    },
    ConfigError::Validation { origin, message } => {
      let path = origin
        .strip_prefix("configuration file '")
        .and_then(|origin| origin.strip_suffix('\''))
        .unwrap_or("<merged configuration>");
      Diagnostic::error("config.invalid", message, path)
    },
    ConfigError::Override { .. } => {
      Diagnostic::error("config.override", message, COMMAND_LINE)
    },
    _ => Diagnostic::error("config.invalid", message, "<configuration>"),
  }
}

fn json_location(error: &serde_json::Error) -> (Option<usize>, Option<usize>) {
  (
    (error.line() != 0).then_some(error.line()),
    (error.column() != 0).then_some(error.column()),
  )
}

fn check_configured_paths(
  config: &Config,
  cli: &Cli,
  diagnostics: &mut Vec<Diagnostic>,
) {
  let discovered = cli
    .config_files
    .is_empty()
    .then(Config::find_config_file)
    .flatten();
  let origin = cli
    .config_files
    .last()
    .or(discovered.as_ref())
    .map_or_else(|| Path::new(COMMAND_LINE), |path| path.as_path());
  if config.input_dir.is_none()
    && config.module_options.is_none()
    && config.nixdoc_inputs.is_empty()
  {
    diagnostics.push(Diagnostic::error(
      "config.invalid",
      "Set at least one content source",
      origin,
    ));
  }
  if cfg!(not(feature = "nixdoc")) && !config.nixdoc_inputs.is_empty() {
    diagnostics.push(Diagnostic::error(
      "config.invalid",
      "Nixdoc inputs require the `nixdoc` feature",
      config.path_origin("nixdoc_inputs.0").unwrap_or(origin),
    ));
  }
  for (key, message) in config.configured_path_errors() {
    let path = config.path_origin(&key).unwrap_or_else(|| {
      if cli.config_overrides.iter().any(|value| {
        value
          .split_once('=')
          .is_some_and(|(field, _)| field.trim() == key)
      }) {
        Path::new(COMMAND_LINE)
      } else {
        origin
      }
    });
    diagnostics.push(Diagnostic::error("path.invalid", message, path));
  }
  if let Some((index, message)) = config.script_destination_error() {
    let source = config
      .path_origin(&format!("script_paths.{index}"))
      .unwrap_or(origin);
    diagnostics.push(Diagnostic::error("path.invalid", message, source));
  }
}

fn check_markdown(
  input_dir: &Path,
  config: &Config,
  diagnostics: &mut Vec<Diagnostic>,
) {
  let mut files = collect_markdown_files(input_dir);
  files.sort();
  let processor = match ndg_utils::create_processor(config, None) {
    Ok(processor) => Some(processor),
    Err(error) => {
      if let Some(path) = &config.manpage_urls_path
        && path.is_file()
      {
        diagnostics.push(Diagnostic::error(
          "config.parse",
          format!("{error:?}"),
          path,
        ));
      }
      None
    },
  };
  let policy = config.duplicate_anchor_policy();
  for path in &files {
    let text = match fs::read_to_string(path) {
      Ok(text) => text,
      Err(error) => {
        diagnostics.push(Diagnostic::error(
          "markdown.read",
          error.to_string(),
          path,
        ));
        continue;
      },
    };
    let body = match ndg_utils::parse_page_frontmatter(&text) {
      Ok((_, body)) => body,
      Err(error) => {
        let mut issue =
          Diagnostic::error("frontmatter.invalid", error.message, path);
        issue.location = (error.line, error.column);
        diagnostics.push(issue);
        continue;
      },
    };
    if policy != DuplicateAnchorPolicy::Deduplicate
      && let Some(processor) = &processor
    {
      let rendered = processor
        .clone()
        .with_base_dir(path.parent().unwrap_or(input_dir))
        .render(&body);
      if let Err(error) =
        validate_rendered_anchor_ids(&rendered.headers, &rendered.html)
      {
        for duplicate in error.duplicates {
          let mut issue =
            Diagnostic::error("anchor.duplicate", duplicate.to_string(), path);
          if policy == DuplicateAnchorPolicy::Warn {
            issue.severity = "warning";
          }
          diagnostics.push(issue);
        }
      }
    }
  }
}

fn print_diagnostics(
  diagnostics: &[Diagnostic],
  json_output: bool,
) -> Result<()> {
  let mut stdout = io::stdout().lock();
  if json_output {
    let entries: Vec<_> = diagnostics
      .iter()
      .map(|diagnostic| {
        json!({
          "severity": diagnostic.severity,
          "code": diagnostic.code,
          "message": diagnostic.message,
          "path": diagnostic.path,
          "line": diagnostic.location.0,
          "column": diagnostic.location.1,
        })
      })
      .collect();
    serde_json::to_writer(&mut stdout, &json!({ "diagnostics": entries }))?;
    writeln!(stdout)?;
  } else if diagnostics.is_empty() {
    writeln!(stdout, "No diagnostics found.")?;
  } else {
    for diagnostic in diagnostics {
      write!(stdout, "{}", diagnostic.path)?;
      if let (Some(line), column) = diagnostic.location {
        write!(stdout, ":{line}")?;
        if let Some(column) = column {
          write!(stdout, ":{column}")?;
        }
      }
      writeln!(stdout, ": {}: {}", diagnostic.severity, diagnostic.message)?;
    }
  }
  Ok(())
}
