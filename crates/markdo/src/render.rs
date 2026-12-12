//! Markdown to HTML: `Renderer`.

use std::{borrow::Cow, fmt, ops::Range};

use pulldown_cmark::{CowStr, Event, LinkType, Options, Parser, Tag, TagEnd, html};

use crate::{
    Resolved, Resolver,
    embed::{EMBED_END, EMBED_MARK},
    escape::escape_html,
    headings,
    math::{self, MathMode},
    picture,
    table::{self, Check},
    url::{bare_urls, safe_image, safe_link},
    wiki::{WikiLink, wiki_links},
};

/// The Markdown read: CommonMark plus tables, strikethrough, task lists and
/// equations (`$…$`, `$$…$$`).
pub(crate) const OPTIONS: Options = Options::ENABLE_TABLES
    .union(Options::ENABLE_STRIKETHROUGH)
    .union(Options::ENABLE_TASKLISTS)
    .union(Options::ENABLE_MATH);

/// How many embeds a document shows in place unless told otherwise
/// (`Renderer::max_embeds`).
pub const DEFAULT_MAX_EMBEDS: usize = 30;

/// Renders Markdown as HTML that's safe to put in a page, whoever wrote the
/// Markdown: raw HTML shows as text, and only links and pictures with safe
/// addresses keep them.
///
/// Reads CommonMark with GitHub's tables, strikethrough and task lists, and
/// equations. On top of that:
///
/// - A table cell that's just `[ ]` or `[x]` is a checkbox.
/// - A table whose `---` row gives column widths (see `table`) gets a
///   `<colgroup>` setting them.
/// - `<br>` is the one piece of raw HTML let through: a line break in a
///   table's cell.
/// - A picture whose alt text ends with its size (`![a|800x600](…)`) gets
///   its `width` and `height`.
///
/// Everything else is off until asked for, and links of the application's
/// own come from a `Resolver`.
///
/// ```
/// use markdo::Renderer;
///
/// let html = Renderer::new().autolink(true).to_html("**Hi** <script>, see https://example.com");
/// assert_eq!(
///     html,
///     "<p><strong>Hi</strong> &lt;script&gt;, see <a href=\"https://example.com\">https://example.com</a></p>\n"
/// );
/// ```
#[derive(Clone, Copy)]
pub struct Renderer<'r> {
    resolver: Option<&'r dyn Resolver>,
    extras: Extras,
    max_embeds: usize,
}

/// What a `Renderer` does beyond the defaults, each turned on by its
/// builder method of the same name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Extra {
    HeadingIds,
    WikiLinks,
    HardBreaks,
    Autolink,
    CleanPictureAlt,
}

/// A set of `Extra`s.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Extras(u8);

impl Extras {
    fn bit(extra: Extra) -> u8 {
        1 << extra as u8
    }

    fn has(self, extra: Extra) -> bool {
        self.0 & Self::bit(extra) != 0
    }

    fn set(&mut self, extra: Extra, on: bool) {
        if on {
            self.0 |= Self::bit(extra);
        } else {
            self.0 &= !Self::bit(extra);
        }
    }
}

impl Default for Renderer<'_> {
    fn default() -> Self {
        Renderer { resolver: None, extras: Extras::default(), max_embeds: DEFAULT_MAX_EMBEDS }
    }
}

impl fmt::Debug for Renderer<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Renderer")
            .field("has_resolver", &self.resolver.is_some())
            .field("heading_ids", &self.has(Extra::HeadingIds))
            .field("wiki_links", &self.has(Extra::WikiLinks))
            .field("hard_breaks", &self.has(Extra::HardBreaks))
            .field("autolink", &self.has(Extra::Autolink))
            .field("clean_picture_alt", &self.has(Extra::CleanPictureAlt))
            .field("max_embeds", &self.max_embeds)
            .finish()
    }
}

/// `source` as HTML, with the defaults (`Renderer::new`).
#[must_use]
pub fn to_html(source: &str) -> String {
    Renderer::new().to_html(source)
}

impl<'r> Renderer<'r> {
    /// Plain CommonMark and the extras above, nothing claimed.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Asks `resolver` about the application's own links, `[[wiki links]]`,
    /// embeds and pictures.
    #[must_use]
    pub fn resolver(mut self, resolver: &'r dyn Resolver) -> Self {
        self.resolver = Some(resolver);
        self
    }

