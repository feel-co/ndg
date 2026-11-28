//! Extract navigation and asset references before rendering Markdown.

use comrak::{Arena, nodes::NodeValue, options::Options, parse_document};
use kuchikikiki::iter::NodeIterator;
use tendril::TendrilSink;

use crate::processor::core::{
  SRCSET_ATTRIBUTES,
  URL_ATTRIBUTES,
  is_navigation_url_attribute,
  srcset_urls,
};

/// The type of a source reference.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ReferenceKind {
  /// A navigation link.
  Link,
  /// A media or other resource reference.
  Asset,
}

/// A parsed URL and its location in Markdown source.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SourceReference {
  /// The parsed URL, without resolving it against a base path.
  pub url:    String,
  /// The one-based source line.
  pub line:   usize,
  /// The one-based source column.
  pub column: usize,
  /// The reference type.
  pub kind:   ReferenceKind,
}

/// Extract links and assets from Markdown and embedded HTML.
///
/// This scans the original input without applying NDG-specific extensions or
/// URL rewriting. Locations are one-based: Markdown references use the parser's
/// source positions, and raw HTML references share the start of their HTML
/// node.
///
/// # Examples
///
/// ```
/// use ndg_commonmark::{ReferenceKind, source_references};
///
/// let references = source_references("![Logo](logo.svg)");
/// assert_eq!(references[0].url, "logo.svg");
/// assert_eq!(references[0].line, 1);
/// assert_eq!(references[0].kind, ReferenceKind::Asset);
/// ```
#[must_use]
pub fn source_references(markdown: &str) -> Vec<SourceReference> {
  let arena = Arena::new();
  let root = parse_document(&arena, markdown, &Options::default());
  let mut references = Vec::new();
  for node in root.descendants() {
    let data = node.data.borrow();
    let start = data.sourcepos.start;
    let (url, kind) = match &data.value {
      NodeValue::Link(link) => (&link.url, ReferenceKind::Link),
      NodeValue::Image(image) => (&image.url, ReferenceKind::Asset),
      value => {
        let html = match value {
          NodeValue::HtmlInline(html) => html,
          NodeValue::HtmlBlock(block) => &block.literal,
          _ => continue,
        };
        collect_html_references(
          html,
          start.line,
          start.column,
          &mut references,
        );
        continue;
      },
    };
    references.push(SourceReference {
      url: url.clone(),
      line: start.line,
      column: start.column,
      kind,
    });
  }
  references
}

fn collect_html_references(
  html: &str,
  line: usize,
  column: usize,
  references: &mut Vec<SourceReference>,
) {
  let document = kuchikikiki::parse_html().one(html);
  for element in document.descendants().elements() {
    let tag = element.name.local.as_ref();
    let attributes = element.attributes.borrow();
    for &(element_tag, attribute) in URL_ATTRIBUTES {
      if element_tag == tag
        && let Some(url) = attributes.get(attribute)
      {
        let kind = if is_navigation_url_attribute(tag, attribute) {
          ReferenceKind::Link
        } else {
          ReferenceKind::Asset
        };
        references.push(SourceReference {
          url: url.to_owned(),
          line,
          column,
          kind,
        });
      }
    }

    if SRCSET_ATTRIBUTES.contains(&tag)
      && let Some(value) = attributes.get("srcset")
    {
      references.extend(srcset_urls(value).map(|(_, url)| {
        SourceReference {
          url: url.to_owned(),
          line,
          column,
          kind: ReferenceKind::Asset,
        }
      }));
    }
  }
}
