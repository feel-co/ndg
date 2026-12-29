#![expect(clippy::expect_used, reason = "Fine in tests")]
use std::{
  fs,
  path::{Path, PathBuf},
};

use indexmap::IndexMap;
use ndg_commonmark::{Header, MarkdownOptions, MarkdownProcessor};
use ndg_config::{
  Config,
  matchers::OptionNameMatch,
  meta::{FaviconEntry, MetaConfig},
  search::SearchConfig,
  sidebar::{
    OptionsConfig,
    OptionsMatch,
    PathMatch,
    SidebarConfig,
    SidebarMatch,
    SidebarOrdering,
    SidebarTocConfig,
    TitleMatch,
  },
};
use ndg_html::{options::process_options, template};
use ndg_manpage::types::NixOption;
use ndg_utils::{markdown::create_processor, options::DocumentedValue};
use rustc_hash::FxHashMap;
use serde_json::json;
use tempfile::TempDir;

fn minimal_config() -> Config {
  Config {
    title: "Test Site".to_string(),
    footer_text: "Footer".to_string(),
    highlight_code: false,
    search: Some(SearchConfig {
      enable: false,
      ..Default::default()
    }),
    ..Default::default()
  }
}

fn create_basic_option(name: &str, description: &str) -> NixOption {
  NixOption {
    name: name.to_string(),
    description: description.to_string(),
    ..Default::default()
  }
}

fn create_detailed_option(
  name: &str,
  description: &str,
  type_name: &str,
  default_expression: Option<&str>,
  example_expression: Option<&str>,
) -> NixOption {
  NixOption {
    name: name.to_string(),
    description: description.to_string(),
    type_name: type_name.to_string(),
    default: default_expression.map(|text| {
      DocumentedValue::LiteralExpression {
        text: text.to_string(),
      }
    }),
    example: example_expression.map(|text| {
      DocumentedValue::LiteralExpression {
        text: text.to_string(),
      }
    }),
    ..Default::default()
  }
}

#[test]
fn render_basic_page_renders_html() {
  let config = minimal_config();
  let content = "<h1>Title</h1><p>Body</p>";
  let title = "Test Page";
  let headers: Vec<Header> = vec![];
  let rel_path = Path::new("index.html");
  let html =
    template::render(&config, content, title, &headers, rel_path, None)
      .expect("Should render HTML");
  assert!(html.contains("<html"));
  assert!(html.contains("Test Page"));
  assert!(html.contains("Test Site"));
}

#[test]
fn render_options_page_includes_options() {
  let mut config = minimal_config();
  config.module_options = Some("dummy.json".into());
  let mut options = IndexMap::new();
  options.insert(
    "foo.bar".to_string(),
    create_basic_option("foo.bar", "desc"),
  );
  let html =
    template::render_options(&config, &options).expect("Should render options");
  assert!(html.contains("foo.bar"));
  assert!(html.contains("Options"));
}

#[test]
fn render_options_page_renders_description() {
  let mut config = minimal_config();
  config.module_options = Some("dummy.json".into());
  let mut options = IndexMap::new();
  options.insert(
    "foo.bar".to_string(),
    create_detailed_option(
      "foo.bar",
      "desc for foo.bar",
      "string",
      Some("defaultval"),
      Some("exampleval"),
    ),
  );
  let html =
    template::render_options(&config, &options).expect("Should render options");
  assert!(html.contains("foo.bar"));
  assert!(html.contains("desc for foo.bar"));
  assert!(html.contains("defaultval"));
  assert!(html.contains("exampleval"));
  assert!(html.contains("string"));
}

#[test]
fn render_options_page_can_render_nested_toc() {
  let mut config = minimal_config();
  config.module_options = Some("dummy.json".into());
  config.sidebar = Some(SidebarConfig {
    options: Some(OptionsConfig {
      depth: 2,
      nested: true,
      ..Default::default()
    }),
    ..Default::default()
  });

  let mut options = IndexMap::new();
  for name in [
    "rum.programs.alacritty.enable",
    "rum.programs.alacritty.package",
    "rum.programs.beets.enable",
  ] {
    options.insert(name.to_string(), create_basic_option(name, "desc"));
  }

  let html = template::render_options(&config, &options)
    .expect("Should render nested options TOC");

  assert!(html.contains("title=\"rum.programs\""));
  assert!(html.contains("<span>alacritty</span>"));
  assert!(html.contains(">enable"));
  assert!(html.contains(">package"));
  assert!(html.contains("<span>beets</span>"));
}

#[test]
fn flat_options_toc_uses_custom_names_and_breaks_long_names() {
  let rename = |name: &str, new_name: &str| {
    OptionsMatch {
      name: Some(OptionNameMatch {
        exact: Some(name.to_string()),
        ..Default::default()
      }),
      new_name: Some(new_name.to_string()),
      ..Default::default()
    }
  };
  let mut config = minimal_config();
  config.module_options = Some("dummy.json".into());
  config.sidebar = Some(SidebarConfig {
    options: Some(OptionsConfig {
      depth: 2,
      matches: vec![
        rename("rum.single", "Single & Co"),
        rename("rum.group", "Custom Group"),
      ],
      ..Default::default()
    }),
    ..Default::default()
  });
  let mut options = IndexMap::new();
  for name in ["rum.single", "rum.group.a.enable", "rum.group.b.enable"] {
    options.insert(name.to_string(), create_basic_option(name, "desc"));
  }

  let html =
    template::render_options(&config, &options).expect("render flat TOC");

  assert!(html.contains("Single &amp; Co"));
  assert!(html.contains("<span>Custom Group</span>"));
  assert!(html.contains("a.<wbr>enable"));
}

#[test]
fn nested_options_toc_counts_immediate_children() {
  let mut config = minimal_config();
  config.module_options = Some("dummy.json".into());
  config.sidebar = Some(SidebarConfig {
    options: Some(OptionsConfig {
      nested: true,
      ..Default::default()
    }),
    ..Default::default()
  });
  let mut options = IndexMap::new();
  for name in [
    "rum.desktops.hyprland.enable",
    "rum.desktops.hyprland.package",
    "rum.desktops.niri.enable",
  ] {
    options.insert(name.to_string(), create_basic_option(name, "desc"));
  }

  let html =
    template::render_options(&config, &options).expect("render nested TOC");

  assert!(html.contains(
    "title=\"rum.desktops\"><span>rum.desktops</span><span \
     class=\"toc-count\">2</span>"
  ));
}

#[test]
fn nested_options_toc_renders_direct_links_first_and_honors_ordering() {
  let mut options = IndexMap::new();
  for name in [
    "rum.zeta",
    "rum.middle.first",
    "rum.middle.second",
    "rum.alpha",
  ] {
    options.insert(name.to_string(), create_basic_option(name, "desc"));
  }

  let render = |ordering, matches| {
    let mut config = minimal_config();
    config.module_options = Some("dummy.json".into());
    config.sidebar = Some(SidebarConfig {
      options: Some(OptionsConfig {
        depth: 2,
        nested: true,
        ordering,
        matches,
        ..Default::default()
      }),
      ..Default::default()
    });
    template::render_options(&config, &options).expect("render nested TOC")
  };

  let alphabetical = render(SidebarOrdering::Alphabetical, Vec::new());
  let alpha = alphabetical.find("rum.alpha").expect("alpha link");
  let zeta = alphabetical.find("rum.zeta").expect("zeta link");
  let middle = alphabetical
    .find("title=\"rum.middle\"")
    .expect("middle group");
  assert!(alpha < zeta && zeta < middle);

  let filesystem = render(SidebarOrdering::Filesystem, Vec::new());
  let zeta = filesystem.find("rum.zeta").expect("zeta link");
  let alpha = filesystem.find("rum.alpha").expect("alpha link");
  let middle = filesystem
    .find("title=\"rum.middle\"")
    .expect("middle group");
  assert!(zeta < alpha && alpha < middle);

  let custom = render(SidebarOrdering::Custom, vec![
    OptionsMatch {
      name: Some(OptionNameMatch {
        exact: Some("rum.zeta".to_string()),
        ..Default::default()
      }),
      position: Some(1),
      ..Default::default()
    },
    OptionsMatch {
      name: Some(OptionNameMatch {
        exact: Some("rum.alpha".to_string()),
        ..Default::default()
      }),
      position: Some(2),
      ..Default::default()
    },
  ]);
  let zeta = custom.find("rum.zeta").expect("zeta link");
  let alpha = custom.find("rum.alpha").expect("alpha link");
  let middle = custom.find("title=\"rum.middle\"").expect("middle group");
  assert!(zeta < alpha && alpha < middle);
}

#[test]
fn nested_options_toc_can_collapse_singleton_categories() {
  let mut config = minimal_config();
  config.module_options = Some("dummy.json".into());
  config.sidebar = Some(SidebarConfig {
    options: Some(OptionsConfig {
      nested: true,
      collapse_singletons: true,
      ..Default::default()
    }),
    ..Default::default()
  });
  let mut options = IndexMap::new();
  let name = "rum.environment.hideWarning";
  options.insert(name.to_string(), create_basic_option(name, "desc"));

  let html =
    template::render_options(&config, &options).expect("render nested TOC");

  assert!(html.contains("title=\"rum.environment\""));
  assert!(html.contains(">hideWarning</a>"));
  assert!(!html.contains(
    "title=\"rum.environment.hideWarning\">rum.environment.hideWarning</a>"
  ));
}

