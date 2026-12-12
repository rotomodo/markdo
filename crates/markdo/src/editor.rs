//! The live-preview editor in a web page, for an application whose own
//! code is Rust compiled to wasm (the `editor` feature).
//!
//! The editor is JavaScript (CodeMirror 6, in `assets/`), loaded from where
//! the application serves markdo's assets ([`Bundle::load`]; the `assets`
//! feature has them for a server to serve). It calls back into this Rust,
//! in the same call, for what only Rust knows: pictures and the
//! application's own links rendered ([`crate::Renderer::piece_html`], with
//! the application's [`Resolver`]), changes to tables ([`crate::table`]),
//! and what its menus list and do ([`crate::menu`], and the application's
//! own menus through [`Lookups`]).
//!
//! ```no_run
//! # async fn run(parent: web_sys::Element) -> Result<(), wasm_bindgen::JsValue> {
//! use markdo::editor::{Bundle, Options};
//!
//! let bundle = Bundle::load("/markdo/").await?;
//! bundle.preload();
//! let editor = bundle.mount(
//!     &parent,
//!     Options::new().text("# Notes\n\nStart here.").on_change(|changes| {
//!         // Send them to the server, say.
//!         let _ = changes;
//!     }),
//! );
//! let text = editor.handle().text();
//! # let _ = text;
//! # Ok(())
//! # }
//! ```
//!
//! Text crosses as changes ([`Change`]), never whole: what's typed comes out
//! of [`Options::on_change`] a moment after typing pauses, and the
//! application's own changes go in with [`Handle::apply_changes`]. Offsets
//! are UTF-16 units, as JavaScript counts them.
//!
//! Editing together (merging people's changes, sending cursors) is the
//! application's: the editor takes changes in and gives them out, and
//! draws other people's cursors ([`Handle::set_cursors`]).
//!
//! The bindings use `inline_js`, so build with wasm-bindgen's `web` or
//! `bundler` target (not `no-modules`).

use std::{cell::RefCell, fmt, rc::Rc};

use js_sys::{Array, Function, Object, Promise, Reflect};
use wasm_bindgen::{JsCast, prelude::*};
use wasm_bindgen_futures::JsFuture;

use crate::{
    Renderer, Resolver,
    menu::{self, Command, Edit, Kind, Lookup, Menu, Menus, Place, Suggestion, Then},
    table::{self, Cell, Outcome, TableOp},
};

#[wasm_bindgen(inline_js = "export function load(url) { return import(new URL(url, document.baseURI).href); }")]
extern "C" {
    #[wasm_bindgen(catch, js_name = load)]
    fn import_module(url: &str) -> Result<Promise, JsValue>;
}

#[wasm_bindgen]
extern "C" {
    /// editor.js, loaded.
    #[derive(Clone)]
    type Module;

    #[wasm_bindgen(method, js_name = mountMarkdown)]
    fn mount_markdown(this: &Module, parent: &web_sys::Element, options: &Object) -> JsHandle;

    #[wasm_bindgen(method)]
    fn preload(this: &Module) -> Promise;

    #[wasm_bindgen(method)]
    fn watch(this: &Module);

    /// What `mountMarkdown` returns.
    #[derive(Clone)]
    type JsHandle;

    #[wasm_bindgen(method, js_name = isSettled)]
    fn is_settled(this: &JsHandle) -> bool;
    #[wasm_bindgen(method)]
    fn text(this: &JsHandle) -> String;
    #[wasm_bindgen(method, js_name = hasTyping)]
    fn has_typing(this: &JsHandle) -> bool;
    #[wasm_bindgen(method)]
    fn flush(this: &JsHandle);
    #[wasm_bindgen(method, js_name = applyChanges)]
    fn apply_changes(this: &JsHandle, changes: &Array) -> bool;
    #[wasm_bindgen(method, js_name = setText)]
    fn set_text(this: &JsHandle, text: &str);
    #[wasm_bindgen(method, js_name = setReadOnly)]
    fn set_read_only(this: &JsHandle, on: bool);
    #[wasm_bindgen(method)]
    fn refresh(this: &JsHandle);
    #[wasm_bindgen(method, js_name = setAnchors)]
    fn set_anchors(this: &JsHandle, anchors: &Array);
    #[wasm_bindgen(method)]
    fn goto(this: &JsHandle, anchor: &str) -> bool;
    #[wasm_bindgen(method, js_name = insertPicture)]
    fn insert_picture(this: &JsHandle, markdown: &str);
    #[wasm_bindgen(method, js_name = focusStart)]
    fn focus_start(this: &JsHandle);
    #[wasm_bindgen(method)]
    fn focus(this: &JsHandle);
    #[wasm_bindgen(method)]
    fn selection(this: &JsHandle) -> JsValue;
    #[wasm_bindgen(method, js_name = setCursors)]
    fn set_cursors(this: &JsHandle, cursors: &Array);
    #[wasm_bindgen(method)]
    fn destroy(this: &JsHandle);
}

