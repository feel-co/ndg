use std::{fmt::Write, path::Path};

use ndg_nixdoc::NixDocEntry;

/// Encode separators and literal dots the same way in library anchor IDs.
pub(crate) fn entry_id(attr_path: &[String]) -> String {
  let mut id = String::new();
  for (index, part) in attr_path
    .iter()
    .flat_map(|part| part.split('.'))
    .enumerate()
  {
    if index != 0 {
      id.push_str("--");
    }
    id.push_str(part);
  }
  id
}

pub(crate) struct LibDocPage<'a> {
  entries:  Vec<LibDocEntryView<'a>>,
  revision: &'a str,
}

struct LibDocEntryView<'a> {
  entry:     &'a NixDocEntry,
  attr_path: String,
  id:        String,
}

impl<'a> LibDocPage<'a> {
  pub(crate) fn new(entries: &'a [NixDocEntry], revision: &'a str) -> Self {
    Self {
      entries: entries
        .iter()
        .map(|entry| {
          let attr_path = entry.attr_path.join(".");
          LibDocEntryView {
            entry,
            id: entry_id(&entry.attr_path),
            attr_path,
          }
        })
        .collect(),
      revision,
    }
  }

  #[must_use]
  pub(crate) fn entries_html(&self) -> String {
    let mut html = String::new();
    for view in &self.entries {
      let entry = view.entry;
      let id = html_escape::encode_safe(&view.id);
      let attr_path_escaped = html_escape::encode_text(&view.attr_path);

      let _ = write!(html, "<section class=\"lib-entry\" id=\"{id}\">");
      let _ = write!(
        html,
        "<h3 class=\"lib-entry-name\"><a class=\"lib-entry-anchor\" \
         href=\"#{id}\">{attr_path_escaped}</a></h3>"
      );

      if let Some(doc) = &entry.doc {
        if let Some(type_sig) = &doc.type_sig {
          let escaped = html_escape::encode_text(type_sig);
          let _ = write!(
            html,
            "<div class=\"lib-entry-type\"><code>{escaped}</code></div>"
          );
        }

        if !doc.description.is_empty() {
          let description = html_escape::encode_text(&doc.description);
          let _ = write!(
            html,
            "<div class=\"lib-entry-description\">{description}</div>"
          );
        }

        if !doc.arguments.is_empty() {
          let _ = write!(
            html,
            "<div class=\"lib-entry-arguments\"><h4>Arguments</h4><dl>"
          );
          for arg in &doc.arguments {
            let name = html_escape::encode_text(&arg.name);
            let arg_desc = html_escape::encode_text(&arg.description);
            let _ =
              write!(html, "<dt><code>{name}</code></dt><dd>{arg_desc}</dd>");
          }
          let _ = write!(html, "</dl></div>");
        }

        if !doc.examples.is_empty() {
          let _ =
            write!(html, "<div class=\"lib-entry-examples\"><h4>Examples</h4>");
          for ex in &doc.examples {
            let lang =
              html_escape::encode_safe(ex.language.as_deref().unwrap_or("nix"));
            let code = html_escape::encode_text(&ex.code);
            let _ = write!(
              html,
              "<pre><code class=\"language-{lang}\">{code}</code></pre>"
            );
          }
          let _ = write!(html, "</div>");
        }

        if doc.is_deprecated {
          let _ = write!(html, "<div class=\"lib-entry-deprecated\">");
          if let Some(notice) = &doc.deprecation_notice {
            let notice_escaped = html_escape::encode_text(notice);
            let _ = write!(
              html,
              "<p><strong>Deprecated:</strong> {notice_escaped}</p>"
            );
          } else {
            let _ = write!(html, "<p><strong>Deprecated</strong></p>");
          }
          let _ = write!(html, "</div>");
        }

        if !doc.notes.is_empty() {
          let _ =
            write!(html, "<div class=\"lib-entry-notes\"><h4>Notes</h4><ul>");
          for note in &doc.notes {
            let note_escaped = html_escape::encode_text(note);
            let _ = write!(html, "<li>{note_escaped}</li>");
          }
          let _ = write!(html, "</ul></div>");
        }

        if !doc.warnings.is_empty() {
          let _ = write!(
            html,
            "<div class=\"lib-entry-warnings\"><h4>Warnings</h4><ul>"
          );
          for warning in &doc.warnings {
            let warning_escaped = html_escape::encode_text(warning);
            let _ = write!(html, "<li>{warning_escaped}</li>");
          }
          let _ = write!(html, "</ul></div>");
        }
      }

      let file_path = &entry.location.file;
      let file_str = file_path.display().to_string();
      let file_display = html_escape::encode_text(&file_str);

      let (display, url) = format_location(file_path, self.revision);

      if let Some(link) = url {
        let link_escaped = html_escape::encode_safe(&link);
        let display_escaped = html_escape::encode_text(&display);
        let _ = write!(
          html,
          "  <div class=\"lib-entry-declared\">Declared in: <code><a \
           href=\"{link_escaped}\" \
           target=\"_blank\">{display_escaped}</a></code></div>"
        );
      } else {
        let _ = write!(
          html,
          "  <div class=\"lib-entry-declared\">Declared in: \
           <code>{file_display}</code></div>"
        );
      }
      let _ = write!(html, "</section>");
    }
    html
  }

  #[must_use]
  pub(crate) fn toc_html(&self) -> String {
    let mut html = String::new();
    for view in &self.entries {
      let id = html_escape::encode_safe(&view.id);
      let attr_path = html_escape::encode_text(&view.attr_path);
      let _ = writeln!(html, "<li><a href=\"#{id}\">{attr_path}</a></li>");
    }
    html
  }
}

fn format_location(
  file_path: &Path,
  revision: &str,
) -> (String, Option<String>) {
  debug_assert!(!revision.is_empty(), "revision must not be empty");
  let path_str = file_path.to_string_lossy().to_string();

  if path_str.starts_with('/') {
    (path_str, None)
  } else {
    // When revision is "local" or unexpectedly empty, fall back to the
    // nixpkgs default branch. The branch name is hardcoded to "master"
    // (the historical nixpkgs default); if nixpkgs ever renames its default
    // branch this constant will need updating.
    let effective_revision = if revision == "local" || revision.is_empty() {
      "master"
    } else {
      revision
    };
    let url = format!(
      "https://github.com/NixOS/nixpkgs/blob/{effective_revision}/{path_str}"
    );
    let display = format!("<nixpkgs/{path_str}>");
    (display, Some(url))
  }
}
