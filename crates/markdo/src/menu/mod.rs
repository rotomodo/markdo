//! The editor's menus: `/` commands, emoji after `:`, formatting
//! (right-click on a selection, Ctrl/Cmd+B, I, K, E), and menus the
//! application fills itself ([`Lookup`]: things to link to or embed,
//! templates), opened from an `@`. What each lists and what choosing does
//! are worked out here, as plain text in and out; the editor draws the
//! menus and makes the edits.
//!
//! The editor hands over the text a choice works on ([`Place`]): in the
//! document, the paragraphs around the cursor; in a table, the cell's text.
//! Offsets both ways are UTF-16 units, as JavaScript counts them.
//!
//! ```
//! use markdo::menu::{Kind, Menus, Place};
//!
//! let menus = Menus::new();
//! let place = Place { text: "Plan /h2".into(), from: 5, to: 8, cell: false };
//! let menu = menus.menu(Kind::Commands, &place).unwrap();
//! assert_eq!(menu.items[0].label, "Heading 2");
//! let edit = menus.pick(Kind::Commands, 0, &place).unwrap();
//! assert_eq!(edit.insert, "## Plan ");
//! ```

mod commands;
mod emoji;
mod format;

use std::{error::Error, fmt, str::FromStr};

pub use commands::{Action, CELL_COMMANDS, COMMANDS, Command};
pub use format::{Format, LineKind};

use commands::{Applied, apply_slash, blocks_after_line};
use format::{byte_to_utf16, format_edit, utf16_to_byte};

/// The formatting a right-click on selected text offers.
const FORMATS: &[Format] = &[
    Format::Bold,
    Format::Italic,
    Format::Strike,
    Format::Code,
    Format::Link,
    Format::Equation,
    Format::H1,
    Format::H2,
    Format::H3,
    Format::Quote,
    Format::Bullets,
    Format::Numbered,
    Format::Checklist,
];

/// The formatting in a table's cell: one line, so nothing that takes lines.
const CELL_FORMATS: &[Format] =
    &[Format::Bold, Format::Italic, Format::Strike, Format::Code, Format::Link, Format::Equation];

/// A menu the application fills: what it lists, found by what's typed
/// after an `@`, and the Markdown each choice puts in ([`Suggestion`]).
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Lookup {
    /// Things to link to, put in where the `@` was.
    Link,
    /// Things to show in place, put in a paragraph of their own. Not in a
    /// table's cell.
    Embed,
    /// Templates, whose Markdown goes in after the paragraph. Not in a
    /// table's cell.
    Template,
}

impl Lookup {
    /// Every lookup.
    pub const ALL: [Lookup; 3] = [Lookup::Link, Lookup::Embed, Lookup::Template];

    /// The menu's title.
    #[must_use]
    pub fn title(self) -> &'static str {
        match self {
            Lookup::Link => "Link to",
            Lookup::Embed => "Embed",
            Lookup::Template => "Templates",
        }
    }

    fn index(self) -> usize {
        match self {
            Lookup::Link => 0,
            Lookup::Embed => 1,
            Lookup::Template => 2,
        }
    }
}

/// A kind of menu.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Kind {
    /// `/` commands.
    Commands,
    /// Emoji, after a `:`.
    Emoji,
    /// Formatting for the selection.
    Format,
    /// One the application fills.
    Lookup(Lookup),
}

impl Kind {
    /// Its name between the editor's script and Rust (`slash`, `emoji`,
    /// `format`, `link`, `embed`, `template`); `FromStr` reads it back.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Kind::Commands => "slash",
            Kind::Emoji => "emoji",
            Kind::Format => "format",
            Kind::Lookup(Lookup::Link) => "link",
            Kind::Lookup(Lookup::Embed) => "embed",
            Kind::Lookup(Lookup::Template) => "template",
        }
    }
}

impl fmt::Display for Kind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// A name that isn't a [`Kind`]'s.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct UnknownKind(pub String);

impl fmt::Display for UnknownKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "no menu is called {:?}", self.0)
    }
}

impl Error for UnknownKind {}

impl FromStr for Kind {
    type Err = UnknownKind;

    fn from_str(name: &str) -> Result<Kind, UnknownKind> {
        [Kind::Commands, Kind::Emoji, Kind::Format]
            .into_iter()
            .chain(Lookup::ALL.map(Kind::Lookup))
            .find(|kind| kind.as_str() == name)
            .ok_or_else(|| UnknownKind(name.to_owned()))
    }
}

