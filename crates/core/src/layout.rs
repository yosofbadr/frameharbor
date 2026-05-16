use std::fmt;
use std::time::SystemTime;

use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};
use crate::media::Kind;
use crate::scan::{MediaFile, join, split_path};

const UNKNOWN_CAMERA: &str = "Unknown Camera";

/// Room for a long folder name in any script while staying clear of the
/// 255-byte limit file systems put on one path component.
const MAX_SEGMENT_BYTES: usize = 200;

pub const PRESETS: [Preset; 5] = [
    Preset {
        id: "date",
        name: "By date",
        template: "{date}",
    },
    Preset {
        id: "date-camera",
        name: "Date, then camera",
        template: "{date}/{camera}",
    },
    Preset {
        id: "year-date-kind",
        name: "Year, date, kind",
        template: "{year}/{date}/{kind}",
    },
    Preset {
        id: "name-date",
        name: "Shoot name, then date",
        template: "{name}/{date}",
    },
    Preset {
        id: "mirror",
        name: "Mirror the card",
        template: "{card}/{path}",
    },
];

#[derive(Debug, Clone, Copy)]
pub struct Preset {
    pub id: &'static str,
    pub name: &'static str,
    pub template: &'static str,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Token {
    Year,
    Month,
    Day,
    Date,
    Camera,
    Kind,
    Card,
    Name,
    Path,
}

impl Token {
    const ALL: [(Self, &'static str, &'static str); 9] = [
        (Self::Year, "{year}", "Year the file was captured"),
        (Self::Month, "{month}", "Month, two digits"),
        (Self::Day, "{day}", "Day, two digits"),
        (Self::Date, "{date}", "Capture date, YYYY-MM-DD"),
        (Self::Camera, "{camera}", "Camera make and model"),
        (Self::Kind, "{kind}", "Photos, Video, Audio or Other"),
        (Self::Card, "{card}", "Name of the card or source folder"),
        (Self::Name, "{name}", "Shoot name"),
        (Self::Path, "{path}", "Original folder on the card"),
    ];
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Part {
    Text(String),
    Token(Token),
}

/// A parsed template that names a destination folder for each file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Layout {
    template: String,
    /// One list of parts per `/`-separated segment.
    segments: Vec<Vec<Part>>,
}

/// What a layout knows about the job, as opposed to about one file.
#[derive(Debug, Clone, Copy)]
pub(crate) struct JobLabels<'a> {
    pub card: &'a str,
    pub camera: Option<&'a str>,
    pub name: Option<&'a str>,
}

impl Default for Layout {
    fn default() -> Self {
        Self::resolve(PRESETS[0].id).expect("presets are valid templates")
    }
}

impl fmt::Display for Layout {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.template)
    }
}

impl Layout {
    /// Accepts a preset id or a template.
    pub fn resolve(text: &str) -> Result<Self> {
        let preset = PRESETS.into_iter().find(|preset| preset.id == text);
        Self::parse(preset.map_or(text, |preset| preset.template))
    }

    fn parse(template: &str) -> Result<Self> {
        let segments = template
            .split('/')
            .filter(|segment| !segment.trim().is_empty())
            .map(parse_segment)
            .collect::<Result<Vec<_>>>()?;
        if segments.is_empty() {
            return Err(Error::InvalidLayout("the template is empty".to_owned()));
        }
        Ok(Self {
            template: template.to_owned(),
            segments,
        })
    }

    /// The destination folder for a file, relative to the destination.
    /// Empty when every segment renders to nothing.
    pub(crate) fn folder(&self, file: &MediaFile, labels: JobLabels<'_>) -> String {
        render(&self.segments, file, labels)
    }

    /// The deepest folder that every file of a job goes into, relative to the
    /// destination. Empty if that is the destination itself.
    pub(crate) fn job_folder(&self, file: &MediaFile, labels: JobLabels<'_>) -> String {
        let is_shared = |segment: &Vec<Part>| {
            segment.iter().all(|part| match part {
                Part::Text(_) => true,
                Part::Token(token) => token.is_same_for_all_files(),
            })
        };
        let shared = self
            .segments
            .iter()
            .take_while(|segment| is_shared(segment))
            .count();
        render(&self.segments[..shared], file, labels)
    }

