//! The two kinds of file in an `ascmhl` folder, as text.

use std::fmt::{self, Write};

use super::format::Format;
use crate::time::LocalTime;

pub(super) const MANIFEST_NAMESPACE: &str = "urn:ASC:MHL:v2.0";
pub(super) const CHAIN_NAMESPACE: &str = "urn:ASC:MHL:DIRECTORY:v2.0";

pub(super) const TOOL: &str = "FrameHarbor";
const TOOL_VERSION: &str = env!("CARGO_PKG_VERSION");
const DECLARATION: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n";

/// What one ingest adds to a history.
pub(super) struct Manifest<'a> {
    pub created: LocalTime,
    pub hostname: String,
    pub ignore: &'a [String],
    pub files: Vec<HashedFile>,
}

/// The hashes of one file, in the order of [`Format`].
pub(super) type Hashes = Vec<(Format, String)>;

pub(super) struct HashedFile {
    /// Relative to the folder that holds the `ascmhl` folder.
    pub path: String,
    pub bytes: u64,
    pub modified: LocalTime,
    pub action: Action,
    pub hashes: Hashes,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Action {
    /// The history did not know the file.
    Original,
    /// The file matches what the history says about it.
    Verified,
    /// Another file was at this path when the history first recorded it.
    Failed,
}

impl Action {
    fn name(self) -> &'static str {
        match self {
            Self::Original => "original",
            Self::Verified => "verified",
            Self::Failed => "failed",
        }
    }
}

/// One line of a chain file: a manifest and the C4 id that seals it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Link {
    pub file: String,
    pub c4: String,
}

pub(super) fn manifest(manifest: &Manifest<'_>) -> String {
    let mut xml = String::from(DECLARATION);
    write_manifest(&mut xml, manifest).expect("a string takes any text");
    xml
}

fn write_manifest(xml: &mut String, manifest: &Manifest<'_>) -> fmt::Result {
    writeln!(
        xml,
        "<hashlist version=\"2.0\" xmlns=\"{MANIFEST_NAMESPACE}\">"
    )?;
    writeln!(xml, "  <creatorinfo>")?;
    writeln!(xml, "    <creationdate>{}</creationdate>", manifest.created)?;
    let hostname = Escaped(&manifest.hostname);
    writeln!(xml, "    <hostname>{hostname}</hostname>")?;
    writeln!(xml, "    <tool version=\"{TOOL_VERSION}\">{TOOL}</tool>")?;
    writeln!(xml, "  </creatorinfo>")?;
    writeln!(xml, "  <processinfo>")?;
    writeln!(xml, "    <process>transfer</process>")?;
    writeln!(xml, "    <ignore>")?;
    for pattern in manifest.ignore {
        writeln!(xml, "      <pattern>{}</pattern>", Escaped(pattern))?;
    }
    writeln!(xml, "    </ignore>")?;
    writeln!(xml, "  </processinfo>")?;
    writeln!(xml, "  <hashes>")?;
    for file in &manifest.files {
        let (path, action) = (Escaped(&file.path), file.action.name());
        writeln!(xml, "    <hash>")?;
        writeln!(
            xml,
            "      <path size=\"{}\" lastmodificationdate=\"{}\">{path}</path>",
            file.bytes, file.modified
        )?;
        for (format, hash) in &file.hashes {
            let name = format.name();
            writeln!(xml, "      <{name} action=\"{action}\">{hash}</{name}>")?;
        }
        writeln!(xml, "    </hash>")?;
    }
    writeln!(xml, "  </hashes>")?;
    writeln!(xml, "</hashlist>")
}

pub(super) fn chain(links: &[Link]) -> String {
    let mut xml = String::from(DECLARATION);
    write_chain(&mut xml, links).expect("a string takes any text");
    xml
}

fn write_chain(xml: &mut String, links: &[Link]) -> fmt::Result {
    writeln!(xml, "<ascmhldirectory xmlns=\"{CHAIN_NAMESPACE}\">")?;
    for (number, link) in (1..).zip(links) {
        writeln!(xml, "  <hashlist sequencenr=\"{number}\">")?;
        writeln!(xml, "    <path>{}</path>", Escaped(&link.file))?;
        writeln!(xml, "    <c4>{}</c4>", Escaped(&link.c4))?;
        writeln!(xml, "  </hashlist>")?;
    }
    writeln!(xml, "</ascmhldirectory>")
}