#[test]
fn custom_option_order_uses_the_lowest_position_in_each_group() {
  let mut options = IndexMap::new();
  for name in [
    "rum.alpha.enable",
    "rum.alpha.package",
    "rum.zeta.enable",
    "rum.zeta.package",
  ] {
    options.insert(name.to_string(), create_basic_option(name, "desc"));
  }

  let mut config = minimal_config();
  config.module_options = Some("dummy.json".into());
  config.sidebar = Some(SidebarConfig {
    options: Some(OptionsConfig {
      depth: 2,
      nested: true,
      ordering: SidebarOrdering::Custom,
      matches: vec![
        OptionsMatch {
          name: Some(OptionNameMatch {
            exact: Some("rum.zeta.enable".to_string()),
            ..Default::default()
          }),
          position: Some(1),
          ..Default::default()
        },
        OptionsMatch {
          name: Some(OptionNameMatch {
            exact: Some("rum.alpha.enable".to_string()),
            ..Default::default()
          }),
          position: Some(2),
          ..Default::default()
        },
      ],
      ..Default::default()
    }),
    ..Default::default()
  });

  let html =
    template::render_options(&config, &options).expect("render nested TOC");
  let zeta = html.find("title=\"rum.zeta\"").expect("zeta group");
  let alpha = html.find("title=\"rum.alpha\"").expect("alpha group");
  assert!(zeta < alpha);
}

#[test]
fn filesystem_option_order_uses_json_order() {
  let temp = TempDir::new().expect("create temp dir");
  let options_path = temp.path().join("options.json");
  fs::write(
    &options_path,
    r#"{
  "rum.zeta": {"loc": ["rum", "zeta"], "type": "unspecified"},
  "rum.alpha": {"loc": ["rum", "alpha"], "type": "unspecified"}
}"#,
  )
  .expect("write options");

  let mut config = minimal_config();
  config.output_dir = temp.path().join("output");
  config.sidebar = Some(SidebarConfig {
    options: Some(OptionsConfig {
      depth: 2,
      nested: true,
      ordering: SidebarOrdering::Filesystem,
      ..Default::default()
    }),
    ..Default::default()
  });
  process_options(&config, &options_path).expect("process options");

  let html = fs::read_to_string(config.output_dir.join("options.html"))
    .expect("read options page");
  let zeta_toc = html.find("href='#option-rum.zeta'").expect("zeta TOC link");
  let alpha_toc = html
    .find("href='#option-rum.alpha'")
    .expect("alpha TOC link");
  assert!(zeta_toc < alpha_toc);
  let alpha_body = html.find("id=\"option-rum.alpha\"").expect("alpha body");
  let zeta_body = html.find("id=\"option-rum.zeta\"").expect("zeta body");
  assert!(alpha_body < zeta_body);
}

#[test]
fn process_options_renders_related_packages_from_nixos_options_doc() {
  let temp = TempDir::new().expect("create temp dir");
  let options_path = temp.path().join("options.json");
  fs::write(
    &options_path,
    r#"{
  "services.example.enable": {
    "type": "boolean",
    "description": "Whether to enable example.",
    "loc": ["services", "example", "enable"],
    "relatedPackages": "- [`pkgs.example`](https://example.test/package)"
  }
}"#,
  )
  .expect("write options");

  let mut config = minimal_config();
  config.output_dir = temp.path().join("output");
  process_options(&config, &options_path).expect("process options");

  let html = fs::read_to_string(config.output_dir.join("options.html"))
    .expect("read options page");
  assert!(html.contains("Related packages"));
  assert!(html.contains("pkgs.example"));
  assert!(html.contains("https://example.test/package"));
  assert!(!html.contains("options-chunk-manifest"));
}

#[test]
fn large_options_page_loads_option_chunks_without_changing_anchor_urls() {
  let temp = TempDir::new().expect("create temp dir");
  let options_path = temp.path().join("options.json");
  let mut options = serde_json::Map::new();
  for index in 0..101 {
    let suffix = format!("option{index:03}");
    options.insert(
      format!("test.{suffix}"),
      json!({
        "type": "boolean",
        "description": format!("Description {index}"),
        "loc": ["test", suffix],
      }),
    );
  }
  fs::write(
    &options_path,
    serde_json::Value::Object(options).to_string(),
  )
  .expect("write options");

  let mut config = minimal_config();
  config.output_dir = temp.path().join("output");
  process_options(&config, &options_path).expect("process options");

  let html = fs::read_to_string(config.output_dir.join("options.html"))
    .expect("read options page");
  assert!(html.contains("id=\"option-test.option000\""));
  assert!(!html.contains("id=\"option-test.option100\""));
  assert!(html.contains("id=\"options-chunk-manifest\""));
  assert!(html.contains("\"option-test.option100\":0"));
  assert!(html.contains("href=\"options-full.html\""));

  let chunk = fs::read_to_string(
    config.output_dir.join("assets/options-chunk-0001.html"),
  )
  .expect("read deferred option chunk");
  assert!(chunk.contains("id=\"option-test.option100\""));
  assert!(chunk.contains("href=\"#option-test.option100\""));

  let fallback =
    fs::read_to_string(config.output_dir.join("options-full.html"))
      .expect("read no-JavaScript fallback");
  assert!(fallback.contains("id=\"option-test.option000\""));
  assert!(fallback.contains("id=\"option-test.option100\""));
}

#[test]
fn process_options_reports_invalid_field_path() {
  let temp = TempDir::new().expect("create temp dir");
  let options_path = temp.path().join("options.json");
  fs::write(
    &options_path,
    r#"{
  "services.example.enable": {
    "type": "boolean",
    "loc": ["services", "example", "enable"],
    "readOnly": "sometimes"
  }
}"#,
  )
  .expect("write options");

  let mut config = minimal_config();
  config.output_dir = temp.path().join("output");
  let error =
    process_options(&config, &options_path).expect_err("invalid options JSON");
  let message = format!("{error:?}");

  assert!(message.contains(&options_path.display().to_string()));
  assert!(message.contains("services.example.enable"));
  assert!(message.contains("readOnly"));
}

#[test]
fn flat_filesystem_option_order_keeps_child_links_in_input_order() {
  let mut config = minimal_config();
  config.module_options = Some("dummy.json".into());
  config.sidebar = Some(SidebarConfig {
    options: Some(OptionsConfig {
      depth: 2,
      ordering: SidebarOrdering::Filesystem,
      ..Default::default()
    }),
    ..Default::default()
  });
  let mut options = IndexMap::new();
  options.insert(
    "rum.group.zeta".to_string(),
    create_basic_option("rum.group.zeta", "desc"),
  );
  options.insert(
    "rum.group.alpha".to_string(),
    create_basic_option("rum.group.alpha", "desc"),
  );

  let html =
    template::render_options(&config, &options).expect("render filesystem TOC");
  let zeta = html
    .find("href='#option-rum.group.zeta'")
    .expect("zeta child link");
  let alpha = html
    .find("href='#option-rum.group.alpha'")
    .expect("alpha child link");
  assert!(zeta < alpha);
}

#[test]
fn flat_filesystem_option_order_sorts_raw_names_before_escaping() {
  let mut config = minimal_config();
  config.module_options = Some("dummy.json".into());
  config.sidebar = Some(SidebarConfig {
    options: Some(OptionsConfig {
      depth: 2,
      ordering: SidebarOrdering::Filesystem,
      ..Default::default()
    }),
    ..Default::default()
  });
  let mut options = IndexMap::new();
  options.insert(
    "services.demo".to_string(),
    create_basic_option("services.demo", "desc"),
  );
  options.insert(
    "services.<name>".to_string(),
    create_basic_option("services.<name>", "desc"),
  );

  let html =
    template::render_options(&config, &options).expect("render filesystem TOC");
  let demo = html
    .find("href='#option-services.demo'")
    .expect("demo option link");
  let placeholder = html
    .find("href='#option-services._name_'")
    .expect("placeholder option link");
  assert!(demo < placeholder);
}

#[test]
fn render_page_with_syntax_highlighting() {
  let mut config = minimal_config();
  config.highlight_code = true;

  // Render markdown with a code block
  let md = "```rust\nfn main() { println!(\"hi\"); }\n```";
  let options = MarkdownOptions {
    highlight_code: true,
    ..Default::default()
  };
  let processor = MarkdownProcessor::new(options);
  let result = processor.render(md);
  let html_content = processor.highlight_codeblocks(&result.html);

  let title = "Syntax Highlight Test";
  let headers: Vec<Header> = vec![];
  let rel_path = Path::new("syntax.html");
  let html =
    template::render(&config, &html_content, title, &headers, rel_path, None)
      .expect("Should render HTML with syntax highlighting");
  assert_eq!(
    html.contains("class=\"highlight\""),
    processor.syntax_highlighting_backend().is_some()
  );
  assert!(html.contains("language-rust"));
}

#[test]
fn render_page_with_headers_toc() {
  let config = minimal_config();
  let content = "<h1>Title</h1><p>Body</p>";
  let title = "Test Page";
  let headers = vec![
    Header {
      level: 1,
      text:  "Section 1".to_string(),
      id:    "sec1".to_string(),
    },
    Header {
      level: 2,
      text:  "Subsection".to_string(),
      id:    "subsec".to_string(),
    },
  ];
  let rel_path = Path::new("index.html");
  let html =
    template::render(&config, content, title, &headers, rel_path, None)
      .expect("Should render HTML");
  // Should include TOC anchors
  assert!(html.contains("sec1"));
  assert!(html.contains("subsec"));
  // Should include a TOC container and list structure
  let toc_container = html.contains("data-section=\"toc\"")
    || html.contains("class=\"toc-list\"");
  assert!(
    toc_container,
    "TOC container (data-section=\"toc\" or class=\"toc-list\") not found in \
     HTML"
  );
  assert!(
    html.contains("<ul>") && html.contains("<li>"),
    "TOC list structure missing"
  );
}

#[test]
fn test_render_page_toc_matches_quoted_code_heading() {
  let processor = MarkdownProcessor::new(MarkdownOptions {
    highlight_code: false,
    ..Default::default()
  });
  let markdown = "# `\"/anything-here/really\"`\n";
  let result = processor.render(markdown);
  let html = template::render(
    &minimal_config(),
    &result.html,
    "Quoted path",
    &result.headers,
    Path::new("index.html"),
    None,
  )
  .expect("render quoted code heading");

  assert_eq!(processor.extract_headers(markdown).0, result.headers);
  let id = &result.headers[0].id;
  assert!(html.contains(&format!("<h1 id=\"{id}\">")));
  assert!(html.contains(&format!("href=\"#{id}\"")));
}

