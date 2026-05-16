use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Raw,
    Photo,
    Video,
    Audio,
    Sidecar,
    Other,
}

const RAW: &[&str] = &[
    "3fr", "arw", "cap", "cr2", "cr3", "crw", "dcr", "dng", "erf", "fff", "gpr", "iiq", "kdc",
    "mef", "mos", "mrw", "nef", "nrw", "orf", "ori", "pef", "raf", "raw", "rw2", "rwl", "sr2",
    "srf", "srw", "x3f",
];
const PHOTO: &[&str] = &[
    "avif", "bmp", "gif", "heic", "heif", "hif", "insp", "jpe", "jpeg", "jpg", "jxl", "mpo", "png",
    "psd", "tif", "tiff", "webp",
];
const VIDEO: &[&str] = &[
    "360", "3gp", "avi", "braw", "crm", "insv", "lrv", "m2t", "m2ts", "m4v", "mkv", "mod", "mov",
    "mp4", "mpeg", "mpg", "mts", "mxf", "nev", "r3d", "tod", "webm",
];
const AUDIO: &[&str] = &[
    "aac", "aif", "aiff", "amr", "bwf", "caf", "flac", "m4a", "mp3", "ogg", "opus", "wav", "wma",
];
const SIDECAR: &[&str] = &[
    "aae", "acr", "ale", "bdm", "bim", "cos", "cpi", "ctg", "dop", "lrf", "mpl", "nksc", "on1",
    "pp3", "rmd", "srt", "thm", "vtt", "xml", "xmp",
];

impl Kind {
    pub const ALL: [Self; 6] = [
        Self::Raw,
        Self::Photo,
        Self::Video,
        Self::Audio,
        Self::Sidecar,
        Self::Other,
    ];

    #[must_use]
    pub fn of_file(name: &str) -> Self {
        let Some(extension) = extension(name) else {
            return Self::Other;
        };
        let extension = extension.to_ascii_lowercase();
        [
            (RAW, Self::Raw),
            (PHOTO, Self::Photo),
            (VIDEO, Self::Video),
            (AUDIO, Self::Audio),
            (SIDECAR, Self::Sidecar),
        ]
        .into_iter()
        .find(|(extensions, _)| extensions.contains(&extension.as_str()))
        .map_or(Self::Other, |(_, kind)| kind)
    }

    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Raw => "raw",
            Self::Photo => "photo",
            Self::Video => "video",
            Self::Audio => "audio",
            Self::Sidecar => "sidecar",
            Self::Other => "other",
        }
    }

    /// What `{kind}` renders as in a layout.
    #[must_use]
    pub fn folder(self) -> &'static str {
        match self {
            Self::Raw | Self::Photo => "Photos",
            Self::Video => "Video",
            Self::Audio => "Audio",
            Self::Sidecar | Self::Other => "Other",
        }
    }
}

impl fmt::Display for Kind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.pad(self.as_str())
    }
}

impl FromStr for Kind {
    type Err = String;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        Self::ALL
            .into_iter()
            .find(|kind| kind.as_str().eq_ignore_ascii_case(text))
            .ok_or_else(|| {
                format!("unknown kind `{text}` (use raw, photo, video, audio, sidecar or other)")
            })
    }
}

/// Splits a file name into stem and extension. The dot of a hidden file does
/// not start an extension.
pub(crate) fn split_name(name: &str) -> (&str, Option<&str>) {
    match name.rfind('.') {
        Some(dot) if dot > 0 && dot + 1 < name.len() => (&name[..dot], Some(&name[dot + 1..])),
        _ => (name, None),
    }
}

pub(crate) fn extension(name: &str) -> Option<&str> {
    split_name(name).1
}

/// Files and folders that macOS, Windows or FrameHarbor itself leaves on a
/// volume. They are not the photographer's data.
pub(crate) const SYSTEM_ENTRIES: [&str; 8] = [
    ".DS_Store",
    ".Spotlight-V100",
    ".fseventsd",
    ".Trashes",
    ".TemporaryItems",
    "System Volume Information",
    "$RECYCLE.BIN",
    ".frameharbor",
];

pub(crate) fn is_system_entry(name: &str) -> bool {
    name.starts_with("._")
        || SYSTEM_ENTRIES
            .iter()
            .any(|entry| name.eq_ignore_ascii_case(entry))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_by_extension_in_any_case() {
        let cases = [
            ("IMG_0001.CR3", Kind::Raw),
            ("img_0001.cr3", Kind::Raw),
            ("DSCF0001.RAF", Kind::Raw),
            ("IMG_0001.JPG", Kind::Photo),
            ("IMG_0001.HIF", Kind::Photo),
            ("C0001.MP4", Kind::Video),
            ("GX010001.LRV", Kind::Video),
            ("ZOOM0001.WAV", Kind::Audio),
            ("C0001M01.XML", Kind::Sidecar),
            ("DJI_0001.LRF", Kind::Sidecar),
            ("AUTPRINT.MRK", Kind::Other),
            ("README", Kind::Other),
            ("trailing.", Kind::Other),
            (".jpg", Kind::Other),
            ("archive.jpg.zip", Kind::Other),
        ];
        for (name, kind) in cases {
            assert_eq!(Kind::of_file(name), kind, "{name}");
        }
    }

    #[test]
    fn every_kind_parses_from_its_own_name() {
        for kind in Kind::ALL {
            assert_eq!(kind.as_str().parse(), Ok(kind));
        }
        assert!("pictures".parse::<Kind>().is_err());
    }

    #[test]
    fn system_entries_are_recognised_without_catching_lookalikes() {
        for name in [
            ".DS_Store",
            "._IMG_0001.JPG",
            "$RECYCLE.BIN",
            ".frameharbor",
        ] {
            assert!(is_system_entry(name), "{name}");
        }
        for name in [".hidden.jpg", "DS_Store", "frameharbor", "Trashes"] {
            assert!(!is_system_entry(name), "{name}");
        }
    }
}
