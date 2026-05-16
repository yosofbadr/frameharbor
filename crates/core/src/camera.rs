//! Finds out which camera wrote a set of images from their EXIF data.

use std::fs::File;
use std::io::{self, BufReader, Cursor, Read, Seek, SeekFrom};
use std::path::Path;

use exif::{Exif, In, Reader, Tag};

/// Make and model sit near the start of every format read here. The limit
/// keeps a 60 MB raw file from being read in full for two strings.
const HEADER_BYTES: u64 = 1 << 20;

const SAMPLES: usize = 5;

/// Reads a few images spread over `paths` and returns the most common label.
pub(crate) fn detect<'a>(root: &Path, paths: impl Iterator<Item = &'a str>) -> Option<String> {
    let paths: Vec<&str> = paths.collect();
    let step = paths.len().div_ceil(SAMPLES).max(1);
    let labels: Vec<String> = paths
        .into_iter()
        .step_by(step)
        .filter_map(|path| label_of(&root.join(path)))
        .collect();
    let count = |label: &String| labels.iter().filter(|other| *other == label).count();
    // `max_by_key` keeps the last of equals; reversed, a tie goes to the first.
    labels
        .iter()
        .rev()
        .max_by_key(|label| count(label))
        .cloned()
}

fn label_of(path: &Path) -> Option<String> {
    let exif = read_exif(File::open(path).ok()?)?;
    let text = |tag| {
        let field = exif.get_field(tag, In::PRIMARY)?;
        let exif::Value::Ascii(lines) = &field.value else {
            return None;
        };
        let text = String::from_utf8_lossy(lines.first()?);
        let text = text.trim_matches(|c: char| c.is_whitespace() || c == '\0');
        (!text.is_empty()).then(|| text.to_owned())
    };
    label(text(Tag::Make).as_deref(), text(Tag::Model).as_deref())
}

fn read_exif(mut file: File) -> Option<Exif> {
    let mut magic = [0; 16];
    file.read_exact(&mut magic).ok()?;
    file.seek(SeekFrom::Start(0)).ok()?;
    let mut header = || {
        let mut bytes = Vec::new();
        (&mut file)
            .take(HEADER_BYTES)
            .read_to_end(&mut bytes)
            .ok()?;
        Some(bytes)
    };
    match &magic {
        [b'I', b'I', ..] | [b'M', b'M', ..] => read_tiff(header()?),
        [_, _, _, _, b'f', b't', b'y', b'p', b'c', b'r', b'x', ..] => {
            read_tiff(canon_cr3_tiff(&header()?)?)
        }
        magic if magic.starts_with(b"FUJIFILMCCD-RAW") => {
            read_container(Cursor::new(fujifilm_raf_jpeg(&header()?)?))
        }
        _ => read_container(BufReader::new(file)),
    }
}

fn read_container(mut reader: impl io::BufRead + Seek) -> Option<Exif> {
    Reader::new().read_from_container(&mut reader).ok()
}

/// Parses a TIFF header that may point past the end of what was read.
fn read_tiff(bytes: Vec<u8>) -> Option<Exif> {
    Reader::new()
        .continue_on_error(true)
        .read_raw(bytes)
        .or_else(|error| error.distill_partial_result(|_| ()))
        .ok()
}

/// A CR3 is an MP4-style container. Its `CMT1` box holds IFD0 as plain TIFF.
fn canon_cr3_tiff(header: &[u8]) -> Option<Vec<u8>> {
    let tag = header.windows(4).position(|window| window == b"CMT1")?;
    let length = header.get(tag.checked_sub(4)?..tag)?;
    let length = u32::from_be_bytes(length.try_into().ok()?) as usize;
    let end = (tag - 4).checked_add(length)?.min(header.len());
    header.get(tag + 4..end).map(<[u8]>::to_vec)
}

/// A RAF starts with a preview JPEG that carries the EXIF data. Its offset is
/// stored at byte 84.
fn fujifilm_raf_jpeg(header: &[u8]) -> Option<Vec<u8>> {
    let offset = u32::from_be_bytes(header.get(84..88)?.try_into().ok()?) as usize;
    header.get(offset..).map(<[u8]>::to_vec)
}

/// Joins make and model without repeating the brand: `Canon` and
/// `Canon EOS R5` give `Canon EOS R5`, `SONY` and `ILCE-7M4` give
/// `Sony ILCE-7M4`.
fn label(make: Option<&str>, model: Option<&str>) -> Option<String> {
    let brand = make.map(brand);
    let Some(model) = model else {
        return brand.map(str::to_owned);
    };
    let Some(brand) = brand else {
        return Some(model.to_owned());
    };
    let repeats_brand = model
        .get(..brand.len())
        .is_some_and(|start| start.eq_ignore_ascii_case(brand));
    let model = if repeats_brand {
        model[brand.len()..].trim_start()
    } else {
        model
    };
    Some(format!("{brand} {model}").trim_end().to_owned())
}

