use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Asset {
    pub id: String,
    pub name: String,
    pub managed_path: PathBuf,
    pub thumbnail_path: Option<PathBuf>,
    pub original_path: Option<String>,
    pub url: String,
    pub extension: String,
    pub mime: String,
    pub size_bytes: u64,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub rating: u8,
    pub notes: String,
    pub tags: Vec<String>,
    pub folders: Vec<String>,
    pub palette: Vec<String>,
    pub sha256: String,
    pub imported_at: DateTime<Utc>,
    pub modified_at: Option<DateTime<Utc>>,
    pub trashed: bool,
}

impl Asset {
    pub fn is_image(&self) -> bool {
        matches!(
            self.extension.as_str(),
            "jpg"
                | "jpeg"
                | "png"
                | "gif"
                | "webp"
                | "bmp"
                | "ico"
                | "tif"
                | "tiff"
                | "avif"
                | "svg"
        )
    }

    pub fn is_video(&self) -> bool {
        matches!(
            self.extension.as_str(),
            "mp4" | "mov" | "webm" | "mkv" | "m4v" | "avi" | "flv" | "ts" | "mts" | "m2ts" | "3gp"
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
                | "csv"
                | "epub"
        )
    }

    pub fn is_design(&self) -> bool {
        matches!(
            self.extension.as_str(),
            "psd" | "ai" | "eps" | "sketch" | "fig" | "xd" | "afphoto" | "afdesign"
        )
    }

    pub fn is_model(&self) -> bool {
        matches!(
            self.extension.as_str(),
            "glb" | "obj" | "fbx" | "3ds" | "3mf" | "dae" | "ifc" | "ply" | "stl"
        )
    }

    pub fn is_raw(&self) -> bool {
        matches!(
            self.extension.as_str(),
            "cr2" | "cr3" | "nef" | "arw" | "dng" | "rw2" | "orf" | "raf"
        )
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
        } else {
            "File"
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SidebarSelection {
    All,
    Unfiled,
    Untagged,
    Trash,
    Recent,
    FiveStars,
    Duplicates,
    SmartFolder(String),
    Folder(String),
    Tag(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum SortMode {
    Newest,
    Oldest,
    Name,
    Size,
    Rating,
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
            Self::File => {
                !asset.is_image()
                    && !asset.is_video()
                    && !asset.is_audio()
                    && !asset.is_font()
                    && !asset.is_document()
                    && !asset.is_design()
                    && !asset.is_model()
                    && !asset.is_raw()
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
            Self::Raw => Self::File,
            Self::File => Self::All,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct FolderEntry {
    pub id: String,
    pub name: String,
    pub parent: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct TagEntry {
    pub name: String,
    pub starred: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct TagGroup {
    pub id: String,
    pub name: String,
    pub tags: Vec<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Comment {
    pub id: String,
    pub asset_id: String,
    pub text: String,
    pub created_at: DateTime<Utc>,
    pub updated_at: Option<DateTime<Utc>>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SmartFolder {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub match_any: bool,
    #[serde(default)]
    pub rules: Vec<SmartRule>,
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
            "kind" => compare_text(asset.kind(), &self.op, value),
            "tag" | "tags" => compare_list(&asset.tags, &self.op, value),
            "folder" | "folders" => compare_list(&asset.folders, &self.op, value),
            "rating" | "star" => compare_number(asset.rating as f64, &self.op, value),
            "width" => compare_option_number(asset.width.map(f64::from), &self.op, value),
            "height" => compare_option_number(asset.height.map(f64::from), &self.op, value),
            "size" | "size_bytes" => compare_number(asset.size_bytes as f64, &self.op, value),
            "trashed" | "isDeleted" => compare_bool(asset.trashed, &self.op, value),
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
    let actual = actual.to_lowercase();
    let expected = expected.to_lowercase();
    match op {
        "equals" | "=" | "is" => actual == expected,
        "not_equals" | "!=" | "is_not" => actual != expected,
        "contains" => actual.contains(&expected),
        "not_contains" => !actual.contains(&expected),
        "starts_with" => actual.starts_with(&expected),
        "ends_with" => actual.ends_with(&expected),
        "empty" | "is_empty" => actual.is_empty(),
        "not_empty" => !actual.is_empty(),
        _ => compare_number(actual.parse().unwrap_or(f64::NAN), op, expected),
    }
}

fn compare_list(actual: &[String], op: &str, expected: &str) -> bool {
    match op {
        "empty" | "is_empty" => actual.is_empty(),
        "not_empty" => !actual.is_empty(),
        "not_contains" | "not_equals" | "!=" => !actual
            .iter()
            .any(|value| value.eq_ignore_ascii_case(expected)),
        _ => actual.iter().any(|value| compare_text(value, op, expected)),
    }
}

fn compare_number<N: ToString>(actual: f64, op: &str, expected: N) -> bool {
    let expected = expected.to_string().parse::<f64>().unwrap_or(f64::NAN);
    match op {
        "equals" | "=" | "is" => actual == expected,
        "not_equals" | "!=" | "is_not" => actual != expected,
        "gt" | ">" => actual > expected,
        "gte" | ">=" => actual >= expected,
        "lt" | "<" => actual < expected,
        "lte" | "<=" => actual <= expected,
        _ => false,
    }
}

fn compare_option_number(actual: Option<f64>, op: &str, expected: &str) -> bool {
    if op == "empty" || op == "is_empty" {
        return actual.is_none();
    }
    if op == "not_empty" {
        return actual.is_some();
    }
    actual.is_some_and(|actual| compare_number(actual, op, expected))
}

fn compare_bool(actual: bool, op: &str, expected: &str) -> bool {
    let expected = matches!(expected, "true" | "1" | "yes");
    match op {
        "not_equals" | "!=" | "is_not" => actual != expected,
        _ => actual == expected,
    }
}

pub fn default_smart_folders() -> Vec<SmartFolder> {
    vec![
        SmartFolder {
            id: "recent".into(),
            name: "Added this week".into(),
            match_any: false,
            rules: vec![SmartRule {
                field: "createdWithinDays".into(),
                op: "lte".into(),
                value: "7".into(),
            }],
        },
        SmartFolder {
            id: "five-stars".into(),
            name: "Five stars".into(),
            match_any: false,
            rules: vec![SmartRule {
                field: "rating".into(),
                op: "equals".into(),
                value: "5".into(),
            }],
        },
        SmartFolder {
            id: "duplicates".into(),
            name: "Duplicates".into(),
            match_any: false,
            rules: vec![SmartRule {
                field: "duplicate".into(),
                op: "equals".into(),
                value: "true".into(),
            }],
        },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn smart_rules_match_core_asset_properties() {
        let asset = Asset {
            id: "id".into(),
            name: "reference.jpg".into(),
            managed_path: Default::default(),
            thumbnail_path: None,
            original_path: None,
            url: "https://example.com".into(),
            extension: "jpg".into(),
            mime: "image/jpeg".into(),
            size_bytes: 100,
            width: Some(800),
            height: Some(600),
            rating: 5,
            notes: "client reference".into(),
            tags: vec!["print".into()],
            folders: vec!["Inspiration".into()],
            palette: vec![],
            sha256: "hash".into(),
            imported_at: Utc::now(),
            modified_at: None,
            trashed: false,
        };
        let duplicates = std::collections::HashSet::from(["hash".to_string()]);
        let folder = SmartFolder {
            id: "test".into(),
            name: "Test".into(),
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
        };
        assert!(folder.matches(&asset, &duplicates));
    }
}
