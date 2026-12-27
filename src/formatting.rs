pub(crate) fn csv_escape(value: &str) -> String {
    if value.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", value.replace('"', "\"\""))
    } else {
        value.to_string()
    }
}

pub(crate) fn parse_hex(color: &str) -> Option<u32> {
    let hex = color.trim_start_matches('#');
    if hex.len() == 6 {
        u32::from_str_radix(hex, 16).ok()
    } else {
        None
    }
}

pub(crate) fn format_duration(seconds: f64) -> String {
    let total = seconds.round() as u64;
    let hours = total / 3600;
    let minutes = (total % 3600) / 60;
    let seconds = total % 60;
    if hours > 0 {
        format!("{hours}:{minutes:02}:{seconds:02}")
    } else {
        format!("{minutes}:{seconds:02}")
    }
}

pub(crate) fn format_size(bytes: u64) -> String {
    const UNITS: &[&str] = &["B", "KB", "MB", "GB", "TB"];
    let mut size = bytes as f64;
    let mut unit = 0;
    while size >= 1024.0 && unit + 1 < UNITS.len() {
        size /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{} {}", bytes, UNITS[unit])
    } else {
        format!("{size:.1} {}", UNITS[unit])
    }
}

#[cfg(test)]
mod tests {
    use super::{csv_escape, format_duration, format_size, parse_hex};

    #[test]
    fn formats_duration_size_csv_and_hex() {
        assert_eq!(format_duration(3723.0), "1:02:03");
        assert_eq!(format_size(1536), "1.5 KB");
        assert_eq!(csv_escape("a,\"b\"\n"), "\"a,\"\"b\"\"\n\"");
        assert_eq!(parse_hex("#0087ef"), Some(0x0087ef));
        assert_eq!(parse_hex("bad"), None);
    }
}
