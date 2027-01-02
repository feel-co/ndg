//! NDG's command-line arguments and defaults.
//!
//! With no subcommand, NDG generates HTML, manpage, and PDF outputs.
//! Manpage and PDF outputs require module options.

use std::path::PathBuf;

use log::LevelFilter;
use pound::{Parse, ValueEnum};

/// NDG: Not a Docs Generator
#[derive(Parse, Debug)]
#[pound(name = "ndg")]
pub struct Cli {
  /// Subcommand to execute (see [`Commands`])
  #[pound(subcommand)]
  pub command: Option<Commands>,

  /// Increase logging verbosity (-v for warnings, -vv for info, -vvv for
  /// debug; four or more for trace).
  #[pound(short, long, count, global, conflicts_with = quiet)]
  verbose: u8,

  /// Suppress logging.
  #[pound(short, long, count, global)]
  quiet: u8,

  /// Configuration file (TOML or JSON). Repeat to merge files in order, with
  /// later files overriding earlier ones.
  #[pound(short = 'c', long = "config-file")]
  pub config_files: Vec<PathBuf>,

  /// Override a configuration value with `KEY=VALUE`. Repeat for more values.
  #[pound(long = "config")]
  pub config_overrides: Vec<String>,
}

/// All supported subcommands for the ndg CLI.
#[derive(Parse, Debug)]
#[expect(
  clippy::large_enum_variant,
  reason = "Subcommand fields are kept inline for the derived parser"
)]
pub enum Commands {
  /// Initialize a new NDG configuration file
  Init {
    /// Path to create the configuration file at
    #[pound(short, long, default = "ndg.toml")]
    output: PathBuf,

    /// Format of the configuration file.
    #[pound(short = 'F', long, default = ConfigFormat::Toml)]
    format: ConfigFormat,

    /// Force overwrite if file already exists
    #[pound(short, long)]
    force: bool,
  },

  /// Export default templates to a directory for customization.
  Export {
    /// Output directory for template files.
    #[pound(short, long, default = "templates")]
    output_dir: PathBuf,

    /// Whether to overwrite existing files.
    #[pound(long)]
    force: bool,

    /// Specific templates to export (e.g., html, css, js). If not specified,
    /// exports all.
    #[pound(short, long)]
    templates: Vec<String>,
  },

  /// Process documentation and generate HTML.
  Html {
    /// Path to the directory containing markdown files.
    #[pound(short, long)]
    input_dir: Option<PathBuf>,

    /// Output directory for generated documentation.
    #[pound(short, long, alias = "dest-dir")]
    output_dir: Option<PathBuf>,

    /// Number of threads to use for parallel processing.
    #[pound(short = 'p', long = "jobs")]
    jobs: Option<usize>,

    /// Path to custom template file.
    #[pound(short, long)]
    template: Option<PathBuf>,

    /// Path to directory containing template files. Templates override
    /// built-in ones (default.html, options.html, etc.)
    #[pound(long = "template-dir")]
    template_dir: Option<PathBuf>,

    /// Path to custom stylesheet (can be specified multiple times)
    #[pound(short, long)]
    stylesheet: Vec<PathBuf>,

    /// Path to custom JavaScript file (can be specified multiple times)
    #[pound(long)]
    script: Vec<PathBuf>,

    /// Title of the documentation. Will be used in various components via
    /// the templating options.
    #[pound(short = 'T', long)]
    title: Option<String>,

    /// Footer text for the documentation.
    #[pound(short = 'f', long)]
    footer: Option<String>,

    /// Path to a JSON file containing module options in the same format
    /// expected by nixos-render-docs.
    #[pound(short = 'j', long)]
    module_options: Option<PathBuf>,

    /// Include only module options whose names start with this prefix.
    #[pound(long = "options-filter-prefix")]
    option_filter_prefix: Option<String>,

    /// Include only module options whose type contains this text.
    #[pound(long = "options-filter-type")]
    option_filter_type: Option<String>,

    /// Include only module options whose name or description contains this
    /// text.
    #[pound(long = "options-filter-search")]
    option_filter_search: Option<String>,

    /// Include only module options that define a default value.
    #[pound(long = "options-filter-has-default")]
    options_has_default: bool,

    /// Include only module options that have a non-empty description.
    #[pound(long = "options-filter-has-description")]
    options_has_description: bool,

    /// Hide module options marked internal or invisible.
    #[pound(long = "options-filter-hide-internal")]
    options_hide_internal: bool,

    /// Path to manpage URL mappings JSON file.
    #[pound(long = "manpage-urls")]
    manpage_urls: Option<PathBuf>,

    /// Whether to enable syntax highlighting for code blocks.
    #[pound(long = "highlight-code")]
    highlight_code: bool,

    /// GitHub revision for linking to source files.
    #[pound(long)]
    revision: Option<String>,

    /// Serve the generated documentation locally after building it once.
    #[cfg(feature = "serve")]
    #[pound(long = "serve")]
    serve: bool,

    /// Serve locally and reload the preview after successful rebuilds.
    #[cfg(feature = "serve")]
    #[pound(long)]
    watch: bool,

    /// Port for the local server (`--serve` or `--watch`).
    #[cfg(feature = "serve")]
    #[pound(long = "serve-port", default = "3000")]
    serve_port: u16,

    /// Open the generated documentation in the default browser.
    #[pound(long = "open")]
    open: bool,
  },

