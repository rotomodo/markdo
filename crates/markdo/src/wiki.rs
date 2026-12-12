//! `[[Page title]]` and `[[Page title|its words]]` links, Obsidian's way.

use std::ops::Range;

/// One `[[…]]` link in a run of text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct WikiLink<'t> {
    /// The whole link, brackets included.
    pub(crate) range: Range<usize>,
    /// The words shown, as written: after the `|`, or the target.
    pub(crate) label_range: Range<usize>,
    /// What it links to, trimmed.
    pub(crate) target: &'t str,
    /// The words shown, trimmed: the target when there are none.
    pub(crate) label: &'t str,
}

/// The `[[links]]` in `text`, in order. Empty, unclosed or multi-line
/// brackets aren't links.
pub(crate) fn wiki_links(text: &str) -> impl Iterator<Item = WikiLink<'_>> {
    let mut from = 0;
    std::iter::from_fn(move || {
        while let Some(open) = text[from..].find("[[").map(|at| at + from) {
            let inner_start = open + 2;
            let close = text[inner_start..].find("]]")? + inner_start;
            let inner = &text[inner_start..close];
            let (target, label_start) = match inner.find('|') {
                Some(pipe) => (&inner[..pipe], inner_start + pipe + 1),
                None => (inner, inner_start),
            };
            let target = target.trim();
            if target.is_empty() || inner.contains('\n') || inner.contains("[[") {
                from = inner_start;
                continue;
            }
            from = close + 2;
            let label = text[label_start..close].trim();
            return Some(WikiLink {
                range: open..close + 2,
                label_range: label_start..close,
                target,
                label: if label.is_empty() { target } else { label },
            });
        }
        None
    })
}

/// `text` as it reads once its links are shown: their words.
pub(crate) fn link_labels(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut from = 0;
    for link in wiki_links(text) {
        out.push_str(&text[from..link.range.start]);
        out.push_str(link.label);
        from = link.range.end;
    }
    out.push_str(&text[from..]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn links_have_a_target_and_words() {
        let text = "See [[ Setup ]] and [[rules|the rules]].";
        let links: Vec<WikiLink<'_>> = wiki_links(text).collect();
        assert_eq!(links.len(), 2);
        assert_eq!((links[0].target, links[0].label), ("Setup", "Setup"));
        assert_eq!((links[1].target, links[1].label), ("rules", "the rules"));
        assert_eq!(&text[links[1].label_range.clone()], "the rules");
        assert_eq!(&text[links[1].range.clone()], "[[rules|the rules]]");
    }

    #[test]
    fn odd_brackets_are_text() {
        for text in ["[[]]", "[[ |x]]", "[[a\nb]]", "[[open", "[[a [[b]]"] {
            let targets: Vec<&str> = wiki_links(text).map(|link| link.target).collect();
            assert!(targets.iter().all(|target| *target == "b"), "{text}: {targets:?}");
        }
        assert_eq!(link_labels("Read [[Home|the start]] first"), "Read the start first");
    }
}
