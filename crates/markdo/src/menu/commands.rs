//! The editor's `/` commands (headings, lists, a table, an equation, a
//! picture…): what `/` and what's typed after it find, and what choosing
//! one does to the text it was typed in (or, in a table, the cell), as
//! plain text in and out.

use super::{
    Lookup,
    format::{LineKind, line_span, list_prefix},
};
use crate::table::NEW;

/// One of the editor's `/` commands. The editor offers [`COMMANDS`] and, in
/// a table's cells, [`CELL_COMMANDS`]; an application can give its own
/// lists instead (`super::Menus::commands`), to rename, drop or reorder
/// them.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Command {
    /// Its name in the menu.
    pub label: &'static str,
    /// Shown beside its name: what it writes, say.
    pub hint: &'static str,
    /// Other words it's found by after `/`, separated by spaces.
    pub keywords: &'static str,
    /// What it does.
    pub action: Action,
}

/// What a [`Command`] does.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Action {
    /// The line becomes plain text (`None`), or this kind of line.
    Line(Option<LineKind>),
    /// Marks around a placeholder, which is left selected to type over:
    /// `**bold text**`.
    Wrap {
        /// What goes either side.
        mark: &'static str,
        /// What goes between, selected.
        placeholder: &'static str,
    },
    /// `[link text](https://)`, its text selected.
    Link,
    /// A block of its own after the line.
    Block {
        /// The block's Markdown.
        text: &'static str,
        /// What's selected in it after (byte offsets), or where the
        /// cursor goes.
        select: (usize, usize),
    },
    /// A new table ([`crate::table::NEW`]), opened at its first cell.
    Table,
    /// `---`, with a fresh paragraph after it.
    Divider,
    /// The emoji menu, from a `:` put where the command was.
    Emoji,
    /// The application's menu for `Lookup`, from an `@` put where the
    /// command was. Only offered where the application answers it.
    Lookup(Lookup),
    /// A table's cell as a checkbox (`[ ]`); only in a cell with nothing
    /// else in it.
    Checkbox,
    /// A picture: the application asks for one (a file box, say) and
    /// hands the editor its Markdown. Only offered where it does.
    Picture,
}

const BOLD: Command = Command {
    label: "Bold",
    hint: "**text**",
    keywords: "strong",
    action: Action::Wrap { mark: "**", placeholder: "bold text" },
};
const ITALIC: Command = Command {
    label: "Italic",
    hint: "_text_",
    keywords: "emphasis em",
    action: Action::Wrap { mark: "_", placeholder: "italic text" },
};
const STRIKE: Command = Command {
    label: "Strikethrough",
    hint: "~~text~~",
    keywords: "strike delete",
    action: Action::Wrap { mark: "~~", placeholder: "struck text" },
};
const CODE: Command = Command {
    label: "Inline code",
    hint: "`code`",
    keywords: "monospace",
    action: Action::Wrap { mark: "`", placeholder: "code" },
};
const LINK: Command =
    Command { label: "Web link", hint: "[text](url)", keywords: "link url href", action: Action::Link };
const LOOKUP_LINK: Command = Command {
    label: "Link to a page",
    hint: "@",
    keywords: "page note document reference mention",
    action: Action::Lookup(Lookup::Link),
};
const LOOKUP_EMBED: Command = Command {
    label: "Embed",
    hint: "preview",
    keywords: "show preview page note document insert",
    action: Action::Lookup(Lookup::Embed),
};
const EQUATION: Command = Command {
    label: "Inline equation",
    hint: "$x$",
    keywords: "math latex formula tex",
    action: Action::Wrap { mark: "$", placeholder: "x^2" },
};
const EMOJI: Command =
    Command { label: "Emoji", hint: ":tada:", keywords: "smiley face icon symbol", action: Action::Emoji };
const TEMPLATE: Command = Command {
    label: "Template",
    hint: "from a page",
    keywords: "template copy boilerplate insert reuse",
    action: Action::Lookup(Lookup::Template),
};
const PICTURE: Command = Command {
    label: "Image",
    hint: "upload",
    keywords: "picture photo img upload screenshot figure",
    action: Action::Picture,
};

