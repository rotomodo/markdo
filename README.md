# markdo

Markdown for documents anyone can write and everyone reads: rendered as HTML
that's safe to put in a page, and a live-preview (Obsidian-style) Markdown
editor for web pages, driven from Rust compiled to wasm.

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

- **The editor.** A live-preview Markdown editor (CodeMirror 6, Obsidian
  style): the text stays Markdown, shown styled as it's typed, its marks
  hidden except where the cursor is. Tables are grids, equations are set
  by KaTeX, code is highlighted and Mermaid diagrams are drawn. It has `/`
  commands, emoji after `:`, formatting on right-click and shortcuts, and
  menus your application fills itself (things to link to, templates). It's
  driven from Rust compiled to wasm (`editor::Bundle`), and its script calls
  back into that Rust in the same frame to render your links and change
  tables.

## Features

- `mathml` (default): equations as MathML. Without it they stay LaTeX in a
  `span.md-math` for a script such as KaTeX to typeset, and a wasm build is
  about a third the size.
- `menus`: the editor's menus as plain Rust (`menu`): what `/`, `:` and
  right-click list, and what choosing does to the text.
- `editor`: the editor in a web page, mounted and worked from Rust compiled
  to wasm (`editor`). Needs wasm-bindgen's `web` or `bundler` target.
- `assets`: the editor's script, its chunks, KaTeX's fonts and `markdo.css`
  compiled into the crate (`assets`), for a Rust server to serve.

The crate compiles to `wasm32-unknown-unknown`.

## The editor

Serve markdo's assets (`crates/markdo/assets/`, or the `assets` feature's
`markdo::assets::get` from your server) at an address of your choosing,
then, in your wasm:

```rust,ignore
use markdo::editor::{Bundle, Options};

let bundle = Bundle::load("/markdo/").await?;
bundle.preload(); // KaTeX, the diagram drawer, code languages
let editor = bundle.mount(
    &element,
    Options::new()
        .text(saved)
        .resolver(MyLinks) // a markdo::Resolver
        .lookups(MyMenus) // an editor::Lookups
        .on_change(|changes| send(changes)),
);
editor.handle().apply_changes(&theirs);
```

- The text goes out as changes (`editor::Change`, UTF-16 offsets) a moment
  after typing pauses, and comes in the same way, or whole with
  `set_text`. Editing together, such as merging people's changes, is your
  application's job. The editor draws other people's cursors
  (`set_cursors`).
- A server can send the document prerendered (`Renderer::prerender`) in the
  element the editor mounts in. The editor then takes its place without
  anything moving.
- `markdo.css` styles the editor, its menus, and rendered Markdown in an
  element with the class `md-doc`. The editor's script adds it to the page.
  Theme it with the `--md-*` variables at its top. Their defaults follow
  `color-scheme`.
- `Bundle::watch_rendered` highlights code, draws diagrams and typesets
  equations in rendered Markdown wherever it appears in the page.

`demo/` is a page that puts it all together: run `demo/build.sh serve` and
open <http://localhost:8000>.

## Building the assets

The editor's JavaScript is in `js/src/`. It's bundled into
`crates/markdo/assets/`, which is committed, so building the crate needs no
Node:

    cd js && npm ci && npm run build

Run that after changing `js/src/` or a package. It also writes
`assets/manifest.rs` (the `assets` feature's list) and
`assets/LICENSES.txt`. The script and the Rust must change together: the
editor calls `editor.rs`, and `Renderer::prerender` must draw what the
editor draws.

## License

Apache-2.0. The assets bundle third-party packages under their own
licences: CodeMirror, Lezer, KaTeX, beautiful-mermaid and others (MIT),
ELK (EPL-2.0) in the diagram drawer's chunk, and `entities`
(BSD-2-Clause). See `crates/markdo/assets/LICENSES.txt`.
