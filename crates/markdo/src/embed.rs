//! Embeds: claimed pictures on a line of their own, which the HTML marks
//! for the application to show in place (`Resolver::embeddable`).

use std::borrow::Cow;

use crate::escape::unescape_html;

/// Where an embed goes in the HTML: `<!--markdo-embed:ADDRESS-->`, the
/// address escaped so it can't end the comment. Nothing else writes one:
/// raw HTML in a document is shown as text.
pub(crate) const EMBED_MARK: &str = "<!--markdo-embed:";
pub(crate) const EMBED_END: &str = "-->";

/// A piece of rendered HTML: HTML, or an embed between.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Part<'h> {
    /// HTML that closes everything it opens.
    Html(&'h str),
    /// The address of something to show in place.
    Embed(Cow<'h, str>),
}

/// `html`, as `Renderer::to_html` wrote it, cut at its embeds.
///
/// ```
/// use markdo::{Part, Renderer, Resolved, Resolver, split_embeds};
///
/// struct Charts;
///
/// impl Resolver for Charts {
///     fn resolve(&self, url: &str) -> Option<Resolved> {
///         url.starts_with("chart:").then(|| Resolved::Pending { fallback: "Chart".into() })
///     }
///
///     fn embeddable(&self, _url: &str) -> bool {
///         true
///     }
/// }
///
/// let html = Renderer::new().resolver(&Charts).to_html("Sales:\n\n![](chart:7)");
/// assert_eq!(split_embeds(&html), [Part::Html("<p>Sales:</p>\n"), Part::Embed("chart:7".into())]);
/// ```
#[must_use]
pub fn split_embeds(html: &str) -> Vec<Part<'_>> {
    let mut parts = Vec::new();
    let mut rest = html;
    while let Some(at) = rest.find(EMBED_MARK) {
        let after = &rest[at + EMBED_MARK.len()..];
        let Some(end) = after.find(EMBED_END) else {
            break;
        };
        if !rest[..at].trim().is_empty() {
            parts.push(Part::Html(&rest[..at]));
        }
        parts.push(Part::Embed(unescape_html(&after[..end])));
        let next = &after[end + EMBED_END.len()..];
        rest = next.strip_prefix('\n').unwrap_or(next);
    }
    if !rest.trim().is_empty() || parts.is_empty() {
        parts.push(Part::Html(rest));
    }
    parts
}
