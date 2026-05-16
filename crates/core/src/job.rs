use std::fmt;
use std::hash::{BuildHasher, RandomState};
use std::str::FromStr;

use jiff::Timestamp;
use serde::{Deserialize, Serialize};

use crate::ingest::Progress;
use crate::source::Source;
use crate::time::LocalTime;

const ALPHABET: &[u8; 32] = b"abcdefghijklmnopqrstuvwxyz234567";
const PARTIAL_SUFFIX: &str = ".fhpart";

/// `YYYYMMDD-HHMMSS-xxxx`: sorts by start time and is safe in a file name.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct JobId(String);

impl JobId {
    #[must_use]
    pub fn generate() -> Self {
        // Every `RandomState` is seeded by the operating system.
        let random = RandomState::new().hash_one(());
        let suffix: String = (0..4)
            .map(|place| char::from(ALPHABET[(random >> (place * 5)) as usize % ALPHABET.len()]))
            .collect();
        let time = Timestamp::now().strftime("%Y%m%d-%H%M%S");
        Self(format!("{time}-{suffix}"))
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// The temporary name of a file while this job writes it.
    pub(crate) fn partial_name(&self, file_name: &str) -> String {
        // The suffix can push a very long name over the limit of 255 bytes.
        // Hashing the part that is cut keeps two such names apart.
        const MAX_NAME: usize = 200;
        let end = file_name.floor_char_boundary(MAX_NAME);
        let (kept, cut) = file_name.split_at(end);
        if cut.is_empty() {
            format!(".{kept}.{self}{PARTIAL_SUFFIX}")
        } else {
            let digest = blake3::hash(cut.as_bytes()).to_hex();
            format!(".{kept}~{}.{self}{PARTIAL_SUFFIX}", &digest[..8])
        }
    }

    /// The job that left a temporary file, or `None` for any other file.
    pub(crate) fn of_partial(name: &str) -> Option<Self> {
        let (_, id) = name
            .strip_prefix('.')?
            .strip_suffix(PARTIAL_SUFFIX)?
            .rsplit_once('.')?;
        id.parse().ok()
    }
}

impl fmt::Display for JobId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.pad(&self.0)
    }
}

impl FromStr for JobId {
    type Err = String;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let digits = |part: &str, count| {
            part.len() == count && part.bytes().all(|byte| byte.is_ascii_digit())
        };
        let valid = matches!(
            text.split('-').collect::<Vec<_>>()[..],
            [date, time, suffix]
                if digits(date, 8)
                    && digits(time, 6)
                    && suffix.len() == 4
                    && suffix.bytes().all(|byte| ALPHABET.contains(&byte))
        );
        if valid {
            Ok(Self(text.to_owned()))
        } else {
            Err(format!("`{text}` is not a job id"))
        }
    }
}

impl TryFrom<String> for JobId {
    type Error = String;

    fn try_from(text: String) -> Result<Self, Self::Error> {
        text.parse()
    }
}

impl From<JobId> for String {
    fn from(id: JobId) -> Self {
        id.0
    }
}

/// A running ingest, as other processes see it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Job {
    pub job_id: JobId,
    pub pid: u32,
    pub started_at: LocalTime,
    pub source: Source,
    pub destinations: Vec<String>,
    pub progress: Progress,
}

/// The document `frameharbor status --json` prints.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct JobList {
    pub jobs: Vec<Job>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generated_ids_are_valid_and_differ() {
        let ids: Vec<JobId> = (0..8).map(|_| JobId::generate()).collect();
        for id in &ids {
            assert_eq!(id.as_str().parse().as_ref(), Ok(id));
        }
        assert!(ids.iter().any(|id| *id != ids[0]));
    }

    #[test]
    fn rejects_anything_that_could_be_a_path() {
        for text in [
            "",
            "../config",
            "20260513-141502-x7k",
            "20260513-141502-X7K2",
        ] {
            assert!(text.parse::<JobId>().is_err(), "{text}");
        }
    }

    #[test]
    fn partial_names_lead_back_to_their_job() {
        let id: JobId = "20260513-141502-x7k2".parse().unwrap();
        let name = id.partial_name("IMG_0001.CR3");
        assert_eq!(name, ".IMG_0001.CR3.20260513-141502-x7k2.fhpart");
        assert_eq!(JobId::of_partial(&name), Some(id.clone()));
        for other in [
            "IMG_0001.CR3",
            ".notes.fhpart",
            "a.20260513-141502-x7k2.fhpart",
        ] {
            assert_eq!(JobId::of_partial(other), None, "{other}");
        }

        let long = "é".repeat(126);
        let (a, b) = (
            id.partial_name(&format!("{long}a")),
            id.partial_name(&format!("{long}b")),
        );
        assert!(a.len() <= 255);
        assert_ne!(a, b);
        assert_eq!(JobId::of_partial(&a), Some(id));
    }
}
