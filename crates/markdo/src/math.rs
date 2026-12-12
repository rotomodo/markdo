//! Equations (`$…$` inline, `$$…$$` on their own lines).
//!
//! Each renders as a `span.md-math` (`span.md-math.md-math-block` for one
//! on its own) carrying its LaTeX in `data-tex`, for a script such as KaTeX
//! to typeset again in the browser. With the `mathml` feature the span
//! holds MathML, which browsers lay out themselves, so equations read
//! before any script runs and on pages that run none; without it, the
//! LaTeX as text.
//!
//! The MathML comes from `pulldown-latex`, which isn't built for text from
//! strangers: some input comes out as raw markup (`\operatorname{<img …>}`
//! does). So what it writes is rebuilt from a short list of MathML
//! elements and attributes, with everything else turned into text. An
//! equation that doesn't parse shows as its LaTeX in `code.md-math-error`.

use crate::escape::escape_html;

/// Whether an equation sits in a line of text or on its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MathMode {
    /// In a line of text (`$…$`).
    Inline,
    /// On its own, centred (`$$…$$`).
    Display,
}

impl MathMode {
    fn span_class(self) -> &'static str {
        match self {
            MathMode::Inline => "md-math",
            MathMode::Display => "md-math md-math-block",
        }
    }
}