    /// Gives headings the ids `headings` lists, for a table of contents.
    #[must_use]
    pub fn heading_ids(mut self, on: bool) -> Self {
        self.extras.set(Extra::HeadingIds, on);
        self
    }

    /// Reads `[[Page]]` and `[[Page|its words]]` as links, outside code and
    /// other links, to where `Resolver::wiki_link` says.
    #[must_use]
    pub fn wiki_links(mut self, on: bool) -> Self {
        self.extras.set(Extra::WikiLinks, on);
        self
    }

    /// Keeps every line break, as chat messages and text in shapes do,
    /// rather than joining a paragraph's lines.
    #[must_use]
    pub fn hard_breaks(mut self, on: bool) -> Self {
        self.extras.set(Extra::HardBreaks, on);
        self
    }

    /// Makes bare `https://` and `http://` addresses in text links.
    #[must_use]
    pub fn autolink(mut self, on: bool) -> Self {
        self.extras.set(Extra::Autolink, on);
        self
    }

    /// Cuts pictures' alt text and titles down to the file's own name
    /// (`picture::clean_alt`), for documents assistants or imports write.
    #[must_use]
    pub fn clean_picture_alt(mut self, on: bool) -> Self {
        self.extras.set(Extra::CleanPictureAlt, on);
        self
    }

    /// Shows at most `max` embeds in place (`Resolver::embeddable`); later
    /// ones are links. 0 shows none.
    #[must_use]
    pub fn max_embeds(mut self, max: usize) -> Self {
        self.max_embeds = max;
        self
    }

    /// `source` as HTML.
    #[must_use]
    pub fn to_html(&self, source: &str) -> String {
        let mut out = String::with_capacity(source.len() + source.len() / 2);
        html::push_html(&mut out, self.events(source).into_iter());
        out
    }

