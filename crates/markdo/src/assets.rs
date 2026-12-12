//! markdo's assets, for a server to serve (the `assets` feature): the
//! editor's script and the chunks it loads as it needs them (KaTeX, the
//! diagram drawer, each code language), KaTeX's fonts, and `markdo.css`.
//! Serve them all under one address and give that to
//! `editor::Bundle::load`.
//!
//! ```
//! let script = markdo::assets::get("editor.js").unwrap();
//! assert_eq!(script.content_type, "text/javascript");
//! assert!(markdo::assets::PRELOAD.contains(&"editor.js"));
//! ```
//!
//! Chunks are named by their content, so they can be cached for good
//! ([`Asset::immutable`]); the rest keep their names from one release to
//! the next, so have browsers check them again.

/// One file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Asset {
    /// Where it's served, under the assets' address: `editor.js`,
    /// `chunks/math-….js`.
    pub path: &'static str,
    /// Its bytes.
    pub bytes: &'static [u8],
    /// Its `Content-Type`.
    pub content_type: &'static str,
    /// Whether it never changes under this path, so it can be cached for
    /// good.
    pub immutable: bool,
}

include!("../assets/manifest.rs");

/// Every file.
#[must_use]
pub fn all() -> &'static [Asset] {
    FILES
}

/// The file at `path` (under the assets' address, no leading `/`).
#[must_use]
pub fn get(path: &str) -> Option<&'static Asset> {
    FILES.binary_search_by(|asset| asset.path.cmp(path)).ok().map(|at| &FILES[at])
}

/// What the editor needs before it draws, for a page that shows it to have
/// the browser fetch from the start (`<link rel="modulepreload">` for the
/// scripts, `preload` for the stylesheet).
pub const PRELOAD: &[&str] = PRELOAD_FILES;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_file_is_found_and_preloads_are_files() {
        assert!(FILES.windows(2).all(|pair| pair[0].path < pair[1].path), "sorted, for `get`");
        for asset in all() {
            assert_eq!(get(asset.path), Some(asset));
            assert!(!asset.bytes.is_empty(), "{}", asset.path);
        }
        for path in PRELOAD {
            assert!(get(path).is_some(), "{path}");
        }
        assert!(get("markdo.css").is_some_and(|css| !css.immutable));
        assert!(get("nope.js").is_none());
    }
}
