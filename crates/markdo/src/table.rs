//! A GFM table as a grid of cells: read from Markdown, changed by an
//! editor's grid (`TableOp`: a row added, a column sorted…), and written
//! back as plain Markdown, `| a | b |` a row.
//!
//! A cell's text is its inline Markdown (`**bold**` stays as typed), with
//! the `\|` a cell needs for a literal `|` taken off here and put back on
//! the way out. A line break in a cell is `<br>`, as GFM has it, and the
//! one piece of raw HTML the renderer lets through.
//!
//! A cell that's just `[ ]` or `[x]` is a checkbox (`Check`). Sorting a
//! column (`Table::sort`) reorders the rows in the Markdown itself, so a
//! sorted table reads sorted everywhere.
//!
//! **Column widths** are the dashes under the header: a column with
//! `-----------` (11) is 11ch wide. The counts are widths only when they
//! say something: in a table of several columns, if they aren't all the
//! same; in a table of one, if it isn't the plain `---`. So `---`
//! everywhere and the even `|------|------|` people type both lay out on
//! their own, and `Table::to_markdown` writes widths so they read back as
//! widths.
//!
//! ```
//! use markdo::table::{self, Cell, Edit, Outcome, TableOp};
//!
//! let src = "| Name | Age |\n| --- | --- |\n| Bo | 30 |\n| Ann | 4 |";
//! let sorted = table::edit(src, Edit::Op(TableOp::SortAscending), Cell { row: 1, col: 0 });
//! let Some(Outcome::Changed { markdown, cell }) = sorted else { unreachable!() };
//! assert_eq!(markdown, "| Name | Age |\n| --- | --- |\n| Ann | 4 |\n| Bo | 30 |");
//! assert_eq!(cell, Cell { row: 0, col: 0 });
//! ```

use std::{cmp::Ordering, error::Error, fmt, str::FromStr};

use pulldown_cmark::{Event, Parser};

/// What an editor inserts as a new table: three columns, a header and two
/// rows, all empty.
pub const NEW: &str = "|  |  |  |\n| --- | --- | --- |\n|  |  |  |\n|  |  |  |";

/// The narrowest a column with a width gets, in ch.
pub const MIN_WIDTH: usize = 4;

/// The width of a column added to a table whose columns have widths.
pub const NEW_WIDTH: usize = 12;

/// How a column's text lines up, from its `---` under the header.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Align {
    /// `---`: as the reader's default.
    None,
    /// `:---`
    Left,
    /// `:---:`
    Center,
    /// `---:`
    Right,
}

impl Align {
    fn parse(cell: &str) -> Option<Align> {
        let dashes = cell.trim_start_matches(':').trim_end_matches(':');
        if dashes.is_empty() || !dashes.chars().all(|c| c == '-') {
            return None;
        }
        Some(match (cell.starts_with(':'), cell.ends_with(':')) {
            (true, true) => Align::Center,
            (true, false) => Align::Left,
            (false, true) => Align::Right,
            (false, false) => Align::None,
        })
    }

    /// Its delimiter cell, with `dashes` dashes.
    fn marks(self, dashes: usize) -> String {
        let dashes = "-".repeat(dashes);
        match self {
            Align::None => dashes,
            Align::Left => format!(":{dashes}"),
            Align::Center => format!(":{dashes}:"),
            Align::Right => format!("{dashes}:"),
        }
    }
}

/// A checkbox cell: `[ ]` or `[x]` (or `[X]`), and nothing else.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum Check {
    /// `[ ]`
    Unchecked,
    /// `[x]`
    Checked,
}

impl Check {
    /// The cell's checkbox, if it's one.
    #[must_use]
    pub fn of(cell: &str) -> Option<Check> {
        match cell.trim() {
            "[ ]" => Some(Check::Unchecked),
            "[x]" | "[X]" => Some(Check::Checked),
            _ => None,
        }
    }

    /// Its Markdown.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Check::Unchecked => "[ ]",
            Check::Checked => "[x]",
        }
    }
}

/// Which way a column sorts.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Order {
    /// Smallest first.
    Ascending,
    /// Largest first.
    Descending,
}

/// The column widths (in ch) of the table `text` starts with, if its
/// delimiter row gives them (see the top).
#[must_use]
pub fn widths_in(text: &str) -> Option<Vec<usize>> {
    let delimiter = cells(text.lines().nth(1)?)?;
    let mut dashes = Vec::with_capacity(delimiter.len());
    for cell in &delimiter {
        Align::parse(cell)?;
        dashes.push(cell.trim_matches(':').len());
    }
    are_widths(&dashes).then_some(dashes)
}

