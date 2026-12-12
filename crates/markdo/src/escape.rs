//! Escaping text for HTML, and undoing it for the markup this crate writes.

use std::borrow::Cow;

/// The characters `escape_html` replaces.
const SPECIAL: [char; 5] = ['&', '<', '>', '"', '\''];

/// `text`, safe in HTML text or a quoted attribute: `&`, `<`, `>`, `"` and
/// `'` as entities. Borrowed when there's nothing to escape.
pub(crate) fn escape_html(text: &str) -> Cow<'_, str> {
    if !text.contains(SPECIAL) {
        return Cow::Borrowed(text);
    }
    let mut out = String::with_capacity(text.len() + 16);
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            c => out.push(c),
        }
    }
    Cow::Owned(out)
}

/// The reverse of `escape_html`, for text it escaped: only its five
/// entities are read, anything else is kept as it is.
pub(crate) fn unescape_html(text: &str) -> Cow<'_, str> {
    if !text.contains('&') {
        return Cow::Borrowed(text);
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let entity = [("&amp;", '&'), ("&lt;", '<'), ("&gt;", '>'), ("&quot;", '"'), ("&#39;", '\'')]
            .into_iter()
            .find(|(entity, _)| rest.starts_with(entity));
        if let Some((entity, c)) = entity {
            out.push(c);
            rest = &rest[entity.len()..];
        } else {
            out.push('&');
            rest = &rest[1..];
        }
    }
    out.push_str(rest);
    Cow::Owned(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escapes_and_unescapes() {
        let raw = r#"<a href="x">Tom & 'Jerry'</a>"#;
        let escaped = escape_html(raw);
        assert_eq!(escaped, "&lt;a href=&quot;x&quot;&gt;Tom &amp; &#39;Jerry&#39;&lt;/a&gt;");
        assert_eq!(unescape_html(&escaped), raw);
        assert!(matches!(escape_html("plain"), Cow::Borrowed("plain")));
        assert_eq!(unescape_html("&nbsp; &amp;lt;"), "&nbsp; &lt;");
    }
}
