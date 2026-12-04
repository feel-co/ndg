//! Generate PDF reference manuals from Nix module options.

mod content;
mod layout;

use std::{
  fs,
  path::{Path, PathBuf},
};

use content::{Block, Inline, parse_markdown_blocks};
use layout::render_pdf;
use misstep::{Result, ResultExt};
use ndg_utils::options::{
  DocumentationText,
  DocumentedValue,
  compare_option_locs,
  read_options_json,
};

/// Write a PDF reference manual from a Nix module options JSON file.
///
/// The title defaults to `Module Options`. If `output_path` is `None`, the
/// title determines the filename in the current directory. The optional
/// header and footer are Markdown; the title is plain text.
///
/// # Example
///
/// ```no_run
/// use std::path::Path;
///
/// ndg_pdf::generate_pdf(
///   Path::new("options.json"),
///   Some(Path::new("reference.pdf")),
///   Some("Project Options"),
///   None,
///   None,
/// )?;
/// # Ok::<(), misstep::Report>(())
/// ```
///
/// # Errors
///
/// Returns an error if the options file cannot be read or parsed, or if the
/// output file cannot be written.
pub fn generate_pdf(
  options_path: &Path,
  output_path: Option<&Path>,
  title: Option<&str>,
  header: Option<&str>,
  footer: Option<&str>,
) -> Result<()> {
  let options_data = read_options_json(options_path)?;

  let document_title = title.unwrap_or("Module Options");
  let output_file = output_path.map_or_else(
    || {
      let safe_title = document_title
        .to_lowercase()
        .replace(|ch: char| !ch.is_alphanumeric(), "-");
      PathBuf::from(format!("{safe_title}.pdf"))
    },
    Path::to_path_buf,
  );

  let mut entries: Vec<_> = options_data
    .into_iter()
    .filter(|(_, option)| !option.is_hidden())
    .collect();
  entries.sort_unstable_by(|(name_a, option_a), (name_b, option_b)| {
    compare_option_locs(&option_a.loc, &option_b.loc)
      .then_with(|| name_a.cmp(name_b))
  });

  let mut blocks = vec![Block::Heading {
    level:   1,
    content: vec![Inline::Text(document_title.to_owned())],
  }];

  if let Some(header_text) = header {
    blocks.extend(parse_markdown_blocks(header_text));
  }

  for (name, option_data) in entries {
    blocks.push(Block::Heading {
      level:   2,
      content: vec![Inline::Text(name)],
    });

    if let Some(description) = option_data
      .description
      .as_ref()
      .map(DocumentationText::text)
    {
      push_labeled_blocks(
        &mut blocks,
        "Description",
        parse_markdown_blocks(description),
      );
    }

    push_labeled_blocks(
      &mut blocks,
      "Type",
      parse_markdown_blocks(&option_data.type_name),
    );

    if let Some(default) = option_data.default.as_ref() {
      push_labeled_blocks(
        &mut blocks,
        "Default",
        documented_value_blocks(default),
      );
    }

    if let Some(example) = option_data.example.as_ref() {
      push_labeled_blocks(
        &mut blocks,
        "Example",
        documented_value_blocks(example),
      );
    }
  }

  if let Some(footer_text) = footer {
    blocks.extend(parse_markdown_blocks(footer_text));
  }

  let pdf_bytes = render_pdf(&blocks);
  fs::write(&output_file, pdf_bytes).with_context(|| {
    format!("Failed to write PDF to {}", output_file.display())
  })?;

  Ok(())
}

fn push_labeled_blocks(blocks: &mut Vec<Block>, label: &str, body: Vec<Block>) {
  blocks.push(Block::Heading {
    level:   3,
    content: vec![Inline::Text(format!("{label}:"))],
  });
  blocks.extend(body);
}

fn documented_value_blocks(value: &DocumentedValue) -> Vec<Block> {
  match value {
    DocumentedValue::LiteralExpression { text } => {
      vec![Block::FencedCode(text.clone())]
    },
    DocumentedValue::LiteralMarkdown { text } => parse_markdown_blocks(text),
  }
}