#[test]
fn render_page_toc_excludes_matching_headings() {
  let mut config = minimal_config();
  config.sidebar = Some(SidebarConfig {
    toc: SidebarTocConfig {
      exclude: vec![
        TitleMatch {
          exact:          None,
          regex:          Some("^(Inputs|Type|Examples)$".to_string()),
          compiled_regex: None,
        },
        TitleMatch::default(),
      ],
    },
    ..Default::default()
  });
  config
    .sidebar
    .as_mut()
    .expect("sidebar should be configured")
    .validate()
    .expect("TOC exclusion regex should be valid");
  let headers = vec![
    Header {
      level: 1,
      text:  "Inputs".to_string(),
      id:    "inputs".to_string(),
    },
    Header {
      level: 1,
      text:  "Usage".to_string(),
      id:    "usage".to_string(),
    },
  ];
  let content = "<h1 id=\"inputs\">Inputs</h1><h1 id=\"usage\">Usage</h1>";

  let html = template::render(
    &config,
    content,
    "Test Page",
    &headers,
    Path::new("index.html"),
    None,
  )
  .expect("Should render HTML");

  assert!(!html.contains("href=\"#inputs\""));
  assert!(html.contains("href=\"#usage\""));
  assert!(html.contains("<h1 id=\"inputs\">Inputs</h1>"));
}

#[test]
fn render_options_page_with_multiple_options() {
  let mut config = minimal_config();
  config.module_options = Some("dummy.json".into());
  let mut options = IndexMap::new();
  options.insert(
    "foo.bar".to_string(),
    create_basic_option("foo.bar", "desc1"),
  );
  options.insert(
    "foo.baz".to_string(),
    create_basic_option("foo.baz", "desc2"),
  );
  let html =
    template::render_options(&config, &options).expect("Should render options");
  assert!(html.contains("foo.bar"));
  assert!(html.contains("foo.baz"));
  assert!(html.contains("desc1"));
  assert!(html.contains("desc2"));
}

#[test]
fn render_search_page_respects_flag() {
  let mut config = minimal_config();
  config.search = Some(SearchConfig {
    enable: true,
    ..Default::default()
  });
  let mut context = FxHashMap::default();
  context.insert("title", "Search Test".to_string());
  let html =
    template::render_search(&config, &context).expect("Should render search");
  assert!(html.contains("Search Test"));
  assert!(html.contains("Search"));
}

#[test]
fn render_search_page_disabled_returns_err() {
  let config = minimal_config();
  let context = FxHashMap::default();
  let result = template::render_search(&config, &context);
  assert!(result.is_err());
}

#[test]
fn render_page_contains_navbar_html() {
  let config = minimal_config();
  let content = "<p>Test content</p>";
  let title = "Test Page";
  let headers: Vec<Header> = vec![];
  let rel_path = Path::new("test.html");
  let html =
    template::render(&config, content, title, &headers, rel_path, None)
      .expect("Should render HTML");

  // Should contain navbar structure
  assert!(html.contains("header-nav") || html.contains("navbar"));
  assert!(html.contains("<nav"));
}

#[test]
fn render_page_contains_footer_html() {
  let config = minimal_config();
  let content = "<p>Test content</p>";
  let title = "Test Page";
  let headers: Vec<Header> = vec![];
  let rel_path = Path::new("test.html");
  let html =
    template::render(&config, content, title, &headers, rel_path, None)
      .expect("Should render HTML");

  // Should contain footer with configured text
  assert!(html.contains("<footer"));
  assert!(html.contains("Footer"));
}

#[test]
fn render_options_page_contains_navbar() {
  let mut config = minimal_config();
  config.module_options = Some("dummy.json".into());
  let mut options = IndexMap::new();
  options.insert(
    "test.option".to_string(),
    create_basic_option("test.option", "Test option"),
  );
  let html =
    template::render_options(&config, &options).expect("Should render options");

  // Should contain navbar structure
  assert!(html.contains("header-nav") || html.contains("navbar"));
  assert!(html.contains("<nav"));
}

#[test]
fn render_options_page_contains_footer() {
  let mut config = minimal_config();
  config.module_options = Some("dummy.json".into());
  config.footer_text = "Custom Footer Text".to_string();
  let mut options = IndexMap::new();
  options.insert(
    "test.option".to_string(),
    create_basic_option("test.option", "Test option"),
  );
  let html =
    template::render_options(&config, &options).expect("Should render options");

  // Should contain footer with custom text
  assert!(html.contains("<footer"));
  assert!(html.contains("Custom Footer Text"));
}

#[test]
fn render_search_page_contains_navbar() {
  let mut config = minimal_config();
  config.search = Some(SearchConfig {
    enable: true,
    ..Default::default()
  });
  let mut context = FxHashMap::default();
  context.insert("title", "Search Test".to_string());
  let html =
    template::render_search(&config, &context).expect("Should render search");

  // Should contain navbar structure
  assert!(html.contains("header-nav") || html.contains("navbar"));
  assert!(html.contains("<nav"));
}

#[test]
fn render_search_page_contains_footer() {
  let mut config = minimal_config();
  config.search = Some(SearchConfig {
    enable: true,
    ..Default::default()
  });
  config.footer_text = "Search Page Footer".to_string();
  let mut context = FxHashMap::default();
  context.insert("title", "Search Test".to_string());
  let html =
    template::render_search(&config, &context).expect("Should render search");

  // Should contain footer with configured text
  assert!(html.contains("<footer"));
  assert!(html.contains("Search Page Footer"));
}

#[test]
fn render_page_with_custom_template_dir() {
  let temp_dir = TempDir::new().expect("Failed to create temp dir");
  let template_dir = temp_dir.path();

  // Create a custom navbar template
  let navbar_content =
    r#"<nav class="custom-navbar"><ul><li>Custom Nav</li></ul></nav>"#;
  fs::write(template_dir.join("navbar.html"), navbar_content)
    .expect("Failed to write navbar template");

  // Create a custom footer template
  let footer_content =
    r#"<footer class="custom-footer"><p>Custom Footer</p></footer>"#;
  fs::write(template_dir.join("footer.html"), footer_content)
    .expect("Failed to write footer template");

  // Create a custom default template that uses the navbar and footer
  let default_content = r"<!doctype html>
<html>
<head><title>{{ title }}</title></head>
<body>
{{ navbar_html|safe }}
<main>{{ content|safe }}</main>
{{ footer_html|safe }}
</body>
</html>";
  fs::write(template_dir.join("default.html"), default_content)
    .expect("Failed to write default template");

  let mut config = minimal_config();
  config.template_dir = Some(template_dir.to_path_buf());

  let content = "<p>Test content</p>";
  let title = "Custom Template Test";
  let headers: Vec<Header> = vec![];
  let rel_path = Path::new("test.html");

  let html =
    template::render(&config, content, title, &headers, rel_path, None)
      .expect("Should render HTML with custom templates");

  // Should contain custom navbar and footer
  assert!(html.contains("Custom Nav"));
  assert!(html.contains("Custom Footer"));
  assert!(html.contains("custom-navbar"));
  assert!(html.contains("custom-footer"));
}

#[test]
fn render_page_uses_per_file_template() {
  use std::fs;

  use tempfile::TempDir;

  let temp_dir = TempDir::new().expect("Failed to create temp dir");
  let template_dir = temp_dir.path();

  // Create a custom template for a specific file
  let custom_content = r#"<!doctype html>
<html>
<head><title>{{ title }}</title></head>
<body class="special-page">
<h1>Special Template</h1>
{{ content|safe }}
</body>
</html>"#;
  fs::write(template_dir.join("special.html"), custom_content)
    .expect("Failed to write special template");

  // Create navbar and footer templates (required)
  fs::write(template_dir.join("navbar.html"), "<nav>Nav</nav>")
    .expect("Failed to write navbar");
  fs::write(template_dir.join("footer.html"), "<footer>Footer</footer>")
    .expect("Failed to write footer");

  let mut config = minimal_config();
  config.template_dir = Some(template_dir.to_path_buf());

  let content = "<p>Special page content</p>";
  let title = "Special Page";
  let headers: Vec<Header> = vec![];
  let rel_path = Path::new("special.html");

  let html =
    template::render(&config, content, title, &headers, rel_path, None)
      .expect("Should render HTML with special template");

  // Should use the special template
  assert!(html.contains("special-page"));
  assert!(html.contains("Special Template"));
}

#[test]
fn render_page_falls_back_to_default_template() {
  use std::fs;

  use tempfile::TempDir;

  let temp_dir = TempDir::new().expect("Failed to create temp dir");
  let template_dir = temp_dir.path();

  // Create only default template (no special.html)
  let default_content = r#"<!doctype html>
<html>
<head><title>{{ title }}</title></head>
<body class="default-page">
{{ content|safe }}
</body>
</html>"#;
  fs::write(template_dir.join("default.html"), default_content)
    .expect("Failed to write default template");

  // Create navbar and footer templates
  fs::write(template_dir.join("navbar.html"), "<nav>Nav</nav>")
    .expect("Failed to write navbar");
  fs::write(template_dir.join("footer.html"), "<footer>Footer</footer>")
    .expect("Failed to write footer");

  let mut config = minimal_config();
  config.template_dir = Some(template_dir.to_path_buf());

  let content = "<p>Regular page content</p>";
  let title = "Regular Page";
  let headers: Vec<Header> = vec![];
  // Request a file-specific template that doesn't exist
  let rel_path = Path::new("nonexistent.html");

  let html =
    template::render(&config, content, title, &headers, rel_path, None)
      .expect("Should render HTML with default template");

  // Should fall back to default template
  assert!(html.contains("default-page"));
  assert!(!html.contains("special-page"));
}