/// The name people use for a maker, from the legal name in EXIF.
fn brand(make: &str) -> &str {
    const BRANDS: [&str; 17] = [
        "Apple",
        "Canon",
        "DJI",
        "Fujifilm",
        "GoPro",
        "Hasselblad",
        "Insta360",
        "Kodak",
        "Leica",
        "Nikon",
        "Olympus",
        "Panasonic",
        "Pentax",
        "Ricoh",
        "Samsung",
        "Sigma",
        "Sony",
    ];
    if make.eq_ignore_ascii_case("OM Digital Solutions") {
        return "OM System";
    }
    let first_word = make.split_whitespace().next().unwrap_or(make);
    BRANDS
        .into_iter()
        .find(|brand| brand.eq_ignore_ascii_case(first_word))
        .unwrap_or(make)
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    /// A little-endian TIFF with only Make and Model in IFD0.
    fn tiff(make: &str, model: &str) -> Vec<u8> {
        let strings = [format!("{make}\0"), format!("{model}\0")];
        let mut bytes = b"II*\0\x08\0\0\0\x02\0".to_vec();
        let mut offset = 8 + 2 + 2 * 12 + 4;
        for (tag, text) in [0x010F_u16, 0x0110].into_iter().zip(&strings) {
            bytes.extend(tag.to_le_bytes());
            bytes.extend(2_u16.to_le_bytes());
            bytes.extend((text.len() as u32).to_le_bytes());
            bytes.extend((offset as u32).to_le_bytes());
            offset += text.len();
        }
        bytes.extend([0; 4]);
        for text in strings {
            bytes.extend(text.into_bytes());
        }
        bytes
    }

    fn jpeg(tiff: &[u8]) -> Vec<u8> {
        let mut bytes = vec![0xFF, 0xD8, 0xFF, 0xE1];
        bytes.extend((tiff.len() as u16 + 8).to_be_bytes());
        bytes.extend(b"Exif\0\0");
        bytes.extend(tiff);
        bytes.extend([0xFF, 0xD9]);
        bytes
    }

    fn detect_in(files: &[(&str, Vec<u8>)]) -> Option<String> {
        let root = tempfile::tempdir().unwrap();
        for (name, bytes) in files {
            fs::write(root.path().join(name), bytes).unwrap();
        }
        detect(root.path(), files.iter().map(|(name, _)| *name))
    }

    #[test]
    fn reads_the_camera_from_each_supported_container() {
        let mut cr3 = b"\0\0\0\x18ftypcrx \0\0\0\0padding ".to_vec();
        let ifd = tiff("Canon", "Canon EOS R5");
        cr3.extend((ifd.len() as u32 + 8).to_be_bytes());
        cr3.extend(b"CMT1");
        cr3.extend(ifd);

        let mut raf = b"FUJIFILMCCD-RAW ".to_vec();
        raf.resize(84, 0);
        raf.extend(100_u32.to_be_bytes());
        raf.resize(100, 0);
        raf.extend(jpeg(&tiff("FUJIFILM", "X-T5")));

        let cases = [
            ("a.JPG", jpeg(&tiff("SONY", "ILCE-7M4")), "Sony ILCE-7M4"),
            ("a.NEF", tiff("NIKON CORPORATION", "NIKON Z 8"), "Nikon Z 8"),
            ("a.CR3", cr3, "Canon EOS R5"),
            ("a.RAF", raf, "Fujifilm X-T5"),
        ];
        for (name, bytes, expected) in cases {
            assert_eq!(
                detect_in(&[(name, bytes)]).as_deref(),
                Some(expected),
                "{name}"
            );
        }
    }

    #[test]
    fn the_most_common_camera_wins_and_unreadable_files_are_ignored() {
        let files = [
            ("1.JPG", b"not a jpeg".to_vec()),
            ("2.JPG", jpeg(&tiff("SONY", "ILCE-7M4"))),
            ("3.JPG", jpeg(&tiff("Canon", "Canon EOS R5"))),
            ("4.JPG", jpeg(&tiff("Canon", "Canon EOS R5"))),
        ];
        assert_eq!(detect_in(&files).as_deref(), Some("Canon EOS R5"));
        assert_eq!(detect_in(&files[..1]), None);
    }

    #[test]
    fn labels_do_not_repeat_the_brand() {
        let cases = [
            (Some("OM Digital Solutions"), Some("OM-1"), "OM System OM-1"),
            (Some("LEICA CAMERA AG"), Some("LEICA Q3"), "Leica Q3"),
            (Some("Phase One"), Some("IQ4"), "Phase One IQ4"),
            (Some("Canon"), None, "Canon"),
            (None, Some("Pinhole"), "Pinhole"),
        ];
        for (make, model, expected) in cases {
            assert_eq!(label(make, model).as_deref(), Some(expected));
        }
        assert_eq!(label(None, None), None);
    }
}