/// Whether a delimiter row's dash counts are widths (see the top).
fn are_widths(dashes: &[usize]) -> bool {
    match dashes {
        [] => false,
        [one] => *one != 3,
        [first, rest @ ..] => rest.iter().any(|n| n != first),
    }
}

/// `widths` as dash counts that read back as widths: at least
/// `MIN_WIDTH`, and not all the same (the last one more if they were).
fn fit_widths(widths: &[usize]) -> Vec<usize> {
    let mut out: Vec<usize> = widths.iter().map(|w| (*w).max(MIN_WIDTH)).collect();
    if !are_widths(&out)
        && let Some(last) = out.last_mut()
    {
        *last += 1;
    }
    out
}

/// A table: a header row, then its body, every row one cell a column.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Table {
    align: Vec<Align>,
    widths: Option<Vec<usize>>,
    rows: Vec<Vec<String>>,
}

/// Widths given for a different number of columns than the table has
/// (`Table::set_widths`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct ColumnCountMismatch {
    /// The table's columns.
    pub columns: usize,
    /// The widths given.
    pub widths: usize,
}

impl fmt::Display for ColumnCountMismatch {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} widths given for a table of {} columns", self.widths, self.columns)
    }
}

impl Error for ColumnCountMismatch {}

impl Table {
    /// `text` as a table, if it's one: a header row, the `---` row under it
    /// with as many cells, then any rows. Rows short of cells get empty
    /// ones; cells past the header's are dropped, as renderers drop them.
    #[must_use]
    pub fn parse(text: &str) -> Option<Table> {
        let mut lines = text.lines();
        let header = cells(lines.next()?)?;
        let align = cells(lines.next()?)?.iter().map(|cell| Align::parse(cell)).collect::<Option<Vec<_>>>()?;
        if header.is_empty() || header.len() != align.len() {
            return None;
        }
        let columns = align.len();
        let mut rows = vec![header];
        for line in lines {
            let mut row = cells(line)?;
            row.resize(columns, String::new());
            rows.push(row);
        }
        Some(Table { align, widths: widths_in(text), rows })
    }

    /// The table as Markdown, `| a | b |` a row.
    #[must_use]
    pub fn to_markdown(&self) -> String {
        let line = |cells: &mut dyn Iterator<Item = String>| format!("| {} |", cells.collect::<Vec<_>>().join(" | "));
        let dashes = match &self.widths {
            Some(widths) => fit_widths(widths),
            None => vec![3; self.column_count()],
        };
        let mut lines = Vec::with_capacity(self.rows.len() + 1);
        for (i, row) in self.rows.iter().enumerate() {
            lines.push(line(&mut row.iter().map(|cell| escape(cell))));
            if i == 0 {
                lines.push(line(&mut self.align.iter().zip(&dashes).map(|(align, n)| align.marks(*n))));
            }
        }
        lines.join("\n")
    }

    /// Each column's alignment.
    #[must_use]
    pub fn align(&self) -> &[Align] {
        &self.align
    }

    /// Each column's width in ch, if the table has widths; without, it lays
    /// out on its own.
    #[must_use]
    pub fn widths(&self) -> Option<&[usize]> {
        self.widths.as_deref()
    }

    /// Sets a width for every column, or none.
    ///
    /// # Errors
    ///
    /// If `widths` isn't one for each column.
    pub fn set_widths(&mut self, widths: Option<Vec<usize>>) -> Result<(), ColumnCountMismatch> {
        if let Some(given) = &widths
            && given.len() != self.column_count()
        {
            return Err(ColumnCountMismatch { columns: self.column_count(), widths: given.len() });
        }
        self.widths = widths;
        Ok(())
    }

    /// The header row, then the body.
    #[must_use]
    pub fn rows(&self) -> &[Vec<String>] {
        &self.rows
    }

    /// The text of the cell at `row`, `col` (the header is row 0), to
    /// change.
    pub fn cell_mut(&mut self, row: usize, col: usize) -> Option<&mut String> {
        self.rows.get_mut(row)?.get_mut(col)
    }

    /// How many columns.
    #[must_use]
    pub fn column_count(&self) -> usize {
        self.align.len()
    }

