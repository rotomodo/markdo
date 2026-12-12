//! Markdown for documents anyone can write and everyone reads: rendered as
//! HTML that's safe to put in a page, and a live-preview Markdown editor
//! for web pages, driven from Rust compiled to wasm.
//!
//! ```
//! let html = markdo::to_html("# Plan\n\n- [x] **ship** it <script>");
//! assert!(html.contains("<h1>Plan</h1>"));
//! assert!(html.contains("&lt;script&gt;"));
//! ```
//!
//! - [`Renderer`]: Markdown to HTML, with GitHub's tables, strikethrough and
//!   task lists, equations, and options for heading ids, `[[wiki links]]`,
//!   hard line breaks and bare addresses as links.
//! - [`Resolver`]: links of the application's own (`app:page/42`), shown
//!   as it says and never with their address; embeds ([`split_embeds`]);
//!   `[[wiki links]]`; pictures from its own site.
//! - [`table`]: a table's Markdown as a grid, and the changes an editor's
//!   grid makes to it.
//! - [`Renderer::prerender`]: a document as the editor draws it, for the
//!   server to send before the editor loads.
//! - [`headings`]: a table of contents.
//! - `menu` (the `menus` feature): what the editor's `/`, `:` and
//!   formatting menus list, and what choosing does.
//! - `editor` (the `editor` feature): the editor, mounted in a page and
//!   worked from Rust.
//! - `assets` (the `assets` feature): the editor's script, styles and
//!   fonts, for a server to serve.
//!
//! # Safety of the HTML
//!
//! Raw HTML in the Markdown shows as text, except `<br>`. Links keep their
//! address only with no scheme (relative, `/…`, `#…`) or `http`, `https` or
//! `mailto`; others go to `#`. Pictures load only over `https`, or from
//! where [`Resolver::allows_image`] says. Equations' MathML is rebuilt from
//! a short list of elements and attributes.
//!
//! # Features
//!
//! - `mathml` (default): equations as MathML. Without it they stay LaTeX
//!   for a script such as KaTeX to typeset ([`math`]).
//! - `menus`: the `menu` module.
//! - `editor`: the `editor` module (and `menus`).
//! - `assets`: the `assets` module.

#![forbid(unsafe_code)]

#[cfg(feature = "assets")]
pub mod assets;
#[cfg(feature = "editor")]
pub mod editor;
mod embed;
mod escape;
mod headings;
pub mod math;
#[cfg(feature = "menus")]
pub mod menu;
pub mod picture;
pub mod prerender;
mod render;
mod resolve;
pub mod table;
mod url;
mod wiki;

pub use embed::{Part, split_embeds};
pub use headings::{Heading, headings};
pub use pulldown_cmark;
pub use render::{DEFAULT_MAX_EMBEDS, Renderer, to_html};
pub use resolve::{Resolved, Resolver};

#[cfg(test)]
mod tests;