/// The `/` commands, in menu order.
pub const COMMANDS: &[Command] = &[
    Command { label: "Text", hint: "Plain paragraph", keywords: "paragraph plain normal", action: Action::Line(None) },
    Command {
        label: "Heading 1",
        hint: "#",
        keywords: "h1 title big",
        action: Action::Line(Some(LineKind::Heading(1))),
    },
    Command {
        label: "Heading 2",
        hint: "##",
        keywords: "h2 subtitle",
        action: Action::Line(Some(LineKind::Heading(2))),
    },
    Command { label: "Heading 3", hint: "###", keywords: "h3 small", action: Action::Line(Some(LineKind::Heading(3))) },
    Command {
        label: "Bulleted list",
        hint: "-",
        keywords: "ul unordered bullets",
        action: Action::Line(Some(LineKind::Bullet)),
    },
    Command {
        label: "Numbered list",
        hint: "1.",
        keywords: "ol ordered numbers",
        action: Action::Line(Some(LineKind::Numbered)),
    },
    Command {
        label: "To-do list",
        hint: "- [ ]",
        keywords: "todo task checkbox check",
        action: Action::Line(Some(LineKind::Task)),
    },
    Command { label: "Quote", hint: ">", keywords: "blockquote citation", action: Action::Line(Some(LineKind::Quote)) },
    BOLD,
    ITALIC,
    STRIKE,
    CODE,
    LOOKUP_LINK,
    LOOKUP_EMBED,
    PICTURE,
    LINK,
    EQUATION,
    EMOJI,
    Command {
        label: "Block equation",
        hint: "$$",
        keywords: "math latex formula tex display",
        action: Action::Block { text: "$$\n\n$$", select: (3, 3) },
    },
    Command {
        label: "Code block",
        hint: "```",
        keywords: "pre snippet program",
        action: Action::Block { text: "```\n\n```", select: (4, 4) },
    },
    Command { label: "Table", hint: "| a | b |", keywords: "grid columns rows sheet", action: Action::Table },
    Command { label: "Divider", hint: "---", keywords: "rule line separator hr", action: Action::Divider },
    TEMPLATE,
];

/// What `/` offers in a table's cell: what fits on one line, and a
/// checkbox (for a cell with nothing else in it).
pub const CELL_COMMANDS: &[Command] = &[
    BOLD,
    ITALIC,
    STRIKE,
    CODE,
    LOOKUP_LINK,
    LINK,
    EQUATION,
    EMOJI,
    Command { label: "Checkbox", hint: "[ ]", keywords: "todo task check done tick", action: Action::Checkbox },
];

/// The commands in `commands` that `query` (what's typed after `/`) finds,
/// best first: those whose name starts with it, then any with a word that
/// does.
pub(crate) fn find<'c>(commands: &'c [Command], query: &str) -> Vec<&'c Command> {
    let query = query.trim().to_lowercase();
    let starts = |c: &Command| c.label.to_lowercase().starts_with(&query);
    let has_word = |c: &Command| {
        let label = c.label.to_lowercase();
        label.split(' ').chain(c.keywords.split(' ')).any(|word| word.starts_with(&query))
    };
    let first = commands.iter().filter(|c| starts(c));
    first.chain(commands.iter().filter(|c| !starts(c) && has_word(c))).collect()
}

/// What a command leaves: the block's text and selection, and any blocks
/// it adds after it, with which of them (0 being the block itself) gets
/// the cursor, and where. With `grid`, that block is a table to open as
/// one, at its first cell, and `select` doesn't count.
#[derive(Clone, PartialEq, Eq, Debug)]
pub(crate) struct Applied {
    pub(crate) text: String,
    pub(crate) after: Vec<String>,
    pub(crate) focus: usize,
    pub(crate) select: (usize, usize),
    pub(crate) grid: bool,
}

/// `/command` typed in a block: `text` with the `/` at `slash` and the
/// cursor at `caret` (the query between), then the command.
pub(crate) fn apply_slash(text: &str, slash: usize, caret: usize, command: &Command) -> Applied {
    let caret = caret.clamp(slash, text.len());
    let rest = format!("{}{}", &text[..slash], &text[caret..]);
    apply_at(&rest, slash, command)
}