/// The editor's script, loaded: what mounts editors.
#[derive(Clone)]
pub struct Bundle {
    module: Module,
}

impl fmt::Debug for Bundle {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Bundle").finish_non_exhaustive()
    }
}

impl Bundle {
    /// Loads the editor's script from `base`, the address markdo's assets
    /// are served at (`/markdo/`, say; relative to the page), where it
    /// finds the rest as it needs them.
    ///
    /// # Errors
    ///
    /// What the browser threw if the script didn't load.
    pub async fn load(base: &str) -> Result<Bundle, JsValue> {
        let url = format!("{}/editor.js", base.trim_end_matches('/'));
        let module = JsFuture::from(import_module(&url)?).await?;
        Ok(Bundle { module: module.unchecked_into() })
    }

    /// Starts loading everything the editor draws with (KaTeX and its
    /// fonts, the diagram drawer, every code language), so editors opened
    /// later draw whole at once. Call it soon after the page loads.
    pub fn preload(&self) {
        // Settles once they're in; nothing waits on it.
        let _loading = self.module.preload();
    }

    /// Has rendered Markdown in the page (markdo's HTML, in an element with
    /// the class `md-doc`) done up as it appears, now and from now on: code
    /// highlighted, Mermaid diagrams drawn, equations set by KaTeX.
    pub fn watch_rendered(&self) {
        self.module.watch();
    }

    /// Mounts an editor in `parent`. If `parent` holds the document
    /// prerendered ([`crate::Renderer::prerender`]), the editor takes its
    /// place once it's drawn the same. The editor goes when the returned
    /// [`Editor`] is dropped.
    #[must_use = "the editor goes when the Editor is dropped"]
    pub fn mount(&self, parent: &web_sys::Element, options: Options) -> Editor {
        let Options {
            text,
            read_only,
            placeholder,
            wiki_links,
            anchors,
            commands,
            resolver,
            lookups,
            on_change,
            on_blur,
            on_selection,
            on_open,
            on_picture,
        } = options;

        let mut menus = Menus::new().pictures(on_picture.is_some());
        if let Some((page, cell)) = commands {
            menus = menus.commands(page, cell);
        }
        if let Some(lookups) = &lookups {
            for lookup in Lookup::ALL {
                menus = menus.lookup(lookup, lookups.offers(lookup));
            }
        }
        let host = Host { resolver, lookups, menus, found: RefCell::new(Found::default()) };
        let closures = Closures::new(Rc::new(host), on_change, on_blur, on_selection, on_open, on_picture);

        let js = Object::new();
        set(&js, "text", &text.into());
        set(&js, "readOnly", &read_only.into());
        set(&js, "placeholder", &placeholder.into());
        set(&js, "wikiLinks", &wiki_links.into());
        set(&js, "anchors", &strings(&anchors));
        // The grid's menu adds "Edit as Markdown" itself, last.
        let ops: Array = TableOp::ALL
            .iter()
            .filter(|op| **op != TableOp::AsMarkdown)
            .map(|op| Array::of2(&op.as_str().into(), &op.label().into()))
            .collect();
        set(&js, "tableOps", &ops);
        closures.wire(&js);

        let handle = Handle { js: self.module.mount_markdown(parent, &js) };
        Editor { handle, _closures: closures }
    }
}