    /// The path a typical raw file would get.
    #[must_use]
    pub fn example(&self) -> String {
        let captured = serde_json::from_str("\"2026-05-10T09:14:02+00:00\"")
            .expect("the literal is a valid time");
        let file = MediaFile {
            path: "DCIM/100CANON/IMG_0001.CR3".to_owned(),
            bytes: 0,
            kind: Kind::Raw,
            layout_kind: Kind::Raw,
            captured,
            modified: SystemTime::UNIX_EPOCH,
        };
        let labels = JobLabels {
            card: "EOS_DIGITAL",
            camera: Some("Canon EOS R5"),
            name: Some("Lisbon"),
        };
        join(&self.folder(&file, labels), file.name())
    }
}

fn render(segments: &[Vec<Part>], file: &MediaFile, labels: JobLabels<'_>) -> String {
    let mut folder = String::new();
    for segment in segments {
        let mut rendered = String::new();
        for part in segment {
            match part {
                Part::Text(text) => rendered.push_str(text),
                Part::Token(Token::Path) => rendered.push_str(split_path(&file.path).0),
                // Only `{path}` may add folder levels of its own.
                Part::Token(token) => {
                    rendered.push_str(&token.render(file, labels).replace('/', "-"));
                }
            }
        }
        for name in rendered.split('/').map(sanitise) {
            if !name.is_empty() {
                folder = join(&folder, &name);
            }
        }
    }
    folder
}

impl Token {
    fn is_same_for_all_files(self) -> bool {
        matches!(self, Self::Camera | Self::Card | Self::Name)
    }

    fn render(self, file: &MediaFile, labels: JobLabels<'_>) -> String {
        match self {
            Self::Year => file.captured.year(),
            Self::Month => file.captured.month(),
            Self::Day => file.captured.day(),
            Self::Date => file.captured.date(),
            Self::Camera => labels.camera.unwrap_or(UNKNOWN_CAMERA).to_owned(),
            Self::Kind => file.layout_kind.folder().to_owned(),
            Self::Card => labels.card.to_owned(),
            Self::Name => labels.name.unwrap_or_default().to_owned(),
            Self::Path => split_path(&file.path).0.to_owned(),
        }
    }
}

fn parse_segment(segment: &str) -> Result<Vec<Part>> {
    let mut parts = Vec::new();
    let mut rest = segment;
    while !rest.is_empty() {
        let brace = rest.find(['{', '}']).unwrap_or(rest.len());
        if brace > 0 {
            parts.push(Part::Text(rest[..brace].to_owned()));
            rest = &rest[brace..];
            continue;
        }
        let end = rest
            .find('}')
            .filter(|&end| end > 0)
            .ok_or_else(|| Error::InvalidLayout(format!("unmatched brace in `{segment}`")))?;
        let text = &rest[..=end];
        let (token, ..) = Token::ALL
            .into_iter()
            .find(|(_, name, _)| *name == text)
            .ok_or_else(|| Error::InvalidLayout(format!("unknown token {text}")))?;
        parts.push(Part::Token(token));
        rest = &rest[end + 1..];
    }
    Ok(parts)
}

/// Makes text safe to use as one folder name. May return an empty string.
fn sanitise(text: &str) -> String {
    let cleaned: String = text
        .chars()
        .filter(|c| !c.is_control())
        .map(|c| if c == ':' { '-' } else { c })
        .collect();
    let name = cleaned
        .trim_start_matches(|c: char| c == '.' || c.is_whitespace())
        .trim_end();
    let end = name.floor_char_boundary(MAX_SEGMENT_BYTES);
    name[..end].trim_end().to_owned()
}

/// The document `frameharbor layouts --json` prints.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LayoutList {
    pub layouts: Vec<LayoutSummary>,
    pub tokens: Vec<TokenSummary>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LayoutSummary {
    pub id: String,
    pub name: String,
    pub template: String,
    pub example: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TokenSummary {
    pub token: String,
    pub description: String,
}

/// The document `frameharbor layouts --check --json` prints.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LayoutCheck {
    pub template: String,
    pub valid: bool,
    pub example: Option<String>,
    pub error: Option<String>,
}

#[must_use]
pub fn list_layouts() -> LayoutList {
    LayoutList {
        layouts: PRESETS
            .into_iter()
            .map(|preset| LayoutSummary {
                id: preset.id.to_owned(),
                name: preset.name.to_owned(),
                template: preset.template.to_owned(),
                example: Layout::resolve(preset.id)
                    .expect("presets are valid templates")
                    .example(),
            })
            .collect(),
        tokens: Token::ALL
            .into_iter()
            .map(|(_, token, description)| TokenSummary {
                token: token.to_owned(),
                description: description.to_owned(),
            })
            .collect(),
    }
}

