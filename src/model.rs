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

    pub fn kind(&self) -> &'static str {
        if self.is_image() {
            "Image"
        } else if self.is_video() {
            "Video"
        } else if self.is_audio() {
            "Audio"
        } else if self.is_font() {
            "Font"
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
    Folder(String),
    Tag(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SortMode {
    Newest,
    Oldest,
    Name,
    Size,
    Rating,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KindFilter {
    All,
    Image,
    Video,
    Audio,
    Font,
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
            Self::File => {
                !asset.is_image() && !asset.is_video() && !asset.is_audio() && !asset.is_font()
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
            Self::File => "Files",
        }
    }

    pub fn next(self) -> Self {
        match self {
            Self::All => Self::Image,
            Self::Image => Self::Video,
            Self::Video => Self::Audio,
            Self::Audio => Self::Font,
            Self::Font => Self::File,
            Self::File => Self::All,
        }
    }
}