    /// Nothing left: the last row or column deleted.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.rows.is_empty() || self.align.is_empty()
    }

    /// An empty row at `at`; at 0 it's the new header, the old one moving
    /// down into the body. In the body, a checkbox column's cell starts as
    /// an empty box.
    pub fn insert_row(&mut self, at: usize) {
        let at = at.min(self.rows.len());
        let row = (0..self.column_count())
            .map(|col| {
                if at > 0 && self.is_checkbox_column(col) {
                    Check::Unchecked.as_str().to_owned()
                } else {
                    String::new()
                }
            })
            .collect();
        self.rows.insert(at, row);
    }

    /// Every body cell in `col` is a checkbox, and there's at least one.
    #[must_use]
    pub fn is_checkbox_column(&self, col: usize) -> bool {
        self.rows.len() > 1
            && self.rows.iter().skip(1).all(|row| row.get(col).is_some_and(|cell| Check::of(cell).is_some()))
    }

    /// Turns column `col`'s body into checkboxes: empty cells become empty
    /// boxes, and yes-or-no words ticked or not. Other text stays, rather
    /// than be lost.
    pub fn checkbox_column(&mut self, col: usize) {
        for cell in self.rows.iter_mut().skip(1).filter_map(|row| row.get_mut(col)) {
            let check = match cell.trim().to_lowercase().as_str() {
                "" | "no" | "n" | "false" | "0" | "-" => Check::Unchecked,
                "x" | "yes" | "y" | "true" | "1" | "done" | "✓" | "✔" | "✅" => Check::Checked,
                _ => continue,
            };
            check.as_str().clone_into(cell);
        }
    }

    /// Sorts the body by column `col`: numbers by value, then text in
    /// natural order (so "2" before "10"), ignoring case and formatting;
    /// unticked boxes before ticked ones. Empty cells stay at the bottom
    /// either way, and rows that tie keep their order.
    pub fn sort(&mut self, col: usize, order: Order) {
        if col >= self.column_count() || self.rows.len() < 3 {
            return;
        }
        let mut body: Vec<(SortKey, Vec<String>)> =
            self.rows.drain(1..).map(|row| (SortKey::of(row.get(col).map_or("", String::as_str)), row)).collect();
        body.sort_by(|(a, _), (b, _)| match (a, b) {
            (SortKey::Empty, SortKey::Empty) => Ordering::Equal,
            (SortKey::Empty, _) => Ordering::Greater,
            (_, SortKey::Empty) => Ordering::Less,
            _ if order == Order::Descending => b.cmp(a),
            _ => a.cmp(b),
        });
        self.rows.extend(body.into_iter().map(|(_, row)| row));
    }

    /// Moves body row `from` to sit at `to` (both counting the header as
    /// 0), the rows between shifting over. The header stays put: `false`
    /// if either is the header or past the end, or they're the same.
    pub fn move_row(&mut self, from: usize, to: usize) -> bool {
        let last = self.rows.len().saturating_sub(1);
        if from == 0 || to == 0 || from > last || to > last || from == to {
            return false;
        }
        let row = self.rows.remove(from);
        self.rows.insert(to, row);
        true
    }

    /// Deletes row `at`. Deleting the header makes the next row the header.
    pub fn delete_row(&mut self, at: usize) {
        if at < self.rows.len() {
            self.rows.remove(at);
        }
    }

    /// An empty column at `at`.
    pub fn insert_col(&mut self, at: usize) {
        let at = at.min(self.column_count());
        self.align.insert(at, Align::None);
        if let Some(widths) = &mut self.widths {
            widths.insert(at.min(widths.len()), NEW_WIDTH);
        }
        for row in &mut self.rows {
            row.insert(at, String::new());
        }
    }

    /// Deletes column `at`.
    pub fn delete_col(&mut self, at: usize) {
        if at >= self.column_count() {
            return;
        }
        self.align.remove(at);
        if let Some(widths) = &mut self.widths
            && at < widths.len()
        {
            widths.remove(at);
        }
        for row in &mut self.rows {
            row.remove(at);
        }
    }

    /// What `op` does to the table, from the cell `at`, and the cell to go
    /// to after; `None` for the ops that aren't changes to the grid
    /// (`TableOp::AsMarkdown`, `TableOp::DeleteTable`).
    pub fn apply(&mut self, op: TableOp, at: Cell) -> Option<Cell> {
        let Cell { row, col } = at;
        let (row, col) = match op {
            TableOp::SortAscending | TableOp::SortDescending => {
                let order = if op == TableOp::SortAscending { Order::Ascending } else { Order::Descending };
                self.sort(col, order);
                (0, col)
            }
            TableOp::MoveRowUp if row > 1 && self.move_row(row, row - 1) => (row - 1, col),
            TableOp::MoveRowDown if row > 0 && self.move_row(row, row + 1) => (row + 1, col),
            TableOp::MoveRowUp | TableOp::MoveRowDown => (row, col),
            TableOp::Checkboxes => {
                self.checkbox_column(col);
                (row, col)
            }
            TableOp::RowAbove => {
                self.insert_row(row);
                (row, col)
            }
            TableOp::RowBelow => {
                self.insert_row(row + 1);
                (row + 1, col)
            }
            TableOp::ColumnLeft => {
                self.insert_col(col);
                (row, col)
            }
            TableOp::ColumnRight => {
                self.insert_col(col + 1);
                (row, col + 1)
            }
            TableOp::DeleteRow => {
                self.delete_row(row);
                (row.min(self.rows.len().saturating_sub(1)), col)
            }
            TableOp::DeleteColumn => {
                self.delete_col(col);
                (row, col.min(self.column_count().saturating_sub(1)))
            }
            TableOp::AsMarkdown | TableOp::DeleteTable => return None,
        };
        Some(Cell { row, col })
    }
}