/// How an editor starts, and what it tells the application.
#[derive(Default)]
pub struct Options {
    text: String,
    read_only: bool,
    placeholder: String,
    wiki_links: bool,
    anchors: Vec<String>,
    commands: Option<(&'static [Command], &'static [Command])>,
    resolver: Option<Rc<dyn Resolver>>,
    lookups: Option<Rc<dyn Lookups>>,
    on_change: Option<Box<dyn FnMut(Vec<Change>)>>,
    on_blur: Option<Box<dyn FnMut()>>,
    on_selection: Option<Box<dyn FnMut()>>,
    on_open: Option<Box<dyn FnMut(String)>>,
    on_picture: Option<Box<dyn FnMut()>>,
}

impl fmt::Debug for Options {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Options")
            .field("text", &self.text)
            .field("read_only", &self.read_only)
            .field("placeholder", &self.placeholder)
            .field("wiki_links", &self.wiki_links)
            .field("anchors", &self.anchors)
            .field("has_resolver", &self.resolver.is_some())
            .field("has_lookups", &self.lookups.is_some())
            .finish_non_exhaustive()
    }
}

impl Options {
    /// An empty, editable document.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// The Markdown to start with.
    #[must_use]
    pub fn text(mut self, text: impl Into<String>) -> Self {
        self.text = text.into();
        self
    }

    /// Whether it can be changed (later: [`Handle::set_read_only`]).
    #[must_use]
    pub fn read_only(mut self, on: bool) -> Self {
        self.read_only = on;
        self
    }

    /// What an empty document says.
    #[must_use]
    pub fn placeholder(mut self, text: impl Into<String>) -> Self {
        self.placeholder = text.into();
        self
    }

    /// Whether `[[Page title]]` is a link, to where the resolver's
    /// [`Resolver::wiki_link`] says.
    #[must_use]
    pub fn wiki_links(mut self, on: bool) -> Self {
        self.wiki_links = on;
        self
    }

    /// The headings' anchors, in order ([`crate::headings`]): where
    /// `#anchor` links and [`Handle::goto`] go.
    #[must_use]
    pub fn anchors(mut self, anchors: Vec<String>) -> Self {
        self.anchors = anchors;
        self
    }

    /// The `/` commands, in the document and in a table's cell, in place of
    /// [`menu::COMMANDS`] and [`menu::CELL_COMMANDS`].
    #[must_use]
    pub fn commands(mut self, page: &'static [Command], cell: &'static [Command]) -> Self {
        self.commands = Some((page, cell));
        self
    }

    /// The application's own links, pictures and `[[wiki links]]`.
    #[must_use]
    pub fn resolver(mut self, resolver: impl Resolver + 'static) -> Self {
        self.resolver = Some(Rc::new(resolver));
        self
    }

    /// The application's own menus.
    #[must_use]
    pub fn lookups(mut self, lookups: impl Lookups + 'static) -> Self {
        self.lookups = Some(Rc::new(lookups));
        self
    }

    /// What was typed since the last time, a moment after typing pauses (and
    /// when the editor loses focus, or [`Handle::flush`]): never what the
    /// application put in itself.
    #[must_use]
    pub fn on_change(mut self, f: impl FnMut(Vec<Change>) + 'static) -> Self {
        self.on_change = Some(Box::new(f));
        self
    }

    /// Focus left the editor.
    #[must_use]
    pub fn on_blur(mut self, f: impl FnMut() + 'static) -> Self {
        self.on_blur = Some(Box::new(f));
        self
    }