fn apply_at(text: &str, at: usize, command: &Command) -> Applied {
    let here = |text: String, select| Applied { text, after: Vec::new(), focus: 0, select, grid: false };
    match command.action {
        Action::Line(kind) => {
            let (text, caret) = set_line(text, at, kind);
            here(text, (caret, caret))
        }
        Action::Wrap { mark, placeholder } => {
            let text = format!("{}{mark}{placeholder}{mark}{}", &text[..at], &text[at..]);
            let start = at + mark.len();
            here(text, (start, start + placeholder.len()))
        }
        Action::Link => {
            let text = format!("{}[link text](https://){}", &text[..at], &text[at..]);
            here(text, (at + 1, at + 1 + "link text".len()))
        }
        // The `:` the picker searches after; the editor opens it.
        Action::Emoji => {
            let text = format!("{}:{}", &text[..at], &text[at..]);
            here(text, (at + 1, at + 1))
        }
        // Likewise the `@` the application's menus search after.
        Action::Lookup(_) => {
            let text = format!("{}@{}", &text[..at], &text[at..]);
            here(text, (at + 1, at + 1))
        }
        // Only offered in an empty cell (`find_in_cell`), which it fills.
        Action::Checkbox => here("[ ]".to_owned(), (3, 3)),
        // The command goes; the picture comes once it's uploaded.
        Action::Picture => here(text.to_owned(), (at, at)),
        Action::Block { text: block, select } => blocks_after_line(text, at, vec![block.to_owned()], 0, select),
        Action::Table => Applied { grid: true, ..blocks_after_line(text, at, vec![NEW.to_owned()], 0, (0, 0)) },
        // With a fresh paragraph after it to go on in.
        Action::Divider => blocks_after_line(text, at, vec!["---".to_owned(), String::new()], 1, (0, 0)),
    }
}

/// `blocks` after the line of `text` holding `at` (in its place, if it's
/// left empty), each a paragraph of its own, with the cursor in
/// `blocks[focus]` at `select`. The lines after it stay after them: the
/// editor hands a command every line up to a blank one, which can take in
/// the next heading and its section, and the blocks belong where the
/// command was typed.
pub(crate) fn blocks_after_line(
    text: &str,
    at: usize,
    blocks: Vec<String>,
    focus: usize,
    select: (usize, usize),
) -> Applied {
    let (from, to) = line_span(text, at, at);
    let kept = if text[from..to].trim().is_empty() { &text[..from] } else { &text[..to] };
    let kept = kept.trim_end();
    let rest = text[to..].trim_start_matches(['\n', '\r']);
    let before = usize::from(!kept.is_empty());
    let mut all = std::iter::once(kept.to_owned())
        .filter(|kept| !kept.is_empty())
        .chain(blocks)
        .chain(std::iter::once(rest.to_owned()).filter(|rest| !rest.trim().is_empty()));
    let first = all.next().unwrap_or_default();
    Applied { text: first, after: all.collect(), focus: focus + before, select, grid: false }
}

