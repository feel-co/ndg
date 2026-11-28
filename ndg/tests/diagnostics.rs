#![expect(
  clippy::expect_used,
  clippy::disallowed_methods,
  reason = "Run the diagnostics CLI in each test"
)]
use std::{
  fs,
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
  let report: Value =
    serde_json::from_slice(&output.stdout).expect("JSON report");
  report["diagnostics"]
    .as_array()
    .expect("diagnostic array")
    .clone()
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
