pub mod assets;
pub mod html;
pub mod markdown;
pub mod options;
pub mod output;
pub mod postprocess;
pub mod xref;

// Re-export commonly used utilities
pub use assets::copy_assets;
pub use markdown::{
  FrontmatterParseError,
  create_processor,
  parse_page_frontmatter,
  process_markdown_files,
  process_markdown_files_with_cache,
};
pub use output::{create_fallback_index, output_path, write_legacy_redirect};
pub use xref::{
  AnchorEntry,
  AnchorRegistry,
  apply_cross_page_link_rewrites,
  build_anchor_registry,
};
