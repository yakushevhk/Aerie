use crate::model::Asset;
use anyhow::{Context as _, Result, bail};
use chrono::{DateTime, Utc};
use rusqlite::{Connection, OptionalExtension as _, params};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use uuid::Uuid;
use walkdir::WalkDir;

pub struct Library {
    pub root: PathBuf,
    conn: Connection,
}

impl Library {
    pub fn open_default() -> Result<Self> {
        let root = dirs::data_local_dir()
            .unwrap_or_else(|| dirs::home_dir().unwrap_or_else(|| PathBuf::from(".")))
            .join("aerie")
            .join("default.aerielib");
        Self::open(root)
    }

    pub fn open(root: PathBuf) -> Result<Self> {
        fs::create_dir_all(root.join("objects"))?;
        fs::create_dir_all(root.join("thumbnails"))?;
        fs::create_dir_all(root.join("metadata"))?;
        let conn = Connection::open(root.join("library.db"))?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "foreign_keys", "ON")?;
        conn.execute_batch(
            r#"
            CREATE TABLE IF NOT EXISTS assets (
                id TEXT PRIMARY KEY,
                name TEXT NOT NULL,
                managed_path TEXT NOT NULL,
                thumbnail_path TEXT,
                original_path TEXT,
                url TEXT NOT NULL DEFAULT '',
                extension TEXT NOT NULL,
                mime TEXT NOT NULL,
                size_bytes INTEGER NOT NULL,
                width INTEGER,
                height INTEGER,
                rating INTEGER NOT NULL DEFAULT 0,
                notes TEXT NOT NULL DEFAULT '',
                tags_json TEXT NOT NULL DEFAULT '[]',
                folders_json TEXT NOT NULL DEFAULT '[]',
                palette_json TEXT NOT NULL DEFAULT '[]',
                sha256 TEXT NOT NULL,
                imported_at TEXT NOT NULL,
                modified_at TEXT,
                trashed INTEGER NOT NULL DEFAULT 0
            );
            CREATE INDEX IF NOT EXISTS idx_assets_hash ON assets(sha256);
            CREATE INDEX IF NOT EXISTS idx_assets_imported ON assets(imported_at DESC);
            CREATE INDEX IF NOT EXISTS idx_assets_trashed ON assets(trashed);
            CREATE VIRTUAL TABLE IF NOT EXISTS asset_search USING fts5(
                id UNINDEXED,
                name,
                notes,
                tags,
                folders,
                extension
            );
            "#,
        )?;
        if !column_exists(&conn, "assets", "url")? {
            conn.execute(
                "ALTER TABLE assets ADD COLUMN url TEXT NOT NULL DEFAULT ''",
                [],
            )?;
        }
        Ok(Self { root, conn })
    }

    pub fn import_eagle_library(&mut self, root: &Path) -> Result<ImportReport> {
        let library_metadata_path = root.join("metadata.json");
        let library_metadata: Value =
            serde_json::from_slice(&fs::read(&library_metadata_path).with_context(|| {
                format!(
                    "read Eagle library metadata {}",
                    library_metadata_path.display()
                )
            })?)?;
        let mut folder_names = std::collections::HashMap::new();
        if let Some(folders) = library_metadata.get("folders").and_then(Value::as_array) {
            collect_eagle_folder_names(folders, &mut folder_names);
        }
        let images = root.join("images");
        let mut report = ImportReport::default();
        if !images.is_dir() {
            bail!(
                "Eagle images directory does not exist: {}",
                images.display()
            );
        }
        for entry in fs::read_dir(&images)? {
            let entry = entry?;
            let info_dir = entry.path();
            if !info_dir.is_dir() || !info_dir.extension().is_some_and(|ext| ext == "info") {
                continue;
            }
            let metadata_path = info_dir.join("metadata.json");
            if !metadata_path.is_file() {
                continue;
            }
            match self.import_eagle_item(&info_dir, &metadata_path, &folder_names) {
                Ok(asset) => {
                    report.imported += 1;
                    report.assets.push(asset);
                }
                Err(error) => {
                    report.failed += 1;
                    report
                        .errors
                        .push(format!("{}: {error:#}", metadata_path.display()));
                }
            }
        }
        Ok(report)
    }

    fn import_eagle_item(
        &mut self,
        info_dir: &Path,
        metadata_path: &Path,
        folder_names: &std::collections::HashMap<String, String>,
    ) -> Result<Asset> {
        let metadata: Value = serde_json::from_slice(&fs::read(metadata_path)?)?;
        let ext = metadata
            .get("ext")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let name = metadata
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or("Untitled");
        let original_name = if ext.is_empty() {
            name.to_string()
        } else {
            format!("{name}.{ext}")
        };
        let original = info_dir.join(&original_name);
        if !original.is_file() {
            bail!("original file missing: {}", original.display());
        }
        let mut asset = self.import_file(&original)?;
        asset.name = original_name;
        asset.notes = metadata
            .get("annotation")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        asset.url = metadata
            .get("url")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        asset.rating = metadata
            .get("star")
            .and_then(Value::as_u64)
            .unwrap_or(0)
            .min(5) as u8;
        asset.trashed = metadata
            .get("isDeleted")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        asset.tags = metadata
            .get("tags")
            .and_then(Value::as_array)
            .map(|tags| {
                tags.iter()
                    .filter_map(Value::as_str)
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default();
        asset.folders = metadata
            .get("folders")
            .and_then(Value::as_array)
            .map(|folders| {
                folders
                    .iter()
                    .filter_map(Value::as_str)
                    .map(|id| {
                        folder_names
                            .get(id)
                            .cloned()
                            .unwrap_or_else(|| id.to_string())
                    })
                    .collect()
            })
            .unwrap_or_default();
        if let Some(modification_time) = metadata.get("modificationTime").and_then(Value::as_i64) {
            asset.modified_at = DateTime::from_timestamp_millis(modification_time);
        }
        self.update_asset(&asset)?;
        Ok(asset)
    }

    pub fn assets(&self) -> Result<Vec<Asset>> {
        let mut stmt = self.conn.prepare(
            "SELECT id,name,managed_path,thumbnail_path,original_path,url,extension,mime,size_bytes,width,height,rating,notes,tags_json,folders_json,palette_json,sha256,imported_at,modified_at,trashed FROM assets ORDER BY imported_at DESC",
        )?;
        let rows = stmt.query_map([], |row| {
            Ok(AssetRow {
                id: row.get(0)?,
                name: row.get(1)?,
                managed_path: row.get::<_, String>(2)?,
                thumbnail_path: row.get::<_, Option<String>>(3)?,
                original_path: row.get(4)?,
                url: row.get(5)?,
                extension: row.get(6)?,
                mime: row.get(7)?,
                size_bytes: row.get::<_, i64>(8)? as u64,
                width: row.get::<_, Option<i64>>(9)?.map(|v| v as u32),
                height: row.get::<_, Option<i64>>(10)?.map(|v| v as u32),
                rating: row.get::<_, i64>(11)? as u8,
                notes: row.get(12)?,
                tags_json: row.get(13)?,
                folders_json: row.get(14)?,
                palette_json: row.get(15)?,
                sha256: row.get(16)?,
                imported_at: row.get(17)?,
                modified_at: row.get(18)?,
                trashed: row.get::<_, i64>(19)? != 0,
            })
        })?;
        rows.collect::<std::result::Result<Vec<_>, _>>()?
            .into_iter()
            .map(AssetRow::into_asset)
            .collect()
    }

    pub fn import_paths(&mut self, paths: &[PathBuf]) -> Result<ImportReport> {
        let mut files = Vec::new();
        for path in paths {
            if path.is_dir() {
                for entry in WalkDir::new(path)
                    .follow_links(false)
                    .into_iter()
                    .filter_map(Result::ok)
                {
                    if entry.file_type().is_file()
                        && !entry.file_name().to_string_lossy().starts_with('.')
                    {
                        files.push(entry.path().to_path_buf());
                    }
                }
            } else if path.is_file() {
                files.push(path.clone());
            }
        }
        files.sort();
        files.dedup();

        let mut report = ImportReport::default();
        for file in files {
            match self.import_file(&file) {
                Ok(asset) => {
                    report.imported += 1;
                    report.assets.push(asset);
                }
                Err(error) => {
                    report.failed += 1;
                    report.errors.push(format!("{}: {error:#}", file.display()));
                }
            }
        }
        Ok(report)
    }

    fn import_file(&mut self, source: &Path) -> Result<Asset> {
        let bytes = fs::read(source).with_context(|| format!("read {}", source.display()))?;
        if bytes.is_empty() {
            bail!("empty files are not imported");
        }
        let sha256 = hex::encode(Sha256::digest(&bytes));
        let id = Uuid::new_v4().simple().to_string();
        let extension = source
            .extension()
            .and_then(|ext| ext.to_str())
            .unwrap_or("bin")
            .trim_start_matches('.')
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() {
                    c.to_ascii_lowercase()
                } else {
                    '_'
                }
            })
            .collect::<String>();
        let extension = if extension.is_empty() {
            "bin".into()
        } else {
            extension
        };
        let name = source
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("Untitled")
            .to_string();
        let managed_path = self.root.join("objects").join(format!("{id}.{extension}"));
        fs::write(&managed_path, &bytes)?;

        let mime = mime_guess::from_path(source)
            .first_or_octet_stream()
            .essence_str()
            .to_string();
        let mut width = None;
        let mut height = None;
        let mut thumbnail_path = None;
        let mut palette = Vec::new();
        if is_raster_extension(&extension) {
            if let Ok((w, h)) = image::image_dimensions(&managed_path) {
                width = Some(w);
                height = Some(h);
            }
            if let Ok(image) = image::open(&managed_path) {
                let thumb_path = self.root.join("thumbnails").join(format!("{id}.jpg"));
                if let Ok(colors) = write_thumbnail_and_palette(&image, &thumb_path) {
                    thumbnail_path = Some(thumb_path);
                    palette = colors;
                }
            }
        } else if is_video_extension(&extension) {
            let thumb_path = self.root.join("thumbnails").join(format!("{id}.jpg"));
            if video_thumbnail(&managed_path, &thumb_path).is_ok() {
                if let Ok(image) = image::open(&thumb_path) {
                    width = width.or(image_dimensions_from_ffprobe(&managed_path).map(|(w, _)| w));
                    height =
                        height.or(image_dimensions_from_ffprobe(&managed_path).map(|(_, h)| h));
                    palette = palette_from_image(&image);
                    thumbnail_path = Some(thumb_path);
                }
            } else if let Some((w, h)) = image_dimensions_from_ffprobe(&managed_path) {
                width = Some(w);
                height = Some(h);
            }
        }
        let modified_at = fs::metadata(source)
            .and_then(|metadata| metadata.modified())
            .ok()
            .map(DateTime::<Utc>::from);
        let asset = Asset {
            id: id.clone(),
            name: name.clone(),
            managed_path,
            thumbnail_path,
            original_path: Some(source.display().to_string()),
            url: String::new(),
            extension: extension.clone(),
            mime,
            size_bytes: bytes.len() as u64,
            width,
            height,
            rating: 0,
            notes: String::new(),
            tags: Vec::new(),
            folders: Vec::new(),
            palette,
            sha256,
            imported_at: Utc::now(),
            modified_at,
            trashed: false,
        };
        self.insert_asset(&asset)?;
        self.write_sidecar(&asset)?;
        Ok(asset)
    }

    fn insert_asset(&self, asset: &Asset) -> Result<()> {
        self.conn.execute(
            "INSERT INTO assets (id,name,managed_path,thumbnail_path,original_path,url,extension,mime,size_bytes,width,height,rating,notes,tags_json,folders_json,palette_json,sha256,imported_at,modified_at,trashed) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17,?18,?19,?20)",
            params![
                asset.id,
                asset.name,
                asset.managed_path.display().to_string(),
                asset.thumbnail_path.as_ref().map(|p| p.display().to_string()),
                asset.original_path,
                asset.url,
                asset.extension,
                asset.mime,
                asset.size_bytes as i64,
                asset.width.map(|v| v as i64),
                asset.height.map(|v| v as i64),
                asset.rating as i64,
                asset.notes,
                serde_json::to_string(&asset.tags)?,
                serde_json::to_string(&asset.folders)?,
                serde_json::to_string(&asset.palette)?,
                asset.sha256,
                asset.imported_at.to_rfc3339(),
                asset.modified_at.map(|v| v.to_rfc3339()),
                asset.trashed as i64,
            ],
        )?;
        self.conn.execute(
            "INSERT INTO asset_search (id,name,notes,tags,folders,extension) VALUES (?1,?2,?3,?4,?5,?6)",
            params![
                asset.id,
                asset.name,
                asset.notes,
                asset.tags.join(" "),
                asset.folders.join(" "),
                asset.extension,
            ],
        )?;
        Ok(())
    }

    pub fn update_asset(&mut self, asset: &Asset) -> Result<()> {
        self.conn.execute(
            "UPDATE assets SET name=?2,rating=?3,notes=?4,tags_json=?5,folders_json=?6,trashed=?7,url=?8 WHERE id=?1",
            params![
                asset.id,
                asset.name,
                asset.rating as i64,
                asset.notes,
                serde_json::to_string(&asset.tags)?,
                serde_json::to_string(&asset.folders)?,
                asset.trashed as i64,
                asset.url,
            ],
        )?;
        self.conn
            .execute("DELETE FROM asset_search WHERE id=?1", params![asset.id])?;
        self.conn.execute(
            "INSERT INTO asset_search (id,name,notes,tags,folders,extension) VALUES (?1,?2,?3,?4,?5,?6)",
            params![
                asset.id,
                asset.name,
                asset.notes,
                asset.tags.join(" "),
                asset.folders.join(" "),
                asset.extension,
            ],
        )?;
        self.write_sidecar(asset)?;
        Ok(())
    }

    pub fn remove_forever(&mut self, asset: &Asset) -> Result<()> {
        self.conn
            .execute("DELETE FROM assets WHERE id=?1", params![asset.id])?;
        self.conn
            .execute("DELETE FROM asset_search WHERE id=?1", params![asset.id])?;
        let _ = fs::remove_file(&asset.managed_path);
        if let Some(path) = &asset.thumbnail_path {
            let _ = fs::remove_file(path);
        }
        let _ = fs::remove_file(
            self.root
                .join("metadata")
                .join(format!("{}.json", asset.id)),
        );
        Ok(())
    }

    pub fn duplicate_count(&self, sha256: &str) -> Result<u64> {
        let count: Option<i64> = self
            .conn
            .query_row(
                "SELECT COUNT(*) FROM assets WHERE sha256=?1 AND trashed=0",
                params![sha256],
                |row| row.get(0),
            )
            .optional()?;
        Ok(count.unwrap_or_default() as u64)
    }

    fn write_sidecar(&self, asset: &Asset) -> Result<()> {
        let path = self
            .root
            .join("metadata")
            .join(format!("{}.json", asset.id));
        let json = serde_json::to_vec_pretty(asset)?;
        let mut file = fs::File::create(path)?;
        file.write_all(&json)?;
        Ok(())
    }
}

