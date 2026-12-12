//! markdo's editor in a page, driven from Rust: a resolver for `note:`
//! links and `[[wiki links]]`, a lookup for `/link` and `/template`, and
//! the text shown beside it as it changes (`demo/README.md`).

use std::cell::RefCell;

use markdo::{
    Resolved, Resolver,
    editor::{Bundle, Editor, Lookups, Options, Reply},
    menu::{Lookup, Suggestion},
};
use wasm_bindgen::prelude::*;

const TEXT: &str = "# markdo

Type `/` for commands, `:` and a couple of letters for emoji, or select some text and right-click.

- [x] Live preview: **bold**, _italic_, ~~struck~~, `code`
- [ ] A link to [the docs](https://docs.rs) and one of the application's own: [](note:1)
- [ ] A wiki link to [[Home]] and one to a page nobody wrote: [[Nowhere]]

An equation, $e^{i\\pi} + 1 = 0$, and one on its own:

$$\\int_0^1 x^2 \\, dx = \\frac{1}{3}$$

| Fruit | Count | Done |
| --- | --- | --- |
| Apple | 3 | [x] |
| Pear | 12 | [ ] |

```rust
fn main() {
    println!(\"hello\");
}
```

```mermaid
graph LR
  A[Type] --> B[Preview]
```
";

/// `note:N` links, and two wiki pages.
struct Notes;

impl Resolver for Notes {
    fn resolve(&self, url: &str) -> Option<Resolved> {
        let id = url.strip_prefix("note:")?;
        Some(match id {
            "1" | "2" => Resolved::Link { href: format!("/notes/{id}"), title: format!("Note {id}") },
            _ => Resolved::Unavailable { fallback: "A deleted note".into(), hint: Some("It was deleted".into()) },
        })
    }

    fn wiki_link(&self, target: &str) -> Option<String> {
        ["Home", "Setup"].iter().any(|page| page.eq_ignore_ascii_case(target)).then(|| format!("/wiki/{target}"))
    }
}

/// Notes to link to, and a template.
struct Finder;

impl Lookups for Finder {
    fn offers(&self, lookup: Lookup) -> bool {
        matches!(lookup, Lookup::Link | Lookup::Template)
    }

    fn find(&self, lookup: Lookup, query: &str, reply: Reply<Vec<Suggestion>>) {
        let query = query.to_lowercase();
        let found = match lookup {
            Lookup::Template => vec![Suggestion {
                label: "Meeting notes".into(),
                hint: Some("template".into()),
                emoji: Some("📝".into()),
                markdown: "## Agenda\n\n- \n\n## Actions\n\n- [ ] ".into(),
            }],
            _ => ["1", "2"]
                .into_iter()
                .map(|id| Suggestion {
                    label: format!("Note {id}"),
                    hint: Some("note".into()),
                    emoji: None,
                    markdown: format!("[](note:{id})"),
                })
                .collect(),
        };
        reply.send(found.into_iter().filter(|s| s.label.to_lowercase().contains(&query)).collect());
    }
}

thread_local! {
    static EDITOR: RefCell<Option<Editor>> = const { RefCell::new(None) };
}

/// Mounts the editor in `#editor`, with markdo's assets at `base`.
///
/// # Errors
///
/// If the editor's script doesn't load.
#[wasm_bindgen]
pub async fn start(base: String) -> Result<(), JsValue> {
    let document = web_sys::window().and_then(|window| window.document()).ok_or("no document")?;
    let parent = document.get_element_by_id("editor").ok_or("no #editor")?;
    let shown = document.get_element_by_id("text").ok_or("no #text")?;
    let bundle = Bundle::load(&base).await?;
    bundle.preload();
    shown.set_text_content(Some(TEXT));
    let options = Options::new()
        .text(TEXT)
        .placeholder("Write something…")
        .wiki_links(true)
        .resolver(Notes)
        .lookups(Finder)
        .on_change(move |changes| {
            web_sys::console::log_1(&format!("{changes:?}").into());
            EDITOR.with_borrow(|editor| {
                if let Some(editor) = editor {
                    shown.set_text_content(Some(&editor.handle().text()));
                }
            });
        })
        .on_open(|href| web_sys::console::log_1(&format!("open {href}").into()))
        .on_picture(|| {
            EDITOR.with_borrow(|editor| {
                if let Some(editor) = editor {
                    editor.handle().insert_picture("![A picture](https://example.com/picture.png)");
                }
            });
        });
    let editor = bundle.mount(&parent, options);
    EDITOR.set(Some(editor));
    Ok(())
}
