//! Generate shell completions and manual pages for NDG distributions.

use std::{
  fs,
  io::{self, Write},
  path::{Path, PathBuf},
  process::ExitCode,
};

use caress::{Shell, man};
use misstep::{Result, ResultExt};
use ndg::cli::Cli;
use pound::Parse;

/// Build and development tasks for NDG.
#[derive(Parse)]
#[pound(name = "xtask")]
struct Xtask {
  #[pound(subcommand)]
  command: Commands,
}

#[derive(Parse)]
enum Commands {
  /// Build distribution artifacts for the NDG CLI.
  Dist {
    /// Output directory for generated files.
    #[pound(short, long, default = "dist")]
    output_dir: PathBuf,

    /// Only generate shell completions.
    #[pound(long, conflicts_with = manpage_only)]
    completions_only: bool,

    /// Only generate manual pages.
    #[pound(long)]
    manpage_only: bool,
  },
}

fn main() -> ExitCode {
  match run() {
    Ok(()) => ExitCode::SUCCESS,
    Err(error) => {
      let _ = writeln!(io::stderr().lock(), "{error:?}");
      ExitCode::FAILURE
    },
  }
}

fn run() -> Result<()> {
  let xtask = Xtask::parse();

  match xtask.command {
    Commands::Dist {
      output_dir,
      completions_only,
      manpage_only,
    } => {
      if !manpage_only {
        generate_completions(&output_dir)?;
      }
      if !completions_only {
        generate_manpage(&output_dir)?;
      }
    },
  }

  Ok(())
}

/// Generate shell completions for various shells.
fn generate_completions(output_dir: &Path) -> Result<()> {
  let completions_dir = output_dir.join("completions");
  fs::create_dir_all(&completions_dir)?;
  for (shell, file) in [
    (Shell::Bash, "ndg.bash"),
    (Shell::Zsh, "_ndg"),
    (Shell::Fish, "ndg.fish"),
    (Shell::PowerShell, "_ndg.ps1"),
  ] {
    fs::write(completions_dir.join(file), shell.script(Cli::SPEC.name))?;
  }
  writeln!(
    io::stdout().lock(),
    "Shell completions generated in {}",
    completions_dir.display()
  )?;
  Ok(())
}

/// Generate manual pages from the same command specification the CLI parses.
fn generate_manpage(output_dir: &Path) -> Result<()> {
  let man_dir = output_dir.join("man");
  fs::create_dir_all(&man_dir)?;
  // Use a fixed date so packaging does not depend on the build clock.
  for page in man::pages(Cli::SPEC, "December 4, 2026") {
    let path = man_dir.join(page.file_name());
    fs::write(&path, page.content).with_context(|| {
      format!("Failed to write manpage at {}", path.display())
    })?;
  }
  writeln!(
    io::stdout().lock(),
    "Manpage generated in {}",
    man_dir.display()
  )?;
  Ok(())
}