    /// `source` as the events `to_html` writes, already made safe, for an
    /// application to change further before writing them with
    /// `pulldown_cmark::html::push_html`. Anything it adds is its own to
    /// keep safe.
    #[must_use]
    pub fn events<'s>(&self, source: &'s str) -> Vec<Event<'s>> {
        let events = self.parse(source);
        let events = if [Extra::WikiLinks, Extra::HeadingIds, Extra::Autolink].into_iter().any(|extra| self.has(extra))
        {
            self.text_runs(source, events)
        } else {
            events
        };
        let events = match self.resolver {
            Some(resolver) => self.resolved_links(resolver, events),
            None => events,
        };
        let mut events = cell_checks(events);
        if self.has(Extra::HardBreaks) {
            for event in &mut events {
                if *event == Event::SoftBreak {
                    *event = Event::HardBreak;
                }
            }
        }
        events
    }

    /// `src`, a piece of a document (an equation, a picture, a link), as
    /// `to_html` renders it but without the paragraph around it: what an
    /// editor shows in place of the piece's Markdown. An embed shows as a
    /// link here.
    #[must_use]
    pub fn piece_html(&self, src: &str) -> String {
        let src = match src.strip_prefix('!') {
            Some(link) if link_destination(link).is_some_and(|url| self.claims(url)) => link,
            _ => src,
        };
        let html = self.to_html(src);
        let html = html.trim_end();
        html.strip_prefix("<p>").and_then(|inner| inner.strip_suffix("</p>")).unwrap_or(html).to_owned()
    }

    /// Whether the resolver claims `url` (`Resolver::resolve`).
    pub(crate) fn claims(&self, url: &str) -> bool {
        self.resolver.is_some_and(|resolver| resolver.resolve(url).is_some())
    }

    pub(crate) fn resolver_ref(&self) -> Option<&'r dyn Resolver> {
        self.resolver
    }

    pub(crate) fn has_heading_ids(&self) -> bool {
        self.has(Extra::HeadingIds)
    }

    pub(crate) fn has_wiki_links(&self) -> bool {
        self.has(Extra::WikiLinks)
    }

    fn has(&self, extra: Extra) -> bool {
        self.extras.has(extra)
    }

    /// `source`'s events, made safe (`safe`), with equations rendered,
    /// each table's column widths just inside its start, and pictures'
    /// alt text read (`pictures`).
    fn parse<'s>(&self, source: &'s str) -> Vec<Event<'s>> {
        let events = Parser::new_ext(source, OPTIONS).into_offset_iter().flat_map(|(event, range)| {
            let columns = match &event {
                Event::Start(Tag::Table(_)) => {
                    source.get(range).and_then(table::widths_in).map(|widths| Colgroup(widths).to_string())
                }
                _ => None,
            };
            // After `safe`, which would make it text.
            std::iter::once(equation(self.safe(event))).chain(columns.map(|html| Event::Html(html.into())))
        });
        self.pictures(events)
    }

    /// One event, made safe to render: raw HTML as text, and unsafe link
    /// and picture addresses dropped. Claimed ones are kept for
    /// `resolved_links`, which never leaves them in.
    fn safe<'s>(&self, event: Event<'s>) -> Event<'s> {
        match event {
            Event::InlineHtml(raw) if is_line_break(&raw) => Event::InlineHtml(CowStr::Borrowed("<br>")),
            Event::Html(raw) | Event::InlineHtml(raw) => Event::Text(raw),
            Event::Start(Tag::Link { link_type, dest_url, title, id }) => {
                let dest_url = if self.claims(&dest_url) { dest_url } else { safe_link(dest_url) };
                Event::Start(Tag::Link { link_type, dest_url, title, id })
            }
            Event::Start(Tag::Image { link_type, dest_url, title, id }) => {
                let dest_url = if self.claims(&dest_url) { dest_url } else { safe_image(dest_url, self.resolver) };
                Event::Start(Tag::Image { link_type, dest_url, title, id })
            }
            other => other,
        }
    }

    /// Pictures (not claimed ones) with their alt text read whole: a size
    /// at its end becomes the picture's `width` and `height`, and with
    /// `clean_picture_alt` the rest is cut to the file's name.
    fn pictures<'s>(&self, events: impl Iterator<Item = Event<'s>>) -> Vec<Event<'s>> {
        let mut out = Vec::new();
        let mut open: Option<OpenPicture<'s>> = None;
        for event in events {
            let Some(picture) = open.as_mut() else {
                match event {
                    Event::Start(Tag::Image { link_type, dest_url, title, id }) if !self.claims(&dest_url) => {
                        open = Some(OpenPicture { link_type, dest_url, title, id, alt: String::new(), depth: 0 });
                    }
                    other => out.push(other),
                }
                continue;
            };
            match event {
                Event::Start(Tag::Image { .. }) => picture.depth += 1,
                Event::End(TagEnd::Image) if picture.depth > 0 => picture.depth -= 1,
                Event::End(TagEnd::Image) => {
                    if let Some(done) = open.take() {
                        self.push_picture(&mut out, done);
                    }
                }
                Event::Text(piece) | Event::Code(piece) => picture.alt.push_str(&piece),
                // Anything else in the brackets (emphasis, …) only counts
                // for its words.
                _ => {}
            }
        }
        out
    }

    fn push_picture<'s>(&self, out: &mut Vec<Event<'s>>, open: OpenPicture<'s>) {
        let OpenPicture { link_type, dest_url, title, id, alt, .. } = open;
        let (words, size) = picture::split_size(&alt);
        let (words, title) = if self.has(Extra::CleanPictureAlt) {
            let title = if title.is_empty() { title } else { picture::clean_alt(&title).into() };
            (Cow::Owned(picture::clean_alt(words)), title)
        } else {
            (Cow::Borrowed(words), title)
        };
        match size {
            Some(size) if !dest_url.is_empty() => {
                let title =
                    if title.is_empty() { String::new() } else { format!(r#" title="{}""#, escape_html(&title)) };
                out.push(Event::InlineHtml(
                    format!(
                        r#"<img src="{}" alt="{}"{title} width="{}" height="{}">"#,
                        escape_html(&dest_url),
                        escape_html(&words),
                        size.width,
                        size.height,
                    )
                    .into(),
                ));
            }
            _ => {
                out.push(Event::Start(Tag::Image { link_type, dest_url, title, id }));
                if !words.is_empty() {
                    out.push(Event::Text(words.into_owned().into()));
                }
                out.push(Event::End(TagEnd::Image));
            }
        }
    }

    /// Text outside code and links, joined back up where the parser split
    /// it (it does at brackets), so `[[links]]` and addresses arrive whole
    /// (`push_run`); and headings' ids.
    fn text_runs<'s>(&self, source: &str, events: Vec<Event<'s>>) -> Vec<Event<'s>> {
        let mut anchors = (if self.has(Extra::HeadingIds) { headings(source) } else { Vec::new() })
            .into_iter()
            .map(|heading| heading.anchor);
        let mut out = Vec::with_capacity(events.len());
        let mut text = String::new();
        let (mut in_code, mut in_link) = (0usize, 0usize);
        for event in events {
            if let Event::Text(piece) = &event
                && in_code == 0
                && in_link == 0
            {
                text.push_str(piece);
                continue;
            }
            self.push_run(&mut out, std::mem::take(&mut text));
            let event = match event {
                Event::Start(Tag::CodeBlock(kind)) => {
                    in_code += 1;
                    Event::Start(Tag::CodeBlock(kind))
                }
                Event::End(TagEnd::CodeBlock) => {
                    in_code = in_code.saturating_sub(1);
                    Event::End(TagEnd::CodeBlock)
                }
                Event::Start(tag @ (Tag::Link { .. } | Tag::Image { .. })) => {
                    in_link += 1;
                    Event::Start(tag)
                }
                Event::End(end @ (TagEnd::Link | TagEnd::Image)) => {
                    in_link = in_link.saturating_sub(1);
                    Event::End(end)
                }
                Event::Start(Tag::Heading { level, id: _, classes, attrs }) if self.has(Extra::HeadingIds) => {
                    Event::Start(Tag::Heading { level, id: anchors.next().map(CowStr::from), classes, attrs })
                }
                other => other,
            };
            out.push(event);
        }
        self.push_run(&mut out, text);
        out
    }

    /// A run of text onto `out`, with its `[[links]]` (`wiki_links`) and
    /// bare addresses (`autolink`) made links.
    fn push_run(&self, out: &mut Vec<Event<'_>>, text: String) {
        if text.is_empty() {
            return;
        }
        let mut found: Vec<Found<'_>> = Vec::new();
        if self.has(Extra::WikiLinks) {
            found.extend(wiki_links(&text).map(Found::Wiki));
        }
        if self.has(Extra::Autolink) {
            let urls: Vec<Range<usize>> =
                bare_urls(&text).filter(|url| !found.iter().any(|f| overlaps(&f.range(), url))).collect();
            found.extend(urls.into_iter().map(Found::Url));
            found.sort_by_key(|f| f.range().start);
        }
        if found.is_empty() {
            out.push(Event::Text(text.into()));
            return;
        }
        let mut from = 0;
        for f in &found {
            let range = f.range();
            if range.start > from {
                out.push(Event::Text(text[from..range.start].to_owned().into()));
            }
            match f {
                Found::Wiki(link) => self.push_wiki_link(out, link),
                Found::Url(url) => push_autolink(out, &text[url.clone()]),
            }
            from = range.end;
        }
        if from < text.len() {
            out.push(Event::Text(text[from..].to_owned().into()));
        }
    }

    fn push_wiki_link(&self, out: &mut Vec<Event<'_>>, link: &WikiLink<'_>) {
        match self.resolver.and_then(|resolver| resolver.wiki_link(link.target)) {
            Some(href) => {
                out.push(Event::Start(Tag::Link {
                    link_type: LinkType::Inline,
                    dest_url: safe_link(href.into()),
                    title: CowStr::Borrowed(""),
                    id: CowStr::Borrowed(""),
                }));
                out.push(Event::Text(link.label.to_owned().into()));
                out.push(Event::End(TagEnd::Link));
            }
            None => out.push(Event::InlineHtml(
                format!(r#"<span class="md-wiki-missing">{}</span>"#, escape_html(link.label)).into(),
            )),
        }
    }

    /// Claimed links and pictures made what `resolver` says (`opening`):
    /// a link with the target's title if it has no words, or its words (or
    /// a fallback) in a span. Their addresses never reach the HTML.
    fn resolved_links<'s>(&self, resolver: &dyn Resolver, events: Vec<Event<'s>>) -> Vec<Event<'s>> {
        let events = if self.max_embeds > 0 { self.embed_marks(resolver, events) } else { events };
        let mut out = Vec::with_capacity(events.len());
        // For each link or picture open, if it's claimed: how it closes,
        // where its words start in `out`, and what to show if it has none.
        let mut open: Vec<Option<(&'static str, usize, String)>> = Vec::new();
        for event in events {
            match event {
                Event::Start(Tag::Link { ref dest_url, .. } | Tag::Image { ref dest_url, .. }) => {
                    if let Some(shown) = resolver.resolve(dest_url) {
                        let (html, close, fallback) = opening(shown);
                        out.push(Event::InlineHtml(html.into()));
                        open.push(Some((close, out.len(), fallback)));
                    } else {
                        open.push(None);
                        out.push(event);
                    }
                }
                Event::End(TagEnd::Link | TagEnd::Image) => match open.pop().flatten() {
                    Some((close, words, fallback)) => {
                        if out.len() == words {
                            out.push(Event::Text(fallback.into()));
                        }
                        out.push(Event::InlineHtml(close.into()));
                    }
                    None => out.push(event),
                },
                other => out.push(other),
            }
        }
        out
    }

    /// Top-level paragraphs that are just an embeddable claimed picture, the
    /// first `max_embeds` of them, made embed markers. Only at the top
    /// level, so the HTML can be cut there and every piece still closes
    /// what it opens.
    fn embed_marks<'s>(&self, resolver: &dyn Resolver, events: Vec<Event<'s>>) -> Vec<Event<'s>> {
        // Each lone embed's paragraph: its first event, how many, its marker.
        let mut marks: Vec<(usize, usize, String)> = Vec::new();
        let (mut depth, mut i) = (0usize, 0usize);
        while i < events.len() {
            if depth == 0
                && marks.len() < self.max_embeds
                && let Some((url, len)) = lone_embed(resolver, &events[i..])
            {
                marks.push((i, len, format!("{EMBED_MARK}{}{EMBED_END}\n", escape_html(url))));
                i += len;
                continue;
            }
            match events[i] {
                Event::Start(_) => depth += 1,
                Event::End(_) => depth = depth.saturating_sub(1),
                _ => {}
            }
            i += 1;
        }
        if marks.is_empty() {
            return events;
        }
        let mut out = Vec::with_capacity(events.len());
        let mut marks = marks.into_iter().peekable();
        for (i, event) in events.into_iter().enumerate() {
            let Some((start, len, mark)) = marks.peek_mut() else {
                out.push(event);
                continue;
            };
            if i < *start {
                out.push(event);
                continue;
            }
            if i == *start {
                out.push(Event::Html(std::mem::take(mark).into()));
            }
            if i + 1 == *start + *len {
                marks.next();
            }
        }
        out
    }
}