    /// The selection moved, or focus came or went (at most every 100 ms):
    /// [`Handle::selection`] says where it is.
    #[must_use]
    pub fn on_selection(mut self, f: impl FnMut() + 'static) -> Self {
        self.on_selection = Some(Box::new(f));
        self
    }

    /// A link to follow (a click, or Ctrl/Cmd+click on one being edited):
    /// one on this site, or one of the application's own as its resolver
    /// renders it. Web addresses elsewhere open in a new tab, and
    /// `#anchor`s go to their heading, without asking.
    #[must_use]
    pub fn on_open(mut self, f: impl FnMut(String) + 'static) -> Self {
        self.on_open = Some(Box::new(f));
        self
    }

    /// `/image` was chosen: the application asks for a picture (a file box,
    /// an upload) and puts its Markdown in with [`Handle::insert_picture`].
    /// Without it, there's no `/image`.
    #[must_use]
    pub fn on_picture(mut self, f: impl FnMut() + 'static) -> Self {
        self.on_picture = Some(Box::new(f));
        self
    }
}

/// The application's own menus ([`Lookup`]), opened from an `@` that `/link`,
/// `/embed` or `/template` puts in.
pub trait Lookups {
    /// Whether it answers `lookup`: its `/` command is only offered if so.
    fn offers(&self, lookup: Lookup) -> bool;

    /// What `query` (typed after the `@`) finds for `lookup`, best first,
    /// sent with `reply` now or later (after a request, say). Asked once
    /// typing pauses; only the latest answer counts.
    fn find(&self, lookup: Lookup, query: &str, reply: Reply<Vec<Suggestion>>);

    /// The Markdown `chosen` puts in: its own `markdown`, unless this says
    /// otherwise (a template's text, fetched now). `None` puts in nothing.
    fn choose(&self, lookup: Lookup, chosen: &Suggestion, reply: Reply<Option<String>>) {
        let _ = lookup;
        reply.send(Some(chosen.markdown.clone()));
    }
}

/// An answer to send, now or later. Dropping it answers nothing.
pub struct Reply<T>(Box<dyn FnOnce(T)>);

impl<T> Reply<T> {
    fn new(f: impl FnOnce(T) + 'static) -> Self {
        Reply(Box::new(f))
    }

    /// Sends the answer.
    pub fn send(self, value: T) {
        (self.0)(value);
    }
}

impl<T> fmt::Debug for Reply<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Reply").finish_non_exhaustive()
    }
}

/// A change to the text: `from..to` becomes `insert`. Offsets are UTF-16
/// units in the text before any change of the set it's in.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct Change {
    /// Where it starts.
    pub from: usize,
    /// Where it ends.
    pub to: usize,
    /// What goes in.
    pub insert: String,
}

/// Someone else's cursor ([`Handle::set_cursors`]): a bar at `head` in
/// `color`, `anchor..head` tinted, and `label` shown when it's hovered.
/// Offsets are UTF-16 units.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct Cursor {
    /// Where the selection starts.
    pub anchor: usize,
    /// Where the cursor is.
    pub head: usize,
    /// A CSS colour.
    pub color: String,
    /// Who it is.
    pub label: Option<String>,
}

/// A mounted editor. It goes when this is dropped; [`Editor::handle`] is
/// what works it.
pub struct Editor {
    handle: Handle,
    // Called by the editor's script until it's destroyed, in `drop`.
    _closures: Closures,
}

impl fmt::Debug for Editor {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Editor").finish_non_exhaustive()
    }
}

impl Editor {
    /// What works the editor; it can be cloned into callbacks. Once the
    /// editor's gone, it does nothing.
    #[must_use]
    pub fn handle(&self) -> &Handle {
        &self.handle
    }
}

impl Drop for Editor {
    fn drop(&mut self) {
        // Before the closures go: it calls them until then.
        self.handle.js.destroy();
    }
}

/// Works a mounted editor. Once the [`Editor`] is dropped, it does nothing.
#[derive(Clone)]
pub struct Handle {
    js: JsHandle,
}

