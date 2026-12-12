//! A picture's alt text: the size in pixels it may end with, Obsidian's way
//! (`![photo.jpg|800x600](…)`), so the page keeps its place before the
//! picture loads; and, optionally (`Renderer::clean_picture_alt`), alt text
//! cut down to the file's own name, never the folders, bucket or storage
//! key an assistant or an import may have written there.

/// File types a picture's name ends in, to spot a name in a description.
const PICTURE_TYPES: &[&str] =
    &["png", "jpg", "jpeg", "gif", "webp", "svg", "avif", "heic", "heif", "bmp", "tif", "tiff", "ico"];

/// `clean_alt` cuts alt text to this many characters.
pub const MAX_ALT: usize = 120;

/// A picture's size in pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Size {
    /// Width in pixels, at least 1.
    pub width: u32,
    /// Height in pixels, at least 1.
    pub height: u32,
}

/// The size `alt` ends with (`photo.jpg|800x600`), and the alt text before
/// it. Without one, all of `alt` and `None`.
#[must_use]
pub fn split_size(alt: &str) -> (&str, Option<Size>) {
    let parsed = alt.rsplit_once('|').and_then(|(before, size)| {
        let (width, height) = size.trim().split_once('x')?;
        let digits = |s: &str| !s.is_empty() && s.len() <= 5 && s.bytes().all(|b| b.is_ascii_digit());
        if !digits(width) || !digits(height) {
            return None;
        }
        let size = Size { width: width.parse().ok()?, height: height.parse().ok()? };
        (size.width > 0 && size.height > 0).then_some((before.trim_end(), size))
    });
    match parsed {
        Some((before, size)) => (before, Some(size)),
        None => (alt, None),
    }
}

/// Alt text from a file name or whatever describes a picture: the
/// picture's own name (`photo.jpg`) and, if the text gave one, its size
/// (`photo.jpg · 4.2 MB`). A description without a file name is kept, but
/// any path in it is shortened to its last part. Never brackets, always
/// one line, at most `MAX_ALT` characters, and a size in pixels at the end
/// (`split_size`) isn't part of it.
///
/// ```
/// use markdo::picture::clean_alt;
///
/// let alt = clean_alt("Bucket: files, Key: users/123/photo.jpg, Size: 4.2 MB");
/// assert_eq!(alt, "photo.jpg · 4.2 MB");
/// assert_eq!(clean_alt("A chart of sales"), "A chart of sales");
/// ```
#[must_use]
pub fn clean_alt(text: &str) -> String {
    let text = split_size(text).0;
    let flat: String = text.chars().map(|c| if matches!(c, '[' | ']') || c.is_control() { ' ' } else { c }).collect();
    let words: Vec<&str> = flat.split_whitespace().collect();
    let alt = if let Some(name) = words.iter().find_map(|word| file_name(word)) {
        match size_in(&words) {
            Some(size) => format!("{name} · {size}"),
            None => name.to_owned(),
        }
    } else {
        let shortened: Vec<&str> = words
            .iter()
            .map(|word| if word.contains(['/', '\\']) && !word.contains("://") { base_name(trim(word)) } else { word })
            .filter(|word| !word.is_empty())
            .collect();
        shortened.join(" ")
    };
    cut(&alt, MAX_ALT)
}

/// `word` less the punctuation a description puts around a name.
fn trim(word: &str) -> &str {
    word.trim_matches(|c: char| matches!(c, ',' | ';' | ':' | '"' | '\'' | '(' | ')' | '`'))
}

/// The picture file `word` names, if it names one.
fn file_name(word: &str) -> Option<&str> {
    let name = base_name(trim(word)).trim_end_matches('.');
    let (stem, ext) = name.rsplit_once('.')?;
    (!stem.is_empty() && PICTURE_TYPES.contains(&ext.to_ascii_lowercase().as_str())).then_some(name)
}

/// The last part of a path: the file's own name.
fn base_name(path: &str) -> &str {
    path.rsplit(['/', '\\']).next().unwrap_or_default()
}

/// A size written in `words` ("4.2 MB", "34KB", "812 bytes"), as written.
fn size_in(words: &[&str]) -> Option<String> {
    const UNITS: &[&str] = &["b", "bytes", "kb", "kib", "mb", "mib", "gb", "gib"];
    let is_number = |s: &str| {
        !s.is_empty() && s.chars().all(|c| c.is_ascii_digit() || c == '.') && s.chars().any(|c| c.is_ascii_digit())
    };
    let unit = |s: &str| {
        let s = s.trim_end_matches([',', ';', ')', '.']);
        UNITS.contains(&s.to_ascii_lowercase().as_str()).then(|| s.to_owned())
    };
    for (i, word) in words.iter().enumerate() {
        let word = word.trim_start_matches('(');
        // "4.2 MB"
        let number = word.trim_end_matches(',');
        if is_number(number) {
            if let Some(unit) = words.get(i + 1).and_then(|next| unit(next)) {
                return Some(format!("{number} {unit}"));
            }
            continue;
        }
        // "4.2MB"
        let split = word.find(|c: char| c.is_ascii_alphabetic())?;
        if split > 0
            && is_number(&word[..split])
            && let Some(unit) = unit(&word[split..])
        {
            return Some(format!("{} {unit}", &word[..split]));
        }
    }
    None
}

/// At most `max` characters, ending in "…" when cut.
fn cut(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_owned();
    }
    let kept: String = text.chars().take(max.saturating_sub(1)).collect();
    format!("{}…", kept.trim_end())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pictures_are_named_without_where_they_are_kept() {
        assert_eq!(
            clean_alt("Bucket: dropbox-files, Key: users/123/files/photo.jpg, Size: 4.2 MB"),
            "photo.jpg · 4.2 MB"
        );
        assert_eq!(clean_alt("users/123/files/photo.JPG"), "photo.JPG");
        assert_eq!(clean_alt("C:\\Users\\me\\Big plan [v2].png"), "Big plan v2 .png");
        assert_eq!(clean_alt("diagram.png (34KB)"), "diagram.png · 34 KB");
        assert_eq!(clean_alt("photo.jpg"), "photo.jpg");
    }

    #[test]
    fn descriptions_without_a_file_stay_but_lose_their_paths() {
        assert_eq!(clean_alt(" A [chart]\nof sales "), "A chart of sales");
        assert_eq!(clean_alt("from uploads/2024/scan"), "from scan");
        assert_eq!(clean_alt("see https://example.com/x"), "see https://example.com/x");
        assert_eq!(clean_alt(""), "");
        assert_eq!(clean_alt(&"x".repeat(300)).chars().count(), MAX_ALT);
    }

    #[test]
    fn a_size_ends_the_alt_text() {
        assert_eq!(split_size("photo.jpg|800x600"), ("photo.jpg", Some(Size { width: 800, height: 600 })));
        assert_eq!(split_size("a | b"), ("a | b", None));
        assert_eq!(split_size("x|0x5"), ("x|0x5", None));
        assert_eq!(split_size("x|800x"), ("x|800x", None));
        assert_eq!(clean_alt("photo.jpg|800x600"), "photo.jpg");
    }
}