/// Where a menu is open: the text it works on, and in it the trigger (`/`,
/// `:`, `@`) at `from` and the cursor at `to`, or for formatting the
/// selection. Offsets are UTF-16 units.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct Place {
    /// The paragraphs around the cursor, or a table cell's text.
    pub text: String,
    /// The trigger, or the selection's start.
    pub from: usize,
    /// The cursor, or the selection's end.
    pub to: usize,
    /// Whether `text` is a table's cell, which holds one line.
    pub cell: bool,
}

impl Place {
    /// `from..to` as bytes, on character boundaries and in order.
    fn bytes(&self) -> (usize, usize) {
        let from = utf16_to_byte(&self.text, self.from);
        let to = utf16_to_byte(&self.text, self.to).max(from);
        (from, to)
    }

    /// What's typed after the trigger (`/`, `:`, `@`).
    #[must_use]
    pub fn query(&self) -> &str {
        let (from, to) = self.bytes();
        self.text.get(from + 1..to).unwrap_or("")
    }
}

/// A menu, for the editor to draw.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Menu {
    /// Its title.
    pub title: &'static str,
    /// What it lists.
    pub items: Vec<Item>,
    /// What to say when it lists nothing; without it, an empty menu
    /// closes.
    pub empty: Option<&'static str>,
}

/// One choice in a [`Menu`].
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct Item {
    /// Its name.
    pub label: String,
    /// Shown beside its name.
    pub hint: Option<String>,
    /// An emoji, shown big before its name.
    pub emoji: Option<String>,
}

/// One thing a [`Lookup`] found.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct Suggestion {
    /// Its name in the menu.
    pub label: String,
    /// Shown beside its name: where it is, what kind of thing.
    pub hint: Option<String>,
    /// An emoji, shown big before its name.
    pub emoji: Option<String>,
    /// What choosing it puts in: a link (`[](app:page/7)`), an embed
    /// (`![](app:page/7)`) or a template's text.
    pub markdown: String,
}

/// What a choice does to the text it was given: `start..end` becomes
/// `insert`, then `select` (in the new text) is selected, and `then` opens.
/// Offsets are UTF-16 units.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Edit {
    /// Where the change starts.
    pub start: usize,
    /// Where it ends.
    pub end: usize,
    /// What goes in.
    pub insert: String,
    /// What's selected after, in the new text; the same twice for a cursor.
    pub select: (usize, usize),
    /// What opens next.
    pub then: Option<Then>,
}

/// What opens after an [`Edit`]: offsets are UTF-16 units in the new text.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Then {
    /// A menu, its trigger (`:` or `@`) at `at`.
    Menu {
        /// The menu: [`Kind::Emoji`] or a [`Kind::Lookup`].
        kind: Kind,
        /// Its trigger.
        at: usize,
    },
    /// The application's way of choosing a picture, which goes in where the
    /// cursor is.
    Picture,
    /// The table starting at `at`, opened at its first cell.
    Grid {
        /// Where the table starts.
        at: usize,
    },
}

/// Which menus an editor has and what's in them. The `/` commands that
/// need the application ([`Action::Lookup`], [`Action::Picture`]) are only
/// offered once it says it answers them.
#[derive(Clone, Debug)]
pub struct Menus {
    commands: &'static [Command],
    cell_commands: &'static [Command],
    lookups: [bool; 3],
    pictures: bool,
}

impl Default for Menus {
    fn default() -> Self {
        Menus::new()
    }
}

impl Menus {
    /// [`COMMANDS`] and [`CELL_COMMANDS`], with no lookups and no pictures.
    #[must_use]
    pub fn new() -> Self {
        Menus { commands: COMMANDS, cell_commands: CELL_COMMANDS, lookups: [false; 3], pictures: false }
    }

    /// The `/` commands, in the document and in a table's cell.
    #[must_use]
    pub fn commands(mut self, page: &'static [Command], cell: &'static [Command]) -> Self {
        self.commands = page;
        self.cell_commands = cell;
        self
    }

    /// Whether the application answers `lookup`.
    #[must_use]
    pub fn lookup(mut self, lookup: Lookup, on: bool) -> Self {
        self.lookups[lookup.index()] = on;
        self
    }

    /// Whether the application can supply a picture (`/image`).
    #[must_use]
    pub fn pictures(mut self, on: bool) -> Self {
        self.pictures = on;
        self
    }

