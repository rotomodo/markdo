# markdo

Markdown for documents anyone can write and everyone reads: rendered as HTML
that's safe to put in a page, plus the Rust half of a live-preview
(Obsidian-style) Markdown editor.

```rust
let html = markdo::to_html("# Plan\n\n- [x] **ship** it <script>");
assert!(html.contains("<h1>Plan</h1>"));
assert!(html.contains("&lt;script&gt;"));
```

## What it does

- **Safe HTML.** Raw HTML shows as text (except `<br>`). Links keep their
  address only when it's relative or `http`, `https` or `mailto`. Pictures
  load only over `https`. Equations' MathML is rebuilt from an allow-list.
- **GitHub-flavoured extras.** Tables (with checkbox cells and column widths
  read from the `---` row), strikethrough, task lists, and equations
  (`$…$`, `$$…$$`) as MathML.
- **Options**, on the `Renderer` builder: heading ids for a table of contents,
  `[[wiki links]]`, hard line breaks, bare addresses as links, and alt text
  cut down to a picture's file name.
- **Your application's own links.** A `Resolver` claims addresses such as
  `app:page/42` and says how they show: a link with the target's title,
  unavailable, or still loading. Claimed addresses never reach the HTML. A
  claimed picture on a line of its own can become an embed, which you put in
  with `split_embeds`.
- **Tables as grids.** `table` reads a table's Markdown into rows, applies an
  editor grid's changes to it (sort, add or move rows and columns, checkbox
  columns), and writes it back.
- **A first view for the editor.** `Renderer::prerender` renders a document
  the way the editor draws it, so a server can send it before the editor's
  script loads.

```rust
use markdo::{Renderer, Resolved, Resolver};

struct Notes;

impl Resolver for Notes {
    fn resolve(&self, url: &str) -> Option<Resolved> {
        let id = url.strip_prefix("note:")?;
        Some(Resolved::Link { href: format!("/notes/{id}"), title: format!("Note {id}") })
    }
}

let html = Renderer::new().resolver(&Notes).autolink(true).to_html("See [](note:7)");
assert!(html.contains(r#"<a class="md-resolved" href="/notes/7">Note 7</a>"#));
```

## Features

- `mathml` (default): equations as MathML. Without it they stay LaTeX in a
  `span.md-math` for a script such as KaTeX to typeset, and a wasm build is
  about a third the size.

The crate compiles to `wasm32-unknown-unknown`.

## Status

The renderer, tables and prerender are here. The editor itself (CodeMirror 6
with live preview, and a Rust API for mounting it from a wasm frontend) is
next.

## License

Apache-2.0
