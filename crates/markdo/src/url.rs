//! Which link and picture addresses survive rendering, and where the bare
//! web addresses in text are.

use std::{borrow::Cow, ops::Range};

use pulldown_cmark::CowStr;

use crate::Resolver;

/// The schemes a link may have. `javascript:`, `data:` and the rest go
/// nowhere.
const LINK_SCHEMES: [&str; 3] = ["http", "https", "mailto"];

/// The URL's scheme, lowercased, if it has one: what comes before a `:`
/// that's ahead of any `/`, `?` or `#`. Browsers ignore whitespace and
/// control characters in a scheme (`java\tscript:`), so they're skipped
/// here too.
pub(crate) fn scheme(url: &str) -> Option<Cow<'_, str>> {
    let end = url.find([':', '/', '?', '#'])?;
    if !url[end..].starts_with(':') {
        return None;
    }
    let raw = &url[..end];
    if raw.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'+' | b'-' | b'.')) {
        return Some(Cow::Borrowed(raw));
    }
    let cleaned: String = raw.chars().filter(|c| !c.is_whitespace() && !c.is_control()).collect();
    Some(Cow::Owned(cleaned.to_ascii_lowercase()))
}

/// Web and mail links, and links within the site (`/…`, `#…`, relative);
/// anything else becomes `#`.
pub(crate) fn safe_link(url: CowStr<'_>) -> CowStr<'_> {
    let allowed = scheme(&url).is_none_or(|scheme| LINK_SCHEMES.contains(&scheme.as_ref()));
    if allowed { url } else { CowStr::Borrowed("#") }
}

/// Pictures only over https, so a page can't be made to load from anywhere
/// odd, or what the resolver allows (`Resolver::allows_image`). Anything
/// else loses its address.
pub(crate) fn safe_image<'a>(url: CowStr<'a>, resolver: Option<&dyn Resolver>) -> CowStr<'a> {
    let allowed = scheme(&url).as_deref() == Some("https") || resolver.is_some_and(|r| r.allows_image(&url));
    if allowed { url } else { CowStr::Borrowed("") }
}

/// Where the bare web addresses in `text` are (`https://…` or `http://…`,
/// not inside a word), as byte ranges: up to the next space or `<`, `>`,
/// `"`, less punctuation that ends the sentence rather than the address (a
/// `)` stays if the address opened one, as Wikipedia's do).
pub(crate) fn bare_urls(text: &str) -> impl Iterator<Item = Range<usize>> + '_ {
    let mut from = 0;
    std::iter::from_fn(move || {
        while let Some(at) = text[from..].find("http").map(|at| at + from) {
            let rest = &text[at..];
            let word_start = text[..at].chars().next_back().is_none_or(|c| !c.is_alphanumeric());
            let scheme = ["https://", "http://"].into_iter().find(|scheme| rest.starts_with(scheme));
            let Some(scheme) = scheme.filter(|_| word_start) else {
                from = at + "http".len();
                continue;
            };
            let len = rest.find(|c: char| c.is_whitespace() || matches!(c, '<' | '>' | '"')).unwrap_or(rest.len());
            from = at + len.max(1);
            let url = trim_url_end(&rest[..len]);
            if url.len() > scheme.len() {
                return Some(at..at + url.len());
            }
        }
        None
    })
}

/// `url` less the punctuation after it that belongs to the sentence.
fn trim_url_end(mut url: &str) -> &str {
    loop {
        let trimmed = url.trim_end_matches(['.', ',', ';', ':', '!', '?', '\'', '*', '_', '~']);
        let trimmed = match trimmed.strip_suffix(')') {
            Some(shorter) if trimmed.matches('(').count() < trimmed.matches(')').count() => shorter,
            _ => trimmed,
        };
        if trimmed.len() == url.len() {
            return url;
        }
        url = trimmed;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn urls(text: &str) -> Vec<&str> {
        bare_urls(text).map(|range| &text[range]).collect()
    }

    #[test]
    fn schemes_read_as_browsers_read_them() {
        assert_eq!(scheme("JaVaScript:x").as_deref(), Some("javascript"));
        assert_eq!(scheme("java\tscript:x").as_deref(), Some("javascript"));
        assert_eq!(scheme("/a:b"), None);
        assert_eq!(scheme("notes/today"), None);
        assert!(matches!(scheme("https://a.io"), Some(Cow::Borrowed("https"))));
    }

    #[test]
    fn bare_addresses_end_where_the_sentence_does() {
        assert_eq!(urls("see https://a.io/x. and http://b.io, ok"), ["https://a.io/x", "http://b.io"]);
        assert_eq!(
            urls("(https://en.wikipedia.org/wiki/Rust_(language))"),
            ["https://en.wikipedia.org/wiki/Rust_(language)"]
        );
        assert_eq!(urls("xhttps://a.io https:// http"), Vec::<&str>::new());
        assert_eq!(urls("<https://a.io>"), ["https://a.io"]);
    }
}