    /// Whether the application answers `lookup`.
    #[must_use]
    pub fn has_lookup(&self, lookup: Lookup) -> bool {
        self.lookups[lookup.index()]
    }

    /// The `/` commands what's typed after the `/` at `place` finds, of
    /// those offered there.
    fn commands_at(&self, place: &Place) -> Vec<&'static Command> {
        let (from, to) = place.bytes();
        let empty_cell = place.cell && cell_rest_empty(&place.text, from, to);
        let commands = if place.cell { self.cell_commands } else { self.commands };
        commands::find(commands, place.query())
            .into_iter()
            .filter(|command| match command.action {
                Action::Lookup(lookup) => self.has_lookup(lookup) && (!place.cell || lookup == Lookup::Link),
                Action::Picture => self.pictures && !place.cell,
                Action::Checkbox => empty_cell,
                Action::Line(_) | Action::Block { .. } | Action::Table | Action::Divider => !place.cell,
                Action::Wrap { .. } | Action::Link | Action::Emoji => true,
            })
            .collect()
    }

    /// The menu `kind` at `place`. `None` for a [`Kind::Lookup`], which the
    /// application answers ([`lookup_menu`]).
    #[must_use]
    pub fn menu(&self, kind: Kind, place: &Place) -> Option<Menu> {
        Some(match kind {
            Kind::Commands => {
                let items = self
                    .commands_at(place)
                    .into_iter()
                    .map(|command| Item {
                        label: command.label.to_owned(),
                        hint: Some(command.hint.to_owned()),
                        emoji: None,
                    })
                    .collect();
                Menu { title: "Commands", items, empty: None }
            }
            Kind::Emoji => {
                let query = place.query();
                let found = if emoji::is_query(query) { emoji::find(query, emoji::MENU_LIMIT) } else { Vec::new() };
                let items = found
                    .into_iter()
                    .map(|found| Item {
                        label: found.name().to_owned(),
                        hint: found.shortcode().map(|code| format!(":{code}:")),
                        emoji: Some(found.as_str().to_owned()),
                    })
                    .collect();
                Menu { title: "Emoji", items, empty: None }
            }
            Kind::Format => {
                let items = formats(place.cell)
                    .iter()
                    .map(|format| Item {
                        label: format.label().to_owned(),
                        hint: format.shortcut().map(str::to_owned),
                        emoji: None,
                    })
                    .collect();
                Menu { title: "Format", items, empty: None }
            }
            Kind::Lookup(_) => return None,
        })
    }

    /// What choosing the `index`th item in menu `kind` at `place` does.
    /// `None` for nothing, and for a [`Kind::Lookup`] ([`lookup_edit`]).
    #[must_use]
    pub fn pick(&self, kind: Kind, index: usize, place: &Place) -> Option<Edit> {
        match kind {
            Kind::Commands => self.commands_at(place).get(index).map(|command| command_edit(place, command)),
            // `:tada:`, closed: straight to its emoji.
            Kind::Emoji if place.query().ends_with(':') => {
                let code = place.query().strip_suffix(':')?;
                emoji::by_shortcode(code).map(|found| emoji_edit(place, found.as_str()))
            }
            Kind::Emoji => {
                emoji::find(place.query(), emoji::MENU_LIMIT).get(index).map(|found| emoji_edit(place, found.as_str()))
            }
            Kind::Format => formats(place.cell).get(index).map(|format| format_edit_at(place, *format)),
            Kind::Lookup(_) => None,
        }
    }

    /// What the shortcut Ctrl/Cmd and `letter` does to the selection at
    /// `place`, if anything.
    #[must_use]
    pub fn shortcut(&self, letter: char, place: &Place) -> Option<Edit> {
        Format::from_shortcut(letter)
            .filter(|format| formats(place.cell).contains(format))
            .map(|format| format_edit_at(place, format))
    }
}

/// The menu for `lookup`, listing what the application `found`.
#[must_use]
pub fn lookup_menu(lookup: Lookup, found: &[Suggestion]) -> Menu {
    let items = found
        .iter()
        .map(|found| Item { label: found.label.clone(), hint: found.hint.clone(), emoji: found.emoji.clone() })
        .collect();
    Menu { title: lookup.title(), items, empty: Some("Nothing by that name") }
}

