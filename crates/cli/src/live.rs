use std::io::{self, IsTerminal, Write};

use crate::text::{Colour, Style, printable};

const BAR_WIDTH: usize = 24;
const FALLBACK_WIDTH: usize = 80;

/// One line at the bottom of the terminal that is redrawn in place. Draws
/// nothing when standard output is not a terminal.
pub struct LiveLine {
    terminal: bool,
    drawn: bool,
    style: Style,
}

pub struct Frame<'a> {
    pub label: &'a str,
    pub fraction: f64,
    /// Amounts and speed, which are always shown.
    pub details: String,
    /// The current file, cut to the space that is left.
    pub current: Option<&'a str>,
}

impl LiveLine {
    pub fn new(style: Style) -> Self {
        Self {
            terminal: io::stdout().is_terminal(),
            drawn: false,
            style,
        }
    }

    pub fn draw(&mut self, frame: &Frame<'_>) {
        if !self.terminal {
            return;
        }
        let line = render(frame, terminal_width(), self.style);
        let mut stdout = io::stdout().lock();
        let _ = write!(stdout, "\r{line}\x1b[K").and_then(|()| stdout.flush());
        self.drawn = true;
    }

    /// Removes the line, so that ordinary output can take its place.
    pub fn clear(&mut self) {
        if std::mem::take(&mut self.drawn) {
            let mut stdout = io::stdout().lock();
            let _ = write!(stdout, "\r\x1b[K").and_then(|()| stdout.flush());
        }
    }
}

fn terminal_width() -> usize {
    rustix::termios::tcgetwinsize(io::stdout())
        .ok()
        .map(|size| usize::from(size.ws_col))
        .filter(|&columns| columns > 0)
        .unwrap_or(FALLBACK_WIDTH)
}

fn render(frame: &Frame<'_>, width: usize, style: Style) -> String {
    let filled = (frame.fraction * BAR_WIDTH as f64).round() as usize;
    let bar = "━".repeat(filled.min(BAR_WIDTH));
    let rest = "━".repeat(BAR_WIDTH.saturating_sub(filled));
    let percent = (frame.fraction * 100.0).floor();
    // A full line would wrap and leave its first half behind when redrawn.
    let mut room = width.saturating_sub(1);
    let mut line = String::new();
    let mut add = |text: &str, length: usize| {
        let fits = length <= room;
        if fits {
            room -= length;
            line.push_str(text);
        }
        fits
    };

    let label = format!("{:<9} {percent:>3}%", frame.label);
    add(&label, label.chars().count());
    if room_for_bar(width) {
        let bar = format!(
            "  {}{}",
            style.paint(Colour::Green, &bar),
            style.paint(Colour::Dim, &rest)
        );
        add(&bar, BAR_WIDTH + 2);
    }
    let details = format!("  {}", frame.details);
    add(&details, details.chars().count());
    if let Some(current) = frame.current {
        let name = printable(current.rsplit('/').next().unwrap_or(current));
        let text = format!("  {}", style.paint(Colour::Dim, &name));
        add(&text, name.chars().count() + 2);
    }
    line
}

fn room_for_bar(width: usize) -> bool {
    width >= FALLBACK_WIDTH
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_line_never_wraps() {
        let frame = Frame {
            label: "Copying",
            fraction: 0.314,
            details: "520.1 MB of 1.4 GB  183.5 MB/s  6s left".to_owned(),
            current: Some("DCIM/100CANON/MVI_0003.MP4"),
        };
        // Tests do not run on a terminal, so there are no colour codes.
        let style = Style::for_stdout();
        for width in 0..200 {
            let line = render(&frame, width, style);
            assert!(line.chars().count() < width.max(1), "{width}: {line}");
        }
        let line = render(&frame, 120, style);
        assert!(line.starts_with("Copying    31%  ━"), "{line}");
        assert!(line.ends_with("6s left  MVI_0003.MP4"), "{line}");
    }
}