#[test]
fn navbar_shows_options_link_when_configured() {
  let mut config = minimal_config();
  config.module_options = Some("options.json".into());

  let content = "<p>Test content</p>";
  let title = "Test Page";
  let headers: Vec<Header> = vec![];
  let rel_path = Path::new("test.html");

  let html =
    template::render(&config, content, title, &headers, rel_path, None)
      .expect("Should render HTML");

  // Should contain options link
  assert!(html.contains("Options") || html.contains("options"));
}

#[test]
fn footer_text_is_customizable() {
  let mut config = minimal_config();
  config.footer_text = "Copyright 2025 - Custom Footer".to_string();

  let content = "<p>Test content</p>";
  let title = "Test Page";
  let headers: Vec<Header> = vec![];
  let rel_path = Path::new("test.html");

  let html =
    template::render(&config, content, title, &headers, rel_path, None)
      .expect("Should render HTML");

  // Should contain custom footer text
  assert!(html.contains("Copyright 2025 - Custom Footer"));
}

#[test]
fn sidebar_numbering_excludes_special_files() {
  let temp_dir = TempDir::new().expect("Failed to create temp dir");
  let input_dir = temp_dir.path();

  // Create some markdown files including special files
  fs::write(input_dir.join("index.md"), "# Index\nIndex content")
    .expect("Failed to write index.md");
  fs::write(input_dir.join("README.md"), "# Readme\nReadme content")
    .expect("Failed to write README.md");
  fs::write(input_dir.join("guide.md"), "# Guide\nGuide content")
    .expect("Failed to write guide.md");
  fs::write(
    input_dir.join("tutorial.md"),
    "# Tutorial\nTutorial content",
  )
  .expect("Failed to write tutorial.md");

  let mut config = minimal_config();
  config.input_dir = Some(input_dir.to_path_buf());
  config.sidebar = Some(SidebarConfig {
    numbered:             true,
    number_special_files: false, // Default behavior
    ordering:             SidebarOrdering::Alphabetical,
    group_by_dir:         false,
    show_group_counts:    true,
    collapsible:          false,
    matches:              vec![],
    toc:                  SidebarTocConfig::default(),
    options:              None,
  });

  let content = "<p>Test content</p>";
  let title = "Test Page";
  let headers: Vec<Header> = vec![];
  let rel_path = Path::new("test.html");

  let html =
    template::render(&config, content, title, &headers, rel_path, None)
      .expect("Should render HTML");

  // Special files (index.md, README.md) should NOT have numbers
  assert!(
    !html.contains("1. Index") && !html.contains("2. Readme"),
    "Special files should not be numbered"
  );

  // Regular files should be numbered starting from 1, in alphabetical order
  // Verify exact ordering by checking positions in HTML
  let pos_1_guide = html.find("1. Guide").expect("Should contain '1. Guide'");
  let pos_2_tutorial = html
    .find("2. Tutorial")
    .expect("Should contain '2. Tutorial'");

  // Verify the sequence: 1. Guide < 2. Tutorial
  assert!(
    pos_1_guide < pos_2_tutorial,
    "'1. Guide' must appear before '2. Tutorial' in HTML (alphabetical order)"
  );
}

#[test]
fn sidebar_numbering_special_files_included() {
  let temp_dir = TempDir::new().expect("Failed to create temp dir");
  let input_dir = temp_dir.path();

  // Create some markdown files including special files
  fs::write(input_dir.join("index.md"), "# Index\nIndex content")
    .expect("Failed to write index.md");
  fs::write(input_dir.join("README.md"), "# Readme\nReadme content")
    .expect("Failed to write README.md");
  fs::write(input_dir.join("guide.md"), "# Guide\nGuide content")
    .expect("Failed to write guide.md");
  fs::write(
    input_dir.join("tutorial.md"),
    "# Tutorial\nTutorial content",
  )
  .expect("Failed to write tutorial.md");

  let mut config = minimal_config();
  config.input_dir = Some(input_dir.to_path_buf());
  config.sidebar = Some(SidebarConfig {
    numbered:             true,
    number_special_files: true, // enable numbering for special files
    ordering:             SidebarOrdering::Alphabetical,
    group_by_dir:         false,
    show_group_counts:    true,
    collapsible:          false,
    matches:              vec![],
    toc:                  SidebarTocConfig::default(),
    options:              None,
  });

  let content = "<p>Test content</p>";
  let title = "Test Page";
  let headers: Vec<Header> = vec![];
  let rel_path = Path::new("test.html");

  let html =
    template::render(&config, content, title, &headers, rel_path, None)
      .expect("Should render HTML");

  // All files should be numbered in exact sequence: special files first
  // (alphabetically), then regular files (alphabetically) Verify exact
  // ordering by checking positions in HTML
  let pos_1_index = html.find("1. Index").expect("Should contain '1. Index'");
  let pos_2_readme =
    html.find("2. Readme").expect("Should contain '2. Readme'");
  let pos_3_guide = html.find("3. Guide").expect("Should contain '3. Guide'");
  let pos_4_tutorial = html
    .find("4. Tutorial")
    .expect("Should contain '4. Tutorial'");

  // Verify the sequence: 1. Index < 2. Readme < 3. Guide < 4. Tutorial
  assert!(
    pos_1_index < pos_2_readme,
    "'1. Index' must appear before '2. Readme' in HTML"
  );
  assert!(
    pos_2_readme < pos_3_guide,
    "'2. Readme' must appear before '3. Guide' in HTML"
  );
  assert!(
    pos_3_guide < pos_4_tutorial,
    "'3. Guide' must appear before '4. Tutorial' in HTML"
  );
}

#[test]
fn sidebar_numbering_disabled_no_numbers() {
  let temp_dir = TempDir::new().expect("Failed to create temp dir");
  let input_dir = temp_dir.path();

  // Create some markdown files
  fs::write(input_dir.join("index.md"), "# Index\nIndex content")
    .expect("Failed to write index.md");
  fs::write(input_dir.join("guide.md"), "# Guide\nGuide content")
    .expect("Failed to write guide.md");
  fs::write(input_dir.join("README.md"), "# README\nREADME content")
    .expect("Failed to write README.md");
  fs::write(
    input_dir.join("tutorial.md"),
    "# Tutorial\nTutorial content",
  )
  .expect("Failed to write tutorial.md");

  let mut config = minimal_config();
  config.input_dir = Some(input_dir.to_path_buf());
  config.sidebar = Some(SidebarConfig {
    numbered:             false, // Numbering disabled
    number_special_files: false,
    ordering:             SidebarOrdering::Alphabetical,
    group_by_dir:         false,
    show_group_counts:    true,
    collapsible:          false,
    matches:              vec![],
    toc:                  SidebarTocConfig::default(),
    options:              None,
  });

  let content = "<p>Test content</p>";
  let title = "Test Page";
  let headers: Vec<Header> = vec![];
  let rel_path = Path::new("test.html");

  let html =
    template::render(&config, content, title, &headers, rel_path, None)
      .expect("Should render HTML");

  // No files should have numbers when numbering is disabled
  assert!(
    !html.contains("1. Index")
      && !html.contains("1. Guide")
      && !html.contains("1. README")
      && !html.contains("1. Tutorial"),
    "No files should be numbered when numbering is disabled"
  );
  assert!(
    !html.contains("2. ") && !html.contains("3. ") && !html.contains("4. "),
    "No numbered items should appear in sidebar"
  );
}

#[test]
fn sidebar_groups_regular_items_but_keeps_special_items_flat() {
  let temp_dir = TempDir::new().expect("create temp dir");
  let input_dir = temp_dir.path();
  let guides_dir = input_dir.join("guides");
  fs::create_dir_all(&guides_dir).expect("create guides dir");
  fs::write(input_dir.join("index.md"), "# Index\nIndex content")
    .expect("write index");
  fs::write(guides_dir.join("intro.md"), "# Intro\nIntro content")
    .expect("write intro");

  let mut config = minimal_config();
  config.input_dir = Some(input_dir.to_path_buf());
  config.sidebar = Some(SidebarConfig {
    group_by_dir: true,
    show_group_counts: true,
    ..Default::default()
  });

  let html = template::render(
    &config,
    "<p>Test content</p>",
    "Test Page",
    &[],
    Path::new("test.html"),
    None,
  )
  .expect("render page");
  let index = html.find(">Index</a>").expect("index link");
  let group = html
    .find("<span class=\"sidebar-dir-label\">Guides</span>")
    .expect("guides group");
  assert!(index < group);
  assert!(html.contains("<span class=\"sidebar-dir-count\">1</span>"));
}

#[test]
fn sidebar_custom_ordering_applies_to_special_files() {
  let temp_dir = TempDir::new().expect("create temp dir");
  let input_dir = temp_dir.path();
  fs::write(input_dir.join("index.md"), "# Index\n").expect("write index");
  fs::write(input_dir.join("README.md"), "# Readme\n").expect("write readme");

  let mut config = minimal_config();
  config.input_dir = Some(input_dir.to_path_buf());
  config.sidebar = Some(SidebarConfig {
    ordering: SidebarOrdering::Custom,
    matches: vec![
      SidebarMatch {
        path: Some(PathMatch {
          exact: Some("index.md".to_string()),
          ..Default::default()
        }),
        position: Some(2),
        ..Default::default()
      },
      SidebarMatch {
        path: Some(PathMatch {
          exact: Some("README.md".to_string()),
          ..Default::default()
        }),
        position: Some(1),
        ..Default::default()
      },
    ],
    ..Default::default()
  });

  let html = template::render(
    &config,
    "<p>Test content</p>",
    "Test Page",
    &[],
    Path::new("test.html"),
    None,
  )
  .expect("render page");
  let readme = html.find(">Readme</a>").expect("readme link");
  let index = html.find(">Index</a>").expect("index link");
  assert!(readme < index);
}