/// `tex` as a page shows it: a `span.md-math` carrying the LaTeX, around
/// its MathML (`to_mathml`) with the `mathml` feature, or around the LaTeX
/// without it.
#[must_use]
pub fn to_html(tex: &str, mode: MathMode) -> String {
    #[cfg(feature = "mathml")]
    let inner = to_mathml(tex, mode);
    #[cfg(not(feature = "mathml"))]
    let inner = escape_html(tex);
    let tex = escape_html(tex);
    format!(r#"<span class="{}" data-tex="{tex}">{inner}</span>"#, mode.span_class())
}

#[cfg(feature = "mathml")]
pub use mathml::{prepare, to_mathml};

#[cfg(feature = "mathml")]
mod mathml {
    use std::borrow::Cow;

    use pulldown_latex::{Parser, RenderConfig, Storage, config::DisplayMode, mathml::push_mathml};

    use super::MathMode;
    use crate::escape::escape_html;

    /// `tex` as MathML, made safe; LaTeX that doesn't parse as its text in
    /// `code.md-math-error`.
    #[must_use]
    pub fn to_mathml(tex: &str, mode: MathMode) -> String {
        let storage = Storage::new();
        let prepared = prepare(tex);
        let parser = Parser::new(&prepared, &storage);
        let display_mode = match mode {
            MathMode::Inline => DisplayMode::Inline,
            MathMode::Display => DisplayMode::Block,
        };
        let config = RenderConfig { display_mode, ..Default::default() };
        let mut raw = String::new();
        if push_mathml(&mut raw, parser, config).is_ok() && !raw.contains("<merror") {
            // `\ ` comes out escaped twice.
            return clean(&raw.replace("&amp;nbsp;", "&#160;"));
        }
        let class = match mode {
            MathMode::Inline => "md-math-error",
            MathMode::Display => "md-math-error md-math-error-block",
        };
        format!(r#"<code class="{class}" title="This equation doesn't read as LaTeX">{}</code>"#, escape_html(tex))
    }

    /// A thin space (U+2009), what `\,` is between the words of an
    /// operator.
    const THIN: char = '\u{2009}';

    /// `tex` with what `pulldown-latex` doesn't know rewritten into what it
    /// does; borrowed when there's nothing to rewrite:
    ///
    /// - `\argmin`, `\argmax`: operators with their limits underneath, as
    ///   `\min` has.
    /// - `\operatorname*{…}`, `\operatornamewithlimits{…}`: the same, for
    ///   any name. Spaces in a name (`\,`, `\;`, `\ `, `~`) become real.
    /// - `\mu`: Greek mu (`μ`), not the micro sign (`µ`).
    #[must_use]
    pub fn prepare(tex: &str) -> Cow<'_, str> {
        // Every rewrite starts at a command one of these begins.
        if !["\\arg", "\\operatorname", "\\mu"].iter().any(|command| tex.contains(command)) {
            return Cow::Borrowed(tex);
        }
        let mut out = String::with_capacity(tex.len() + 16);
        let mut rest = tex;
        while let Some(at) = rest.find('\\') {
            out.push_str(&rest[..at]);
            rest = &rest[at + 1..];
            let name_len = rest.find(|c: char| !c.is_ascii_alphabetic()).unwrap_or(rest.len());
            if name_len == 0 {
                // `\\`, `\{`, `\,` and the like: kept whole, so an escaped
                // backslash can't start a command.
                let len = rest.chars().next().map_or(0, char::len_utf8);
                out.push('\\');
                out.push_str(&rest[..len]);
                rest = &rest[len..];
                continue;
            }
            let (name, after) = rest.split_at(name_len);
            rest = rewrite(&mut out, name, after);
        }
        out.push_str(rest);
        Cow::Owned(out)
    }

    /// Writes command `\name` onto `out`, rewritten if it's one `prepare`
    /// rewrites, and returns what follows what it took.
    fn rewrite<'t>(out: &mut String, name: &str, after: &'t str) -> &'t str {
        match name {
            "argmin" | "argmax" => {
                out.push_str(r"\mathop{arg");
                out.push(THIN);
                out.push_str(&name[3..]);
                out.push('}');
                after
            }
            "mu" => {
                out.push('μ');
                after
            }
            "operatorname" | "operatornamewithlimits" => {
                let (limits, argument) = match after.trim_start().strip_prefix('*') {
                    Some(starred) if name == "operatorname" => (true, starred),
                    _ => (name == "operatornamewithlimits", after),
                };
                if let Some((word, len)) = operator_name(argument) {
                    out.push_str(if limits { r"\mathop{" } else { r"\operatorname{" });
                    out.push_str(&word);
                    out.push('}');
                    &argument[len..]
                } else {
                    // Something it can't make plain: left for the parser,
                    // which says what's wrong.
                    out.push('\\');
                    out.push_str(name);
                    after
                }
            }
            _ => {
                out.push('\\');
                out.push_str(name);
                after
            }
        }
    }

    /// The `{…}` at the start of `s` (after any spaces) as a plain operator
    /// name, with LaTeX's spaces made real, and how much of `s` it took;
    /// `None` if it isn't plain letters, digits, spaces and the like.
    fn operator_name(s: &str) -> Option<(String, usize)> {
        let start = s.len() - s.trim_start().len();
        let body = s[start..].strip_prefix('{')?;
        let end = body.find('}')?;
        let mut word = String::with_capacity(end);
        let mut chars = body[..end].chars();
        while let Some(c) = chars.next() {
            match c {
                '\\' => match chars.next()? {
                    ',' | ':' | ';' | ' ' => word.push(THIN),
                    '!' => {}
                    _ => return None,
                },
                '~' => word.push(' '),
                '{' => return None,
                c => word.push(c),
            }
        }
        let word = word.trim();
        (!word.is_empty()).then(|| (word.to_owned(), start + 1 + end + 1))
    }

    /// The MathML elements kept; any other tag becomes text.
    const ELEMENTS: &[&str] = &[
        "math",
        "mi",
        "mn",
        "mo",
        "ms",
        "mtext",
        "mspace",
        "mrow",
        "mfrac",
        "msqrt",
        "mroot",
        "mstyle",
        "mpadded",
        "mphantom",
        "msub",
        "msup",
        "msubsup",
        "munder",
        "mover",
        "munderover",
        "mmultiscripts",
        "mprescripts",
        "none",
        "mtable",
        "mtr",
        "mtd",
        "mlabeledtr",
        "menclose",
        "semantics",
        "annotation",
    ];

    /// The attributes kept, besides `class` and `style` (see `keep`).
    const ATTRIBUTES: &[&str] = &[
        "display",
        "mathvariant",
        "stretchy",
        "symmetric",
        "movablelimits",
        "largeop",
        "fence",
        "separator",
        "form",
        "accent",
        "accentunder",
        "lspace",
        "rspace",
        "minsize",
        "maxsize",
        "width",
        "height",
        "depth",
        "voffset",
        "linethickness",
        "displaystyle",
        "scriptlevel",
        "columnalign",
        "rowalign",
        "columnspacing",
        "rowspacing",
        "columnlines",
        "rowlines",
        "frame",
        "framespacing",
        "notation",
        "columnspan",
        "rowspan",
        "mathsize",
    ];

    /// `raw` rebuilt from what's allowed: kept tags are written out afresh,
    /// and every other `<`, `>` and `&` is text.
    pub(super) fn clean(raw: &str) -> String {
        let mut out = String::with_capacity(raw.len());
        let mut rest = raw;
        while let Some(at) = rest.find(['<', '>', '&']) {
            out.push_str(&rest[..at]);
            rest = &rest[at..];
            let taken = match rest.as_bytes()[0] {
                b'<' => tag(rest).map(|(tag, len)| {
                    out.push_str(&tag);
                    len
                }),
                b'&' => entity(rest).inspect(|&len| out.push_str(&rest[..len])),
                _ => None,
            };
            if let Some(len) = taken {
                rest = &rest[len..];
            } else {
                out.push_str(match rest.as_bytes()[0] {
                    b'<' => "&lt;",
                    b'>' => "&gt;",
                    _ => "&amp;",
                });
                rest = &rest[1..];
            }
        }
        out.push_str(rest);
        out
    }

    /// A tag at the start of `s`, if it's one that's kept: written out again
    /// with only the attributes kept, and how much of `s` it took.
    fn tag(s: &str) -> Option<(String, usize)> {
        let closing = s[1..].starts_with('/');
        let name_at = if closing { 2 } else { 1 };
        let name_len = s[name_at..].find(|c: char| !c.is_ascii_lowercase()).unwrap_or(s.len() - name_at);
        let name = &s[name_at..name_at + name_len];
        if !ELEMENTS.contains(&name) {
            return None;
        }
        let mut at = name_at + name_len;
        if closing {
            let end = at + s[at..].find(|c: char| c != ' ')?;
            return s[end..].starts_with('>').then(|| (format!("</{name}>"), end + 1));
        }
        let mut out = format!("<{name}");
        loop {
            at += s[at..].find(|c: char| c != ' ')?;
            let here = &s[at..];
            if here.starts_with("/>") {
                out.push_str(" />");
                return Some((out, at + 2));
            }
            if here.starts_with('>') {
                out.push('>');
                return Some((out, at + 1));
            }
            let attr_len = here.find(|c: char| !(c.is_ascii_lowercase() || c == '-'))?;
            let attr = &here[..attr_len];
            if attr.is_empty() || !here[attr_len..].starts_with("=\"") {
                return None;
            }
            let value_at = attr_len + 2;
            let value_len = here[value_at..].find('"')?;
            let value = &here[value_at..value_at + value_len];
            if value.contains(['<', '>']) {
                return None;
            }
            if keep(attr, value) {
                out.push(' ');
                out.push_str(attr);
                out.push_str("=\"");
                out.push_str(value);
                out.push('"');
            }
            at += value_at + value_len + 1;
        }
    }

    /// Whether to keep an attribute: the ones listed, with plain values;
    /// `class` only for pulldown-latex's own layout classes; `style` only
    /// for colours.
    pub(super) fn keep(attr: &str, value: &str) -> bool {
        let plain = |value: &str| value.chars().all(|c| c.is_ascii_alphanumeric() || " .-%#".contains(c));
        match attr {
            "class" => value.split(' ').all(|class| {
                (class.starts_with("menv-")
                    || class.starts_with("cell-")
                    || class.starts_with("mop-")
                    || class == "small")
                    && plain(class)
            }),
            "style" => value.split(';').map(str::trim).filter(|decl| !decl.is_empty()).all(colour),
            _ => ATTRIBUTES.contains(&attr) && plain(value),
        }
    }

    /// `color: rgb(0 0 255)`, `background-color: #ff0000` and the like.
    fn colour(decl: &str) -> bool {
        let Some((property, value)) = decl.split_once(':') else {
            return false;
        };
        let value = value.trim();
        let rgb = value
            .strip_prefix("rgb(")
            .and_then(|inner| inner.strip_suffix(')'))
            .is_some_and(|inner| inner.chars().all(|c| c.is_ascii_digit() || " .,%".contains(c)));
        let hex = value
            .strip_prefix('#')
            .is_some_and(|hex| (3..=8).contains(&hex.len()) && hex.chars().all(|c| c.is_ascii_hexdigit()));
        ["color", "background-color", "border-color"].contains(&property.trim()) && (rgb || hex)
    }

    /// A character reference at the start of `s` (`&amp;`, `&#160;`,
    /// `&#x3c;`), and its length.
    fn entity(s: &str) -> Option<usize> {
        let end = s.find(';')?;
        let body = &s[1..end];
        let ok = if let Some(hex) = body.strip_prefix("#x").or(body.strip_prefix("#X")) {
            (1..=6).contains(&hex.len()) && hex.chars().all(|c| c.is_ascii_hexdigit())
        } else if let Some(dec) = body.strip_prefix('#') {
            (1..=7).contains(&dec.len()) && dec.chars().all(|c| c.is_ascii_digit())
        } else {
            (1..=31).contains(&body.len()) && body.chars().all(|c| c.is_ascii_alphanumeric())
        };
        ok.then_some(end + 1)
    }
}

