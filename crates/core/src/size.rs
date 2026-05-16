/// Formats a byte count the way Finder does: decimal units, no trailing zeros.
#[must_use]
pub fn human_size(bytes: u64) -> String {
    const UNITS: [(f64, &str, usize); 4] = [
        (1e12, "TB", 2),
        (1e9, "GB", 2),
        (1e6, "MB", 1),
        (1e3, "KB", 0),
    ];
    let value = bytes as f64;
    for (scale, unit, decimals) in UNITS {
        // 999 999 bytes read better as "1 MB" than as "1000 KB".
        if value >= scale * 0.9995 {
            let number = format!("{:.decimals$}", value / scale);
            let number = if decimals > 0 {
                number.trim_end_matches('0').trim_end_matches('.')
            } else {
                &number
            };
            return format!("{number} {unit}");
        }
    }
    match bytes {
        1 => "1 byte".to_owned(),
        _ => format!("{bytes} bytes"),
    }
}

#[cfg(test)]
mod tests {
    use super::human_size;

    #[test]
    fn sizes_match_finder() {
        let cases = [
            (0, "0 bytes"),
            (1, "1 byte"),
            (999, "999 bytes"),
            (4_096, "4 KB"),
            (999_999, "1 MB"),
            (1_048_576, "1 MB"),
            (10_485_760, "10.5 MB"),
            (1_396_703_232, "1.4 GB"),
            (1_281_355_776, "1.28 GB"),
            (127_999_672_320, "128 GB"),
            (2_000_398_934_016, "2 TB"),
        ];
        for (bytes, expected) in cases {
            assert_eq!(human_size(bytes), expected, "{bytes} bytes");
        }
    }
}