/// What a cell sorts by. Variants in the order kinds sort in.
#[derive(PartialEq, Eq, PartialOrd, Ord, Debug)]
enum SortKey {
    Check(Check),
    /// The value, as bits that order the same way (see `ordered`).
    Number(u64),
    /// The cell's text as it reads, lowercased, in runs of digits and not.
    Text(Vec<Run>),
    Empty,
}

#[derive(PartialEq, Eq, PartialOrd, Ord, Debug)]
enum Run {
    /// Digits, by value: without leading zeros, shorter is smaller.
    Digits(usize, String),
    Other(String),
}

impl SortKey {
    fn of(cell: &str) -> SortKey {
        if let Some(check) = Check::of(cell) {
            return SortKey::Check(check);
        }
        let text = plain(cell);
        let text = text.trim();
        if text.is_empty() {
            return SortKey::Empty;
        }
        if let Some(number) = number(text) {
            return SortKey::Number(ordered(number));
        }
        SortKey::Text(runs(&text.to_lowercase()))
    }
}

/// A cell's text as it reads: Markdown's marks gone, a link's words kept.
fn plain(cell: &str) -> String {
    Parser::new(cell)
        .filter_map(|event| match event {
            Event::Text(text) | Event::Code(text) => Some(text),
            _ => None,
        })
        .fold(String::new(), |mut out, text| {
            out.push_str(&text);
            out
        })
}

/// A number, allowing a currency sign before it, a % after, and commas
/// between thousands: "$1,200", "-3.5", "40%".
fn number(text: &str) -> Option<f64> {
    let text = text.trim_start_matches(['$', '€', '£', '¥']).trim_end_matches('%').replace(',', "");
    let text = text.trim();
    let digits = text.strip_prefix(['-', '+']).unwrap_or(text);
    // Not "inf", "nan" or "1e5", which `parse` takes but nobody means.
    if digits.is_empty() || !digits.chars().all(|c| c.is_ascii_digit() || c == '.') {
        return None;
    }
    text.parse::<f64>().ok().filter(|n| n.is_finite())
}

/// `n` as bits that sort as the numbers do.
fn ordered(n: f64) -> u64 {
    let bits = n.to_bits();
    if n.is_sign_negative() { !bits } else { bits | (1 << 63) }
}

fn runs(text: &str) -> Vec<Run> {
    let mut runs = Vec::new();
    let mut chars = text.chars().peekable();
    while let Some(&c) = chars.peek() {
        let digit = c.is_ascii_digit();
        let mut run = String::new();
        while let Some(c) = chars.next_if(|c| c.is_ascii_digit() == digit) {
            run.push(c);
        }
        runs.push(if digit {
            let value = run.trim_start_matches('0').to_owned();
            Run::Digits(value.len(), value)
        } else {
            Run::Other(run)
        });
    }
    runs
}