impl fmt::Debug for Handle {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Handle").finish_non_exhaustive()
    }
}

impl Handle {
    /// Whether it's drawn as it'll stay: what it draws with has loaded,
    /// which [`Bundle::preload`] sees to.
    #[must_use]
    pub fn is_settled(&self) -> bool {
        self.js.is_settled()
    }

    /// The text.
    #[must_use]
    pub fn text(&self) -> String {
        self.js.text()
    }

    /// Whether there's typing that hasn't gone to [`Options::on_change`]
    /// yet.
    #[must_use]
    pub fn has_typing(&self) -> bool {
        self.js.has_typing()
    }

    /// Sends what's been typed to [`Options::on_change`] now.
    pub fn flush(&self) {
        self.js.flush();
    }

    /// Takes in the application's changes (someone else's, say), unless
    /// there's typing waiting to go: then nothing changes, and it's
    /// `false`. Flush, apply what the typing makes of the text, and try
    /// again.
    #[must_use = "nothing changes while there's typing waiting"]
    pub fn apply_changes(&self, changes: &[Change]) -> bool {
        let list: Array = changes
            .iter()
            .map(|change| Array::of3(&change.from.into(), &change.to.into(), &change.insert.as_str().into()))
            .collect();
        self.js.apply_changes(&list)
    }

    /// Starts over from `text`, put in as the smallest change from what's
    /// there so the cursor keeps its place. Typing not yet sent is dropped.
    pub fn set_text(&self, text: &str) {
        self.js.set_text(text);
    }

    /// Whether it can be changed.
    pub fn set_read_only(&self, on: bool) {
        self.js.set_read_only(on);
    }

    /// The resolver's answers changed (a link's title, a page written):
    /// everything it rendered is asked for again.
    pub fn refresh(&self) {
        self.js.refresh();
    }

    /// The headings' anchors, in order ([`Options::anchors`]).
    pub fn set_anchors(&self, anchors: &[String]) {
        self.js.set_anchors(&strings(anchors));
    }

    /// Scrolls the heading with `anchor` to the top: `false` if there's
    /// none. What's sticky at the top is cleared by the CSS `--md-sticky`.
    #[allow(clippy::must_use_candidate, reason = "scrolling is what it's for; whether it could is extra")]
    pub fn goto(&self, anchor: &str) -> bool {
        self.js.goto(anchor)
    }

    /// `/image`'s picture, as Markdown (`![name](https://…)`): in a
    /// paragraph of its own where the command was.
    pub fn insert_picture(&self, markdown: &str) {
        self.js.insert_picture(markdown);
    }

    /// Focus, the cursor at the start.
    pub fn focus_start(&self) {
        self.js.focus_start();
    }

    /// Focus, the cursor where it was.
    pub fn focus(&self) {
        self.js.focus();
    }

    /// Where the selection is, `(anchor, head)` in UTF-16 units; `None`
    /// when the editor doesn't have focus.
    #[must_use]
    pub fn selection(&self) -> Option<(usize, usize)> {
        let pair = self.js.selection().dyn_into::<Array>().ok()?;
        Some((index(&pair.get(0))?, index(&pair.get(1))?))
    }

    /// Other people's cursors, in place of those shown: placed in the text
    /// as it reads now, and moved along with typing until the next call.
    pub fn set_cursors(&self, cursors: &[Cursor]) {
        let list: Array = cursors
            .iter()
            .map(|cursor| {
                let js = Object::new();
                set(&js, "anchor", &cursor.anchor.into());
                set(&js, "head", &cursor.head.into());
                set(&js, "color", &cursor.color.as_str().into());
                set(&js, "label", &cursor.label.as_deref().map_or(JsValue::NULL, JsValue::from));
                JsValue::from(js)
            })
            .collect();
        self.js.set_cursors(&list);
    }
}