/// `markdown`, chosen from `lookup`'s menu, in place of the `@` and what
/// was typed after it at `place`: a link right there; an embed in a
/// paragraph of its own after the line, the cursor in a fresh one after
/// it; a template's text in paragraphs of their own after the line, the
/// cursor at their end. In a table's cell, everything goes right there.
#[must_use]
pub fn lookup_edit(lookup: Lookup, place: &Place, markdown: &str) -> Edit {
    let (at, caret) = place.bytes();
    let text = &place.text;
    if place.cell || lookup == Lookup::Link {
        let end = at + markdown.len();
        return edit(text, at, caret, markdown.to_owned(), (end, end), None);
    }
    let rest = format!("{}{}", &text[..at], &text[caret..]);
    let applied = if lookup == Lookup::Embed {
        blocks_after_line(&rest, at, vec![markdown.to_owned(), String::new()], 1, (0, 0))
    } else {
        let body = markdown.trim_end().to_owned();
        let end = body.len();
        blocks_after_line(&rest, at, vec![body], 0, (end, end))
    };
    whole(text, applied, None)
}

/// A cell's text, but for the `/` and query at `slash..caret`, is empty:
/// it can be made a checkbox.
fn cell_rest_empty(text: &str, slash: usize, caret: usize) -> bool {
    text.get(..slash).is_some_and(|before| before.trim().is_empty())
        && text.get(caret..).is_none_or(|after| after.trim().is_empty())
}

fn formats(cell: bool) -> &'static [Format] {
    if cell { CELL_FORMATS } else { FORMATS }
}

/// The `/` command `command` chosen, with `/` and what was typed after it
/// at `place`.
fn command_edit(place: &Place, command: &Command) -> Edit {
    let (slash, caret) = place.bytes();
    let applied = apply_slash(&place.text, slash, caret, command);
    let then = match command.action {
        Action::Emoji => Some(After::Menu(Kind::Emoji)),
        Action::Lookup(lookup) => Some(After::Menu(Kind::Lookup(lookup))),
        Action::Picture => Some(After::Picture),
        _ => None,
    };
    whole(&place.text, applied, then)
}

/// `emoji` in place of the `:` and what was typed after it.
fn emoji_edit(place: &Place, emoji: &str) -> Edit {
    let (colon, caret) = place.bytes();
    let at = colon + emoji.len();
    edit(&place.text, colon, caret, emoji.to_owned(), (at, at), None)
}

/// `format` on the selection at `place`.
fn format_edit_at(place: &Place, format: Format) -> Edit {
    let (start, end) = place.bytes();
    let made = format_edit(&place.text, start, end, format);
    edit(&place.text, made.start, made.end, made.insert, made.select, None)
}

/// What opens after a command, before its place in the new text is known.
#[derive(Clone, Copy)]
enum After {
    Menu(Kind),
    Picture,
}

/// `applied` (a block made over, with any blocks after it, a blank line
/// apart) in place of all of `text`.
fn whole(text: &str, applied: Applied, after: Option<After>) -> Edit {
    let mut joined = applied.text;
    let mut starts = vec![0];
    for block in applied.after {
        joined.push_str("\n\n");
        starts.push(joined.len());
        joined.push_str(&block);
    }
    let base = starts.get(applied.focus).copied().unwrap_or(0);
    let select = (base + applied.select.0, base + applied.select.1);
    // A `:` or `@` the command put just before the cursor.
    let mark = select.0.saturating_sub(1);
    let then = match (applied.grid, after) {
        (true, _) => Some(ThenAt::Grid(base)),
        (false, Some(After::Menu(kind))) => Some(ThenAt::Menu(kind, mark)),
        (false, Some(After::Picture)) => Some(ThenAt::Picture),
        (false, None) => None,
    };
    edit(text, 0, text.len(), joined, select, then)
}

/// [`Then`], at a byte offset in the new text.
#[derive(Clone, Copy)]
enum ThenAt {
    Menu(Kind, usize),
    Picture,
    Grid(usize),
}

