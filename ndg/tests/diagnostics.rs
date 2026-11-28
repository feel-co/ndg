#![expect(
  clippy::expect_used,
  clippy::disallowed_methods,
  reason = "Run the diagnostics CLI in each test"
)]
use std::{
  fs,
  mem::take,
  path::Path,
  process::{Command, Output},
};

use serde_json::Value;
use tempfile::tempdir;

fn diagnose(root: &Path, args: &[&str]) -> Output {
  Command::new(env!("CARGO_BIN_EXE_ndg"))
    .current_dir(root)
    .args(args)
    .output()
    .expect("run ndg diagnose")
}

fn reports(output: &Output) -> Vec<Value> {
  let mut report: Value =
    serde_json::from_slice(&output.stdout).expect("JSON report");
  take(
    report["diagnostics"]
      .as_array_mut()
      .expect("diagnostic array"),
  )
}

#[test]
fn test_diagnose_invalid_frontmatter_reports_each_file_without_writes() {
  let temp = tempdir().expect("temp directory");
  let root = temp.path();
  fs::create_dir(root.join("docs")).expect("docs directory");
  fs::write(
    root.join("ndg.toml"),
    "input_dir = 'docs'\noutput_dir = 'out'\n",
  )
  .expect("config");
  let sources = ["docs/broken.md", "docs/other.md"];
  fs::write(
    root.join(sources[0]),
    "+++\r\ntitle = 42\r\n+++\r\n# Page\r\n",
  )
  .expect("first page");
  fs::write(root.join(sources[1]), "+++\ntoc = 'yes'\n+++\n# Other\n")
    .expect("second page");

  let text = diagnose(root, &["diagnose"]);
  assert_eq!(text.status.code(), Some(1));
  let text = String::from_utf8(text.stdout).expect("text report");
  let json = diagnose(root, &["diagnose", "--json"]);
  assert_eq!(json.status.code(), Some(1));
  let reports = reports(&json);
  for path in sources {
    assert!(text.contains(&format!("{path}:2:")), "{text}");
    let issue = reports
      .iter()
      .find(|issue| issue["path"] == path)
      .expect("report for each page");
    assert_eq!(issue["code"], "frontmatter.invalid");
    assert_eq!(issue["line"], 2);
    assert!(issue["column"].as_u64().is_some_and(|column| column > 0));
  }
  assert!(!root.join("out").exists());
  assert!(!root.join(".ndg-cache").exists());
}

#[test]
fn test_diagnose_reports_path_origins_after_layering_and_overrides() {
  let temp = tempdir().expect("temp directory");
  let root = temp.path();
  fs::write(
    root.join("base.toml"),
    "input_dir = 'original'\nscript_paths = ['first.js']\n",
  )
  .expect("base config");
  fs::write(
    root.join("site.toml"),
    "template_dir = 'missing-templates'\nscript_paths = ['second.js', \
     'third.js']\n",
  )
  .expect("site config");
  let output = diagnose(root, &[
    "-c",
    "base.toml",
    "-c",
    "site.toml",
    "--config",
    "input_dir = missing-docs",
    "diagnose",
    "--json",
  ]);
  assert_eq!(output.status.code(), Some(1));
  let reports = reports(&output);
  for (item, origin) in [
    ("missing-docs", "<command line>"),
    ("missing-templates", "site.toml"),
    ("first.js", "base.toml"),
    ("second.js", "site.toml"),
    ("third.js", "site.toml"),
  ] {
    assert!(
      reports.iter().any(|issue| {
        issue["code"] == "path.invalid"
          && issue["path"] == origin
          && issue["message"]
            .as_str()
            .is_some_and(|message| message.contains(item))
      }),
      "missing {item} from {origin}: {reports:?}"
    );
  }
}

#[test]
fn test_diagnose_duplicate_anchors_respect_project_policy() {
  let temp = tempdir().expect("temp directory");
  let root = temp.path();
  fs::create_dir(root.join("docs")).expect("docs directory");
  fs::write(
    root.join("docs/index.md"),
    "# Guide\n\n## Inputs\n\nOne.\n\n## Inputs\n\nTwo.\n",
  )
  .expect("Markdown page");
  for (policy, severity, status) in [
    ("error", Some("error"), 1),
    ("warn", Some("warning"), 0),
    ("deduplicate", None, 0),
  ] {
    fs::write(
      root.join("ndg.toml"),
      format!("input_dir = 'docs'\n[anchor]\non_duplicate = '{policy}'\n"),
    )
    .expect("config");
    let output = diagnose(root, &["diagnose", "--json"]);
    assert_eq!(output.status.code(), Some(status));
    let reports = reports(&output);
    if let Some(severity) = severity {
      let issue = reports
        .iter()
        .find(|issue| issue["code"] == "anchor.duplicate")
        .expect("duplicate anchor diagnostic");
      assert_eq!(issue["severity"], severity);
      assert_eq!(issue["path"], "docs/index.md");
      assert!(issue["line"].is_null());
    } else {
      assert!(reports.is_empty(), "{reports:?}");
    }
  }
}

