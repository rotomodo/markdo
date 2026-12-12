//! Finding emoji for the editor's menu (`/emoji`, or `:` and a couple of
//! letters: `:ta` finds 🎉 by its shortcode, `tada`): every one in Unicode,
//! by name and by GitHub's shortcodes (the `emojis` crate).

use emojis::Emoji;

/// The most the menu lists at once; typing on narrows it.
pub(crate) const MENU_LIMIT: usize = 40;

/// The emoji `query` finds, best first, at most `limit` of them: a
/// shortcode that's exactly it, then shortcodes starting with it, names
/// starting with it, and any shortcode or name with a word that does. An
/// empty query lists them in Unicode's order (smileys first).
pub(crate) fn find(query: &str, limit: usize) -> Vec<&'static Emoji> {
    let query = query.trim().to_lowercase();
    if query.is_empty() {
        return emojis::iter().take(limit).collect();
    }
    let mut ranked: Vec<(u8, &'static Emoji)> =
        emojis::iter().filter_map(|emoji| rank(emoji, &query).map(|rank| (rank, emoji))).collect();
    // Stable, so each rank keeps Unicode's order.
    ranked.sort_by_key(|(rank, _)| *rank);
    ranked.into_iter().take(limit).map(|(_, emoji)| emoji).collect()
}

fn rank(emoji: &Emoji, query: &str) -> Option<u8> {
    let name = emoji.name().to_lowercase();
    if emoji.shortcodes().any(|code| code == query) {
        Some(0)
    } else if emoji.shortcodes().any(|code| code.starts_with(query)) {
        Some(1)
    } else if name.starts_with(query) {
        Some(2)
    } else if emoji
        .shortcodes()
        .flat_map(|code| code.split(['_', '-']))
        .chain(name.split([' ', '-', ':']))
        .any(|word| word.starts_with(query))
    {
        Some(3)
    } else {
        None
    }
}

/// The emoji a whole shortcode stands for: `tada` is 🎉.
pub(crate) fn by_shortcode(code: &str) -> Option<&'static Emoji> {
    emojis::get_by_shortcode(&code.to_lowercase())
}

/// What's typed after a `:` can be a shortcode being looked up: letters,
/// digits, `_`, `+` and `-` (as in `+1`), nothing else.
pub(crate) fn is_query(text: &str) -> bool {
    text.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '+' | '-'))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shortcodes_come_first() {
        assert_eq!(find("tada", MENU_LIMIT).first().map(|e| e.as_str()), Some("🎉"));
        assert_eq!(find("+1", MENU_LIMIT).first().map(|e| e.as_str()), Some("👍"));
        // Started words find them too, by shortcode or name.
        assert!(find("thumbs", MENU_LIMIT).iter().any(|e| e.as_str() == "👍"));
        assert!(find("flamin", MENU_LIMIT).iter().any(|e| e.as_str() == "🦩"));
        assert!(find("TA", MENU_LIMIT).len() <= MENU_LIMIT);
        assert!(find("zzzzqq", MENU_LIMIT).is_empty());
    }

    #[test]
    fn nothing_typed_lists_smileys() {
        let first = find("", MENU_LIMIT);
        assert_eq!(first.len(), MENU_LIMIT);
        assert_eq!(first[0].as_str(), "😀");
    }

    #[test]
    fn whole_shortcodes_and_queries() {
        assert_eq!(by_shortcode("tada").map(Emoji::as_str), Some("🎉"));
        assert_eq!(by_shortcode("Heart").map(Emoji::as_str), Some("❤️"));
        assert!(by_shortcode("no_such_thing").is_none());
        assert!(is_query("thumbs_up") && is_query("+1") && is_query(""));
        assert!(!is_query("ta da") && !is_query("a:b"));
    }
}