#[cfg(all(test, feature = "mathml"))]
mod tests {
    use super::{
        mathml::{clean, keep},
        *,
    };

    #[test]
    fn equations_come_out_as_mathml() {
        let out = to_mathml(r"\frac{a}{b} + \sqrt{x^2}", MathMode::Inline);
        assert!(out.starts_with(r#"<math display="inline"><mfrac>"#), "{out}");
        assert!(out.contains("<msqrt>"));
        assert!(to_mathml("x", MathMode::Display).starts_with(r#"<math display="block">"#));
        // Matrices keep their layout class; spaces their width.
        let matrix = to_mathml(r"\begin{pmatrix} 1 & 2 \\ 3 & 4 \end{pmatrix} \, x", MathMode::Inline);
        assert!(matrix.contains(r#"<mtable class="menv-arraylike">"#), "{matrix}");
        assert!(matrix.contains(r#"<mspace width="0.16666667em" />"#), "{matrix}");
    }

    #[test]
    fn arg_min_has_its_limits_underneath() {
        let out = to_mathml(r"\argmin_x f(x)", MathMode::Display);
        assert!(out.contains("<munder><mi>arg\u{2009}min</mi><mi>x</mi></munder>"), "{out}");
        let out = to_mathml(r"\operatorname*{arg\,max}_y \mu", MathMode::Display);
        assert!(
            out.contains("<munder><mi>arg\u{2009}max</mi><mi>y</mi></munder>") && out.contains("<mi>μ</mi>"),
            "{out}"
        );
        assert!(matches!(prepare(r"\frac{a}{b}"), std::borrow::Cow::Borrowed(_)));
        assert_eq!(prepare(r"\\mu \mu"), r"\\mu μ");
    }

    #[test]
    fn pages_keep_the_latex_for_katex() {
        let out = to_html(r#"a < b \text{"q"}"#, MathMode::Inline);
        assert!(
            out.starts_with(
                r#"<span class="md-math" data-tex="a &lt; b \text{&quot;q&quot;}"><math display="inline">"#
            ),
            "{out}"
        );
        assert!(out.ends_with("</math></span>"), "{out}");
        assert!(
            to_html("x", MathMode::Display)
                .starts_with(r#"<span class="md-math md-math-block" data-tex="x"><math display="block">"#)
        );
        // One that doesn't parse here still goes, for KaTeX to try.
        assert!(
            to_html(r"\frac{a}{", MathMode::Inline).contains(r#"data-tex="\frac{a}{"><code class="md-math-error""#)
        );
    }

    #[test]
    fn comparisons_and_text_stay_text() {
        let out = to_mathml(r"x < y > z", MathMode::Inline);
        assert!(out.contains("<mo>&lt;</mo>") && out.contains("<mo>&gt;</mo>"), "{out}");
        let out = to_mathml(r"\text{a & b}\ c", MathMode::Inline);
        assert!(out.contains("&amp;") && out.contains("&#160;") && !out.contains("&amp;nbsp;"), "{out}");
    }

    #[test]
    fn markup_smuggled_in_is_text() {
        for tex in [
            r"\operatorname{<img src=x onerror=alert(1)>}",
            r"\text{<script>alert(1)</script>}",
            r"\operatorname{</mi><img src=x onerror=alert(1)><mi>}",
            r#"\operatorname{<mi onclick="alert(1)">}"#,
        ] {
            let out = to_mathml(tex, MathMode::Inline);
            assert!(!out.contains("<img") && !out.contains("<script") && !out.contains("onclick="), "{tex} → {out}");
        }
    }

    #[test]
    fn only_colours_get_a_style() {
        assert!(to_mathml(r"\textcolor{blue}{x}", MathMode::Inline).contains(r#"style="color: rgb(0 0 255)""#));
        assert!(!keep("style", "position: fixed; inset: 0"));
        assert!(!keep("style", "color: url(x)"));
        assert!(!keep("class", "button"));
        assert!(!keep("href", "javascript:alert(1)"));
        assert_eq!(clean(r#"<mi onmouseover="x" mathvariant="normal">a</mi>"#), r#"<mi mathvariant="normal">a</mi>"#);
    }

    #[test]
    fn bad_latex_shows_as_marked_code() {
        let out = to_mathml(r"\frac{a}{", MathMode::Inline);
        assert_eq!(out, r#"<code class="md-math-error" title="This equation doesn't read as LaTeX">\frac{a}{</code>"#);
        assert!(
            to_mathml(r"\href{javascript:alert(1)}{x}", MathMode::Display)
                .starts_with(r#"<code class="md-math-error md-math-error-block""#)
        );
    }
}