#[test]
fn test_link_validation_resolves_published_pages_and_assets() {
  let temp = tempdir().expect("project directory");
  let root = temp.path();
  fs::create_dir_all(root.join("docs/nested")).expect("nested docs");
  fs::create_dir(root.join("static")).expect("static assets");
  fs::write(root.join("static/diagram.svg"), "<svg/>").expect("asset");
  fs::write(
    root.join("ndg.toml"),
    "input_dir = 'docs'\noutput_dir = 'site'\nassets_dir = \
     'static'\npretty_urls = true\nlink_validation = 'error'\n",
  )
  .expect("config");
  fs::write(
    root.join("docs/index.md"),
    "# Home\n\n[Guide](nested/guide.md#details)\n",
  )
  .expect("home");
  fs::write(
    root.join("docs/nested/guide.md"),
    "# Guide\n\n## Details\n\n[Home][home]\n\n[Home \
     route](/)\n\n![Diagram](../assets/diagram.svg)\n\n<img \
     srcset=\"data:image/png;base64,AAAA 1x, ../assets/diagram.svg \
     2x\">\n\n[home]: ../index.md?from=guide#home\n",
  )
  .expect("guide");
  let check = diagnose(root, &["diagnose", "--json"]);
  assert!(check.status.success(), "{:?}", reports(&check));
  assert!(!root.join("site").exists());
  assert!(!root.join(".ndg-cache").exists());
  let build = diagnose(root, &["html"]);
  assert!(
    build.status.success(),
    "{}",
    String::from_utf8_lossy(&build.stderr)
  );
  let html =
    fs::read_to_string(root.join("site/index.html")).expect("published home");
  assert!(html.contains("nested/guide/#details"), "{html}");
}

#[test]
fn test_link_validation_reports_referring_locations_and_modes() {
  let temp = tempdir().expect("project directory");
  let root = temp.path();
  fs::create_dir(root.join("docs")).expect("docs directory");
  fs::write(
    root.join("ndg.toml"),
    "input_dir = 'docs'\noutput_dir = 'site'\n",
  )
  .expect("config");
  fs::write(
    root.join("docs/index.md"),
    "+++\ntitle = 'Home'\n+++\n# \
     Home\n\n[Missing](missing.md)\n\n[Anchor](index.md#absent)\n\n![Asset](/\
     assets/missing.svg)\n\n[Escape](../escape.md)\n\n[Ambiguous](#shared)\n",
  )
  .expect("home");
  for file in ["a", "b"] {
    fs::write(root.join(format!("docs/{file}.md")), "# Shared\n")
      .expect("page");
  }
  let off = diagnose(root, &["diagnose", "--json"]);
  assert!(off.status.success());
  assert_eq!(reports(&off), Vec::<Value>::new());
  for (mode, severity, exit) in [("warn", "warning", 0), ("error", "error", 1)]
  {
    let flag = format!("link_validation={mode}");
    let result = diagnose(root, &["--config", &flag, "diagnose", "--json"]);
    assert_eq!(result.status.code(), Some(exit));
    let issues = reports(&result);
    assert_eq!(issues.len(), 5, "{issues:?}");
    for (line, code) in [
      (6, "link.missing"),
      (8, "link.anchor"),
      (10, "link.missing"),
      (12, "link.invalid"),
      (14, "link.ambiguous"),
    ] {
      assert!(
        issues.iter().any(|issue| {
          issue["path"] == "docs/index.md"
            && issue["line"] == line
            && issue["column"] == 1
            && issue["severity"] == severity
            && issue["code"] == code
        }),
        "{issues:?}"
      );
    }
    assert!(!root.join("site").exists());
  }
  let build = diagnose(root, &["--config", "link_validation=error", "html"]);
  assert_eq!(build.status.code(), Some(1));
  assert!(!root.join("site").exists());
  let build = diagnose(root, &["--config", "link_validation=warn", "html"]);
  assert!(build.status.success());
  assert!(root.join("site/index.html").is_file());
}

#[cfg(any(feature = "commonmark-ndg", feature = "commonmark-nixpkgs"))]
#[test]
fn test_link_validation_distinguishes_inline_and_published_includes() {
  let temp = tempdir().expect("project directory");
  let root = temp.path();
  fs::create_dir_all(root.join("docs/parts")).expect("docs directory");
  fs::write(
    root.join("ndg.toml"),
    "input_dir = 'docs'\nlink_validation = 'error'\n",
  )
  .expect("config");
  fs::write(
    root.join("docs/index.md"),
    "# Home\n\n```{=include=}\nparts/inline.md\n```\n\n```{=include=} \
     html:into-file=extra.html\nparts/standalone.md\n```\n\n[Inline \
     file](parts/inline.md)\n\n[Inline heading](#inline)\n\n[Separate \
     output](extra.html#standalone)\n",
  )
  .expect("home");
  fs::write(
    root.join("docs/parts/inline.md"),
    "# Inline\n\n[Broken](missing.md)\n",
  )
  .expect("inline source");
  fs::write(root.join("docs/parts/standalone.md"), "# Standalone\n")
    .expect("published source");
  let result = diagnose(root, &["diagnose", "--json"]);
  assert_eq!(result.status.code(), Some(1));
  let issues = reports(&result);
  assert_eq!(issues.len(), 2, "{issues:?}");
  for (path, line) in [("docs/index.md", 11), ("docs/parts/inline.md", 3)] {
    assert!(
      issues.iter().any(|issue| {
        issue["code"] == "link.missing"
          && issue["path"] == path
          && issue["line"] == line
      }),
      "{issues:?}"
    );
  }
}