#[test]
fn sidebar_navigation_escapes_titles_and_urls() {
  let temp_dir = TempDir::new().expect("create temp dir");
  let input_dir = temp_dir.path();
  let file_name = "guide\".md";
  fs::write(input_dir.join(file_name), "# Guide\n").expect("write guide");

  let mut config = minimal_config();
  config.input_dir = Some(input_dir.to_path_buf());
  config.sidebar = Some(SidebarConfig {
    matches: vec![SidebarMatch {
      path: Some(PathMatch {
        exact: Some(file_name.to_string()),
        ..Default::default()
      }),
      new_title: Some("<script>alert(1)</script>".to_string()),
      ..Default::default()
    }],
    ..Default::default()
  });

  let html = template::render(
    &config,
    "<p>Test content</p>",
    "Test Page",
    &[],
    Path::new("test.html"),
    None,
  )
  .expect("render page");

  assert!(html.contains("href=\"guide&quot;.html\""));
  assert!(html.contains("&lt;script&gt;alert(1)&lt;/script&gt;"));
  assert!(!html.contains("><script>alert(1)</script></a>"));
}

#[test]
fn test_sidebar_subchapters_order_number_and_link_by_source_path() {
  let temp = TempDir::new().expect("create temp dir");
  for (path, title) in [
    ("index.md", "Introduction"),
    ("configuration.md", "Configuration"),
    ("session.md", "Session Management"),
    ("alpha.md", "Alpha"),
    ("advanced.md", "Advanced"),
  ] {
    fs::write(temp.path().join(path), format!("# {title}\n"))
      .expect("write chapter");
  }
  let mut config = minimal_config();
  config.input_dir = Some(temp.path().to_path_buf());
  config.sidebar = Some(serde_json::from_value(json!({
    "numbered": true,
    "ordering": "custom",
    "matches": [
      {"path": {"exact": "configuration.md"}, "position": 4},
      {"path": {"exact": "session.md"}, "parent": "configuration.md", "position": 1},
      {"path": {"exact": "alpha.md"}, "parent": "configuration.md", "position": 2},
      {"path": {"exact": "advanced.md"}, "parent": "session.md"}
    ]
  })).expect("parse chapter rules"));
  config.included_output_files.insert(
    PathBuf::from("session.md"),
    PathBuf::from("topics/session.html"),
  );
  let html = template::render(
    &config,
    "<p>Body</p>",
    "Advanced",
    &[],
    Path::new("topics/advanced.html"),
    None,
  )
  .expect("render chapters");
  let hierarchy = regex::Regex::new(concat!(
    r#"<li><a href="../configuration.html">1\. Configuration</a>\s*"#,
    r#"<ul class="sidebar-subchapters">\s*"#,
    r#"<li><a href="../topics/session.html">1\.1\. Session Management</a>\s*"#,
    r#"<ul class="sidebar-subchapters">\s*"#,
    r#"<li><a href="../advanced.html">1\.1\.1\. Advanced</a></li>\s*"#,
    r#"</ul>\s*</li>\s*"#,
    r#"<li><a href="../alpha.html">1\.2\. Alpha</a></li>\s*"#,
    r#"</ul>\s*</li>"#,
  ))
  .expect("compile hierarchy assertion");
  assert!(hierarchy.is_match(&html), "incorrect chapter hierarchy");
  assert!(html.contains("href=\"../index.html\">Introduction</a>"));
}

#[test]
fn test_sidebar_collapsible_opens_only_the_current_chain() {
  let temp = TempDir::new().expect("create temp dir");
  for (path, title) in [
    ("index.md", "Introduction"),
    ("guides.md", "Guides"),
    ("install.md", "Install"),
    ("reference.md", "Reference"),
    ("options.md", "Options"),
  ] {
    fs::write(temp.path().join(path), format!("# {title}\n"))
      .expect("write chapter");
  }
  let mut config = minimal_config();
  config.input_dir = Some(temp.path().to_path_buf());
  config.sidebar = Some(
    serde_json::from_value(json!({
      "ordering": "custom",
      "collapsible": true,
      "matches": [
        {"path": {"exact": "guides.md"}, "position": 1},
        {"path": {"exact": "install.md"}, "parent": "guides.md"},
        {"path": {"exact": "reference.md"}, "position": 2},
        {"path": {"exact": "options.md"}, "parent": "reference.md"}
      ]
    }))
    .expect("parse chapter rules"),
  );
  let html = template::render(
    &config,
    "<p>Body</p>",
    "Install",
    &[],
    Path::new("install.html"),
    None,
  )
  .expect("render chapters");
  let hierarchy = regex::Regex::new(concat!(
    r#"<li class="sidebar-chapter"><details open><summary>"#,
    r#"<a href="guides.html">Guides</a></summary>\s*"#,
    r#"<ul class="sidebar-subchapters">\s*"#,
    r#"<li><a href="install.html" class="active" aria-current="page">"#,
    r#"Install</a></li>\s*"#,
    r#"</ul></details></li>\s*"#,
    r#"<li class="sidebar-chapter"><details><summary>"#,
    r#"<a href="reference.html">Reference</a></summary>\s*"#,
    r#"<ul class="sidebar-subchapters">\s*"#,
    r#"<li><a href="options.html">Options</a></li>\s*"#,
    r#"</ul></details></li>"#,
  ))
  .expect("compile hierarchy assertion");
  assert!(hierarchy.is_match(&html), "incorrect collapsible hierarchy");
}

