//! A document as the editor draws it, rendered ahead of time
//! (`Renderer::prerender`): the same elements and classes the editor's
//! CodeMirror view makes, read only and without a cursor, so the text shows
//! before the editor's script has loaded and the editor then takes its
//! place without anything moving.
//!
//! A line of the text is a `.cm-line`; headings, quotes and code blocks
//! mark their lines; emphasis, code, links and the like mark their text;
//! Markdown's own marks (`**`, `[`, `](…)`, `## `) are left out, as the
//! editor hides them where the cursor isn't; bullets, task boxes, rules,
//! pictures, equations and claimed links are the editor's widgets, the last
//! three rendered as `Renderer::piece_html` renders them; a table is the
//! editor's grid.
//!
//! What the editor only draws in the browser stays as it reads here: code
//! isn't highlighted, a Mermaid diagram is its code, and equations are
//! MathML (with the `mathml` feature) rather than typeset. A list item's
//! wrapped rows hang under its text by an estimate of what's before it,
//! which the editor measures.
//!
//! This must stay in step with the editor's script: a change to how one
//! draws the text is a change to the other.

use std::{borrow::Cow, fmt, ops::Range};

use pulldown_cmark::{CodeBlockKind, Event, LinkType, Parser, Tag, TagEnd};

use crate::{
    Renderer,
    escape::escape_html,
    headings,
    render::{OPTIONS, overlaps},
    table::{Align, Check, Table},
    url::bare_urls,
    wiki::wiki_links,
};

/// Whether the prerendered editor can be typed in once it takes over.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// It can: table grids are editable, their boxes can be ticked.
    Editable,
    /// Read only.
    ReadOnly,
}

/// The editor's own marks: the classes its script gives the same things.
const LIVE_LINK: &str = "cm-md-link cm-md-live";
const MISSING: &str = "cm-md-missing";
const DIM: &str = "cm-md-mark";
const DONE: &str = "cm-md-done";
const RENDERED: &str = "cm-md-render cm-md-follows";
const RENDERED_BLOCK: &str = "cm-md-render cm-md-render-block cm-md-follows";
const WRAPPER_OPEN: &str =
    r#"<div class="cm-editor md-prerender"><div class="cm-scroller"><div class="cm-content cm-lineWrapping">"#;
const WRAPPER_CLOSE: &str = "</div></div></div>";

impl Renderer<'_> {
    /// `source` as the editor draws it (see the module), never focused.
    /// Heading ids, `[[wiki links]]` and claimed links follow this
    /// renderer's settings.
    #[must_use]
    pub fn prerender(&self, source: &str, mode: Mode) -> String {
        let mut view = Prerender::new(*self, source, mode);
        view.read();
        view.hangs();
        view.to_string()
    }
}

/// What the editor would draw for `source`, by byte ranges, and its lines.
struct Prerender<'a> {
    renderer: Renderer<'a>,
    source: &'a str,
    mode: Mode,
    /// Where each line starts and ends, its line break left out.
    lines: Vec<Range<usize>>,
    /// Each line's own classes.
    line_classes: Vec<Vec<&'static str>>,
    /// Each line's style: a list item's hanging indent.
    line_styles: Vec<Option<String>>,
    /// Each line's id: a heading's anchor, so a table of contents goes to it
    /// before the editor is here.
    line_ids: Vec<Option<String>>,
    /// The headings' anchors, in order, with heading ids on.
    anchors: std::vec::IntoIter<String>,
    /// Lines whose text isn't a list's (code blocks, tables): no hang.
    unhung: Vec<bool>,
    /// Lines in a list item.
    listed: Vec<bool>,
    /// Text marked with classes.
    marks: Vec<(Range<usize>, &'static str)>,
    /// Text left out, or drawn as a widget's HTML in its place. Never
    /// overlapping, and never across lines (`replace`).
    replaced: Vec<(Range<usize>, Option<String>)>,
    /// Whole lines drawn as a block widget's HTML: the first line, the
    /// last, the HTML.
    blocks: Vec<(usize, usize, Block)>,
}

/// Where `Prerender::read` is in the Markdown.
#[derive(Default)]
struct Walk {
    /// Inside a link or picture, whose insides the editor doesn't look at:
    /// how deep.
    skip: usize,
    in_code: bool,
    quotes: usize,
    /// Each open list: bulleted or not.
    lists: Vec<bool>,
    /// An item's marker, till it's known whether a task box follows, and
    /// whether its list is bulleted.
    marker: Option<(Range<usize>, bool)>,
    /// Text in a row, unbroken, which `[[links]]` and addresses are looked
    /// for in whole (the parser splits it at brackets).
    run: Option<Range<usize>>,
}