#[must_use]
pub fn check_layout(template: &str) -> LayoutCheck {
    let layout = Layout::resolve(template);
    LayoutCheck {
        template: template.to_owned(),
        valid: layout.is_ok(),
        example: layout.as_ref().ok().map(Layout::example),
        error: layout.err().map(|error| match error {
            Error::InvalidLayout(reason) => reason,
            other => other.to_string(),
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(path: &str) -> MediaFile {
        MediaFile {
            path: path.to_owned(),
            bytes: 0,
            kind: Kind::Raw,
            layout_kind: Kind::Raw,
            captured: serde_json::from_str("\"2026-03-04T05:06:07+02:00\"").unwrap(),
            modified: SystemTime::UNIX_EPOCH,
        }
    }

    const LABELS: JobLabels<'_> = JobLabels {
        card: "EOS",
        camera: None,
        name: None,
    };

    fn render(template: &str, labels: JobLabels<'_>) -> String {
        let layout = Layout::resolve(template).unwrap();
        layout.folder(&file("DCIM/100CANON/A.CR3"), labels)
    }

    #[test]
    fn renders_every_token() {
        let labels = JobLabels {
            card: "EOS",
            camera: Some("Canon EOS R5"),
            name: Some("Lisbon"),
        };
        let cases = [
            ("{year}/{month}/{day}", "2026/03/04"),
            ("{date} {name}", "2026-03-04 Lisbon"),
            ("{camera}/{kind}", "Canon EOS R5/Photos"),
            ("{card}/{path}", "EOS/DCIM/100CANON"),
            ("Raw/{date}", "Raw/2026-03-04"),
            ("mirror", "EOS/DCIM/100CANON"),
            ("/{date}//{card}/", "2026-03-04/EOS"),
        ];
        for (template, expected) in cases {
            assert_eq!(render(template, labels), expected, "{template}");
        }
    }

    #[test]
    fn the_job_folder_ends_where_files_part_ways() {
        let labels = JobLabels {
            card: "EOS",
            camera: Some("Canon EOS R5"),
            name: Some("Lisbon"),
        };
        let cases = [
            ("mirror", "EOS"),
            (
                "{name}/{card} {camera}/{date}/{card}",
                "Lisbon/EOS Canon EOS R5",
            ),
            ("Raw/{name}", "Raw/Lisbon"),
            ("{date}/{camera}", ""),
            ("{name} {date}", ""),
            ("{path}", ""),
        ];
        for (template, expected) in cases {
            let layout = Layout::resolve(template).unwrap();
            let folder = layout.job_folder(&file("DCIM/A.CR3"), labels);
            assert_eq!(folder, expected, "{template}");
        }
    }

    #[test]
    fn missing_labels_have_a_fallback_or_drop_their_segment() {
        assert_eq!(render("{camera}", LABELS), "Unknown Camera");
        assert_eq!(render("{name}/{date}", LABELS), "2026-03-04");
        assert_eq!(render("{date} {name}", LABELS), "2026-03-04");
        assert_eq!(render("{name}", LABELS), "");
    }

    #[test]
    fn a_label_cannot_escape_its_segment() {
        let cases = [
            ("../../etc", "-..-etc"),
            ("..", ""),
            (". .hidden", "hidden"),
            ("a/b:c", "a-b-c"),
            ("line\nbreak\u{7}", "linebreak"),
            ("  padded  ", "padded"),
        ];
        for (name, expected) in cases {
            let labels = JobLabels {
                name: Some(name),
                ..LABELS
            };
            assert_eq!(render("{name}", labels), expected, "{name:?}");
        }
        assert_eq!(render("../{date}/..", LABELS), "2026-03-04");
    }

    #[test]
    fn long_segments_are_cut_between_characters() {
        let long = "é".repeat(300);
        let labels = JobLabels {
            name: Some(&long),
            ..LABELS
        };
        assert_eq!(render("{name}", labels), "é".repeat(MAX_SEGMENT_BYTES / 2));
    }

    #[test]
    fn rejects_templates_that_cannot_work() {
        let cases = [
            ("", "the template is empty"),
            (" / ", "the template is empty"),
            ("{lens}", "unknown token {lens}"),
            ("{Date}", "unknown token {Date}"),
            ("{date", "unmatched brace in `{date`"),
            ("date}", "unmatched brace in `date}`"),
        ];
        for (template, expected) in cases {
            let check = check_layout(template);
            assert!(!check.valid, "{template}");
            assert_eq!(check.error.as_deref(), Some(expected));
            assert_eq!(check.example, None);
        }
    }
}
