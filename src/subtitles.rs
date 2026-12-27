use anyhow::{Context, Result, bail};
use std::path::{Path, PathBuf};

pub const MAX_SUBTITLE_BYTES: u64 = 2 * 1024 * 1024;

#[derive(Clone, Debug, PartialEq)]
pub struct SubtitleCue {
    pub start_seconds: f64,
    pub end_seconds: f64,
    pub text: String,
}

fn parse_timestamp(input: &str) -> Option<f64> {
    let token = input.trim().split_whitespace().next()?.replace(',', ".");
    let parts = token.split('.').collect::<Vec<_>>();
    if parts.len() > 2 {
        return None;
    }
    let time_parts = parts[0].split(':').collect::<Vec<_>>();
    let (hours, minutes, seconds) = match time_parts.as_slice() {
        [minutes, seconds] => (
            0.0,
            minutes.parse::<f64>().ok()?,
            seconds.parse::<f64>().ok()?,
        ),
        [hours, minutes, seconds] => (
            hours.parse::<f64>().ok()?,
            minutes.parse::<f64>().ok()?,
            seconds.parse::<f64>().ok()?,
        ),
        _ => return None,
    };
    let fraction = parts
        .get(1)
        .and_then(|fraction| format!("0.{fraction}").parse::<f64>().ok())
        .unwrap_or(0.0);
    Some(hours * 3600.0 + minutes * 60.0 + seconds + fraction)
}

fn strip_subtitle_markup(input: &str) -> String {
    let mut output = String::with_capacity(input.len());
    let mut inside_tag = false;
    for character in input.chars() {
        match character {
            '<' => inside_tag = true,
            '>' if inside_tag => inside_tag = false,
            _ if !inside_tag => output.push(character),
            _ => {}
        }
    }
    output
        .replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&apos;", "'")
}

pub fn parse_subtitles(input: &str) -> Vec<SubtitleCue> {
    let normalized = input.replace("\r\n", "\n").replace('\r', "\n");
    let mut cues = Vec::new();
    for block in normalized.split("\n\n") {
        let lines = block
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty())
            .collect::<Vec<_>>();
        let Some(timing_index) = lines.iter().position(|line| line.contains("-->")) else {
            continue;
        };
        let Some((start, end)) = lines[timing_index].split_once("-->") else {
            continue;
        };
        let (Some(start_seconds), Some(end_seconds)) =
            (parse_timestamp(start), parse_timestamp(end))
        else {
            continue;
        };
        if end_seconds <= start_seconds {
            continue;
        }
        let text = lines[timing_index + 1..]
            .iter()
            .map(|line| strip_subtitle_markup(line))
            .filter(|line| !line.trim().is_empty())
            .collect::<Vec<_>>()
            .join("\n");
        if !text.is_empty() {
            cues.push(SubtitleCue {
                start_seconds,
                end_seconds,
                text,
            });
        }
    }
    cues.sort_by(|left, right| {
        left.start_seconds
            .total_cmp(&right.start_seconds)
            .then(left.end_seconds.total_cmp(&right.end_seconds))
    });
    cues.dedup_by(|left, right| {
        left.start_seconds == right.start_seconds
            && left.end_seconds == right.end_seconds
            && left.text == right.text
    });
    cues
}

pub fn active_subtitle_text(cues: &[SubtitleCue], position_seconds: f64) -> Option<&str> {
    cues.iter()
        .rev()
        .find(|cue| cue.start_seconds <= position_seconds && position_seconds < cue.end_seconds)
        .map(|cue| cue.text.as_str())
}

pub fn read_subtitle_file(path: &Path) -> Result<Vec<SubtitleCue>> {
    let metadata = std::fs::metadata(path)
        .with_context(|| format!("failed to inspect subtitle file {}", path.display()))?;
    if metadata.len() > MAX_SUBTITLE_BYTES {
        bail!(
            "subtitle file exceeds the {} MiB safety limit",
            MAX_SUBTITLE_BYTES / 1024 / 1024
        );
    }
    let bytes = std::fs::read(path)
        .with_context(|| format!("failed to read subtitle file {}", path.display()))?;
    let text = String::from_utf8_lossy(&bytes);
    Ok(parse_subtitles(&text))
}

pub fn subtitle_sidecar_path(objects_directory: &Path, asset_id: &str) -> Option<PathBuf> {
    ["vtt", "srt"]
        .into_iter()
        .map(|extension| objects_directory.join(format!("{asset_id}.subtitles.{extension}")))
        .find(|path| path.is_file())
}

pub fn remove_subtitle_sidecars(objects_directory: &Path, asset_id: &str) {
    for extension in ["vtt", "srt"] {
        let _ = std::fs::remove_file(
            objects_directory.join(format!("{asset_id}.subtitles.{extension}")),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_srt_and_vtt_cues() {
        let srt = "1\n00:00:01,250 --> 00:00:03,000\n<i>Hello</i> &amp; welcome\n\n2\n00:00:04,000 --> 00:00:05,500\nSecond\nline\n";
        let cues = parse_subtitles(srt);
        assert_eq!(cues.len(), 2);
        assert_eq!(cues[0].start_seconds, 1.25);
        assert_eq!(cues[0].end_seconds, 3.0);
        assert_eq!(cues[0].text, "Hello & welcome");
        assert_eq!(cues[1].text, "Second\nline");
        assert_eq!(active_subtitle_text(&cues, 1.3), Some("Hello & welcome"));
        assert_eq!(active_subtitle_text(&cues, 3.0), None);
        assert_eq!(active_subtitle_text(&cues, 5.4), Some("Second\nline"));

        let vtt = "WEBVTT\n\nintro\n00:00.500 --> 00:02.000 position:10% line-left\n<v Voice>VTT cue</v>\n\nNOTE ignored\n\n00:04.000 --> 00:05.000\nLater\n";
        let cues = parse_subtitles(vtt);
        assert_eq!(cues.len(), 2);
        assert_eq!(cues[0].start_seconds, 0.5);
        assert_eq!(cues[0].text, "VTT cue");
        assert_eq!(cues[1].text, "Later");
    }

    #[test]
    fn rejects_invalid_or_reversed_cues() {
        assert!(parse_subtitles("1\n00:00:02,000 --> 00:00:01,000\nBad\n").is_empty());
        assert!(parse_subtitles("not subtitles").is_empty());
    }
}
