//! What the host application decides while a document renders: links of its
//! own (`app:page/42`), `[[wiki links]]`, embeds and pictures from its own
//! site.

/// The host's side of rendering. Every method has a default that leaves
/// Markdown as plain CommonMark would have it, so implement only what the
/// application uses.
///
/// Methods may be called more than once for the same address while one
/// document renders: keep them cheap (a lookup, not a request), and give
/// the same answer each time.
///
/// ```
/// use markdo::{Renderer, Resolved, Resolver};
///
/// struct Notes;
///
/// impl Resolver for Notes {
///     fn resolve(&self, url: &str) -> Option<Resolved> {
///         let id = url.strip_prefix("note:")?;
///         Some(match id {
///             "1" => Resolved::Link { href: "/notes/1".into(), title: "Groceries".into() },
///             _ => Resolved::Unavailable { fallback: "Deleted note".into(), hint: None },
///         })
///     }
/// }
///
/// let html = Renderer::new().resolver(&Notes).to_html("[](note:1) and [old](note:2)");
/// assert!(html.contains(r#"<a class="md-resolved" href="/notes/1">Groceries</a>"#));
/// assert!(html.contains(r#"<span class="md-unavailable">old</span>"#));
/// assert!(!html.contains("note:"));
/// ```
pub trait Resolver {
    /// What a link (or picture) to `url` shows, if the application claims
    /// the address: a link of its own, typically under a scheme of its own.
    /// A claimed address never appears in the HTML. `None` leaves it an
    /// ordinary link, kept only if its scheme is safe.
    fn resolve(&self, url: &str) -> Option<Resolved> {
        let _ = url;
        None
    }

    /// Whether a claimed `url` written as a picture on a line of its own
    /// (`![](app:chart/7)`) is shown in place: the HTML gets a marker there
    /// for the application to put it in (`split_embeds`). Elsewhere it's
    /// a link.
    fn embeddable(&self, url: &str) -> bool {
        let _ = url;
        false
    }

    /// Where `[[target]]` goes, with `Renderer::wiki_links` on: its address,
    /// or `None` if there's no such page (shown as `span.md-wiki-missing`).
    /// `target` is trimmed, but case and spacing are as written.
    fn wiki_link(&self, target: &str) -> Option<String> {
        let _ = target;
        None
    }

    /// Whether a picture may load from `url` though it isn't https: one on
    /// the application's own site, say. Allowing anything from the site
    /// lets a document make readers' browsers request any of its addresses,
    /// so allow only what serves pictures.
    fn allows_image(&self, url: &str) -> bool {
        let _ = url;
        false
    }
}

/// How a claimed link shows (`Resolver::resolve`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Resolved {
    /// A link to `href` (`a.md-resolved`), with `title` as its words when
    /// it has none of its own. `href` still has to have a safe scheme.
    Link {
        /// Where it goes.
        href: String,
        /// The target's name.
        title: String,
    },
    /// Not a link: its target is gone or can't be shown to this reader
    /// (`span.md-unavailable`). Its own words, or `fallback` without any,
    /// and `hint` as a tooltip.
    Unavailable {
        /// The words shown when the link has none.
        fallback: String,
        /// A tooltip saying why.
        hint: Option<String>,
    },
    /// Not looked up yet (`span.md-pending`): its own words, or `fallback`
    /// without any. The application renders again once it knows.
    Pending {
        /// The words shown when the link has none.
        fallback: String,
    },
}
