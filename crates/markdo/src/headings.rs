//! A document's headings, with the ids `Renderer::heading_ids` gives them,
//! for a table of contents.

use pulldown_cmark::{Event, HeadingLevel, Parser, Tag, TagEnd};

use crate::{render::OPTIONS, wiki::link_labels};

/// A heading, as a table of contents lists it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Heading {
    /// 1 to 6.
    pub level: u8,
    /// Its text, without Markdown's marks; a `[[link]]` as its words.
    pub text: String,
    /// Its id once rendered: unique in the document, and starting `h-` so it
    /// can't clash with a page's own ids.
    pub anchor: String,
}

/// `source`'s headings in order, with the ids rendering gives them.
#[must_use]
pub fn headings(source: &str) -> Vec<Heading> {
    let mut found: Vec<(u8, String)> = Vec::new();
    let mut current: Option<(u8, String)> = None;
    for event in Parser::new_ext(source, OPTIONS) {
        match event {
            Event::Start(Tag::Heading { level, .. }) => current = Some((level_number(level), String::new())),
            Event::End(TagEnd::Heading(_)) => {
                if let Some((level, text)) = current.take() {
                    found.push((level, link_labels(&text).trim().to_owned()));
                }
            }
            Event::Text(text) | Event::Code(text) => {
                if let Some((_, heading)) = current.as_mut() {
                    heading.push_str(&text);
                }
            }
            _ => {}
        }
    }
    let mut used: Vec<String> = Vec::with_capacity(found.len());
    found
        .into_iter()
        .map(|(level, text)| {
            let base = slug(&text);
            let mut anchor = base.clone();
            let mut n = 2;
            while used.contains(&anchor) {
                anchor = format!("{base}-{n}");
                n += 1;
            }
            used.push(anchor.clone());
            Heading { level, text, anchor }
        })
        .collect()
}

fn level_number(level: HeadingLevel) -> u8 {
    match level {
        HeadingLevel::H1 => 1,
        HeadingLevel::H2 => 2,
        HeadingLevel::H3 => 3,
        HeadingLevel::H4 => 4,
        HeadingLevel::H5 => 5,
        HeadingLevel::H6 => 6,
    }
}

/// A heading's text as an id: lowercase letters and digits, dashes between
/// words, after `h-`.
fn slug(text: &str) -> String {
    const PREFIX: &str = "h-";
    let mut out = String::from(PREFIX);
    let mut dash = false;
    for c in text.chars().flat_map(char::to_lowercase) {
        if c.is_alphanumeric() {
            if dash && out.len() > PREFIX.len() {
                out.push('-');
            }
            dash = false;
            out.push(c);
        } else {
            dash = true;
        }
    }
    if out.len() == PREFIX.len() {
        out.push_str("section");
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn headings_get_unique_anchors() {
        let found = headings(
            "# Getting started\n\n## Install `markdo`\n\n## Getting started\n\n### !!!\n\n#### See [[Home|home]]",
        );
        let anchors: Vec<&str> = found.iter().map(|heading| heading.anchor.as_str()).collect();
        assert_eq!(
            anchors,
            ["h-getting-started", "h-install-markdo", "h-getting-started-2", "h-section", "h-see-home"]
        );
        assert_eq!(found[1].text, "Install markdo");
        assert_eq!(found[4].level, 4);
    }
}