/// A row's cells, or `None` if it isn't a row (doesn't start with `|`).
fn cells(line: &str) -> Option<Vec<String>> {
    let line = line.trim().strip_prefix('|')?;
    let mut cells = Vec::new();
    let mut cell = String::new();
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            // `\|` is a `|` in the cell; any other `\` is the cell's own.
            '\\' => cell.push(if chars.next_if_eq(&'|').is_some() { '|' } else { '\\' }),
            '|' => {
                cells.push(cell.trim().to_owned());
                cell.clear();
            }
            _ => cell.push(c),
        }
    }
    // The last cell, when the row doesn't end with a `|`.
    if !cell.trim().is_empty() {
        cells.push(cell.trim().to_owned());
    }
    Some(cells)
}

fn escape(cell: &str) -> String {
    cell.replace('|', "\\|")
}

/// A change from a table's menu.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum TableOp {
    /// Sort the body by the column, smallest first.
    SortAscending,
    /// Sort the body by the column, largest first.
    SortDescending,
    /// An empty row above.
    RowAbove,
    /// An empty row below.
    RowBelow,
    /// An empty column to the left.
    ColumnLeft,
    /// An empty column to the right.
    ColumnRight,
    /// Swap the row with the one above (not the header).
    MoveRowUp,
    /// Swap the row with the one below.
    MoveRowDown,
    /// The column's cells as checkboxes (`Table::checkbox_column`).
    Checkboxes,
    /// Delete the row.
    DeleteRow,
    /// Delete the column.
    DeleteColumn,
    /// Show the table's Markdown to edit: the editor's to do, not a change.
    AsMarkdown,
    /// Delete the whole table.
    DeleteTable,
}

impl TableOp {
    /// Every op, in menu order.
    pub const ALL: [TableOp; 13] = [
        TableOp::SortAscending,
        TableOp::SortDescending,
        TableOp::RowAbove,
        TableOp::RowBelow,
        TableOp::ColumnLeft,
        TableOp::ColumnRight,
        TableOp::MoveRowUp,
        TableOp::MoveRowDown,
        TableOp::Checkboxes,
        TableOp::DeleteRow,
        TableOp::DeleteColumn,
        TableOp::AsMarkdown,
        TableOp::DeleteTable,
    ];

    /// Its name between an editor's script and Rust (`sort_ascending`);
    /// `FromStr` reads it back.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            TableOp::SortAscending => "sort_ascending",
            TableOp::SortDescending => "sort_descending",
            TableOp::RowAbove => "row_above",
            TableOp::RowBelow => "row_below",
            TableOp::ColumnLeft => "column_left",
            TableOp::ColumnRight => "column_right",
            TableOp::MoveRowUp => "move_row_up",
            TableOp::MoveRowDown => "move_row_down",
            TableOp::Checkboxes => "checkboxes",
            TableOp::DeleteRow => "delete_row",
            TableOp::DeleteColumn => "delete_column",
            TableOp::AsMarkdown => "as_markdown",
            TableOp::DeleteTable => "delete_table",
        }
    }

    /// Its menu label.
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            TableOp::SortAscending => "Sort ascending",
            TableOp::SortDescending => "Sort descending",
            TableOp::RowAbove => "Add row above",
            TableOp::RowBelow => "Add row below",
            TableOp::ColumnLeft => "Add column left",
            TableOp::ColumnRight => "Add column right",
            TableOp::MoveRowUp => "Move row up",
            TableOp::MoveRowDown => "Move row down",
            TableOp::Checkboxes => "Checkbox column",
            TableOp::DeleteRow => "Delete row",
            TableOp::DeleteColumn => "Delete column",
            TableOp::AsMarkdown => "Edit as Markdown",
            TableOp::DeleteTable => "Delete table",
        }
    }
}

impl fmt::Display for TableOp {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// A name that isn't a `TableOp`'s.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct UnknownTableOp(pub String);

impl fmt::Display for UnknownTableOp {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "no table op is called {:?}", self.0)
    }
}

impl Error for UnknownTableOp {}

impl FromStr for TableOp {
    type Err = UnknownTableOp;

    fn from_str(name: &str) -> Result<TableOp, UnknownTableOp> {
        TableOp::ALL.into_iter().find(|op| op.as_str() == name).ok_or_else(|| UnknownTableOp(name.to_owned()))
    }
}

/// A cell, by row (the header is 0) and column.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Cell {
    /// The row; the header is 0.
    pub row: usize,
    /// The column.
    pub col: usize,
}

