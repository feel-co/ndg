<!-- markdownlint-disable MD013 MD024 -->

# NDG Changelog

<!--
If you are a contributor looking at this document, then chances are that you're working
on a pull request. You are requested to add your changes under the "Unreleased" section
as tags will be created at the discretion of maintainers. If your changes fix an
existing bug, you must describe the new behaviour (ideally in comparison to the
old one) and put it under the "Fixed" subsection. Link the relevant open issue
if there is one. Otherwise, general-purpose changes can be put in the "Changed"
section or, if it's just to remove code or functionality, under the "Removed"
section.
-->

[Keep a Changelog]: https://keepachangelog.com/en/1.1.0/
[Semantic Versioning]: https://semver.org/spec/v2.0.0.html

This is the NDG changelog, aiming to describe changes that occurred within the
codebase to the extent that concerns _both users and contributors alike_. As
`feel-co/ndg` is a repository containing more than one project (i.e., a
monorepo) and this document tracks all notable changes regardless of the
affected project and the scope.

NDG strictly adheres to [Semantic Versioning], and the changelog format below is
a streamlined variant of the [Keep a Changelog] spec. Notable changes are:

- All sections except for `Changed`, `Added`, `Removed` and `Fixed` have been
  ignored.
- Release date is not tracked

If adding a new entry, make sure that your changes are **under the correct tag**
(or `[Unreleased]`) and that you document ONLY the critical, user-facing
changes.

## [Unreleased]

## [2.11.0]

`ndg-commonmark` was moved to 3.0.0 in this release because its public API has
breaking changes.

### Breaking Changes

- `syntax_queries_path` is now a configuration error unless NDG is built with
  the deprecated `syntastica` feature. Remove the option, or build with
  `--no-default-features --features commonmark-ndg,nixdoc,syntastica`.
- `script_paths` entries that share a file name are now an error. Before, they
  overwrote each other in `assets/`.
- `ndg-commonmark` 3.0.0:
  - The `syntect` feature, `SyntectHighlighter`, `create_syntect_manager`, and
    `SyntaxError::MutuallyExclusiveBackends` are removed.
  - The default backend is Giallo, which uses different theme names. An unknown
    name falls back to `dark-plus`.
  - `AstTransformer` and `extract_inline_text` use the `AstNode` type of Comrak
    1.4 (previously 0.55).
  - `MarkdownExtension::Smart` and `SyntaxError::UnsupportedQueries` are new
    variants, so exhaustive matches must handle them.

### Added

- `ndg html --watch` rebuilds a local preview when inputs change and reloads the
  browser after a successful build. A failed rebuild leaves the last successful
  output available. Requires the `serve` build feature.
- `ndg diagnose` checks configuration, configured paths, Markdown frontmatter,
  and duplicate anchors without writing output. Use `--json` for CI or editors.
- `link_validation` checks local links, anchors, and asset references in
  Markdown and inline HTML. It defaults to `"off"`; `"warn"` reports problems
  without blocking a build, and `"error"` stops publication when a check fails.

- Add `smart` to `markdown.extensions`, to turn on the typographic punctuation
  of Comrak: `--`/`---` become en/em dashes, `...` an ellipsis.

