//! Lay out document blocks and serialize the resulting PDF pages.

use std::mem;

use printpdf::{
  BuiltinFont,
  Color,
  Line,
  LinePoint,
  Mm,
  Op,
  PaintMode,
  PdfDocument,
  PdfFontHandle,
  PdfPage,
  PdfSaveOptions,
  Point,
  Pt,
  Rect,
  Rgb,
  TextItem,
  WindingOrder,
};

use super::content::{Block, Inline, ListItem};

/// Transliterate a string to the `WinAnsiEncoding` (Windows-1252) subset that
/// PDF built-in fonts support. Characters outside Latin-1 that appear in
/// `WinAnsiEncoding`'s 0x80-0x9F range are mapped to ASCII equivalents;
/// anything else that cannot be represented falls back to `?`.
fn sanitize_for_pdf(s: &str) -> String {
  let mut out = String::with_capacity(s.len());
  for c in s.chars() {
    match c as u32 {
      0x00A0 => out.push(' '),
      0x0000..=0x007F | 0x00A1..=0x00FF => out.push(c),
      0x0152 => out.push_str("OE"),
      0x0153 => out.push_str("oe"),
      0x0160 => out.push('S'),
      0x0161 => out.push('s'),
      0x0178 => out.push('Y'),
      0x017D => out.push('Z'),
      0x017E => out.push('z'),
      0x0192 => out.push('f'),
      0x02C6 => out.push('^'),
      0x02DC => out.push('~'),
      0x2013 => out.push('-'),
      0x2014 => out.push_str("--"),
      0x2018 | 0x2019 => out.push('\''),
      0x201A => out.push(','),
      0x201C..=0x201E => out.push('"'),
      0x2020 => out.push('+'),
      0x2021 => out.push_str("++"),
      0x2022 => out.push('*'),
      0x2026 => out.push_str("..."),
      0x2039 => out.push('<'),
      0x203A => out.push('>'),
      0x20AC => out.push_str("EUR"),
      0x2122 => out.push_str("(tm)"),
      _ => out.push('?'),
    }
  }
  out
}

pub fn render_pdf(blocks: &[Block]) -> Vec<u8> {
  let mut builder = PdfBuilder::new();
  for block in blocks {
    builder.render_block(block);
  }
  builder.finish()
}

#[derive(Clone, Copy)]
enum FontKind {
  Regular,
  Bold,
  Italic,
  Code,
}

const fn font_handle(kind: FontKind) -> PdfFontHandle {
  PdfFontHandle::Builtin(match kind {
    FontKind::Regular => BuiltinFont::Helvetica,
    FontKind::Bold => BuiltinFont::HelveticaBold,
    FontKind::Italic => BuiltinFont::HelveticaOblique,
    FontKind::Code => BuiltinFont::Courier,
  })
}

const fn char_width_factor(kind: FontKind) -> f32 {
  match kind {
    FontKind::Regular | FontKind::Italic => 0.50,
    FontKind::Bold => 0.56,
    FontKind::Code => 0.60,
  }
}

#[expect(
  clippy::cast_precision_loss,
  reason = "char count to f32 for text width estimation is approximate by \
            design"
)]
fn text_width_pt(text: &str, kind: FontKind, size: f32) -> f32 {
  text.chars().count() as f32 * size * char_width_factor(kind)
}

#[derive(Clone)]
struct Word {
  text: String,
  font: FontKind,
}