/// A change to a table's Markdown (`edit`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Edit {
    /// An op from its menu.
    Op(TableOp),
    /// The row dragged to row `to`.
    MoveRow {
        /// Where it goes; the header is 0, and stays put.
        to: usize,
    },
}

/// What `edit` made of a table.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Outcome {
    /// Its new Markdown, and the cell to go to.
    Changed {
        /// The table, rewritten.
        markdown: String,
        /// Where the cursor goes.
        cell: Cell,
    },
    /// It's gone: deleted, or its last row or column was.
    Removed,
}

/// Table `src` changed by `edit` from the cell `at`. `None` if `src` isn't
/// a table, or the edit does nothing to it.
#[must_use]
pub fn edit(src: &str, edit: Edit, at: Cell) -> Option<Outcome> {
    let mut table = Table::parse(src)?;
    let cell = match edit {
        Edit::MoveRow { to } => table.move_row(at.row, to).then_some(Cell { row: to, col: at.col })?,
        Edit::Op(TableOp::DeleteTable) => return Some(Outcome::Removed),
        Edit::Op(op) => table.apply(op, at)?,
    };
    if table.is_empty() {
        return Some(Outcome::Removed);
    }
    Some(Outcome::Changed { markdown: table.to_markdown(), cell })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::to_html;

    fn at(row: usize, col: usize) -> Cell {
        Cell { row, col }
    }

    fn column(table: &Table, col: usize) -> Vec<&str> {
        table.rows().iter().skip(1).map(|row| row[col].as_str()).collect()
    }

    #[test]
    fn tables_read_and_write_back() {
        let text = "| Name | Age |\n| :--- | ---: |\n| Ann | 3 |\n| Bo |  |";
        let table = Table::parse(text).unwrap();
        assert_eq!(table.align(), [Align::Left, Align::Right]);
        assert_eq!(table.rows(), [["Name", "Age"], ["Ann", "3"], ["Bo", ""]]);
        assert_eq!(table.to_markdown(), text);
        assert_eq!(Table::parse(&table.to_markdown()), Some(table));
    }

    #[test]
    fn rows_are_evened_out_and_odd_ones_kept_as_text() {
        let table = Table::parse("|a|b|\n|-|-|\n| 1\n| 1 | 2 | 3 |").unwrap();
        assert_eq!(table.rows(), [["a", "b"], ["1", ""], ["1", "2"]]);
        // Not tables: no `---` row, one that doesn't match the header, a
        // row without its `|`.
        assert_eq!(Table::parse("| a | b |"), None);
        assert_eq!(Table::parse("| a | b |\n| --- |"), None);
        assert_eq!(Table::parse("| a |\n| x |"), None);
        assert_eq!(Table::parse("| a |\n| --- |\nplain"), None);
    }

    #[test]
    fn pipes_in_cells_are_escaped() {
        let mut table = Table::parse("| a \\| b | c |\n| --- | --- |").unwrap();
        assert_eq!(table.rows()[0][0], "a | b");
        *table.cell_mut(0, 1).unwrap() = "x|y".into();
        assert_eq!(table.to_markdown(), "| a \\| b | x\\|y |\n| --- | --- |");
        assert_eq!(table.cell_mut(5, 0), None);
    }

    #[test]
    fn the_new_table_renders_as_one() {
        let table = Table::parse(NEW).unwrap();
        assert_eq!((table.rows().len(), table.column_count()), (3, 3));
        assert_eq!(table.to_markdown(), NEW);
        assert!(to_html(NEW).contains("<table>"));
    }

    #[test]
    fn rows_and_columns_come_and_go() {
        let mut table = Table::parse("| a | b |\n| --- | :-: |\n| 1 | 2 |").unwrap();
        assert_eq!(table.apply(TableOp::RowBelow, at(0, 1)), Some(at(1, 1)));
        assert_eq!(table.rows(), [["a", "b"], ["", ""], ["1", "2"]]);
        assert_eq!(table.apply(TableOp::ColumnLeft, at(2, 1)), Some(at(2, 1)));
        assert_eq!(table.align(), [Align::None, Align::None, Align::Center]);
        assert_eq!(table.rows()[2], ["1", "", "2"]);
        assert_eq!(table.apply(TableOp::DeleteColumn, at(2, 2)), Some(at(2, 1)));
        assert_eq!(table.rows()[2], ["1", ""]);
        // The header deleted: the next row takes its place.
        assert_eq!(table.apply(TableOp::DeleteRow, at(0, 0)), Some(at(0, 0)));
        assert_eq!(table.rows(), [["", ""], ["1", ""]]);
        assert_eq!(table.apply(TableOp::DeleteRow, at(1, 0)), Some(at(0, 0)));
        assert_eq!(table.apply(TableOp::DeleteRow, at(0, 0)), Some(at(0, 0)));
        assert!(table.is_empty());
        assert_eq!(table.apply(TableOp::AsMarkdown, at(0, 0)), None);
    }

    #[test]
    fn columns_sort_by_what_they_hold() {
        let mut table = Table::parse(
            "| Title | Pages | Read |\n| --- | --- | --- |\n| **dune** | 412 | [x] |\n| Book 10 | 1,024 | [ ] |\n|  | 9 | [ ] |\n| [Arc](https://a.b) | -3 | [x] |\n| Book 2 |  | [ ] |",
        )
        .unwrap();
        table.sort(0, Order::Ascending);
        // Formatting and link addresses don't count, numbers in text go
        // by value, and empty stays last.
        assert_eq!(column(&table, 0), ["[Arc](https://a.b)", "Book 2", "Book 10", "**dune**", ""]);
        table.sort(0, Order::Descending);
        assert_eq!(column(&table, 0), ["**dune**", "Book 10", "Book 2", "[Arc](https://a.b)", ""]);
        table.sort(1, Order::Ascending);
        assert_eq!(column(&table, 1), ["-3", "9", "412", "1,024", ""]);
        table.sort(1, Order::Descending);
        assert_eq!(column(&table, 1), ["1,024", "412", "9", "-3", ""]);
        // Unticked first; ties keep the order they had.
        table.sort(2, Order::Ascending);
        assert_eq!(column(&table, 2), ["[ ]", "[ ]", "[ ]", "[x]", "[x]"]);
        assert_eq!(column(&table, 1), ["1,024", "9", "", "412", "-3"]);
        // The header never moves.
        assert_eq!(table.rows()[0], ["Title", "Pages", "Read"]);
    }

    #[test]
    fn numbers_are_only_plain_ones() {
        assert_eq!(number("$1,200"), Some(1200.0));
        assert_eq!(number("40%"), Some(40.0));
        assert_eq!(number("-3.5"), Some(-3.5));
        assert_eq!(number("inf"), None);
        assert_eq!(number("1e5"), None);
        assert_eq!(number("2024-03-01"), None);
    }

    #[test]
    fn checkboxes_tick_and_fill_new_rows() {
        let mut table = Table::parse("| Book | Read |\n| --- | --- |\n| A | yes |\n| B |  |\n| C | maybe |").unwrap();
        assert!(!table.is_checkbox_column(1));
        table.checkbox_column(1);
        // What isn't yes or no is kept.
        assert_eq!(column(&table, 1), ["[x]", "[ ]", "maybe"]);
        *table.cell_mut(3, 1).unwrap() = "[ ]".into();
        assert!(table.is_checkbox_column(1));
        // A new row gets a box in the checkbox column, but not a new header.
        table.insert_row(4);
        assert_eq!(table.rows()[4], ["", "[ ]"]);
        table.insert_row(0);
        assert_eq!(table.rows()[0], ["", ""]);
    }

    #[test]
    fn widths_are_the_dashes_when_they_differ() {
        // Plain and even dashes lay out on their own.
        assert_eq!(widths_in("| a | b |\n| --- | --- |"), None);
        assert_eq!(widths_in("| a | b |\n|------|------|"), None);
        assert_eq!(widths_in("| a |\n| --- |"), None);
        assert_eq!(widths_in("| a |\n| :------: |"), Some(vec![6]));
        let text = "| Name | Notes |\n| :------- | ------------------: |\n| Ann | hi |";
        let table = Table::parse(text).unwrap();
        assert_eq!(table.widths(), Some(&[7, 18][..]));
        assert_eq!(table.align(), [Align::Left, Align::Right]);
        assert_eq!(table.to_markdown(), text);
        // Even ones are written apart, so they still read as widths.
        let mut even = table.clone();
        even.set_widths(Some(vec![10, 10])).unwrap();
        assert!(even.to_markdown().contains("| :---------- | -----------: |"));
        assert_eq!(Table::parse(&even.to_markdown()).unwrap().widths(), Some(&[10, 11][..]));
        // And never narrower than the least.
        even.set_widths(Some(vec![1, 20])).unwrap();
        assert_eq!(Table::parse(&even.to_markdown()).unwrap().widths(), Some(&[MIN_WIDTH, 20][..]));
        // One for each column, or none.
        assert_eq!(even.set_widths(Some(vec![5])), Err(ColumnCountMismatch { columns: 2, widths: 1 }));
        even.set_widths(None).unwrap();
        assert!(even.to_markdown().contains("| :--- | ---: |"));
    }

    #[test]
    fn columns_with_widths_come_and_go() {
        let mut table = Table::parse("| a | b |\n| ----- | ---------- |\n| 1 | 2 |").unwrap();
        table.apply(TableOp::ColumnRight, at(0, 0));
        assert_eq!(table.widths(), Some(&[5, NEW_WIDTH, 10][..]));
        table.apply(TableOp::DeleteColumn, at(0, 0));
        assert_eq!(table.widths(), Some(&[NEW_WIDTH, 10][..]));
        // Without widths, a new column has none either.
        let mut plain = Table::parse("| a |\n| --- |").unwrap();
        plain.apply(TableOp::ColumnRight, at(0, 0));
        assert_eq!(plain.widths(), None);
        assert_eq!(plain.to_markdown(), "| a |  |\n| --- | --- |");
    }

    #[test]
    fn line_breaks_stay_in_their_cell() {
        let table = Table::parse("| a |\n| --- |\n| one<br>two |").unwrap();
        assert_eq!(table.rows()[1][0], "one<br>two");
        assert_eq!(table.to_markdown(), "| a |\n| --- |\n| one<br>two |");
    }

    #[test]
    fn rows_move_but_not_the_header() {
        let mut table = Table::parse("| h |\n| --- |\n| 1 |\n| 2 |\n| 3 |").unwrap();
        assert!(table.move_row(3, 1));
        assert_eq!(column(&table, 0), ["3", "1", "2"]);
        assert!(!table.move_row(1, 0));
        assert!(!table.move_row(0, 2));
        assert!(!table.move_row(1, 9));
        assert_eq!(table.apply(TableOp::MoveRowDown, at(1, 0)), Some(at(2, 0)));
        assert_eq!(column(&table, 0), ["1", "3", "2"]);
        // Already at the top: stays.
        assert_eq!(table.apply(TableOp::MoveRowUp, at(1, 0)), Some(at(1, 0)));
        assert_eq!(column(&table, 0), ["1", "3", "2"]);
    }

    #[test]
    fn edits_rewrite_the_tables_markdown() {
        let src = "| a | b |\n| --- | ---: |\n| 2 | x |\n| 10 | y |\n| 1 | z |";
        assert_eq!(
            edit(src, Edit::Op(TableOp::SortDescending), at(2, 0)),
            Some(Outcome::Changed {
                markdown: "| a | b |\n| --- | ---: |\n| 10 | y |\n| 2 | x |\n| 1 | z |".into(),
                cell: at(0, 0)
            })
        );
        assert_eq!(
            edit(src, Edit::MoveRow { to: 1 }, at(3, 0)),
            Some(Outcome::Changed {
                markdown: "| a | b |\n| --- | ---: |\n| 1 | z |\n| 2 | x |\n| 10 | y |".into(),
                cell: at(1, 0)
            })
        );
        let Some(Outcome::Changed { markdown, cell }) = edit(src, Edit::Op(TableOp::ColumnRight), at(1, 1)) else {
            panic!("a column added");
        };
        assert!(markdown.starts_with("| a | b |  |"), "{markdown}");
        assert_eq!(cell, at(1, 2));
        assert_eq!(edit(src, Edit::Op(TableOp::DeleteTable), at(0, 0)), Some(Outcome::Removed));
        assert_eq!(edit("| a |\n| --- |", Edit::Op(TableOp::DeleteRow), at(0, 0)), Some(Outcome::Removed));
        assert_eq!(edit(src, Edit::MoveRow { to: 2 }, at(0, 0)), None, "the header stays put");
        assert_eq!(edit("not a table", Edit::Op(TableOp::RowBelow), at(0, 0)), None);
        assert_eq!(edit(src, Edit::Op(TableOp::AsMarkdown), at(0, 0)), None);
    }

    #[test]
    fn ops_have_names_both_ways() {
        for op in TableOp::ALL {
            assert_eq!(op.as_str().parse(), Ok(op));
        }
        assert_eq!("explode".parse::<TableOp>(), Err(UnknownTableOp("explode".into())));
    }
}
