# markdo

A Rust crate for rendering sanitized HTML from Markdown, with a live-preview (Obsidian-style) CodeMirror 6 editor driven from Rust/WASM.

```rust
let html = markdo::to_html("# Plan\n\n- [x] **ship** it <script>");
assert!(html.contains("<h1>Plan</h1>"));
assert!(html.contains("&lt;script&gt;"));
```

## Overview

- **Sanitized HTML output.** Raw HTML is escaped (except `<br>`). Link URLs are restricted to relative paths, `http`, `https`, and `mailto`. Images only load over `https` unless explicitly allowed by a `Resolver`. MathML output is reconstructed from an element/attribute allow-list.
- **GFM and math.** Supports tables (including `[ ]`/`[x]` checkbox cells and column widths encoded in the separator row), strikethrough, task lists, and LaTeX math (`$…$`, `$$…$$`) rendered to MathML.
- **Configurable `Renderer`.** Opt-in builder flags for heading IDs (with `headings()` for TOC extraction), `[[wiki links]]`, hard line breaks, bare-URL autolinking, and trimming image alt text down to the filename.
- **Custom link and embed resolution.** Implement `Resolver` to intercept application-specific URL schemes (e.g. `app:page/42`) and render them as resolved links, unavailable placeholders, or loading states without exposing the raw URL in HTML. Standalone resolved images can be emitted as embed markers and split out via `split_embeds`.
- **Table manipulation.** The `table` module parses Markdown tables into structured grids, applies editor operations (sorting, inserting/moving rows and columns, checkbox columns), and serializes them back to Markdown.
- **SSR prerendering.** `Renderer::prerender` outputs HTML matching the editor's layout so servers can render documents before the JS bundle loads.

```rust
use markdo::{Renderer, Resolved, Resolver};

struct Notes;

impl Resolver for Notes {
    fn resolve(&self, url: &str) -> Option<Resolved> {
        let id = url.strip_prefix("note:")?;
        Some(Resolved::Link {
            href: format!("/notes/{id}"),
            title: format!("Note {id}"),
        })
    }
}

let html = Renderer::new().resolver(&Notes).autolink(true).to_html("See [](note:7)");
assert!(html.contains(r#"<a class="md-resolved" href="/notes/7">Note 7</a>"#));
```

## Cargo features

The crate compiles to `wasm32-unknown-unknown`.

- `mathml` *(default)*: compiles LaTeX equations to MathML via `pulldown-latex`. Disabling it leaves raw LaTeX inside `span.md-math` for client-side rendering (e.g. KaTeX) and reduces the WASM binary to roughly a third of its size.
- `menus`: pure-Rust definitions (`menu` module) for the editor's `/` slash commands, `:` emoji picker, and formatting menus.
- `editor`: WASM bindings (`editor` module, implies `menus`) for mounting and controlling the browser editor. Requires wasm-bindgen's `web` or `bundler` target.
- `assets`: embeds the built JS bundle, lazy-loaded chunks, KaTeX fonts, and `markdo.css` (`assets` module) so a Rust server can serve them directly.

## Editor

The browser editor wraps CodeMirror 6 in live-preview mode: the document stays plain Markdown, with syntax markers hidden except around the cursor. It includes interactive table grids, KaTeX math rendering, syntax highlighting, Mermaid diagrams, `/` slash commands, `:` emoji completion, right-click formatting menus, keyboard shortcuts, and custom application-backed lookup menus (e.g. page links or templates). The JS layer calls synchronously back into Rust/WASM for custom link rendering, menu logic, and table edits.

Serve the files in `crates/markdo/assets/` (or serve them from Rust via `markdo::assets::get` with the `assets` feature), then load and mount the bundle from WASM:

```rust,ignore
use markdo::editor::{Bundle, Options};

let bundle = Bundle::load("/markdo/").await?;
bundle.preload(); // eagerly load KaTeX, Mermaid, and language grammars
let editor = bundle.mount(
    &element,
    Options::new()
        .text(saved)
        .resolver(MyLinks) // implements markdo::Resolver
        .lookups(MyMenus)  // implements editor::Lookups
        .on_change(|changes| send(changes)),
);
editor.handle().apply_changes(&theirs);
```

- **Syncing and collaboration.** Edits are emitted as debounced `editor::Change` batches (UTF-16 offsets) and applied back via `apply_changes` or replaced wholesale with `set_text`. Merging concurrent edits (CRDT/OT) is left to the host application; remote cursors can be rendered with `set_cursors`.
- **SSR hydration.** If the mount container already holds HTML from `Renderer::prerender`, the editor mounts over it without layout shift.
- **Styling.** `markdo.css` styles both the editor and rendered `.md-doc` containers, and is injected automatically by the editor bundle. Override the `--md-*` CSS custom properties at the top of the stylesheet to theme it; defaults follow `color-scheme`.
- **Static rendered HTML.** Call `Bundle::watch_rendered` to apply syntax highlighting, Mermaid rendering, and KaTeX typesetting to static rendered Markdown on the page.
- **HTML blocks.** On static rendered Markdown, a ```` ```html ```` fragment is drawn in a sandboxed frame that runs no scripts and loads nothing, with a Source toggle. A whole document shows as code with a Preview button. While text is streaming in, set `data-md-writing` on its container to draw blocks only once it is removed. The live-preview editor still shows these blocks as code.

See `demo/` for a complete example: run `demo/build.sh serve` and open <http://localhost:8000>.

## Building assets

The editor frontend lives in `js/src/`. Compiled bundles are committed under `crates/markdo/assets/`, so Node is not required unless you modify the JS/CSS or dependencies:

```sh
cd js && npm ci && npm run build
```

This also regenerates `crates/markdo/assets/manifest.rs` (used by the `assets` feature) and `crates/markdo/assets/LICENSES.txt`. Keep the JS and Rust sides in sync when making changes: the bundle calls into `editor.rs`, and `Renderer::prerender` mirrors the editor's DOM structure.

## License

Apache-2.0. The prebuilt assets bundle third-party JS packages under their own licenses: CodeMirror, Lezer, KaTeX, beautiful-mermaid, and others (MIT), ELK (EPL-2.0, in the Mermaid chunk), and `entities` (BSD-2-Clause). Full notices are in [crates/markdo/assets/LICENSES.txt](crates/markdo/assets/LICENSES.txt).