  /// Check configuration and documentation sources without writing output.
  ///
  /// Exit with status 1 when the report contains errors.
  /// Warnings alone do not fail the check.
  Diagnose {
    /// Print diagnostics as JSON.
    #[pound(long)]
    json: bool,
  },

  /// Generate manpage from options.
  #[pound(alias = "manpage")]
  Man {
    /// Path to a JSON file containing module options.
    #[pound(short = 'j', long)]
    module_options: PathBuf,

    /// Output file for the generated manpage
    #[pound(short, long)]
    output_file: Option<PathBuf>,

    /// Header text to include at the beginning of the manpage
    #[pound(short = 'H', long)]
    header: Option<String>,

    /// Footer text to include at the end of the manpage
    #[pound(short = 'F', long)]
    footer: Option<String>,

    /// Title for the manpage
    #[pound(short = 'T', long)]
    title: Option<String>,

    /// Section number for the manpage
    #[pound(short = 's', long, default = "5")]
    section: u8,
  },

  /// Generate PDF from options.
  Pdf {
    /// Path to a JSON file containing module options.
    #[pound(short = 'j', long)]
    module_options: PathBuf,

    /// Output file for the generated PDF.
    #[pound(short, long)]
    output_file: Option<PathBuf>,

    /// Header text to include at the beginning of the document.
    #[pound(short = 'H', long)]
    header: Option<String>,

    /// Footer text to include at the end of the document.
    #[pound(short = 'F', long)]
    footer: Option<String>,

    /// Title for the PDF document.
    #[pound(short = 'T', long)]
    title: Option<String>,
  },
}

/// Formats accepted by `ndg init`.
#[derive(Clone, Copy, Debug, ValueEnum)]
pub enum ConfigFormat {
  Toml,
  Json,
}

impl ConfigFormat {
  /// Return the format name used by the configuration writer.
  #[must_use]
  pub const fn as_str(self) -> &'static str {
    match self {
      Self::Toml => "toml",
      Self::Json => "json",
    }
  }
}

impl Cli {
  /// Convert counted verbosity flags into a logging filter.
  #[must_use]
  pub const fn log_level_filter(&self) -> LevelFilter {
    match (self.quiet, self.verbose) {
      (1.., _) => LevelFilter::Off,
      (0, 0) => LevelFilter::Error,
      (0, 1) => LevelFilter::Warn,
      (0, 2) => LevelFilter::Info,
      (0, 3) => LevelFilter::Debug,
      (0, _) => LevelFilter::Trace,
    }
  }