fn inlines_to_words(inlines: &[Inline]) -> Vec<Word> {
  let mut words = Vec::new();
  for inline in inlines {
    match inline {
      Inline::Text(t) => {
        for w in t.split_whitespace() {
          words.push(Word {
            text: sanitize_for_pdf(w),
            font: FontKind::Regular,
          });
        }
      },
      Inline::Code(t) if !t.trim().is_empty() => {
        words.push(Word {
          text: sanitize_for_pdf(t),
          font: FontKind::Code,
        });
      },
      Inline::Emphasis(t) => {
        for w in t.split_whitespace() {
          words.push(Word {
            text: sanitize_for_pdf(w),
            font: FontKind::Italic,
          });
        }
      },
      Inline::Strong(t) => {
        for w in t.split_whitespace() {
          words.push(Word {
            text: sanitize_for_pdf(w),
            font: FontKind::Bold,
          });
        }
      },
      Inline::Link { label, url } => {
        for w in label.split_whitespace() {
          words.push(Word {
            text: sanitize_for_pdf(w),
            font: FontKind::Regular,
          });
        }
        if !url.is_empty() {
          words.push(Word {
            text: format!("({url})"),
            font: FontKind::Regular,
          });
        }
      },
      Inline::Code(_) => {},
    }
  }
  words
}

/// Returns each line as a vec of indices into `words`.
fn wrap_words(words: &[Word], max_w: f32, size: f32) -> Vec<Vec<usize>> {
  let space = size * 0.28;
  let mut lines: Vec<Vec<usize>> = Vec::new();
  let mut line: Vec<usize> = Vec::new();
  let mut line_w = 0.0f32;

  for (i, word) in words.iter().enumerate() {
    let w = text_width_pt(&word.text, word.font, size);
    let gap = if line.is_empty() { 0.0 } else { space };
    if !line.is_empty() && line_w + gap + w > max_w {
      lines.push(mem::take(&mut line));
      line_w = 0.0;
    }
    line_w += (if line.is_empty() { 0.0 } else { space }) + w;
    line.push(i);
  }
  if !line.is_empty() {
    lines.push(line);
  }
  lines
}

struct PdfBuilder {
  doc:      PdfDocument,
  page_ops: Vec<Op>,
  y:        f32,
  page_num: usize,
}

impl PdfBuilder {
  const PAGE_W: f32 = 595.28; // 210 mm
  const PAGE_H: f32 = 841.89; // 297 mm
  const ML: f32 = 51.02; // 18 mm left margin
  const MT: f32 = 45.35; // 16 mm top margin
  const MB: f32 = 45.35; // 16 mm bottom margin
  const CW: f32 = Self::PAGE_W - Self::ML - 51.02; // content width (18 mm right margin)
  const BS: f32 = 10.8; // body font size (pt)
  const BH: f32 = 15.3; // body line height (BS * 1.42)

  fn new() -> Self {
    Self {
      doc:      PdfDocument::new(""),
      page_ops: Vec::new(),
      y:        Self::PAGE_H - Self::MT,
      page_num: 0,
    }
  }

  fn rgb(r: u8, g: u8, b: u8) -> Color {
    Color::Rgb(Rgb {
      r:           f32::from(r) / 255.0,
      g:           f32::from(g) / 255.0,
      b:           f32::from(b) / 255.0,
      icc_profile: None,
    })
  }

  fn flush_page(&mut self) {
    if !self.page_ops.is_empty() {
      let ops = mem::take(&mut self.page_ops);
      self.doc.pages.push(PdfPage::new(Mm(210.0), Mm(297.0), ops));
    }
  }

  fn new_page(&mut self) {
    self.flush_page();
    self.y = Self::PAGE_H - Self::MT;
    self.page_num += 1;
  }

  fn check_space(&mut self, needed: f32) {
    if self.y - needed < Self::MB {
      self.new_page();
    }
  }

  fn emit_words(
    &mut self,
    words: &[Word],
    indices: &[usize],
    x: f32,
    y: f32,
    size: f32,
    col: Color,
  ) {
    if indices.is_empty() {
      return;
    }
    self.page_ops.push(Op::StartTextSection);
    self.page_ops.push(Op::SetFillColor { col });
    self.page_ops.push(Op::SetTextCursor {
      pos: Point { x: Pt(x), y: Pt(y) },
    });
    let mut first = true;
    for &i in indices {
      let word = &words[i];
      let text = if first {
        word.text.clone()
      } else {
        format!(" {}", word.text)
      };
      first = false;
      self.page_ops.push(Op::SetFont {
        font: font_handle(word.font),
        size: Pt(size),
      });
      self.page_ops.push(Op::ShowText {
        items: vec![TextItem::Text(text)],
      });
    }
    self.page_ops.push(Op::EndTextSection);
  }

