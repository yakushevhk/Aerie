use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::cell::RefCell;
use std::collections::hash_map::DefaultHasher;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::hash::{Hash, Hasher};
use std::path::PathBuf;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Asset {
    pub id: String,
    pub name: String,
    pub managed_path: PathBuf,
    pub thumbnail_path: Option<PathBuf>,
    pub original_path: Option<String>,
    pub url: String,
    #[serde(default)]
    pub attribution: Option<String>,
    #[serde(default)]
    pub license: Option<String>,
    pub extension: String,
    pub mime: String,
    pub size_bytes: u64,
    #[serde(default)]
    pub duration_seconds: Option<f64>,
    #[serde(default)]
    pub camera: Option<String>,
    #[serde(default)]
    pub iso: Option<f64>,
    #[serde(default)]
    pub aperture: Option<f64>,
    #[serde(default)]
    pub focal_length: Option<f64>,
    #[serde(default)]
    pub shutter_speed: Option<f64>,
    #[serde(default)]
    pub captured_at: Option<DateTime<Utc>>,
    #[serde(default)]
    pub bpm: Option<f64>,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub rating: u8,
    pub notes: String,
    pub tags: Vec<String>,
    pub folders: Vec<String>,
    #[serde(default)]
    pub order: BTreeMap<String, f64>,
    #[serde(default)]
    pub pinned: BTreeMap<String, i64>,
    pub palette: Vec<String>,
    #[serde(default)]
    pub palette_ratios: Vec<f64>,
    pub sha256: String,
    pub imported_at: DateTime<Utc>,
    pub modified_at: Option<DateTime<Utc>>,
    pub trashed: bool,
}

#[derive(Debug, Default)]
pub struct DuplicateHashCache {
    cached: RefCell<Option<(u64, HashSet<String>)>>,
}

impl DuplicateHashCache {
    pub fn hashes(
        &self,
        signature: u64,
        compute: impl FnOnce() -> HashSet<String>,
    ) -> HashSet<String> {
        if let Some((cached_signature, hashes)) = &*self.cached.borrow()
            && *cached_signature == signature
        {
            return hashes.clone();
        }
        let hashes = compute();
        *self.cached.borrow_mut() = Some((signature, hashes.clone()));
        hashes
    }
}

pub fn exact_duplicate_hashes<'a>(assets: impl Iterator<Item = &'a Asset>) -> HashSet<String> {
    let mut counts = HashMap::new();
    for asset in assets {
        if !asset.trashed {
            *counts.entry(asset.sha256.clone()).or_insert(0usize) += 1;
        }
    }
    counts
        .into_iter()
        .filter(|(_, count)| *count > 1)
        .map(|(hash, _)| hash)
        .collect()
}

impl Asset {
    pub fn is_image(&self) -> bool {
        matches!(
            self.extension.as_str(),
            "jpg"
                | "jpeg"
                | "jpe"
                | "jfif"
                | "png"
                | "gif"
                | "webp"
                | "bmp"
                | "ico"
                | "tif"
                | "tiff"
                | "avif"
                | "jxl"
                | "heic"
                | "heif"
                | "hif"
                | "icns"
                | "hdr"
                | "exr"
                | "tga"
                | "dds"
                | "insp"
                | "svg"
        )
    }

    pub fn is_video(&self) -> bool {
        matches!(
            self.extension.as_str(),
            "mp4"
                | "mov"
                | "webm"
                | "mkv"
                | "m4v"
                | "avi"
                | "flv"
                | "ts"
                | "mts"
                | "m2ts"
                | "3gp"
                | "mpg"
                | "wmv"
                | "f4v"
                | "360"
                | "afx"
                | "eva"
                | "vap"
        )
    }

    pub fn is_audio(&self) -> bool {
        matches!(
            self.extension.as_str(),
            "mp3" | "wav" | "flac" | "aac" | "m4a" | "ogg"
        )
    }

    pub fn is_font(&self) -> bool {
        matches!(
            self.extension.as_str(),
            "ttf" | "ttc" | "otf" | "woff" | "woff2"
        )
    }

    pub fn is_document(&self) -> bool {
        matches!(
            self.extension.as_str(),
            "pdf"
                | "txt"
                | "md"
                | "doc"
                | "docx"
                | "xls"
                | "xlsx"
                | "ppt"
                | "pptx"
                | "potx"
                | "key"
                | "pages"
                | "numbers"
                | "number"
                | "csv"
                | "epub"
        )
    }

    pub fn is_design(&self) -> bool {
        matches!(
            self.extension.as_str(),
            "psd"
                | "psdt"
                | "psb"
                | "ai"
                | "ait"
                | "eps"
                | "sketch"
                | "fig"
                | "xd"
                | "afphoto"
                | "afdesign"
                | "afpub"
                | "af"
                | "cdr"
                | "graffle"
                | "xmind"
                | "mindnode"
                | "eddx"
                | "emmx"
                | "clip"
                | "pxd"
                | "ps"
                | "skt"
                | "indd"
                | "indt"
                | "idml"
                | "prd"
        )
    }

    pub fn is_model(&self) -> bool {
        matches!(
            self.extension.as_str(),
            "glb"
                | "obj"
                | "fbx"
                | "3ds"
                | "3mf"
                | "dae"
                | "ifc"
                | "ply"
                | "stl"
                | "c4d"
                | "blend"
                | "skp"
                | "dwg"
        )
    }

    pub fn is_raw(&self) -> bool {
        matches!(
            self.extension.as_str(),
            "cr2"
                | "cr3"
                | "crw"
                | "nef"
                | "nrw"
                | "arw"
                | "dng"
                | "rw2"
                | "orf"
                | "raf"
                | "raw"
                | "3fr"
                | "erf"
                | "srw"
                | "sr2"
                | "pef"
                | "x3f"
                | "mrw"
        )
    }

    pub fn is_bookmark(&self) -> bool {
        matches!(self.extension.as_str(), "url" | "html" | "mhtml")
    }