- The `pretty_urls` option (default `false`) uses URLs like `<name>/` instead of
  `<name>.html`, with redirects from the old paths. NDG checks for output path
  collisions before writing pages
  ([#326](https://github.com/feel-co/ndg/pull/326)).
- Document sidebars now support explicit sub-chapters through `parent` in
  `[[sidebar.matches]]`. Parents remain clickable, integer positions order
  siblings, and numbering follows the hierarchy, such as `4.1` and `4.1.1`.
  Missing parents, self-parenting, cycles, and combining parents with
  `sidebar.group_by_dir` report errors
  ([#290](https://github.com/feel-co/ndg/issues/290)).

- `sidebar.collapsible` folds the sub-chapters of the document sidebar. Each
  page with children is a `<details>` element, and only the chain to the current
  page is open.

- A theme toggle in the page header. A click selects the light or the dark
  theme, and the page keeps the selection in `localStorage`. When the selected
  theme is the same as the system theme, the page follows the system theme
  again. The toggle also selects the matching `<source>` of a `<picture>` with a
  `prefers-color-scheme` media query. The page sends an `ndg:themechange` event
  on `document` when the theme changes. Colors use consistent transition timing
  across page elements, including system theme changes in auto mode, while
  preserving normal hover timing. Native browser controls follow the selected
  theme through `color-scheme`.

- Links to the previous and next page in sidebar order. They show at the end of
  each document page, and as arrows next to the content on wide screens.
  Templates get the links through `prev_page` and `next_page`.

- The sidebar marks the current page with the `active` class and
  `aria-current="page"`. It preserves scroll position between pages and centers
  the active link if it would otherwise be out of view.

- Code blocks have a copy button, headings have keyboard-accessible anchor
  links, and pages start with a "Skip to content" link.

- `ndg-commonmark` adds an `adaptive` highlight theme for Giallo that emits
  light and dark token colors using CSS `light-dark()`.

- `ndg-commonmark` adds `source_references`, which lists the links and assets of
  a Markdown document with their source positions, and `rewrite_urls`, which
  maps the URLs in rendered HTML.

### Changed

- Redesigned the default HTML theme. Features and layout are preserved, and
  custom stylesheets can still override CSS variables except `--purple-*` and
  `--orange-*`, which are replaced by `--primary-*` and `--accent-*`.
  - Syntax highlighting follows both light and dark themes (previously dark
    colors on a light background).
  - The open sidebar no longer covers option-page content below 1560px.
  - Module options render as a flat list with inline values instead of cards,
    emphasizing the last segment of each option name over its parent path.
  - The options and library filter bar stays sticky while scrolling.
  - The page outline renders either beside the content or in the sidebar, never
    both.
  - Pages cross-fade via cross-document view transitions where supported.
    `prefers-reduced-motion` disables movement and smooth scrolling.
  - The mobile search button is now visible in light theme.
  - Content width increased to 896px (wider on large screens), with the page
    outline pinned to the right edge of the viewport.
  - Side previous/next arrows appear from 1640px (1440px with sidebar hidden).
  - Embedded Public Sans and JetBrains Mono fonts (Latin subsets, SIL Open Font
    License 1.1) add ~90 KB to the stylesheet. Override `--font-sans` and
    `--font-mono` to use other fonts.
- Removed the `copy-feedback` element from option names. Customized exported
  templates should be re-exported with `ndg export` and compared.

- HTML minification no longer requires a second JavaScript minifier by default.
  Build with `--features minify-inline-js` to minify inline script blocks when
  HTML minification is enabled.

- `ndg init` now generates configuration from the config types and defaults,
  keeping TOML field comments and optional-setting examples in sync as settings
  are added. JSON uses the same starter values without activating example paths
  or sidebar rules. Long time coming honestly.

- NDG's error reporting stack, previously handled by `color-eyre` and `anyhow`,
  have been replaced with our own in-house crate `misstep` for lighter
  dependency graphs. Error context and backtraces should be preserved with no
  issues, but please do open issues if you notice anything.

- Giallo replaces Syntastica as the default syntax highlighter in `ndg` and
  `ndg-commonmark`. The `giallo` Cargo feature is independent of NDG's
  `commonmark-ndg` Markdown extensions. Syntastica is still available in both
  crates via the `syntastica` feature, which cannot be enabled alongside
  `giallo`. Syntastica is **deprecated**, and will be removed in a future
  release. Tree-sitter query overrides (`syntax_queries_path`) only work with
  Syntastica, and will also be removed.

### Removed

- Remove the Syntect syntax highlighting backend from `ndg-commonmark`.

### Fixed

- A document named `search.md`, `options.md`, or `lib.md` in any directory no
  longer causes the generated page of the same name to render empty.

- Wiki links inside inline code (e.g. `[[sidebar.matches]]`) are left intact
  instead of rendering as raw link HTML.

- Bold text renders properly in Firefox on systems with the static `Inter.ttc`
  font.

- Search previews join wrapped lines into whole sentences and highlight matches.

- Search results open at the matched section, with matches highlighted, whether
  opened by click or keyboard. Highlighting no longer corrupts text that
  contains `<` or `&`.

- Search reports a failure to load its data and can retry, instead of showing
  "No results". Queries without letters or digits no longer match every page,
  and the search page notes when it omits weaker matches.

- Links to an option hidden by the filter clear the filter and show the option.

- `new_name` in `[[sidebar.options.matches]]` applies to the flat option sidebar
  and to groups that are not options themselves.

- Wide tables scroll instead of splitting short values across lines.

- HTML minification no longer drops closing tags after Markdown content, which
  previously misnested the footer and subsequent options.

- Split option page headings escape placeholders such as `<name>` instead of
  parsing them as HTML tags.

- PDF generation preserves all pages and splits long code blocks across pages.

- Fragment links that already resolve on the current page stay on that page.
  Cross-page anchor links no longer target Markdown files that are only included
  in other pages and have no published page of their own.

- The search index includes the body text of each page, which includes the text
  of included files and of code blocks. Before, the index held only the titles
  and headings of pages, so a search for a word in the body text found no
  results.

- On a window narrower than 1100px, the sidebar is hidden until the reader opens
  it, and it hides again after a click on a link or outside of it. Before, the
  sidebar covered part of the content. The saved sidebar state applies only to
  wider windows.
- The links of a hidden sidebar are no longer in the tab order or in the
  accessibility tree. When the sidebar hides while it has the focus, the focus
  moves to the sidebar toggle.
- Option filtering keeps cards in place and hides nonmatches, reducing delays
  from browser extensions that rescan removed and reinserted content. Results
  retain their original order, and keyboard navigation skips hidden cards.
- Search finds sections in `O(log n)`, improving search performance.

- Pages now link each script in `script_paths` at `assets/<file name>`, where
  NDG copies it. Before, the link used the configured source path, so a script
  from outside the output directory, such as a path in the Nix store, did not
  load.

- Local `og:image` files now load from pages in subdirectories.

- Option descriptions in search results no longer show role names such as
  `{option}`.

- The header search works as a combobox for assistive technology and announces
  the number of results. The mobile search popup opens the on-screen keyboard on
  iOS and returns focus to the search field when it closes.

- `nrd` output is closer to `nixos-render-docs`. Literal expressions render as
  code blocks, and CommonMark output uses typographic punctuation and separates
  consecutive options.

## [2.10.2]

### Fixed

- An anchor link that holds only an element, such as
  `<a href="#fig-example"><img src="example.png"></a>`, no longer gets humanized
  text added after the element. Before, the processor treated it as an empty
  auto-link and added text such as "Fig Example".

- `anchor.on_duplicate = "deduplicate"` now keeps generated heading IDs and
  navigation links synchronized when non-heading anchors share their IDs, and
  preserves explicitly assigned IDs that collide with generated suffixes
  ([#286](https://github.com/feel-co/ndg/issues/286)).
- Sidebar and per-page TOC links now match rendered heading IDs for headings
  containing quoted inline code, such as `"/package"`. Existing heading IDs and
  deep links remain unchanged
  ([#293](https://github.com/feel-co/ndg/issues/293)).

### Changed

- The documentation site now includes the ndg-commonmark syntax and highlighting
  guides, with navigation entries and searchable content
  ([#291](https://github.com/feel-co/ndg/issues/291)).

## [2.10.1]

### Fixed

- Headings excluded from the per-page TOC now still follow the configured
  duplicate-anchor policy. Exclusions no longer bypass duplicate validation or
  deduplication, including for cached Markdown renders.
- Toggling the sidebar no longer shifts the main content horizontally.

## [2.10.0]

### Added

- Configuration files now reject unknown keys and validate value ranges, regex
  patterns, output paths, and enum-like string values with errors that identify
  the source file or command-line override.
- Module option JSON now uses a shared typed `nixosOptionsDoc` parser across
  HTML, search, manpage, and PDF output. Option pages also render the upstream
  `relatedPackages` field.
- Per-page table-of-contents entries can now be excluded by exact title or
  regular expression with `[sidebar.toc]` and `[[sidebar.toc.exclude]]`.
  Exclusions affect navigation only; duplicate anchors still follow the
  configured `[anchor] on_duplicate` policy. Use `"deduplicate"` for repeated
  headings that need distinct deep links.
- Duplicate heading anchors are now configurable with
  `[anchor] on_duplicate = "error" | "warn" | "deduplicate"` (default
  `"error"`). `"deduplicate"` makes IDs unique with deterministic `-1`, `-2`,
  ... suffixes.
- Comrak Markdown syntax extensions are now configurable via the new
  `[markdown]` configuration section. Supports 24 extensions including tables,
  task lists, footnotes, strikethrough, math (code/dollar/LaTeX), alerts,
  spoilers, subscript/superscript, description lists, wikilinks, and more.
  Configure with `markdown.extensions = ["footnotes", "tasklist"]` in
  `ndg.toml`.
- The Nix library parsing & page generation features via `nixdoc_inputs` can now
  be disabled entirely by disabling the `nixdoc` feature for the `ndg` crate.
  This will drop a dependency on `rnix-parser` and thus yield slightly faster
  compile times and slightly smaller crates.
  - Existing configurations with `nixdoc_inputs` set will error if this feature
    is disabled!
- Options documentation can now be split across generated group pages with the
  new `[options.pages]` configuration. Split pages include an option-group
  index, per-group breadcrumbs, adjacent group navigation, and search index
  links that point to the generated page owning each option.
- Options sidebars now support recursive child grouping with
  `sidebar.options.nested` and `sidebar.options.nested_depth`, allowing large
  option trees to render as nested dropdowns instead of a flat category list.
- New `sidebar.options.collapse_singletons` option (default `false`) controls
  whether nested option categories that own no option and contain a single child
  render as one-item dropdowns instead of direct links.

### Changed

- Options TOC ordering now fully honors `sidebar.options.ordering`. `filesystem`
  preserves the input order of the options data instead of falling back to
  alphabetical, and `custom` sorts option groups by the lowest matched member
  `position`. Direct option links are always rendered before collapsible groups,
  with the configured ordering applied within each section.
- Absolute paths in `{=include=}` directives are no longer accepted. Include
  paths must now be relative and stay within the markdown source directory.
- HTML generation now processes Markdown pages in parallel and caches rendered
  results in `.ndg-cache/markdown` for faster repeated builds; `ndg init`
  ignores this generated cache automatically.
- Mobile documentation navigation now uses a header menu button and modal
  sidebar with backdrop, close button, Escape handling, and cloned site
  navigation instead of the previous floating action button and draggable bottom
  sheet.
- Minor CSS improvements :)

### Fixed

- Large option pages no longer attach click handlers and generated heading IDs
  to every option name. Filtering also skips transition delays for lists above
  100 entries.
- Markdown documentation builds now detect duplicate rendered anchor IDs and
  report the colliding anchors instead of producing pages with broken or
  ambiguous navigation.
- Search worker now caches the document set between searches. Documents are sent
  to the worker once via an `init` message, which eliminates the
  structured-cloning overhead of every keystroke on large option sets.
- Options and library filtering now uses synchronous DOM manipulation with
  `DocumentFragment` instead of chunked `requestAnimationFrame` rendering, which
  fixes the visible filter flash that occurred when collapsing non-matching
  options over several animation frames.
- Generated options and library pages now pass the documentation root prefix to
  search scripts, so search assets resolve correctly from nested output paths.
- Search now keeps visible two-character queries and stopword-only phrases
  searchable even when configured token filtering would otherwise remove all
  query terms.
- Worker script load failures now immediately disable the worker and fall back
  to main-thread search instead of waiting for the per-search five-second
  timeout.
- Stale search responses are now dropped when the user continues typing while a
  worker search is in flight, preventing outdated results from rendering over
  newer matches.
- Nested options TOC count badges now display a category's immediate child count
  rather than the total number of descendant options.
- Custom sidebar ordering (`sidebar.ordering = "custom"` with `position`
  matches) now applies to special files (`index.md`, `README.md`, `404.html`),
  which were previously always sorted alphabetically.
- Sidebar navigation now HTML-escapes page titles and URLs, so custom
  `new_title` values containing markup are rendered literally instead of being
  injected into the page.
- `html:into-file` include output paths are now validated to stay within the
  output directory; paths containing parent-traversal or absolute components
  fail with an error instead of writing outside the output root.

## [2.9.0]

### Breaking Changes

This release deprecates some old configuration options that have been on life
support since 2.5.0:

- `generate_search` -> use `search.enable`
- `options_toc_depth` -> use `sidebar.options.depth`
- `opengraph` -> use `meta.opengraph`
- `meta_tags` -> use `meta.tags`

CLI flags `--generate-search` and `--options-depth` removed. Use
`--config search.enable=true` and `--config sidebar.options.depth=N` instead.

### Added

- Added `nrd`/`nixos-render-docs` compatibility packaging and argv0 dispatch.
  Invoking NDG through either compatibility name now exposes a
  `nixos-render-docs`-compatible CLI for `options commonmark` and
  `options manpage`.
- ndg-commonmark now supports Pandoc/CommonMark bracketed spans:
  `[text]{#id .class key="value"}` renders as `<span>` with attributes.
- Include blocks now accept `options` as a type, rendering option documentation
  from a JSON source file:

  ````md
  ```{=include=} options
  id-prefix: opt-
  list-id: variable-list
  source: options.json
  ```
  ````

- Include blocks now accept `auto-id-prefix=<prefix>` to automatically assign
  numbered heading anchors to included Markdown headings that lack explicit
  `{#id}` syntax.
- Absolute paths (including `/nix/store/...`) are now accepted in include blocks
  when they do not contain parent directory traversal.
- Module option rendering can now be filtered with `[options.filter]` or the
  `ndg html --options-filter-*` flags. Filters support option prefixes, type
  text, name/description search, default/description presence, and hiding
  internal options.
- ndg-commonmark now supports cross-page anchor link rewriting:
  `[label](other-page.md#section)` links are resolved against heading IDs in the
  target document and rewritten to the correct generated HTML path.
- Dots (`.`) in heading anchor IDs (e.g. `{#some.id}`) are now preserved as-is
  instead of being stripped.

### Changed

- Search ranking now prioritizes exact text, exact phrase, and all-term matches
  over fuzzy matches. Anchor text and IDs are included in candidate discovery,
  and option documents without strong title matches are ranked lower.
- Fenced admonition indentation is now preserved when rendering; admonition
  content is de-indented by the opener's leading whitespace before being parsed
  as Markdown, so indented admonitions inside list items no longer break
  surrounding structure.
- Admonition attribute parsing now accepts Pandoc-style attribute order and
  multiple classes: `::: {.warning #id}`, `::: {#id .warning}`, and
  `::: { .warning .custom }` all work. Known admonition class names (`note`,
  `tip`, `important`, `warning`, `caution`, `danger`) are prioritized when
  multiple classes are present.
- Nested admonitions (`::::` outer fence with `:::` inner fences) are now
  supported. Fenced collection closes only on a closing fence whose length is at
  least as long as the opener.
- Headings inside rendered admonition blocks are no longer extracted into the
  document header table of contents.
- Include blocks now emit an internal boundary marker between included files so
  unclosed block-level elements (admonitions, figures) do not leak across file
  boundaries.
- Search now falls back to substring candidate discovery for exact queries when
  tokenization treats Nix-style identifiers (e.g. `redis-test-hook`,
  `services.nginx.enable`) as opaque tokens, so searching a substring of such
  identifiers returns results.
- Setext headings with explicit anchors (`Title\n=============\n{#id}`) now keep
  their correct heading level during header extraction instead of being
  normalized to `h2`.

### Fixed

- `search-worker.js` path is now resolved relative to the page URL, so the
  search worker loads correctly when the generated documentation root is in a
  nested directory.
- MyST-style autolinks (`[](url)`) and inline anchors (`[]{#id}`) are no longer
  processed when they appear inside inline code spans.
- Fallback `index.html` is now generated even when a nested page (e.g.
  `hooks/index.html`) exists. Only an exact root `index.html` suppresses
  fallback generation.
- `html:into-file` includes no longer duplicate content into the parent
  document. Included content is split into the custom output file and the parent
  document only contains non-`into-file` content.
- `html:into-file=//split.html` is now normalized to `split.html` so the output
  path is resolved correctly relative to the output root.
- Sidebar generation now includes `html:into-file` files that produce their own
  explicit pages, and groups them by their generated output path rather than
  their source include directory.
- Unclosed admonitions or figures inside an include file now terminate at the
  include boundary instead of leaking into subsequent included files.
- Search worker tokenization and candidate selection now use substring matching
  as a fallback, so searching for a part of a hyphenated or dotted Nix
  identifier (e.g. `redis` inside `redis-test-hook`) returns the expected
  result.
- Header extraction no longer normalizes setext headings with explicit anchors
  to `h2`. The heading level from the `=`/`-` underline is now preserved.
- Generated pages now remain readable with JavaScript disabled. JS-only controls
  are hidden, sidebar navigation stays in document flow, fixed page TOCs are
  disabled without scripts, and mobile overflow handling has been improved.
- TOC anchors now match heading IDs even if the headings contained HTML
  entities.

### Removed

- Configuration options marked deprecated in 2.5.0 will no longer route to the
  new variants; users must manually update configurations.

## [2.8.2]

### Fixed

- Search web worker was dead code and never invoked; it is now properly wired
  into the search path with an abort-safe fallback to main-thread search when
  the worker is unavailable.
- Search worker `postMessage` contract mismatch caused documents to not be
  transmitted to the worker, silently falling back to an empty result set.
- Search ranking: fuzzy content scoring on long option strings produced spurious
  subsequence matches that pushed irrelevant option pages above title-matched
  results. A `>= 0.8` score gate and a literal-token pre-filter now prevent
  options without the search term from scoring at all.
- Search input width now matches the results container (350 px; was 300 px),
  eliminating the misaligned dropdown appearance on expand.
- The "On this page" table of contents now correctly highlights the first
  occurrence of a heading when multiple headings share the same text. Previously
  a `Map` keyed on heading ID caused the second TOC entry to overwrite the
  first, so the widget always tracked the wrong section.

## [2.8.1]

### Fixes

- The postprocessing test for Javascript now correctly asserts the expected
  format after OXC minifier's codegen changes.
- Syntastica syntax highlighting in ndg-commonmark now builds language
  configurations lazily, avoiding expensive all-language initialization when
  creating a Markdown processor.
- Duplicate style element that caused inconsistencies in the sidebar has been
  removed, the table of contents section in the sidebar now looks more
  consistent in itself.
- Header extraction no longer treats indented heading-like lines inside fenced
  code blocks as document headings. The normalization step in
  `extract_headers()` now trims leading whitespace before checking whether a
  `{#id}` line starts with `#`, preventing code block content from leaking into
  the sidebar TOC.

## [2.8.0]

### Breaking Changes

Running `ndg` without a subcommand now generates all enabled output formats
(HTML + manpage + PDF), not just HTML. This means `module_options` MUST be
configured when running bare `ndg`, or you must use `ndg html` to generate only
HTML documentation.

> [!TIP]
> Use `ndg html` instead of bare `ndg` to preserve the old single-format
> behavior.

### Added

- New `[index]` configuration section for controlling homepage generation.
  - `index.use_readme` (default: `false`): When enabled, `README.md` is rendered
    as `index.html` (the site homepage) instead of `README.html` when no
    `index.md` is present.
  - `index.generate_fallback` (default: `true`): Controls whether NDG creates a
    fallback index page listing all documentation when no index file is
    provided.
- `--dest-dir` alias for `--output-dir` in `ndg html` command.
- `--open` flag for `ndg html` to open the generated documentation in the
  default browser after generation completes.
- `syntax_queries_path` configuration for replacing Syntastica's bundled
  Tree-sitter highlight queries with project-provided queries.

- New `ndg pdf` subcommand and `ndg-pdf` crate for generating PDF documentation
  from module options. Supports custom title (`-T`), header (`-H`), and footer
  (`-F`) text. Renders structured content including headings, lists, code
  blocks, and admonitions.
- Output mode routing: subcommands now generate only their respective format:
  - `ndg html` -> HTML,
  - `ndg man` -> manpage,
  - `ndg pdf` -> PDF

### Changed

- `ndg-builder` now takes a **list** of stylesheets instead of a single one as
  `--stylesheet` is now additive and can be specified multiple times. When a
  _string_ is provided, `ndg-builder` will be an evaluation failure.
- Renamed `ndg manpage` subcommand to `ndg man`. The old `manpage` name remains
  as a backward-compatible alias.
- Running `ndg` without a subcommand now generates ALL outputs. This expects
  `module_options` in the configuration file to be provided. To replicate
  previous behaviour, you must use `ndg html`.

### Fixed

- Markdown links to `.md` files (e.g. `[foo](./bar.md)`) are now correctly
  rewritten to `.html` in generated output, preserving URL fragments and query
  strings.
- Double HTML escaping and flaky anchor generation after 2.7.0's breaking
  changes.

## [2.7.0]

### Breaking Changes

Option reference links (`{option}` role markup) now generate IDs matching option
page anchors. The ID format has changed to match nixos-render-docs XML format:
dots (.) are now preserved as valid option name separators, while `*`, `<`, `>`,
`[`, `]`, `:`, `"`, and space are translated to `_`. This means links using the
old format (e.g., `#option-foo-bar`) will break and must be updated to the new
format (e.g., `#option-foo.bar`). **Any manually written option links in
documentation using the old hyphen-based format will need to be updated**.

> [!TIP]
> Set `anchor.compatibility_anchors = true` to generate hidden fallback anchor
> elements with legacy IDs (dots converted to underscores), allowing old
> documentation links to resolve to the correct option. The
> `anchor.legacy_option_id_format` option controls whether to generate option
> IDs using the legacy format.

### Added

- Optional `meta.favicon` option to specify one or more favicon entries. Each
  entry produces a `<link>` tag in the HTML head and its file is copied to the
  root of the output directory. Supports arbitrary `rel`, `type`, `sizes`, and
  `dest` attributes to cover multiple icon sizes, Apple touch icons, and Android
  manifest icons. The `dest` field controls the output filename, which is useful
  when `href` points to a path with unwanted components (e.g. a Nix store path).
  Configure via `[[meta.favicon]]` in `ndg.toml`:

  ```toml
  [[meta.favicon]]
  href  = "favicon-32.png"
  type  = "image/png"
  sizes = "32x32"

  [[meta.favicon]]
  href  = "favicon-192.png"
  type  = "image/png"
  sizes = "192x192"

  [[meta.favicon]]
  href  = "/nix/store/...-apple-touch-icon.png"
  dest  = "apple-touch-icon.png"
  rel   = "apple-touch-icon"
  ```

- Per-page `tags` frontmatter support for Markdown documents. Tags are injected
  as `<meta name="keywords">` and override the global `meta.tags.keywords`
  configuration for that page. Useful for adding page-specific categorization
  beyond the global site-wide keywords.
- Wiki/Obsidian-style link support (`[[page]]` and `[[name|url]]`) via the
  `ndg-commonmark/wiki` feature flag. Converts double-bracket links to HTML
  anchors with appropriate CSS classes (`wikilink` for external, `obsidian-link`
  for internal links).
- Optional `sidebar.group_by_dir` option to group sidebar items by parent
  directory. When enabled, pages under the same subdirectory are collapsed under
  a collapsible heading named after that directory. Root-level pages are always
  shown flat. Groups are sorted alphabetically with a configurable ordering
  algorithm. Configure via `sidebar.group_by_dir = true` in `ndg.toml`. The
  `sidebar.show_group_counts` option (defaulting to `true`) controls whether
  item count badges are displayed on each directory group.
- Optional `serve` feature flag for local development server. When enabled, pass
  `--serve` and optionally `--serve-port` to `ndg html` to automatically start a
  local web server after documentation generation completes.
- `ndg-builder-docs` package for generating NDG docs via `ndg-builder`.
- Library reference page generation from Nix files using RFC-145 style nixdoc
  comments. Projects can now document their extended libraries and generate a
  reference page (similar to Noogle) automatically. Configure via the
  `nixdoc_inputs` option in your NDG configuration.
- TOML frontmatter support for Markdown documents. A `+++`-delimited block at
  the top of any `.md` file may now set `title`, `description`, `author`,
  `template`, and `toc` to override site-wide defaults per page. An `extra`
  table is also supported and exposed to Tera templates as `{{ page.extra.* }}`
  for use in custom templates.
- User-defined template variables via the `[vars]` table in `ndg.toml`. Keys are
  injected into every Tera template context and can be referenced as
  `{{ key }}`. Built-in variables always take precedence.
- "Defined in" section for options showing where each option is defined in
  addition to where it is declared. Renders as an unordered list with hyperlinks
  when GitHub URLs are available.
- Option ID compatibility anchors via the `anchor` configuration table.

### Changed

- `ndg-builder` now writes a config file and invokes NDG with `--config-file`
  for consistent CLI configuration.
- `ndg-builder` now accepts `evaluatedModules` as an alternative to `rawModules`
  when you already have evaluated module output.
- `ndg-builder` now forwards `nixosOptionsDoc` options via `optionsDocArgs` and
  supports `warningsAreErrors` configuration.
- Improved default `title` and `description` values for `ndg-builder`
  derivations.
- Tera template caching now enabled for better performance
- HTML writing is now performed in parallel for improved build times
- Improved HTML rendering and accessibility
- Optimized slugify function with result caching. Repeated slug generation for
  the same input text is now significantly faster.
- Config file search (`find_config_file`) now caches its result to avoid
  redundant filesystem searches.

### Fixed

- Fixed inconsistent escaping of `<name>` in option IDs (issue #165). Option
  reference links (`{option}` role markup) now generate the same IDs as option
  page anchors. Both use underscore-based sanitization matching
  nixos-render-docs' XML ID format: `*`, `<`, `>`, `[`, `]`, `:`, `"`, and space
  are translated to `_`, while dots are preserved as valid option name
  separators (e.g., `option-services.nginx.enable`).
- Fixed `literalMD` and `literalExpression` handling in option rendering to
  match nixos-render-docs behavior. `literalMD` descriptions are now rendered as
  raw markdown without HTML-escaping, and `literalExpression` backticks are
  stripped from default/example values.
- Fixed search index to properly include content from `{=include=}` directives.
  Included files are now searchable as part of their parent document.
- Fixed memory leak in mobile search focus trap. Event listeners are now
  properly cleaned up when closing mobile search or when results update.
- Fixed double navigation issue when pressing Enter in search results. Added
  debounce guard to prevent redundant page navigations.
- Fixed fenced admonition (`:::`) parsing to preserve trailing content on the
  same line as the closing delimiter. Headers following admonitions now render
  correctly even when the closing `:::` is on the same line as subsequent
  content. This fixes missing headers and broken markdown rendering when using
  `{=include=}` with files that end with admonitions.
- Improved HTML processing error handling. Errors during HTML serialization are
  now logged instead of silently failing, making debugging easier.

## [2.6.0]

### Added

- Collapsible sidebar sections ("Documents" and "Contents") with smooth
  open/close animation and localStorage state persistence. Toggle state syncs
  between desktop sidebar and mobile drawer.
- Right-side "On this page" table of contents that tracks scroll position. Shows
  on wide screens (>=1400px), hidden on mobile. Only appears on regular
  documentation pages, and not on options page.
- Auto-generated `id` attributes on all HTML headers (h1-h6) without explicit
  `{#custom-id}` syntax. Uses slugified text content, enabling scroll spy and
  anchor navigation to work consistently.
- Smooth scrolling behavior for anchor links (`scroll-behavior: smooth` on
  `html`)

### Fixed

- Lazy continuation in GFM callouts (lines without `>` that continue a callout)
  are now correctly included; callouts no longer terminate prematurely and lose
  content. This fixes broken/missing admonition content in generated HTML.
- ATX header detection in ndg-commonmark is now more robust; ATX headers (1–6
  `#`) are strictly checked to avoid false block starts. Fixes malformed string
  continuation in admonition rendering that previously produced literal `\\n` in
  HTML output.
- Fallback index page no longer displays inline anchor syntax literally (e.g.,
  `{#extending-hjem}`). The title extraction now properly strips `{#anchor-id}`
  patterns.
- `strip_markdown()` in ndg-commonmark now preserves inline code content. The
  function previously silently dropped inline code like `` `grep` `` because
  `NodeValue::Code` stores text in `.literal` rather than as child nodes.
- Fixed unsanitized `<code>` block in default values of the options HTML
  generator

## [2.5.1]

### Fixed

- Manpage generation now properly formats lists, escapes special characters, and
  strips HTML wrappers
  - List items render as proper `.IP` macros instead of literal text
  - Leading dots and apostrophes are correctly escaped to prevent troff command
    interpretation
  - Default/example values no longer include `<html>/<body>/<p>` tags
  - "Declared by" sections use correct troff bold/italic formatting
  - Fixed duplicate processor initialization (something around 30+ -> 1 as per
    my testing)

### Changed

- Performance optimizations in manpage generation
  - Replaced `get_roff_escapes()` function with static `ROFF_ESCAPES` HashMap
    (eliminates thousands of allocations)
  - Removed `ROLE_PATTERN`, `COMMAND_PROMPT`, `REPL_PROMPT`, and `INLINE_CODE`
    regexes

## [2.5.0]

### Added

- Support for multiple configuration files via repeatable `--config-file` flag
  - Config files are merged in order with later files overriding earlier ones
- New `--config KEY=VALUE` flag for fine-grained configuration overrides
  - Supports boolean (true/false/yes/no/1/0), string, path, and numeric types
  - Support for nested config keys with dot notation (e.g.,
    `sidebar.options.depth`)
- Sidebar configuration for documentation and options ordering
  - Pattern-based matching for custom sidebar grouping
  - Configurable ordering algorithms (alphabetical, custom)
  - Support for read-only option badges in sidebar
- Hierarchical search configuration via `search` section
  - `search.enable` replaces deprecated `generate_search` boolean
  - `search.max_heading_level` for controlling search depth
  - **Deprecated** `generate_search` in favor of `search.enable`
- Asset copying configuration
  - Fine-grained control over custom asset processing
  - Automatic minification of CSS/JS files during asset copying
  - CSS and JavaScript minification support
  - Configurable minification options for generated HTML assets
  - Per-file minification for custom assets in subdirectories
  - Support for multiple minification targets (CSS, JS, HTML)
- Language support expansion in ndg-commonmark
  - Added 11 new language parsers: `tsx`, `c_sharp`, `asm`, `diff`, `elixir`,
    `jsdoc`, `printf`, `regex`, `zig`, `markdown_inline`, and `php_only`

### Changed

- Renamed `--config` flag to `--config-file` for clarity
  - New `--config` flag now accepts KEY=VALUE override pairs
- Sidebar font size increased from 12px to 14px for better legibility
- Count badge colors changed from orange to primary purple for better contrast
- **Deprecated** `--options-depth` CLI flag in favor of config-based approach
  - Flag still works but emits deprecation warning
  - Use `--config sidebar.options.depth=N` or config file instead
- **Deprecated** `options_toc_depth` config key in favor of
  `sidebar.options.depth`
- **Deprecated** `meta_tags` and `opengraph` config fields in favor of nested
  `meta` configuration
  - Old: `meta_tags = { description = "..." }` and
    `opengraph = { "og:title" = "..." }`
  - New: `meta.tags = { description = "..." }` and
    `meta.opengraph = { "og:title" = "..." }`

  Example:

  ```toml
  [meta.tags]
  description = "My awesome documentation"
  keywords = "rust,nix,docs"

  [meta.opengraph]
  "og:title" = "My Project Docs"
  "og:image" = "/path/to/image.png"
  ```

  Or:

  ```toml
  [meta]
  opengraph = { "og:title" = "..." }
  tags = { description = "..." }
  ```

- **Deprecated** `generate_search` boolean in favor of `search.enable`
  - Old: `generate_search = true`
  - New: `search.enable = true` (or `search = { enable = true }`)
- Improved syntax highlighting performance in ndg-commonmark via resource reuse
  - Processor and renderer instances are now reused across highlight operations
  - Eliminated repeated initialization overhead
- Template path logic simplified to remove confusing behavior

### Fixed

- Config file values for `generate_search` and `highlight_code` are now
  respected when CLI flags are not provided
- Silent regex failures in sidebar matching now properly panic with clear error
  messages
- Regex compilation performance improved by caching compiled patterns during
  validation
- Included files are now properly filtered from search index
  - Files included via `{=include=}` directives no longer appear as standalone
    search results
  - Included content is indexed under the parent document with proper heading
    anchors
- Search result paths correctly resolve to included file parent documents
- Non-deterministic sidebar ordering for special files (index.html, 404.html)
  fixed
- Heading text extraction now correctly handles inline elements (links,
  emphasis) in ndg-commonmark

## [2.4.1]

### Added

- Regression test for HTML escaping in search functionality

### Fixed

- HTML escaping in search results to properly handle special characters in
  option keys

### Changed

- Replaced `unwrap()` calls with better error handling patterns using `expect()`
  - Improved error handling in file includes API for safer operation
- Streamlined codeblock tracking and split utils module for better organization
- Added logging when falling back to never matching regex patterns
- Improved error messages and documentation throughout codebase

## [2.4.0]

### Added

- Configurable tab handling for code blocks
- Optional `valid_options` to `MarkdownProcessor` for option validation
- Regression test for newline counts in codeblocks

### Changed

- Made `SearchIndex::new` a `const fn` for better performance
- Removed option auto-detection; now requires explicit input
- Removed `RefCell` for thread-safe `MarkdownProcessor`
- Cheap-clone syntax highlighting instance
- Consolidated duplicate JSON extraction functions
- Search performance optimizations:
  - Moved search dataset size checks before expensive scoring
  - Pre-compute `lowerSearchTerms` once before the doc loop in workers
  - Avoid mutating the original search array
  - Increment `doc_id` by `documents_count` +1
  - Allows users to retry loading search data if it initially fails
  - Validates data is a string before calling `toLowerCase()`
  - Partially implemented web-workers for search
- Improved whitespace handling in HTML generation
- Matched divider width for search widget
- Properly migrated away from legacy HTML "escaping" logic
- Documented tab normalization in API reference
- Made documentation more consistent; cleaned up wording
- More descriptive API docs; linked Github repository
- Included more examples in ndg-commonmark
- Documented example usage & compliance
- Refactored doc nav entry rendering into helper function
- Moved asset-related utilities to submodule
- Custom error types with colored traces using color_eyre
- Made help text shorter for HTML subcommand
- Normalized absolute paths in include-to references
- Made component colors darker in dark mode
- Skip files not generated as HTML in fallout index
- Encode text with `html-escape` in TOC generation
- Allow omitting boolean values for `generate_search` and `highlight_code`
- Switched to a safer DOM selector

### Fixed

- Fixed silent failure in syntax highlighting initialization in ndg-commonmark
- Prevented panic in theme name fallback logic in ndg-commonmark
- Prevented panic on empty fence character extraction in ndg-commonmark

[Unreleased]: https://github.com/feel-co/ndg/compare/v2.11.0..HEAD
[2.11.0]: https://github.com/feel-co/ndg/compare/v2.10.2..v2.11.0
[2.10.2]: https://github.com/feel-co/ndg/compare/v2.10.1..v2.10.2
[2.10.1]: https://github.com/feel-co/ndg/compare/v2.10.0..v2.10.1
[2.10.0]: https://github.com/feel-co/ndg/compare/v2.9.0..v2.10.0
[2.9.0]: https://github.com/feel-co/ndg/compare/v2.8.2...v2.9.0
[2.8.2]: https://github.com/feel-co/ndg/compare/v2.8.1...v2.8.2
[2.8.1]: https://github.com/feel-co/ndg/compare/v2.8.0...v2.8.1
[2.8.0]: https://github.com/feel-co/ndg/compare/v2.7.0...v2.8.0
[2.7.0]: https://github.com/feel-co/ndg/compare/v2.6.0...v2.7.0
[2.6.0]: https://github.com/feel-co/ndg/compare/v2.5.1...v2.6.0
[2.5.0]: https://github.com/feel-co/ndg/compare/v2.4.1...v2.5.0
[2.5.1]: https://github.com/feel-co/ndg/compare/v2.5.0...v2.5.1