impl<'a> Prerender<'a> {
    fn new(renderer: Renderer<'a>, source: &'a str, mode: Mode) -> Self {
        let mut lines = Vec::new();
        let mut start = 0;
        for (at, _) in source.match_indices('\n') {
            lines.push(start..trim_cr(source, start, at));
            start = at + 1;
        }
        lines.push(start..trim_cr(source, start, source.len()));
        let count = lines.len();
        let anchors: Vec<String> = if renderer.has_heading_ids() {
            headings(source).into_iter().map(|heading| heading.anchor).collect()
        } else {
            Vec::new()
        };
        Prerender {
            renderer,
            source,
            mode,
            lines,
            line_classes: vec![Vec::new(); count],
            line_styles: vec![None; count],
            line_ids: vec![None; count],
            anchors: anchors.into_iter(),
            unhung: vec![false; count],
            listed: vec![false; count],
            marks: Vec::new(),
            replaced: Vec::new(),
            blocks: Vec::new(),
        }
    }

    fn read_only(&self) -> bool {
        self.mode == Mode::ReadOnly
    }

    /// The line `pos` is on.
    fn line_of(&self, pos: usize) -> usize {
        self.lines.partition_point(|line| line.start <= pos).saturating_sub(1)
    }

    /// The lines `range` covers (a line break at its end doesn't count).
    fn lines_in(&self, range: &Range<usize>) -> Range<usize> {
        let last = if range.end > range.start { range.end - 1 } else { range.start };
        self.line_of(range.start)..self.line_of(last) + 1
    }

    fn line_class(&mut self, range: &Range<usize>, class: &'static str) {
        for line in self.lines_in(range) {
            if !self.line_classes[line].contains(&class) {
                self.line_classes[line].push(class);
            }
        }
    }

    fn mark(&mut self, range: Range<usize>, class: &'static str) {
        if range.end > range.start {
            self.marks.push((range, class));
        }
    }

    /// Leaves out `range`, or draws `html` there; not if it overlaps what's
    /// already replaced, or crosses a line (only a block widget does).
    fn replace(&mut self, range: Range<usize>, html: Option<String>) -> bool {
        if range.start >= range.end || self.line_of(range.start) != self.line_of(range.end - 1) {
            return false;
        }
        if self.replaced.iter().any(|(taken, _)| overlaps(taken, &range)) {
            return false;
        }
        self.replaced.push((range, html));
        true
    }

    fn hide(&mut self, range: Range<usize>) -> bool {
        self.replace(range, None)
    }

    /// `range` and the space after it, if there's one.
    fn with_space(&self, range: Range<usize>) -> Range<usize> {
        let after = usize::from(self.source[range.end..].starts_with(' '));
        range.start..range.end + after
    }

    /// The lines `range` covers whole, if it starts and ends with them.
    fn whole_lines(&self, range: &Range<usize>) -> Option<(usize, usize)> {
        let lines = self.lines_in(range);
        let (first, last) = (lines.start, lines.end - 1);
        let end = range.end.min(self.source.len());
        let ends_line = end == self.lines[last].end || self.source[self.lines[last].end..end].trim().is_empty();
        (range.start == self.lines[first].start && ends_line).then_some((first, last))
    }