/// A picture being read, until its end.
struct OpenPicture<'s> {
    link_type: LinkType,
    dest_url: CowStr<'s>,
    title: CowStr<'s>,
    id: CowStr<'s>,
    /// Its alt text so far.
    alt: String,
    /// Pictures open inside it, whose ends aren't its own.
    depth: usize,
}

/// Something in a run of text that becomes a link.
enum Found<'t> {
    Wiki(WikiLink<'t>),
    Url(Range<usize>),
}

impl Found<'_> {
    fn range(&self) -> Range<usize> {
        match self {
            Found::Wiki(link) => link.range.clone(),
            Found::Url(range) => range.clone(),
        }
    }
}

pub(crate) fn overlaps(a: &Range<usize>, b: &Range<usize>) -> bool {
    a.start < b.end && b.start < a.end
}

fn push_autolink(out: &mut Vec<Event<'_>>, url: &str) {
    out.push(Event::Start(Tag::Link {
        link_type: LinkType::Autolink,
        dest_url: url.to_owned().into(),
        title: CowStr::Borrowed(""),
        id: CowStr::Borrowed(""),
    }));
    out.push(Event::Text(url.to_owned().into()));
    out.push(Event::End(TagEnd::Link));
}

/// A claimed link's opening tag, its closing one, and what it shows when
/// it has no words.
fn opening(resolved: Resolved) -> (String, &'static str, String) {
    match resolved {
        Resolved::Link { href, title } => {
            let href = safe_link(href.into());
            (format!(r#"<a class="md-resolved" href="{}">"#, escape_html(&href)), "</a>", title)
        }
        Resolved::Unavailable { fallback, hint } => {
            let hint = hint.map(|hint| format!(r#" title="{}""#, escape_html(&hint))).unwrap_or_default();
            (format!(r#"<span class="md-unavailable"{hint}>"#), "</span>", fallback)
        }
        Resolved::Pending { fallback } => (r#"<span class="md-pending">"#.to_owned(), "</span>", fallback),
    }
}

/// If `events` starts with a paragraph holding only an embeddable claimed
/// picture: its address, and how many events the paragraph is.
fn lone_embed<'e>(resolver: &dyn Resolver, events: &'e [Event<'_>]) -> Option<(&'e str, usize)> {
    let [Event::Start(Tag::Paragraph), Event::Start(Tag::Image { dest_url, .. }), rest @ ..] = events else {
        return None;
    };
    if resolver.resolve(dest_url).is_none() || !resolver.embeddable(dest_url) {
        return None;
    }
    // Its words, then its end and the paragraph's.
    let end = rest.iter().position(|event| matches!(event, Event::End(TagEnd::Image)))?;
    if rest[..end].iter().any(|event| matches!(event, Event::Start(_))) {
        return None;
    }
    matches!(rest.get(end + 1), Some(Event::End(TagEnd::Paragraph))).then_some((dest_url.as_ref(), end + 4))
}

/// Table cells holding just `[ ]` or `[x]` as checkboxes, disabled. The
/// parser splits text at brackets, so a cell's text is joined up to look
/// at it.
fn cell_checks<'s>(events: Vec<Event<'s>>) -> Vec<Event<'s>> {
    let mut out = Vec::with_capacity(events.len());
    // The open cell's events, while they might still be a checkbox.
    let mut cell: Option<Vec<Event<'s>>> = None;
    for event in events {
        match event {
            Event::Start(Tag::TableCell) => {
                out.push(event);
                cell = Some(Vec::new());
            }
            Event::End(TagEnd::TableCell) => {
                if let Some(held) = cell.take() {
                    match cell_check(&held) {
                        Some(check) => out.push(Event::InlineHtml(checkbox(check).into())),
                        None => out.extend(held),
                    }
                }
                out.push(event);
            }
            event => match cell.as_mut() {
                Some(held) => held.push(event),
                None => out.push(event),
            },
        }
    }
    out
}

/// The checkbox a cell's events are, if they're only text that reads as one.
fn cell_check(events: &[Event<'_>]) -> Option<Check> {
    let mut text = String::new();
    for event in events {
        let Event::Text(piece) = event else { return None };
        text.push_str(piece);
    }
    Check::of(&text)
}

fn checkbox(check: Check) -> &'static str {
    match check {
        Check::Checked => r#"<input type="checkbox" class="md-check" checked disabled>"#,
        Check::Unchecked => r#"<input type="checkbox" class="md-check" disabled>"#,
    }
}

/// Equations as HTML (`math::to_html`), which is markup of our own making,
/// so after `safe`.
fn equation(event: Event<'_>) -> Event<'_> {
    match event {
        Event::InlineMath(tex) => Event::InlineHtml(math::to_html(&tex, MathMode::Inline).into()),
        Event::DisplayMath(tex) => Event::InlineHtml(math::to_html(&tex, MathMode::Display).into()),
        other => other,
    }
}

/// Column widths in ch, written as a table's `<colgroup>`.
struct Colgroup(Vec<usize>);

impl fmt::Display for Colgroup {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("<colgroup>")?;
        for width in &self.0 {
            write!(f, r#"<col style="width:{width}ch">"#)?;
        }
        f.write_str("</colgroup>")
    }
}

/// `<br>`, `<br/>` or `<br />`, in any case.
fn is_line_break(raw: &str) -> bool {
    let raw = raw.trim();
    ["<br>", "<br/>", "<br />"].iter().any(|tag| raw.eq_ignore_ascii_case(tag))
}

/// The address in `[words](address "title")`.
fn link_destination(link: &str) -> Option<&str> {
    let (_, rest) = link.rsplit_once("](")?;
    rest.trim_end().strip_suffix(')')?.split_whitespace().next()
}