/// What a lookup last found, for a pick from its menu.
#[derive(Default)]
struct Found {
    /// Bumped on each ask, so a late answer to an earlier one is dropped.
    asked: u64,
    lookup: Option<Lookup>,
    suggestions: Vec<Suggestion>,
}

/// The application's side, as the editor's script asks it.
struct Host {
    resolver: Option<Rc<dyn Resolver>>,
    lookups: Option<Rc<dyn Lookups>>,
    menus: Menus,
    found: RefCell<Found>,
}

impl Host {
    fn renderer(&self) -> Renderer<'_> {
        match &self.resolver {
            Some(resolver) => Renderer::new().resolver(resolver.as_ref()),
            None => Renderer::new(),
        }
    }

    fn render(&self, src: &str) -> String {
        self.renderer().piece_html(src)
    }

    fn claims(&self, url: &str) -> bool {
        self.resolver.as_ref().is_some_and(|resolver| resolver.resolve(url).is_some())
    }

    fn wiki_link(&self, target: &str) -> Option<String> {
        self.resolver.as_ref()?.wiki_link(target)
    }

    /// Table `src` changed by `op` from the cell at `row`, `col` (or moved
    /// to row `to`): `[markdown, row, col]`, the Markdown empty for a table
    /// that's gone; null for no change.
    fn table_edit(src: &str, op: &str, row: usize, col: usize, to: Option<usize>) -> JsValue {
        let edit = match (op, to) {
            ("move_row", Some(to)) => table::Edit::MoveRow { to },
            _ => match op.parse() {
                Ok(op) => table::Edit::Op(op),
                Err(_) => return JsValue::NULL,
            },
        };
        match table::edit(src, edit, Cell { row, col }) {
            Some(Outcome::Changed { markdown, cell }) => {
                Array::of3(&markdown.into(), &cell.row.into(), &cell.col.into()).into()
            }
            Some(Outcome::Removed) => Array::of3(&"".into(), &0.into(), &0.into()).into(),
            None => JsValue::NULL,
        }
    }

    /// A menu's question (menu.js `store.ask`), answered through `reply`.
    fn ask(self: &Rc<Self>, msg: &JsValue, reply: Function) {
        let send = move |value: JsValue| {
            // The script's own function: it doesn't throw.
            let _ = reply.call1(&JsValue::NULL, &value);
        };
        let place = place_of(&get(msg, "place"));
        let kind = string(&get(msg, "kind")).and_then(|kind| kind.parse::<Kind>().ok());
        match (string(&get(msg, "t")).as_deref(), kind) {
            (Some("menu"), Some(Kind::Lookup(lookup))) => self.find(lookup, &place, send),
            (Some("menu"), Some(kind)) => send(self.menus.menu(kind, &place).map_or(JsValue::NULL, |m| menu_js(&m))),
            (Some("pick"), Some(Kind::Lookup(lookup))) => match index(&get(msg, "index")) {
                Some(index) => self.choose(lookup, index, place, send),
                None => send(JsValue::NULL),
            },
            (Some("pick"), Some(kind)) => {
                let edit = index(&get(msg, "index")).and_then(|index| self.menus.pick(kind, index, &place));
                send(edit.as_ref().map_or(JsValue::NULL, edit_js));
            }
            (Some("shortcut"), _) => {
                let letter = string(&get(msg, "letter")).and_then(|letter| letter.chars().next());
                let edit = letter.and_then(|letter| self.menus.shortcut(letter, &place));
                send(edit.as_ref().map_or(JsValue::NULL, edit_js));
            }
            _ => send(JsValue::NULL),
        }
    }

    fn find(self: &Rc<Self>, lookup: Lookup, place: &Place, send: impl FnOnce(JsValue) + 'static) {
        let Some(lookups) = self.lookups.as_ref().filter(|lookups| lookups.offers(lookup)) else {
            return send(JsValue::NULL);
        };
        let asked = {
            let mut found = self.found.borrow_mut();
            found.asked += 1;
            found.asked
        };
        let host = Rc::clone(self);
        let reply = Reply::new(move |suggestions: Vec<Suggestion>| {
            let menu = menu::lookup_menu(lookup, &suggestions);
            {
                let mut found = host.found.borrow_mut();
                if found.asked != asked {
                    return;
                }
                found.lookup = Some(lookup);
                found.suggestions = suggestions;
            }
            send(menu_js(&menu));
        });
        lookups.find(lookup, place.query(), reply);
    }

    fn choose(&self, lookup: Lookup, index: usize, place: Place, send: impl FnOnce(JsValue) + 'static) {
        let chosen = {
            let found = self.found.borrow();
            (found.lookup == Some(lookup)).then(|| found.suggestions.get(index).cloned()).flatten()
        };
        let (Some(lookups), Some(chosen)) = (&self.lookups, chosen) else {
            return send(JsValue::NULL);
        };
        let reply = Reply::new(move |markdown: Option<String>| {
            let edit = markdown.map(|markdown| menu::lookup_edit(lookup, &place, &markdown));
            send(edit.as_ref().map_or(JsValue::NULL, edit_js));
        });
        lookups.choose(lookup, &chosen, reply);
    }
}