fn is_video_extension(extension: &str) -> bool {
    matches!(
        extension,
        "mp4" | "mov" | "webm" | "mkv" | "m4v" | "avi" | "flv" | "ts" | "mts" | "m2ts" | "3gp"
    )
}

fn video_thumbnail(source: &Path, destination: &Path) -> Result<()> {
    let status = std::process::Command::new("ffmpeg")
        .args(["-y", "-v", "error", "-ss", "1", "-i"])
        .arg(source)
        .args(["-frames:v", "1", "-vf", "scale='min(560,iw)':-2"])
        .arg(destination)
        .status()?;
    if status.success() && destination.exists() {
        Ok(())
    } else {
        bail!("ffmpeg could not create a video thumbnail")
    }
}

fn image_dimensions_from_ffprobe(source: &Path) -> Option<(u32, u32)> {
    let output = std::process::Command::new("ffprobe")
        .args([
            "-v",
            "error",
            "-select_streams",
            "v:0",
            "-show_entries",
            "stream=width,height",
            "-of",
            "csv=p=0",
        ])
        .arg(source)
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&output.stdout);
    let mut parts = text.trim().split(',');
    Some((parts.next()?.parse().ok()?, parts.next()?.parse().ok()?))
}

fn palette_from_image(image: &image::DynamicImage) -> Vec<String> {
    let small = image.thumbnail(64, 64);
    let rgb = small.to_rgb8();
    let mut buckets: Vec<(u32, u64, u64, u64)> = vec![(0, 0, 0, 0); 12];
    for pixel in rgb.pixels() {
        let [r, g, b] = pixel.0;
        let max = r.max(g).max(b);
        let min = r.min(g).min(b);
        if max.saturating_sub(min) < 10 || max < 24 || min > 232 {
            continue;
        }
        let (h, _, _) = rgb_to_hsl(r, g, b);
        let index = ((h / 30.0).floor() as usize).min(11);
        let bucket = &mut buckets[index];
        bucket.0 += 1;
        bucket.1 += r as u64;
        bucket.2 += g as u64;
        bucket.3 += b as u64;
    }
    let mut colors: Vec<_> = buckets
        .into_iter()
        .filter(|(count, _, _, _)| *count > 0)
        .map(|(count, r, g, b)| {
            (
                count,
                format!(
                    "#{:02x}{:02x}{:02x}",
                    r / u64::from(count),
                    g / u64::from(count),
                    b / u64::from(count)
                ),
            )
        })
        .collect();
    colors.sort_by_key(|(count, _)| std::cmp::Reverse(*count));
    colors.into_iter().take(5).map(|(_, color)| color).collect()
}