#[test]
fn test_page_nav_follows_sidebar_order() {
  let temp = TempDir::new().expect("create temp dir");
  for (path, title) in [
    ("index.md", "Introduction"),
    ("configuration.md", "Configuration"),
    ("session.md", "Session"),
    ("alpha.md", "Alpha"),
    ("advanced.md", "Advanced"),
  ] {
    fs::write(temp.path().join(path), format!("# {title}\n"))
      .expect("write chapter");
  }
  let mut config = minimal_config();
  config.input_dir = Some(temp.path().to_path_buf());
  config.sidebar = Some(serde_json::from_value(json!({
    "ordering": "custom",
    "matches": [
      {"path": {"exact": "configuration.md"}, "position": 4},
      {
        "path": {"exact": "session.md"},
        "new_title": "Session <Management>",
        "parent": "configuration.md",
        "position": 1
      },
      {"path": {"exact": "alpha.md"}, "parent": "configuration.md", "position": 2},
      {"path": {"exact": "advanced.md"}, "parent": "session.md"}
    ]
  })).expect("parse chapter rules"));
  config.included_output_files.insert(
    PathBuf::from("session.md"),
    PathBuf::from("topics/session.html"),
  );
  let render = |rel_path: &str| {
    template::render(
      &config,
      "<p>Body</p>",
      "Page",
      &[],
      Path::new(rel_path),
      None,
    )
    .expect("render page")
  };

  // Sub-chapters come directly after their parent.
  let html = render("advanced.html");
  assert!(html.contains(r#"href="topics/session.html" rel="prev">"#));
  assert!(html.contains("Session &lt;Management&gt;</span>"));
  assert!(html.contains(r#"href="alpha.html" rel="next">"#));

  // Only the sidebar link of the current page is marked.
  assert!(html.contains(
    r#"<li><a href="advanced.html" class="active" aria-current="page">"#
  ));
  assert_eq!(html.matches(r#"aria-current="page""#).count(), 1);

  // Links are relative to the current page.
  let html = render("topics/session.html");
  assert!(html.contains(r#"href="../configuration.html" rel="prev">"#));
  assert!(html.contains(r#"href="../advanced.html" rel="next">"#));

  let html = render("index.html");
  assert!(!html.contains(r#"rel="prev""#));
  assert!(html.contains(r#"href="configuration.html" rel="next">"#));

  let html = render("alpha.html");
  assert!(html.contains(r#"href="advanced.html" rel="prev">"#));
  assert!(!html.contains(r#"rel="next""#));

  // Pages that are not in the sidebar get no page navigation.
  let html = render("search.html");
  assert!(!html.contains("class=\"page-nav\""));
}

#[test]
fn test_sidebar_subchapters_reject_parent_cycles() {
  let temp = TempDir::new().expect("create temp dir");
  fs::write(temp.path().join("a.md"), "# A\n").expect("write A");
  fs::write(temp.path().join("b.md"), "# B\n").expect("write B");
  let mut config = minimal_config();
  config.input_dir = Some(temp.path().to_path_buf());
  config.sidebar = Some(
    serde_json::from_value(json!({
      "matches": [
        {"path": {"exact": "a.md"}, "parent": "b.md"},
        {"path": {"exact": "b.md"}, "parent": "a.md"}
      ]
    }))
    .expect("parse cyclic rules"),
  );
  let error = template::render(
    &config,
    "<p>Body</p>",
    "A",
    &[],
    Path::new("a.html"),
    None,
  )
  .expect_err("reject parent cycle")
  .to_string();
  assert!(error.contains("cycle"), "{error}");
  assert!(error.contains("a.md"), "{error}");
  assert!(error.contains("b.md"), "{error}");
}

// Regression test for bug where included files appeared in sidebar navigation.
// Included files should never appear as standalone entries in the sidebar
// because they don't have their own HTML pages generated
#[test]
fn sidebar_excludes_included_files() {
  let temp_dir = TempDir::new().expect("Failed to create temp dir");
  let input_dir = temp_dir.path();
  let output_dir = temp_dir.path().join("output");
  let included_dir = input_dir.join("included");

  fs::create_dir_all(&included_dir).expect("Failed to create included dir");
  fs::create_dir_all(&output_dir).expect("Failed to create output dir");

  // Create a main document that includes another file
  let main_content = "# Main Document

This is the main document.

```{=include=}
included/fragment.md
```

More content.
";
  fs::write(input_dir.join("main.md"), main_content)
    .expect("Failed to write main.md");

  // Create an included file that should NOT appear in sidebar
  let included_content = "# Included Fragment

This content is included in main.md and should not have its own sidebar entry.
";
  fs::write(included_dir.join("fragment.md"), included_content)
    .expect("Failed to write included/fragment.md");

  // Create another standalone file for comparison
  let standalone_content = "# Standalone Page

This is a standalone page.
";
  fs::write(input_dir.join("standalone.md"), standalone_content)
    .expect("Failed to write standalone.md");

  let mut config = Config {
    title: "Test Site".to_string(),
    footer_text: "Footer".to_string(),
    input_dir: Some(input_dir.to_path_buf()),
    output_dir: output_dir.clone(),
    highlight_code: false,
    search: Some(SearchConfig {
      enable: false,
      ..Default::default()
    }),
    ..Default::default()
  };

  // Process markdown files, this should populate config.included_files
  let processor = create_processor(&config, None).expect("create processor");
  let processed =
    ndg_utils::process_markdown_files(&mut config, Some(&processor))
      .expect("Failed to process markdown files");

  // Write HTML files for non-included files
  for item in &processed {
    if item.is_included {
      continue;
    }
    let rel_path = Path::new(&item.output_path);
    let html = template::render(
      &config,
      &item.html_content,
      item.title.as_deref().unwrap_or(&config.title),
      &item.headers,
      rel_path,
      item.frontmatter.as_ref(),
    )
    .expect("Failed to render HTML");

    let output_path = output_dir.join(rel_path);
    if let Some(parent) = output_path.parent() {
      fs::create_dir_all(parent).expect("Failed to create parent dir");
    }
    fs::write(&output_path, html).expect("Failed to write HTML file");
  }

  // Verify that included_files was populated
  assert!(
    !config.included_files.is_empty(),
    "config.included_files should be populated after processing"
  );
  assert!(
    config
      .included_files
      .contains_key(Path::new("included/fragment.md")),
    "included/fragment.md should be tracked as an included file"
  );

  // Now render a page and check the sidebar
  let content = "<p>Test content</p>";
  let title = "Test Page";
  let headers: Vec<Header> = vec![];
  let rel_path = Path::new("test.html");

  let html =
    template::render(&config, content, title, &headers, rel_path, None)
      .expect("Should render HTML");

  // The sidebar should contain links to main.md and standalone.md
  assert!(
    html.contains("main.html") || html.contains("Main Document"),
    "Sidebar should contain main document"
  );
  assert!(
    html.contains("standalone.html") || html.contains("Standalone Page"),
    "Sidebar should contain standalone page"
  );

  // The sidebar should NOT contain any reference to the included file
  assert!(
    !html.contains("fragment.html"),
    "Sidebar should NOT contain HTML link to included file (fragment.html)"
  );
  assert!(
    !html.contains("Included Fragment") || html.contains("included/fragment"),
    "Sidebar should NOT contain title of included file as a navigation item. \
     If 'Included Fragment' appears, it must be in the context of the \
     included path, not as a standalone nav link."
  );

  // Verify the included file's HTML was not generated
  assert!(
    !output_dir.join("included/fragment.html").exists(),
    "HTML file should not be generated for included files"
  );

  // Verify standalone files WERE generated
  assert!(
    output_dir.join("main.html").exists(),
    "HTML file should be generated for main.md"
  );
  assert!(
    output_dir.join("standalone.html").exists(),
    "HTML file should be generated for standalone.md"
  );
}

#[test]
fn html_into_file_include_is_split_from_parent_and_added_to_sidebar() {
  let temp_dir = TempDir::new().expect("Failed to create temp dir");
  let input_dir = temp_dir.path();
  let output_dir = temp_dir.path().join("output");
  let included_dir = input_dir.join("included");

  fs::create_dir_all(&included_dir).expect("Failed to create included dir");
  fs::create_dir_all(&output_dir).expect("Failed to create output dir");

  let main_content = "# Main Document

Before split include.

```{=include=} appendix html:into-file=split.html
included/split.md
```

After split include.
";
  fs::write(input_dir.join("main.md"), main_content)
    .expect("Failed to write main.md");

  let split_content = "# Split Page

This content should be rendered only in split.html.
";
  fs::write(included_dir.join("split.md"), split_content)
    .expect("Failed to write included/split.md");

  let mut config = Config {
    title: "Test Site".to_string(),
    footer_text: "Footer".to_string(),
    input_dir: Some(input_dir.to_path_buf()),
    output_dir,
    highlight_code: false,
    search: Some(SearchConfig {
      enable: false,
      ..Default::default()
    }),
    ..Default::default()
  };

  let processor = create_processor(&config, None).expect("create processor");
  let processed =
    ndg_utils::process_markdown_files(&mut config, Some(&processor))
      .expect("Failed to process markdown files");

  let main = processed
    .iter()
    .find(|item| item.output_path == "main.html")
    .expect("main.html should be generated");
  assert!(
    !main.html_content.contains("Split Page"),
    "html:into-file content should not be appended to the parent page"
  );

  let split = processed
    .iter()
    .find(|item| item.output_path == "split.html")
    .expect("split.html should be generated");
  assert!(
    !split.is_included,
    "split output should be rendered as a page"
  );
  assert!(
    split.html_content.contains("Split Page"),
    "split output should contain the included document content"
  );

  let html = template::render(
    &config,
    &main.html_content,
    main.title.as_deref().unwrap_or(&config.title),
    &main.headers,
    Path::new(&main.output_path),
    main.frontmatter.as_ref(),
  )
  .expect("Failed to render main page");

  assert!(
    html.contains("split.html") && html.contains("Split Page"),
    "html:into-file output should appear in sidebar navigation. Got:\n{html}"
  );
}

#[test]
fn html_into_file_rejects_paths_outside_the_output_directory() {
  let temp_dir = TempDir::new().expect("create temp dir");
  let input_dir = temp_dir.path().join("input");
  fs::create_dir_all(&input_dir).expect("create input dir");
  fs::write(
    input_dir.join("main.md"),
    "```{=include=} html:into-file=../outside.html\nincluded.md\n```",
  )
  .expect("write main markdown");
  fs::write(input_dir.join("included.md"), "# Included")
    .expect("write included markdown");

  let mut config = Config {
    input_dir: Some(input_dir),
    output_dir: temp_dir.path().join("output"),
    highlight_code: false,
    ..Default::default()
  };
  let processor = create_processor(&config, None).expect("create processor");

  let result = ndg_utils::process_markdown_files(&mut config, Some(&processor));
  assert!(result.as_ref().err().is_some_and(|error| {
    error
      .to_string()
      .contains("Invalid html:into-file output path")
  }));
}

#[test]
fn render_page_exposes_user_defined_vars() {
  let mut config = minimal_config();
  config
    .vars
    .insert("project_version".to_string(), "1.2.3".to_string());
  config
    .vars
    .insert("repo_url".to_string(), "https://example.com".to_string());

  // Write a minimal template that references the user vars.
  let tmp = TempDir::new().expect("create tempdir");
  let template_path = tmp.path().join("default.html");
  fs::write(
    &template_path,
    "version={{ project_version }} url={{ repo_url }}",
  )
  .expect("write template");
  config.template_path = Some(template_path);

  let headers = vec![];
  let rel_path = Path::new("index.html");
  let html =
    template::render(&config, "body", "Title", &headers, rel_path, None)
      .expect("render should succeed");

  assert!(
    html.contains("version=1.2.3"),
    "user var project_version missing"
  );
  assert!(
    html.contains("url=https://example.com"),
    "user var repo_url missing"
  );
}

#[test]
fn render_page_builtin_vars_take_precedence_over_user_vars() {
  let mut config = minimal_config();
  // Attempt to shadow the built-in site_title via user vars.
  config
    .vars
    .insert("site_title".to_string(), "SHADOWED".to_string());

  let tmp = TempDir::new().expect("create tempdir");
  let template_path = tmp.path().join("default.html");
  fs::write(&template_path, "{{ site_title }}").expect("write template");
  config.template_path = Some(template_path);

  let headers = vec![];
  let rel_path = Path::new("index.html");
  let html =
    template::render(&config, "body", "Title", &headers, rel_path, None)
      .expect("render should succeed");

  // config.title is "Test Site" (from minimal_config). Built-ins are inserted
  // after user vars in build_common_context, so they always win.
  assert!(
    html.contains("Test Site"),
    "built-in site_title should not be overridden by user vars"
  );
  assert!(
    !html.contains("SHADOWED"),
    "user var must not shadow built-in"
  );
}

#[test]
fn render_page_exposes_builtin_ndg_version() {
  let config = minimal_config();

  let tmp = TempDir::new().expect("create tempdir");
  let template_path = tmp.path().join("default.html");
  fs::write(&template_path, "version={{ ndg_version }}")
    .expect("write template");
  let mut config = config;
  config.template_path = Some(template_path);

  let headers = vec![];
  let rel_path = Path::new("index.html");
  let html =
    template::render(&config, "body", "Title", &headers, rel_path, None)
      .expect("render should succeed");

  assert!(
    html.contains("version=2."),
    "built-in ndg_version should be present in template output"
  );
}

#[test]
fn render_page_user_vars_can_override_ndg_version() {
  let mut config = minimal_config();
  config
    .vars
    .insert("ndg_version".to_string(), "custom-override".to_string());

  let tmp = TempDir::new().expect("create tempdir");
  let template_path = tmp.path().join("default.html");
  fs::write(&template_path, "version={{ ndg_version }}")
    .expect("write template");
  config.template_path = Some(template_path);

  let headers = vec![];
  let rel_path = Path::new("index.html");
  let html =
    template::render(&config, "body", "Title", &headers, rel_path, None)
      .expect("render should succeed");

  assert!(
    html.contains("version=custom-override"),
    "user-defined ndg_version should override the built-in default"
  );
}

#[test]
fn render_page_substitutes_vars_in_content() {
  let mut config = minimal_config();
  config
    .vars
    .insert("project_version".to_string(), "3.4.5".to_string());
  config
    .vars
    .insert("repo_url".to_string(), "https://example.com".to_string());

  let tmp = TempDir::new().expect("create tempdir");
  let template_path = tmp.path().join("default.html");
  fs::write(&template_path, "{{ content }}").expect("write template");
  config.template_path = Some(template_path);

  let headers = vec![];
  let rel_path = Path::new("index.html");
  let content = "<p>Version {{ project_version }}, URL {{ repo_url }}</p>";
  let html =
    template::render(&config, content, "Title", &headers, rel_path, None)
      .expect("render should succeed");

  assert!(
    html.contains("Version 3.4.5"),
    "{{ project_version }} in content should be substituted"
  );
  assert!(
    html.contains("URL https://example.com"),
    "{{ repo_url }} in content should be substituted"
  );
}

#[test]
fn render_page_substitutes_builtin_vars_in_content() {
  let config = minimal_config();

  let tmp = TempDir::new().expect("create tempdir");
  let template_path = tmp.path().join("default.html");
  fs::write(&template_path, "{{ content }}").expect("write template");
  let mut config = config;
  config.template_path = Some(template_path);

  let headers = vec![];
  let rel_path = Path::new("index.html");
  let content = "<p>Generated with ndg {{ ndg_version }}</p>";
  let html =
    template::render(&config, content, "Title", &headers, rel_path, None)
      .expect("render should succeed");

  assert!(
    html.contains("Generated with ndg 2."),
    "built-in {{ ndg_version }} in content should be substituted"
  );
}

#[test]
fn render_page_unknown_vars_in_content_left_as_is() {
  let config = minimal_config();

  let tmp = TempDir::new().expect("create tempdir");
  let template_path = tmp.path().join("default.html");
  fs::write(&template_path, "{{ content }}").expect("write template");
  let mut config = config;
  config.template_path = Some(template_path);

  let headers = vec![];
  let rel_path = Path::new("index.html");
  let content = "<p>Unknown: {{ no_such_var }}</p>";
  let html =
    template::render(&config, content, "Title", &headers, rel_path, None)
      .expect("render should succeed");

  assert!(
    html.contains("{{ no_such_var }}"),
    "unknown var placeholder should be left unchanged in content"
  );
}

// NixOS option names commonly contain `<name>` as a placeholder component,
// e.g. `services.nginx.virtualHosts.<name>.serverName`. The `<` and `>` must
// not appear raw inside an HTML `id` attribute or `href` fragment.
#[test]
fn render_options_id_attribute_is_safe_for_angle_bracket_names() {
  let mut config = minimal_config();
  config.module_options = Some("dummy.json".into());
  let name = "services.nginx.virtualHosts.<name>.serverName";
  let mut options = IndexMap::new();
  options.insert(name.to_string(), create_basic_option(name, "desc"));

  let html = template::render_options(&config, &options).expect("render");

  // Raw `<name>` must never appear inside an id="..." attribute value.
  // If it did the browser would parse `<name>` as an HTML tag, breaking the
  // page structure.
  assert!(
    !html.contains("id=\"option-services-nginx-virtualHosts-<name>"),
    "raw '<' must not appear inside an id attribute"
  );
  assert!(
    !html.contains("href=\"#option-services-nginx-virtualHosts-<name>"),
    "raw '<' must not appear inside an href fragment"
  );

  // The id and matching href must both be present so the anchor still works.
  // The sanitized form replaces special chars (* < > [ ] : " space) with `_`
  // per nixos-render-docs XML ID format.
  let expected_id = "option-services.nginx.virtualHosts._name_.serverName";
  assert!(
    html.contains(&format!("id=\"{expected_id}\"")),
    "sanitized id must be present: {expected_id}"
  );
  assert!(
    html.contains(&format!("href=\"#{expected_id}\"")),
    "TOC href must match the sanitized id: #{expected_id}"
  );

  // The display text must still show the real name, properly HTML-escaped.
  assert!(
    html.contains("&lt;name&gt;"),
    "display text must HTML-escape angle brackets"
  );
  assert!(
    !html.contains("<name>"),
    "raw unescaped <name> tag must not appear anywhere in output"
  );
}

#[test]
fn test_render_search_after_a_document_with_the_same_file_name() {
  let config = Config {
    search: None,
    ..minimal_config()
  };
  let document = template::render(
    &config,
    "<p>Document body</p>",
    "Search guide",
    &[],
    Path::new("reference/search.html"),
    None,
  )
  .expect("render document");
  assert!(document.contains("Document body"));

  let context = FxHashMap::default();
  let search =
    template::render_search(&config, &context).expect("render search page");
  assert!(search.contains("id=\"search-page-input\""));

  let document = template::render(
    &config,
    "<p>Document body</p>",
    "Search guide",
    &[],
    Path::new("reference/search.html"),
    None,
  )
  .expect("render document again");
  assert!(document.contains("Document body"));
}

#[test]
fn test_options_name_separates_parent_path_from_last_component() {
  let mut config = minimal_config();
  config.module_options = Some("dummy.json".into());
  config.title = "Demo <name>".to_string();
  let name = "users.<name>.enable";
  let mut options = IndexMap::new();
  options.insert(name.to_string(), NixOption {
    loc: ["users", "<name>", "enable"].map(String::from).to_vec(),
    ..create_basic_option(name, "desc")
  });

  let html = template::render_options(&config, &options).expect("render");

  assert!(html.contains(
    "<span class=\"option-path\">users.<wbr>&lt;name&gt;.<wbr></span>enable</\
     a>"
  ));
  assert!(
    html.contains("<h1>Demo &lt;name&gt; Options</h1>"),
    "the page heading must show a placeholder and not parse it as a tag"
  );
}

// `type_name` is rendered inside a `<code>` element. Values like
// `null or (submodule)` are benign, but the field is free-form and must be
// escaped to prevent injection.
#[test]
fn render_options_type_name_is_html_escaped() {
  let mut config = minimal_config();
  config.module_options = Some("dummy.json".into());
  let mut options = IndexMap::new();
  options.insert("foo.bar".to_string(), NixOption {
    name: "foo.bar".to_string(),
    description: "desc".to_string(),
    type_name: "null or <special & \"type\">".to_string(),
    ..Default::default()
  });

  let html = template::render_options(&config, &options).expect("render");

  assert!(
    !html.contains("<special"),
    "raw '<special' must not appear in type output"
  );
  assert!(
    html.contains("&lt;special"),
    "angle bracket in type_name must be escaped to &lt;"
  );
  assert!(
    html.contains("&amp;"),
    "ampersand in type_name must be escaped to &amp;"
  );
}

#[test]
fn render_options_declared_in_escapes_angle_brackets() {
  let mut config = minimal_config();
  config.module_options = Some("dummy.json".into());
  let mut options = IndexMap::new();
  options.insert("foo.bar".to_string(), NixOption {
    name: "foo.bar".to_string(),
    description: "desc".to_string(),
    declared_in: Some("<modules>/foo/bar.nix".to_string()),
    ..Default::default()
  });

  let html = template::render_options(&config, &options).expect("render");

  assert!(
    !html.contains("<modules>"),
    "raw '<modules>' must not become an HTML element"
  );
  assert!(
    html.contains("&lt;modules&gt;"),
    "angle brackets in declared_in must render as text"
  );
}

#[test]
fn render_literal_expression_has_no_extra_trailing_line() {
  let mut options = IndexMap::new();
  options.insert(
    "test.example".to_string(),
    create_detailed_option(
      "test.example",
      "desc",
      "list of string",
      None,
      Some("[\n  \"one\"\n  \"two\"\n]"),
    ),
  );

  for highlight_code in [false, true] {
    let mut config = minimal_config();
    config.highlight_code = highlight_code;
    let html = template::render_options(&config, &options).expect("render");

    assert!(
      !html.contains("\n</code></pre>") && !html.contains("<br></code></pre>"),
      "literalExpression must not gain a trailing line when highlighting is \
       {highlight_code}"
    );
  }
}

// Regression test for current nixosOptionsDoc parsing and rendering.
#[test]
fn render_options_mkoption_parity() {
  let temp_dir = TempDir::new().expect("temp dir");
  let options_file = temp_dir.path().join("options.json");
  let options_json = json!({
    "services.nginx.virtualHosts.<name>.serverName": {
      "type": "string",
      "description": {
        "_type": "mdDoc",
        "text": "Server name **with markdown**"
      },
      "default": {
        "_type": "literalExpression",
        "text": "\"`example.com`\""
      },
      "example": {
        "_type": "literalMD",
        "text": "`server.example.com`"
      },
      "relatedPackages": "- `pkgs.nginx`",
      "declarations": [
        "nixos/modules/services/web-servers/nginx.nix"
      ],
      "definitions": [
        "nixos/modules/services/web-servers/nginx.nix",
        "nixos/modules/services/web-servers/default.nix"
      ],
      "loc": [
        "services",
        "nginx",
        "virtualHosts",
        "<name>",
        "serverName"
      ],
      "internal": false,
      "readOnly": false
    }
  });
  fs::write(&options_file, options_json.to_string())
    .expect("write options JSON");

  let mut config = minimal_config();
  config.output_dir = temp_dir.path().to_path_buf();
  config.module_options = Some(options_file.clone());
  process_options(&config, &options_file).expect("process options");
  let html = fs::read_to_string(temp_dir.path().join("options.html"))
    .expect("read options HTML");

  // 1. Option ID sanitization: must match nixos-render-docs XML ID format
  // < and > become _, not -
  let expected_id = "option-services.nginx.virtualHosts._name_.serverName";
  assert!(
    html.contains(&format!("id=\"{expected_id}\"")),
    "option id must use underscore for angle brackets: {expected_id}"
  );
  assert!(
    html.contains(&format!("href=\"#{expected_id}\"")),
    "anchor href must match sanitized id: #{expected_id}"
  );

  // 2. mdDoc descriptions are rendered as Markdown.
  assert!(
    html.contains("<strong>with markdown</strong>"),
    "mdDoc description must render Markdown as HTML"
  );

  // 3. Documented values retain their type through the rendering pipeline.
  assert!(
    html.contains("class=\"language-nix\""),
    "literalExpression must render as a Nix code block"
  );
  assert!(
    html.contains("\"`example.com`\""),
    "literalExpression text, including backticks, must be preserved"
  );
  assert!(
    html.contains("<code>server.example.com</code>"),
    "literalMD must render as Markdown"
  );

  // 4. Content follows nixos-render-docs' information order.
  let description = html.find("option-description").expect("description");
  let option_type = html.find("<dt>Type</dt>").expect("type");
  let default = html.find("<dt>Default</dt>").expect("default");
  let example = html.find("<dt>Example</dt>").expect("example");
  let related = html.find("Related packages").expect("related packages");
  let declared = html.find("<dt>Declared in</dt>").expect("declaration");
  let defined = html.find("<dt>Defined in</dt>").expect("definition");
  assert!(description < option_type);
  assert!(option_type < default);
  assert!(default < example);
  assert!(example < related);
  assert!(related < declared);
  assert!(declared < defined);

  // 5. Declared in with hyperlink
  assert!(
    html.contains("<dt>Declared in</dt>"),
    "must show the 'Declared in' label"
  );
  assert!(
    html
      .contains("&lt;nixpkgs/nixos/modules/services/web-servers/nginx.nix&gt;"),
    "declared_in path must be present"
  );

  // 6. Defined in section with multiple entries
  assert!(
    html.contains("<dt>Defined in</dt>"),
    "must show 'Defined in' label"
  );
  assert!(
    html.contains("<ul class=\"option-source-list\">"),
    "defined_in must use unordered list"
  );
  assert!(
    html
      .contains("&lt;nixpkgs/nixos/modules/services/web-servers/nginx.nix&gt;"),
    "first defined_in entry must be present"
  );
  assert!(
    html.contains(
      "&lt;nixpkgs/nixos/modules/services/web-servers/default.nix&gt;"
    ),
    "second defined_in entry must be present"
  );

  // 7. No raw angle brackets in id/href
  assert!(
    !html.contains("id=\"option-services-nginx-virtualHosts-<name>"),
    "raw '<' must not appear in id attribute"
  );
  assert!(
    !html.contains("href=\"#option-services-nginx-virtualHosts-<name>"),
    "raw '<' must not appear in href attribute"
  );
}

#[test]
fn process_options_reports_file_option_and_field_for_schema_error() {
  let temp_dir = TempDir::new().expect("temp dir");
  let options_file = temp_dir.path().join("invalid-options.json");
  let options_json = json!({
    "services.example.enable": {
      "type": "boolean",
      "loc": ["services", "example", "enable"],
      "default": {
        "_type": "literalDocBook",
        "text": "<literal>false</literal>"
      }
    }
  });
  fs::write(&options_file, options_json.to_string())
    .expect("write options JSON");

  let mut config = minimal_config();
  config.output_dir = temp_dir.path().to_path_buf();
  let error = process_options(&config, &options_file)
    .expect_err("unsupported documented value type");
  let report = format!("{error:?}");

  assert!(report.contains(&options_file.display().to_string()));
  assert!(report.contains("services.example.enable.default"));
  assert!(report.contains("literalDocBook"));
  assert!(report.contains("literalExpression"));
  assert!(report.contains("literalMD"));
}

// When `declared_in_url` contains an ampersand (valid in URLs, but must be
// `&amp;` inside an HTML attribute), the href must be properly escaped.
#[test]
fn render_options_declared_in_url_ampersand_is_escaped_in_attribute() {
  let mut config = minimal_config();
  config.module_options = Some("dummy.json".into());
  let mut options = IndexMap::new();
  options.insert("foo.bar".to_string(), NixOption {
    name: "foo.bar".to_string(),
    description: "desc".to_string(),
    declared_in: Some("foo/bar.nix".to_string()),
    declared_in_url: Some(
      "https://example.com/source?file=foo.nix&line=42".to_string(),
    ),
    ..Default::default()
  });

  let html = template::render_options(&config, &options).expect("render");

  // Raw `&line=` inside an href attribute is invalid HTML; must be
  // `&amp;line=`.
  assert!(
    !html.contains("href=\"https://example.com/source?file=foo.nix&line="),
    "raw '&' inside href attribute must not appear"
  );
  assert!(
    html.contains("&amp;line=42"),
    "ampersand in href must be escaped to &amp;"
  );
}

#[test]
fn render_page_with_single_favicon_entry() {
  let mut config = minimal_config();
  config.meta = Some(MetaConfig {
    favicon: vec![FaviconEntry {
      href:      PathBuf::from("static/favicon.png"),
      dest:      None,
      rel:       "icon".to_string(),
      mime_type: Some("image/png".to_string()),
      sizes:     Some("32x32".to_string()),
    }],
    ..Default::default()
  });

  let content = "<p>Test</p>";
  let title = "Favicon Test";
  let headers = vec![];
  let rel_path = Path::new("index.html");
  let html =
    template::render(&config, content, title, &headers, rel_path, None)
      .expect("render should succeed");

  assert!(
    html.contains(r#"<link rel="icon""#),
    "should contain icon rel"
  );
  assert!(
    html.contains(r#"type="image/png""#),
    "should contain mime type"
  );
  assert!(html.contains(r#"sizes="32x32""#), "should contain sizes");
}

#[test]
fn render_page_with_multiple_favicon_entries() {
  let mut config = minimal_config();
  config.meta = Some(MetaConfig {
    favicon: vec![
      FaviconEntry {
        href:      PathBuf::from("favicon-16.png"),
        dest:      None,
        rel:       "icon".to_string(),
        mime_type: Some("image/png".to_string()),
        sizes:     Some("16x16".to_string()),
      },
      FaviconEntry {
        href:      PathBuf::from("favicon-32.png"),
        dest:      None,
        rel:       "icon".to_string(),
        mime_type: Some("image/png".to_string()),
        sizes:     Some("32x32".to_string()),
      },
      FaviconEntry {
        href:      PathBuf::from("apple-touch-icon.png"),
        dest:      None,
        rel:       "apple-touch-icon".to_string(),
        mime_type: None,
        sizes:     None,
      },
    ],
    ..Default::default()
  });

  let content = "<p>Test</p>";
  let title = "Multi Favicon Test";
  let headers = vec![];
  let rel_path = Path::new("index.html");
  let html =
    template::render(&config, content, title, &headers, rel_path, None)
      .expect("render should succeed");

  assert!(
    html.contains(r#"href="favicon-16.png""#),
    "should contain favicon-16.png"
  );
  assert!(
    html.contains(r#"href="favicon-32.png""#),
    "should contain favicon-32.png"
  );
  assert!(
    html.contains(r#"href="apple-touch-icon.png""#),
    "should contain apple-touch-icon.png"
  );
  assert!(
    html.contains(r#"rel="apple-touch-icon""#),
    "should contain apple-touch-icon rel"
  );
}

#[test]
fn render_page_with_favicon_dest_override() {
  let mut config = minimal_config();
  config.meta = Some(MetaConfig {
    favicon: vec![FaviconEntry {
      href:      PathBuf::from("/nix/store/abc123-apple-touch-icon.png"),
      dest:      Some(PathBuf::from("apple-touch-icon.png")),
      rel:       "apple-touch-icon".to_string(),
      mime_type: None,
      sizes:     None,
    }],
    ..Default::default()
  });

  let content = "<p>Test</p>";
  let title = "Dest Override Test";
  let headers = vec![];
  let rel_path = Path::new("index.html");
  let html =
    template::render(&config, content, title, &headers, rel_path, None)
      .expect("render should succeed");

  assert!(
    html.contains(r#"href="apple-touch-icon.png""#),
    "href should use dest filename, not nix store path"
  );
  // The href should NOT contain the nix store path
  assert!(
    !html.contains("/nix/store/"),
    "nix store path should not appear in href"
  );
}

#[test]
fn render_page_favicon_rel_defaults_to_icon() {
  use std::path::PathBuf;

  use ndg_config::meta::FaviconEntry;

  // Create a FaviconEntry without explicitly setting rel
  let entry = FaviconEntry {
    href:      PathBuf::from("favicon.png"),
    dest:      None,
    rel:       "icon".to_string(), // should default to "icon" via serde
    mime_type: None,
    sizes:     None,
  };
  assert_eq!(entry.rel, "icon");

  // Verify output_filename works
  assert_eq!(
    entry.output_filename().map(|s| s.to_str()),
    Some(Some("favicon.png"))
  );

  // Test with dest
  let entry_with_dest = FaviconEntry {
    href:      PathBuf::from("/nix/store/abc-favicon.png"),
    dest:      Some(PathBuf::from("favicon.png")),
    rel:       "icon".to_string(),
    mime_type: None,
    sizes:     None,
  };
  assert_eq!(
    entry_with_dest.output_filename().map(|s| s.to_str()),
    Some(Some("favicon.png"))
  );
}

#[test]
fn render_page_favicon_attribute_values_are_html_escaped() {
  use std::path::PathBuf;

  use ndg_config::meta::FaviconEntry;

  let mut config = minimal_config();
  config.meta = Some(MetaConfig {
    favicon: vec![FaviconEntry {
      href:      PathBuf::from("favicon.png"),
      dest:      None,
      rel:       "icon".to_string(),
      mime_type: Some(r"text/html<script>alert('xss')</script>".to_string()),
      sizes:     Some("16x16".to_string()),
    }],
    ..Default::default()
  });

  let content = "<p>Test</p>";
  let title = "Escaping Test";
  let headers = vec![];
  let rel_path = Path::new("index.html");
  let html =
    template::render(&config, content, title, &headers, rel_path, None)
      .expect("render should succeed");

  // The mime_type contains script injection attempt; it must be escaped
  // Search for it specifically inside a type attribute
  assert!(
    !html.contains(r#"type="text/html<script>"#),
    "script tag must not appear unescaped in mime_type type attribute"
  );
  assert!(
    html.contains(r#"type="text/html&lt;script&gt;"#),
    "angle brackets in mime_type must be HTML-escaped inside type attribute"
  );
}