/// `Host::table_edit`, as the script calls it.
type TableEdit = dyn FnMut(String, String, usize, usize, Option<usize>) -> JsValue;

/// The Rust the editor's script calls, kept for as long as it can call.
struct Closures {
    render: Closure<dyn FnMut(String) -> String>,
    claims: Closure<dyn FnMut(String) -> bool>,
    wiki_link: Closure<dyn FnMut(String) -> Option<String>>,
    table_edit: Closure<TableEdit>,
    ask: Closure<dyn FnMut(JsValue, Function)>,
    on_change: Option<Closure<dyn FnMut(JsValue)>>,
    on_blur: Option<Closure<dyn FnMut()>>,
    on_selection: Option<Closure<dyn FnMut()>>,
    on_open: Option<Closure<dyn FnMut(String)>>,
    on_picture: Option<Closure<dyn FnMut()>>,
}

impl Closures {
    fn new(
        host: Rc<Host>,
        on_change: Option<Box<dyn FnMut(Vec<Change>)>>,
        on_blur: Option<Box<dyn FnMut()>>,
        on_selection: Option<Box<dyn FnMut()>>,
        on_open: Option<Box<dyn FnMut(String)>>,
        on_picture: Option<Box<dyn FnMut()>>,
    ) -> Self {
        let render = Closure::new({
            let host = Rc::clone(&host);
            move |src: String| host.render(&src)
        });
        let claims = Closure::new({
            let host = Rc::clone(&host);
            move |url: String| host.claims(&url)
        });
        let wiki_link = Closure::new({
            let host = Rc::clone(&host);
            move |target: String| host.wiki_link(&target)
        });
        let table_edit =
            Closure::new(|src: String, op: String, row, col, to| Host::table_edit(&src, &op, row, col, to));
        let ask = Closure::new(move |msg: JsValue, reply: Function| host.ask(&msg, reply));
        Closures {
            render,
            claims,
            wiki_link,
            table_edit,
            ask,
            on_change: on_change.map(|mut f| Closure::new(move |list: JsValue| f(changes_of(&list)))),
            on_blur: on_blur.map(Closure::new),
            on_selection: on_selection.map(Closure::new),
            on_open: on_open.map(Closure::new),
            on_picture: on_picture.map(Closure::new),
        }
    }