fn is_raster_extension(extension: &str) -> bool {
    matches!(
        extension,
        "jpg" | "jpeg" | "png" | "gif" | "webp" | "bmp" | "ico" | "tif" | "tiff"
    )
}

fn write_thumbnail_and_palette(image: &image::DynamicImage, path: &Path) -> Result<Vec<String>> {
    let thumbnail = image.thumbnail(560, 560);
    thumbnail.save(path)?;
    let small = image.thumbnail(64, 64);
    let rgb = small.to_rgb8();
    let mut buckets: Vec<(u32, u64, u64, u64)> = vec![(0, 0, 0, 0); 12];
    for pixel in rgb.pixels() {
        let [r, g, b] = pixel.0;
        let max = r.max(g).max(b);
        let min = r.min(g).min(b);
        if max.saturating_sub(min) < 10 || max < 24 || min > 232 {
            continue;
        }
        let (h, _, _) = rgb_to_hsl(r, g, b);
        let index = ((h / 30.0).floor() as usize).min(11);
        let bucket = &mut buckets[index];
        bucket.0 += 1;
        bucket.1 += r as u64;
        bucket.2 += g as u64;
        bucket.3 += b as u64;
    }
    let mut colors: Vec<_> = buckets
        .into_iter()
        .filter(|(count, _, _, _)| *count > 0)
        .map(|(count, r, g, b)| {
            (
                count,
                format!(
                    "#{:02x}{:02x}{:02x}",
                    r / u64::from(count),
                    g / u64::from(count),
                    b / u64::from(count)
                ),
            )
        })
        .collect();
    colors.sort_by_key(|(count, _)| std::cmp::Reverse(*count));
    Ok(colors.into_iter().take(5).map(|(_, color)| color).collect())
}