  fn render_text_block(
    &mut self,
    words: &[Word],
    x: f32,
    max_w: f32,
    size: f32,
    line_h: f32,
  ) {
    for indices in wrap_words(words, max_w, size) {
      self.check_space(line_h);
      self.emit_words(words, &indices, x, self.y, size, Self::rgb(17, 24, 39));
      self.y -= line_h;
    }
  }

  fn render_block(&mut self, block: &Block) {
    match block {
      Block::Heading { level, content } => self.render_heading(*level, content),
      Block::Paragraph(inlines) => {
        let words = inlines_to_words(inlines);
        if words.is_empty() {
          return;
        }
        self.render_text_block(&words, Self::ML, Self::CW, Self::BS, Self::BH);
        self.y -= 4.0;
      },
      Block::List { ordered, items } => {
        self.render_list(*ordered, items, Self::ML);
      },
      Block::Quote(children) => self.render_quote(children),
      Block::FencedCode(code) => self.render_code(code),
      Block::Admonition { title, body } => self.render_admonition(title, body),
      Block::ThematicBreak => self.render_hr(),
    }
  }

  fn render_heading(&mut self, level: u8, content: &[Inline]) {
    let (size, above, below) = match level {
      1 => (22.0_f32, 0.0_f32, 8.0_f32),
      2 => (14.0, 14.0, 6.0),
      _ => (11.0, 8.0, 4.0),
    };
    let line_h = size * 1.3;

    self.y -= above;

    let words: Vec<Word> = content
      .iter()
      .flat_map(|inline| {
        let text = match inline {
          Inline::Text(t)
          | Inline::Code(t)
          | Inline::Emphasis(t)
          | Inline::Strong(t) => t.as_str(),
          Inline::Link { label, .. } => label.as_str(),
        };
        text
          .split_whitespace()
          .filter(|w| !w.is_empty())
          .map(|w| {
            Word {
              text: sanitize_for_pdf(w),
              font: FontKind::Bold,
            }
          })
          .collect::<Vec<_>>()
      })
      .collect();

    for indices in wrap_words(&words, Self::CW, size) {
      self.check_space(line_h);
      self.emit_words(
        &words,
        &indices,
        Self::ML,
        self.y,
        size,
        Self::rgb(17, 24, 39),
      );
      self.y -= line_h;
    }

    if level == 1 {
      let rule_y = line_h.mul_add(0.5, self.y);
      self.draw_line(
        Self::ML,
        rule_y,
        Self::ML + Self::CW,
        rule_y,
        1.2,
        Self::rgb(17, 24, 39),
      );
      self.y -= 4.0;
    }

    self.y -= below;
  }

  fn render_list(&mut self, ordered: bool, items: &[ListItem], x: f32) {
    let indent = 14.0_f32;
    let text_x = x + indent;
    let max_w = Self::ML + Self::CW - text_x;

    for (i, item) in items.iter().enumerate() {
      let marker = if ordered {
        format!("{}.", i + 1)
      } else {
        "-".to_string()
      };

      let content_words = inlines_to_words(&item.content);
      let content_lines = wrap_words(&content_words, max_w, Self::BS);
      let lines_count = content_lines.len().max(1);

      #[expect(
        clippy::cast_precision_loss,
        reason = "line count to f32 for layout spacing is approximate by \
                  design"
      )]
      self.check_space(Self::BH * lines_count as f32);

      let mword = vec![Word {
        text: marker,
        font: FontKind::Regular,
      }];
      self.emit_words(&mword, &[0], x, self.y, Self::BS, Self::rgb(17, 24, 39));

      if !content_words.is_empty() {
        for (li, indices) in content_lines.iter().enumerate() {
          if li > 0 {
            self.y -= Self::BH;
          }
          self.emit_words(
            &content_words,
            indices,
            text_x,
            self.y,
            Self::BS,
            Self::rgb(17, 24, 39),
          );
        }
      }
      self.y -= Self::BH;

