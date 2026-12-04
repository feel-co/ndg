#![expect(clippy::expect_used, reason = "Fine in tests")]

use std::fs;

use ndg_pdf::generate_pdf;
use printpdf::{PdfDocument, PdfParseOptions};
use tempfile::tempdir;

fn render_pdf_bytes(options_json: &str) -> Vec<u8> {
  let temp_dir = tempdir().expect("create tempdir");
  let options_path = temp_dir.path().join("options.json");
  let output_path = temp_dir.path().join("options.pdf");

  fs::write(&options_path, options_json).expect("write options.json");

  generate_pdf(
    &options_path,
    Some(output_path.as_path()),
    Some("Module Options"),
    Some("Header with {command}`ndg html` and [docs](https://example.org)."),
    Some("Footer with `inline` content."),
  )
  .expect("generate pdf");

  fs::read(&output_path).expect("read pdf")
}

fn parse_pdf(pdf_bytes: &[u8]) -> PdfDocument {
  let mut warnings = Vec::new();
  PdfDocument::parse(pdf_bytes, &PdfParseOptions::default(), &mut warnings)
    .expect("parse generated pdf")
}

#[test]
fn test_pdf_semantic_markdown_rendering() {
  let options_json = r#"
{
  "hjem.linker": {
    "type": "null or package",
    "description": "Method to use to link files. `{null}` uses `systemd-tmpfiles`. Reference {option}`hjem.<user>.files`. :::{.note}\nThis linker is currently experimental.\n:::\n\n- First bullet\n- Second bullet\n  1. Nested number\n\n```nix\nhjem.linker = null;\n# keep line breaks\n```\n\nSee [upstream docs](https://example.com/docs).",
    "default": {
      "_type": "literalExpression",
      "text": "null"
    },
    "example": {
      "_type": "literalExpression",
      "text": "hjem.linker = pkgs.my-linker;"
    },
    "loc": ["hjem", "linker"]
  }
}
"#;

  let text = parse_pdf(&render_pdf_bytes(options_json))
    .extract_text()
    .into_iter()
    .flatten()
    .collect::<Vec<_>>()
    .join(" ");

  for expected in [
    "hjem.<user>.files",
    "This linker is currently experimental.",
    "Nested number",
    "# keep line breaks",
    "(https://example.com/docs)",
  ] {
    assert!(text.contains(expected), "expected {expected:?} in {text}");
  }
  for markup in ["{option}`", ":::{.note}", "options.html#option-"] {
    assert!(!text.contains(markup), "unexpected {markup:?} in {text}");
  }
}

#[test]
fn test_pdf_stress_with_large_blocks() {
  let long_code = (0..160)
    .map(|n| format!("line-{n:03}: let value = {};", n * 7))
    .collect::<Vec<_>>()
    .join("\n");
  let long_code_json = long_code.replace('\n', "\\n");

  let options_json = format!(
    r#"{{
  "services.massive": {{
    "type": "attrs",
    "loc": ["services", "massive"],
    "description": ":::{{.warning}}\nLong warning block start.\n{}\n:::\n\n```nix\n{}\n```"
  }}
}}"#,
    "A very long paragraph. ".repeat(120),
    long_code_json
  );

  let pdf_bytes = render_pdf_bytes(&options_json);
  let pages = parse_pdf(&pdf_bytes).extract_text();
  let first = pages.first().expect("first page").join(" ");
  let last = pages.last().expect("last page").join(" ");
  assert!(pages.len() > 1, "expected a multipage PDF");
  assert!(first.contains("Module Options"), "first page was lost");
  assert!(last.contains("Footer"), "footer was lost");
  assert!(last.contains("line-159"), "last code line was lost");
  let code_pages = pages
    .iter()
    .filter(|page| page.iter().any(|line| line.contains("line-")))
    .count();
  assert!(code_pages > 1, "long code was not split across pages");
  let text = pages.into_iter().flatten().collect::<Vec<_>>().join(" ");
  for n in 0..160 {
    let line = format!("line-{n:03}");
    assert_eq!(text.matches(&line).count(), 1, "lost or duplicated {line}");
  }
}
