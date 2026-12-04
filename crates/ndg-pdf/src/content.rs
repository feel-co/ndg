//! Convert rendered Markdown to the blocks and inline spans used by the PDF
//! layout.

use std::sync::LazyLock;

use kuchikikiki::{NodeRef, parse_html, traits::TendrilSink};
use ndg_commonmark::{MarkdownProcessor, ProcessorPreset, create_processor};

static PROCESSOR: LazyLock<MarkdownProcessor> =
  LazyLock::new(|| create_processor(ProcessorPreset::Nixpkgs));

#[cfg_attr(test, derive(PartialEq, Eq))]
#[derive(Debug)]
pub enum Block {
  Heading {
    level:   u8,
    content: Vec<Inline>,
  },
  Paragraph(Vec<Inline>),
  List {
    ordered: bool,
    items:   Vec<ListItem>,
  },
  Quote(Vec<Self>),
  FencedCode(String),
  Admonition {
    title: String,
    body:  Vec<Self>,
  },
  ThematicBreak,
}

#[cfg_attr(test, derive(PartialEq, Eq))]
#[derive(Debug)]
pub struct ListItem {
  pub content:  Vec<Inline>,
  pub children: Vec<Block>,
}

#[cfg_attr(test, derive(PartialEq, Eq))]
#[derive(Debug)]
pub enum Inline {
  Text(String),
  Code(String),
  Emphasis(String),
  Strong(String),
  Link { label: String, url: String },
}

pub fn parse_markdown_blocks(text: &str) -> Vec<Block> {
  let normalized = text.replace(" :::", "\n:::");
  parse_raw_structured_blocks(&normalized)
    .unwrap_or_else(|| render_markdown(&normalized))
}

fn render_markdown(text: &str) -> Vec<Block> {
  if text.trim().is_empty() {
    return Vec::new();
  }

  let html = PROCESSOR.render(text).html;
  html_to_blocks(&html)
}

fn html_to_blocks(html: &str) -> Vec<Block> {
  let document = parse_html().one(html);
  document
    .descendants()
    .find(|node| tag(node) == Some("body"))
    .into_iter()
    .flat_map(|body| body.children())
    .filter_map(|child| node_to_block(&child))
    .collect()
}

fn flush_prose(prose: &mut String, out: &mut Vec<Block>) {
  if !prose.trim().is_empty() {
    out.extend(render_markdown(prose));
    prose.clear();
  }
}

fn collect_body<'a>(
  lines: &mut impl Iterator<Item = &'a str>,
  is_end: impl Fn(&str) -> bool,
) -> String {
  let mut body = String::new();
  for line in lines.take_while(|line| !is_end(line.trim())) {
    if !body.is_empty() {
      body.push('\n');
    }
    body.push_str(line);
  }

  body
}

// Keep legacy admonition markers and literal option code out of the prose
// renderer.
fn parse_raw_structured_blocks(text: &str) -> Option<Vec<Block>> {
  if !text.lines().any(|line| {
    let line = line.trim_start();
    line.starts_with(":::") || line.starts_with("```")
  }) {
    return None;
  }

  let mut out = Vec::new();
  let mut lines = text.lines();
  let mut prose = String::new();

  while let Some(line) = lines.next() {
    let trimmed = line.trim();
    if let Some(kind) = parse_admonition_start(trimmed) {
      flush_prose(&mut prose, &mut out);
      let body = collect_body(&mut lines, |line| line == ":::");
      out.push(Block::Admonition {
        title: kind_to_title(kind),
        body:  render_markdown(&body),
      });
    } else if trimmed.starts_with("```") {
      flush_prose(&mut prose, &mut out);
      out.push(Block::FencedCode(collect_body(&mut lines, |line| {
        line.starts_with("```")
      })));
    } else {
      if !prose.is_empty() {
        prose.push('\n');
      }
      prose.push_str(line);
    }
  }

  flush_prose(&mut prose, &mut out);

  Some(out)
}

fn parse_admonition_start(line: &str) -> Option<&str> {
  let kind = line
    .strip_prefix(":::")?
    .trim_start_matches(':')
    .trim()
    .trim_start_matches('{')
    .trim_end_matches('}')
    .trim()
    .trim_start_matches('.');

  Some(if kind.is_empty() { "note" } else { kind })
}

fn tag(node: &NodeRef) -> Option<&str> {
  node.as_element().map(|element| element.name.local.as_ref())
}