/// The edit `start..end` (bytes) of `text` to `insert`, `select` and
/// `then` being bytes in the new text, in UTF-16 units.
fn edit(text: &str, start: usize, end: usize, insert: String, select: (usize, usize), then: Option<ThenAt>) -> Edit {
    let new = format!("{}{}{}", &text[..start], insert, &text[end..]);
    let units = |at: usize| byte_to_utf16(&new, at.min(new.len()));
    Edit {
        start: byte_to_utf16(text, start),
        end: byte_to_utf16(text, end),
        select: (units(select.0), units(select.1)),
        then: then.map(|then| match then {
            ThenAt::Menu(kind, at) => Then::Menu { kind, at: units(at) },
            ThenAt::Picture => Then::Picture,
            ThenAt::Grid(at) => Then::Grid { at: units(at) },
        }),
        insert,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all() -> Menus {
        Lookup::ALL.into_iter().fold(Menus::new().pictures(true), |menus, lookup| menus.lookup(lookup, true))
    }

    fn place(text: &str, from: usize, to: usize) -> Place {
        Place { text: text.to_owned(), from, to, cell: false }
    }

    fn cell(text: &str, from: usize, to: usize) -> Place {
        Place { cell: true, ..place(text, from, to) }
    }

    fn apply(text: &str, edit: &Edit) -> String {
        let units: Vec<u16> = text.encode_utf16().collect();
        let mut out = String::from_utf16(&units[..edit.start]).unwrap();
        out.push_str(&edit.insert);
        out.push_str(&String::from_utf16(&units[edit.end..]).unwrap());
        out
    }

    fn labels(menu: Option<&Menu>) -> Vec<&str> {
        menu.unwrap().items.iter().map(|item| item.label.as_str()).collect()
    }

    fn pick(menus: &Menus, place: &Place, label: &str) -> Edit {
        let menu = menus.menu(Kind::Commands, place);
        let index = labels(menu.as_ref()).iter().position(|l| *l == label).unwrap();
        menus.pick(Kind::Commands, index, place).unwrap()
    }

    #[test]
    fn kinds_have_names() {
        for kind in [Kind::Commands, Kind::Emoji, Kind::Format].into_iter().chain(Lookup::ALL.map(Kind::Lookup)) {
            assert_eq!(kind.as_str().parse::<Kind>(), Ok(kind));
        }
        assert!("nope".parse::<Kind>().is_err());
    }

    #[test]
    fn commands_are_found_by_what_follows_the_slash() {
        let menu = all().menu(Kind::Commands, &place("intro /hea", 6, 10));
        assert_eq!(labels(menu.as_ref()), ["Heading 1", "Heading 2", "Heading 3"]);
        // Nothing the application doesn't answer.
        let none = Menus::new().menu(Kind::Commands, &place("/", 0, 1));
        assert!(!labels(none.as_ref()).iter().any(|l| ["Image", "Template", "Embed", "Link to a page"].contains(l)));
        assert_eq!(labels(Menus::new().menu(Kind::Commands, &place("/link", 0, 5)).as_ref()), ["Web link"]);
        assert_eq!(labels(all().menu(Kind::Commands, &place("/link", 0, 5)).as_ref()), ["Link to a page", "Web link"]);
        // In a cell, only what fits there, and a checkbox only if it's
        // otherwise empty.
        assert_eq!(labels(all().menu(Kind::Commands, &cell("/che", 0, 4)).as_ref()), ["Checkbox"]);
        assert!(labels(all().menu(Kind::Commands, &cell("Dune /che", 5, 9)).as_ref()).is_empty());
        assert!(labels(all().menu(Kind::Commands, &cell("/emb", 0, 4)).as_ref()).is_empty());
        assert!(all().menu(Kind::Lookup(Lookup::Link), &place("@", 0, 1)).is_none());
    }

    #[test]
    fn a_command_makes_its_block_over() {
        let text = "Intro\n/h2";
        let edit = pick(&all(), &place(text, 6, 9), "Heading 2");
        assert_eq!(apply(text, &edit), "Intro\n## ");
        assert_eq!(edit.select, (9, 9));
        let code = pick(&all(), &place("Some text /code", 10, 15), "Code block");
        assert_eq!(apply("Some text /code", &code), "Some text\n\n```\n\n```");
        assert_eq!(code.select, (15, 15), "in the fence");
    }

    #[test]
    fn a_table_opens_as_a_grid_and_others_open_their_menu() {
        let edit = pick(&all(), &place("Fruit /table", 6, 12), "Table");
        let text = apply("Fruit /table", &edit);
        assert!(text.starts_with("Fruit\n\n|  |  |  |"), "{text}");
        assert_eq!(edit.then, Some(Then::Grid { at: 7 }));
        let edit = pick(&all(), &place("Party /emo", 6, 10), "Emoji");
        assert_eq!(apply("Party /emo", &edit), "Party :");
        assert_eq!(edit.then, Some(Then::Menu { kind: Kind::Emoji, at: 6 }));
        let edit = pick(&all(), &place("/image", 0, 6), "Image");
        assert_eq!((apply("/image", &edit).as_str(), edit.then), ("", Some(Then::Picture)));
        let edit = pick(&all(), &place("Notes /templ", 6, 12), "Template");
        assert_eq!(apply("Notes /templ", &edit), "Notes @");
        assert_eq!(edit.then, Some(Then::Menu { kind: Kind::Lookup(Lookup::Template), at: 6 }));
    }

    #[test]
    fn emoji_and_shortcodes() {
        let menus = Menus::new();
        let text = "Yay :tad";
        let menu = menus.menu(Kind::Emoji, &place(text, 4, 8)).unwrap();
        assert_eq!(menu.items[0].emoji.as_deref(), Some("🎉"));
        let edit = menus.pick(Kind::Emoji, 0, &place(text, 4, 8)).unwrap();
        assert_eq!(apply(text, &edit), "Yay 🎉");
        // 🎉 is two UTF-16 units.
        assert_eq!(edit.select, (6, 6));
        let edit = menus.pick(Kind::Emoji, 0, &place("Yay :tada:", 4, 10)).unwrap();
        assert_eq!(apply("Yay :tada:", &edit), "Yay 🎉");
        assert!(menus.pick(Kind::Emoji, 0, &place("Yay :nope:", 4, 10)).is_none());
        assert!(menus.menu(Kind::Emoji, &place("Yay :ta da", 4, 10)).unwrap().items.is_empty());
    }

    #[test]
    fn lookups_put_in_links_embeds_and_templates() {
        let text = "See @pla here";
        let link = lookup_edit(Lookup::Link, &place(text, 4, 8), "[](app:7)");
        assert_eq!(apply(text, &link), "See [](app:7) here");
        assert_eq!(link.select, (13, 13));
        let embed = lookup_edit(Lookup::Embed, &place(text, 4, 8), "![](app:7)");
        assert_eq!(apply(text, &embed), "See  here\n\n![](app:7)\n\n");
        let in_cell = lookup_edit(Lookup::Embed, &cell(text, 4, 8), "![](app:7)");
        assert_eq!(apply(text, &in_cell), "See ![](app:7) here");
        let body = "## Agenda\n\n- one\n";
        let text = "Notes @age";
        let template = lookup_edit(Lookup::Template, &place(text, 6, 10), body);
        assert_eq!(apply(text, &template), "Notes\n\n## Agenda\n\n- one");
        assert_eq!(template.select, (23, 23), "at the end of the template");
        let alone = lookup_edit(Lookup::Template, &place("@", 0, 1), body);
        assert_eq!(apply("@", &alone), "## Agenda\n\n- one");
        let found = [Suggestion { label: "Plan".into(), markdown: "[](app:7)".into(), ..Suggestion::default() }];
        let menu = lookup_menu(Lookup::Link, &found);
        assert_eq!((menu.title, menu.items[0].label.as_str()), ("Link to", "Plan"));
        assert!(lookup_menu(Lookup::Template, &[]).empty.is_some());
    }

    #[test]
    fn a_cell_with_only_the_command_is_empty() {
        assert!(cell_rest_empty("/che", 0, 4));
        assert!(cell_rest_empty("  /c ", 2, 4));
        assert!(!cell_rest_empty("Dune /che", 5, 9));
        assert!(!cell_rest_empty("/che more", 0, 4));
    }

    #[test]
    fn formats_toggle_on_the_selection() {
        let menus = Menus::new();
        let text = "a word here";
        let bold = menus.shortcut('b', &place(text, 2, 6)).unwrap();
        let made = apply(text, &bold);
        assert_eq!(made, "a **word** here");
        assert_eq!(bold.select, (4, 8));
        let unbold = menus.shortcut('B', &place(&made, 4, 8)).unwrap();
        assert_eq!(apply(&made, &unbold), text);
        assert!(menus.shortcut('q', &place(text, 2, 6)).is_none());
        assert_eq!(menus.menu(Kind::Format, &cell("x", 0, 1)).unwrap().items.len(), CELL_FORMATS.len());
        let quote = menus.pick(Kind::Format, 9, &place(text, 2, 6)).unwrap();
        assert_eq!(apply(text, &quote), "> a word here");
    }
}
