//! Resolve local source URLs against a site's published routes and anchors.

use std::{
  borrow::Cow,
  path::{Component, Path, PathBuf},
};

use kuchikikiki::{parse_html, traits::TendrilSink};
use ndg_commonmark::ReferenceKind;
use ndg_utils::html::page_file;
use percent_encoding::percent_decode_str;
use rustc_hash::{FxHashMap, FxHashSet};

pub struct LinkIssue {
  pub code:    &'static str,
  pub message: String,
}

enum Target {
  Page(usize),
  Asset,
  Ambiguous,
}

#[derive(Default)]
pub struct Site {
  routes:   FxHashMap<PathBuf, Target>,
  pages:    Vec<FxHashSet<String>>,
  headings: FxHashMap<String, FxHashSet<PathBuf>>,
}

impl Site {
  fn add_route(&mut self, path: PathBuf, target: Target) {
    self
      .routes
      .entry(path)
      .and_modify(|entry| *entry = Target::Ambiguous)
      .or_insert(target);
  }

  pub fn add_page(
    &mut self,
    logical: &Path,
    pretty: bool,
    anchors: FxHashSet<String>,
  ) {
    let Some(logical) = normalize(Path::new(""), logical) else {
      return;
    };
    let physical = page_file(&logical, pretty);
    let index = self.pages.len();
    self.pages.push(anchors);
    // Directory URLs and legacy `.html` URLs resolve alongside physical files.
    if let Some(directory) = physical
      .parent()
      .filter(|_| physical.ends_with("index.html"))
    {
      self.add_route(directory.to_path_buf(), Target::Page(index));
    }
    if physical != logical {
      self.add_route(physical, Target::Page(index));
    }
    self.add_route(logical, Target::Page(index));
  }

  pub fn add_global_anchor(&mut self, logical: &Path, id: &str) {
    if !id.is_empty() {
      self
        .headings
        .entry(id.to_owned())
        .or_default()
        .insert(logical.to_path_buf());
    }
  }

  pub fn add_asset(&mut self, path: &Path) {
    if let Some(path) = normalize(Path::new(""), path) {
      self.add_route(path, Target::Asset);
    }
  }

  pub fn check(
    &self,
    url: &str,
    kind: ReferenceKind,
    logical: &Path,
  ) -> Option<LinkIssue> {
    let url = url.trim();
    if external(url) {
      return None;
    }
    let (before_fragment, fragment) = url
      .split_once('#')
      .map_or((url, None), |(path, id)| (path, Some(id)));
    let raw_path = before_fragment.split('?').next().unwrap_or_default();
    let fail = |code, reason| {
      Some(LinkIssue {
        code,
        message: format!("{reason}: '{url}'"),
      })
    };
    let Some(path) = decode(raw_path) else {
      return fail("link.invalid", "Invalid URL path");
    };
    let id = match fragment {
      Some(fragment) => {
        match decode(fragment) {
          Some(id) => id,
          None => return fail("link.invalid", "Invalid URL fragment"),
        }
      },
      None => "".into(),
    };
    let route = if path.is_empty() {
      self.routes.get(logical)
    } else {
      let base = if raw_path.starts_with('/') {
        Path::new("")
      } else {
        logical.parent().unwrap_or_else(|| Path::new(""))
      };
      let Some(mut target) =
        normalize(base, Path::new(path.trim_start_matches('/')))
      else {
        return fail("link.invalid", "URL escapes the site root");
      };
      if kind == ReferenceKind::Link
        && Path::new(raw_path)
          .extension()
          .is_some_and(|ext| ext.eq_ignore_ascii_case("md"))
      {
        target.set_extension("html");
      }
      self.routes.get(&target)
    };
    let page = match route {
      Some(Target::Page(index)) => *index,
      Some(Target::Asset) => return None,
      Some(Target::Ambiguous) => {
        return fail("link.ambiguous", "Multiple outputs match this URL");
      },
      None => {
        return fail("link.missing", "No published file matches this URL");
      },
    };
    if id.is_empty()
      || (kind == ReferenceKind::Link && id.eq_ignore_ascii_case("top"))
      || self.pages[page].contains(id.as_ref())
    {
      return None;
    }
    // Bare fragments can resolve to a heading on another page when unique.
    if kind == ReferenceKind::Link && before_fragment.is_empty() {
      match self.headings.get(id.as_ref()).map_or(0, FxHashSet::len) {
        0 => {},
        1 => return None,
        _ => {
          return fail("link.ambiguous", "Multiple pages contain this heading");
        },
      }
    }
    fail(
      "link.anchor",
      "The target page does not contain this anchor",
    )
  }
}

pub fn anchors(html: &str) -> FxHashSet<String> {
  let document = parse_html().one(html);
  document
    .descendants()
    .filter_map(|node| {
      let element = node.as_element()?;
      element.attributes.borrow().get("id").map(str::to_owned)
    })
    .collect()
}

fn normalize(base: &Path, path: &Path) -> Option<PathBuf> {
  let mut result = base.to_path_buf();
  for component in path.components() {
    match component {
      Component::Normal(name) => result.push(name),
      Component::CurDir => {},
      Component::ParentDir if result.pop() => {},
      _ => return None,
    }
  }
  Some(result)
}

fn decode(raw: &str) -> Option<Cow<'_, str>> {
  if raw.bytes().enumerate().any(|(i, byte)| {
    byte == b'%'
      && !raw
        .as_bytes()
        .get(i + 1..i + 3)
        .is_some_and(|hex| hex.iter().all(u8::is_ascii_hexdigit))
  }) {
    return None;
  }
  let decoded = percent_decode_str(raw).decode_utf8().ok()?;
  (!decoded.chars().any(|ch| ch.is_control() || ch == '\\')).then_some(decoded)
}

fn external(url: &str) -> bool {
  url.starts_with("//")
    || url.split_once(':').is_some_and(|(scheme, _)| {
      let mut bytes = scheme.bytes();
      bytes
        .next()
        .is_some_and(|first| first.is_ascii_alphabetic())
        && bytes.all(|byte| {
          byte.is_ascii_alphanumeric() || matches!(byte, b'+' | b'-' | b'.')
        })
    })
}