/// Whether XML 1.0 has any way to write this text. It has none for most
/// control characters.
pub(super) fn can_hold(text: &str) -> bool {
    text.chars().all(|c| match c {
        '\t' | '\n' | '\r' => true,
        '\u{fffe}' | '\u{ffff}' => false,
        c => c >= ' ',
    })
}

/// Text between two tags.
struct Escaped<'a>(&'a str);

impl fmt::Display for Escaped<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for c in self.0.chars() {
            match c {
                '&' => f.write_str("&amp;")?,
                '<' => f.write_str("&lt;")?,
                '>' => f.write_str("&gt;")?,
                // A parser turns a bare one into a line feed.
                '\r' => f.write_str("&#13;")?,
                c => f.write_char(c)?,
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn time(text: &str) -> LocalTime {
        serde_json::from_str(&format!("\"{text}\"")).unwrap()
    }

    #[test]
    fn a_manifest_has_the_elements_in_schema_order() {
        let ignore = [".DS_Store".to_owned(), "ascmhl/".to_owned()];
        let xml = manifest(&Manifest {
            created: time("2026-05-13T15:15:10+01:00"),
            hostname: "studio.local".to_owned(),
            ignore: &ignore,
            files: vec![
                HashedFile {
                    path: "2026-05-10/R&D <1>.JPG".to_owned(),
                    bytes: 5,
                    modified: time("2026-05-10T09:14:02+01:00"),
                    action: Action::Original,
                    hashes: vec![(Format::Xxh64, "042bfefcfdf4da88".to_owned())],
                },
                HashedFile {
                    path: "a.mov".to_owned(),
                    bytes: 0,
                    modified: time("2026-05-10T09:14:02+01:00"),
                    action: Action::Failed,
                    hashes: vec![
                        (Format::Md5, "9db0fc9f30f5ee70041a7538809e2858".to_owned()),
                        (Format::Xxh64, "584b2ea1974f2b7c".to_owned()),
                    ],
                },
            ],
        });
        let expected = format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<hashlist version="2.0" xmlns="urn:ASC:MHL:v2.0">
  <creatorinfo>
    <creationdate>2026-05-13T15:15:10+01:00</creationdate>
    <hostname>studio.local</hostname>
    <tool version="{TOOL_VERSION}">FrameHarbor</tool>
  </creatorinfo>
  <processinfo>
    <process>transfer</process>
    <ignore>
      <pattern>.DS_Store</pattern>
      <pattern>ascmhl/</pattern>
    </ignore>
  </processinfo>
  <hashes>
    <hash>
      <path size="5" lastmodificationdate="2026-05-10T09:14:02+01:00">2026-05-10/R&amp;D &lt;1&gt;.JPG</path>
      <xxh64 action="original">042bfefcfdf4da88</xxh64>
    </hash>
    <hash>
      <path size="0" lastmodificationdate="2026-05-10T09:14:02+01:00">a.mov</path>
      <md5 action="failed">9db0fc9f30f5ee70041a7538809e2858</md5>
      <xxh64 action="failed">584b2ea1974f2b7c</xxh64>
    </hash>
  </hashes>
</hashlist>
"#
        );
        assert_eq!(xml, expected);
    }

    #[test]
    fn a_chain_numbers_its_manifests_from_one() {
        let link = |file: &str, c4: &str| Link {
            file: file.to_owned(),
            c4: c4.to_owned(),
        };
        let xml = chain(&[link("0001_A.mhl", "c4one"), link("0002_A.mhl", "c4two")]);
        assert_eq!(
            xml,
            r#"<?xml version="1.0" encoding="UTF-8"?>
<ascmhldirectory xmlns="urn:ASC:MHL:DIRECTORY:v2.0">
  <hashlist sequencenr="1">
    <path>0001_A.mhl</path>
    <c4>c4one</c4>
  </hashlist>
  <hashlist sequencenr="2">
    <path>0002_A.mhl</path>
    <c4>c4two</c4>
  </hashlist>
</ascmhldirectory>
"#
        );
    }

    #[test]
    fn odd_names_survive_or_are_recognised_as_impossible() {
        for name in ["Icon\r", "tab\there", "  spaces  ", "é e\u{301} 🎬"] {
            assert!(can_hold(name));
            let xml = format!("<path>{}</path>", Escaped(name));
            let parsed = roxmltree::Document::parse(&xml).unwrap();
            assert_eq!(parsed.root_element().text(), Some(name));
        }
        assert!(!can_hold("bell\u{7}"));
    }
}