fn rgb_to_hsl(r: u8, g: u8, b: u8) -> (f32, f32, f32) {
    let r = r as f32 / 255.0;
    let g = g as f32 / 255.0;
    let b = b as f32 / 255.0;
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let l = (max + min) / 2.0;
    if max == min {
        return (0.0, 0.0, l);
    }
    let delta = max - min;
    let s = if l > 0.5 {
        delta / (2.0 - max - min)
    } else {
        delta / (max + min)
    };
    let h = if max == r {
        60.0 * (((g - b) / delta) % 6.0)
    } else if max == g {
        60.0 * ((b - r) / delta + 2.0)
    } else {
        60.0 * ((r - g) / delta + 4.0)
    };
    (if h < 0.0 { h + 360.0 } else { h }, s, l)
}

fn column_exists(conn: &Connection, table: &str, column: &str) -> Result<bool> {
    let mut stmt = conn.prepare(&format!("PRAGMA table_info({table})"))?;
    let names = stmt.query_map([], |row| row.get::<_, String>(1))?;
    for name in names {
        if name? == column {
            return Ok(true);
        }
    }
    Ok(false)
}

fn collect_eagle_folder_names(
    folders: &[Value],
    output: &mut std::collections::HashMap<String, String>,
) {
    for folder in folders {
        if let (Some(id), Some(name)) = (
            folder.get("id").and_then(Value::as_str),
            folder.get("name").and_then(Value::as_str),
        ) {
            output.insert(id.to_string(), name.to_string());
        }
        if let Some(children) = folder.get("children").and_then(Value::as_array) {
            collect_eagle_folder_names(children, output);
        }
    }
}