/// The line holding `at` made plain (`None`) or this kind, whatever it
/// was; and where the cursor goes (the line's end).
fn set_line(text: &str, at: usize, kind: Option<LineKind>) -> (String, usize) {
    let (from, to) = line_span(text, at, at);
    let line = &text[from..to];
    let indent = line.len() - line.trim_start().len();
    let body = &line[indent..];
    let hashes = body.len() - body.trim_start_matches('#').len();
    let marker = if (1..=6).contains(&hashes) && body[hashes..].starts_with(' ') {
        hashes + 1
    } else if let Some(len) = list_prefix(body) {
        len
    } else if body.starts_with("> ") {
        2
    } else {
        usize::from(body.starts_with('>'))
    };
    let prefix = kind.map(LineKind::prefix).unwrap_or_default();
    let new_line = format!("{}{prefix}{}", &line[..indent], &body[marker..]);
    let caret = from + new_line.len();
    (format!("{}{new_line}{}", &text[..from], &text[to..]), caret)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slash_finds_commands() {
        let names = |q| find(COMMANDS, q).iter().map(|c| c.label).collect::<Vec<_>>();
        assert_eq!(names("head"), ["Heading 1", "Heading 2", "Heading 3"]);
        assert_eq!(names("math")[..2], ["Inline equation", "Block equation"]);
        assert_eq!(names("tab"), ["Table"]);
        assert_eq!(names("link"), ["Link to a page", "Web link"]);
        assert_eq!(names("HEAD").len(), 3);
        assert_eq!(names("").len(), COMMANDS.len());
        assert!(names("zzz").is_empty());
    }

    #[test]
    fn cells_only_get_what_fits_on_a_line() {
        let names = |q| find(CELL_COMMANDS, q).iter().map(|c| c.label).collect::<Vec<_>>();
        assert!(names("").iter().all(|label| !label.starts_with("Heading") && *label != "Table"));
        assert_eq!(names("check"), ["Checkbox"]);
        assert_eq!(names("emo"), names("emoji"));
        assert!(names("emb").is_empty());
    }

    fn command(label: &str) -> &'static Command {
        COMMANDS.iter().chain(CELL_COMMANDS).find(|c| c.label == label).unwrap()
    }

    #[test]
    fn emoji_leaves_a_colon_to_search_after() {
        let a = apply_slash("Great /emoji", 6, 12, command("Emoji"));
        assert_eq!((a.text.as_str(), a.select), ("Great :", (7, 7)));
        let a = apply_slash("/check", 0, 6, command("Checkbox"));
        assert_eq!(a.text, "[ ]");
        let a = apply_slash("See /link", 4, 9, command("Link to a page"));
        assert_eq!((a.text.as_str(), a.select), ("See @", (5, 5)));
    }

    #[test]
    fn slash_commands_change_the_line() {
        let a = apply_slash("- old /h2", 6, 9, command("Heading 2"));
        assert_eq!((a.text.as_str(), a.select), ("## old ", (7, 7)));
        let a = apply_slash("note /todo", 5, 10, command("To-do list"));
        assert_eq!(a.text, "- [ ] note ");
        let a = apply_slash("# big /text", 6, 11, command("Text"));
        assert_eq!(a.text, "big ");
    }

    #[test]
    fn slash_commands_insert_marks_and_blocks() {
        let a = apply_slash("area /eq", 5, 8, command("Inline equation"));
        assert_eq!((a.text.as_str(), &a.text[a.select.0..a.select.1]), ("area $x^2$", "x^2"));
        let a = apply_slash("/table", 0, 6, command("Table"));
        assert_eq!((a.text.as_str(), a.after.len(), a.grid), (NEW, 0, true));
        let a = apply_slash("Sizes: /tab", 7, 11, command("Table"));
        assert_eq!(
            (a.text.as_str(), a.after.as_slice(), a.focus, a.grid),
            ("Sizes:", [NEW.to_owned()].as_slice(), 1, true)
        );
        // In a block with something in it, a block goes after.
        let a = apply_slash("text /code", 5, 10, command("Code block"));
        assert_eq!((a.text.as_str(), a.after.as_slice(), a.focus), ("text", ["```\n\n```".to_owned()].as_slice(), 1));
        let a = apply_slash("/div", 0, 4, command("Divider"));
        assert_eq!((a.text.as_str(), a.after.len(), a.focus), ("---", 1, 1));
    }

    #[test]
    fn blocks_go_after_the_line_typed_on_not_the_next_section() {
        // No blank lines, so the editor hands over both sections.
        let text = "## One\nnotes /table\n## Two\nmore";
        let a = apply_slash(text, 6 + 1 + 6, 6 + 1 + 12, command("Table"));
        assert_eq!(
            (a.text.as_str(), a.after.as_slice(), a.focus, a.grid),
            ("## One\nnotes", [NEW.to_owned(), "## Two\nmore".to_owned()].as_slice(), 1, true)
        );
        // On a line of its own, the table takes that line's place.
        let text = "## One\n/table\n## Two";
        let a = apply_slash(text, 7, 13, command("Table"));
        assert_eq!(
            (a.text.as_str(), a.after.as_slice(), a.focus),
            ("## One", [NEW.to_owned(), "## Two".to_owned()].as_slice(), 1)
        );
        // A divider keeps its fresh paragraph to go on in, before the rest.
        let a = apply_slash("a /div\nb", 2, 6, command("Divider"));
        assert_eq!(
            (a.text.as_str(), a.after.as_slice(), a.focus),
            ("a", ["---".to_owned(), String::new(), "b".to_owned()].as_slice(), 2)
        );
    }
}