    pub fn kind(&self) -> &'static str {
        if self.is_image() {
            "Image"
        } else if self.is_video() {
            "Video"
        } else if self.is_audio() {
            "Audio"
        } else if self.is_font() {
            "Font"
        } else if self.is_document() {
            "Document"
        } else if self.is_design() {
            "Design"
        } else if self.is_model() {
            "3D model"
        } else if self.is_raw() {
            "RAW"
        } else if self.is_bookmark() {
            "Bookmark"
        } else {
            "File"
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum SidebarSelection {
    All,
    Unfiled,
    Untagged,
    Trash,
    Recent,
    Random,
    FiveStars,
    Duplicates,
    SmartFolder(String),
    Folder(String),
    Tag(String),
    TagGroup(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum SortMode {
    Newest,
    Oldest,
    Name,
    Size,
    Rating,
    Duration,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum KindFilter {
    All,
    Image,
    Video,
    Audio,
    Font,
    Document,
    Design,
    Model,
    Raw,
    Bookmark,
    File,
}

impl KindFilter {
    pub fn matches(self, asset: &Asset) -> bool {
        match self {
            Self::All => true,
            Self::Image => asset.is_image(),
            Self::Video => asset.is_video(),
            Self::Audio => asset.is_audio(),
            Self::Font => asset.is_font(),
            Self::Document => asset.is_document(),
            Self::Design => asset.is_design(),
            Self::Model => asset.is_model(),
            Self::Raw => asset.is_raw(),
            Self::Bookmark => asset.is_bookmark(),
            Self::File => {
                !asset.is_image()
                    && !asset.is_video()
                    && !asset.is_audio()
                    && !asset.is_font()
                    && !asset.is_document()
                    && !asset.is_design()
                    && !asset.is_model()
                    && !asset.is_raw()
                    && !asset.is_bookmark()
            }
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::All => "All types",
            Self::Image => "Images",
            Self::Video => "Video",
            Self::Audio => "Audio",
            Self::Font => "Fonts",
            Self::Document => "Documents",
            Self::Design => "Design",
            Self::Model => "3D",
            Self::Raw => "RAW",
            Self::Bookmark => "Bookmarks",
            Self::File => "Files",
        }
    }

    pub fn next(self) -> Self {
        match self {
            Self::All => Self::Image,
            Self::Image => Self::Video,
            Self::Video => Self::Audio,
            Self::Audio => Self::Font,
            Self::Font => Self::Document,
            Self::Document => Self::Design,
            Self::Design => Self::Model,
            Self::Model => Self::Raw,
            Self::Raw => Self::Bookmark,
            Self::Bookmark => Self::File,
            Self::File => Self::All,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct FolderEntry {
    pub id: String,
    pub name: String,
    pub parent: Option<String>,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub password: Option<String>,
    #[serde(default)]
    pub password_tips: Option<String>,
    #[serde(default)]
    pub cover_id: Option<String>,
    #[serde(default)]
    pub order_by: Option<String>,
    #[serde(default)]
    pub sort_increase: Option<bool>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct TagEntry {
    pub name: String,
    pub starred: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct QuickAccessItem {
    #[serde(rename = "type")]
    pub kind: String,
    pub id: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct TagGroup {
    pub id: String,
    pub name: String,
    pub tags: Vec<String>,
    #[serde(default)]
    pub color: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Comment {
    pub id: String,
    pub asset_id: String,
    pub text: String,
    #[serde(default)]
    pub x: Option<f64>,
    #[serde(default)]
    pub y: Option<f64>,
    #[serde(default)]
    pub width: Option<f64>,
    #[serde(default)]
    pub height: Option<f64>,
    #[serde(default)]
    pub duration: Option<f64>,
    pub created_at: DateTime<Utc>,
    pub updated_at: Option<DateTime<Utc>>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SmartFolder {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub parent: Option<String>,
    #[serde(default)]
    pub match_any: bool,
    #[serde(default)]
    pub rules: Vec<SmartRule>,
    #[serde(default)]
    pub conditions: Vec<SmartCondition>,
    #[serde(default)]
    pub order_by: Option<String>,
    #[serde(default)]
    pub sort_increase: Option<bool>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SmartCondition {
    #[serde(default)]
    pub rules: Vec<SmartRule>,
    #[serde(default = "default_condition_match", rename = "match")]
    pub match_mode: String,
    #[serde(default = "default_condition_boolean")]
    pub boolean: String,
}

fn default_condition_match() -> String {
    "OR".into()
}

fn default_condition_boolean() -> String {
    "TRUE".into()
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SmartRule {
    pub field: String,
    pub op: String,
    #[serde(default)]
    pub value: String,
}

impl SmartFolder {
    pub fn matches(
        &self,
        asset: &Asset,
        duplicate_hashes: &std::collections::HashSet<String>,
    ) -> bool {
        if !self.conditions.is_empty() {
            return self.conditions.iter().all(|condition| {
                let matched = if condition.rules.is_empty() {
                    false
                } else {
                    let matches = condition
                        .rules
                        .iter()
                        .map(|rule| rule.matches(asset, duplicate_hashes));
                    if condition.match_mode.eq_ignore_ascii_case("AND") {
                        matches.fold(true, |acc, value| acc && value)
                    } else {
                        matches.fold(false, |acc, value| acc || value)
                    }
                };
                if condition.boolean.eq_ignore_ascii_case("FALSE") {
                    !matched
                } else {
                    matched
                }
            });
        }
        if self.rules.is_empty() {
            return false;
        }
        let matches = self
            .rules
            .iter()
            .map(|rule| rule.matches(asset, duplicate_hashes));
        if self.match_any {
            matches.fold(false, |acc, value| acc || value)
        } else {
            matches.fold(true, |acc, value| acc && value)
        }
    }

    pub fn matches_in_catalog(
        &self,
        asset: &Asset,
        duplicate_hashes: &std::collections::HashSet<String>,
        catalog: &[SmartFolder],
    ) -> bool {
        self.matches_in_catalog_depth(asset, duplicate_hashes, catalog, 0)
    }

    fn matches_in_catalog_depth(
        &self,
        asset: &Asset,
        duplicate_hashes: &std::collections::HashSet<String>,
        catalog: &[SmartFolder],
        depth: usize,
    ) -> bool {
        if depth > 24 || !self.matches(asset, duplicate_hashes) {
            return false;
        }
        let Some(parent_id) = &self.parent else {
            return true;
        };
        catalog
            .iter()
            .find(|folder| &folder.id == parent_id)
            .is_none_or(|parent| {
                parent.matches_in_catalog_depth(asset, duplicate_hashes, catalog, depth + 1)
            })
    }
}

impl SmartRule {
    pub fn matches(
        &self,
        asset: &Asset,
        duplicate_hashes: &std::collections::HashSet<String>,
    ) -> bool {
        let field = self.field.as_str();
        let value = self.value.as_str();
        match field {
            "name" => compare_text(&asset.name, &self.op, value),
            "extension" | "ext" => compare_text(&asset.extension, &self.op, value),
            "mime" => compare_text(&asset.mime, &self.op, value),
            "notes" | "annotation" => compare_text(&asset.notes, &self.op, value),
            "url" => compare_text(&asset.url, &self.op, value),
            "type" => {
                let result = match value {
                    "video" | "videos" => asset.is_video(),
                    "audio" => asset.is_audio(),
                    "font" => asset.is_font(),
                    "powerpoint" => matches!(asset.extension.as_str(), "ppt" | "pptx" | "potx"),
                    "presentation" => matches!(asset.extension.as_str(), "ppt" | "key" | "pptx"),
                    "excel" => matches!(asset.extension.as_str(), "xls" | "xlsx"),
                    "word" => matches!(asset.extension.as_str(), "doc" | "docx"),
                    "url" => asset.extension == "url",
                    other => asset.extension == other,
                };
                compare_bool(result, &self.op, "true")
            }
            "kind" => compare_text(asset.kind(), &self.op, value),
            "color" => {
                if self.op == "grayscale" {
                    !asset.palette.is_empty()
                        && asset.palette.iter().enumerate().all(|(index, color)| {
                            asset
                                .palette_ratios
                                .get(index)
                                .is_none_or(|ratio| *ratio >= 0.02)
                                && parse_hex_color(color).is_some_and(|(r, g, b)| {
                                    (r - g).abs() < 8.0
                                        && (r - b).abs() < 8.0
                                        && (g - b).abs() < 8.0
                                })
                        })
                } else {
                    let threshold = if self.op == "accuracy" { 10.0 } else { 20.0 };
                    asset
                        .palette
                        .iter()
                        .take(2)
                        .enumerate()
                        .any(|(index, color)| {
                            color.eq_ignore_ascii_case(value)
                                || (asset
                                    .palette_ratios
                                    .get(index)
                                    .is_none_or(|ratio| *ratio > 33.0)
                                    && color_distance(color, value) < threshold)
                        })
                }
            }
            "tag" | "tags" => compare_list(&asset.tags, &self.op, value),
            "folder" | "folders" => compare_list(&asset.folders, &self.op, value),
            "rating" | "star" => {
                if self.op == "contains" || self.op == "contain" {
                    expected_values(value).iter().any(|expected| {
                        expected
                            .parse::<u8>()
                            .is_ok_and(|rating| rating == asset.rating)
                            || (expected == "none" && asset.rating == 0)
                    })
                } else {
                    compare_number(asset.rating as f64, &self.op, value)
                }
            }
            "width" => compare_option_number(asset.width.map(f64::from), &self.op, value),
            "height" => compare_option_number(asset.height.map(f64::from), &self.op, value),
            "size" | "size_bytes" | "fileSize" => {
                compare_number(asset.size_bytes as f64, &self.op, value)
            }
            "duration" | "duration_seconds" => {
                compare_option_number(asset.duration_seconds, &self.op, value)
            }
            "camera" => compare_text(asset.camera.as_deref().unwrap_or(""), &self.op, value),
            "iso" => compare_option_number(asset.iso, &self.op, value),
            "aperture" => compare_option_number(asset.aperture, &self.op, value),
            "focalLength" | "focal_length" => {
                compare_option_number(asset.focal_length, &self.op, value)
            }
            "shutter" | "shutter_speed" => {
                compare_option_number(asset.shutter_speed, &self.op, value)
            }
            "bpm" => compare_option_number(asset.bpm, &self.op, value),
            "trashed" | "isDeleted" => compare_bool(asset.trashed, &self.op, value),
            "fontActivated" => {
                let activated = dirs::home_dir().is_some_and(|home| {
                    home.join(".local/share/fonts/aerie")
                        .join(format!("{}.{}", asset.id, asset.extension))
                        .exists()
                });
                match self.op.as_str() {
                    "activate" => activated,
                    "deactivate" => !activated,
                    _ => compare_bool(activated, &self.op, value),
                }
            }
            "duplicate" => compare_bool(duplicate_hashes.contains(&asset.sha256), &self.op, value),
            "landscape" => compare_bool(
                match (asset.width, asset.height) {
                    (Some(width), Some(height)) => width > height,
                    _ => false,
                },
                &self.op,
                value,
            ),
            "portrait" => compare_bool(
                match (asset.width, asset.height) {
                    (Some(width), Some(height)) => height > width,
                    _ => false,
                },
                &self.op,
                value,
            ),
            "shape" => {
                let shape = match (asset.width, asset.height) {
                    (Some(width), Some(height)) if width > height => {
                        if width as f64 / height as f64 >= 2.5 {
                            "panoramic-landscape"
                        } else {
                            "landscape"
                        }
                    }
                    (Some(width), Some(height)) if height > width => {
                        if height as f64 / width as f64 >= 2.5 {
                            "panoramic-portrait"
                        } else {
                            "portrait"
                        }
                    }
                    (Some(_), Some(_)) => "square",
                    _ => "",
                };
                if value.contains(':') {
                    compare_bool(
                        match (asset.width, asset.height) {
                            (Some(width), Some(height)) => {
                                aspect_ratio_query_match(width, height, value)
                            }
                            _ => false,
                        },
                        &self.op,
                        "true",
                    )
                } else {
                    compare_text(shape, &self.op, value)
                }
            }
            "timestamp" => asset
                .captured_at
                .is_some_and(|captured| compare_date(captured, &self.op, value)),
            "createTime" | "btime" | "imported_at" => {
                compare_date(asset.imported_at, &self.op, value)
            }
            "mtime" | "modified_at" => asset
                .modified_at
                .is_some_and(|modified| compare_date(modified, &self.op, value)),
            "createdWithinDays" | "imported_within_days" => {
                let days = value.parse::<i64>().unwrap_or(0);
                let age = chrono::Utc::now() - asset.imported_at;
                age.num_days() <= days
            }
            "modified_within_days" => {
                let days = value.parse::<i64>().unwrap_or(0);
                asset
                    .modified_at
                    .is_some_and(|modified| (chrono::Utc::now() - modified).num_days() <= days)
            }
            _ => false,
        }
    }
}

fn compare_text(actual: &str, op: &str, expected: &str) -> bool {
    let actual_lower = actual.to_lowercase();
    let expected_lower = expected.to_lowercase();
    match op {
        "equals" | "=" | "is" | "equal" => actual_lower == expected_lower,
        "not_equals" | "!=" | "is_not" | "unequal" => actual_lower != expected_lower,
        "contains" | "contain" => actual_lower.contains(&expected_lower),
        "not_contains" | "uncontain" => !actual_lower.contains(&expected_lower),
        "starts_with" | "startWith" => actual_lower.starts_with(&expected_lower),
        "ends_with" | "endWith" => actual_lower.ends_with(&expected_lower),
        "empty" | "is_empty" => actual.is_empty(),
        "not_empty" | "not-empty" => !actual.is_empty(),
        "regex" => regex::Regex::new(expected).is_ok_and(|regex| regex.is_match(actual)),
        _ => compare_number(actual.parse().unwrap_or(f64::NAN), op, expected),
    }
}

fn compare_list(actual: &[String], op: &str, expected: &str) -> bool {
    match op {
        "empty" | "is_empty" | "not-empty" if op == "empty" || op == "is_empty" => {
            actual.is_empty()
        }
        "not_empty" | "not-empty" => !actual.is_empty(),
        "union" => expected_values(expected).iter().any(|expected| {
            actual
                .iter()
                .any(|value| value.eq_ignore_ascii_case(expected))
        }),
        "intersection" => expected_values(expected).iter().all(|expected| {
            actual
                .iter()
                .any(|value| value.eq_ignore_ascii_case(expected))
        }),
        "set_equal" => {
            let mut actual = actual
                .iter()
                .map(|value| value.to_lowercase())
                .collect::<Vec<_>>();
            let mut expected = expected_values(expected)
                .iter()
                .map(|value| value.to_lowercase())
                .collect::<Vec<_>>();
            actual.sort();
            expected.sort();
            actual == expected
        }
        "identity" => !expected_values(expected).iter().any(|expected| {
            actual
                .iter()
                .any(|value| value.eq_ignore_ascii_case(expected))
        }),
        "not_contains" | "not_equals" | "!=" | "uncontain" => !actual
            .iter()
            .any(|value| value.eq_ignore_ascii_case(expected)),
        _ => actual.iter().any(|value| compare_text(value, op, expected)),
    }
}

fn expected_values(value: &str) -> Vec<String> {
    if let Ok(values) = serde_json::from_str::<Vec<String>>(value) {
        return values;
    }
    if let Ok(values) = serde_json::from_str::<Vec<serde_json::Value>>(value) {
        return values
            .into_iter()
            .map(|value| match value {
                serde_json::Value::String(value) => value,
                other => other.to_string(),
            })
            .collect();
    }
    value
        .split(',')
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
        .collect()
}

fn compare_number<N: ToString>(actual: f64, op: &str, expected: N) -> bool {
    let expected_string = expected.to_string();
    if op == "between" {
        let values = expected_values(&expected_string)
            .iter()
            .filter_map(|value| value.parse::<f64>().ok())
            .collect::<Vec<_>>();
        return values.len() >= 2 && actual >= values[0] && actual <= values[1];
    }
    let expected = expected_string.parse::<f64>().unwrap_or(f64::NAN);
    match op {
        "equals" | "=" | "is" | "equal" => actual == expected,
        "not_equals" | "!=" | "is_not" | "unequal" => actual != expected,
        "gt" | ">" => actual > expected,
        "gte" | ">=" => actual >= expected,
        "lt" | "<" => actual < expected,
        "lte" | "<=" => actual <= expected,
        _ => false,
    }
}

fn compare_date(actual: chrono::DateTime<chrono::Utc>, op: &str, expected: &str) -> bool {
    if op == "within" {
        let days = expected.parse::<i64>().unwrap_or(0);
        return (chrono::Utc::now() - actual).num_days() <= days;
    }
    if op == "between" {
        let values = expected_values(expected);
        if values.len() < 2 {
            return false;
        }
        return parse_date(&values[0]).is_some_and(|start| actual >= start)
            && parse_date(&values[1]).is_some_and(|end| actual <= end + chrono::Duration::days(1));
    }
    let Some(expected_date) = parse_date(expected) else {
        return false;
    };
    match op {
        "on" | "equals" | "equal" => actual.date_naive() == expected_date.date_naive(),
        "before" => actual < expected_date + chrono::Duration::days(1),
        "after" => actual > expected_date,
        _ => false,
    }
}

fn parse_date(value: &str) -> Option<chrono::DateTime<chrono::Utc>> {
    if let Ok(timestamp) = value.parse::<i64>() {
        let milliseconds = if timestamp > 10_000_000_000 {
            timestamp
        } else {
            timestamp * 1000
        };
        return chrono::DateTime::from_timestamp_millis(milliseconds);
    }
    chrono::NaiveDate::parse_from_str(value, "%Y-%m-%d")
        .ok()
        .and_then(|date| date.and_hms_opt(0, 0, 0))
        .map(|date| chrono::DateTime::<chrono::Utc>::from_naive_utc_and_offset(date, chrono::Utc))
        .or_else(|| {
            chrono::DateTime::parse_from_rfc3339(value)
                .ok()
                .map(|date| date.with_timezone(&chrono::Utc))
        })
}

fn compare_option_number(actual: Option<f64>, op: &str, expected: &str) -> bool {
    if op == "empty" || op == "is_empty" {
        return actual.is_none();
    }
    if op == "not_empty" || op == "not-empty" {
        return actual.is_some();
    }
    actual.is_some_and(|actual| compare_number(actual, op, expected))
}

fn parse_hex_color(value: &str) -> Option<(f32, f32, f32)> {
    let [red, green, blue] = parse_hex_bytes(value)?;
    Some((red as f32, green as f32, blue as f32))
}

fn parse_hex_bytes(value: &str) -> Option<[u8; 3]> {
    let value = value.trim().strip_prefix('#').unwrap_or(value.trim());
    let bytes = value.as_bytes();
    if bytes.len() < 6 || !bytes[..6].iter().all(u8::is_ascii_hexdigit) {
        return None;
    }
    let channel = |offset: usize| {
        let text = std::str::from_utf8(&bytes[offset..offset + 2]).ok()?;
        u8::from_str_radix(text, 16).ok()
    };
    Some([channel(0)?, channel(2)?, channel(4)?])
}

fn color_distance(a: &str, b: &str) -> f32 {
    match (parse_hex_color(a), parse_hex_color(b)) {
        (Some(left), Some(right)) => delta_e_2000(rgb_to_lab(left), rgb_to_lab(right)) as f32,
        _ => 500.0,
    }
}

fn rgb_to_lab((red, green, blue): (f32, f32, f32)) -> (f64, f64, f64) {
    fn linear(channel: f32) -> f64 {
        let channel = channel as f64 / 255.0;
        if channel <= 0.04045 {
            channel / 12.92
        } else {
            ((channel + 0.055) / 1.055).powf(2.4)
        }
    }
    let red = linear(red);
    let green = linear(green);
    let blue = linear(blue);
    let x = (red * 0.4124 + green * 0.3576 + blue * 0.1805) / 0.95047;
    let y = red * 0.2126 + green * 0.7152 + blue * 0.0722;
    let z = (red * 0.0193 + green * 0.1192 + blue * 0.9505) / 1.08883;
    fn pivot(value: f64) -> f64 {
        if value > 0.008856 {
            value.powf(1.0 / 3.0)
        } else {
            7.787 * value + 16.0 / 116.0
        }
    }
    let x = pivot(x);
    let y = pivot(y);
    let z = pivot(z);
    (116.0 * y - 16.0, 500.0 * (x - y), 200.0 * (y - z))
}

fn delta_e_2000((l1, a1, b1): (f64, f64, f64), (l2, a2, b2): (f64, f64, f64)) -> f64 {
    let c1 = (a1 * a1 + b1 * b1).sqrt();
    let c2 = (a2 * a2 + b2 * b2).sqrt();
    let average_c = (c1 + c2) / 2.0;
    let average_c7 = average_c.powi(7);
    let g = 0.5 * (1.0 - (average_c7 / (average_c7 + 25.0_f64.powi(7))).sqrt());
    let a1_prime = a1 * (1.0 + g);
    let a2_prime = a2 * (1.0 + g);
    let c1_prime = (a1_prime * a1_prime + b1 * b1).sqrt();
    let c2_prime = (a2_prime * a2_prime + b2 * b2).sqrt();
    let h1 = hue_angle(b1, a1_prime);
    let h2 = hue_angle(b2, a2_prime);
    let delta_l = l2 - l1;
    let delta_c = c2_prime - c1_prime;
    let delta_h = if c1_prime * c2_prime == 0.0 {
        0.0
    } else if (h2 - h1).abs() <= 180.0 {
        h2 - h1
    } else if h2 <= h1 {
        h2 - h1 + 360.0
    } else {
        h2 - h1 - 360.0
    };
    let delta_h_prime = 2.0 * (c1_prime * c2_prime).sqrt() * (delta_h.to_radians() / 2.0).sin();
    let average_l = (l1 + l2) / 2.0;
    let average_c_prime = (c1_prime + c2_prime) / 2.0;
    let average_h = if c1_prime * c2_prime == 0.0 {
        h1 + h2
    } else if (h1 - h2).abs() <= 180.0 {
        (h1 + h2) / 2.0
    } else if h1 + h2 < 360.0 {
        (h1 + h2 + 360.0) / 2.0
    } else {
        (h1 + h2 - 360.0) / 2.0
    };
    let t = 1.0 - 0.17 * (average_h - 30.0).to_radians().cos()
        + 0.24 * (2.0 * average_h).to_radians().cos()
        + 0.32 * (3.0 * average_h + 6.0).to_radians().cos()
        - 0.20 * (4.0 * average_h - 63.0).to_radians().cos();
    let s_l = 1.0 + 0.015 * (average_l - 50.0).powi(2) / (20.0 + (average_l - 50.0).powi(2)).sqrt();
    let s_c = 1.0 + 0.045 * average_c_prime;
    let s_h = 1.0 + 0.015 * average_c_prime * t;
    let average_c_prime7 = average_c_prime.powi(7);
    let r_c = 2.0
        * (average_c_prime7 / (average_c_prime7 + 25.0_f64.powi(7))).sqrt()
        * (-((average_h - 275.0) / 25.0).powi(2)).exp();
    ((delta_l / s_l).powi(2)
        + (delta_c / s_c).powi(2)
        + (delta_h_prime / s_h).powi(2)
        + r_c * (delta_c / s_c) * (delta_h_prime / s_h))
        .sqrt()
}

fn hue_angle(b: f64, a_prime: f64) -> f64 {
    if a_prime == 0.0 && b == 0.0 {
        0.0
    } else {
        let angle = b.atan2(a_prime).to_degrees();
        if angle < 0.0 { angle + 360.0 } else { angle }
    }
}

fn compare_bool(actual: bool, op: &str, expected: &str) -> bool {
    let expected = matches!(expected, "true" | "1" | "yes");
    match op {
        "not_equals" | "!=" | "is_not" => actual != expected,
        _ => actual == expected,
    }
}

pub fn palette_color_similarity_match(asset: &Asset, target_hex: &str) -> bool {
    palette_color_similarity_match_with_accuracy(asset, target_hex, 20.0)
}

pub fn palette_color_similarity_match_with_accuracy(
    asset: &Asset,
    target_hex: &str,
    accuracy: f64,
) -> bool {
    let accuracy = accuracy.clamp(5.0, 40.0);
    if target_hex.trim().eq_ignore_ascii_case("gray")
        || target_hex.trim().eq_ignore_ascii_case("grayscale")
    {
        let maximum_spread = accuracy * 1.5;
        return asset
            .palette
            .iter()
            .enumerate()
            .filter_map(|(index, color)| parse_hex_rgb(color).map(|rgb| (index, rgb)))
            .filter(|(index, _)| {
                asset
                    .palette_ratios
                    .get(*index)
                    .is_none_or(|ratio| *ratio >= 5.0)
            })
            .any(|(_, rgb)| {
                let minimum = rgb.iter().min().copied().unwrap_or_default() as f64;
                let maximum = rgb.iter().max().copied().unwrap_or_default() as f64;
                maximum - minimum <= maximum_spread
            });
    }
    let Some(target) = parse_hex_rgb(target_hex) else {
        return false;
    };
    let target_lab = srgb_to_lab(target);
    asset
        .palette
        .iter()
        .enumerate()
        .filter_map(|(index, color)| parse_hex_rgb(color).map(|rgb| (index, rgb)))
        .filter(|(index, _)| {
            asset
                .palette_ratios
                .get(*index)
                .is_none_or(|ratio| *ratio >= 5.0)
        })
        .any(|(index, rgb)| {
            let distance = ciede2000(srgb_to_lab(rgb), target_lab);
            distance <= if index == 0 { accuracy + 4.0 } else { accuracy }
        })
}

fn srgb_to_lab(rgb: [u8; 3]) -> [f64; 3] {
    fn linear(channel: u8) -> f64 {
        let value = channel as f64 / 255.0;
        if value <= 0.04045 {
            value / 12.92
        } else {
            ((value + 0.055) / 1.055).powf(2.4)
        }
    }
    let red = linear(rgb[0]) * 100.0;
    let green = linear(rgb[1]) * 100.0;
    let blue = linear(rgb[2]) * 100.0;
    let x = red * 0.4124 + green * 0.3576 + blue * 0.1805;
    let y = red * 0.2126 + green * 0.7152 + blue * 0.0722;
    let z = red * 0.0193 + green * 0.1192 + blue * 0.9505;
    fn pivot(value: f64) -> f64 {
        if value > 0.008856 {
            value.powf(1.0 / 3.0)
        } else {
            7.787 * value + 16.0 / 116.0
        }
    }
    let fx = pivot(x / 95.047);
    let fy = pivot(y / 100.0);
    let fz = pivot(z / 108.883);
    [116.0 * fy - 16.0, 500.0 * (fx - fy), 200.0 * (fy - fz)]
}

fn ciede2000(left: [f64; 3], right: [f64; 3]) -> f64 {
    let [l1, a1, b1] = left;
    let [l2, a2, b2] = right;
    let c1 = (a1 * a1 + b1 * b1).sqrt();
    let c2 = (a2 * a2 + b2 * b2).sqrt();
    let average_c = (c1 + c2) / 2.0;
    let c7 = average_c.powi(7);
    let g = 0.5 * (1.0 - (c7 / (c7 + 25_f64.powi(7))).sqrt());
    let a1p = (1.0 + g) * a1;
    let a2p = (1.0 + g) * a2;
    let c1p = (a1p * a1p + b1 * b1).sqrt();
    let c2p = (a2p * a2p + b2 * b2).sqrt();
    let hue = |a: f64, b: f64| {
        if a == 0.0 && b == 0.0 {
            0.0
        } else {
            b.atan2(a).to_degrees().rem_euclid(360.0)
        }
    };
    let h1p = hue(a1p, b1);
    let h2p = hue(a2p, b2);
    let delta_lp = l1 - l2;
    let delta_cp = c1p - c2p;
    let delta_hp = if c1p * c2p == 0.0 {
        0.0
    } else if (h2p - h1p).abs() <= 180.0 {
        h2p - h1p
    } else if h2p <= h1p {
        h2p - h1p + 360.0
    } else {
        h2p - h1p - 360.0
    };
    let delta_hue = (2.0 * (c1p * c2p).sqrt() * (delta_hp / 2.0).to_radians().sin()).abs();
    let average_lp = (l1 + l2) / 2.0;
    let average_cp = (c1p + c2p) / 2.0;
    let average_hp = if c1p * c2p == 0.0 {
        h1p + h2p
    } else if (h1p - h2p).abs() <= 180.0 {
        (h1p + h2p) / 2.0
    } else if h1p + h2p < 360.0 {
        (h1p + h2p + 360.0) / 2.0
    } else {
        (h1p + h2p - 360.0) / 2.0
    };
    let t = 1.0 - 0.17 * (average_hp - 30.0).to_radians().cos()
        + 0.24 * (2.0 * average_hp).to_radians().cos()
        + 0.32 * (3.0 * average_hp + 6.0).to_radians().cos()
        - 0.20 * (4.0 * average_hp - 63.0).to_radians().cos();
    let delta_theta = 30.0 * (-(((average_hp - 275.0) / 25.0).powi(2))).exp();
    let cp7 = average_cp.powi(7);
    let rc = 2.0 * (cp7 / (cp7 + 25_f64.powi(7))).sqrt();
    let sl =
        1.0 + (0.015 * (average_lp - 50.0).powi(2)) / (20.0 + (average_lp - 50.0).powi(2)).sqrt();
    let sc = 1.0 + 0.045 * average_cp;
    let sh = 1.0 + 0.015 * average_cp * t;
    let rt = -(2.0 * delta_theta).to_radians().sin() * rc;
    let lightness = delta_lp / sl;
    let chroma = delta_cp / sc;
    let hue_delta = delta_hue / sh;
    (lightness * lightness + chroma * chroma + hue_delta * hue_delta + rt * chroma * hue_delta)
        .max(0.0)
        .sqrt()
}

fn parse_hex_rgb(color: &str) -> Option<[u8; 3]> {
    let color = color.trim().strip_prefix('#').unwrap_or(color.trim());
    if color.len() != 6 {
        return None;
    }
    parse_hex_bytes(color)
}

pub fn date_query_match(date: DateTime<Utc>, query: &str) -> bool {
    let query = query.trim().to_lowercase();
    if let Some(negated) = query.strip_prefix('!') {
        return !date_query_match(date, negated);
    }
    if query.is_empty() {
        return true;
    }
    if let Some(days) = query
        .strip_prefix("within:")
        .or_else(|| query.strip_suffix('d'))
        .and_then(|value| value.parse::<i64>().ok())
    {
        return date >= Utc::now() - chrono::Duration::days(days);
    }
    let parse_day = |text: &str, end_of_day: bool| {
        chrono::NaiveDate::parse_from_str(text, "%Y-%m-%d")
            .ok()
            .and_then(|date| {
                if end_of_day {
                    date.and_hms_milli_opt(23, 59, 59, 999)
                } else {
                    date.and_hms_milli_opt(0, 0, 0, 0)
                }
            })
            .map(|date| DateTime::<Utc>::from_naive_utc_and_offset(date, Utc))
    };
    if let Some((start, end)) = query.split_once("..") {
        let start = parse_day(start, false);
        let end = parse_day(end, true);
        return start.is_none_or(|start| date >= start) && end.is_none_or(|end| date <= end);
    }
    for (prefix, end_of_day, after) in [
        ("after:", false, true),
        ("before:", true, false),
        (">", false, true),
        ("<", true, false),
    ] {
        if let Some(value) = query.strip_prefix(prefix) {
            return parse_day(value, end_of_day).is_none_or(|boundary| {
                if after {
                    date >= boundary
                } else {
                    date <= boundary
                }
            });
        }
    }
    if let Some(day) = parse_day(&query, false) {
        return date.date_naive() == day.date_naive();
    }
    true
}

pub fn aspect_ratio_query_match(width: u32, height: u32, query: &str) -> bool {
    let Some((horizontal, vertical)) = query.split_once(':') else {
        return false;
    };
    let (Ok(horizontal), Ok(vertical)) = (horizontal.parse::<f64>(), vertical.parse::<f64>())
    else {
        return false;
    };
    if width == 0 || height == 0 || horizontal <= 0.0 || vertical <= 0.0 {
        return false;
    }
    let expected = horizontal / vertical;
    let actual = width as f64 / height as f64;
    ((actual - expected) / expected).abs() <= 0.015
}

pub fn sort_assets_by_order(assets: &mut [Asset], order_by: &str, random_seed: u64) {
    sort_assets_by_order_direction(assets, order_by, random_seed, true);
}

pub fn sort_assets_by_order_direction(
    assets: &mut [Asset],
    order_by: &str,
    random_seed: u64,
    sort_increase: bool,
) {
    let descending_input = order_by.starts_with('-');
    let order = order_by.trim_start_matches('-').to_uppercase();
    match order.as_str() {
        "NAME" | "TITLE" => {
            assets.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
        }
        "TAGS" => assets.sort_by(|a, b| {
            a.tags
                .first()
                .map(|tag| tag.to_lowercase())
                .unwrap_or_default()
                .cmp(
                    &b.tags
                        .first()
                        .map(|tag| tag.to_lowercase())
                        .unwrap_or_default(),
                )
        }),
        "EXT" | "EXTENSION" => assets.sort_by(|a, b| a.extension.cmp(&b.extension)),
        "FILESIZE" | "SIZE" => assets.sort_by(|a, b| a.size_bytes.cmp(&b.size_bytes)),
        "RESOLUTION" => assets.sort_by(|a, b| {
            let area = |asset: &Asset| {
                u64::from(asset.width.unwrap_or(0)) * u64::from(asset.height.unwrap_or(0))
            };
            area(a).cmp(&area(b))
        }),
        "RATING" => assets.sort_by(|a, b| a.rating.cmp(&b.rating)),
        "DURATION" => assets.sort_by(|a, b| {
            a.duration_seconds
                .unwrap_or(0.0)
                .partial_cmp(&b.duration_seconds.unwrap_or(0.0))
                .unwrap_or(std::cmp::Ordering::Equal)
        }),
        "RANDOM" => assets.sort_by_key(|asset| {
            let mut hasher = DefaultHasher::new();
            random_seed.hash(&mut hasher);
            asset.id.hash(&mut hasher);
            hasher.finish()
        }),
        "IMPORT" | "CREATEDATE" | "MTIME" | "BTIME" | "MANUAL" => {
            let timestamp = |asset: &Asset| asset.modified_at.unwrap_or(asset.imported_at);
            assets.sort_by(|a, b| timestamp(b).cmp(&timestamp(a)))
        }
        _ => {}
    }
    if (descending_input ^ !sort_increase) && order != "RANDOM" {
        assets.reverse();
    }
}

pub fn sort_assets_manual_order(assets: &mut [Asset], folder_id: &str) {
    sort_assets_manual_order_direction(assets, folder_id, true);
}

pub fn sort_assets_manual_order_direction(
    assets: &mut [Asset],
    folder_id: &str,
    sort_increase: bool,
) {
    assets.sort_by(|a, b| {
        let order = |asset: &Asset| {
            asset.order.get(folder_id).copied().unwrap_or_else(|| {
                asset
                    .modified_at
                    .unwrap_or(asset.imported_at)
                    .timestamp_millis() as f64
            })
        };
        order(b)
            .partial_cmp(&order(a))
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| a.id.cmp(&b.id))
    });
    if !sort_increase {
        assets.reverse();
    }
}

pub fn sort_assets_pinned(assets: &mut [Asset], folder_id: &str) {
    assets.sort_by(|a, b| {
        b.pinned
            .get(folder_id)
            .copied()
            .unwrap_or(0)
            .cmp(&a.pinned.get(folder_id).copied().unwrap_or(0))
    });
}

pub fn default_smart_folders() -> Vec<SmartFolder> {
    vec![
        SmartFolder {
            id: "recent".into(),
            name: "Added this week".into(),
            parent: None,
            match_any: false,
            rules: vec![SmartRule {
                field: "createdWithinDays".into(),
                op: "lte".into(),
                value: "7".into(),
            }],
            conditions: Vec::new(),
            order_by: None,
            sort_increase: None,
        },
        SmartFolder {
            id: "five-stars".into(),
            name: "Five stars".into(),
            parent: None,
            match_any: false,
            rules: vec![SmartRule {
                field: "rating".into(),
                op: "equals".into(),
                value: "5".into(),
            }],
            conditions: Vec::new(),
            order_by: None,
            sort_increase: None,
        },
        SmartFolder {
            id: "duplicates".into(),
            name: "Duplicates".into(),
            parent: None,
            match_any: false,
            rules: vec![SmartRule {
                field: "duplicate".into(),
                op: "equals".into(),
                value: "true".into(),
            }],
            conditions: Vec::new(),
            order_by: None,
            sort_increase: None,
        },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn duplicate_hash_cache_reuses_matching_signature_and_invalidates_new_signature() {
        let cache = DuplicateHashCache::default();
        let calls = std::cell::Cell::new(0usize);
        let compute = || {
            calls.set(calls.get() + 1);
            HashSet::from(["sha-a".to_string()])
        };

        assert_eq!(
            cache.hashes(7, compute),
            HashSet::from(["sha-a".to_string()])
        );
        assert_eq!(
            cache.hashes(7, compute),
            HashSet::from(["sha-a".to_string()])
        );
        assert_eq!(calls.get(), 1);
        assert_eq!(
            cache.hashes(8, compute),
            HashSet::from(["sha-a".to_string()])
        );
        assert_eq!(calls.get(), 2);
    }

    #[test]
    fn smart_rules_match_core_asset_properties() {
        let asset = Asset {
            id: "id".into(),
            name: "reference.jpg".into(),
            managed_path: Default::default(),
            thumbnail_path: None,
            original_path: None,
            url: "https://example.com".into(),
            attribution: None,
            license: None,
            extension: "jpg".into(),
            mime: "image/jpeg".into(),
            size_bytes: 100,
            duration_seconds: None,
            camera: None,
            iso: None,
            aperture: None,
            focal_length: None,
            shutter_speed: None,
            captured_at: None,
            bpm: None,
            width: Some(800),
            height: Some(600),
            rating: 5,
            notes: "client reference".into(),
            tags: vec!["print".into()],
            folders: vec!["Inspiration".into()],
            order: Default::default(),
            pinned: Default::default(),
            palette: vec![],
            palette_ratios: vec![],
            sha256: "hash".into(),
            imported_at: Utc::now(),
            modified_at: None,
            trashed: false,
        };
        let duplicates = std::collections::HashSet::from(["hash".to_string()]);
        let folder = SmartFolder {
            id: "test".into(),
            name: "Test".into(),
            parent: None,
            match_any: false,
            rules: vec![
                SmartRule {
                    field: "rating".into(),
                    op: ">=".into(),
                    value: "5".into(),
                },
                SmartRule {
                    field: "tag".into(),
                    op: "contains".into(),
                    value: "print".into(),
                },
                SmartRule {
                    field: "duplicate".into(),
                    op: "equals".into(),
                    value: "true".into(),
                },
            ],
            conditions: Vec::new(),
            order_by: None,
            sort_increase: None,
        };
        assert!(folder.matches(&asset, &duplicates));
    }

    #[test]
    fn ciede2000_matches_reference_pair() {
        let distance = ciede2000([50.0, 2.6772, -79.7751], [50.0, 0.0, -82.7485]);
        assert!((distance - 2.0425).abs() < 0.001, "{distance}");
    }

    #[test]
    fn palette_color_matching_uses_similarity() {
        assert_eq!(parse_hex_color("#a€bc"), None);
        assert_eq!(parse_hex_rgb("#12ab9f"), Some([18, 171, 159]));
        let mut asset = Asset {
            id: "asset".into(),
            name: "asset.png".into(),
            managed_path: std::path::PathBuf::from("asset.png"),
            thumbnail_path: None,
            original_path: None,
            url: String::new(),
            attribution: None,
            license: None,
            extension: "png".into(),
            mime: "image/png".into(),
            size_bytes: 0,
            duration_seconds: None,
            camera: None,
            iso: None,
            aperture: None,
            focal_length: None,
            shutter_speed: None,
            captured_at: None,
            bpm: None,
            width: None,
            height: None,
            rating: 0,
            notes: String::new(),
            tags: Vec::new(),
            folders: Vec::new(),
            order: Default::default(),
            pinned: Default::default(),
            palette: vec!["#c83232".into()],
            palette_ratios: vec![100.0],
            sha256: String::new(),
            imported_at: Utc::now(),
            modified_at: None,
            trashed: false,
        };
        assert!(palette_color_similarity_match(&asset, "#d03030"));
        assert!(!palette_color_similarity_match(&asset, "#3030d0"));
        assert!(!palette_color_similarity_match(&asset, "gray"));
        asset.palette = vec!["#888888".into()];
        assert!(palette_color_similarity_match(&asset, "gray"));
        asset.palette = vec!["#c83232".into()];
        asset.palette.clear();
        assert!(!palette_color_similarity_match(&asset, "#d03030"));
    }

    #[test]
    fn date_queries_match_common_filter_forms() {
        let now = Utc::now();
        assert!(date_query_match(now, "7d"));
        assert!(date_query_match(now, "within:7"));
        assert!(date_query_match(now, "after:2000-01-01"));
        assert!(!date_query_match(now, "before:2000-01-01"));
        assert!(date_query_match(now, "2000-01-01..2999-01-01"));
        assert!(!date_query_match(now, "2000-01-01..2000-01-02"));
        assert!(!date_query_match(now, "!7d"));
    }

    #[test]
    fn aspect_ratio_queries_match_eagle_shape_ratios() {
        assert!(aspect_ratio_query_match(1600, 1200, "4:3"));
        assert!(aspect_ratio_query_match(1200, 1600, "3:4"));
        assert!(aspect_ratio_query_match(1920, 1080, "16:9"));
        assert!(aspect_ratio_query_match(1080, 1920, "9:16"));
        assert!(!aspect_ratio_query_match(1920, 1080, "4:3"));
    }

    #[test]
    fn eagle_order_values_sort_assets() {
        let base = Asset {
            id: "base".into(),
            name: "base.jpg".into(),
            managed_path: Default::default(),
            thumbnail_path: None,
            original_path: None,
            url: String::new(),
            attribution: None,
            license: None,
            extension: "jpg".into(),
            mime: "image/jpeg".into(),
            size_bytes: 10,
            duration_seconds: None,
            camera: None,
            iso: None,
            aperture: None,
            focal_length: None,
            shutter_speed: None,
            captured_at: None,
            bpm: None,
            width: None,
            height: None,
            rating: 0,
            notes: String::new(),
            tags: Vec::new(),
            folders: Vec::new(),
            order: Default::default(),
            pinned: Default::default(),
            palette: Vec::new(),
            palette_ratios: Vec::new(),
            sha256: String::new(),
            imported_at: Utc::now(),
            modified_at: None,
            trashed: false,
        };
        let mut small = base.clone();
        small.id = "small".into();
        small.size_bytes = 10;
        let mut large = base;
        large.id = "large".into();
        large.size_bytes = 100;
        let mut assets = vec![small.clone(), large.clone()];
        sort_assets_by_order(&mut assets, "FILESIZE", 0);
        assert_eq!(assets[0].id, "small");
        sort_assets_by_order(&mut assets, "-FILESIZE", 0);
        assert_eq!(assets[0].id, "large");
        sort_assets_by_order_direction(&mut assets, "FILESIZE", 0, false);
        assert_eq!(assets[0].id, "large");

        small.order.insert("folder".into(), 20.0);
        large.order.insert("folder".into(), 10.0);
        let mut manual = vec![small.clone(), large.clone()];
        sort_assets_manual_order(&mut manual, "folder");
        assert_eq!(manual[0].id, "small");
        sort_assets_manual_order_direction(&mut manual, "folder", false);
        assert_eq!(manual[0].id, "large");

        let mut pinned = vec![large, small];
        pinned[1].pinned.insert("folder".into(), 10);
        sort_assets_pinned(&mut pinned, "folder");
        assert_eq!(pinned[0].id, "small");
    }
}