#[derive(Default)]
pub struct ImportReport {
    pub imported: usize,
    pub failed: usize,
    pub assets: Vec<Asset>,
    pub errors: Vec<String>,
}

struct AssetRow {
    id: String,
    name: String,
    managed_path: String,
    thumbnail_path: Option<String>,
    original_path: Option<String>,
    url: String,
    extension: String,
    mime: String,
    size_bytes: u64,
    width: Option<u32>,
    height: Option<u32>,
    rating: u8,
    notes: String,
    tags_json: String,
    folders_json: String,
    palette_json: String,
    sha256: String,
    imported_at: String,
    modified_at: Option<String>,
    trashed: bool,
}

impl AssetRow {
    fn into_asset(self) -> Result<Asset> {
        Ok(Asset {
            id: self.id,
            name: self.name,
            managed_path: PathBuf::from(self.managed_path),
            thumbnail_path: self.thumbnail_path.map(PathBuf::from),
            original_path: self.original_path,
            url: self.url,
            extension: self.extension,
            mime: self.mime,
            size_bytes: self.size_bytes,
            width: self.width,
            height: self.height,
            rating: self.rating,
            notes: self.notes,
            tags: serde_json::from_str(&self.tags_json).unwrap_or_default(),
            folders: serde_json::from_str(&self.folders_json).unwrap_or_default(),
            palette: serde_json::from_str(&self.palette_json).unwrap_or_default(),
            sha256: self.sha256,
            imported_at: DateTime::parse_from_rfc3339(&self.imported_at)
                .map(|date| date.with_timezone(&Utc))
                .unwrap_or_else(|_| Utc::now()),
            modified_at: self.modified_at.and_then(|date| {
                DateTime::parse_from_rfc3339(&date)
                    .ok()
                    .map(|date| date.with_timezone(&Utc))
            }),
            trashed: self.trashed,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn imports_image_and_persists_metadata() {
        let root = std::env::temp_dir().join(format!("aerie-test-{}", Uuid::new_v4()));
        let source_dir = std::env::temp_dir().join(format!("aerie-test-src-{}", Uuid::new_v4()));
        fs::create_dir_all(&source_dir).unwrap();
        let source = source_dir.join("sample.png");
        let image = image::RgbImage::from_fn(64, 64, |x, _y| {
            if x < 32 {
                image::Rgb([220, 20, 30])
            } else {
                image::Rgb([20, 80, 220])
            }
        });
        image.save(&source).unwrap();

        let mut library = Library::open(root.clone()).unwrap();
        let report = library.import_paths(&[source]).unwrap();
        assert_eq!(report.imported, 1);
        assert_eq!(report.failed, 0);
        let asset = &report.assets[0];
        assert_eq!(asset.width, Some(64));
        assert_eq!(asset.height, Some(64));
        assert!(
            asset
                .thumbnail_path
                .as_ref()
                .is_some_and(|path| path.exists())
        );
        assert!(!asset.palette.is_empty());
        assert_eq!(library.assets().unwrap().len(), 1);
        assert!(
            root.join("metadata")
                .join(format!("{}.json", asset.id))
                .exists()
        );
        let _ = fs::remove_dir_all(root);
        let _ = fs::remove_dir_all(source_dir);
    }

    #[test]
    fn imports_eagle_library_item_metadata() {
        let root = std::env::temp_dir().join(format!("aerie-test-{}", Uuid::new_v4()));
        let eagle = std::env::temp_dir().join(format!("EagleTest-{}.library", Uuid::new_v4()));
        let info = eagle.join("images").join("ITEM001.info");
        fs::create_dir_all(&info).unwrap();
        fs::write(
            eagle.join("metadata.json"),
            r#"{"folders":[{"id":"FOLDER1","name":"Inspiration","children":[]}],"smartFolders":[]}"#,
        )
        .unwrap();
        let image = image::RgbImage::from_fn(16, 16, |_x, _y| image::Rgb([200, 40, 60]));
        image.save(info.join("reference.png")).unwrap();
        fs::write(
            info.join("metadata.json"),
            r#"{"id":"ITEM001","name":"reference","ext":"png","tags":["red","print"],"folders":["FOLDER1"],"isDeleted":false,"url":"https://example.com/reference","annotation":"client reference","modificationTime":1760000000000,"star":4}"#,
        )
        .unwrap();

        let mut library = Library::open(root.clone()).unwrap();
        let report = library.import_eagle_library(&eagle).unwrap();
        assert_eq!(report.failed, 0, "{:?}", report.errors);
        assert_eq!(report.imported, 1);
        let asset = &report.assets[0];
        assert_eq!(asset.name, "reference.png");
        assert_eq!(asset.tags, vec!["red", "print"]);
        assert_eq!(asset.folders, vec!["Inspiration"]);
        assert_eq!(asset.rating, 4);
        assert_eq!(asset.notes, "client reference");
        assert_eq!(asset.url, "https://example.com/reference");
        assert!(!asset.trashed);
        let persisted = library.assets().unwrap();
        assert_eq!(persisted[0].url, "https://example.com/reference");
        let _ = fs::remove_dir_all(root);
        let _ = fs::remove_dir_all(eagle);
    }
}