    /// Puts them in the options for `mountMarkdown`.
    fn wire(&self, options: &Object) {
        let host = Object::new();
        set(&host, "render", self.render.as_ref());
        set(&host, "claims", self.claims.as_ref());
        set(&host, "wikiLink", self.wiki_link.as_ref());
        set(&host, "tableEdit", self.table_edit.as_ref());
        set(&host, "ask", self.ask.as_ref());
        set(options, "host", &host);
        let callbacks: [(&str, Option<&JsValue>); 5] = [
            ("onChange", self.on_change.as_ref().map(AsRef::as_ref)),
            ("onBlur", self.on_blur.as_ref().map(AsRef::as_ref)),
            ("onSelection", self.on_selection.as_ref().map(AsRef::as_ref)),
            ("onOpen", self.on_open.as_ref().map(AsRef::as_ref)),
            ("onPicture", self.on_picture.as_ref().map(AsRef::as_ref)),
        ];
        for (name, callback) in callbacks {
            if let Some(callback) = callback {
                set(options, name, callback);
            }
        }
    }
}

/// Sets `key` on `object`, a plain object of ours, which can't refuse it.
fn set(object: &Object, key: &str, value: &JsValue) {
    let _ = Reflect::set(object, &key.into(), value);
}

/// `value[key]`; undefined for anything that isn't there.
fn get(value: &JsValue, key: &str) -> JsValue {
    Reflect::get(value, &key.into()).unwrap_or(JsValue::UNDEFINED)
}

fn string(value: &JsValue) -> Option<String> {
    value.as_string()
}

/// A JavaScript number that's an index or an offset: whole and not
/// negative.
fn index(value: &JsValue) -> Option<usize> {
    let n = value.as_f64()?;
    let whole = n.is_finite() && n >= 0.0 && n.fract() == 0.0 && n <= f64::from(u32::MAX);
    // In range and whole, just checked.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    whole.then_some(n as usize)
}

fn strings(list: &[String]) -> Array {
    list.iter().map(|s| JsValue::from(s.as_str())).collect()
}

fn place_of(value: &JsValue) -> Place {
    Place {
        text: string(&get(value, "text")).unwrap_or_default(),
        from: index(&get(value, "from")).unwrap_or(0),
        to: index(&get(value, "to")).unwrap_or(0),
        cell: get(value, "cell").is_truthy(),
    }
}

/// `[[from, to, insert], …]` from the script; anything else in it skipped.
fn changes_of(list: &JsValue) -> Vec<Change> {
    let Some(list) = list.dyn_ref::<Array>() else {
        return Vec::new();
    };
    list.iter()
        .filter_map(|entry| {
            let entry = entry.dyn_into::<Array>().ok()?;
            Some(Change { from: index(&entry.get(0))?, to: index(&entry.get(1))?, insert: string(&entry.get(2))? })
        })
        .collect()
}

fn menu_js(menu: &Menu) -> JsValue {
    let js = Object::new();
    set(&js, "title", &menu.title.into());
    let items: Array = menu
        .items
        .iter()
        .map(|item| {
            let js = Object::new();
            set(&js, "label", &item.label.as_str().into());
            set(&js, "hint", &item.hint.as_deref().map_or(JsValue::NULL, JsValue::from));
            set(&js, "emoji", &item.emoji.as_deref().map_or(JsValue::NULL, JsValue::from));
            JsValue::from(js)
        })
        .collect();
    set(&js, "items", &items);
    set(&js, "empty", &menu.empty.map_or(JsValue::NULL, JsValue::from));
    js.into()
}

fn edit_js(edit: &Edit) -> JsValue {
    let js = Object::new();
    set(&js, "start", &edit.start.into());
    set(&js, "end", &edit.end.into());
    set(&js, "insert", &edit.insert.as_str().into());
    set(&js, "select", &Array::of2(&edit.select.0.into(), &edit.select.1.into()));
    let then = edit.then.map_or(JsValue::NULL, |then| {
        let js = Object::new();
        match then {
            Then::Menu { kind, at } => {
                set(&js, "kind", &kind.as_str().into());
                set(&js, "at", &at.into());
            }
            Then::Picture => set(&js, "kind", &"picture".into()),
            Then::Grid { at } => {
                set(&js, "kind", &"grid".into());
                set(&js, "at", &at.into());
            }
        }
        js.into()
    });
    set(&js, "then", &then);
    js.into()
}
