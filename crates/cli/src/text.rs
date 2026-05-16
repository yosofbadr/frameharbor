//! Formatting for people.

use std::env;
use std::io::{self, IsTerminal};

use frameharbor_core::{Outcome, Tally, human_size};

#[derive(Debug, Clone, Copy)]
pub enum Colour {
    Red,
    Green,
    Yellow,
    Dim,
    Bold,
}

/// Colours text if standard output is a terminal that wants it.
#[derive(Debug, Clone, Copy)]
pub struct Style {
    enabled: bool,
}

impl Style {
    pub fn for_stdout() -> Self {
        let refused = env::var_os("NO_COLOR").is_some_and(|value| !value.is_empty())
            || env::var_os("TERM").is_some_and(|term| term == "dumb");
        Self {
            enabled: io::stdout().is_terminal() && !refused,
        }
    }

    pub fn paint(self, colour: Colour, text: &str) -> String {
        let code = match colour {
            Colour::Red => 31,
            Colour::Green => 32,
            Colour::Yellow => 33,
            Colour::Dim => 2,
            Colour::Bold => 1,
        };
        if self.enabled {
            format!("\x1b[{code}m{text}\x1b[0m")
        } else {
            text.to_owned()
        }
    }

    pub fn outcome(self, outcome: Outcome) -> String {
        let (colour, text) = match outcome {
            Outcome::Verified => (Colour::Green, "verified"),
            Outcome::Incomplete => (Colour::Red, "incomplete"),
            Outcome::Cancelled => (Colour::Yellow, "cancelled"),
            Outcome::Failed => (Colour::Red, "failed"),
        };
        self.paint(colour, text)
    }
}

/// Rows with aligned columns. Columns named in `right` hold numbers.
pub struct Table {
    rows: Vec<Vec<String>>,
    right: &'static [usize],
    indent: &'static str,
}

impl Table {
    pub fn new(right: &'static [usize]) -> Self {
        Self {
            rows: Vec::new(),
            right,
            indent: "",
        }
    }

    pub fn indented(right: &'static [usize]) -> Self {
        Self {
            indent: "  ",
            ..Self::new(right)
        }
    }

    pub fn row<const N: usize>(&mut self, cells: [String; N]) {
        self.rows.push(cells.into());
    }

    pub fn header<const N: usize>(&mut self, style: Style, titles: [&str; N]) {
        self.row(titles.map(|title| style.paint(Colour::Dim, title)));
    }

    pub fn render(&self) -> String {
        let columns = self.rows.iter().map(Vec::len).max().unwrap_or(0);
        let widths: Vec<usize> = (0..columns)
            .map(|column| {
                let cells = self.rows.iter().filter_map(|row| row.get(column));
                cells.map(|cell| visible_width(cell)).max().unwrap_or(0)
            })
            .collect();
        let mut text = String::new();
        for row in &self.rows {
            let mut line = self.indent.to_owned();
            for (column, cell) in row.iter().enumerate() {
                let padding = " ".repeat(widths[column] - visible_width(cell));
                if self.right.contains(&column) {
                    line.push_str(&padding);
                    line.push_str(cell);
                } else {
                    line.push_str(cell);
                    line.push_str(&padding);
                }
                line.push_str("  ");
            }
            text.push_str(line.trim_end());
            text.push('\n');
        }
        text
    }
}

/// Characters a terminal shows, which leaves out colour codes.
fn visible_width(text: &str) -> usize {
    let mut in_code = false;
    text.chars()
        .filter(|&character| {
            let visible = !in_code && character != '\x1b';
            in_code = (in_code || character == '\x1b') && character != 'm';
            visible
        })
        .count()
}

pub fn files(count: u64) -> String {
    match count {
        1 => "1 file".to_owned(),
        _ => format!("{count} files"),
    }
}

pub fn tally(tally: Tally) -> String {
    format!("{}, {}", files(tally.files), human_size(tally.bytes))
}

pub fn speed(bytes_per_sec: u64) -> String {
    format!("{}/s", human_size(bytes_per_sec))
}

pub fn duration(seconds: u64) -> String {
    match seconds {
        0..60 => format!("{seconds}s"),
        60..3600 => format!("{}m {:02}s", seconds / 60, seconds % 60),
        _ => format!("{}h {:02}m", seconds / 3600, seconds % 3600 / 60),
    }
}

/// Replaces control characters, so a file name cannot drive the terminal.
pub fn printable(text: &str) -> String {
    text.chars()
        .map(|c| if c.is_control() { '\u{fffd}' } else { c })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn columns_line_up_despite_colour_codes() {
        let coloured = Style { enabled: true };
        let mut table = Table::new(&[1]);
        table.row([coloured.paint(Colour::Red, "ab"), "1".into(), "x".into()]);
        table.row(["abcd".into(), "100".into(), String::new()]);
        assert_eq!(table.render(), "\x1b[31mab\x1b[0m      1  x\nabcd  100\n");
    }

    #[test]
    fn durations_use_two_units_at_most() {
        assert_eq!(duration(59), "59s");
        assert_eq!(duration(65), "1m 05s");
        assert_eq!(duration(3_725), "1h 02m");
    }

    #[test]
    fn escape_sequences_in_names_are_defused() {
        assert_eq!(printable("a\x1b[31mb\n"), "a\u{fffd}[31mb\u{fffd}");
    }
}