    /// `range` drawn as `piece_html` renders it: a block of its own if it's
    /// on lines of its own and `block`, else inline.
    fn rendered(&mut self, range: Range<usize>, block: bool) {
        let html = self.renderer.piece_html(&self.source[range.clone()]);
        if block && let Some((first, last)) = self.whole_lines(&range) {
            self.blocks.push((first, last, Block::Rendered(html)));
            return;
        }
        self.replace(range, Some(format!(r#"<span class="{RENDERED}">{html}</span>"#)));
    }

    /// Walks the Markdown, as the editor walks its syntax tree.
    fn read(&mut self) {
        let source = self.source;
        let mut walk = Walk::default();
        for (event, range) in Parser::new_ext(source, OPTIONS).into_offset_iter() {
            if walk.skip > 0 {
                match event {
                    Event::Start(_) => walk.skip += 1,
                    Event::End(_) => walk.skip -= 1,
                    _ => {}
                }
                continue;
            }
            if let Event::Text(_) = event
                && !walk.in_code
            {
                walk.run = match walk.run.take() {
                    Some(text) if text.end == range.start => Some(text.start..range.end),
                    Some(text) => {
                        self.text(text);
                        Some(range)
                    }
                    None => Some(range),
                };
                continue;
            }
            if let Some(text) = walk.run.take() {
                self.text(text);
            }
            if let Some((marker, bulleted)) = walk.marker.take() {
                match event {
                    Event::TaskListMarker(checked) => {
                        self.task(marker, range, checked);
                        continue;
                    }
                    Event::Start(Tag::Paragraph) => {
                        walk.marker = Some((marker, bulleted));
                        continue;
                    }
                    _ => self.list_mark(marker, bulleted),
                }
            }
            self.element(event, range, &mut walk);
        }
        if let Some(text) = walk.run {
            self.text(text);
        }
        if let Some((marker, bulleted)) = walk.marker {
            self.list_mark(marker, bulleted);
        }
    }

    /// What one element the parser met is drawn as.
    fn element(&mut self, event: Event<'_>, range: Range<usize>, walk: &mut Walk) {
        match event {
            Event::Start(Tag::Heading { level, .. }) => self.heading(&range, level as usize),
            Event::Start(Tag::Emphasis) => self.emphasis(range, "cm-md-em", 1),
            Event::Start(Tag::Strong) => self.emphasis(range, "cm-md-strong", 2),
            Event::Start(Tag::Strikethrough) => {
                let tildes = self.source[range.clone()].bytes().take_while(|b| *b == b'~').count().clamp(1, 2);
                self.emphasis(range, "cm-md-strike", tildes);
            }
            Event::Code(_) => self.code(range),
            Event::InlineMath(_) => self.rendered(range, false),
            Event::DisplayMath(_) => self.rendered(range, true),
            Event::Start(Tag::Image { .. }) => {
                self.rendered(range, false);
                walk.skip = 1;
            }
            Event::Start(Tag::Link { link_type, dest_url, .. }) => {
                if self.renderer.claims(&dest_url) {
                    self.rendered(range, false);
                } else {
                    match link_type {
                        LinkType::Inline => self.link(range),
                        LinkType::Autolink | LinkType::Email => self.mark(range, LIVE_LINK),
                        // A reference link is just text, to the renderer and
                        // the editor.
                        _ => {}
                    }
                }
                walk.skip = 1;
            }
            Event::Start(Tag::BlockQuote(_)) => {
                walk.quotes += 1;
                self.line_class(&range, "cm-md-quote");
                if walk.quotes == 1 {
                    self.quote_marks(&range);
                }
            }
            Event::End(TagEnd::BlockQuote(_)) => walk.quotes = walk.quotes.saturating_sub(1),
            Event::Start(Tag::List(first)) => walk.lists.push(first.is_none()),
            Event::End(TagEnd::List(_)) => {
                walk.lists.pop();
            }
            Event::Start(Tag::Item) => {
                for line in self.lines_in(&range) {
                    self.listed[line] = true;
                }
                let bulleted = walk.lists.last().copied().unwrap_or(true);
                walk.marker = self.item_marker(range.start).map(|at| (at, bulleted));
            }
            Event::Start(Tag::CodeBlock(kind)) => {
                walk.in_code = true;
                self.code_block(&range, matches!(kind, CodeBlockKind::Fenced(_)));
            }
            Event::End(TagEnd::CodeBlock) => walk.in_code = false,
            Event::Rule => self.rule(range.start),
            Event::Start(Tag::Table(_)) => {
                self.table(&range);
                walk.skip = 1;
            }
            _ => {}
        }
    }

    fn heading(&mut self, range: &Range<usize>, level: usize) {
        let class = ["cm-md-h1", "cm-md-h2", "cm-md-h3", "cm-md-h4", "cm-md-h5", "cm-md-h6"][level.clamp(1, 6) - 1];
        self.line_class(range, "cm-md-h");
        self.line_class(range, class);
        let lines = self.lines_in(range);
        self.line_ids[lines.start] = self.anchors.next();
        let first = self.lines[lines.start].clone();
        let text = &self.source[first.clone()];
        let indent = text.len() - text.trim_start().len();
        if text.trim_start().starts_with('#') {
            // `## ` (the space too), and a closing `##` the same way.
            let hashes = text[indent..].bytes().take_while(|b| *b == b'#').count();
            let open = self.with_space(first.start + indent..first.start + indent + hashes);
            self.hide(open.clone());
            let trimmed = text.trim_end();
            let closing = trimmed.len() - trimmed.trim_end_matches('#').len();
            let before = trimmed[..trimmed.len() - closing].chars().next_back();
            if closing > 0 && first.start + trimmed.len() - closing >= open.end && before.is_none_or(|c| c == ' ') {
                let end = first.start + trimmed.len();
                self.hide(end - closing..end);
            }
        } else if lines.len() > 1 {
            // A setext heading's underline, dimmed.
            let under = self.lines[lines.end - 1].clone();
            let text = &self.source[under.clone()];
            let start = under.start + (text.len() - text.trim_start().len());
            self.mark(start..under.start + text.trim_end().len(), DIM);
        }
    }

    /// Emphasis, strong or struck through: marked, its `marks` characters
    /// at each end left out.
    fn emphasis(&mut self, range: Range<usize>, class: &'static str, marks: usize) {
        if range.len() < marks * 2 {
            return;
        }
        self.mark(range.clone(), class);
        self.hide(range.start..range.start + marks);
        self.hide(range.end - marks..range.end);
    }

    fn code(&mut self, range: Range<usize>) {
        let text = &self.source[range.clone()];
        let open = text.bytes().take_while(|b| *b == b'`').count();
        let close = text.len() - text.trim_end_matches('`').len();
        self.mark(range.clone(), "cm-md-code");
        if open > 0 && close > 0 && open + close <= text.len() {
            self.hide(range.start..range.start + open);
            self.hide(range.end - close..range.end);
        }
    }

    /// `[text](url "title")`: the text as a link, the rest left out.
    fn link(&mut self, range: Range<usize>) {
        let Some(close) = closing_bracket(&self.source[range.clone()]) else { return };
        let close = range.start + close;
        self.mark(range.start + 1..close, LIVE_LINK);
        self.hide(range.start..range.start + 1);
        self.hide(close..range.end);
    }

    /// Text: its `[[links]]` with wiki links on, and its web addresses.
    fn text(&mut self, range: Range<usize>) {
        let text = &self.source[range.clone()];
        let mut links = Vec::new();
        if self.renderer.has_wiki_links() {
            let resolver = self.renderer.resolver_ref();
            for link in wiki_links(text) {
                let found = resolver.and_then(|resolver| resolver.wiki_link(link.target)).is_some();
                let whole = range.start + link.range.start..range.start + link.range.end;
                let label = range.start + link.label_range.start..range.start + link.label_range.end;
                self.mark(label.clone(), if found { LIVE_LINK } else { MISSING });
                self.hide(whole.start..label.start);
                self.hide(label.end..whole.end);
                links.push(whole);
            }
        }
        for found in bare_urls(text) {
            let found = range.start + found.start..range.start + found.end;
            if !links.iter().any(|link| overlaps(link, &found)) {
                self.mark(found, LIVE_LINK);
            }
        }
    }

    /// Each `>` on the quote's lines left out, with the space after it.
    fn quote_marks(&mut self, range: &Range<usize>) {
        for line in self.lines_in(range) {
            let line = self.lines[line].clone();
            let bytes = self.source.as_bytes();
            let mut at = line.start;
            loop {
                while at < line.end && bytes[at] == b' ' {
                    at += 1;
                }
                if at >= line.end || bytes[at] != b'>' {
                    break;
                }
                let mark = self.with_space(at..at + 1);
                at = mark.end;
                self.hide(mark);
            }
        }
    }

    /// The marker of the list item starting at `start`: `-`, `*`, `+`, or
    /// a number and `.` or `)`.
    fn item_marker(&self, start: usize) -> Option<Range<usize>> {
        let rest = &self.source[start..];
        let indent = rest.len() - rest.trim_start_matches([' ', '\t']).len();
        let rest = &rest[indent..];
        let at = start + indent;
        if rest.starts_with(['-', '*', '+']) {
            return Some(at..at + 1);
        }
        let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
        (digits > 0 && rest[digits..].starts_with(['.', ')'])).then(|| at..at + digits + 1)
    }

    /// A bullet as the editor's dot; a number dimmed.
    fn list_mark(&mut self, at: Range<usize>, bulleted: bool) {
        if !bulleted || !self.replace(at.clone(), Some(r#"<span class="cm-md-bullet">•</span>"#.to_owned())) {
            self.mark(at, "cm-md-listmark");
        }
    }

    /// `- [ ] ` as a box to tick; a ticked one's text struck through.
    fn task(&mut self, marker: Range<usize>, task: Range<usize>, checked: bool) {
        if checked {
            let line = self.lines[self.line_of(task.end)].clone();
            let end = line.start + self.source[line].trim_end().len();
            self.mark(task.end..end.max(task.end), DONE);
        }
        let html = if checked {
            r#"<input type="checkbox" class="cm-md-check" checked aria-label="Done">"#
        } else {
            r#"<input type="checkbox" class="cm-md-check" aria-label="To do">"#
        };
        let box_at = self.with_space(marker.start..task.end);
        if !self.replace(box_at, Some(html.to_owned())) {
            self.mark(marker, "cm-md-listmark");
        }
    }

    /// A rule, on the line `start` is on.
    fn rule(&mut self, start: usize) {
        let line = self.lines[self.line_of(start)].clone();
        let text = &self.source[line.clone()];
        let from = line.start + (text.len() - text.trim_start().len());
        let to = line.start + text.trim_end().len();
        self.replace(from..to, Some(r#"<span class="cm-md-rule"></span>"#.to_owned()));
    }

    /// A code block's lines; a fenced one's fences (and language) dimmed.
    fn code_block(&mut self, range: &Range<usize>, fenced: bool) {
        self.line_class(range, "cm-md-codeblock");
        let lines = self.lines_in(range);
        for line in lines.clone() {
            self.unhung[line] = true;
        }
        if !fenced {
            return;
        }
        let first = self.lines[lines.start].clone();
        let text = &self.source[first.clone()];
        let indent = text.len() - text.trim_start().len();
        let fence = text[indent..].chars().next().filter(|c| matches!(c, '`' | '~'));
        self.mark(first.start + indent..first.start + text.trim_end().len(), DIM);
        let Some(fence) = fence else { return };
        if lines.len() > 1 {
            let last = self.lines[lines.end - 1].clone();
            let text = &self.source[last.clone()];
            let trimmed = text.trim();
            if !trimmed.is_empty() && trimmed.chars().all(|c| c == fence) {
                let start = last.start + (text.len() - text.trim_start().len());
                self.mark(start..start + trimmed.len(), DIM);
            }
        }
    }

    /// A table as the editor's grid; its Markdown if the grid can't show
    /// it, or the renderer reads it as more of the list item or quote it's
    /// right under.
    fn table(&mut self, range: &Range<usize>) {
        let lines = self.lines_in(range);
        for line in lines.clone() {
            self.unhung[line] = true;
        }
        let (first, last) = (lines.start, lines.end - 1);
        let src = &self.source[self.lines[first].start..self.lines[last].end];
        let lazy = first > 0
            && !self.source[self.lines[first - 1].clone()].trim().is_empty()
            && (self.listed[first - 1] || self.line_classes[first - 1].contains(&"cm-md-quote"));
        match Table::parse(src).filter(|_| !lazy) {
            Some(table) => self.blocks.push((first, last, Block::Grid(table))),
            None => self.line_class(range, "cm-md-table"),
        }
    }

    /// A list item's lines hang under their text (the editor measures it;
    /// estimated here).
    fn hangs(&mut self) {
        for line in 0..self.lines.len() {
            if !self.listed[line] || self.unhung[line] {
                continue;
            }
            let range = self.lines[line].clone();
            let text = &self.source[range.clone()];
            let lead = list_lead(text);
            if lead.len == 0 || lead.len >= text.len() {
                continue;
            }
            // What shows before the text: the indent, the bullet (its dot,
            // 1ch) or number, or the task's box (13px and its 8px margin),
            // and the spaces after.
            let task = self.replaced.iter().any(|(at, html)| {
                at.start >= range.start
                    && at.start < range.start + lead.len
                    && html.as_deref().is_some_and(|html| html.contains("cm-md-check"))
            });
            self.line_classes[line].push("cm-md-hang");
            self.line_styles[line] = Some(lead.hang(task));
        }
    }

    /// The editor's table grid, as its script builds it.
    fn write_grid(&self, f: &mut fmt::Formatter<'_>, table: &Table) -> fmt::Result {
        let read_only = if self.read_only() { " cm-md-grid-readonly" } else { "" };
        let sized = if table.widths().is_some() { " cm-md-grid-sized" } else { "" };
        write!(
            f,
            r#"<div class="cm-md-grid-wrap{read_only}"><div class="cm-md-grid-scroll"><table class="cm-md-grid{sized}">"#
        )?;
        let rows = table.rows();
        for (r, row) in rows.iter().enumerate() {
            let tag = if r == 0 { "th" } else { "td" };
            f.write_str(match r {
                0 => r#"<thead><tr><th class="cm-md-grid-handle"></th>"#,
                1 => r#"</thead><tbody><tr><td class="cm-md-grid-handle" title="Drag to move the row">⋮⋮</td>"#,
                _ => r#"<tr><td class="cm-md-grid-handle" title="Drag to move the row">⋮⋮</td>"#,
            })?;
            for (col, text) in row.iter().enumerate() {
                write!(f, r#"<{tag} class="cm-md-grid-cell" data-row="{r}" data-col="{col}""#)?;
                write_cell_style(f, table, r, col)?;
                f.write_str(">")?;
                self.write_cell(f, text)?;
                if r == 0 {
                    f.write_str(concat!(
                        r#"<div class="cm-md-grid-resize" title="Drag to resize the column" aria-hidden="true"></div>"#,
                        r#"<button type="button" class="cm-md-grid-menu-button" title="Column menu" aria-label="Column menu">▾</button>"#,
                    ))?;
                }
                write!(f, "</{tag}>")?;
            }
            f.write_str("</tr>")?;
        }
        f.write_str(if rows.len() > 1 { "</tbody>" } else { "</thead>" })?;
        f.write_str(concat!(
            "</table></div>",
            r#"<button type="button" class="cm-md-grid-add cm-md-grid-add-col" title="Add a column" aria-label="Add a column">+</button>"#,
            r#"<button type="button" class="cm-md-grid-add cm-md-grid-add-row" title="Add a row" aria-label="Add a row">+</button>"#,
            "</div>",
        ))
    }

    /// A grid cell's insides: its box if it's a checkbox, else its text,
    /// rendered only if it has Markdown in it, as the editor's script does.
    fn write_cell(&self, f: &mut fmt::Formatter<'_>, text: &str) -> fmt::Result {
        let editable = if self.read_only() { "false" } else { "plaintext-only" };
        if let Some(check) = Check::of(text) {
            let tick = if check == Check::Checked { " checked" } else { "" };
            let off = if self.read_only() { " disabled" } else { "" };
            return write!(
                f,
                r#"<input type="checkbox" class="cm-md-grid-check"{tick}{off}><div class="cm-md-grid-text cm-md-follows" contenteditable="{editable}" hidden></div>"#
            );
        }
        let shown = if text.contains(['*', '_', '`', '$', '[', ']', '!', '~', '<', '&', '\\']) {
            Cow::Owned(self.renderer.piece_html(text))
        } else {
            escape_html(text)
        };
        write!(f, r#"<div class="cm-md-grid-text cm-md-follows" contenteditable="{editable}">{shown}</div>"#)
    }

    fn write_line(&self, f: &mut fmt::Formatter<'_>, line: usize) -> fmt::Result {
        let range = self.lines[line].clone();
        f.write_str(r#"<div class="cm-line"#)?;
        for class in &self.line_classes[line] {
            write!(f, " {class}")?;
        }
        f.write_str("\"")?;
        if let Some(id) = &self.line_ids[line] {
            write!(f, r#" id="{}""#, escape_html(id))?;
        }
        if let Some(style) = &self.line_styles[line] {
            write!(f, r#" style="{style}""#)?;
        }
        f.write_str(">")?;

        let marks: Vec<&(Range<usize>, &str)> = self.marks.iter().filter(|(at, _)| overlaps(at, &range)).collect();
        let replaced: Vec<&(Range<usize>, Option<String>)> =
            self.replaced.iter().filter(|(at, _)| at.start >= range.start && at.end <= range.end).collect();
        let mut cuts = vec![range.start, range.end];
        for (at, _) in &marks {
            cuts.extend([at.start.max(range.start), at.end.min(range.end)]);
        }
        for (at, _) in &replaced {
            cuts.extend([at.start, at.end]);
        }
        cuts.sort_unstable();
        cuts.dedup();

        let mut shown = false;
        for piece in cuts.windows(2) {
            let (from, to) = (piece[0], piece[1]);
            if let Some((at, html)) = replaced.iter().find(|(at, _)| at.start <= from && from < at.end) {
                if at.start == from
                    && let Some(html) = html
                {
                    f.write_str(html)?;
                    shown = true;
                }
                continue;
            }
            let text = &self.source[from..to];
            if text.is_empty() {
                continue;
            }
            shown = true;
            let mut classes: Vec<&str> = Vec::new();
            for (at, class) in &marks {
                if at.start <= from && to <= at.end && !classes.contains(class) {
                    classes.push(class);
                }
            }
            if classes.is_empty() {
                f.write_str(&escape_html(text))?;
            } else {
                write!(f, r#"<span class="{}">{}</span>"#, classes.join(" "), escape_html(text))?;
            }
        }
        // An empty line still takes its height, as CodeMirror has it.
        if !shown {
            f.write_str("<br>")?;
        }
        f.write_str("</div>")
    }
}

impl fmt::Display for Prerender<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(WRAPPER_OPEN)?;
        let mut line = 0;
        while line < self.lines.len() {
            if let Some((_, last, block)) = self.blocks.iter().find(|(first, ..)| *first == line) {
                match block {
                    Block::Rendered(html) => write!(f, r#"<div class="{RENDERED_BLOCK}">{html}</div>"#)?,
                    Block::Grid(table) => self.write_grid(f, table)?,
                }
                line = last + 1;
                continue;
            }
            self.write_line(f, line)?;
            line += 1;
        }
        f.write_str(WRAPPER_CLOSE)
    }
}

/// What's drawn in place of whole lines.
enum Block {
    /// A piece rendered on lines of its own: an equation.
    Rendered(String),
    /// A table, as the editor's grid.
    Grid(Table),
}

/// A grid cell's `style`, if it has one: its column's alignment, and in the
/// header its width.
fn write_cell_style(f: &mut fmt::Formatter<'_>, table: &Table, row: usize, col: usize) -> fmt::Result {
    let align = match table.align().get(col) {
        Some(Align::Left) => Some("left"),
        Some(Align::Center) => Some("center"),
        Some(Align::Right) => Some("right"),
        _ => None,
    };
    let width = if row == 0 { table.widths().and_then(|widths| widths.get(col)) } else { None };
    if align.is_none() && width.is_none() {
        return Ok(());
    }
    f.write_str(r#" style=""#)?;
    if let Some(align) = align {
        write!(f, "text-align: {align};")?;
    }
    if let Some(width) = width {
        if align.is_some() {
            f.write_str(" ")?;
        }
        write!(f, "width: {width}ch; min-width: {width}ch; max-width: {width}ch;")?;
    }
    f.write_str("\"")
}

/// Where a line ends, a `\r` before its break left out.
fn trim_cr(source: &str, start: usize, end: usize) -> usize {
    if end > start && source.as_bytes()[end - 1] == b'\r' { end - 1 } else { end }
}

/// In `[text](…)`, where the `]` closing the text is.
fn closing_bracket(link: &str) -> Option<usize> {
    let bytes = link.as_bytes();
    let mut depth = 0usize;
    let mut at = 1;
    while at < bytes.len() {
        match bytes[at] {
            b'\\' => at += 1,
            b'[' => depth += 1,
            b']' if depth == 0 => return Some(at),
            b']' => depth -= 1,
            _ => {}
        }
        at += 1;
    }
    None
}

enum Marker {
    Bullet,
    /// A number and its `.` or `)`, so many characters.
    Number(usize),
}

/// What's before a list line's text, as the editor reads it.
struct Lead {
    len: usize,
    indent: usize,
    marker: Option<Marker>,
    /// Spaces after the marker (and task box).
    after: usize,
}

impl Lead {
    /// The line's `--hang` style: how far its wrapped rows indent.
    #[expect(clippy::cast_precision_loss, reason = "a line's lead is a few characters")]
    fn hang(&self, task: bool) -> String {
        let (em, px, ch) = match self.marker {
            _ if task => (0.28 * self.indent as f32, 21.0, 0.0),
            Some(Marker::Bullet) => (0.28 * (self.indent + self.after) as f32, 0.0, 1.0),
            Some(Marker::Number(len)) => (0.28 * (self.indent + self.after) as f32 + 0.55 * len as f32, 0.0, 0.0),
            None => (0.28 * self.indent as f32, 0.0, 0.0),
        };
        format!("--hang: calc({em:.2}em + {px}px + {ch}ch)")
    }
}

fn list_lead(text: &str) -> Lead {
    let bytes = text.as_bytes();
    let blank = |b: &u8| *b == b' ' || *b == b'\t';
    let indent = bytes.iter().take_while(|b| blank(b)).count();
    let plain = Lead { len: indent, indent, marker: None, after: 0 };
    let mut at = indent;
    let marker = if let Some(b'-' | b'*' | b'+') = bytes.get(at) {
        at += 1;
        Marker::Bullet
    } else {
        let digits = bytes[at..].iter().take_while(|b| b.is_ascii_digit()).count();
        if !(1..=9).contains(&digits) || !matches!(bytes.get(at + digits), Some(b'.' | b')')) {
            return plain;
        }
        at += digits + 1;
        Marker::Number(digits + 1)
    };
    // A task's `[ ]`, after at least one space.
    let spaces = bytes[at..].iter().take_while(|b| blank(b)).count();
    if spaces > 0 && matches!(bytes.get(at + spaces..at + spaces + 3), Some([b'[', b' ' | b'x' | b'X', b']'])) {
        at += spaces + 3;
    }
    let after = bytes[at..].iter().take_while(|b| blank(b)).count();
    if after == 0 && at < bytes.len() {
        return plain;
    }
    Lead { len: at + after, indent, marker: Some(marker), after }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Resolver;

    fn lines(html: &str) -> Vec<&str> {
        let inner = html.strip_prefix(WRAPPER_OPEN).and_then(|rest| rest.strip_suffix(WRAPPER_CLOSE)).expect("wrapped");
        inner.split_inclusive("</div>").collect()
    }

    fn look(source: &str) -> String {
        Renderer::new().prerender(source, Mode::ReadOnly)
    }

    struct Wiki;

    impl Resolver for Wiki {
        fn wiki_link(&self, target: &str) -> Option<String> {
            target.eq_ignore_ascii_case("home").then(|| "/w/x/1".to_owned())
        }
    }

    #[test]
    fn each_line_is_a_line_and_an_empty_one_keeps_its_height() {
        assert_eq!(
            lines(&look("one\n\ntwo")),
            [
                r#"<div class="cm-line">one</div>"#,
                r#"<div class="cm-line"><br></div>"#,
                r#"<div class="cm-line">two</div>"#
            ]
        );
    }

    #[test]
    fn headings_mark_their_line_and_hide_their_hashes() {
        assert_eq!(lines(&look("## Title ##")), [r#"<div class="cm-line cm-md-h cm-md-h2">Title </div>"#]);
        assert_eq!(
            lines(&look("Title\n===")),
            [
                r#"<div class="cm-line cm-md-h cm-md-h1">Title</div>"#,
                r#"<div class="cm-line cm-md-h cm-md-h1"><span class="cm-md-mark">===</span></div>"#
            ]
        );
    }

    #[test]
    fn inline_marks_show_without_their_markdown() {
        assert_eq!(
            lines(&look("a **b** _c_ `d` ~~e~~")),
            [concat!(
                r#"<div class="cm-line">a <span class="cm-md-strong">b</span> <span class="cm-md-em">c</span> "#,
                r#"<span class="cm-md-code">d</span> <span class="cm-md-strike">e</span></div>"#
            )]
        );
    }

    #[test]
    fn links_show_their_words_and_addresses_are_links() {
        assert_eq!(
            lines(&look("[site](https://a.io \"t\") and https://b.io")),
            [concat!(
                r#"<div class="cm-line"><span class="cm-md-link cm-md-live">site</span> and "#,
                r#"<span class="cm-md-link cm-md-live">https://b.io</span></div>"#
            )]
        );
        // Nothing inside a link is looked at, as in the editor.
        assert!(look("[**a**](https://a.io)").contains(r#"<span class="cm-md-link cm-md-live">**a**</span>"#));
    }

    #[test]
    fn wiki_links_link_to_pages_or_say_none_is_there() {
        let wiki = Renderer::new().resolver(&Wiki).wiki_links(true).heading_ids(true);
        let html = wiki.prerender("See [[Home|the start]] and [[Nope]].", Mode::ReadOnly);
        assert_eq!(
            lines(&html),
            [concat!(
                r#"<div class="cm-line">See <span class="cm-md-link cm-md-live">the start</span> and "#,
                r#"<span class="cm-md-missing">Nope</span>.</div>"#
            )]
        );
        // With wiki links off, just text.
        assert!(look("[[Home]]").contains("[[Home]]"));
        // Headings have their anchors.
        let html = wiki.prerender("# One\n\n## Two", Mode::ReadOnly);
        assert!(html.contains(r#"<div class="cm-line cm-md-h cm-md-h1" id="h-one">One</div>"#), "{html}");
        assert!(html.contains(r#"id="h-two">Two</div>"#), "{html}");
    }

    #[test]
    fn lists_show_bullets_numbers_and_boxes() {
        assert_eq!(
            lines(&look("- one\n1. two\n- [x] done")),
            [
                r#"<div class="cm-line cm-md-hang" style="--hang: calc(0.28em + 0px + 1ch)"><span class="cm-md-bullet">•</span> one</div>"#,
                r#"<div class="cm-line cm-md-hang" style="--hang: calc(1.38em + 0px + 0ch)"><span class="cm-md-listmark">1.</span> two</div>"#,
                concat!(
                    r#"<div class="cm-line cm-md-hang" style="--hang: calc(0.00em + 21px + 0ch)">"#,
                    r#"<input type="checkbox" class="cm-md-check" checked aria-label="Done"><span class="cm-md-done">done</span></div>"#
                ),
            ]
        );
    }

    #[test]
    fn quotes_hide_their_marks() {
        assert_eq!(lines(&look("> said")), [r#"<div class="cm-line cm-md-quote">said</div>"#]);
    }

    #[test]
    fn code_blocks_mark_their_lines_and_dim_their_fences() {
        assert_eq!(
            lines(&look("```rust\nlet a = 1;\n```")),
            [
                r#"<div class="cm-line cm-md-codeblock"><span class="cm-md-mark">```rust</span></div>"#,
                r#"<div class="cm-line cm-md-codeblock">let a = 1;</div>"#,
                r#"<div class="cm-line cm-md-codeblock"><span class="cm-md-mark">```</span></div>"#,
            ]
        );
        // Markdown in code is code.
        assert!(look("```\n**a** [[b]]\n```").contains("**a** [[b]]"));
    }

    #[test]
    fn rules_and_tables_are_the_editor_s_widgets() {
        assert_eq!(lines(&look("---")), [r#"<div class="cm-line"><span class="cm-md-rule"></span></div>"#]);
        let html = look("| a | b |\n| --- | :---: |\n| [x] | *c* |");
        assert!(html.contains(r#"<div class="cm-md-grid-wrap cm-md-grid-readonly">"#), "{html}");
        assert!(html.contains(r#"<input type="checkbox" class="cm-md-grid-check" checked disabled>"#), "{html}");
        assert!(html.contains(r#"style="text-align: center;""#), "{html}");
        assert!(html.contains("<em>c</em>"), "{html}");
        assert!(!html.contains(r#"class="cm-line"#), "{html}");
        let editable = Renderer::new().prerender("| a |\n| --- |\n| b |", Mode::Editable);
        assert!(editable.contains(r#"contenteditable="plaintext-only""#), "{editable}");
    }

    #[test]
    fn text_is_escaped() {
        assert_eq!(lines(&look("<b>&")), [r#"<div class="cm-line">&lt;b&gt;&amp;</div>"#]);
    }

    #[test]
    fn list_leads_read_as_the_editor_reads_them() {
        assert_eq!(list_lead("  - [ ] x").len, 8);
        assert_eq!(list_lead("12. x").len, 4);
        assert_eq!(list_lead("    more").len, 4);
        assert_eq!(list_lead("-x").len, 0);
    }
}