fn has_class(node: &NodeRef, class: &str) -> bool {
  node.as_element().is_some_and(|element| {
    element
      .attributes
      .borrow()
      .get("class")
      .is_some_and(|classes| {
        classes.split_ascii_whitespace().any(|part| part == class)
      })
  })
}

fn node_to_block(node: &NodeRef) -> Option<Block> {
  let block = match tag(node) {
    Some("p") => Block::Paragraph(node_to_inlines(node)),
    Some("ul") => node_to_list(node, false),
    Some("ol") => node_to_list(node, true),
    Some("blockquote") => {
      Block::Quote(
        node
          .children()
          .filter_map(|child| node_to_block(&child))
          .collect(),
      )
    },
    Some("pre") => Block::FencedCode(extract_code_block(node)),
    Some("hr") => Block::ThematicBreak,
    Some("div") if has_class(node, "admonition") => node_to_admonition(node),
    Some(name @ ("h1" | "h2" | "h3" | "h4" | "h5" | "h6")) => {
      Block::Heading {
        level:   (name.as_bytes()[1] - b'0').min(4),
        content: node_to_inlines(node),
      }
    },
    _ => {
      let text = extract_text(node);
      let text = text.trim();
      if text.is_empty() {
        return None;
      }
      Block::Paragraph(vec![Inline::Text(text.to_owned())])
    },
  };

  Some(block)
}

fn node_to_list(node: &NodeRef, ordered: bool) -> Block {
  let items = node
    .children()
    .filter(|child| tag(child) == Some("li"))
    .map(|li| {
      let mut content_nodes = Vec::new();
      let mut child_blocks = Vec::new();
      for child in li.children() {
        match tag(&child) {
          Some("ul") => child_blocks.push(node_to_list(&child, false)),
          Some("ol") => child_blocks.push(node_to_list(&child, true)),
          Some("p") => {
            if content_nodes.is_empty() {
              content_nodes.extend(child.children());
            } else {
              child_blocks.push(Block::Paragraph(node_to_inlines(&child)));
            }
          },
          None
            if child
              .as_text()
              .is_none_or(|text| text.borrow().trim().is_empty()) => {},
          _ => content_nodes.push(child),
        }
      }

      let content = nodes_to_inlines(content_nodes);

      ListItem {
        content,
        children: child_blocks,
      }
    })
    .collect();

  Block::List { ordered, items }
}

fn node_to_admonition(node: &NodeRef) -> Block {
  let mut title = node
    .as_element()
    .and_then(|element| {
      element
        .attributes
        .borrow()
        .get("class")?
        .split_ascii_whitespace()
        .find(|part| *part != "admonition")
        .map(kind_to_title)
    })
    .unwrap_or_else(|| "Note".to_string());
  let mut body = Vec::new();

  for child in node.children() {
    if tag(&child) == Some("p") && has_class(&child, "admonition-title") {
      let extracted = extract_text(&child);
      let extracted = extracted.trim();
      if !extracted.is_empty() {
        extracted.clone_into(&mut title);
      }
      continue;
    }
    body.extend(node_to_block(&child));
  }

  Block::Admonition { title, body }
}

fn kind_to_title(kind: &str) -> String {
  let mut chars = kind.chars();
  chars.next().map_or_else(
    || "Note".to_string(),
    |first| format!("{}{}", first.to_ascii_uppercase(), chars.as_str()),
  )
}

fn node_to_inlines(node: &NodeRef) -> Vec<Inline> {
  nodes_to_inlines(node.children())
}

fn nodes_to_inlines(nodes: impl IntoIterator<Item = NodeRef>) -> Vec<Inline> {
  let mut out = Vec::new();
  for child in nodes {
    if let Some(text) = child.as_text() {
      let normalized = normalize_ws(&text.borrow());
      if !normalized.is_empty() {
        out.push(Inline::Text(normalized));
      }
      continue;
    }
    let Some(element) = child.as_element() else {
      continue;
    };
    let name = element.name.local.as_ref();
    match name {
      "code" | "em" | "strong" => {
        let text = normalize_ws(&extract_text(&child));
        if !text.is_empty() {
          let span = match name {
            "code" => Inline::Code(text),
            "em" => Inline::Emphasis(text),
            _ => Inline::Strong(text),
          };
          out.push(span);
        }
      },
      "a" => {
        let label = normalize_ws(&extract_text(&child));
        if label.is_empty() {
          continue;
        }
        let attrs = element.attributes.borrow();
        let url = attrs.get("href").unwrap_or_default();
        let inline = if url.starts_with("options.html#option-")
          || has_class(&child, "option-reference")
        {
          Inline::Code(label)
        } else {
          Inline::Link {
            label,
            url: url.to_owned(),
          }
        };
        out.push(inline);
      },
      "br" => out.push(Inline::Text("\n".to_string())),
      _ => out.extend(node_to_inlines(&child)),
    }
  }
  collapse_adjacent_text(out)
}