      for child in &item.children {
        match child {
          Block::List { ordered, items } => {
            self.render_list(*ordered, items, text_x);
          },
          _ => self.render_block(child),
        }
      }
    }
    self.y -= 4.0;
  }

  fn render_quote(&mut self, children: &[Block]) {
    let start_y = self.y;
    for child in children {
      self.render_block(child);
    }
    let end_y = self.y;
    if start_y > end_y {
      self.draw_line(
        Self::ML + 2.0,
        start_y,
        Self::ML + 2.0,
        end_y,
        2.2,
        Self::rgb(148, 163, 184),
      );
    }
  }

  #[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "positive page dimensions bound the number of whole code lines"
  )]
  fn render_code(&mut self, code: &str) {
    let usable_height = Self::PAGE_H - Self::MT - Self::MB;
    let lines_per_page = (2.0_f32.mul_add(-Self::CODE_PAD, usable_height)
      / Self::CODE_LINE_H) as usize;
    let mut lines = code.lines();
    loop {
      // Measure at most one page before drawing its background.
      let count = lines.clone().take(lines_per_page).count();
      if count == 0 {
        break;
      }
      self.render_code_chunk(lines.by_ref().take(count), count);
    }
  }

  const CODE_SIZE: f32 = 9.4;
  const CODE_LINE_H: f32 = Self::CODE_SIZE * 1.32;
  const CODE_PAD: f32 = 7.0;

  #[expect(
    clippy::suboptimal_flops,
    clippy::cast_precision_loss,
    reason = "layout arithmetic uses approximate point measurements"
  )]
  fn render_code_chunk<'a>(
    &mut self,
    lines: impl Iterator<Item = &'a str>,
    line_count: usize,
  ) {
    let pad = Self::CODE_PAD;
    let bar_w = 3.2;
    let total_h = line_count as f32 * Self::CODE_LINE_H + 2.0 * pad;

    self.check_space(total_h);

    let box_y = self.y - total_h;

    self.page_ops.push(Op::SaveGraphicsState);
    self.page_ops.push(Op::SetFillColor {
      col: Self::rgb(0xF3, 0xF6, 0xFA),
    });
    self.page_ops.push(Op::DrawRectangle {
      rectangle: Rect {
        x:             Pt(Self::ML - pad),
        y:             Pt(box_y),
        width:         Pt(Self::CW + 2.0 * pad),
        height:        Pt(total_h),
        mode:          Some(PaintMode::Fill),
        winding_order: Some(WindingOrder::NonZero),
      },
    });
    self.page_ops.push(Op::SetFillColor {
      col: Self::rgb(0x33, 0x41, 0x55),
    });
    self.page_ops.push(Op::DrawRectangle {
      rectangle: Rect {
        x:             Pt(Self::ML - pad),
        y:             Pt(box_y),
        width:         Pt(bar_w),
        height:        Pt(total_h),
        mode:          Some(PaintMode::Fill),
        winding_order: Some(WindingOrder::NonZero),
      },
    });
    self.page_ops.push(Op::RestoreGraphicsState);

    self.y -= pad;
    for line in lines {
      self.page_ops.push(Op::StartTextSection);
      self.page_ops.push(Op::SetFillColor {
        col: Self::rgb(17, 24, 39),
      });
      self.page_ops.push(Op::SetFont {
        font: PdfFontHandle::Builtin(BuiltinFont::Courier),
        size: Pt(Self::CODE_SIZE),
      });
      self.page_ops.push(Op::SetTextCursor {
        pos: Point {
          x: Pt(Self::ML),
          y: Pt(self.y),
        },
      });
      self.page_ops.push(Op::ShowText {
        items: vec![TextItem::Text(sanitize_for_pdf(line))],
      });
      self.page_ops.push(Op::EndTextSection);
      self.y -= Self::CODE_LINE_H;
    }
    self.y -= pad + 8.0;
  }

  fn render_admonition(&mut self, title: &str, body: &[Block]) {
    let bar_w = 4.0_f32;
    let pad_l = 10.0_f32;
    let pad_t = 6.0_f32;
    let pad_b = 4.0_f32;
    let t_size = 10.4_f32;
    let t_line_h = t_size * 1.4;

    let start_y = self.y;
    let start_page = self.page_num;
    let ops_start = self.page_ops.len();

    self.y -= pad_t;

    let tw = vec![Word {
      text: sanitize_for_pdf(&title.to_uppercase()),
      font: FontKind::Bold,
    }];
    self.check_space(t_line_h);
    self.emit_words(
      &tw,
      &[0],
      Self::ML + bar_w + pad_l,
      self.y,
      t_size,
      Self::rgb(0x5F, 0x31, 0x06),
    );
    self.y -= t_line_h + 3.0;

    for child in body {
      self.render_block(child);
    }
    self.y -= pad_b;

    let end_y = self.y;
    let height = start_y - end_y;

    if height > 0.0 && self.page_num == start_page {
      let content_ops: Vec<Op> = self.page_ops.drain(ops_start..).collect();

      self.page_ops.push(Op::SaveGraphicsState);
      self.page_ops.push(Op::SetFillColor {
        col: Self::rgb(0xFF, 0xF7, 0xDF),
      });
      self.page_ops.push(Op::DrawRectangle {
        rectangle: Rect {
          x:             Pt(Self::ML),
          y:             Pt(end_y),
          width:         Pt(Self::CW),
          height:        Pt(height),
          mode:          Some(PaintMode::Fill),
          winding_order: Some(WindingOrder::NonZero),
        },
      });
      self.page_ops.push(Op::SetFillColor {
        col: Self::rgb(0xCF, 0x6F, 0x12),
      });
      self.page_ops.push(Op::DrawRectangle {
        rectangle: Rect {
          x:             Pt(Self::ML),
          y:             Pt(end_y),
          width:         Pt(bar_w),
          height:        Pt(height),
          mode:          Some(PaintMode::Fill),
          winding_order: Some(WindingOrder::NonZero),
        },
      });
      self.page_ops.push(Op::RestoreGraphicsState);
      self.page_ops.extend(content_ops);
    }

    self.y -= 8.0;
  }

  fn render_hr(&mut self) {
    self.y -= 6.0;
    self.check_space(2.0);
    self.draw_line(
      Self::ML,
      self.y,
      Self::ML + Self::CW,
      self.y,
      0.8,
      Self::rgb(0xCB, 0xD5, 0xE1),
    );
    self.y -= 8.0;
  }

  fn draw_line(
    &mut self,
    x1: f32,
    y1: f32,
    x2: f32,
    y2: f32,
    width: f32,
    col: Color,
  ) {
    self.page_ops.push(Op::SaveGraphicsState);
    self
      .page_ops
      .push(Op::SetOutlineThickness { pt: Pt(width) });
    self.page_ops.push(Op::SetOutlineColor { col });
    self.page_ops.push(Op::DrawLine {
      line: Line {
        points:    vec![
          LinePoint {
            p:      Point {
              x: Pt(x1),
              y: Pt(y1),
            },
            bezier: false,
          },
          LinePoint {
            p:      Point {
              x: Pt(x2),
              y: Pt(y2),
            },
            bezier: false,
          },
        ],
        is_closed: false,
      },
    });
    self.page_ops.push(Op::RestoreGraphicsState);
  }

  fn finish(mut self) -> Vec<u8> {
    self.flush_page();
    let mut warnings = Vec::new();
    self.doc.save(&PdfSaveOptions::default(), &mut warnings)
  }
}

#[cfg(test)]
mod tests {
  use super::*;
  use crate::content::parse_markdown_blocks;

  #[test]
  fn test_render_produces_valid_pdf() {
    let blocks = parse_markdown_blocks(
      "# Title\n\nUse `null` or `pkgs.something`.\n\n::: {.note}\nImportant \
       note.\n:::\n\n```nix\nhjem.linker = null;\n```",
    );
    let bytes = render_pdf(&blocks);
    assert!(bytes.starts_with(b"%PDF-"), "missing PDF header");
  }
}
