use std::io::{self, Write};

use frameharbor_core::Error;
use serde::Serialize;
use serde_json::{Value, json};

use crate::text::Style;

/// Where a command's result goes: JSON for programs or text for people.
#[derive(Debug, Clone, Copy)]
pub struct Output {
    pub json: bool,
    pub style: Style,
}

impl Output {
    pub fn new(json: bool) -> Self {
        Self {
            json,
            style: Style::for_stdout(),
        }
    }

    /// Prints a document in the format the user chose.
    pub fn document(self, document: &impl Serialize, text: impl FnOnce(Style) -> String) {
        if self.json {
            self.json_line(document);
        } else {
            print(&text(self.style));
        }
    }

    /// Prints one JSON value on a line of its own. Every line of JSON output is
    /// a complete value, also when an error follows a stream of events.
    pub fn json_line(self, value: &impl Serialize) {
        let json = serde_json::to_string(value);
        print(&(json.expect("output is plain data") + "\n"));
    }

    pub fn error(self, error: &Error) {
        eprint_line(&format!("error: {error}"));
        if !self.json {
            return;
        }
        self.json_line(&error_document(error));
    }

    pub fn warning(self, message: &str) {
        eprint_line(&format!("warning: {message}"));
    }
}

/// The JSON form of an error.
pub fn error_document(error: &Error) -> Value {
    let mut object = json!({"code": error.code(), "message": error.to_string()});
    if let Error::NotReady(problems) = error {
        object["problems"] = json!(problems);
    }
    json!({"error": object})
}

/// Unlike `print!`, survives a reader that has gone away: an ingest must carry
/// on when nobody is listening any more.
pub fn print(text: &str) {
    let mut stdout = io::stdout().lock();
    let _ = stdout
        .write_all(text.as_bytes())
        .and_then(|()| stdout.flush());
}

fn eprint_line(text: &str) {
    let _ = writeln!(io::stderr(), "{text}");
}