fn collapse_adjacent_text(items: Vec<Inline>) -> Vec<Inline> {
  let mut out = Vec::new();
  for item in items {
    match (out.last_mut(), item) {
      (Some(Inline::Text(prev)), Inline::Text(next)) => {
        if !prev.ends_with(' ')
          && !next.starts_with('\n')
          && !next.starts_with(' ')
        {
          prev.push(' ');
        }
        prev.push_str(&next);
      },
      (_, other) => out.push(other),
    }
  }
  out
}

fn normalize_ws(text: &str) -> String {
  let mut out = String::new();
  let mut pending_space = false;
  for ch in text.chars() {
    if ch.is_whitespace() {
      if !out.is_empty() {
        pending_space = true;
      }
    } else {
      if pending_space {
        out.push(' ');
        pending_space = false;
      }
      out.push(ch);
    }
  }
  out
}

fn extract_text(node: &NodeRef) -> String {
  let mut text = String::new();
  append_text(node, &mut text);

  text
}

fn append_text(node: &NodeRef, text: &mut String) {
  if let Some(value) = node.as_text() {
    text.push_str(&value.borrow());
  } else if tag(node) == Some("br") {
    text.push('\n');
  } else {
    for child in node.children() {
      append_text(&child, text);
    }
  }
}

fn extract_code_block(node: &NodeRef) -> String {
  let Some(code) = node.children().find(|child| tag(child) == Some("code"))
  else {
    return extract_text(node).trim_end().to_string();
  };

  // Syntax highlighting can represent line boundaries as sibling spans.
  let mut lines = code.children().filter(|child| has_class(child, "line"));
  let mut text = lines.next().map_or_else(
    || extract_text(&code),
    |first| {
      let mut text = extract_text(&first);
      for line in lines {
        text.push('\n');
        append_text(&line, &mut text);
      }
      text
    },
  );
  text.truncate(text.trim_end().len());

  text
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn test_pdf_html_preserves_links_across_void_elements() {
    let blocks = html_to_blocks(concat!(
      "<p>Before<br><img src='ignored.png'>",
      "<a href='https://example.org/?a=>&amp;b=1'>A &amp; B</a></p>",
      "<hr><p>After &lt;done&gt;</p>",
    ));
    assert_eq!(blocks, [
      Block::Paragraph(vec![Inline::Text("Before\n".into()), Inline::Link {
        label: "A & B".into(),
        url:   "https://example.org/?a=>&b=1".into(),
      },]),
      Block::ThematicBreak,
      Block::Paragraph(vec![Inline::Text("After <done>".into())]),
    ]);
  }

  #[test]
  fn test_pdf_html_keeps_nested_and_loose_list_items() {
    let blocks = html_to_blocks(concat!(
      "<ul><li>\n<!-- comment --><p>Outer</p><p>Continuation</p>",
      "<ol><li>Inner<li>Next</ol><li>Sibling</ul>",
    ));
    let text = |value: &str| vec![Inline::Text(value.into())];
    let item = |value, children| {
      ListItem {
        content: text(value),
        children,
      }
    };
    let nested = Block::List {
      ordered: true,
      items:   vec![item("Inner", vec![]), item("Next", vec![])],
    };
    assert_eq!(blocks, [Block::List {
      ordered: false,
      items:   vec![
        item("Outer", vec![
          Block::Paragraph(text("Continuation")),
          nested
        ]),
        item("Sibling", vec![]),
      ],
    }]);
  }

  #[test]
  fn test_pdf_html_preserves_admonition_and_highlighted_code() {
    let blocks = html_to_blocks(concat!(
      "<div class='admonition warning'><p class='admonition-title'>Read \
       this</p>",
      "<pre><code><span class='line'>  &lt;x&gt;</span>\n",
      "<span class='line'>  <span>y</span></span></code></pre></div>",
    ));
    assert_eq!(blocks, [Block::Admonition {
      title: "Read this".into(),
      body:  vec![Block::FencedCode("  <x>\n  y".into())],
    }]);
  }
}