  /// Parse command line arguments into a [`Cli`] struct.
  #[must_use]
  pub fn parse_args() -> Self {
    Self::parse()
  }
}

#[cfg(test)]
mod tests {
  use pound::{Error, ErrorKind};

  use super::*;

  #[test]
  fn test_cli_preserves_config_order_and_html_alias() -> Result<(), Error> {
    let cli = Cli::try_parse_from([
      "-c",
      "base.toml",
      "--config-file=local.json",
      "--config",
      "jobs=1",
      "--config=jobs=2",
      "html",
      "--dest-dir",
      "site",
      "-s",
      "base.css",
      "--stylesheet=local.css",
      "-p2",
    ])?;
    assert_eq!(cli.config_files, [
      PathBuf::from("base.toml"),
      PathBuf::from("local.json")
    ]);
    assert_eq!(cli.config_overrides, ["jobs=1", "jobs=2"]);
    assert!(matches!(cli.command, Some(Commands::Html {
      output_dir: Some(output), stylesheet, jobs: Some(2), ..
    }) if output.as_os_str() == "site" && stylesheet == [PathBuf::from("base.css"), PathBuf::from("local.css")]));
    Ok(())
  }

  #[test]
  fn test_cli_preserves_implicit_mode_and_logging_levels() -> Result<(), Error>
  {
    for (args, expected) in [
      ([].as_slice(), LevelFilter::Error),
      (["-v"].as_slice(), LevelFilter::Warn),
      (["-vv"].as_slice(), LevelFilter::Info),
      (["-vvv"].as_slice(), LevelFilter::Debug),
      (["-vvv", "--verbose"].as_slice(), LevelFilter::Trace),
      (["--quiet"].as_slice(), LevelFilter::Off),
    ] {
      let cli = Cli::try_parse_from(args.iter().copied())?;
      assert!(cli.command.is_none());
      assert_eq!(cli.log_level_filter(), expected);
    }
    assert!(matches!(
      Cli::try_parse_from(["-qv"]),
      Err(Error {
        kind: ErrorKind::Conflict { .. },
        ..
      })
    ));
    Ok(())
  }

  #[test]
  fn test_cli_accepts_logging_flags_after_subcommand() -> Result<(), Error> {
    for (args, expected) in [
      (["html", "-v"].as_slice(), LevelFilter::Warn),
      (["html", "-vv", "--open"].as_slice(), LevelFilter::Info),
      (["init", "--verbose"].as_slice(), LevelFilter::Warn),
      (["diagnose", "-q"].as_slice(), LevelFilter::Off),
      (
        ["pdf", "-j", "options.json", "--quiet"].as_slice(),
        LevelFilter::Off,
      ),
    ] {
      let cli = Cli::try_parse_from(args.iter().copied())?;
      assert!(cli.command.is_some());
      assert_eq!(cli.log_level_filter(), expected, "{args:?}");
    }
    for args in [["html", "-v", "-q"], ["-v", "html", "-q"]] {
      assert!(
        matches!(
          Cli::try_parse_from(args),
          Err(Error {
            kind: ErrorKind::Conflict { .. },
            ..
          })
        ),
        "{args:?}"
      );
    }
    Ok(())
  }

  #[test]
  fn test_cli_preserves_required_options_and_defaults() -> Result<(), Error> {
    let cli = Cli::try_parse_from(["manpage", "-j", "options.json"])?;
    assert!(matches!(
      cli.command,
      Some(Commands::Man { section: 5, .. })
    ));
    assert!(Cli::try_parse_from(["pdf"]).is_err());
    let cli = Cli::try_parse_from(["init"])?;
    assert!(
      matches!(cli.command, Some(Commands::Init { output, format: ConfigFormat::Toml, force: false }) if output.as_os_str() == "ndg.toml")
    );
    assert!(Cli::try_parse_from(["init", "-F", "yaml"]).is_err());
    Ok(())
  }
}
