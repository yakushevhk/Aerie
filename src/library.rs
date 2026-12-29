use crate::model::{
    Asset, Comment, FolderEntry, QuickAccessItem, SmartCondition, SmartFolder, SmartRule, TagEntry,
    TagGroup, default_smart_folders,
};
use crate::neural::{active_neural_model_id, neural_image_embeddings, neural_text_embedding};
use anyhow::{Context as _, Result, bail};
use base64::Engine as _;
use chrono::{DateTime, Utc};
use rayon::prelude::*;
use rusqlite::{Connection, OpenFlags, OptionalExtension as _, params, params_from_iter};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::ffi::CString;
use std::fs;
use std::io::{Read as _, Seek as _, SeekFrom, Write};
use std::net::{IpAddr, SocketAddr, ToSocketAddrs as _};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering as AtomicOrdering};
use std::sync::{Arc, Mutex, OnceLock};
use uuid::Uuid;
use wait_timeout::ChildExt;
use walkdir::WalkDir;

fn portable_component_path(path: &Path) -> Result<String> {
    let mut parts = Vec::new();
    for component in path.components() {
        let std::path::Component::Normal(part) = component else {
            bail!("library path contains a non-portable component");
        };
        let part = part
            .to_str()
            .ok_or_else(|| anyhow::anyhow!("library path is not valid UTF-8"))?;
        if part.is_empty() || part == "." || part == ".." || part.contains(['/', '\\']) {
            bail!("library path contains an unsafe component");
        }
        parts.push(part);
    }
    if parts.is_empty() {
        bail!("library path is empty");
    }
    Ok(parts.join("/"))
}

fn legacy_library_relative(path: &Path) -> Option<PathBuf> {
    let mut components = Vec::new();
    for component in path.components() {
        match component {
            std::path::Component::Normal(part) => components.push(part.to_str()?.to_string()),
            std::path::Component::RootDir | std::path::Component::Prefix(_) => {}
            std::path::Component::CurDir | std::path::Component::ParentDir => return None,
        }
    }
    for (index, component) in components.iter().enumerate().rev() {
        if matches!(component.as_str(), "objects" | "thumbnails" | "history")
            && index + 1 < components.len()
        {
            return Some(components[index..].iter().collect::<PathBuf>());
        }
    }
    None
}

fn library_storage_path(root: &Path, path: &Path) -> Result<String> {
    let relative = if path.is_absolute() {
        if let Ok(relative) = path.strip_prefix(root) {
            relative.to_path_buf()
        } else {
            legacy_library_relative(path).ok_or_else(|| {
                anyhow::anyhow!(
                    "managed library path is outside the library root: {}",
                    path.display()
                )
            })?
        }
    } else {
        path.to_path_buf()
    };
    let portable = portable_component_path(&relative)?;
    if !matches!(
        portable.split('/').next(),
        Some("objects" | "thumbnails" | "history")
    ) {
        bail!("managed library path is outside objects/thumbnails/history");
    }
    Ok(portable)
}

fn validated_library_join(root: &Path, portable: &str) -> Result<PathBuf> {
    let relative = Path::new(portable);
    portable_component_path(relative)?;
    let mut cursor = root.to_path_buf();
    for component in relative.components() {
        cursor.push(component.as_os_str());
        if let Ok(metadata) = fs::symlink_metadata(&cursor)
            && metadata.file_type().is_symlink()
        {
            bail!(
                "managed library path crosses a symlink: {}",
                cursor.display()
            );
        }
    }
    let candidate = root.join(relative);
    if candidate.exists() {
        let canonical_root = fs::canonicalize(root)?;
        let canonical = fs::canonicalize(&candidate)?;
        if !canonical.starts_with(canonical_root) {
            bail!("managed library path escapes the library root");
        }
    }
    Ok(candidate)
}

fn rebase_library_path(root: &Path, stored: &str) -> Result<PathBuf> {
    let portable = library_storage_path(root, Path::new(stored))?;
    validated_library_join(root, &portable)
}

fn portable_asset(asset: &Asset, root: &Path) -> Result<Asset> {
    let mut portable = asset.clone();
    portable.managed_path = PathBuf::from(library_storage_path(root, &asset.managed_path)?);
    portable.thumbnail_path = asset
        .thumbnail_path
        .as_ref()
        .map(|path| library_storage_path(root, path).map(PathBuf::from))
        .transpose()?;
    Ok(portable)
}

fn csv_field(value: &str) -> String {
    if value.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", value.replace('"', "\"\""))
    } else {
        value.to_string()
    }
}

fn spreadsheet_safe_csv_field(value: &str) -> String {
    let protected = if value
        .chars()
        .next()
        .is_some_and(|character| matches!(character, '=' | '+' | '-' | '@' | '\t' | '\r' | ' '))
    {
        format!("'{value}")
    } else {
        value.to_string()
    };
    csv_field(&protected)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExportImageFormat {
    Jpeg,
    Png,
    WebP,
}

impl ExportImageFormat {
    pub fn extension(self) -> &'static str {
        match self {
            Self::Jpeg => "jpg",
            Self::Png => "png",
            Self::WebP => "webp",
        }
    }

    fn image_format(self) -> image::ImageFormat {
        match self {
            Self::Jpeg => image::ImageFormat::Jpeg,
            Self::Png => image::ImageFormat::Png,
            Self::WebP => image::ImageFormat::WebP,
        }
    }
}

pub fn sanitize_portable_file_name(input: &str, fallback: &str) -> String {
    let sanitized = input
        .chars()
        .map(|character| {
            if matches!(character, '/' | '\\' | '\0') || character.is_control() {
                '_'
            } else {
                character
            }
        })
        .collect::<String>()
        .trim_matches(['.', ' '])
        .chars()
        .take(180)
        .collect::<String>();
    if sanitized.is_empty() || sanitized == "." || sanitized == ".." {
        fallback.to_string()
    } else {
        sanitized
    }
}

pub fn validate_portable_file_name(input: &str) -> Result<()> {
    if input.is_empty()
        || input == "."
        || input == ".."
        || input.contains(['/', '\\', '\0'])
        || input.chars().any(char::is_control)
        || input.len() > 255
    {
        bail!("unsafe portable file name: {input:?}");
    }
    Ok(())
}

fn safe_archive_file_name(asset: &Asset) -> String {
    let extension = sanitize_portable_file_name(&asset.extension, "bin");
    let stem = asset
        .name
        .strip_suffix(&format!(".{}", asset.extension))
        .unwrap_or(&asset.name);
    format!("{}.{extension}", sanitize_portable_file_name(stem, "asset"))
}

fn publish_temporary_file_no_overwrite(temporary: &Path, target: &Path) -> Result<()> {
    match fs::hard_link(temporary, target) {
        Ok(()) => {
            let _ = fs::remove_file(temporary);
            Ok(())
        }
        Err(error) => {
            let _ = fs::remove_file(temporary);
            if target.exists() {
                bail!("export destination already exists: {}", target.display());
            }
            Err(error).with_context(|| {
                format!("could not publish export atomically: {}", target.display())
            })
        }
    }
}

#[cfg(target_os = "linux")]
fn rename_directory_no_overwrite(source: &Path, target: &Path) -> Result<()> {
    use std::os::unix::ffi::OsStrExt as _;
    let source_c = CString::new(source.as_os_str().as_bytes())?;
    let target_c = CString::new(target.as_os_str().as_bytes())?;
    // SAFETY: both CString pointers are NUL-terminated, live for the duration of
    // the call, and renameat2 only reads them synchronously.
    let result = unsafe {
        libc::renameat2(
            libc::AT_FDCWD,
            source_c.as_ptr(),
            libc::AT_FDCWD,
            target_c.as_ptr(),
            libc::RENAME_NOREPLACE,
        )
    };
    if result == 0 {
        return Ok(());
    }
    let error = std::io::Error::last_os_error();
    if target.exists() {
        bail!("export destination already exists: {}", target.display());
    }
    Err(error).with_context(|| {
        format!(
            "could not publish directory atomically: {}",
            target.display()
        )
    })
}

#[cfg(not(target_os = "linux"))]
fn rename_directory_no_overwrite(source: &Path, target: &Path) -> Result<()> {
    if target.exists() {
        bail!("export destination already exists: {}", target.display());
    }
    fs::rename(source, target)?;
    Ok(())
}

pub fn copy_file_no_overwrite(source: &Path, target: &Path) -> Result<()> {
    copy_file_no_overwrite_with_cancellation(source, target, &|| false)
}

fn copy_file_no_overwrite_with_cancellation(
    source: &Path,
    target: &Path,
    should_cancel: &dyn Fn() -> bool,
) -> Result<()> {
    copy_file_no_overwrite_with_cancellation_and_progress(source, target, should_cancel, None)
}

fn copy_file_no_overwrite_with_cancellation_and_progress(
    source: &Path,
    target: &Path,
    should_cancel: &dyn Fn() -> bool,
    write_progress: Option<&dyn Fn(u64)>,
) -> Result<()> {
    if target.exists() {
        bail!("export destination already exists: {}", target.display());
    }
    let parent = target
        .parent()
        .ok_or_else(|| anyhow::anyhow!("export destination has no parent"))?;
    fs::create_dir_all(parent)?;
    let temporary = parent.join(format!(
        ".aerie-copying-{}-{}",
        std::process::id(),
        Uuid::new_v4().simple()
    ));
    let mut cleanup = TemporaryFileCleanup::new(temporary.clone());
    atomic_copy_file_with_sha256_and_progress(source, &temporary, should_cancel, write_progress)?;
    publish_temporary_file_no_overwrite(&temporary, target)?;
    cleanup.commit();
    Ok(())
}

fn write_file_no_overwrite(contents: &[u8], target: &Path) -> Result<()> {
    if target.exists() {
        bail!("export destination already exists: {}", target.display());
    }
    let parent = target
        .parent()
        .ok_or_else(|| anyhow::anyhow!("export destination has no parent"))?;
    fs::create_dir_all(parent)?;
    let temporary = parent.join(format!(
        ".aerie-writing-text-{}-{}",
        std::process::id(),
        Uuid::new_v4().simple()
    ));
    let mut cleanup = TemporaryFileCleanup::new(temporary.clone());
    let mut output = fs::File::create(&temporary)?;
    output.write_all(contents)?;
    output.sync_data()?;
    drop(output);
    publish_temporary_file_no_overwrite(&temporary, target)?;
    cleanup.commit();
    Ok(())
}

pub fn unique_export_path(directory: &Path, name: &str) -> PathBuf {
    let mut reserved = std::collections::HashSet::new();
    unique_export_path_with_reserved(directory, name, &mut reserved)
}

pub fn unique_export_path_with_reserved(
    directory: &Path,
    name: &str,
    reserved: &mut std::collections::HashSet<PathBuf>,
) -> PathBuf {
    let name = sanitize_portable_file_name(name, "asset");
    let path = Path::new(&name);
    let stem = path
        .file_stem()
        .and_then(|value| value.to_str())
        .unwrap_or("asset");
    let extension = path.extension().and_then(|value| value.to_str());
    for index in 1..10_000 {
        let filename = if index == 1 {
            name.clone()
        } else {
            match extension {
                Some(extension) => format!("{stem}-{index:02}.{extension}"),
                None => format!("{stem}-{index:02}"),
            }
        };
        let candidate = directory.join(filename);
        if !candidate.exists() && !reserved.contains(&candidate) {
            reserved.insert(candidate.clone());
            return candidate;
        }
    }
    let candidate = directory.join(format!("{}-{}", Uuid::new_v4(), name));
    reserved.insert(candidate.clone());
    candidate
}

pub fn expand_rename_pattern(pattern: &str, asset: &Asset, index: usize) -> String {
    let original_stem = asset
        .name
        .strip_suffix(&format!(".{}", asset.extension))
        .unwrap_or(&asset.name);
    // Optional regex replace form: s/pattern/replacement/
    if let Some(rest) = pattern.strip_prefix("s/")
        && let Some((needle, replace)) = rest.split_once('/')
    {
        let replace = replace.strip_suffix('/').unwrap_or(replace);
        if let Ok(regex) = regex::Regex::new(needle) {
            return regex.replace_all(original_stem, replace).into_owned();
        }
    }
    let date = asset
        .modified_at
        .unwrap_or(asset.imported_at)
        .format("%Y-%m-%d")
        .to_string();
    let compact_date = asset
        .modified_at
        .unwrap_or(asset.imported_at)
        .format("%Y%m%d")
        .to_string();
    let tags = if asset.tags.is_empty() {
        "untagged".to_string()
    } else {
        asset.tags.join("-")
    };
    let mut name = pattern
        .replace("{name}", original_stem)
        .replace("{ext}", &asset.extension)
        .replace("{index}", &(index + 1).to_string())
        .replace("%N", &(index + 1).to_string())
        .replace("%DD", &compact_date)
        .replace("%D", &date)
        .replace("%T", &tags)
        .replace('*', original_stem);
    if let Ok(regex) = regex::Regex::new(r"\{n(?::(\d+))?\}") {
        name = regex
            .replace_all(&name, |captures: &regex::Captures<'_>| {
                let width = captures
                    .get(1)
                    .and_then(|capture| capture.as_str().parse::<usize>().ok())
                    .unwrap_or(0);
                format!("{:0width$}", index + 1, width = width)
            })
            .into_owned();
    }
    name
}

pub fn parse_export_dimension_spec(input: &str) -> Result<(Option<u32>, Option<u32>)> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return Ok((None, None));
    }
    let normalized = trimmed.replace('×', "x").replace('X', "x");
    let parse_dimension = |value: &str| -> Result<Option<u32>> {
        let value = value.trim();
        if value.is_empty() {
            return Ok(None);
        }
        let parsed = value
            .parse::<u32>()
            .with_context(|| format!("invalid export dimension `{value}`"))?;
        if !(1..=32_768).contains(&parsed) {
            bail!("export dimensions must be between 1 and 32768 pixels");
        }
        Ok(Some(parsed))
    };
    if let Some((width, height)) = normalized.split_once('x') {
        return Ok((parse_dimension(width)?, parse_dimension(height)?));
    }
    Ok((parse_dimension(&normalized)?, None))
}

#[derive(Clone, Debug)]
pub struct RasterExportJob {
    pub source: PathBuf,
    pub file_stem: String,
    pub label: String,
}

#[derive(Clone, Debug, Default)]
pub struct RasterExportReport {
    pub exported: usize,
    pub failed: usize,
    pub cancelled: bool,
    pub errors: Vec<String>,
    pub failed_indices: Vec<usize>,
    pub remaining_indices: Vec<usize>,
}

#[derive(Clone, Debug)]
pub struct BundleExportJob {
    pub kind: BundleExportJobKind,
    pub label: String,
}

#[derive(Clone, Debug)]
pub enum BundleExportJobKind {
    OriginalFile { source: PathBuf, target: PathBuf },
    MetadataCsv { assets: Vec<Asset>, target: PathBuf },
    Eaglepack { assets: Vec<Asset>, target: PathBuf },
    EagleLibrary { assets: Vec<Asset>, target: PathBuf },
}

#[derive(Clone, Debug, Default)]
pub struct BundleExportReport {
    pub exported: usize,
    pub failed: usize,
    pub cancelled: bool,
    pub errors: Vec<String>,
    pub failed_indices: Vec<usize>,
    pub remaining_indices: Vec<usize>,
}

impl BundleExportReport {
    pub fn retry_indices(&self) -> Vec<usize> {
        let mut indices = self.failed_indices.clone();
        indices.extend(self.remaining_indices.iter().copied());
        indices.sort_unstable();
        indices.dedup();
        indices
    }
}

pub fn export_raster_jobs_with_options(
    jobs: &[RasterExportJob],
    destination_directory: &Path,
    format: ExportImageFormat,
    max_width: Option<u32>,
    max_height: Option<u32>,
    should_cancel: impl Fn() -> bool,
    item_completed: impl Fn(),
) -> RasterExportReport {
    let mut report = RasterExportReport::default();
    for (index, job) in jobs.iter().enumerate() {
        if should_cancel() {
            report.cancelled = true;
            report.remaining_indices.extend(index..jobs.len());
            break;
        }
        match export_raster_image_with_options(
            &job.source,
            destination_directory,
            &job.file_stem,
            format,
            max_width,
            max_height,
        ) {
            Ok(_) => report.exported += 1,
            Err(error) => {
                report.failed += 1;
                report.failed_indices.push(index);
                report.errors.push(format!("{}: {error:#}", job.label));
            }
        }
        item_completed();
    }
    report
}

pub fn export_raster_image_with_options(
    source: &Path,
    destination_directory: &Path,
    file_stem: &str,
    format: ExportImageFormat,
    max_width: Option<u32>,
    max_height: Option<u32>,
) -> Result<PathBuf> {
    if !source.is_file() {
        bail!("source image does not exist: {}", source.display());
    }
    for value in [max_width, max_height].into_iter().flatten() {
        if !(1..=32_768).contains(&value) {
            bail!("export dimensions must be between 1 and 32768 pixels");
        }
    }
    let (source_width, source_height) = image::image_dimensions(source)
        .with_context(|| format!("could not read image dimensions: {}", source.display()))?;
    let source_width = source_width.max(1);
    let source_height = source_height.max(1);
    let scale = match (max_width, max_height) {
        (None, None) => 1.0,
        (width, height) => {
            let width_scale = width
                .map(|value| value as f64 / source_width as f64)
                .unwrap_or(f64::INFINITY);
            let height_scale = height
                .map(|value| value as f64 / source_height as f64)
                .unwrap_or(f64::INFINITY);
            width_scale.min(height_scale).min(1.0)
        }
    };
    if !scale.is_finite() || scale <= 0.0 {
        bail!("invalid export dimensions");
    }
    let target_width = ((source_width as f64 * scale).round() as u32).max(1);
    let target_height = ((source_height as f64 * scale).round() as u32).max(1);
    if u64::from(target_width) * u64::from(target_height) > 100_000_000 {
        bail!("export dimensions exceed the 100 megapixel safety limit");
    }
    let decoded = open_image_guessed(source)?;
    let decoded = if target_width == source_width && target_height == source_height {
        decoded
    } else {
        decoded.resize_exact(
            target_width,
            target_height,
            image::imageops::FilterType::Lanczos3,
        )
    };
    let output = if format == ExportImageFormat::Jpeg {
        let rgba = decoded.to_rgba8();
        let mut flattened = image::RgbaImage::from_pixel(
            rgba.width(),
            rgba.height(),
            image::Rgba([255, 255, 255, 255]),
        );
        for (x, y, pixel) in rgba.enumerate_pixels() {
            let alpha = u32::from(pixel.0[3]);
            let inverse = 255 - alpha;
            let base = flattened.get_pixel(x, y).0;
            flattened.put_pixel(
                x,
                y,
                image::Rgba([
                    ((u32::from(pixel.0[0]) * alpha + u32::from(base[0]) * inverse) / 255) as u8,
                    ((u32::from(pixel.0[1]) * alpha + u32::from(base[1]) * inverse) / 255) as u8,
                    ((u32::from(pixel.0[2]) * alpha + u32::from(base[2]) * inverse) / 255) as u8,
                    255,
                ]),
            );
        }
        image::DynamicImage::ImageRgba8(flattened)
    } else {
        decoded
    };
    fs::create_dir_all(destination_directory)?;
    let stem = sanitize_portable_file_name(
        Path::new(file_stem)
            .file_stem()
            .and_then(|value| value.to_str())
            .unwrap_or("image"),
        "image",
    );
    let dimension_suffix = if max_width.is_some() || max_height.is_some() {
        format!("-{target_width}x{target_height}")
    } else {
        String::new()
    };
    let target = unique_export_path(
        destination_directory,
        &format!("{stem}{dimension_suffix}.{}", format.extension()),
    );
    let temporary = destination_directory.join(format!(
        ".aerie-exporting-{}-{}",
        std::process::id(),
        Uuid::new_v4().simple()
    ));
    let mut cleanup = TemporaryFileCleanup::new(temporary.clone());
    output.save_with_format(&temporary, format.image_format())?;
    publish_temporary_file_no_overwrite(&temporary, &target)?;
    cleanup.commit();
    Ok(target)
}

pub fn asset_metadata_csv(assets: &[Asset]) -> String {
    asset_metadata_csv_with_mode(assets, false)
}

pub fn asset_metadata_csv_spreadsheet_safe(assets: &[Asset]) -> String {
    asset_metadata_csv_with_mode(assets, true)
}

fn asset_metadata_csv_with_mode(assets: &[Asset], spreadsheet_safe: bool) -> String {
    let mut csv = String::from(
        "id,name,extension,mime,size_bytes,width,height,duration_seconds,rating,tags,folders,notes,url,attribution,license,camera,iso,aperture,focal_length,shutter_speed,captured_at,bpm,imported_at,modified_at,trashed\n",
    );
    for asset in assets {
        csv.push_str(&format!(
            "{}\n",
            [
                asset.id.clone(),
                asset.name.clone(),
                asset.extension.clone(),
                asset.mime.clone(),
                asset.size_bytes.to_string(),
                asset
                    .width
                    .map(|value| value.to_string())
                    .unwrap_or_default(),
                asset
                    .height
                    .map(|value| value.to_string())
                    .unwrap_or_default(),
                asset
                    .duration_seconds
                    .map(|value| value.to_string())
                    .unwrap_or_default(),
                asset.rating.to_string(),
                asset.tags.join("|"),
                asset.folders.join("|"),
                asset.notes.clone(),
                asset.url.clone(),
                asset.attribution.clone().unwrap_or_default(),
                asset.license.clone().unwrap_or_default(),
                asset.camera.clone().unwrap_or_default(),
                asset.iso.map(|value| value.to_string()).unwrap_or_default(),
                asset
                    .aperture
                    .map(|value| value.to_string())
                    .unwrap_or_default(),
                asset
                    .focal_length
                    .map(|value| value.to_string())
                    .unwrap_or_default(),
                asset
                    .shutter_speed
                    .map(|value| value.to_string())
                    .unwrap_or_default(),
                asset
                    .captured_at
                    .map(|value| value.to_rfc3339())
                    .unwrap_or_default(),
                asset.bpm.map(|value| value.to_string()).unwrap_or_default(),
                asset.imported_at.to_rfc3339(),
                asset
                    .modified_at
                    .map(|value| value.to_rfc3339())
                    .unwrap_or_default(),
                asset.trashed.to_string(),
            ]
            .iter()
            .map(|value| {
                if spreadsheet_safe {
                    spreadsheet_safe_csv_field(value)
                } else {
                    csv_field(value)
                }
            })
            .collect::<Vec<_>>()
            .join(",")
        ));
    }
    csv
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum CatalogValue {
    Null,
    Integer(i64),
    Real(f64),
    Text(String),
    Blob(Vec<u8>),
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct CatalogTableSnapshot {
    pub columns: Vec<String>,
    pub rows: Vec<Vec<CatalogValue>>,
}

#[derive(Debug, Default)]
pub struct ImportControl {
    cancelled: AtomicBool,
    completed: AtomicUsize,
    total: AtomicUsize,
    active: Mutex<Vec<String>>,
}

impl ImportControl {
    pub fn cancel(&self) {
        self.cancelled.store(true, AtomicOrdering::Relaxed);
    }

    pub fn is_cancelled(&self) -> bool {
        self.cancelled.load(AtomicOrdering::Relaxed)
    }

    pub fn progress(&self) -> (usize, usize) {
        (
            self.completed.load(AtomicOrdering::Relaxed),
            self.total.load(AtomicOrdering::Relaxed),
        )
    }

    pub fn add_total(&self, additional: usize) {
        self.total.fetch_add(additional, AtomicOrdering::Relaxed);
    }

    pub fn complete_one(&self) {
        self.completed.fetch_add(1, AtomicOrdering::Relaxed);
    }

    pub fn begin_file(&self, path: &Path) {
        if let Ok(mut active) = self.active.lock() {
            active.push(path.display().to_string());
        }
    }

    pub fn finish_file(&self, path: &Path) {
        if let Ok(mut active) = self.active.lock() {
            let display = path.display().to_string();
            if let Some(index) = active.iter().position(|current| *current == display) {
                active.remove(index);
            }
        }
    }

    pub fn active_summary(&self) -> Option<String> {
        let active = self.active.lock().ok()?;
        if active.is_empty() {
            return None;
        }
        let mut summary = active.first()?.clone();
        if active.len() > 1 {
            summary.push_str(&format!(" +{} more", active.len() - 1));
        }
        Some(summary)
    }
}

fn catalog_value(value: rusqlite::types::Value) -> CatalogValue {
    match value {
        rusqlite::types::Value::Null => CatalogValue::Null,
        rusqlite::types::Value::Integer(value) => CatalogValue::Integer(value),
        rusqlite::types::Value::Real(value) => CatalogValue::Real(value),
        rusqlite::types::Value::Text(value) => CatalogValue::Text(value),
        rusqlite::types::Value::Blob(value) => CatalogValue::Blob(value),
    }
}

fn sql_catalog_value(value: &CatalogValue) -> rusqlite::types::Value {
    match value {
        CatalogValue::Null => rusqlite::types::Value::Null,
        CatalogValue::Integer(value) => rusqlite::types::Value::Integer(*value),
        CatalogValue::Real(value) => rusqlite::types::Value::Real(*value),
        CatalogValue::Text(value) => rusqlite::types::Value::Text(value.clone()),
        CatalogValue::Blob(value) => rusqlite::types::Value::Blob(value.clone()),
    }
}

fn validate_catalog_table(table: &str) -> Result<()> {
    if matches!(
        table,
        "folder_entries" | "tag_entries" | "tag_groups" | "quick_access"
    ) {
        Ok(())
    } else {
        bail!("unsupported catalog table {table}")
    }
}

struct StagingCleanup {
    path: PathBuf,
}

impl StagingCleanup {
    fn new(path: PathBuf) -> Self {
        Self { path }
    }
}

impl Drop for StagingCleanup {
    fn drop(&mut self) {
        let parent = self.path.parent().map(Path::to_path_buf);
        let _ = fs::remove_dir_all(&self.path);
        if let Some(parent) = parent {
            let _ = fs::remove_dir(parent);
        }
    }
}

const MAX_CUSTOM_THUMBNAIL_BYTES: u64 = 16 * 1024 * 1024;
const MAX_CUSTOM_THUMBNAIL_DIMENSION: u32 = 8192;
const MAX_CUSTOM_THUMBNAIL_PIXELS: u64 = 33_554_432;

fn validated_custom_thumbnail_image(source: &Path) -> Result<image::DynamicImage> {
    let metadata = fs::symlink_metadata(source)
        .with_context(|| format!("custom thumbnail source unavailable: {}", source.display()))?;
    if metadata.file_type().is_symlink() {
        bail!("custom thumbnail source must not be a symlink");
    }
    if !metadata.is_file() {
        bail!("custom thumbnail source must be a regular file");
    }
    if metadata.len() == 0 {
        bail!("custom thumbnail source is empty");
    }
    if metadata.len() > MAX_CUSTOM_THUMBNAIL_BYTES {
        bail!("custom thumbnail source is larger than 16 MiB");
    }
    let reader = image::ImageReader::open(source)
        .with_context(|| format!("custom thumbnail source unavailable: {}", source.display()))?
        .with_guessed_format()
        .context("custom thumbnail source could not be decoded")?;
    let format = reader
        .format()
        .ok_or_else(|| anyhow::anyhow!("custom thumbnail source is not a supported image"))?;
    if !matches!(
        format,
        image::ImageFormat::Png
            | image::ImageFormat::Jpeg
            | image::ImageFormat::WebP
            | image::ImageFormat::Gif
            | image::ImageFormat::Bmp
            | image::ImageFormat::Tiff
            | image::ImageFormat::Ico
    ) {
        bail!("custom thumbnail source format is not supported");
    }
    let (width, height) = reader
        .into_dimensions()
        .context("custom thumbnail source has invalid image dimensions")?;
    if width == 0
        || height == 0
        || width > MAX_CUSTOM_THUMBNAIL_DIMENSION
        || height > MAX_CUSTOM_THUMBNAIL_DIMENSION
        || u64::from(width) * u64::from(height) > MAX_CUSTOM_THUMBNAIL_PIXELS
    {
        bail!("custom thumbnail dimensions are too large");
    }
    image::open(source).context("custom thumbnail source could not be decoded")
}

fn encode_png_thumbnail_bytes(path: &Path) -> Result<Vec<u8>> {
    let bytes = fs::read(path)?;
    if image::guess_format(&bytes).ok() == Some(image::ImageFormat::Png) {
        return Ok(bytes);
    }
    let image = image::open(path)
        .with_context(|| format!("could not decode thumbnail {}", path.display()))?;
    let mut encoded = Vec::new();
    image
        .write_to(
            &mut std::io::Cursor::new(&mut encoded),
            image::ImageFormat::Png,
        )
        .context("could not encode thumbnail as PNG")?;
    Ok(encoded)
}

fn normalize_imported_thumbnail_png(bytes: &[u8]) -> Result<Vec<u8>> {
    if image::guess_format(bytes).ok() == Some(image::ImageFormat::Png) {
        return Ok(bytes.to_vec());
    }
    let image =
        image::load_from_memory(bytes).context("imported thumbnail is not a valid image")?;
    let mut encoded = Vec::new();
    image
        .write_to(
            &mut std::io::Cursor::new(&mut encoded),
            image::ImageFormat::Png,
        )
        .context("could not normalize imported thumbnail to PNG")?;
    Ok(encoded)
}

fn atomic_write_file(path: &Path, bytes: &[u8]) -> Result<()> {
    let parent = path
        .parent()
        .ok_or_else(|| anyhow::anyhow!("atomic write path has no parent"))?;
    fs::create_dir_all(parent)?;
    let file_name = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("file");
    let temporary = parent.join(format!(
        ".aerie-tmp-{}-{}-{}",
        std::process::id(),
        file_name,
        Uuid::new_v4().simple()
    ));
    let write_result = (|| -> Result<()> {
        let mut file = fs::File::create(&temporary)?;
        file.write_all(bytes)?;
        file.sync_data()?;
        fs::rename(&temporary, path)?;
        Ok(())
    })();
    if write_result.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    write_result
}

/// Read a JSON file, quarantining malformed state beside the original rather
/// than silently overwriting it on the next save.
pub fn read_json_with_quarantine<T: serde::de::DeserializeOwned>(path: &Path) -> Option<T> {
    let bytes = fs::read(path).ok()?;
    match serde_json::from_slice::<T>(&bytes) {
        Ok(value) => Some(value),
        Err(_) => {
            let file_name = path
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or("data.json");
            let stamp = Utc::now().format("%Y%m%dT%H%M%SZ");
            let mut quarantine = path.with_file_name(format!("{file_name}.corrupt-{stamp}"));
            if quarantine.exists() {
                quarantine = path.with_file_name(format!(
                    "{file_name}.corrupt-{stamp}-{}",
                    Uuid::new_v4().simple()
                ));
            }
            let _ = fs::rename(path, quarantine);
            None
        }
    }
}

pub fn write_json_atomic<T: serde::Serialize>(path: &Path, value: &T) -> Result<()> {
    let bytes = serde_json::to_vec_pretty(value)?;
    atomic_write_file(path, &bytes)
}

fn atomic_copy_file(source: &Path, target: &Path) -> Result<()> {
    let parent = target
        .parent()
        .ok_or_else(|| anyhow::anyhow!("atomic copy path has no parent"))?;
    fs::create_dir_all(parent)?;
    let file_name = target
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("file");
    let temporary = parent.join(format!(
        ".aerie-tmp-{}-{}-{}",
        std::process::id(),
        file_name,
        Uuid::new_v4().simple()
    ));
    let copy_result = (|| -> Result<()> {
        let mut input = fs::File::open(source)?;
        let mut output = fs::File::create(&temporary)?;
        std::io::copy(&mut input, &mut output)?;
        output.sync_data()?;
        fs::rename(&temporary, target)?;
        Ok(())
    })();
    if copy_result.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    copy_result
}

fn atomic_copy_file_with_sha256(
    source: &Path,
    target: &Path,
    should_cancel: &dyn Fn() -> bool,
) -> Result<(u64, String)> {
    atomic_copy_file_with_sha256_and_progress(source, target, should_cancel, None)
}

fn atomic_copy_file_with_sha256_and_progress(
    source: &Path,
    target: &Path,
    should_cancel: &dyn Fn() -> bool,
    write_progress: Option<&dyn Fn(u64)>,
) -> Result<(u64, String)> {
    let parent = target
        .parent()
        .ok_or_else(|| anyhow::anyhow!("atomic copy path has no parent"))?;
    fs::create_dir_all(parent)?;
    let file_name = target
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("file");
    let temporary = parent.join(format!(
        ".aerie-tmp-{}-{}-{}",
        std::process::id(),
        file_name,
        Uuid::new_v4().simple()
    ));
    let copy_result = (|| -> Result<(u64, String)> {
        let mut input = fs::File::open(source)?;
        let mut output = fs::File::create(&temporary)?;
        let mut hasher = Sha256::new();
        let mut buffer = vec![0_u8; 1024 * 1024];
        let mut copied = 0_u64;
        loop {
            if should_cancel() {
                bail!("file copy cancelled");
            }
            let read = input.read(&mut buffer)?;
            if read == 0 {
                break;
            }
            hasher.update(&buffer[..read]);
            output.write_all(&buffer[..read])?;
            copied += read as u64;
            if let Some(progress) = write_progress {
                progress(copied);
            }
        }
        output.sync_data()?;
        fs::rename(&temporary, target)?;
        Ok((copied, hex::encode(hasher.finalize())))
    })();
    if copy_result.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    copy_result
}

#[cfg(unix)]
fn available_disk_bytes(path: &Path) -> Option<u64> {
    use std::os::unix::ffi::OsStrExt as _;
    let path = CString::new(path.as_os_str().as_bytes()).ok()?;
    let mut stats = std::mem::MaybeUninit::<libc::statvfs>::uninit();
    // SAFETY: `path` is a valid NUL-terminated CString and `stats` points to
    // writable statvfs storage that is read only after a successful call.
    if unsafe { libc::statvfs(path.as_ptr(), stats.as_mut_ptr()) } != 0 {
        return None;
    }
    // SAFETY: statvfs initialized the storage when it returned success.
    let stats = unsafe { stats.assume_init() };
    u64::from(stats.f_bavail).checked_mul(u64::from(stats.f_frsize))
}

#[cfg(not(unix))]
fn available_disk_bytes(_path: &Path) -> Option<u64> {
    None
}

fn validate_copy_disk_budget(source_bytes: u64, available_bytes: u64) -> Result<()> {
    const COPY_HEADROOM_BYTES: u64 = 16 * 1024 * 1024;
    let required = source_bytes.saturating_add(COPY_HEADROOM_BYTES);
    if available_bytes < required {
        bail!(
            "insufficient disk space in library: need {} bytes total ({} copy bytes plus working space), only {} bytes available",
            required,
            source_bytes,
            available_bytes
        );
    }
    Ok(())
}

fn ensure_copy_disk_budget(library_root: &Path, source_bytes: u64) -> Result<()> {
    if let Some(available) = available_disk_bytes(library_root) {
        validate_copy_disk_budget(source_bytes, available)?;
    }
    Ok(())
}

struct ImportArtifactGuard {
    root: PathBuf,
    id: String,
    extension: String,
    committed: bool,
}

impl ImportArtifactGuard {
    fn new(root: &Path, id: &str, extension: &str) -> Result<Self> {
        let guard = Self {
            root: root.to_path_buf(),
            id: id.to_string(),
            extension: extension.to_string(),
            committed: false,
        };
        atomic_write_file(
            &guard.marker_path(),
            serde_json::json!({
                "kind": "import",
                "id": id,
                "extension": extension,
                "createdAt": Utc::now().to_rfc3339(),
                "ownerPid": std::process::id(),
            })
            .to_string()
            .as_bytes(),
        )?;
        Ok(guard)
    }

    fn marker_path(&self) -> PathBuf {
        self.root
            .join("objects")
            .join(format!(".pending-import-{}.json", self.id))
    }

    fn managed_path(&self) -> PathBuf {
        self.root
            .join("objects")
            .join(format!("{}.{}", self.id, self.extension))
    }

    fn commit(mut self) {
        self.committed = true;
        let _ = fs::remove_file(self.marker_path());
    }
}

impl Drop for ImportArtifactGuard {
    fn drop(&mut self) {
        if self.committed {
            return;
        }
        let _ = fs::remove_file(self.managed_path());
        let _ = fs::remove_file(
            self.root
                .join("objects")
                .join(format!(".incoming-import-{}.{}", self.id, self.extension)),
        );
        let _ = fs::remove_file(self.marker_path());
        if let Ok(entries) = fs::read_dir(self.root.join("objects")) {
            for path in entries.filter_map(|entry| entry.ok().map(|entry| entry.path())) {
                let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
                    continue;
                };
                if name.starts_with(&format!("{}-material", self.id))
                    || name.starts_with(&format!("{}-texture", self.id))
                {
                    let _ = fs::remove_file(path);
                }
            }
        }
        if let Ok(entries) = fs::read_dir(self.root.join("thumbnails")) {
            for path in entries.filter_map(|entry| entry.ok().map(|entry| entry.path())) {
                if path
                    .file_stem()
                    .and_then(|stem| stem.to_str())
                    .is_some_and(|stem| stem == self.id)
                {
                    let _ = fs::remove_file(path);
                }
            }
        }
    }
}

fn reconcile_interrupted_imports(conn: &Connection, root: &Path) -> Result<()> {
    for temporary in [
        root.join("objects"),
        root.join("thumbnails"),
        root.join("metadata"),
    ]
    .into_iter()
    .flat_map(|directory| fs::read_dir(directory).into_iter().flatten())
    .filter_map(std::result::Result::ok)
    .map(|entry| entry.path())
    {
        let Some(temp_name) = temporary
            .file_name()
            .and_then(|name| name.to_str())
            .and_then(|name| name.strip_prefix(".aerie-tmp-"))
            .map(str::to_string)
        else {
            continue;
        };
        let owner_pid = temp_name
            .split('-')
            .next()
            .and_then(|pid| pid.parse::<u64>().ok());
        let owner_running = owner_pid.is_some_and(|pid| {
            pid == u64::from(std::process::id())
                || (cfg!(unix) && std::path::Path::new("/proc").join(pid.to_string()).exists())
        });
        if !owner_running {
            let _ = fs::remove_file(temporary);
        }
    }
    let objects = root.join("objects");
    let Ok(entries) = fs::read_dir(&objects) else {
        return Ok(());
    };
    for marker in entries
        .filter_map(std::result::Result::ok)
        .map(|entry| entry.path())
        .filter(|path| {
            path.file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.starts_with(".pending-import-") && name.ends_with(".json"))
        })
    {
        let Ok(text) = fs::read_to_string(&marker) else {
            let _ = fs::remove_file(&marker);
            continue;
        };
        let Ok(value) = serde_json::from_str::<Value>(&text) else {
            let _ = fs::remove_file(&marker);
            continue;
        };
        let Some(id) = value.get("id").and_then(Value::as_str) else {
            let _ = fs::remove_file(&marker);
            continue;
        };
        let extension = value
            .get("extension")
            .and_then(Value::as_str)
            .unwrap_or("bin");
        let owner_pid = value.get("ownerPid").and_then(Value::as_u64);
        let owner_is_current = owner_pid == Some(u64::from(std::process::id()));
        let owner_is_running = owner_pid.is_some_and(|pid| {
            cfg!(unix) && std::path::Path::new("/proc").join(pid.to_string()).exists()
        });
        if owner_is_current || owner_is_running {
            continue;
        }
        let exists = conn
            .query_row("SELECT 1 FROM assets WHERE id=?1", params![id], |_| Ok(()))
            .optional()?
            .is_some();
        if !exists {
            let _ = fs::remove_file(objects.join(format!("{id}.{extension}")));
            let _ = fs::remove_file(objects.join(format!(".incoming-import-{id}.{extension}")));
            if let Ok(thumbnails) = fs::read_dir(root.join("thumbnails")) {
                for path in thumbnails.filter_map(|entry| entry.ok().map(|entry| entry.path())) {
                    if path
                        .file_stem()
                        .and_then(|stem| stem.to_str())
                        .is_some_and(|stem| stem == id)
                    {
                        let _ = fs::remove_file(path);
                    }
                }
            }
        }
        let _ = fs::remove_file(marker);
    }
    Ok(())
}

const EAGLEPACK_MAX_ENTRIES: usize = 20_000;
const EAGLEPACK_MAX_ENTRY_BYTES: u64 = 256 * 1024 * 1024;
const EAGLEPACK_MAX_TOTAL_BYTES: u64 = 1024 * 1024 * 1024;
const EAGLEPACK_MAX_PACK_JSON_BYTES: u64 = 2 * 1024 * 1024;
const EAGLEPACK_MAX_COMPRESSION_RATIO: u64 = 100;

struct EaglepackPlanEntry {
    index: usize,
    name: PathBuf,
    size: u64,
    is_directory: bool,
}

struct EaglepackPlan {
    entries: Vec<EaglepackPlanEntry>,
    pack_index: usize,
}

fn strict_archive_path(raw_name: &str) -> Result<PathBuf> {
    let path = Path::new(raw_name);
    if raw_name.is_empty()
        || raw_name.contains('\\')
        || path.is_absolute()
        || !path
            .components()
            .all(|component| matches!(component, std::path::Component::Normal(_)))
    {
        bail!("eaglepack entry has an unsafe path: {raw_name}");
    }
    Ok(path.to_path_buf())
}

fn scan_eaglepack_central_directory(file: &mut fs::File) -> Result<()> {
    let file_len = file.metadata()?.len();
    if file_len < 22 {
        bail!("eaglepack is too short to be a zip archive");
    }
    let tail_len = file_len.min(66_000);
    file.seek(SeekFrom::End(-(tail_len as i64)))?;
    let mut tail = vec![0_u8; tail_len as usize];
    file.read_exact(&mut tail)?;
    let signature = 0x0605_4b50_u32.to_le_bytes();
    let Some(eocd_position) = tail
        .windows(4)
        .rposition(|window| window == signature.as_slice())
    else {
        bail!("eaglepack zip end-of-central-directory is missing");
    };
    let eocd = &tail[eocd_position..];
    if eocd.len() < 22 {
        bail!("eaglepack zip end-of-central-directory is truncated");
    }
    let read_u16 = |bytes: &[u8], offset: usize| {
        u16::from_le_bytes([bytes[offset], bytes[offset + 1]]) as usize
    };
    let read_u32 = |bytes: &[u8], offset: usize| {
        u32::from_le_bytes([
            bytes[offset],
            bytes[offset + 1],
            bytes[offset + 2],
            bytes[offset + 3],
        ]) as u64
    };
    let entry_count = read_u16(eocd, 10);
    let central_size = read_u32(eocd, 12);
    let central_offset = read_u32(eocd, 16);
    if entry_count > EAGLEPACK_MAX_ENTRIES {
        bail!(
            "eaglepack has {} entries; maximum is {}",
            entry_count,
            EAGLEPACK_MAX_ENTRIES
        );
    }
    if central_size > 16 * 1024 * 1024 || central_offset.saturating_add(central_size) > file_len {
        bail!("eaglepack central directory is invalid or too large");
    }
    file.seek(SeekFrom::Start(central_offset))?;
    let mut central = vec![0_u8; central_size as usize];
    file.read_exact(&mut central)?;
    let mut cursor = 0_usize;
    let mut targets = std::collections::HashSet::new();
    for _ in 0..entry_count {
        if cursor + 46 > central.len()
            || central[cursor..cursor + 4] != 0x0201_4b50_u32.to_le_bytes()
        {
            bail!("eaglepack central directory entry is malformed");
        }
        let name_len = read_u16(&central, cursor + 28);
        let extra_len = read_u16(&central, cursor + 30);
        let comment_len = read_u16(&central, cursor + 32);
        let external_attributes = read_u32(&central, cursor + 38) as u32;
        let name_start = cursor + 46;
        let name_end = name_start
            .checked_add(name_len)
            .filter(|end| *end <= central.len())
            .ok_or_else(|| anyhow::anyhow!("eaglepack entry name is truncated"))?;
        let raw_name = String::from_utf8_lossy(&central[name_start..name_end]).to_string();
        let path = strict_archive_path(&raw_name)?;
        if !targets.insert(path.clone()) {
            bail!("eaglepack repeats target {}", path.display());
        }
        let unix_mode = external_attributes >> 16;
        if unix_mode & 0o170000 == 0o120000 {
            bail!("eaglepack entry {} is a symlink", path.display());
        }
        cursor = name_end
            .checked_add(extra_len)
            .and_then(|cursor| cursor.checked_add(comment_len))
            .filter(|cursor| *cursor <= central.len())
            .ok_or_else(|| anyhow::anyhow!("eaglepack central directory is truncated"))?;
    }
    Ok(())
}

fn validate_eaglepack_archive(archive: &mut zip::ZipArchive<fs::File>) -> Result<EaglepackPlan> {
    if archive.len() > EAGLEPACK_MAX_ENTRIES {
        bail!(
            "eaglepack has {} entries; maximum is {}",
            archive.len(),
            EAGLEPACK_MAX_ENTRIES
        );
    }
    let mut entries = Vec::new();
    let mut pack_index = None;
    let mut total_uncompressed = 0_u64;
    let mut targets = std::collections::HashSet::new();
    for index in 0..archive.len() {
        let entry = archive.by_index(index)?;
        let Some(name) = entry.enclosed_name().map(|path| path.to_path_buf()) else {
            bail!("eaglepack entry {index} has an unsafe path");
        };
        if entry.is_symlink() {
            bail!("eaglepack entry {} is a symlink", name.display());
        }
        if let Some(mode) = entry.unix_mode() {
            let kind = mode & 0o170000;
            if kind != 0 && kind != 0o100000 && kind != 0o040000 {
                bail!(
                    "eaglepack entry {} uses unsupported file mode {mode:o}",
                    name.display()
                );
            }
        }
        if !targets.insert(name.clone()) {
            bail!("eaglepack repeats target {}", name.display());
        }
        let size = entry.size();
        if size > EAGLEPACK_MAX_ENTRY_BYTES {
            bail!(
                "eaglepack entry {} is too large ({} bytes)",
                name.display(),
                size
            );
        }
        let compressed = entry.compressed_size();
        if compressed > 0
            && size > 1024 * 1024
            && size / compressed.max(1) > EAGLEPACK_MAX_COMPRESSION_RATIO
        {
            bail!(
                "eaglepack entry {} exceeds the compression ratio limit",
                name.display()
            );
        }
        total_uncompressed = total_uncompressed.saturating_add(size);
        if total_uncompressed > EAGLEPACK_MAX_TOTAL_BYTES {
            bail!("eaglepack uncompressed content exceeds the size limit");
        }
        if name == Path::new("pack.json") {
            if entry.is_dir() {
                bail!("eaglepack pack.json is a directory");
            }
            if size > EAGLEPACK_MAX_PACK_JSON_BYTES {
                bail!("eaglepack pack.json is too large");
            }
            pack_index = Some(index);
        } else {
            let first = name
                .components()
                .next()
                .and_then(|component| component.as_os_str().to_str())
                .unwrap_or_default();
            if first.ends_with(".info") {
                entries.push(EaglepackPlanEntry {
                    index,
                    name,
                    size,
                    is_directory: entry.is_dir(),
                });
            }
        }
    }
    let Some(pack_index) = pack_index else {
        bail!("eaglepack pack.json is missing");
    };
    Ok(EaglepackPlan {
        entries,
        pack_index,
    })
}

fn extract_bounded_entry(
    entry: &mut zip::read::ZipFile<'_, fs::File>,
    output: &mut fs::File,
    max_bytes: u64,
    should_cancel: &dyn Fn() -> bool,
) -> Result<u64> {
    let mut written = 0_u64;
    let mut buffer = vec![0_u8; 1024 * 1024];
    loop {
        if should_cancel() {
            bail!("archive extraction cancelled");
        }
        let remaining = max_bytes.saturating_add(1).saturating_sub(written);
        if remaining == 0 {
            break;
        }
        let chunk = remaining.min(buffer.len() as u64) as usize;
        let read = entry.read(&mut buffer[..chunk])?;
        if read == 0 {
            break;
        }
        output.write_all(&buffer[..read])?;
        written += read as u64;
    }
    if written > max_bytes {
        bail!("archive entry exceeded its size limit while extracting");
    }
    Ok(written)
}

fn cleanup_interrupted_staging(root: &Path) {
    let incoming = root.join("incoming");
    let Ok(entries) = fs::read_dir(&incoming) else {
        return;
    };
    for path in entries.filter_map(|entry| entry.ok().map(|entry| entry.path())) {
        if path
            .file_name()
            .and_then(|name| name.to_str())
            .is_some_and(|name| name.starts_with("eaglepack-"))
        {
            let _ = fs::remove_dir_all(path);
        }
    }
}

fn reconcile_interrupted_file_replacements(root: &Path) {
    let objects = root.join("objects");
    let Ok(entries) = fs::read_dir(&objects) else {
        return;
    };
    for path in entries.filter_map(|entry| entry.ok().map(|entry| entry.path())) {
        let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
            continue;
        };
        if let Some(rest) = name.strip_prefix('.') {
            if let Some(target_name) = rest.strip_suffix(".aerie-replace-backup") {
                let target = objects.join(target_name);
                if target.exists() {
                    let _ = fs::remove_file(&path);
                } else {
                    let _ = fs::rename(&path, &target);
                }
            } else if rest.strip_suffix(".aerie-replacing").is_some() {
                let _ = fs::remove_file(&path);
            }
        }
    }
}

struct TemporaryFileCleanup {
    path: PathBuf,
    committed: bool,
}

impl TemporaryFileCleanup {
    fn new(path: PathBuf) -> Self {
        Self {
            path,
            committed: false,
        }
    }

    fn commit(&mut self) {
        self.committed = true;
    }
}

impl Drop for TemporaryFileCleanup {
    fn drop(&mut self) {
        if !self.committed {
            let _ = fs::remove_file(&self.path);
        }
    }
}

struct BackupStagingCleanup {
    path: PathBuf,
    committed: bool,
}

impl BackupStagingCleanup {
    fn new(path: PathBuf) -> Self {
        Self {
            path,
            committed: false,
        }
    }

    fn commit(&mut self) {
        self.committed = true;
    }
}

impl Drop for BackupStagingCleanup {
    fn drop(&mut self) {
        if !self.committed {
            let _ = fs::remove_dir_all(&self.path);
        }
    }
}

fn copy_backup_files(source: &Path, target: &Path, should_cancel: &dyn Fn() -> bool) -> Result<()> {
    fs::create_dir_all(target)?;
    for entry in fs::read_dir(source)? {
        if should_cancel() {
            bail!("library backup cancelled");
        }
        let entry = entry?;
        let name = entry.file_name();
        if matches!(
            name.to_str(),
            Some("library.db" | "library.db-wal" | "library.db-shm" | "cache" | "incoming")
        ) {
            continue;
        }
        let source_path = entry.path();
        let target_path = target.join(&name);
        let file_type = entry.file_type()?;
        if file_type.is_symlink() {
            bail!("library backup refuses symlink {}", source_path.display());
        }
        if file_type.is_dir() {
            copy_backup_files(&source_path, &target_path, should_cancel)?;
        } else if file_type.is_file() {
            atomic_copy_file_with_sha256(&source_path, &target_path, should_cancel)?;
        }
    }
    Ok(())
}

fn copy_restore_files(source: &Path, target: &Path) -> Result<()> {
    fs::create_dir_all(target)?;
    for entry in fs::read_dir(source)? {
        let entry = entry?;
        let name = entry.file_name();
        if matches!(
            name.to_str(),
            Some("library.db-wal" | "library.db-shm" | "cache" | "incoming")
        ) {
            continue;
        }
        let source_path = entry.path();
        let target_path = target.join(&name);
        let file_type = entry.file_type()?;
        if file_type.is_symlink() {
            bail!("library restore refuses symlink {}", source_path.display());
        }
        if file_type.is_dir() {
            copy_restore_files(&source_path, &target_path)?;
        } else if file_type.is_file() {
            atomic_copy_file(&source_path, &target_path)?;
        }
    }
    Ok(())
}

fn sha256_file(path: &Path) -> Result<(u64, String)> {
    let mut input = fs::File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buffer = vec![0_u8; 1024 * 1024];
    let mut size = 0_u64;
    loop {
        let read = input.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
        size += read as u64;
    }
    Ok((size, hex::encode(hasher.finalize())))
}

fn backup_file_entries(root: &Path) -> Result<Vec<Value>> {
    let mut entries = Vec::new();
    for entry in WalkDir::new(root).follow_links(false) {
        let entry = entry?;
        if !entry.file_type().is_file() {
            continue;
        }
        let path = entry.path();
        let relative = path
            .strip_prefix(root)
            .map_err(|_| anyhow::anyhow!("backup file escaped the staging root"))?;
        let portable = portable_component_path(relative)?;
        if matches!(
            portable.as_str(),
            "library.db" | "library.db-wal" | "library.db-shm" | "backup-manifest.json"
        ) || portable.starts_with("cache/")
            || portable.starts_with("incoming/")
        {
            continue;
        }
        let (size, sha256) = sha256_file(path)?;
        entries.push(json!({
            "path": portable,
            "size": size,
            "sha256": sha256,
        }));
    }
    entries.sort_by(|left, right| {
        left["path"]
            .as_str()
            .unwrap_or_default()
            .cmp(right["path"].as_str().unwrap_or_default())
    });
    Ok(entries)
}

fn write_backup_manifest(root: &Path) -> Result<()> {
    let files = backup_file_entries(root)?;
    atomic_write_file(
        &root.join("backup-manifest.json"),
        serde_json::to_vec_pretty(&json!({
            "format": "aerielib-backup-v2",
            "createdAt": Utc::now().to_rfc3339(),
            "sqliteBackup": "online",
            "integrityCheck": "ok",
            "files": files,
        }))?
        .as_slice(),
    )
}

fn verify_backup_manifest(root: &Path) -> Result<()> {
    let manifest: Value = serde_json::from_slice(&fs::read(root.join("backup-manifest.json"))?)?;
    if manifest.get("format").and_then(Value::as_str) != Some("aerielib-backup-v2") {
        bail!("backup manifest is missing the v2 file verification manifest");
    }
    let files = manifest
        .get("files")
        .and_then(Value::as_array)
        .ok_or_else(|| anyhow::anyhow!("backup manifest file list is missing"))?;
    for entry in files {
        let portable = entry
            .get("path")
            .and_then(Value::as_str)
            .ok_or_else(|| anyhow::anyhow!("backup manifest file path is invalid"))?;
        portable_component_path(Path::new(portable))?;
        let expected_size = entry
            .get("size")
            .and_then(Value::as_u64)
            .ok_or_else(|| anyhow::anyhow!("backup manifest file size is invalid"))?;
        let expected_sha = entry
            .get("sha256")
            .and_then(Value::as_str)
            .ok_or_else(|| anyhow::anyhow!("backup manifest file hash is invalid"))?;
        let path = validated_library_join(root, portable)?;
        let (size, sha256) = sha256_file(&path)
            .with_context(|| format!("backup file is missing or unreadable: {portable}"))?;
        if size != expected_size || sha256 != expected_sha {
            bail!("backup file verification failed: {portable}");
        }
    }
    Ok(())
}

fn verify_backup_asset_objects(database: &Connection, root: &Path) -> Result<()> {
    let mut stmt = database.prepare("SELECT managed_path,sha256 FROM assets")?;
    let rows = stmt
        .query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })?
        .collect::<std::result::Result<Vec<_>, _>>()?;
    for (managed_path, expected_sha) in rows {
        let path = validated_library_join(root, &managed_path)?;
        let (_, sha256) = sha256_file(&path).with_context(|| {
            format!("database references a missing or unreadable object in backup: {managed_path}")
        })?;
        if sha256 != expected_sha {
            bail!("backup object content does not match the database hash: {managed_path}");
        }
    }
    Ok(())
}

fn copy_stream_with_cancellation<R: std::io::Read, W: std::io::Write>(
    input: &mut R,
    output: &mut W,
    should_cancel: &dyn Fn() -> bool,
    bytes_written: &dyn Fn(u64),
) -> Result<u64> {
    let mut buffer = vec![0_u8; 1024 * 1024];
    let mut copied = 0_u64;
    loop {
        if should_cancel() {
            bail!("export cancelled");
        }
        if cfg!(debug_assertions)
            && let Ok(delay_ms) = std::env::var("AERIE_TEST_ARCHIVE_EXPORT_COPY_DELAY_MS")
            && let Ok(delay_ms) = delay_ms.parse::<u64>()
            && delay_ms > 0
        {
            std::thread::sleep(std::time::Duration::from_millis(delay_ms));
        }
        let read = input.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        output.write_all(&buffer[..read])?;
        copied += read as u64;
        bytes_written(copied);
    }
    Ok(copied)
}

fn backup_payload_bytes(root: &Path) -> Result<u64> {
    let mut total = 0_u64;
    for entry in WalkDir::new(root).follow_links(false) {
        let entry = entry?;
        if !entry.file_type().is_file() {
            continue;
        }
        let relative = entry
            .path()
            .strip_prefix(root)
            .map_err(|_| anyhow::anyhow!("backup payload escaped the library root"))?;
        let portable = portable_component_path(relative)?;
        if matches!(portable.as_str(), "library.db-wal" | "library.db-shm")
            || portable.starts_with("cache/")
            || portable.starts_with("incoming/")
        {
            continue;
        }
        total = total.saturating_add(entry.metadata()?.len());
    }
    Ok(total)
}

fn integrity_check_database(path: &Path) -> Result<()> {
    let connection = Connection::open_with_flags(
        path,
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_URI,
    )?;
    let integrity: String = connection.query_row("PRAGMA integrity_check", [], |row| row.get(0))?;
    if integrity != "ok" {
        bail!("database integrity check failed: {integrity}");
    }
    Ok(())
}

fn write_restore_marker(path: &Path, value: &Value) -> Result<()> {
    atomic_write_file(path, serde_json::to_vec_pretty(value)?.as_slice())
}

fn restore_marker_cleanup(path: &Path) {
    if path
        .file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| name.starts_with(".aerie-restore-") && name.ends_with(".json"))
    {
        let _ = fs::remove_file(path);
    }
}

fn reconcile_interrupted_restore(root: &Path) {
    let Some(parent) = root.parent() else {
        return;
    };
    let Ok(entries) = fs::read_dir(parent) else {
        return;
    };
    for marker in entries
        .filter_map(std::result::Result::ok)
        .map(|entry| entry.path())
        .filter(|path| {
            path.file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.starts_with(".aerie-restore-") && name.ends_with(".json"))
        })
    {
        let Ok(value) = fs::read_to_string(&marker)
            .ok()
            .and_then(|text| serde_json::from_str::<Value>(&text).ok())
            .ok_or_else(|| anyhow::anyhow!("invalid marker"))
        else {
            restore_marker_cleanup(&marker);
            continue;
        };
        if value.get("target").and_then(Value::as_str) != Some(root.to_string_lossy().as_ref()) {
            continue;
        }
        let staging = PathBuf::from(
            value
                .get("staging")
                .and_then(Value::as_str)
                .unwrap_or_default(),
        );
        let rollback = PathBuf::from(
            value
                .get("rollback")
                .and_then(Value::as_str)
                .unwrap_or_default(),
        );
        match value.get("state").and_then(Value::as_str) {
            Some("staged") => {
                let _ = fs::remove_dir_all(staging);
            }
            Some("current-moved") => {
                if root.exists() {
                    let _ = fs::remove_dir_all(staging);
                    let _ = fs::remove_dir_all(rollback);
                } else if staging.exists() {
                    if fs::rename(&staging, root).is_ok() {
                        let _ = fs::remove_dir_all(rollback);
                    }
                } else if rollback.exists() {
                    let _ = fs::rename(&rollback, root);
                }
            }
            Some("restored") => {
                let _ = fs::remove_dir_all(staging);
                let _ = fs::remove_dir_all(rollback);
            }
            _ => {}
        }
        restore_marker_cleanup(&marker);
    }
}

fn collect_cache_files(root: &Path, files: &mut Vec<(std::time::SystemTime, u64, PathBuf)>) {
    let Ok(entries) = fs::read_dir(root) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_cache_files(&path, files);
        } else if let Ok(metadata) = entry.metadata() {
            files.push((
                metadata
                    .modified()
                    .unwrap_or(std::time::SystemTime::UNIX_EPOCH),
                metadata.len(),
                path,
            ));
        }
    }
}

pub fn enforce_cache_budget(root: &Path, budget_bytes: u64) -> u64 {
    if budget_bytes == 0 {
        return 0;
    }
    let cache_roots = [
        root.join("cache"),
        root.join("thumbnails").join("video-stream-v3"),
        root.join("thumbnails").join("office-pdf"),
        root.join("thumbnails").join("pdf-pages"),
    ];
    let mut files = Vec::new();
    for cache_root in &cache_roots {
        collect_cache_files(cache_root, &mut files);
    }
    let mut total = files.iter().map(|(_, size, _)| *size).sum::<u64>();
    if total <= budget_bytes {
        return 0;
    }
    files.sort_by_key(|(modified, _, _)| *modified);
    let mut reclaimed = 0;
    for (_, size, path) in files {
        if total <= budget_bytes {
            break;
        }
        if fs::remove_file(&path).is_ok() {
            total = total.saturating_sub(size);
            reclaimed += size;
        }
    }
    for cache_root in &cache_roots {
        remove_empty_directories(cache_root);
    }
    reclaimed
}

fn remove_empty_directories(path: &Path) {
    let Ok(entries) = fs::read_dir(path) else {
        return;
    };
    for entry in entries.flatten() {
        let child = entry.path();
        if child.is_dir() {
            remove_empty_directories(&child);
        }
    }
    let _ = fs::remove_dir(path);
}

pub struct Library {
    pub root: PathBuf,
    conn: Connection,
}

struct ImageEditSnapshot {
    seq: i64,
    operation: String,
    asset: Asset,
    backup_path: PathBuf,
}

fn is_loopback_host(host: &str) -> bool {
    host.eq_ignore_ascii_case("localhost") || host.ends_with(".localhost")
}

fn is_publicly_routable_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => {
            let octets = ip.octets();
            !(ip.is_private()
                || ip.is_loopback()
                || ip.is_link_local()
                || ip.is_broadcast()
                || ip.is_multicast()
                || ip.is_unspecified()
                || octets[0] == 0
                || (octets[0] == 100 && (octets[1] & 0xc0) == 64)
                || (octets[0] == 192 && octets[1] == 0 && (octets[2] == 0 || octets[2] == 2))
                || (octets[0] == 192 && octets[1] == 88 && octets[2] == 99)
                || (octets[0] == 198 && (octets[1] == 18 || octets[1] == 19))
                || (octets[0] == 198 && octets[1] == 51 && octets[2] == 100)
                || (octets[0] == 203 && octets[1] == 0 && octets[2] == 113)
                || octets[0] >= 240)
        }
        IpAddr::V6(ip) => {
            if let Some(mapped) = ip.to_ipv4_mapped() {
                return is_publicly_routable_ip(IpAddr::V4(mapped));
            }
            let segments = ip.segments();
            !(ip.is_loopback()
                || ip.is_unspecified()
                || ip.is_multicast()
                || segments[0] & 0xfe00 == 0xfc00
                || segments[0] & 0xffc0 == 0xfe80
                || segments[0] & 0xffc0 == 0xfec0
                || (segments[0] == 0x2001 && segments[1] == 0x0db8)
                || (segments[0] == 0x0100
                    && segments[1] == 0
                    && segments[2] == 0
                    && segments[3] == 0)
                || (segments[0] == 0x0064 && segments[1] == 0xff9b)
                || segments[0] & 0xfff0 == 0xfff0)
        }
    }
}

fn local_url_import_fixture_enabled() -> bool {
    std::env::var("AERIE_ALLOW_LOCAL_URL_IMPORT")
        .ok()
        .is_some_and(|value| value == "1" || value.eq_ignore_ascii_case("true"))
}

#[derive(Clone, Debug)]
struct ValidatedImportUrl {
    url: url::Url,
    host: String,
    port: u16,
    addresses: Vec<SocketAddr>,
}

#[derive(Debug)]
struct PinnedImportResolver {
    host: String,
    port: u16,
    addresses: Vec<SocketAddr>,
}

impl ureq::unversioned::resolver::Resolver for PinnedImportResolver {
    fn resolve(
        &self,
        uri: &ureq::http::Uri,
        _config: &ureq::config::Config,
        _timeout: ureq::unversioned::transport::NextTimeout,
    ) -> std::result::Result<ureq::unversioned::resolver::ResolvedSocketAddrs, ureq::Error> {
        let uri_host = uri
            .host()
            .unwrap_or_default()
            .trim_matches(|c| c == '[' || c == ']')
            .to_ascii_lowercase();
        let scheme_port = uri.port_u16().or_else(|| match uri.scheme_str() {
            Some("https") => Some(443),
            Some("http") => Some(80),
            _ => None,
        });
        if uri_host != self.host || scheme_port != Some(self.port) {
            return Err(ureq::Error::HostNotFound);
        }
        let mut resolved = <Self as ureq::unversioned::resolver::Resolver>::empty(self);
        for address in &self.addresses {
            let _ = resolved.try_push(*address);
        }
        if resolved.is_empty() {
            Err(ureq::Error::HostNotFound)
        } else {
            Ok(resolved)
        }
    }
}

fn resolve_import_url_with(raw: &str, allow_loopback_fixture: bool) -> Result<ValidatedImportUrl> {
    let parsed = url::Url::parse(raw).context("invalid import URL")?;
    if parsed.username() != "" || parsed.password().is_some() {
        bail!("import URLs must not contain credentials");
    }
    if parsed.fragment().is_some() {
        bail!("import URLs must not contain fragments");
    }
    let host = parsed
        .host_str()
        .ok_or_else(|| anyhow::anyhow!("import URL has no host"))?;
    let normalized_host = host
        .trim_matches(|c| c == '[' || c == ']')
        .to_ascii_lowercase();
    if normalized_host.is_empty() {
        bail!("import URL has no host");
    }
    let literal_ip = normalized_host.parse::<IpAddr>().ok();
    let loopback_host =
        is_loopback_host(&normalized_host) || literal_ip.is_some_and(|ip| ip.is_loopback());
    let scheme = parsed.scheme();
    if scheme == "http" {
        if !(loopback_host && allow_loopback_fixture) {
            bail!("plain HTTP imports are limited to explicitly enabled local fixtures");
        }
    } else if scheme != "https" {
        bail!("only HTTPS import URLs are allowed by default");
    }
    if loopback_host && !allow_loopback_fixture {
        bail!("loopback URL imports require AERIE_ALLOW_LOCAL_URL_IMPORT");
    }
    let port = parsed
        .port_or_known_default()
        .ok_or_else(|| anyhow::anyhow!("import URL has no valid port"))?;
    let addresses = if let Some(ip) = literal_ip {
        if loopback_host && allow_loopback_fixture {
            if !ip.is_loopback() {
                bail!("loopback fixture URL must resolve only to loopback addresses");
            }
        } else if !is_publicly_routable_ip(ip) {
            bail!("import URL host is not a public network address");
        }
        vec![SocketAddr::new(ip, port)]
    } else {
        let resolved = (normalized_host.as_str(), port)
            .to_socket_addrs()
            .context("import URL host could not be resolved")?
            .collect::<Vec<_>>();
        if resolved.is_empty() {
            bail!("import URL host did not resolve");
        }
        if loopback_host && allow_loopback_fixture {
            if resolved.iter().any(|address| !address.ip().is_loopback()) {
                bail!("loopback fixture URL must resolve only to loopback addresses");
            }
        } else if resolved
            .iter()
            .any(|address| !is_publicly_routable_ip(address.ip()))
        {
            bail!("import URL resolves to a private or non-public network address");
        }
        resolved
    };
    Ok(ValidatedImportUrl {
        url: parsed,
        host: normalized_host,
        port,
        addresses,
    })
}

#[cfg(test)]
fn validate_import_url(raw: &str) -> Result<url::Url> {
    resolve_import_url_with(raw, local_url_import_fixture_enabled()).map(|validated| validated.url)
}

fn resolve_import_redirect_with(
    current: &ValidatedImportUrl,
    location: &str,
    allow_loopback_fixture: bool,
) -> Result<ValidatedImportUrl> {
    let redirected = current
        .url
        .join(location)
        .context("redirect location is invalid")?;
    resolve_import_url_with(redirected.as_str(), allow_loopback_fixture)
}

fn percent_decode_url_component(value: &str) -> String {
    let bytes = value.as_bytes();
    let mut output = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%'
            && index + 2 < bytes.len()
            && let (Some(high), Some(low)) = (
                (bytes[index + 1] as char).to_digit(16),
                (bytes[index + 2] as char).to_digit(16),
            )
        {
            output.push(((high << 4) | low) as u8);
            index += 3;
            continue;
        }
        output.push(bytes[index]);
        index += 1;
    }
    String::from_utf8_lossy(&output).into_owned()
}

fn import_url_display_name(url: &url::Url) -> Option<String> {
    let segment = url
        .path_segments()?
        .rev()
        .find(|segment| !segment.is_empty())?;
    let decoded = percent_decode_url_component(segment);
    let sanitized = sanitize_portable_file_name(&decoded, "download");
    (!sanitized.trim().is_empty()).then_some(sanitized)
}

fn escape_html_attribute(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

fn find_ascii_case_insensitive(bytes: &[u8], needle: &[u8], start: usize) -> Option<usize> {
    bytes
        .get(start..)?
        .windows(needle.len())
        .position(|window| window.eq_ignore_ascii_case(needle))
        .map(|offset| start + offset)
}

fn inject_after_html_head_open_tag(html: &mut String, injection: &str) {
    let bytes = html.as_bytes();
    if let Some(start) = find_ascii_case_insensitive(bytes, b"<head", 0) {
        if let Some(offset) = find_ascii_case_insensitive(bytes, b">", start) {
            html.insert_str(offset + 1, injection);
            return;
        }
    }
    html.insert_str(0, injection);
}

fn safe_webpage_capture_html(url: &url::Url, html: &str) -> String {
    let csp = "<meta http-equiv=\"Content-Security-Policy\" content=\"default-src 'none'; img-src data:; style-src 'unsafe-inline'; font-src data:; media-src data:; connect-src 'none'; frame-src 'none';\">";
    let base = format!("<base href=\"{}\">", escape_html_attribute(url.as_str()));
    let injection = format!("{csp}{base}");
    let refresh = regex::Regex::new(r#"(?is)<meta\b[^>]*http-equiv\s*=\s*['"]?refresh['"]?[^>]*>"#)
        .expect("valid meta refresh regex");
    let sanitized = refresh.replace_all(html, "");
    let mut output = sanitized.into_owned();
    inject_after_html_head_open_tag(&mut output, &injection);
    output
}

fn webpage_capture_chrome_args(file_url: &str, screenshot: &Path) -> Vec<String> {
    vec![
        "--headless=new".into(),
        "--disable-gpu".into(),
        "--disable-plugins".into(),
        "--blink-settings=scriptEnabled=false".into(),
        "--disable-background-networking".into(),
        "--disable-component-update".into(),
        "--disable-domain-reliability".into(),
        "--disable-extensions".into(),
        "--disable-remote-fonts".into(),
        "--disable-sync".into(),
        "--no-first-run".into(),
        "--host-resolver-rules=MAP * ~NOTFOUND".into(),
        "--hide-scrollbars".into(),
        "--window-size=1440,1000".into(),
        "--virtual-time-budget=6000".into(),
        format!("--screenshot={}", screenshot.display()),
        file_url.into(),
    ]
}

fn absolute_restore_key(path: &Path) -> PathBuf {
    if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()
            .unwrap_or_else(|_| PathBuf::from("."))
            .join(path)
    }
}

fn restore_targets() -> &'static Mutex<std::collections::HashSet<PathBuf>> {
    static RESTORE_TARGETS: OnceLock<Mutex<std::collections::HashSet<PathBuf>>> = OnceLock::new();
    RESTORE_TARGETS.get_or_init(|| Mutex::new(std::collections::HashSet::new()))
}

fn restore_target_active(path: &Path) -> bool {
    let key = absolute_restore_key(path);
    restore_targets()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .contains(&key)
}

struct RestoreTargetGuard {
    key: PathBuf,
}

impl RestoreTargetGuard {
    fn begin(path: &Path) -> Result<Self> {
        let key = absolute_restore_key(path);
        let inserted = restore_targets()
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .insert(key.clone());
        if !inserted {
            bail!("another restore is already in progress for this library");
        }
        Ok(Self { key })
    }
}

impl Drop for RestoreTargetGuard {
    fn drop(&mut self) {
        restore_targets()
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .remove(&self.key);
    }
}

fn recover_interrupted_deletions(conn: &Connection, root: &Path) -> Result<()> {
    let Ok(entries) = fs::read_dir(root) else {
        return Ok(());
    };
    for staging in entries
        .filter_map(std::result::Result::ok)
        .map(|entry| entry.path())
        .filter(|path| {
            path.file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.starts_with(".aerie-delete-staging-"))
                && path.is_dir()
        })
    {
        let manifest_path = staging.join("manifest.json");
        let Ok(text) = fs::read_to_string(&manifest_path) else {
            let _ = fs::remove_dir_all(&staging);
            continue;
        };
        let Ok(manifest) = serde_json::from_str::<Value>(&text) else {
            let _ = fs::remove_dir_all(&staging);
            continue;
        };
        let asset_id = manifest
            .get("assetId")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let asset_still_exists = conn
            .query_row(
                "SELECT 1 FROM assets WHERE id=?1",
                params![asset_id],
                |_| Ok(()),
            )
            .optional()?
            .is_some();
        let mut restored_all = true;
        if asset_still_exists {
            if let Some(items) = manifest.get("entries").and_then(Value::as_array) {
                for item in items {
                    let Some(source_rel) = item.get("source").and_then(Value::as_str) else {
                        continue;
                    };
                    let Some(staged_name) = item.get("staged").and_then(Value::as_str) else {
                        continue;
                    };
                    let Ok(relative) = portable_component_path(Path::new(source_rel)) else {
                        restored_all = false;
                        continue;
                    };
                    let source = root.join(&relative);
                    let staged = staging.join(staged_name);
                    if staged.exists() && !source.exists() {
                        if let Some(parent) = source.parent() {
                            let _ = fs::create_dir_all(parent);
                        }
                        if fs::rename(&staged, &source).is_err() {
                            restored_all = false;
                        }
                    }
                }
            }
        }
        if restored_all {
            let _ = fs::remove_dir_all(&staging);
        }
    }
    Ok(())
}

fn migrate_asset_search_index(conn: &Connection) -> Result<()> {
    let existing: Option<String> = conn
        .query_row(
            "SELECT sql FROM sqlite_master WHERE type='table' AND name='asset_search'",
            [],
            |row| row.get(0),
        )
        .optional()?;
    let current = existing.as_deref().is_some_and(|sql| {
        let lower = sql.to_ascii_lowercase();
        lower.contains("trigram") && lower.contains("comments") && lower.contains("url")
    });
    if current {
        return Ok(());
    }
    conn.execute_batch(
        "DROP TABLE IF EXISTS asset_search;
         CREATE VIRTUAL TABLE asset_search USING fts5(
             id UNINDEXED,
             name,
             notes,
             tags,
             folders,
             extension,
             url,
             comments,
             tokenize='trigram'
         );",
    )?;
    let mut comments = std::collections::HashMap::<String, Vec<String>>::new();
    let mut comment_stmt =
        conn.prepare("SELECT asset_id,text FROM comments ORDER BY created_at")?;
    let comment_rows = comment_stmt.query_map([], |row| {
        Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
    })?;
    for row in comment_rows {
        let (asset_id, text) = row?;
        comments.entry(asset_id).or_default().push(text);
    }
    drop(comment_stmt);
    let mut asset_stmt =
        conn.prepare("SELECT id,name,notes,tags_json,folders_json,extension,url FROM assets")?;
    let asset_rows = asset_stmt
        .query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
                row.get::<_, String>(4)?,
                row.get::<_, String>(5)?,
                row.get::<_, String>(6)?,
            ))
        })?
        .collect::<std::result::Result<Vec<_>, _>>()?;
    drop(asset_stmt);
    let tx = conn.unchecked_transaction()?;
    for (id, name, notes, tags_json, folders_json, extension, url) in asset_rows {
        let tags = serde_json::from_str::<Vec<String>>(&tags_json).unwrap_or_default();
        let folders = serde_json::from_str::<Vec<String>>(&folders_json).unwrap_or_default();
        let comment_text = comments
            .get(&id)
            .map(|items| items.join(" "))
            .unwrap_or_default();
        tx.execute(
            "INSERT INTO asset_search (id,name,notes,tags,folders,extension,url,comments) VALUES (?1,?2,?3,?4,?5,?6,?7,?8)",
            params![
                id,
                name,
                notes,
                tags.join(" "),
                folders.join(" "),
                extension,
                url,
                comment_text,
            ],
        )?;
    }
    tx.commit()?;
    Ok(())
}

fn migrate_legacy_folder_passwords(conn: &Connection) -> Result<()> {
    let mut stmt = conn.prepare(
        "SELECT name,password FROM folder_entries WHERE password IS NOT NULL AND password != ''",
    )?;
    let rows = stmt
        .query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })?
        .collect::<std::result::Result<Vec<_>, _>>()?;
    for (name, stored) in rows {
        if !crate::folder_security::is_password_hash(&stored) {
            let migrated =
                crate::folder_security::migrate_legacy_password(&stored)?.ok_or_else(|| {
                    anyhow::anyhow!("legacy folder password migration produced no hash")
                })?;
            conn.execute(
                "UPDATE folder_entries SET password=?2 WHERE name=?1",
                params![name, migrated],
            )?;
        }
    }
    Ok(())
}

fn migrate_portable_library_paths(conn: &Connection, root: &Path) -> Result<()> {
    let mut stmt = conn.prepare("SELECT id,managed_path,thumbnail_path FROM assets")?;
    let rows = stmt
        .query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, Option<String>>(2)?,
            ))
        })?
        .collect::<std::result::Result<Vec<_>, _>>()?;
    for (id, managed_path, thumbnail_path) in rows {
        let portable_managed = library_storage_path(root, Path::new(&managed_path))?;
        let portable_thumbnail = thumbnail_path
            .as_deref()
            .map(|path| library_storage_path(root, Path::new(path)))
            .transpose()?;
        if portable_managed != managed_path
            || portable_thumbnail.as_deref() != thumbnail_path.as_deref()
        {
            conn.execute(
                "UPDATE assets SET managed_path=?2,thumbnail_path=?3 WHERE id=?1",
                params![id, portable_managed, portable_thumbnail],
            )?;
        }
    }

    let mut stmt = conn.prepare("SELECT seq,asset_json,backup_path FROM image_edit_history")?;
    let rows = stmt
        .query_map([], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
            ))
        })?
        .collect::<std::result::Result<Vec<_>, _>>()?;
    for (seq, asset_json, backup_path) in rows {
        let asset: Asset = serde_json::from_str(&asset_json)
            .context("portable migration found malformed image edit history metadata")?;
        let portable_asset_json = serde_json::to_string(&portable_asset(&asset, root)?)?;
        let portable_backup = library_storage_path(root, Path::new(&backup_path))?;
        conn.execute(
            "UPDATE image_edit_history SET asset_json=?2,backup_path=?3 WHERE seq=?1",
            params![seq, portable_asset_json, portable_backup],
        )?;
    }
    Ok(())
}

impl Library {
    pub fn default_root() -> PathBuf {
        dirs::data_local_dir()
            .unwrap_or_else(|| dirs::home_dir().unwrap_or_else(|| PathBuf::from(".")))
            .join("aerie")
            .join("default.aerielib")
    }

    pub fn open_default() -> Result<Self> {
        Self::open(Self::default_root())
    }

    pub fn open_read_only(root: PathBuf) -> Result<Self> {
        let root = fs::canonicalize(&root).unwrap_or(root);
        let database = root.join("library.db");
        let conn = Connection::open_with_flags(&database, OpenFlags::SQLITE_OPEN_READ_ONLY)
            .with_context(|| format!("open library read-only {}", database.display()))?;
        conn.busy_timeout(std::time::Duration::from_secs(10))?;
        Ok(Self { root, conn })
    }

    pub fn open(root: PathBuf) -> Result<Self> {
        const LIBRARY_SCHEMA_VERSION: i64 = 2;
        if restore_target_active(&root) {
            bail!("library restore is in progress; refusing to recreate the active library");
        }
        if !root.exists() {
            fs::create_dir_all(&root)?;
        }
        reconcile_interrupted_restore(&root);
        cleanup_interrupted_staging(&root);
        reconcile_interrupted_file_replacements(&root);
        let root = fs::canonicalize(&root).unwrap_or(root);
        let conn = Connection::open(root.join("library.db"))?;
        conn.busy_timeout(std::time::Duration::from_secs(10))?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "foreign_keys", "ON")?;
        let schema_version: i64 = conn.query_row("PRAGMA user_version", [], |row| row.get(0))?;
        // Create managed directories only after the database opened cleanly so
        // a corrupt library is left untouched rather than gaining empty dirs.
        fs::create_dir_all(root.join("objects"))?;
        fs::create_dir_all(root.join("thumbnails"))?;
        fs::create_dir_all(root.join("metadata"))?;
        fs::create_dir_all(root.join("history"))?;
        conn.execute_batch(
            r#"
            CREATE TABLE IF NOT EXISTS assets (
                id TEXT PRIMARY KEY,
                name TEXT NOT NULL,
                managed_path TEXT NOT NULL,
                thumbnail_path TEXT,
                original_path TEXT,
                url TEXT NOT NULL DEFAULT '',
                attribution TEXT,
                license TEXT,
                extension TEXT NOT NULL,
                mime TEXT NOT NULL,
                size_bytes INTEGER NOT NULL,
                duration_seconds REAL,
                camera TEXT,
                iso REAL,
                aperture REAL,
                focal_length REAL,
                shutter_speed REAL,
                captured_at TEXT,
                bpm REAL,
                width INTEGER,
                height INTEGER,
                rating INTEGER NOT NULL DEFAULT 0,
                notes TEXT NOT NULL DEFAULT '',
                tags_json TEXT NOT NULL DEFAULT '[]',
                folders_json TEXT NOT NULL DEFAULT '[]',
                order_json TEXT NOT NULL DEFAULT '{}',
                pinned_json TEXT NOT NULL DEFAULT '{}',
                palette_json TEXT NOT NULL DEFAULT '[]',
                palette_ratios_json TEXT NOT NULL DEFAULT '[]',
                sha256 TEXT NOT NULL,
                imported_at TEXT NOT NULL,
                modified_at TEXT,
                trashed INTEGER NOT NULL DEFAULT 0
            );
            CREATE INDEX IF NOT EXISTS idx_assets_hash ON assets(sha256);
            CREATE INDEX IF NOT EXISTS idx_assets_imported ON assets(imported_at DESC);
            CREATE INDEX IF NOT EXISTS idx_assets_trashed ON assets(trashed);
            CREATE TABLE IF NOT EXISTS comments (
                id TEXT PRIMARY KEY,
                asset_id TEXT NOT NULL,
                text TEXT NOT NULL,
                created_at TEXT NOT NULL,
                updated_at TEXT,
                x REAL,
                y REAL,
                width REAL,
                height REAL,
                duration REAL
            );
            CREATE INDEX IF NOT EXISTS idx_comments_asset ON comments(asset_id);
            CREATE TABLE IF NOT EXISTS image_edit_history (
                seq INTEGER PRIMARY KEY AUTOINCREMENT,
                asset_id TEXT NOT NULL,
                direction TEXT NOT NULL,
                operation TEXT NOT NULL,
                asset_json TEXT NOT NULL,
                backup_path TEXT NOT NULL,
                created_at TEXT NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_image_edit_history_asset
            ON image_edit_history(asset_id,direction,seq);
            CREATE TABLE IF NOT EXISTS folder_entries (
                id TEXT PRIMARY KEY,
                name TEXT NOT NULL UNIQUE,
                parent TEXT,
                tags_json TEXT NOT NULL DEFAULT '[]',
                password TEXT,
                password_tips TEXT,
                cover_id TEXT,
                order_by TEXT,
                sort_increase INTEGER
            );
            CREATE TABLE IF NOT EXISTS tag_entries (
                name TEXT PRIMARY KEY,
                starred INTEGER NOT NULL DEFAULT 0
            );
            CREATE TABLE IF NOT EXISTS quick_access (
                kind TEXT NOT NULL,
                target_id TEXT NOT NULL,
                position INTEGER NOT NULL,
                PRIMARY KEY(kind,target_id)
            );
            CREATE TABLE IF NOT EXISTS tag_groups (
                id TEXT PRIMARY KEY,
                name TEXT NOT NULL,
                tags_json TEXT NOT NULL,
                color TEXT
            );
            CREATE TABLE IF NOT EXISTS visual_embeddings (
                asset_id TEXT PRIMARY KEY,
                vector_json TEXT NOT NULL
            );
            CREATE TABLE IF NOT EXISTS neural_embeddings (
                asset_id TEXT PRIMARY KEY,
                vector_json TEXT NOT NULL,
                model TEXT NOT NULL
            );
            CREATE TABLE IF NOT EXISTS asset_source_metadata (
                asset_id TEXT PRIMARY KEY,
                metadata_json TEXT NOT NULL
            );
            CREATE TABLE IF NOT EXISTS perceptual_hashes (
                asset_id TEXT PRIMARY KEY,
                fingerprint TEXT NOT NULL
            );
            CREATE VIRTUAL TABLE IF NOT EXISTS asset_search USING fts5(
                id UNINDEXED,
                name,
                notes,
                tags,
                folders,
                extension,
                url,
                comments,
                tokenize='trigram'
            );
            "#,
        )?;
        if !column_exists(&conn, "assets", "url")? {
            conn.execute(
                "ALTER TABLE assets ADD COLUMN url TEXT NOT NULL DEFAULT ''",
                [],
            )?;
        }
        if !column_exists(&conn, "assets", "duration_seconds")? {
            conn.execute("ALTER TABLE assets ADD COLUMN duration_seconds REAL", [])?;
        }
        if !column_exists(&conn, "assets", "order_json")? {
            conn.execute(
                "ALTER TABLE assets ADD COLUMN order_json TEXT NOT NULL DEFAULT '{}'",
                [],
            )?;
        }
        if !column_exists(&conn, "assets", "pinned_json")? {
            conn.execute(
                "ALTER TABLE assets ADD COLUMN pinned_json TEXT NOT NULL DEFAULT '{}'",
                [],
            )?;
        }
        if !column_exists(&conn, "folder_entries", "position")? {
            conn.execute("ALTER TABLE folder_entries ADD COLUMN position INTEGER", [])?;
        }
        if !column_exists(&conn, "assets", "palette_ratios_json")? {
            conn.execute(
                "ALTER TABLE assets ADD COLUMN palette_ratios_json TEXT NOT NULL DEFAULT '[]'",
                [],
            )?;
        }
        for (column, definition) in [
            ("attribution", "TEXT"),
            ("license", "TEXT"),
            ("camera", "TEXT"),
            ("iso", "REAL"),
            ("aperture", "REAL"),
            ("focal_length", "REAL"),
            ("shutter_speed", "REAL"),
            ("captured_at", "TEXT"),
            ("bpm", "REAL"),
        ] {
            if !column_exists(&conn, "assets", column)? {
                conn.execute(
                    &format!("ALTER TABLE assets ADD COLUMN {column} {definition}"),
                    [],
                )?;
            }
        }
        for (column, definition) in [
            ("x", "REAL"),
            ("y", "REAL"),
            ("width", "REAL"),
            ("height", "REAL"),
            ("duration", "REAL"),
        ] {
            if !column_exists(&conn, "comments", column)? {
                conn.execute(
                    &format!("ALTER TABLE comments ADD COLUMN {column} {definition}"),
                    [],
                )?;
            }
        }
        for (column, definition) in [
            ("tags_json", "TEXT NOT NULL DEFAULT '[]'"),
            ("password", "TEXT"),
            ("password_tips", "TEXT"),
            ("cover_id", "TEXT"),
            ("order_by", "TEXT"),
            ("sort_increase", "INTEGER"),
        ] {
            if !column_exists(&conn, "folder_entries", column)? {
                conn.execute(
                    &format!("ALTER TABLE folder_entries ADD COLUMN {column} {definition}"),
                    [],
                )?;
            }
        }
        if !column_exists(&conn, "tag_groups", "color")? {
            conn.execute("ALTER TABLE tag_groups ADD COLUMN color TEXT", [])?;
        }
        if !column_exists(&conn, "tag_entries", "position")? {
            conn.execute("ALTER TABLE tag_entries ADD COLUMN position INTEGER", [])?;
        }
        if !column_exists(&conn, "tag_groups", "position")? {
            conn.execute("ALTER TABLE tag_groups ADD COLUMN position INTEGER", [])?;
        }
        migrate_asset_search_index(&conn)?;
        reconcile_interrupted_imports(&conn, &root)?;
        recover_interrupted_deletions(&conn, &root)?;
        migrate_legacy_folder_passwords(&conn)?;
        let nonportable_paths = conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM assets \
             WHERE managed_path NOT LIKE 'objects/%' \
             OR (thumbnail_path IS NOT NULL AND thumbnail_path NOT LIKE 'thumbnails/%')) \
             OR EXISTS(SELECT 1 FROM image_edit_history \
             WHERE backup_path NOT LIKE 'history/%')",
            [],
            |row| row.get::<_, i64>(0),
        )? != 0;
        if schema_version < LIBRARY_SCHEMA_VERSION || nonportable_paths {
            migrate_portable_library_paths(&conn, &root)?;
        }
        if schema_version < LIBRARY_SCHEMA_VERSION {
            conn.pragma_update(None, "user_version", LIBRARY_SCHEMA_VERSION)?;
        }
        Ok(Self { root, conn })
    }

    pub fn restore_backup(backup: &Path, target: &Path) -> Result<()> {
        let manifest_path = backup.join("backup-manifest.json");
        let manifest: Value = serde_json::from_slice(
            &fs::read(&manifest_path)
                .context("backup manifest is missing; refusing unverified restore")?,
        )?;
        if manifest.get("format").and_then(Value::as_str) != Some("aerielib-backup-v2") {
            bail!("unsupported or unverified backup format");
        }
        integrity_check_database(&backup.join("library.db"))?;
        let _restore_guard = RestoreTargetGuard::begin(target)?;
        let parent = target
            .parent()
            .ok_or_else(|| anyhow::anyhow!("restore target has no parent"))?;
        fs::create_dir_all(parent)?;
        let id = Uuid::new_v4().simple().to_string();
        let staging = parent.join(format!(".aerie-restore-staging-{id}"));
        let rollback = parent.join(format!(".aerie-restore-rollback-{id}"));
        let marker = parent.join(format!(".aerie-restore-{id}.json"));
        let marker_state = |state: &str| {
            write_restore_marker(
                &marker,
                &json!({
                    "state": state,
                    "target": target.to_string_lossy(),
                    "staging": staging.to_string_lossy(),
                    "rollback": rollback.to_string_lossy(),
                    "updatedAt": Utc::now().to_rfc3339(),
                }),
            )
        };
        let result = (|| -> Result<()> {
            copy_restore_files(backup, &staging)?;
            verify_backup_manifest(&staging)?;
            integrity_check_database(&staging.join("library.db"))?;
            marker_state("staged")?;
            if target.exists() {
                fs::rename(target, &rollback)?;
            }
            marker_state("current-moved")?;
            fs::rename(&staging, target)?;
            marker_state("restored")?;
            let _ = fs::remove_dir_all(&rollback);
            let _ = fs::remove_file(&marker);
            Ok(())
        })();
        if result.is_err() {
            if !target.exists() && rollback.exists() {
                let _ = fs::rename(&rollback, target);
            }
            let _ = fs::remove_dir_all(&staging);
            let _ = fs::remove_file(&marker);
        }
        result
    }

    pub fn backup_to(&self, target: &Path) -> Result<()> {
        self.backup_to_with_control(target, None)
    }

    pub fn backup_to_with_control(
        &self,
        target: &Path,
        control: Option<Arc<ImportControl>>,
    ) -> Result<()> {
        if target.exists() {
            bail!("backup destination already exists");
        }
        let parent = target
            .parent()
            .ok_or_else(|| anyhow::anyhow!("backup destination has no parent"))?;
        fs::create_dir_all(parent)?;
        let canonical_source = fs::canonicalize(&self.root)?;
        let canonical_parent = fs::canonicalize(parent)?;
        let destination_name = target
            .file_name()
            .ok_or_else(|| anyhow::anyhow!("backup destination has no directory name"))?;
        let canonical_destination = canonical_parent.join(destination_name);
        if canonical_destination == canonical_source
            || canonical_destination.starts_with(&canonical_source)
        {
            bail!("backup destination must not be the library or inside it");
        }
        if control
            .as_ref()
            .is_some_and(|control| control.is_cancelled())
        {
            bail!("library backup cancelled");
        }
        ensure_copy_disk_budget(parent, backup_payload_bytes(&self.root)?)?;
        let staging = parent.join(format!(
            ".aerie-backup-incomplete-{}",
            Uuid::new_v4().simple()
        ));
        let mut cleanup = BackupStagingCleanup::new(staging.clone());
        let database = staging.join("library.db");
        if let Some(parent) = database.parent() {
            fs::create_dir_all(parent)?;
        }
        let mut destination = Connection::open(&database)?;
        {
            let backup = rusqlite::backup::Backup::new(&self.conn, &mut destination)?;
            backup.run_to_completion(256, std::time::Duration::from_millis(5), None)?;
        }
        let integrity: String =
            destination.query_row("PRAGMA integrity_check", [], |row| row.get(0))?;
        if integrity != "ok" {
            bail!("backup database integrity check failed: {integrity}");
        }
        if control
            .as_ref()
            .is_some_and(|control| control.is_cancelled())
        {
            bail!("library backup cancelled");
        }
        copy_backup_files(&self.root, &staging, &|| {
            control
                .as_ref()
                .is_some_and(|control| control.is_cancelled())
        })?;
        verify_backup_asset_objects(&destination, &staging)?;
        drop(destination);
        write_backup_manifest(&staging)?;
        fs::rename(&staging, target)?;
        cleanup.commit();
        Ok(())
    }

    pub fn import_aerie_library(&mut self, root: &Path) -> Result<ImportReport> {
        self.import_aerie_library_with_control(root, None)
    }

    fn import_aerie_library_with_control(
        &mut self,
        root: &Path,
        control: Option<Arc<ImportControl>>,
    ) -> Result<ImportReport> {
        let mut report = ImportReport::default();
        if root == self.root {
            report
                .errors
                .push("cannot merge a library into itself".into());
            return Ok(report);
        }
        let source = Library::open(root.to_path_buf())?;
        let source_assets = source.assets()?;
        if let Some(control) = &control {
            control.add_total(source_assets.len());
        }
        let source_asset_count = source_assets.len();
        for (asset_index, source_asset) in source_assets.into_iter().enumerate() {
            if control
                .as_ref()
                .is_some_and(|control| control.is_cancelled())
            {
                report.cancelled = true;
                report.skipped += source_asset_count.saturating_sub(asset_index);
                if !report.skipped_paths.iter().any(|path| path == root) {
                    report.skipped_paths.push(root.to_path_buf());
                }
                break;
            }
            if let Some(control) = &control {
                control.begin_file(&source_asset.managed_path);
            }
            let import_result = match self.existing_asset(&source_asset.id)? {
                Some(existing) => Ok(existing),
                None => self.import_file_with_id(
                    &source_asset.managed_path,
                    Some(source_asset.id.as_str()),
                ),
            };
            match import_result {
                Ok(mut imported) => {
                    imported.name = source_asset.name.clone();
                    imported.rating = source_asset.rating;
                    imported.notes = source_asset.notes.clone();
                    imported.tags = source_asset.tags.clone();
                    imported.folders = source_asset.folders.clone();
                    imported.url = source_asset.url.clone();
                    imported.trashed = source_asset.trashed;
                    imported.modified_at = source_asset.modified_at;
                    imported.order = source_asset.order.clone();
                    imported.pinned = source_asset.pinned.clone();
                    imported.duration_seconds = source_asset.duration_seconds;
                    imported.camera = source_asset.camera.clone();
                    imported.iso = source_asset.iso;
                    imported.aperture = source_asset.aperture;
                    imported.focal_length = source_asset.focal_length;
                    imported.shutter_speed = source_asset.shutter_speed;
                    imported.captured_at = source_asset.captured_at;
                    imported.bpm = source_asset.bpm;
                    self.update_asset(&imported)?;
                    if let Some(metadata) =
                        source.source_metadata(&source_asset.id).map(Value::Object)
                    {
                        self.save_source_metadata(&imported.id, &metadata);
                    }
                    for mut comment in source.comments(&source_asset.id)? {
                        comment.asset_id = imported.id.clone();
                        self.save_comment(&comment)?;
                    }
                    report.imported += 1;
                }
                Err(error) => {
                    report.failed += 1;
                    report.errors.push(format!(
                        "{}: {error:#}",
                        source_asset.managed_path.display()
                    ));
                }
            }
            if let Some(control) = &control {
                control.finish_file(&source_asset.managed_path);
                control.complete_one();
            }
        }
        for entry in source.folder_entries()? {
            let _ = self.save_folder_entry(&entry);
        }
        for folder in source.smart_folders()? {
            let _ = self.save_smart_folder(&folder);
        }
        for tag in source.tag_entries()? {
            let _ = self.upsert_tag(&tag.name, tag.starred);
        }
        for group in source.tag_groups()? {
            let _ = self.save_tag_group(&group);
        }
        let mut quick_access = self.quick_access().unwrap_or_default();
        for item in source.quick_access()? {
            if !quick_access
                .iter()
                .any(|existing| existing.kind == item.kind && existing.id == item.id)
            {
                quick_access.push(item);
            }
        }
        let _ = self.save_quick_access(&quick_access);
        let source_icon = root.join("icon.png");
        let target_icon = self.root.join("icon.png");
        if source_icon.exists() && !target_icon.exists() {
            let _ = fs::copy(source_icon, target_icon);
        }
        Ok(report)
    }

    pub fn import_eaglepack(&mut self, path: &Path) -> Result<ImportReport> {
        self.import_eaglepack_with_control(path, None)
    }

    fn import_eaglepack_with_control(
        &mut self,
        path: &Path,
        control: Option<Arc<ImportControl>>,
    ) -> Result<ImportReport> {
        let mut scan_file = fs::File::open(path)?;
        scan_eaglepack_central_directory(&mut scan_file)?;
        drop(scan_file);
        let file = fs::File::open(path)?;
        let mut archive = zip::ZipArchive::new(file)?;
        let plan = validate_eaglepack_archive(&mut archive)?;
        let staging = self
            .root
            .join("incoming")
            .join(format!("eaglepack-{}", Uuid::new_v4().simple()));
        let images = staging.join("images");
        fs::create_dir_all(&images)?;
        let _cleanup = StagingCleanup::new(staging.clone());

        let mut pack_json = Vec::new();
        {
            let mut entry = archive.by_index(plan.pack_index)?;
            let expected = entry.size();
            entry
                .by_ref()
                .take(EAGLEPACK_MAX_PACK_JSON_BYTES.saturating_add(1))
                .read_to_end(&mut pack_json)?;
            if pack_json.len() as u64 != expected {
                bail!("eaglepack pack.json length did not match its metadata");
            }
        }

        if let Some(control) = &control {
            control.add_total(plan.entries.len());
        }
        for planned in &plan.entries {
            if control
                .as_ref()
                .is_some_and(|control| control.is_cancelled())
            {
                let report = ImportReport {
                    cancelled: true,
                    skipped: 1,
                    skipped_paths: vec![path.to_path_buf()],
                    ..ImportReport::default()
                };
                return Ok(report);
            }
            let mut entry = archive.by_index(planned.index)?;
            let target = images.join(&planned.name);
            if planned.is_directory {
                fs::create_dir_all(&target)?;
                if let Some(control) = &control {
                    control.complete_one();
                }
                continue;
            }
            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent)?;
            }
            let mut output = fs::File::create(&target)?;
            let extraction = extract_bounded_entry(&mut entry, &mut output, planned.size, &|| {
                control
                    .as_ref()
                    .is_some_and(|control| control.is_cancelled())
            });
            let written = match extraction {
                Ok(written) => written,
                Err(_)
                    if control
                        .as_ref()
                        .is_some_and(|control| control.is_cancelled()) =>
                {
                    let report = ImportReport {
                        cancelled: true,
                        skipped: 1,
                        skipped_paths: vec![path.to_path_buf()],
                        ..ImportReport::default()
                    };
                    return Ok(report);
                }
                Err(error) => return Err(error),
            };
            if written != planned.size {
                bail!(
                    "eaglepack entry {} length did not match its metadata",
                    planned.name.display()
                );
            }
            if let Some(control) = &control {
                control.complete_one();
            }
        }

        let pack: Value = serde_json::from_slice(&pack_json)
            .context("eaglepack pack.json contains malformed metadata")?;
        if !pack.is_object() {
            bail!("eaglepack pack.json must contain a JSON object");
        }
        let folder = pack.get("folder").cloned();
        let mut library_metadata = json_object_with_folder(folder);
        if let Some(tag_groups) = pack.get("tagsGroups").cloned() {
            library_metadata["tagsGroups"] = tag_groups;
        }
        if let Some(quick_access) = pack.get("quickAccess").cloned() {
            library_metadata["quickAccess"] = quick_access;
        }
        if let Some(smart_folders) = pack.get("smartFolders").cloned() {
            library_metadata["smartFolders"] = smart_folders;
        }
        if library_metadata
            .get("folders")
            .and_then(Value::as_array)
            .is_some_and(Vec::is_empty)
        {
            if let Some(folders) = pack.get("folders").cloned() {
                library_metadata["folders"] = folders;
            }
        }
        fs::write(
            staging.join("metadata.json"),
            serde_json::to_vec(&library_metadata)?,
        )?;
        let mut report = self.import_eagle_library_with_control(&staging, control)?;
        if report.cancelled {
            report
                .skipped_paths
                .retain(|skipped| !skipped.starts_with(&staging));
            if !report.skipped_paths.iter().any(|skipped| skipped == path) {
                report.skipped_paths.push(path.to_path_buf());
            }
        }
        Ok(report)
    }

    pub fn export_eagle_library(&self, assets: &[Asset], destination: &Path) -> Result<()> {
        self.export_eagle_library_with_control(assets, destination, None)
    }

    pub fn export_eagle_library_with_control(
        &self,
        assets: &[Asset],
        destination: &Path,
        control: Option<Arc<ImportControl>>,
    ) -> Result<()> {
        if destination.exists() {
            bail!("Eagle library export destination already exists");
        }
        let parent = destination
            .parent()
            .ok_or_else(|| anyhow::anyhow!("Eagle library export destination has no parent"))?;
        fs::create_dir_all(parent)?;
        let staging_directory = parent.join(format!(
            ".aerie-library-export-incomplete-{}",
            Uuid::new_v4().simple()
        ));
        let mut cleanup = BackupStagingCleanup::new(staging_directory.clone());
        let publish_target = destination.to_path_buf();
        let destination = staging_directory.as_path();
        let is_cancelled = || {
            control
                .as_ref()
                .is_some_and(|control| control.is_cancelled())
        };
        if is_cancelled() {
            bail!("export cancelled");
        }
        fs::create_dir_all(destination.join("images"))?;
        let temporary_pack = destination.join(format!(
            ".aerie-export-{}.eaglepack",
            Uuid::new_v4().simple()
        ));
        self.export_eaglepack_inner(assets, &temporary_pack, control.clone(), None, false)?;
        let result = (|| -> Result<()> {
            let file = fs::File::open(&temporary_pack)?;
            let mut archive = zip::ZipArchive::new(file)?;
            let mut pack_json = None;
            for index in 0..archive.len() {
                if is_cancelled() {
                    bail!("export cancelled");
                }
                let mut entry = archive.by_index(index)?;
                let Some(name) = entry.enclosed_name().map(|path| path.to_path_buf()) else {
                    continue;
                };
                if name == Path::new("pack.json") {
                    let mut bytes = Vec::new();
                    copy_stream_with_cancellation(&mut entry, &mut bytes, &is_cancelled, &|_| {})?;
                    pack_json = Some(bytes);
                    continue;
                }
                let first = name
                    .components()
                    .next()
                    .and_then(|component| component.as_os_str().to_str())
                    .unwrap_or_default()
                    .to_string();
                if !first.ends_with(".info") || entry.is_dir() {
                    continue;
                }
                let target = destination.join("images").join(&name);
                if let Some(parent) = target.parent() {
                    fs::create_dir_all(parent)?;
                }
                let mut output = fs::File::create(target)?;
                copy_stream_with_cancellation(&mut entry, &mut output, &is_cancelled, &|_| {})?;
                output.sync_data()?;
            }
            let pack: Value = serde_json::from_slice(
                &pack_json.ok_or_else(|| anyhow::anyhow!("temporary eaglepack is invalid"))?,
            )?;
            let mut library_metadata = json_object_with_folder(pack.get("folder").cloned());
            if let Some(folders) = pack.get("folders").cloned() {
                library_metadata["folders"] = folders;
            }
            if let Some(tag_groups) = pack.get("tagsGroups").cloned() {
                library_metadata["tagsGroups"] = tag_groups;
            }
            if let Some(quick_access) = pack.get("quickAccess").cloned() {
                library_metadata["quickAccess"] = quick_access;
            }
            if let Some(smart_folders) = pack.get("smartFolders").cloned() {
                library_metadata["smartFolders"] = smart_folders;
            }
            fs::write(
                destination.join("metadata.json"),
                serde_json::to_vec_pretty(&library_metadata)?,
            )?;
            let tags = self.tag_entries().unwrap_or_default();
            fs::write(
                destination.join("tags.json"),
                serde_json::to_vec_pretty(&json!({
                    "historyTags": tags.iter().map(|entry| entry.name.clone()).collect::<Vec<_>>(),
                    "starredTags": tags.iter().filter(|entry| entry.starred).map(|entry| entry.name.clone()).collect::<Vec<_>>(),
                }))?,
            )?;
            if is_cancelled() {
                bail!("export cancelled");
            }
            Ok(())
        })();
        let _ = fs::remove_file(&temporary_pack);
        result?;
        if is_cancelled() {
            bail!("export cancelled");
        }
        rename_directory_no_overwrite(&staging_directory, &publish_target)?;
        cleanup.commit();
        Ok(())
    }

    pub fn export_bundle_jobs_with_control(
        &self,
        jobs: &[BundleExportJob],
        control: Option<Arc<ImportControl>>,
    ) -> BundleExportReport {
        self.export_bundle_jobs_with_control_and_write_progress(jobs, control, None)
    }

    fn export_bundle_jobs_with_control_and_write_progress(
        &self,
        jobs: &[BundleExportJob],
        control: Option<Arc<ImportControl>>,
        write_progress: Option<&dyn Fn(u64)>,
    ) -> BundleExportReport {
        if let Some(control) = control.as_ref() {
            control.add_total(jobs.len());
        }
        let mut report = BundleExportReport::default();
        for (index, job) in jobs.iter().enumerate() {
            let is_cancelled = || {
                control
                    .as_ref()
                    .is_some_and(|control| control.is_cancelled())
            };
            if is_cancelled() {
                report.cancelled = true;
                report.remaining_indices.extend(index..jobs.len());
                break;
            }
            let result = match &job.kind {
                BundleExportJobKind::OriginalFile { source, target } => {
                    copy_file_no_overwrite_with_cancellation_and_progress(
                        source,
                        target,
                        &is_cancelled,
                        write_progress,
                    )
                }
                BundleExportJobKind::MetadataCsv { assets, target } => {
                    write_file_no_overwrite(asset_metadata_csv(assets).as_bytes(), target)
                }
                BundleExportJobKind::Eaglepack { assets, target } => {
                    self.export_eaglepack_inner(assets, target, control.clone(), None, false)
                }
                BundleExportJobKind::EagleLibrary { assets, target } => {
                    self.export_eagle_library_with_control(assets, target, control.clone())
                }
            };
            match result {
                Ok(()) => {
                    report.exported += 1;
                    if let Some(control) = control.as_ref() {
                        control.complete_one();
                    }
                }
                Err(error) if is_cancelled() => {
                    let _ = error;
                    report.cancelled = true;
                    report.remaining_indices.extend(index..jobs.len());
                    break;
                }
                Err(error) => {
                    report.failed += 1;
                    report.failed_indices.push(index);
                    report.errors.push(format!("{}: {error:#}", job.label));
                    if let Some(control) = control.as_ref() {
                        control.complete_one();
                    }
                }
            }
        }
        report
    }

    pub fn export_eaglepack(&self, assets: &[Asset], destination: &Path) -> Result<()> {
        self.export_eaglepack_with_control(assets, destination, None)
    }

    pub fn export_eaglepack_with_control(
        &self,
        assets: &[Asset],
        destination: &Path,
        control: Option<Arc<ImportControl>>,
    ) -> Result<()> {
        self.export_eaglepack_with_control_and_write_progress(assets, destination, control, None)
    }

    fn export_eaglepack_with_control_and_write_progress(
        &self,
        assets: &[Asset],
        destination: &Path,
        control: Option<Arc<ImportControl>>,
        write_progress: Option<&dyn Fn(u64)>,
    ) -> Result<()> {
        self.export_eaglepack_inner(assets, destination, control, write_progress, true)
    }

    fn export_eaglepack_inner(
        &self,
        assets: &[Asset],
        destination: &Path,
        control: Option<Arc<ImportControl>>,
        write_progress: Option<&dyn Fn(u64)>,
        count_progress: bool,
    ) -> Result<()> {
        if destination.exists() {
            bail!("eaglepack destination already exists");
        }
        let parent = destination
            .parent()
            .ok_or_else(|| anyhow::anyhow!("eaglepack destination has no parent"))?;
        fs::create_dir_all(parent)?;
        let total_bytes = assets
            .iter()
            .map(|asset| {
                let original = fs::metadata(&asset.managed_path)
                    .map(|metadata| metadata.len())
                    .unwrap_or(0);
                let thumbnail = asset
                    .thumbnail_path
                    .as_ref()
                    .and_then(|path| fs::metadata(path).ok())
                    .map(|metadata| metadata.len())
                    .unwrap_or(0);
                original.saturating_add(thumbnail)
            })
            .fold(0_u64, u64::saturating_add);
        ensure_copy_disk_budget(parent, total_bytes.saturating_add(1024 * 1024))?;
        if control
            .as_ref()
            .is_some_and(|control| control.is_cancelled())
        {
            bail!("export cancelled");
        }
        if count_progress && let Some(control) = control.as_ref() {
            control.add_total(assets.len());
        }
        let temporary = parent.join(format!(
            ".aerie-writing-{}-{}.eaglepack",
            std::process::id(),
            Uuid::new_v4().simple()
        ));
        let mut cleanup = TemporaryFileCleanup::new(temporary.clone());
        let output = fs::File::create(&temporary)?;
        let mut zip = zip::ZipWriter::new(output);
        let options = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Stored);
        let bytes_written = |copied: u64| {
            if let Some(progress) = write_progress {
                progress(copied);
            }
        };
        let entries = self.folder_entries().unwrap_or_default();
        let mut folder_ids = std::collections::HashMap::<String, String>::new();
        for asset in assets {
            for folder in &asset.folders {
                let parts = folder.split('/').collect::<Vec<_>>();
                for index in 1..=parts.len() {
                    let path = parts[..index].join("/");
                    folder_ids.entry(path.clone()).or_insert_with(|| {
                        entries
                            .iter()
                            .find(|entry| entry.name == path)
                            .map(|entry| entry.id.clone())
                            .unwrap_or_else(|| stable_catalog_id("folder", &path))
                    });
                }
            }
        }
        let mut images = Vec::new();
        for asset in assets {
            if control
                .as_ref()
                .is_some_and(|control| control.is_cancelled())
            {
                bail!("export cancelled");
            }
            let mut metadata = self.source_metadata(&asset.id).unwrap_or_default();
            metadata.insert("id".into(), Value::from(asset.id.clone()));
            metadata.insert(
                "name".into(),
                Value::from(
                    asset
                        .name
                        .strip_suffix(&format!(".{}", asset.extension))
                        .unwrap_or(&asset.name),
                ),
            );
            metadata.insert("ext".into(), Value::from(asset.extension.clone()));
            metadata.insert("tags".into(), serde_json::to_value(&asset.tags)?);
            metadata.insert(
                "folders".into(),
                serde_json::to_value(
                    asset
                        .folders
                        .iter()
                        .filter_map(|folder| folder_ids.get(folder).cloned())
                        .collect::<Vec<_>>(),
                )?,
            );
            metadata.insert("url".into(), Value::from(asset.url.clone()));
            if let Some(attribution) = &asset.attribution {
                metadata.insert("attribution".into(), Value::from(attribution.clone()));
            }
            if let Some(license) = &asset.license {
                metadata.insert("license".into(), Value::from(license.clone()));
            }
            metadata.insert("annotation".into(), Value::from(asset.notes.clone()));
            metadata.insert("star".into(), Value::from(asset.rating));
            metadata.insert("isDeleted".into(), Value::from(asset.trashed));
            metadata.insert(
                "modificationTime".into(),
                Value::from(
                    asset
                        .modified_at
                        .unwrap_or(asset.imported_at)
                        .timestamp_millis(),
                ),
            );
            if !asset.order.is_empty() {
                metadata.insert("order".into(), serde_json::to_value(&asset.order)?);
            }
            if !asset.pinned.is_empty() {
                metadata.insert("pinned".into(), serde_json::to_value(&asset.pinned)?);
            }
            if let Some(duration) = asset.duration_seconds {
                metadata.insert("duration".into(), Value::from(duration));
            }
            if !asset.palette.is_empty() {
                metadata.insert(
                    "palettes".into(),
                    serde_json::to_value(
                        asset
                            .palette
                            .iter()
                            .enumerate()
                            .filter_map(|(index, color)| {
                                let hex = color.trim().strip_prefix('#').unwrap_or(color.trim());
                                let bytes = hex.as_bytes();
                                if bytes.len() != 6
                                    || !bytes[..6].iter().all(u8::is_ascii_hexdigit)
                                {
                                    return None;
                                }
                                let channel = |offset: usize| {
                                    let text =
                                        std::str::from_utf8(&bytes[offset..offset + 2]).ok()?;
                                    u8::from_str_radix(text, 16).ok()
                                };
                                let red = channel(0)?;
                                let green = channel(2)?;
                                let blue = channel(4)?;
                                Some(json!({
                                    "color": [red, green, blue],
                                    "ratio": asset.palette_ratios.get(index).copied().unwrap_or(0.0),
                                }))
                            })
                            .collect::<Vec<_>>(),
                    )?,
                );
            }
            if let Some(bpm) = asset.bpm {
                metadata.insert("bpm".into(), Value::from(bpm));
            }
            if asset.camera.is_some() || asset.iso.is_some() {
                let mut raw = metadata
                    .remove("rawMetas")
                    .and_then(|value| value.as_object().cloned())
                    .unwrap_or_default();
                let generated = json!({
                    "camera": asset.camera,
                    "isoSpeed": asset.iso,
                    "aperture": asset.aperture.map(|value| format!("f/{value:.1}")),
                    "focalLength": asset.focal_length.map(|value| format!("{value:.1} mm")),
                    "shutter": asset.shutter_speed.map(|value| format!("1/{value:.0}")),
                    "timestamp": asset.captured_at.map(|value| value.timestamp_millis()),
                });
                if let Some(generated) = generated.as_object() {
                    for (key, value) in generated {
                        raw.insert(key.clone(), value.clone());
                    }
                }
                metadata.insert("rawMetas".into(), Value::Object(raw));
            }
            let comments = self
                .comments(&asset.id)?
                .into_iter()
                .map(|comment| {
                    json!({
                        "id": comment.id,
                        "annotation": comment.text,
                        "x": comment.x,
                        "y": comment.y,
                        "width": comment.width,
                        "height": comment.height,
                        "duration": comment.duration,
                        "lastModified": comment.updated_at.or(Some(comment.created_at)).map(|date| date.timestamp_millis()),
                    })
                })
                .collect::<Vec<_>>();
            if !comments.is_empty() {
                metadata.insert("comments".into(), Value::Array(comments));
            }
            let metadata = Value::Object(metadata);
            images.push(metadata.clone());
            let prefix = format!("{}.info", asset.id);
            zip.start_file(format!("{prefix}/metadata.json"), options)?;
            zip.write_all(serde_json::to_string_pretty(&metadata)?.as_bytes())?;
            let archive_name = safe_archive_file_name(asset);
            zip.start_file(format!("{prefix}/{archive_name}"), options)?;
            let mut original = fs::File::open(&asset.managed_path)?;
            copy_stream_with_cancellation(
                &mut original,
                &mut zip,
                &|| {
                    control
                        .as_ref()
                        .is_some_and(|control| control.is_cancelled())
                },
                &bytes_written,
            )?;
            if let Some(objects_directory) = asset.managed_path.parent()
                && let Some(subtitle_path) =
                    crate::subtitles::subtitle_sidecar_path(objects_directory, &asset.id)
                && let Some(extension) = subtitle_path.extension().and_then(|value| value.to_str())
            {
                let stem = asset
                    .name
                    .strip_suffix(&format!(".{}", asset.extension))
                    .unwrap_or(&asset.name);
                let stem = sanitize_portable_file_name(stem, "asset");
                zip.start_file(format!("{prefix}/{stem}.{extension}"), options)?;
                let mut subtitle = fs::File::open(&subtitle_path)?;
                copy_stream_with_cancellation(
                    &mut subtitle,
                    &mut zip,
                    &|| {
                        control
                            .as_ref()
                            .is_some_and(|control| control.is_cancelled())
                    },
                    &bytes_written,
                )?;
            }
            if let Some(thumbnail) = &asset.thumbnail_path {
                if thumbnail.is_file() {
                    let thumbnail_bytes = encode_png_thumbnail_bytes(thumbnail)?;
                    zip.start_file(format!("{prefix}/_thumbnail.png"), options)?;
                    zip.write_all(&thumbnail_bytes)?;
                    bytes_written(thumbnail_bytes.len() as u64);
                }
            }
            if count_progress && let Some(control) = control.as_ref() {
                control.complete_one();
            }
        }
        let folders = eagle_folder_tree(&folder_ids, &entries);
        let tag_groups = self
            .tag_groups()
            .unwrap_or_default()
            .into_iter()
            .map(|group| {
                json!({
                    "id": group.id,
                    "name": group.name,
                    "tags": group.tags,
                    "color": group.color,
                })
            })
            .collect::<Vec<_>>();
        let quick_access = self
            .quick_access()
            .unwrap_or_default()
            .into_iter()
            .map(|item| json!({ "type": item.kind, "id": item.id }))
            .collect::<Vec<_>>();
        let smart_folders = eagle_smart_folder_tree(&self.smart_folders().unwrap_or_default());
        let pack = json!({
            "images": images,
            "folders": folders,
            "smartFolders": smart_folders,
            "tagsGroups": tag_groups,
            "quickAccess": quick_access,
        });
        zip.start_file("pack.json", options)?;
        zip.write_all(serde_json::to_string_pretty(&pack)?.as_bytes())?;
        drop(zip.finish()?);
        if control
            .as_ref()
            .is_some_and(|control| control.is_cancelled())
        {
            bail!("export cancelled");
        }
        publish_temporary_file_no_overwrite(&temporary, destination)?;
        cleanup.commit();
        Ok(())
    }

    pub fn import_eagle_library(&mut self, root: &Path) -> Result<ImportReport> {
        self.import_eagle_library_with_control(root, None)
    }

    fn import_eagle_library_with_control(
        &mut self,
        root: &Path,
        control: Option<Arc<ImportControl>>,
    ) -> Result<ImportReport> {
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
            collect_eagle_folder_names(folders, &mut folder_names, "");
            for entry in collect_eagle_folder_entries(folders, "") {
                let _ = self.save_folder_entry(&entry);
            }
        }
        if let Some(smart_folders) = library_metadata
            .get("smartFolders")
            .and_then(Value::as_array)
        {
            for folder in eagle_smart_folders(smart_folders) {
                let _ = self.save_smart_folder(&folder);
            }
        }
        if let Some(tag_groups) = library_metadata.get("tagsGroups").and_then(Value::as_array) {
            for group in tag_groups.iter().filter_map(parse_eagle_tag_group) {
                let _ = self.save_tag_group(&group);
            }
        }
        if let Some(quick_access) = library_metadata
            .get("quickAccess")
            .and_then(Value::as_array)
        {
            let items = quick_access
                .iter()
                .filter_map(|item| {
                    Some(QuickAccessItem {
                        kind: item.get("type").and_then(Value::as_str)?.to_string(),
                        id: item.get("id").and_then(Value::as_str)?.to_string(),
                    })
                })
                .collect::<Vec<_>>();
            let _ = self.save_quick_access(&items);
        }
        let tags_json_path = root.join("tags.json");
        if tags_json_path.is_file() {
            if let Ok(tags_json) = serde_json::from_slice::<Value>(&fs::read(&tags_json_path)?) {
                if let Some(history) = tags_json.get("historyTags").and_then(Value::as_array) {
                    for tag in history.iter().filter_map(Value::as_str) {
                        let _ = self.upsert_tag(tag, false);
                    }
                }
                if let Some(starred) = tags_json.get("starredTags").and_then(Value::as_array) {
                    for tag in starred.iter().filter_map(Value::as_str) {
                        let _ = self.upsert_tag(tag, true);
                    }
                }
            }
        }
        let images = root.join("images");
        let mut report = ImportReport::default();
        if !images.is_dir() {
            bail!(
                "Eagle images directory does not exist: {}",
                images.display()
            );
        }
        let info_entries = fs::read_dir(&images)?
            .filter_map(Result::ok)
            .map(|entry| entry.path())
            .filter(|info_dir| {
                info_dir.is_dir()
                    && info_dir.extension().is_some_and(|ext| ext == "info")
                    && info_dir.join("metadata.json").is_file()
            })
            .collect::<Vec<_>>();
        if let Some(control) = &control {
            control.add_total(info_entries.len());
        }
        let info_count = info_entries.len();
        for (info_index, info_dir) in info_entries.into_iter().enumerate() {
            if control
                .as_ref()
                .is_some_and(|control| control.is_cancelled())
            {
                report.cancelled = true;
                report.skipped += info_count.saturating_sub(info_index);
                if !report.skipped_paths.iter().any(|path| path == root) {
                    report.skipped_paths.push(root.to_path_buf());
                }
                break;
            }
            let metadata_path = info_dir.join("metadata.json");
            if let Some(control) = &control {
                control.begin_file(&metadata_path);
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
            if let Some(control) = &control {
                control.finish_file(&metadata_path);
                control.complete_one();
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
        validate_portable_file_name(&original_name)?;
        let original = info_dir.join(&original_name);
        let original_metadata = fs::symlink_metadata(&original)
            .with_context(|| format!("original file missing: {}", original.display()))?;
        if original_metadata.file_type().is_symlink() {
            bail!(
                "original file must not be a symlink: {}",
                original.display()
            );
        }
        if !original_metadata.file_type().is_file() {
            bail!("original file missing: {}", original.display());
        }
        let requested_id = metadata.get("id").and_then(Value::as_str);
        let existing = match requested_id.map(str::trim).filter(|id| !id.is_empty()) {
            Some(id) => self.existing_asset(id)?,
            None => None,
        };
        let mut asset = match existing {
            Some(asset) => asset,
            None => self.import_file_with_id(&original, requested_id)?,
        };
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
        asset.attribution = ["attribution", "author", "creator", "copyright"]
            .iter()
            .find_map(|key| metadata.get(key).and_then(Value::as_str))
            .map(str::to_string);
        asset.license = ["license", "licence", "copyrightLicense"]
            .iter()
            .find_map(|key| metadata.get(key).and_then(Value::as_str))
            .map(str::to_string);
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
        if let Some(order) = metadata.get("order").and_then(Value::as_object) {
            asset.order = order
                .iter()
                .filter_map(|(folder_id, value)| {
                    value
                        .as_f64()
                        .or_else(|| value.as_str().and_then(|text| text.parse::<f64>().ok()))
                        .map(|order| (folder_id.clone(), order))
                })
                .collect();
        }
        if let Some(pinned) = metadata.get("pinned").and_then(Value::as_object) {
            asset.pinned = pinned
                .iter()
                .filter_map(|(folder_id, value)| {
                    value
                        .as_i64()
                        .or_else(|| value.as_str().and_then(|text| text.parse::<i64>().ok()))
                        .map(|pinned| (folder_id.clone(), pinned))
                })
                .collect();
        }
        if let Some(duration) = metadata.get("duration").and_then(Value::as_f64) {
            asset.duration_seconds = Some(duration);
        }
        asset.bpm = metadata.get("bpm").and_then(Value::as_f64).or(asset.bpm);
        if let Some(raw) = metadata.get("rawMetas") {
            asset.camera = raw
                .get("camera")
                .and_then(Value::as_str)
                .map(|value| normalize_camera_value(value))
                .or(asset.camera);
            asset.iso = raw
                .get("isoSpeed")
                .and_then(Value::as_f64)
                .or_else(|| numeric_text(raw.get("isoSpeed")))
                .or(asset.iso);
            asset.aperture = numeric_text(raw.get("aperture")).or(asset.aperture);
            asset.focal_length = numeric_text(raw.get("focalLength")).or(asset.focal_length);
            asset.shutter_speed = shutter_text(raw.get("shutter")).or(asset.shutter_speed);
            asset.captured_at = raw
                .get("timestamp")
                .and_then(Value::as_i64)
                .and_then(DateTime::from_timestamp_millis)
                .or(asset.captured_at);
        }
        if let Some(modification_time) = metadata.get("modificationTime").and_then(Value::as_i64) {
            asset.modified_at = DateTime::from_timestamp_millis(modification_time);
        }
        if let Some(palettes) = metadata.get("palettes").and_then(Value::as_array) {
            let imported = palettes
                .iter()
                .filter_map(|entry| {
                    let color = entry.get("color")?.as_array()?;
                    let rgb = color
                        .iter()
                        .take(3)
                        .filter_map(Value::as_u64)
                        .map(|value| value.min(255) as u8)
                        .collect::<Vec<_>>();
                    if rgb.len() != 3 {
                        return None;
                    }
                    Some((
                        format!("#{:02x}{:02x}{:02x}", rgb[0], rgb[1], rgb[2]),
                        entry.get("ratio").and_then(Value::as_f64).unwrap_or(0.0),
                    ))
                })
                .collect::<Vec<_>>();
            if !imported.is_empty() {
                asset.palette = imported.iter().map(|(color, _)| color.clone()).collect();
                asset.palette_ratios = imported.iter().map(|(_, ratio)| *ratio).collect();
            }
        }
        let eagle_thumbnail = [
            "_thumbnail.png",
            "_thumbnail.jpg",
            "_thumbnail.jpeg",
            "_thumbnail.webp",
        ]
        .into_iter()
        .map(|name| info_dir.join(name))
        .find(|path| path.is_file());
        if let Some(eagle_thumbnail) = eagle_thumbnail {
            if let Ok(bytes) = fs::read(&eagle_thumbnail)
                && let Ok(png_bytes) = normalize_imported_thumbnail_png(&bytes)
            {
                let thumbnail_path = self
                    .root
                    .join("thumbnails")
                    .join(format!("{}.png", asset.id));
                fs::write(&thumbnail_path, png_bytes)?;
                if asset.palette.is_empty() {
                    if let Ok(image) = image::open(&thumbnail_path) {
                        let details = palette_details_from_image(&image);
                        asset.palette = details.0;
                        asset.palette_ratios = details.1;
                    }
                }
                asset.thumbnail_path = Some(thumbnail_path);
            }
        }
        self.update_asset(&asset)?;
        if let Some(objects_directory) = asset.managed_path.parent() {
            let incoming = ["srt", "vtt"].into_iter().find_map(|extension| {
                let source_name = format!("{name}.{extension}");
                if validate_portable_file_name(&source_name).is_err() {
                    return None;
                }
                let source = info_dir.join(source_name);
                (source.is_file()
                    && crate::subtitles::read_subtitle_file(&source)
                        .map(|cues| !cues.is_empty())
                        .unwrap_or(false))
                .then_some((source, extension))
            });
            if let Some((source, extension)) = incoming {
                let temporary = objects_directory.join(format!(
                    ".{}.subtitles-importing-{}",
                    asset.id,
                    Uuid::new_v4().simple()
                ));
                fs::copy(&source, &temporary)?;
                let rollback_id = Uuid::new_v4().simple().to_string();
                let mut rollback_paths = Vec::new();
                for old_extension in ["vtt", "srt"] {
                    let existing =
                        objects_directory.join(format!("{}.subtitles.{old_extension}", asset.id));
                    if existing.is_file() {
                        let rollback = objects_directory.join(format!(
                            ".{}.{rollback_id}.subtitles-rollback.{old_extension}",
                            asset.id
                        ));
                        fs::rename(&existing, &rollback)?;
                        rollback_paths.push((existing, rollback));
                    }
                }
                let target = objects_directory.join(format!("{}.subtitles.{extension}", asset.id));
                if let Err(error) = fs::rename(&temporary, &target) {
                    for (restored, rollback) in rollback_paths.iter().rev() {
                        let _ = fs::rename(rollback, restored);
                    }
                    let _ = fs::remove_file(&temporary);
                    return Err(error.into());
                }
                for (_, rollback) in rollback_paths {
                    let _ = fs::remove_file(rollback);
                }
            }
        }
        self.save_source_metadata(&asset.id, &metadata);
        if let Some(comments) = metadata.get("comments").and_then(Value::as_array) {
            for item in comments {
                let Some(text) = item.get("annotation").and_then(Value::as_str) else {
                    continue;
                };
                let modified = item
                    .get("lastModified")
                    .and_then(Value::as_i64)
                    .and_then(DateTime::from_timestamp_millis);
                self.save_comment(&Comment {
                    id: item
                        .get("id")
                        .and_then(Value::as_str)
                        .filter(|id| !id.is_empty())
                        .map(str::to_string)
                        .unwrap_or_else(|| Uuid::new_v4().simple().to_string()),
                    asset_id: asset.id.clone(),
                    text: text.to_string(),
                    x: item.get("x").and_then(Value::as_f64),
                    y: item.get("y").and_then(Value::as_f64),
                    width: item.get("width").and_then(Value::as_f64),
                    height: item.get("height").and_then(Value::as_f64),
                    duration: item.get("duration").and_then(Value::as_f64),
                    created_at: modified.unwrap_or_else(Utc::now),
                    updated_at: modified,
                })?;
            }
        }
        for folder in asset.folders.clone() {
            self.apply_folder_auto_tags(&folder)?;
        }
        let asset = self.existing_asset(&asset.id)?.unwrap_or(asset);
        Ok(asset)
    }

    pub fn assets(&self) -> Result<Vec<Asset>> {
        let mut stmt = self
            .conn
            .prepare(&format!("{ASSET_SELECT} ORDER BY imported_at DESC"))?;
        let rows = stmt.query_map([], AssetRow::from_row)?;
        rows.collect::<std::result::Result<Vec<_>, _>>()?
            .into_iter()
            .map(|row| row.into_asset(&self.root))
            .collect()
    }

    pub fn assets_are_similar(&self, left: &Asset, right: &Asset) -> bool {
        if left.id == right.id {
            return false;
        }
        if let (Some(left_embedding), Some(right_embedding)) = (
            self.visual_embedding_for_asset(left),
            self.visual_embedding_for_asset(right),
        ) {
            let magnitude_left = left_embedding
                .iter()
                .map(|value| value * value)
                .sum::<f32>()
                .sqrt();
            let magnitude_right = right_embedding
                .iter()
                .map(|value| value * value)
                .sum::<f32>()
                .sqrt();
            if magnitude_left > 0.0
                && magnitude_right > 0.0
                && left_embedding
                    .iter()
                    .zip(right_embedding.iter())
                    .map(|(left, right)| left * right)
                    .sum::<f32>()
                    / (magnitude_left * magnitude_right)
                    >= 0.72
            {
                return true;
            }
        }
        match (
            self.perceptual_hash_for_asset(left),
            self.perceptual_hash_for_asset(right),
        ) {
            (Some(left_hash), Some(right_hash)) => {
                perceptual_hamming_distance(&left_hash, &right_hash)
                    .is_some_and(|distance| 1.0 - distance as f64 / left_hash.len() as f64 >= 0.68)
            }
            _ => false,
        }
    }

    pub fn search_candidates(
        &self,
        expr: &crate::search_query::SearchExpr,
    ) -> Result<Option<std::collections::HashSet<String>>> {
        if !crate::search_query::requires_content_candidates(expr) {
            return Ok(None);
        }
        let mut terms = Vec::new();
        crate::search_query::collect_positive_content_terms(expr, &mut terms);
        if terms.is_empty() {
            return Ok(None);
        }
        let mut ids = std::collections::HashSet::new();
        for term in terms {
            let Some(match_expression) = crate::search_query::fts_match_expression(&term) else {
                // If any positive term cannot be narrowed safely, evaluate over
                // the whole set rather than risk dropping valid matches.
                return Ok(None);
            };
            let mut stmt = self
                .conn
                .prepare("SELECT id FROM asset_search WHERE asset_search MATCH ?1")?;
            let rows = stmt.query_map(params![match_expression], |row| row.get::<_, String>(0))?;
            for row in rows {
                ids.insert(row?);
            }
        }
        Ok(Some(ids))
    }

    pub fn comment_text_map(&self) -> Result<std::collections::HashMap<String, String>> {
        let mut map = std::collections::HashMap::<String, String>::new();
        let mut stmt = self
            .conn
            .prepare("SELECT asset_id,text FROM comments ORDER BY created_at")?;
        let rows = stmt.query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })?;
        for row in rows {
            let (asset_id, text) = row?;
            let entry = map.entry(asset_id).or_default();
            if !entry.is_empty() {
                entry.push(' ');
            }
            entry.push_str(&text);
        }
        Ok(map)
    }

    fn comment_text_for_asset(&self, asset_id: &str) -> Result<String> {
        let mut stmt = self
            .conn
            .prepare("SELECT text FROM comments WHERE asset_id=?1 ORDER BY created_at")?;
        let rows = stmt.query_map(params![asset_id], |row| row.get::<_, String>(0))?;
        let mut texts = Vec::new();
        for row in rows {
            texts.push(row?);
        }
        Ok(texts.join(" "))
    }

    fn refresh_asset_search_entry(&self, asset: &Asset) -> Result<()> {
        let comment_text = self.comment_text_for_asset(&asset.id)?;
        self.conn
            .execute("DELETE FROM asset_search WHERE id=?1", params![asset.id])?;
        self.conn.execute(
            "INSERT INTO asset_search (id,name,notes,tags,folders,extension,url,comments) VALUES (?1,?2,?3,?4,?5,?6,?7,?8)",
            params![
                asset.id,
                asset.name,
                asset.notes,
                asset.tags.join(" "),
                asset.folders.join(" "),
                asset.extension,
                asset.url,
                comment_text,
            ],
        )?;
        Ok(())
    }

    fn refresh_asset_search_by_id(&self, asset_id: &str) -> Result<()> {
        if let Some(asset) = self.existing_asset(asset_id)? {
            self.refresh_asset_search_entry(&asset)?;
        }
        Ok(())
    }

    pub fn snapshot_catalog_table(&self, table: &str) -> Result<CatalogTableSnapshot> {
        validate_catalog_table(table)?;
        let mut stmt = self.conn.prepare(&format!("SELECT * FROM {table}"))?;
        let columns = stmt
            .column_names()
            .into_iter()
            .map(str::to_string)
            .collect::<Vec<_>>();
        let column_count = columns.len();
        let rows = stmt.query_map([], |row| {
            let mut values = Vec::with_capacity(column_count);
            for index in 0..column_count {
                values.push(catalog_value(row.get::<_, rusqlite::types::Value>(index)?));
            }
            Ok(values)
        })?;
        Ok(CatalogTableSnapshot {
            columns,
            rows: rows.collect::<std::result::Result<Vec<_>, _>>()?,
        })
    }

    pub fn restore_catalog_table(
        &mut self,
        table: &str,
        snapshot: &CatalogTableSnapshot,
    ) -> Result<()> {
        validate_catalog_table(table)?;
        self.conn.execute(&format!("DELETE FROM {table}"), [])?;
        if snapshot.rows.is_empty() {
            return Ok(());
        }
        let placeholders = (1..=snapshot.columns.len())
            .map(|index| format!("?{index}"))
            .collect::<Vec<_>>()
            .join(",");
        let sql = format!(
            "INSERT INTO {table} ({}) VALUES ({placeholders})",
            snapshot.columns.join(",")
        );
        for row in &snapshot.rows {
            let values = row.iter().map(sql_catalog_value).collect::<Vec<_>>();
            self.conn.execute(&sql, params_from_iter(values))?;
        }
        Ok(())
    }

    pub fn smart_folders(&self) -> Result<Vec<SmartFolder>> {
        let path = self.root.join("smartfolders.json");
        if !path.exists() {
            return Ok(default_smart_folders());
        }
        Ok(read_json_with_quarantine(&path).unwrap_or_else(default_smart_folders))
    }

    pub fn save_smart_folder(&mut self, folder: &SmartFolder) -> Result<()> {
        let mut folders = self.smart_folders()?;
        if let Some(existing) = folders.iter_mut().find(|existing| existing.id == folder.id) {
            *existing = folder.clone();
        } else {
            folders.push(folder.clone());
        }
        write_json_atomic(&self.root.join("smartfolders.json"), &folders)
    }

    pub fn replace_smart_folders(&mut self, folders: &[SmartFolder]) -> Result<()> {
        write_json_atomic(&self.root.join("smartfolders.json"), &folders)
    }

    pub fn remove_smart_folder(&mut self, id: &str) -> Result<()> {
        let mut folders = self.smart_folders()?;
        folders.retain(|folder| folder.id != id);
        write_json_atomic(&self.root.join("smartfolders.json"), &folders)
    }

    pub fn folder_entries(&self) -> Result<Vec<FolderEntry>> {
        let mut stmt = self
            .conn
            .prepare("SELECT id,name,parent,tags_json,password,password_tips,cover_id,order_by,sort_increase FROM folder_entries ORDER BY position IS NULL, position, name")?;
        let rows = stmt.query_map([], |row| {
            Ok(FolderEntry {
                id: row.get(0)?,
                name: row.get(1)?,
                parent: row.get(2)?,
                tags: serde_json::from_str(&row.get::<_, String>(3)?).unwrap_or_default(),
                password: row.get(4)?,
                password_tips: row.get(5)?,
                cover_id: row.get(6)?,
                order_by: row.get(7)?,
                sort_increase: row.get::<_, Option<i64>>(8)?.map(|value| value != 0),
            })
        })?;
        let mut entries = rows.collect::<std::result::Result<Vec<_>, _>>()?;
        let known: std::collections::HashSet<String> =
            entries.iter().map(|entry| entry.name.clone()).collect();
        let mut derived = self
            .conn
            .prepare(
                "SELECT DISTINCT value FROM assets, json_each(assets.folders_json) \
                 WHERE assets.trashed=0 AND json_valid(assets.folders_json) \
                 AND json_type(assets.folders_json)='array' AND typeof(value)='text' AND value != ''",
            )?
            .query_map([], |row| row.get::<_, String>(0))?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        derived.retain(|name| !known.contains(name));
        derived.sort();
        derived.dedup();
        for name in derived {
            entries.push(FolderEntry {
                id: stable_catalog_id("folder", &name),
                parent: name.rsplit_once('/').map(|(parent, _)| parent.to_string()),
                name,
                tags: Vec::new(),
                password: None,
                password_tips: None,
                cover_id: None,
                order_by: None,
                sort_increase: None,
            });
        }
        Ok(entries)
    }

    pub fn save_folder_entry(&mut self, entry: &FolderEntry) -> Result<()> {
        let position = self
            .conn
            .query_row(
                "SELECT COALESCE(MAX(position)+1,0) FROM folder_entries",
                [],
                |row| row.get::<_, i64>(0),
            )
            .unwrap_or(0);
        let normalized_password = entry
            .password
            .as_deref()
            .filter(|password| !password.is_empty())
            .map(crate::folder_security::normalize_password_field)
            .transpose()?;
        self.conn.execute(
            "INSERT INTO folder_entries (id,name,parent,tags_json,password,password_tips,cover_id,order_by,sort_increase,position) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10)
             ON CONFLICT(name) DO UPDATE SET parent=excluded.parent,tags_json=excluded.tags_json,password=excluded.password,password_tips=excluded.password_tips,cover_id=excluded.cover_id,order_by=excluded.order_by,sort_increase=excluded.sort_increase",
            params![
                entry.id,
                entry.name,
                entry.parent,
                serde_json::to_string(&entry.tags)?,
                normalized_password,
                entry.password_tips,
                entry.cover_id,
                entry.order_by,
                entry.sort_increase.map(|value| value as i64),
                position,
            ],
        )?;
        self.apply_folder_auto_tags(&entry.name)
    }

    pub fn move_folder(&mut self, name: &str, direction: i32) -> Result<()> {
        let mut entries = self.folder_entries()?;
        let Some(index) = entries.iter().position(|entry| entry.name == name) else {
            bail!("folder not found");
        };
        let target = index as i32 + direction;
        if target < 0 || target as usize >= entries.len() {
            return Ok(());
        }
        entries.swap(index, target as usize);
        for (position, entry) in entries.iter().enumerate() {
            self.conn.execute(
                "UPDATE folder_entries SET position=?2 WHERE name=?1",
                params![entry.name, position as i64],
            )?;
        }
        Ok(())
    }

    pub fn apply_folder_auto_tags(&mut self, folder_name: &str) -> Result<()> {
        let entries = self.folder_entries()?;
        let mut inherited_tags = Vec::new();
        for entry in entries.iter().filter(|entry| {
            folder_name == entry.name || folder_name.starts_with(&format!("{}/", entry.name))
        }) {
            inherited_tags.extend(entry.tags.iter().cloned());
        }
        inherited_tags.sort();
        inherited_tags.dedup();
        if inherited_tags.is_empty() {
            return Ok(());
        }
        let mut assets = self.assets()?;
        for asset in assets.iter_mut().filter(|asset| !asset.trashed) {
            let contained = asset.folders.iter().any(|folder| {
                folder == folder_name || folder.starts_with(&format!("{folder_name}/"))
            });
            if !contained {
                continue;
            }
            let original_len = asset.tags.len();
            for tag in &inherited_tags {
                if !asset.tags.iter().any(|existing| existing == tag) {
                    asset.tags.push(tag.clone());
                }
            }
            if asset.tags.len() != original_len {
                self.update_asset(asset)?;
            }
        }
        Ok(())
    }

    pub fn create_folder(&mut self, name: &str, parent: Option<&str>) -> Result<FolderEntry> {
        let clean = name.trim().trim_matches('/');
        if clean.is_empty() {
            bail!("folder name is empty");
        }
        let explicit_parent = parent
            .map(str::trim)
            .filter(|parent| !parent.is_empty())
            .map(|parent| parent.trim_matches('/').to_string());
        let derived_parent = explicit_parent.clone().or_else(|| {
            clean
                .rsplit_once('/')
                .map(|(parent, _)| parent.trim_matches('/').to_string())
                .filter(|parent| !parent.is_empty())
        });
        let full_name = explicit_parent
            .as_ref()
            .map(|parent| format!("{parent}/{clean}"))
            .unwrap_or_else(|| clean.to_string());
        let entry = FolderEntry {
            id: Uuid::new_v4().simple().to_string(),
            name: full_name,
            parent: derived_parent,
            tags: Vec::new(),
            password: None,
            password_tips: None,
            cover_id: None,
            order_by: None,
            sort_increase: None,
        };
        let inserted = self.conn.execute(
            "INSERT OR IGNORE INTO folder_entries (id,name,parent,tags_json) VALUES (?1,?2,?3,?4)",
            params![entry.id, entry.name, entry.parent, "[]"],
        )?;
        if inserted == 0 {
            if let Some(existing) = self
                .folder_entries()?
                .into_iter()
                .find(|existing| existing.name == entry.name)
            {
                return Ok(existing);
            }
        }
        Ok(entry)
    }

    pub fn rename_folder(&mut self, old_name: &str, new_name: &str) -> Result<()> {
        let clean = new_name.trim().trim_matches('/');
        if old_name.is_empty() || clean.is_empty() {
            bail!("missing folder name");
        }
        let replacement = if clean.contains('/') || old_name.rsplit_once('/').is_none() {
            clean.to_string()
        } else {
            let parent = old_name
                .rsplit_once('/')
                .map(|(parent, _)| parent)
                .unwrap_or("");
            if parent.is_empty() {
                clean.to_string()
            } else {
                format!("{parent}/{clean}")
            }
        };
        if replacement == old_name {
            return Ok(());
        }
        let source_prefix = format!("{old_name}/");
        let replacement_prefix = format!("{replacement}/");
        let entries = self.folder_entries()?;
        if entries
            .iter()
            .any(|entry| entry.name == replacement || entry.name.starts_with(&replacement_prefix))
        {
            bail!("destination folder already exists: {replacement}");
        }
        let mut assets = self.assets()?;
        if assets.iter().any(|asset| {
            asset
                .folders
                .iter()
                .any(|folder| folder == &replacement || folder.starts_with(&replacement_prefix))
        }) {
            bail!("destination folder already exists: {replacement}");
        }
        for entry in entries
            .iter()
            .filter(|entry| entry.name == old_name || entry.name.starts_with(&source_prefix))
        {
            let updated_name = if entry.name == old_name {
                replacement.clone()
            } else {
                format!(
                    "{replacement_prefix}{}",
                    entry.name.strip_prefix(&source_prefix).unwrap_or_default()
                )
            };
            let updated_parent = updated_name
                .rsplit_once('/')
                .map(|(parent, _)| parent.to_string());
            self.conn.execute(
                "UPDATE folder_entries SET name=?2,parent=?3 WHERE name=?1",
                params![entry.name, updated_name, updated_parent],
            )?;
        }
        for asset in &mut assets {
            let mut changed = false;
            for folder in &mut asset.folders {
                if folder == old_name {
                    *folder = replacement.clone();
                    changed = true;
                } else if let Some(rest) = folder.strip_prefix(&source_prefix) {
                    *folder = format!("{replacement_prefix}{rest}");
                    changed = true;
                }
            }
            if changed {
                asset.folders.sort();
                asset.folders.dedup();
                self.update_asset(asset)?;
            }
        }
        Ok(())
    }

    pub fn merge_folders(&mut self, source: &str, target: &str) -> Result<()> {
        let source = source.trim().trim_matches('/');
        let target = target.trim().trim_matches('/');
        if source.is_empty() || target.is_empty() {
            bail!("missing folder name");
        }
        if source == target {
            return Ok(());
        }
        if target
            .strip_prefix(source)
            .is_some_and(|rest| rest.starts_with('/'))
        {
            bail!("cannot merge a folder into its own descendant: {source} -> {target}");
        }
        let prefix = format!("{source}/");
        let entries = self.folder_entries()?;
        for entry in entries
            .iter()
            .filter(|entry| entry.name == source || entry.name.starts_with(&prefix))
        {
            self.conn.execute(
                "DELETE FROM folder_entries WHERE name=?1",
                params![entry.name],
            )?;
            self.conn.execute(
                "DELETE FROM quick_access WHERE kind='folder' AND target_id=?1",
                params![entry.id],
            )?;
        }
        let mut assets = self.assets()?;
        for asset in &mut assets {
            let mut changed = false;
            for folder in &mut asset.folders {
                if folder == source {
                    *folder = target.to_string();
                    changed = true;
                } else if let Some(rest) = folder.strip_prefix(&prefix) {
                    *folder = format!("{target}/{rest}");
                    changed = true;
                }
            }
            if changed {
                asset.folders.sort();
                asset.folders.dedup();
                self.update_asset(asset)?;
            }
        }
        Ok(())
    }

    pub fn move_folder_under(&mut self, source: &str, new_parent: &str) -> Result<String> {
        let source = source.trim().trim_matches('/');
        let new_parent = new_parent.trim().trim_matches('/');
        if source.is_empty() {
            bail!("missing folder name");
        }
        if new_parent == source || new_parent.starts_with(&format!("{source}/")) {
            bail!("cannot move a folder into itself");
        }
        let leaf = source.rsplit('/').next().unwrap_or(source);
        let destination = if new_parent.is_empty() {
            leaf.to_string()
        } else {
            format!("{new_parent}/{leaf}")
        };
        if destination == source {
            return Ok(destination);
        }
        let existing = self.folder_entries()?;
        if existing.iter().any(|entry| entry.name == destination)
            || self
                .assets()?
                .iter()
                .any(|asset| asset.folders.iter().any(|folder| folder == &destination))
        {
            bail!("destination folder already exists: {destination}");
        }
        let source_prefix = format!("{source}/");
        let destination_prefix = format!("{destination}/");
        for entry in existing
            .iter()
            .filter(|entry| entry.name == source || entry.name.starts_with(&source_prefix))
        {
            let updated_name = if entry.name == source {
                destination.clone()
            } else {
                format!(
                    "{destination_prefix}{}",
                    entry.name.strip_prefix(&source_prefix).unwrap_or_default()
                )
            };
            let updated_parent = updated_name
                .rsplit_once('/')
                .map(|(parent, _)| parent.to_string());
            self.conn.execute(
                "UPDATE folder_entries SET name=?2,parent=?3 WHERE name=?1",
                params![entry.name, updated_name, updated_parent],
            )?;
        }
        let mut assets = self.assets()?;
        for asset in &mut assets {
            let mut changed = false;
            for folder in &mut asset.folders {
                if folder == source {
                    *folder = destination.clone();
                    changed = true;
                } else if let Some(rest) = folder.strip_prefix(&source_prefix) {
                    *folder = format!("{destination_prefix}{rest}");
                    changed = true;
                }
            }
            if changed {
                asset.folders.sort();
                asset.folders.dedup();
                self.update_asset(asset)?;
            }
        }
        Ok(destination)
    }

    pub fn delete_folder(&mut self, name: &str) -> Result<()> {
        if name.trim().is_empty() {
            bail!("missing folder name");
        }
        let prefix = format!("{name}/");
        let entries = self.folder_entries()?;
        for entry in entries
            .iter()
            .filter(|entry| entry.name == name || entry.name.starts_with(&prefix))
        {
            self.conn.execute(
                "DELETE FROM folder_entries WHERE name=?1",
                params![entry.name],
            )?;
            self.conn.execute(
                "DELETE FROM quick_access WHERE kind='folder' AND target_id=?1",
                params![entry.id],
            )?;
        }
        let mut assets = self.assets()?;
        for asset in &mut assets {
            let before = asset.folders.clone();
            asset
                .folders
                .retain(|folder| folder != name && !folder.starts_with(&prefix));
            if asset.folders != before {
                self.update_asset(asset)?;
            }
        }
        Ok(())
    }

    pub fn quick_access(&self) -> Result<Vec<QuickAccessItem>> {
        let mut stmt = self
            .conn
            .prepare("SELECT kind,target_id FROM quick_access ORDER BY position")?;
        let rows = stmt.query_map([], |row| {
            Ok(QuickAccessItem {
                kind: row.get(0)?,
                id: row.get(1)?,
            })
        })?;
        Ok(rows.collect::<std::result::Result<Vec<_>, _>>()?)
    }

    pub fn save_quick_access(&mut self, items: &[QuickAccessItem]) -> Result<()> {
        self.conn.execute("DELETE FROM quick_access", [])?;
        for (position, item) in items.iter().enumerate() {
            self.conn.execute(
                "INSERT OR REPLACE INTO quick_access (kind,target_id,position) VALUES (?1,?2,?3)",
                params![item.kind, item.id, position as i64],
            )?;
        }
        Ok(())
    }

    pub fn tag_entries(&self) -> Result<Vec<TagEntry>> {
        let mut stmt = self.conn.prepare(
            "SELECT name,starred FROM tag_entries ORDER BY position IS NULL, position, name",
        )?;
        let rows = stmt.query_map([], |row| {
            Ok(TagEntry {
                name: row.get::<_, String>(0)?,
                starred: row.get::<_, i64>(1)? != 0,
            })
        })?;
        let mut entries = rows.collect::<std::result::Result<Vec<_>, _>>()?;
        let known: std::collections::HashSet<String> =
            entries.iter().map(|entry| entry.name.clone()).collect();
        let mut derived = self
            .conn
            .prepare(
                "SELECT DISTINCT value FROM assets, json_each(assets.tags_json) \
                 WHERE assets.trashed=0 AND json_valid(assets.tags_json) \
                 AND json_type(assets.tags_json)='array' AND typeof(value)='text' AND value != ''",
            )?
            .query_map([], |row| row.get::<_, String>(0))?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        derived.retain(|name| !known.contains(name));
        derived.sort();
        derived.dedup();
        for name in derived {
            entries.push(TagEntry {
                name,
                starred: false,
            });
        }
        Ok(entries)
    }

    pub fn upsert_tag(&mut self, name: &str, starred: bool) -> Result<TagEntry> {
        let clean = name.trim();
        if clean.is_empty() {
            bail!("tag name is empty");
        }
        let position = self
            .conn
            .query_row(
                "SELECT COALESCE(MAX(position)+1,0) FROM tag_entries",
                [],
                |row| row.get::<_, i64>(0),
            )
            .unwrap_or(0);
        self.conn.execute(
            "INSERT INTO tag_entries (name,starred,position) VALUES (?1,?2,?3) ON CONFLICT(name) DO UPDATE SET starred=excluded.starred",
            params![clean, if starred { 1 } else { 0 }, position],
        )?;
        Ok(TagEntry {
            name: clean.to_string(),
            starred,
        })
    }

    pub fn rename_tag(&mut self, old_name: &str, new_name: &str) -> Result<()> {
        let clean = new_name.trim();
        if old_name.is_empty() || clean.is_empty() {
            bail!("missing tag name");
        }
        if old_name == clean {
            return Ok(());
        }
        let starred = self
            .conn
            .query_row(
                "SELECT starred FROM tag_entries WHERE name=?1",
                params![old_name],
                |row| row.get::<_, i64>(0),
            )
            .optional()?
            .unwrap_or(0);
        let target_exists = self
            .conn
            .query_row(
                "SELECT starred FROM tag_entries WHERE name=?1",
                params![clean],
                |row| row.get::<_, i64>(0),
            )
            .optional()?
            .is_some();
        if target_exists {
            let target_starred = self
                .conn
                .query_row(
                    "SELECT starred FROM tag_entries WHERE name=?1",
                    params![clean],
                    |row| row.get::<_, i64>(0),
                )
                .optional()?
                .unwrap_or(0);
            self.conn.execute(
                "UPDATE tag_entries SET starred=?2 WHERE name=?1",
                params![clean, i64::from(starred != 0 || target_starred != 0)],
            )?;
            self.conn
                .execute("DELETE FROM tag_entries WHERE name=?1", params![old_name])?;
        } else {
            self.conn.execute(
                "UPDATE tag_entries SET name=?2 WHERE name=?1",
                params![old_name, clean],
            )?;
        }
        for mut group in self.tag_groups()? {
            let before = group.tags.clone();
            group.tags.retain(|tag| tag != old_name);
            if before != group.tags {
                if !group.tags.iter().any(|tag| tag == clean) {
                    group.tags.push(clean.to_string());
                }
                group.tags.sort();
                group.tags.dedup();
                self.save_tag_group(&group)?;
            }
        }
        let mut assets = self.assets()?;
        for asset in &mut assets {
            let mut changed = false;
            for tag in &mut asset.tags {
                if tag == old_name {
                    *tag = clean.to_string();
                    changed = true;
                }
            }
            if changed {
                asset.tags.sort();
                asset.tags.dedup();
                self.update_asset(asset)?;
            }
        }
        Ok(())
    }

    pub fn move_tag(&mut self, name: &str, direction: i32) -> Result<()> {
        let mut entries = self.tag_entries()?;
        let Some(index) = entries.iter().position(|entry| entry.name == name) else {
            bail!("tag not found");
        };
        let target = index as i32 + direction;
        if target < 0 || target as usize >= entries.len() {
            return Ok(());
        }
        entries.swap(index, target as usize);
        for (position, entry) in entries.iter().enumerate() {
            self.conn.execute(
                "INSERT INTO tag_entries (name,starred,position) VALUES (?1,?2,?3) ON CONFLICT(name) DO UPDATE SET position=excluded.position",
                params![entry.name, entry.starred as i64, position as i64],
            )?;
        }
        Ok(())
    }

    pub fn move_tag_group(&mut self, id: &str, direction: i32) -> Result<()> {
        let mut groups = self.tag_groups()?;
        let Some(index) = groups.iter().position(|group| group.id == id) else {
            bail!("tag group not found");
        };
        let target = index as i32 + direction;
        if target < 0 || target as usize >= groups.len() {
            return Ok(());
        }
        groups.swap(index, target as usize);
        for (position, group) in groups.iter().enumerate() {
            self.conn.execute(
                "UPDATE tag_groups SET position=?2 WHERE id=?1",
                params![group.id, position as i64],
            )?;
        }
        Ok(())
    }

    pub fn delete_tag(&mut self, name: &str) -> Result<()> {
        self.conn
            .execute("DELETE FROM tag_entries WHERE name=?1", params![name])?;
        for mut group in self.tag_groups()? {
            let before = group.tags.clone();
            group.tags.retain(|tag| tag != name);
            if group.tags != before {
                self.save_tag_group(&group)?;
            }
        }
        let mut assets = self.assets()?;
        for asset in &mut assets {
            let before = asset.tags.clone();
            asset.tags.retain(|tag| tag != name);
            if asset.tags != before {
                self.update_asset(asset)?;
            }
        }
        Ok(())
    }

    pub fn merge_tags(&mut self, source: &str, target: &str) -> Result<()> {
        self.rename_tag(source, target)
    }

    pub fn tag_groups(&self) -> Result<Vec<TagGroup>> {
        let mut stmt = self
            .conn
            .prepare("SELECT id,name,tags_json,color FROM tag_groups ORDER BY position IS NULL, position, name")?;
        let rows = stmt.query_map([], |row| {
            Ok(TagGroup {
                id: row.get(0)?,
                name: row.get(1)?,
                tags: serde_json::from_str(&row.get::<_, String>(2)?).unwrap_or_default(),
                color: row.get(3)?,
            })
        })?;
        Ok(rows.collect::<std::result::Result<Vec<_>, _>>()?)
    }

    pub fn save_tag_group(&mut self, group: &TagGroup) -> Result<()> {
        let position = self
            .conn
            .query_row(
                "SELECT COALESCE(MAX(position)+1,0) FROM tag_groups",
                [],
                |row| row.get::<_, i64>(0),
            )
            .unwrap_or(0);
        self.conn.execute(
            "INSERT INTO tag_groups (id,name,tags_json,color,position) VALUES (?1,?2,?3,?4,?5) ON CONFLICT(id) DO UPDATE SET name=excluded.name,tags_json=excluded.tags_json,color=excluded.color",
            params![
                group.id,
                group.name,
                serde_json::to_string(&group.tags)?,
                group.color,
                position
            ],
        )?;
        Ok(())
    }

    pub fn remove_tag_group(&mut self, id: &str) -> Result<()> {
        self.conn
            .execute("DELETE FROM tag_groups WHERE id=?1", params![id])?;
        Ok(())
    }

    fn save_source_metadata(&self, asset_id: &str, metadata: &Value) {
        if let Ok(json) = serde_json::to_string(metadata) {
            let _ = self.conn.execute(
                "INSERT OR REPLACE INTO asset_source_metadata (asset_id,metadata_json) VALUES (?1,?2)",
                params![asset_id, json],
            );
        }
    }

    fn source_metadata(&self, asset_id: &str) -> Option<serde_json::Map<String, Value>> {
        self.conn
            .query_row(
                "SELECT metadata_json FROM asset_source_metadata WHERE asset_id=?1",
                params![asset_id],
                |row| row.get::<_, String>(0),
            )
            .optional()
            .ok()
            .flatten()
            .and_then(|json| serde_json::from_str::<Value>(&json).ok())
            .and_then(|value| value.as_object().cloned())
    }

    pub fn duplicate_asset(&mut self, id: &str) -> Result<Asset> {
        let source = self
            .assets()?
            .into_iter()
            .find(|asset| asset.id == id)
            .ok_or_else(|| anyhow::anyhow!("asset not found"))?;
        let new_id = Uuid::new_v4().simple().to_string();
        let managed_path = self
            .root
            .join("objects")
            .join(format!("{new_id}.{}", source.extension));
        fs::copy(&source.managed_path, &managed_path)?;
        let thumbnail_path = source.thumbnail_path.as_ref().and_then(|thumbnail| {
            let extension = thumbnail.extension()?.to_str()?.to_string();
            let target = self
                .root
                .join("thumbnails")
                .join(format!("{new_id}.{extension}"));
            fs::copy(thumbnail, &target).ok().map(|_| target)
        });
        let mut duplicate = source.clone();
        duplicate.id = new_id;
        duplicate.managed_path = managed_path;
        duplicate.thumbnail_path = thumbnail_path;
        duplicate.imported_at = Utc::now();
        duplicate.modified_at = Some(Utc::now());
        self.insert_asset(&duplicate)?;
        self.write_sidecar(&duplicate)?;
        for comment in self.comments(&source.id)? {
            let mut cloned = comment;
            cloned.id = Uuid::new_v4().simple().to_string();
            cloned.asset_id = duplicate.id.clone();
            self.save_comment(&cloned)?;
        }
        if let Some(metadata) = self.source_metadata(&source.id).map(Value::Object) {
            self.save_source_metadata(&duplicate.id, &metadata);
        }
        if let Some(objects_directory) = source.managed_path.parent()
            && let Some(subtitle_path) =
                crate::subtitles::subtitle_sidecar_path(objects_directory, &source.id)
            && let Some(extension) = subtitle_path.extension().and_then(|value| value.to_str())
        {
            let target = self
                .root
                .join("objects")
                .join(format!("{}.subtitles.{extension}", duplicate.id));
            let _ = fs::copy(&subtitle_path, target);
        }
        Ok(duplicate)
    }

    pub fn set_custom_thumbnail(&mut self, id: &str, source: &Path) -> Result<Asset> {
        if id.is_empty() || id.contains('/') || id.contains('\\') || id == "." || id == ".." {
            bail!("invalid asset id for custom thumbnail");
        }
        let image = validated_custom_thumbnail_image(source)?;
        let mut asset = self
            .assets()?
            .into_iter()
            .find(|asset| asset.id == id)
            .ok_or_else(|| anyhow::anyhow!("asset not found"))?;
        // Always store a freshly encoded PNG inside the managed thumbnail
        // store; never copy arbitrary source files/extensions into the library.
        let target = self
            .root
            .join("thumbnails")
            .join(format!("custom-{id}.png"));
        let mut encoded = Vec::new();
        image
            .write_to(
                &mut std::io::Cursor::new(&mut encoded),
                image::ImageFormat::Png,
            )
            .context("could not encode custom thumbnail PNG")?;
        atomic_write_file(&target, &encoded)?;
        let prefix = format!("custom-{id}.");
        if let Ok(entries) = fs::read_dir(self.root.join("thumbnails")) {
            for entry in entries.filter_map(std::result::Result::ok) {
                let path = entry.path();
                let matches = entry.file_name().to_str().is_some_and(|name| {
                    name.starts_with(&prefix) && name != format!("custom-{id}.png")
                });
                if matches && path != target {
                    let _ = fs::remove_file(path);
                }
            }
        }
        let details = palette_details_from_image(&image);
        asset.palette = details.0;
        asset.palette_ratios = details.1;
        asset.thumbnail_path = Some(target);
        self.update_asset(&asset)?;
        Ok(asset)
    }

    /// API-safe custom thumbnail update: the source must be a regular,
    /// non-symlink image file already contained inside the library root.
    pub fn set_custom_thumbnail_inside_library(
        &mut self,
        id: &str,
        source: &Path,
    ) -> Result<Asset> {
        let metadata = fs::symlink_metadata(source).with_context(|| {
            format!("custom thumbnail source unavailable: {}", source.display())
        })?;
        if metadata.file_type().is_symlink() {
            bail!("custom thumbnail source must not be a symlink");
        }
        let canonical_root = fs::canonicalize(&self.root)?;
        let canonical_source = fs::canonicalize(source).with_context(|| {
            format!("custom thumbnail source unavailable: {}", source.display())
        })?;
        if !canonical_source.starts_with(&canonical_root) {
            bail!("custom thumbnail source must be inside the library");
        }
        self.set_custom_thumbnail(id, &canonical_source)
    }

    pub fn reset_thumbnail(&mut self, id: &str) -> Result<Asset> {
        let custom_stem = format!("custom-{id}");
        if let Ok(entries) = fs::read_dir(self.root.join("thumbnails")) {
            for path in entries
                .filter_map(|entry| entry.ok().map(|entry| entry.path()))
                .filter(|path| {
                    path.file_stem()
                        .and_then(|stem| stem.to_str())
                        .is_some_and(|stem| stem == custom_stem)
                })
            {
                let _ = fs::remove_file(path);
            }
        }
        self.refresh_thumbnail(id)
    }

    fn clear_image_snapshots(&mut self, asset_id: &str, direction: &str) -> Result<()> {
        let mut stmt = self.conn.prepare(
            "SELECT backup_path FROM image_edit_history WHERE asset_id=?1 AND direction=?2",
        )?;
        let rows = stmt.query_map(params![asset_id, direction], |row| row.get::<_, String>(0))?;
        for path in rows.collect::<std::result::Result<Vec<_>, _>>()? {
            if let Ok(path) = rebase_library_path(&self.root, &path) {
                let _ = fs::remove_file(path);
            }
        }
        self.conn.execute(
            "DELETE FROM image_edit_history WHERE asset_id=?1 AND direction=?2",
            params![asset_id, direction],
        )?;
        Ok(())
    }

    fn snapshot_image_state(
        &mut self,
        asset: &Asset,
        operation: &str,
        direction: &str,
    ) -> Result<()> {
        let extension = asset
            .managed_path
            .extension()
            .and_then(|extension| extension.to_str())
            .unwrap_or(asset.extension.as_str())
            .to_lowercase();
        let backup_path = self.root.join("history").join(format!(
            "{}-{}.{extension}",
            asset.id,
            Uuid::new_v4().simple()
        ));
        fs::copy(&asset.managed_path, &backup_path).with_context(|| {
            format!(
                "could not back up image before {operation}: {}",
                asset.managed_path.display()
            )
        })?;
        self.conn.execute(
            "INSERT INTO image_edit_history
             (asset_id,direction,operation,asset_json,backup_path,created_at)
             VALUES (?1,?2,?3,?4,?5,?6)",
            params![
                asset.id,
                direction,
                operation,
                serde_json::to_string(&portable_asset(asset, &self.root)?)?,
                library_storage_path(&self.root, &backup_path)?,
                Utc::now().to_rfc3339(),
            ],
        )?;
        Ok(())
    }

    fn peek_image_snapshot(
        &self,
        asset_id: &str,
        direction: &str,
    ) -> Result<Option<ImageEditSnapshot>> {
        let row = self
            .conn
            .query_row(
                "SELECT seq,operation,asset_json,backup_path
                 FROM image_edit_history
                 WHERE asset_id=?1 AND direction=?2
                 ORDER BY seq DESC LIMIT 1",
                params![asset_id, direction],
                |row| {
                    Ok((
                        row.get::<_, i64>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, String>(2)?,
                        row.get::<_, String>(3)?,
                    ))
                },
            )
            .optional()?;
        let Some((seq, operation, asset_json, backup_path)) = row else {
            return Ok(None);
        };
        let mut asset: Asset = serde_json::from_str(&asset_json)
            .context("could not decode image edit history asset metadata")?;
        asset.managed_path =
            rebase_library_path(&self.root, &asset.managed_path.display().to_string())?;
        asset.thumbnail_path = asset
            .thumbnail_path
            .as_ref()
            .map(|path| rebase_library_path(&self.root, &path.display().to_string()))
            .transpose()?;
        Ok(Some(ImageEditSnapshot {
            seq,
            operation,
            asset,
            backup_path: rebase_library_path(&self.root, &backup_path)?,
        }))
    }

    fn remove_image_snapshot(&mut self, seq: i64) -> Result<()> {
        if let Some(path) = self
            .conn
            .query_row(
                "SELECT backup_path FROM image_edit_history WHERE seq=?1",
                params![seq],
                |row| row.get::<_, String>(0),
            )
            .optional()?
            && let Ok(path) = rebase_library_path(&self.root, &path)
        {
            let _ = fs::remove_file(path);
        }
        self.conn
            .execute("DELETE FROM image_edit_history WHERE seq=?1", params![seq])?;
        Ok(())
    }

    fn restore_image_snapshot(&mut self, snapshot: &ImageEditSnapshot) -> Result<Asset> {
        let current = self
            .assets()?
            .into_iter()
            .find(|asset| asset.id == snapshot.asset.id);
        let mut restored = snapshot.asset.clone();
        if let Some(parent) = restored.managed_path.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::copy(&snapshot.backup_path, &restored.managed_path).with_context(|| {
            format!(
                "could not restore image backup {}",
                snapshot.backup_path.display()
            )
        })?;
        if let Some(current) = current {
            if current.managed_path != restored.managed_path {
                let _ = fs::remove_file(current.managed_path);
            }
        }
        if is_raster_extension(&restored.extension) {
            if let Ok(image) = open_image_guessed(&restored.managed_path) {
                let thumbnail_path = raster_thumbnail_path(&self.root, &restored.id, &image);
                if let Ok((colors, ratios)) = write_thumbnail_and_palette(&image, &thumbnail_path) {
                    restored.palette = colors;
                    restored.palette_ratios = ratios;
                    restored.thumbnail_path = Some(thumbnail_path);
                }
            }
        }
        restored.modified_at = Some(Utc::now());
        self.update_asset(&restored)?;
        Ok(restored)
    }

    pub fn undo_image_edit(&mut self, id: &str) -> Result<Asset> {
        let Some(snapshot) = self.peek_image_snapshot(id, "undo")? else {
            bail!("no image edit to undo");
        };
        let current = self
            .assets()?
            .into_iter()
            .find(|asset| asset.id == id)
            .ok_or_else(|| anyhow::anyhow!("asset not found"))?;
        self.snapshot_image_state(&current, &snapshot.operation, "redo")?;
        let restored = self.restore_image_snapshot(&snapshot)?;
        self.remove_image_snapshot(snapshot.seq)?;
        Ok(restored)
    }

    pub fn redo_image_edit(&mut self, id: &str) -> Result<Asset> {
        let Some(snapshot) = self.peek_image_snapshot(id, "redo")? else {
            bail!("no image edit to redo");
        };
        let current = self
            .assets()?
            .into_iter()
            .find(|asset| asset.id == id)
            .ok_or_else(|| anyhow::anyhow!("asset not found"))?;
        self.snapshot_image_state(&current, &snapshot.operation, "undo")?;
        let restored = self.restore_image_snapshot(&snapshot)?;
        self.remove_image_snapshot(snapshot.seq)?;
        Ok(restored)
    }

    pub fn image_edit_history_state(&self, id: &str) -> Result<(bool, bool)> {
        Ok((
            self.peek_image_snapshot(id, "undo")?.is_some(),
            self.peek_image_snapshot(id, "redo")?.is_some(),
        ))
    }

    pub fn convert_image(&mut self, id: &str, target_extension: &str) -> Result<Asset> {
        let target_extension = target_extension.trim_start_matches('.').to_lowercase();
        if !matches!(target_extension.as_str(), "webp" | "png" | "jpg" | "jpeg") {
            bail!("supported conversion targets: webp, png, jpg");
        }
        let target_extension = if target_extension == "jpeg" {
            "jpg".to_string()
        } else {
            target_extension
        };
        let mut asset = self
            .assets()?
            .into_iter()
            .find(|asset| asset.id == id)
            .ok_or_else(|| anyhow::anyhow!("asset not found"))?;
        if !is_raster_extension(&asset.extension) {
            bail!("only raster images can be converted");
        }
        if asset.extension == target_extension {
            return Ok(asset);
        }
        let image = open_image_guessed(&asset.managed_path)?;
        self.clear_image_snapshots(&asset.id, "redo")?;
        self.snapshot_image_state(&asset, &format!("convert to {target_extension}"), "undo")?;
        let old_path = asset.managed_path.clone();
        let converted_path = self
            .root
            .join("objects")
            .join(format!("{}.{target_extension}", asset.id));
        image.save(&converted_path)?;
        let bytes = fs::read(&converted_path)?;
        asset.sha256 = hex::encode(Sha256::digest(&bytes));
        asset.size_bytes = bytes.len() as u64;
        asset.width = Some(image.width());
        asset.height = Some(image.height());
        asset.managed_path = converted_path;
        asset.extension = target_extension.clone();
        asset.mime = mime_guess::from_ext(&target_extension)
            .first_or_octet_stream()
            .to_string();
        if let Some(stem) = Path::new(&asset.name)
            .file_stem()
            .and_then(|stem| stem.to_str())
        {
            asset.name = format!("{stem}.{target_extension}");
        }
        asset.modified_at = Some(Utc::now());
        if old_path != asset.managed_path {
            let _ = fs::remove_file(old_path);
        }
        let thumbnail_path = raster_thumbnail_path(&self.root, &asset.id, &image);
        if let Ok((colors, ratios)) = write_thumbnail_and_palette(&image, &thumbnail_path) {
            asset.palette = colors;
            asset.palette_ratios = ratios;
            asset.thumbnail_path = Some(thumbnail_path);
        }
        self.update_asset(&asset)?;
        Ok(asset)
    }

    pub fn transform_image(&mut self, id: &str, operation: &str) -> Result<Asset> {
        let mut asset = self
            .assets()?
            .into_iter()
            .find(|asset| asset.id == id)
            .ok_or_else(|| anyhow::anyhow!("asset not found"))?;
        if !is_raster_extension(&asset.extension) {
            bail!("only raster images can be transformed");
        }
        let source = open_image_guessed(&asset.managed_path)?;
        let transformed = match operation {
            "rotate90" => image::DynamicImage::ImageRgba8(image::imageops::rotate90(&source)),
            "rotate180" => image::DynamicImage::ImageRgba8(image::imageops::rotate180(&source)),
            "rotate270" => image::DynamicImage::ImageRgba8(image::imageops::rotate270(&source)),
            "flip-horizontal" => source.fliph(),
            "flip-vertical" => source.flipv(),
            _ => bail!("unknown image transform: {operation}"),
        };
        self.clear_image_snapshots(&asset.id, "redo")?;
        self.snapshot_image_state(&asset, operation, "undo")?;
        self.replace_image_contents(&mut asset, &transformed)
    }

    pub fn crop_image(
        &mut self,
        id: &str,
        x: u32,
        y: u32,
        width: u32,
        height: u32,
    ) -> Result<Asset> {
        let mut asset = self
            .assets()?
            .into_iter()
            .find(|asset| asset.id == id)
            .ok_or_else(|| anyhow::anyhow!("asset not found"))?;
        if !is_raster_extension(&asset.extension) {
            bail!("only raster images can be cropped");
        }
        let mut source = open_image_guessed(&asset.managed_path)?;
        if width == 0 || height == 0 || x + width > source.width() || y + height > source.height() {
            bail!("crop rectangle is outside the image");
        }
        let cropped = source.crop(x, y, width, height);
        self.clear_image_snapshots(&asset.id, "redo")?;
        self.snapshot_image_state(&asset, "crop", "undo")?;
        self.replace_image_contents(&mut asset, &cropped)
    }

    pub fn crop_image_center(
        &mut self,
        id: &str,
        aspect_width: u32,
        aspect_height: u32,
    ) -> Result<Asset> {
        let asset = self
            .assets()?
            .into_iter()
            .find(|asset| asset.id == id)
            .ok_or_else(|| anyhow::anyhow!("asset not found"))?;
        let (Some(width), Some(height)) = (asset.width, asset.height) else {
            bail!("image dimensions are unknown");
        };
        if aspect_width == 0 || aspect_height == 0 {
            bail!("invalid crop aspect ratio");
        }
        let source_ratio = width as f64 / height as f64;
        let target_ratio = aspect_width as f64 / aspect_height as f64;
        let (crop_width, crop_height) = if source_ratio > target_ratio {
            let crop_height = height;
            let crop_width = ((height as f64) * target_ratio).round() as u32;
            (crop_width.max(1), crop_height)
        } else {
            let crop_width = width;
            let crop_height = ((width as f64) / target_ratio).round() as u32;
            (crop_width, crop_height.max(1))
        };
        let x = width.saturating_sub(crop_width) / 2;
        let y = height.saturating_sub(crop_height) / 2;
        self.crop_image(id, x, y, crop_width, crop_height)
    }

    fn replace_image_contents(
        &mut self,
        asset: &mut Asset,
        transformed: &image::DynamicImage,
    ) -> Result<Asset> {
        if matches!(asset.extension.as_str(), "jpg" | "jpeg" | "bmp") {
            image::DynamicImage::ImageRgb8(transformed.to_rgb8()).save(&asset.managed_path)?;
        } else {
            transformed.save(&asset.managed_path)?;
        }
        let bytes = fs::read(&asset.managed_path)?;
        asset.sha256 = hex::encode(Sha256::digest(&bytes));
        asset.size_bytes = bytes.len() as u64;
        asset.width = Some(transformed.width());
        asset.height = Some(transformed.height());
        asset.modified_at = Some(Utc::now());
        let thumb_path = raster_thumbnail_path(&self.root, &asset.id, transformed);
        if let Ok((colors, ratios)) = write_thumbnail_and_palette(transformed, &thumb_path) {
            asset.palette = colors;
            asset.palette_ratios = ratios;
            asset.thumbnail_path = Some(thumb_path);
        }
        self.update_asset(asset)?;
        Ok(asset.clone())
    }

    pub fn replace_file(&mut self, id: &str, replacement: &Path) -> Result<Asset> {
        if !replacement.is_file() {
            bail!("replacement file does not exist: {}", replacement.display());
        }
        if fs::metadata(replacement)?.len() == 0 {
            bail!("replacement file is empty");
        }
        let mut asset = self
            .assets()?
            .into_iter()
            .find(|asset| asset.id == id)
            .ok_or_else(|| anyhow::anyhow!("asset not found"))?;
        let replacement_canonical = replacement
            .canonicalize()
            .unwrap_or_else(|_| replacement.to_path_buf());
        let managed_canonical = asset
            .managed_path
            .canonicalize()
            .unwrap_or_else(|_| asset.managed_path.clone());
        if replacement_canonical == managed_canonical {
            bail!("replacement file must be different from the current managed file");
        }
        let file_name = asset
            .managed_path
            .file_name()
            .and_then(|name| name.to_str())
            .ok_or_else(|| anyhow::anyhow!("managed asset path has no valid file name"))?;
        let staged = asset
            .managed_path
            .with_file_name(format!(".{file_name}.aerie-replacing"));
        let backup = asset
            .managed_path
            .with_file_name(format!(".{file_name}.aerie-replace-backup"));
        let _ = fs::remove_file(&staged);
        if backup.exists() {
            bail!("a previous file replacement backup still exists");
        }
        let (size_bytes, sha256) =
            match atomic_copy_file_with_sha256(replacement, &staged, &|| false) {
                Ok(result) => result,
                Err(error) => {
                    let _ = fs::remove_file(&staged);
                    return Err(error).context("could not stage replacement file");
                }
            };
        fs::rename(&asset.managed_path, &backup).with_context(|| {
            format!(
                "could not move current file aside before replacement {}",
                asset.managed_path.display()
            )
        })?;
        if let Err(error) = fs::rename(&staged, &asset.managed_path) {
            let rollback = fs::rename(&backup, &asset.managed_path);
            if let Err(rollback_error) = rollback {
                return Err(error).context(format!(
                    "replacement failed and rollback also failed: {rollback_error:#}"
                ));
            }
            return Err(error).context("could not install staged replacement file");
        }
        let _ = fs::remove_file(&backup);
        let replacement_extension = replacement
            .extension()
            .and_then(|extension| extension.to_str())
            .map(|extension| extension.trim_start_matches('.').to_lowercase())
            .filter(|extension| !extension.is_empty())
            .unwrap_or_else(|| asset.extension.clone());
        asset.extension = replacement_extension.clone();
        asset.mime = mime_guess::from_ext(&replacement_extension)
            .first_or_octet_stream()
            .to_string();
        asset.size_bytes = size_bytes;
        asset.sha256 = sha256;
        asset.modified_at = Some(Utc::now());
        asset.original_path = Some(replacement.display().to_string());
        asset.width = None;
        asset.height = None;
        asset.duration_seconds = None;
        asset.camera = None;
        asset.iso = None;
        asset.aperture = None;
        asset.focal_length = None;
        asset.shutter_speed = None;
        asset.captured_at = None;
        asset.bpm = None;
        if is_video_extension(&asset.extension) || is_audio_extension(&asset.extension) {
            asset.duration_seconds = duration_from_ffprobe(&asset.managed_path);
        }
        if is_audio_extension(&asset.extension) {
            asset.bpm = audio_bpm_from_ffprobe(&asset.managed_path);
        }
        if is_raster_extension(&asset.extension) || is_raw_extension(&asset.extension) {
            let exif = exif_metadata(&asset.managed_path);
            asset.camera = exif.camera;
            asset.iso = exif.iso;
            asset.aperture = exif.aperture;
            asset.focal_length = exif.focal_length;
            asset.shutter_speed = exif.shutter_speed;
            asset.captured_at = exif.captured_at;
        }
        if is_raster_extension(&asset.extension)
            && let Ok(image) = open_image_guessed(&asset.managed_path)
        {
            let orientation = exif_orientation(&asset.managed_path);
            if (5..=8).contains(&orientation) {
                asset.width = Some(image.height());
                asset.height = Some(image.width());
            } else {
                asset.width = Some(image.width());
                asset.height = Some(image.height());
            }
        }
        self.update_asset(&asset)?;
        if let Ok(refreshed) = self.refresh_thumbnail(&asset.id) {
            asset = refreshed;
        }
        Ok(asset)
    }

    pub fn refresh_thumbnail(&mut self, id: &str) -> Result<Asset> {
        let mut asset = self
            .assets()?
            .into_iter()
            .find(|asset| asset.id == id)
            .ok_or_else(|| anyhow::anyhow!("asset not found"))?;
        let mut thumb_path = self.root.join("thumbnails").join(format!("{id}.jpg"));
        let generated = if crate::plugins::thumbnail_hook_for_extension(&asset.extension).is_some()
        {
            match crate::plugins::plugin_preview_thumbnail(
                &asset.managed_path,
                &thumb_path,
                &asset.extension,
                &asset.name,
            ) {
                Ok(result) => {
                    if let Some(width) = result.width.filter(|width| *width > 0) {
                        asset.width = Some(width);
                    }
                    if let Some(height) = result.height.filter(|height| *height > 0) {
                        asset.height = Some(height);
                    }
                    true
                }
                Err(_) => false,
            }
        } else if is_raster_extension(&asset.extension) {
            open_image_guessed(&asset.managed_path)
                .ok()
                .and_then(|image| {
                    thumb_path = raster_thumbnail_path(&self.root, &asset.id, &image);
                    write_thumbnail_and_palette(&image, &thumb_path).ok()
                })
                .map(|(colors, ratios)| {
                    asset.palette = colors;
                    asset.palette_ratios = ratios;
                })
                .is_some()
        } else if is_video_extension(&asset.extension) {
            video_thumbnail(&asset.managed_path, &thumb_path).is_ok()
        } else if is_audio_extension(&asset.extension) {
            audio_waveform_thumbnail(&asset.managed_path, &thumb_path).is_ok()
        } else if is_font_extension(&asset.extension) {
            font_preview_thumbnail(&asset.managed_path, &thumb_path).is_ok()
        } else if asset.extension == "pdf" {
            pdf_preview_thumbnail(&asset.managed_path, &thumb_path).is_ok()
        } else if asset.extension == "epub" {
            epub_preview_thumbnail(&asset.managed_path, &thumb_path).is_ok()
        } else if matches!(asset.extension.as_str(), "sketch" | "xd") {
            design_archive_preview_thumbnail(&asset.managed_path, &thumb_path).is_ok()
        } else if is_model_extension(&asset.extension) {
            if asset.extension == "obj" {
                if let Some(original_path) = &asset.original_path {
                    let original = Path::new(original_path);
                    if original.is_file() {
                        let _ = manage_obj_sidecars(original, &asset.managed_path, &asset.id);
                    }
                }
            }
            model_preview_thumbnail(&asset.managed_path, &thumb_path).is_ok()
        } else if matches!(asset.extension.as_str(), "docx" | "xlsx" | "pptx" | "potx") {
            office_layout_preview_thumbnail(&asset.managed_path, &thumb_path)
                .or_else(|_| office_preview_thumbnail(&asset.managed_path, &thumb_path))
                .is_ok()
        } else if matches!(asset.extension.as_str(), "doc" | "xls" | "ppt") {
            office_layout_preview_thumbnail(&asset.managed_path, &thumb_path)
                .or_else(|_| legacy_office_preview_thumbnail(&asset.managed_path, &thumb_path))
                .is_ok()
        } else if matches!(
            asset.extension.as_str(),
            "txt" | "md" | "csv" | "url" | "html" | "mhtml"
        ) {
            text_preview_thumbnail(&asset.managed_path, &thumb_path).is_ok()
        } else {
            imagemagick_thumbnail(&asset.managed_path, &thumb_path).is_ok()
        };
        if !generated {
            bail!("could not regenerate thumbnail for this format");
        }
        if let Ok(image) = open_image_guessed(&thumb_path) {
            let details = palette_details_from_image(&image);
            asset.palette = details.0;
            asset.palette_ratios = details.1;
            asset.thumbnail_path = Some(thumb_path);
        }
        self.update_asset(&asset)?;
        Ok(asset)
    }

    pub fn annotation_asset_ids(
        &self,
    ) -> Result<std::collections::HashMap<String, (usize, usize)>> {
        let mut stmt = self.conn.prepare(
            "SELECT asset_id,COUNT(*),SUM(CASE WHEN width IS NOT NULL AND height IS NOT NULL THEN 1 ELSE 0 END) FROM comments GROUP BY asset_id",
        )?;
        let rows = stmt.query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                (
                    row.get::<_, i64>(1)? as usize,
                    row.get::<_, i64>(2).unwrap_or(0) as usize,
                ),
            ))
        })?;
        Ok(rows.collect::<std::result::Result<std::collections::HashMap<_, _>, _>>()?)
    }

    pub fn comments(&self, asset_id: &str) -> Result<Vec<Comment>> {
        let mut stmt = self.conn.prepare(
            "SELECT id,asset_id,text,created_at,updated_at,x,y,width,height,duration FROM comments WHERE asset_id=?1 ORDER BY created_at",
        )?;
        let rows = stmt.query_map(params![asset_id], |row| {
            Ok(Comment {
                id: row.get(0)?,
                asset_id: row.get(1)?,
                text: row.get(2)?,
                created_at: DateTime::parse_from_rfc3339(&row.get::<_, String>(3)?)
                    .map(|date| date.with_timezone(&Utc))
                    .unwrap_or_else(|_| Utc::now()),
                updated_at: row.get::<_, Option<String>>(4)?.and_then(|date| {
                    DateTime::parse_from_rfc3339(&date)
                        .ok()
                        .map(|date| date.with_timezone(&Utc))
                }),
                x: row.get(5)?,
                y: row.get(6)?,
                width: row.get(7)?,
                height: row.get(8)?,
                duration: row.get(9)?,
            })
        })?;
        Ok(rows.collect::<std::result::Result<Vec<_>, _>>()?)
    }

    pub fn comment_asset_id(&self, id: &str) -> Result<Option<String>> {
        self.conn
            .query_row(
                "SELECT asset_id FROM comments WHERE id=?1",
                params![id],
                |row| row.get::<_, String>(0),
            )
            .optional()
            .map_err(Into::into)
    }

    pub fn add_comment(&mut self, asset_id: &str, text: &str) -> Result<Comment> {
        let comment = Comment {
            id: Uuid::new_v4().simple().to_string(),
            asset_id: asset_id.to_string(),
            text: text.to_string(),
            x: None,
            y: None,
            width: None,
            height: None,
            duration: None,
            created_at: Utc::now(),
            updated_at: None,
        };
        self.save_comment(&comment)?;
        Ok(comment)
    }

    pub fn save_comment(&mut self, comment: &Comment) -> Result<()> {
        self.conn.execute(
            "INSERT OR REPLACE INTO comments (id,asset_id,text,created_at,updated_at,x,y,width,height,duration) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10)",
            params![
                comment.id,
                comment.asset_id,
                comment.text,
                comment.created_at.to_rfc3339(),
                comment.updated_at.map(|date| date.to_rfc3339()),
                comment.x,
                comment.y,
                comment.width,
                comment.height,
                comment.duration,
            ],
        )?;
        self.refresh_asset_search_by_id(&comment.asset_id)?;
        Ok(())
    }

    pub fn update_comment(&mut self, id: &str, text: &str) -> Result<()> {
        let asset_id = self
            .conn
            .query_row(
                "SELECT asset_id FROM comments WHERE id=?1",
                params![id],
                |row| row.get::<_, String>(0),
            )
            .optional()?;
        self.conn.execute(
            "UPDATE comments SET text=?2,updated_at=?3 WHERE id=?1",
            params![id, text, Utc::now().to_rfc3339()],
        )?;
        if let Some(asset_id) = asset_id {
            self.refresh_asset_search_by_id(&asset_id)?;
        }
        Ok(())
    }

    pub fn remove_comment(&mut self, id: &str) -> Result<()> {
        let asset_id = self
            .conn
            .query_row(
                "SELECT asset_id FROM comments WHERE id=?1",
                params![id],
                |row| row.get::<_, String>(0),
            )
            .optional()?;
        self.conn
            .execute("DELETE FROM comments WHERE id=?1", params![id])?;
        if let Some(asset_id) = asset_id {
            self.refresh_asset_search_by_id(&asset_id)?;
        }
        Ok(())
    }

    pub fn import_single_file(&mut self, source: &Path) -> Result<Asset> {
        self.import_file(source)
    }

    pub fn import_paths(&mut self, paths: &[PathBuf]) -> Result<ImportReport> {
        self.import_paths_with_control(paths, None)
    }

    pub fn import_paths_with_control(
        &mut self,
        paths: &[PathBuf],
        control: Option<Arc<ImportControl>>,
    ) -> Result<ImportReport> {
        self.import_paths_with_options(paths, control, ImportOptions::default())
    }

    pub fn find_import_duplicates(
        &self,
        paths: &[PathBuf],
    ) -> Result<Vec<DuplicateImportCandidate>> {
        let specs = collect_regular_import_specs(paths);
        let mut duplicates = Vec::new();
        for spec in specs {
            let Ok((_size, sha256)) = sha256_file(&spec.path) else {
                continue;
            };
            if let Some(existing) = self.existing_asset_by_sha256(&sha256)? {
                duplicates.push(DuplicateImportCandidate {
                    path: spec.path,
                    existing_id: existing.id,
                    existing_name: existing.name,
                });
            }
        }
        Ok(duplicates)
    }

    pub fn import_paths_with_options(
        &mut self,
        paths: &[PathBuf],
        control: Option<Arc<ImportControl>>,
        options: ImportOptions,
    ) -> Result<ImportReport> {
        fn merge_report(target: &mut ImportReport, source: ImportReport) {
            target.imported += source.imported;
            target.reused += source.reused;
            target.failed += source.failed;
            target.skipped += source.skipped;
            target.cancelled |= source.cancelled;
            target.skipped_paths.extend(source.skipped_paths);
            target.errors.extend(source.errors);
            target.assets.extend(source.assets);
        }

        let mut report = ImportReport::default();
        let mut regular_paths = Vec::new();
        for path in paths {
            if control
                .as_ref()
                .is_some_and(|control| control.is_cancelled())
            {
                report.cancelled = true;
                report.skipped += 1;
                report.skipped_paths.push(path.clone());
                continue;
            }
            if path.is_file()
                && path
                    .extension()
                    .is_some_and(|extension| extension == "eaglepack")
            {
                match self.import_eaglepack_with_control(path, control.clone()) {
                    Ok(source_report) => merge_report(&mut report, source_report),
                    Err(error) => {
                        report.failed += 1;
                        report.errors.push(format!("{}: {error:#}", path.display()));
                    }
                }
                continue;
            }
            if path.is_dir()
                && path
                    .extension()
                    .is_some_and(|extension| extension == "library")
            {
                match self.import_eagle_library_with_control(path, control.clone()) {
                    Ok(source_report) => merge_report(&mut report, source_report),
                    Err(error) => {
                        report.failed += 1;
                        report.errors.push(format!("{}: {error:#}", path.display()));
                    }
                }
                continue;
            }
            if path.is_dir()
                && path
                    .extension()
                    .is_some_and(|extension| extension == "aerielib")
            {
                match self.import_aerie_library_with_control(path, control.clone()) {
                    Ok(source_report) => merge_report(&mut report, source_report),
                    Err(error) => {
                        report.failed += 1;
                        report.errors.push(format!("{}: {error:#}", path.display()));
                    }
                }
                continue;
            }
            regular_paths.push(path.clone());
        }
        let mut specs = collect_regular_import_specs(&regular_paths);
        specs.sort_by(|left, right| left.path.cmp(&right.path));
        specs.dedup_by(|left, right| left.path == right.path);
        if let Some(control) = &control {
            control.add_total(specs.len());
        }
        if options.preserve_folders {
            let folders = specs
                .iter()
                .filter_map(|spec| spec.folder.clone())
                .filter(|folder| !folder.is_empty())
                .collect::<std::collections::BTreeSet<_>>();
            for folder in folders {
                if let Err(error) = self.ensure_folder_path(&folder) {
                    report.errors.push(format!(
                        "could not create imported folder {folder}: {error:#}"
                    ));
                }
            }
        }

        let worker_count = if options.duplicate_policy == DuplicateImportPolicy::ReuseExisting
            || specs.len() < 8
        {
            1
        } else {
            std::thread::available_parallelism()
                .map(|count| count.get())
                .unwrap_or(4)
                .min(6)
                .min(specs.len())
        };
        if worker_count <= 1 {
            for spec in specs {
                if control
                    .as_ref()
                    .is_some_and(|control| control.is_cancelled())
                {
                    report.cancelled = true;
                    report.skipped += 1;
                    report.skipped_paths.push(spec.path);
                    continue;
                }
                if let Some(control) = &control {
                    control.begin_file(&spec.path);
                }
                match self.import_spec_with_options(&spec, &options, control.clone()) {
                    Ok((asset, reused)) => {
                        if reused {
                            report.reused += 1;
                        } else {
                            report.imported += 1;
                        }
                        report.assets.push(asset);
                    }
                    Err(_)
                        if control
                            .as_ref()
                            .is_some_and(|control| control.is_cancelled()) =>
                    {
                        report.cancelled = true;
                        report.skipped += 1;
                        report.skipped_paths.push(spec.path.clone());
                    }
                    Err(error) => {
                        report.failed += 1;
                        report
                            .errors
                            .push(format!("{}: {error:#}", spec.path.display()));
                    }
                }
                if let Some(control) = &control {
                    control.finish_file(&spec.path);
                    control.complete_one();
                }
            }
            return Ok(report);
        }

        let mut chunks = vec![Vec::new(); worker_count];
        for (index, spec) in specs.into_iter().enumerate() {
            chunks[index % worker_count].push(spec);
        }
        let root = self.root.clone();
        let worker_reports = std::thread::scope(|scope| {
            let handles = chunks
                .iter()
                .filter(|chunk| !chunk.is_empty())
                .map(|chunk| {
                    let root = root.clone();
                    let control = control.clone();
                    let options = options.clone();
                    scope.spawn(move || -> Result<ImportReport> {
                        let mut worker_library = Library::open(root)?;
                        let mut report = ImportReport::default();
                        for spec in chunk {
                            if control
                                .as_ref()
                                .is_some_and(|control| control.is_cancelled())
                            {
                                report.cancelled = true;
                                report.skipped += 1;
                                report.skipped_paths.push(spec.path.clone());
                                continue;
                            }
                            if let Some(control) = &control {
                                control.begin_file(&spec.path);
                            }
                            match worker_library.import_spec_with_options(
                                spec,
                                &options,
                                control.clone(),
                            ) {
                                Ok((asset, reused)) => {
                                    if reused {
                                        report.reused += 1;
                                    } else {
                                        report.imported += 1;
                                    }
                                    report.assets.push(asset);
                                }
                                Err(_)
                                    if control
                                        .as_ref()
                                        .is_some_and(|control| control.is_cancelled()) =>
                                {
                                    report.cancelled = true;
                                    report.skipped += 1;
                                    report.skipped_paths.push(spec.path.clone());
                                }
                                Err(error) => {
                                    report.failed += 1;
                                    report
                                        .errors
                                        .push(format!("{}: {error:#}", spec.path.display()));
                                }
                            }
                            if let Some(control) = &control {
                                control.finish_file(&spec.path);
                                control.complete_one();
                            }
                        }
                        Ok(report)
                    })
                })
                .collect::<Vec<_>>();
            let mut reports = Vec::new();
            for handle in handles {
                match handle.join() {
                    Ok(report) => reports.push(report),
                    Err(_) => reports.push(Err(anyhow::anyhow!("import worker panicked"))),
                }
            }
            reports
        });
        for worker_report in worker_reports {
            match worker_report {
                Ok(source_report) => merge_report(&mut report, source_report),
                Err(error) => {
                    report.failed += 1;
                    report
                        .errors
                        .push(format!("parallel import worker: {error:#}"));
                }
            }
        }
        Ok(report)
    }

    fn existing_asset_by_sha256(&self, sha256: &str) -> Result<Option<Asset>> {
        let id = self
            .conn
            .query_row(
                "SELECT id FROM assets WHERE sha256=?1 AND trashed=0 ORDER BY imported_at DESC LIMIT 1",
                params![sha256],
                |row| row.get::<_, String>(0),
            )
            .optional()?;
        match id {
            Some(id) => self.existing_asset(&id),
            None => Ok(None),
        }
    }

    fn apply_import_folder(
        &mut self,
        asset: &mut Asset,
        folder: Option<&str>,
        preserve_folders: bool,
    ) -> Result<()> {
        if !preserve_folders {
            return Ok(());
        }
        let Some(folder) = folder.map(str::trim).filter(|folder| !folder.is_empty()) else {
            return Ok(());
        };
        if !asset.folders.iter().any(|existing| existing == folder) {
            asset.folders.push(folder.to_string());
            asset.folders.sort();
            asset.folders.dedup();
            self.update_asset(asset)?;
        }
        let _ = self.apply_folder_auto_tags(folder);
        Ok(())
    }

    fn import_spec_with_options(
        &mut self,
        spec: &ImportFileSpec,
        options: &ImportOptions,
        control: Option<Arc<ImportControl>>,
    ) -> Result<(Asset, bool)> {
        if options.duplicate_policy == DuplicateImportPolicy::ReuseExisting {
            let (_size, sha256) = sha256_file(&spec.path)?;
            if let Some(mut existing) = self.existing_asset_by_sha256(&sha256)? {
                self.apply_import_folder(
                    &mut existing,
                    spec.folder.as_deref(),
                    options.preserve_folders,
                )?;
                return Ok((existing, true));
            }
        }
        let mut asset = self.import_file_with_control(&spec.path, control)?;
        self.apply_import_folder(&mut asset, spec.folder.as_deref(), options.preserve_folders)?;
        Ok((asset, false))
    }

    pub fn ensure_folder_path(&mut self, folder: &str) -> Result<()> {
        let clean = folder.trim().trim_matches('/');
        if clean.is_empty() {
            return Ok(());
        }
        let parts = clean.split('/').collect::<Vec<_>>();
        let mut parent: Option<String> = None;
        for depth in 1..=parts.len() {
            let name = parts[..depth].join("/");
            let entry_id = stable_catalog_id("folder", &name);
            self.conn.execute(
                "INSERT OR IGNORE INTO folder_entries (id,name,parent,tags_json) VALUES (?1,?2,?3,?4)",
                params![entry_id, name, parent, "[]"],
            )?;
            parent = Some(parts[..depth].join("/"));
        }
        Ok(())
    }

    pub fn import_url(&mut self, url: &str) -> Result<ImportReport> {
        let allow_loopback_fixture = local_url_import_fixture_enabled();
        self.import_url_with_fixture(url, allow_loopback_fixture)
    }

    fn import_url_with_fixture(
        &mut self,
        url: &str,
        allow_loopback_fixture: bool,
    ) -> Result<ImportReport> {
        const MAX_HTML_BYTES: u64 = 8 * 1024 * 1024;
        let mut current = resolve_import_url_with(url, allow_loopback_fixture)?;
        let config = ureq::Agent::config_builder()
            .proxy(None)
            .max_redirects(0)
            .timeout_global(Some(std::time::Duration::from_secs(20)))
            .timeout_recv_body(Some(std::time::Duration::from_secs(15)))
            .build();
        let mut response = None;
        for redirect_index in 0..=3 {
            let resolver = PinnedImportResolver {
                host: current.host.clone(),
                port: current.port,
                addresses: current.addresses.clone(),
            };
            let agent = ureq::Agent::with_parts(
                config.clone(),
                ureq::unversioned::transport::DefaultConnector::default(),
                resolver,
            );
            let candidate = agent.get(current.url.as_str()).call()?;
            let status = candidate.status().as_u16();
            if (300..400).contains(&status) {
                if redirect_index == 3 {
                    bail!("import URL exceeded the redirect limit");
                }
                let location = candidate
                    .headers()
                    .get("location")
                    .and_then(|value| value.to_str().ok())
                    .ok_or_else(|| anyhow::anyhow!("redirect did not include a location"))?;
                current = resolve_import_redirect_with(&current, location, allow_loopback_fixture)?;
                continue;
            }
            response = Some((candidate, current));
            break;
        }
        let (mut response, current) =
            response.ok_or_else(|| anyhow::anyhow!("import URL did not produce a response"))?;
        const MAX_URL_BYTES: u64 = 128 * 1024 * 1024;
        if response
            .headers()
            .get("content-length")
            .and_then(|value| value.to_str().ok())
            .and_then(|value| value.parse::<u64>().ok())
            .is_some_and(|length| length > MAX_URL_BYTES)
        {
            bail!("URL download is larger than 128 MiB");
        }
        let content_type = response
            .headers()
            .get("content-type")
            .and_then(|value| value.to_str().ok())
            .unwrap_or("application/octet-stream")
            .split(';')
            .next()
            .unwrap_or("application/octet-stream")
            .trim()
            .to_string();
        if content_type.starts_with("text/html") {
            let mut html_bytes = Vec::new();
            response
                .body_mut()
                .with_config()
                .limit(MAX_HTML_BYTES + 1)
                .reader()
                .read_to_end(&mut html_bytes)?;
            if html_bytes.len() as u64 > MAX_HTML_BYTES {
                bail!("webpage HTML is larger than 8 MiB");
            }
            drop(response);
            let html = String::from_utf8_lossy(&html_bytes);
            return self
                .import_webpage_capture(&current.url, &html)
                .with_context(|| format!("capture webpage {}", current.url));
        }
        let extension = mime_guess::get_mime_extensions_str(&content_type)
            .and_then(|values| values.first().map(|value| value.to_string()))
            .or_else(|| {
                current
                    .url
                    .path()
                    .rsplit('.')
                    .next()
                    .filter(|ext| ext.len() <= 8 && ext.chars().all(|c| c.is_ascii_alphanumeric()))
                    .map(str::to_string)
            })
            .unwrap_or_else(|| "bin".into());
        let temp = std::env::temp_dir().join(format!("aerie-url-{}.{}", Uuid::new_v4(), extension));
        let write_result = (|| -> Result<()> {
            let mut reader = response
                .body_mut()
                .with_config()
                .limit(MAX_URL_BYTES + 1)
                .reader();
            let mut file = fs::File::create(&temp)?;
            let mut copied = 0u64;
            let mut buffer = [0u8; 64 * 1024];
            loop {
                let read = reader.read(&mut buffer)?;
                if read == 0 {
                    break;
                }
                copied = copied.saturating_add(read as u64);
                if copied > MAX_URL_BYTES {
                    bail!("URL download is larger than 128 MiB");
                }
                file.write_all(&buffer[..read])?;
            }
            file.sync_data()?;
            Ok(())
        })();
        if let Err(error) = write_result {
            let _ = fs::remove_file(&temp);
            return Err(error);
        }
        let import_result = self.import_paths(&[temp.clone()]);
        let _ = fs::remove_file(&temp);
        let mut report = import_result?;
        let display_name = import_url_display_name(&current.url);
        for asset in &mut report.assets {
            asset.url = current.url.to_string();
            if let Some(name) = &display_name {
                asset.name = name.clone();
            }
            self.update_asset(asset)?;
        }
        Ok(report)
    }

    pub fn import_bytes(&mut self, name: &str, bytes: &[u8]) -> Result<Asset> {
        let safe_name = name
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_') {
                    c
                } else {
                    '_'
                }
            })
            .collect::<String>();
        let temp = std::env::temp_dir().join(format!("aerie-bytes-{}-{safe_name}", Uuid::new_v4()));
        fs::write(&temp, bytes)?;
        let result = self.import_file(&temp);
        let _ = fs::remove_file(temp);
        result
    }

    fn import_webpage_capture(&mut self, url: &url::Url, html: &str) -> Result<ImportReport> {
        let html_path = std::env::temp_dir().join(format!("aerie-page-{}.html", Uuid::new_v4()));
        let screenshot = std::env::temp_dir().join(format!("aerie-page-{}.png", Uuid::new_v4()));
        let safe_html = safe_webpage_capture_html(url, html);
        fs::write(&html_path, safe_html.as_bytes())?;
        let file_url = url::Url::from_file_path(&html_path)
            .map_err(|_| anyhow::anyhow!("could not build local webpage capture URL"))?;
        let status = std::process::Command::new("google-chrome")
            .args(webpage_capture_chrome_args(
                file_url.as_str(),
                &screenshot,
            ))
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .context("headless browser capture requires google-chrome/chromium on PATH; see Library tools -> Dependencies")?;
        let _ = fs::remove_file(&html_path);
        if !status.success() || !screenshot.exists() {
            let _ = fs::remove_file(&screenshot);
            bail!(
                "headless browser capture failed (install/configure google-chrome/chromium with sandbox support)"
            );
        }
        let host = url
            .host_str()
            .unwrap_or("webpage")
            .trim_matches(|c| c == '[' || c == ']')
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() || c == '-' || c == '.' || c == ':' {
                    c
                } else {
                    '-'
                }
            })
            .collect::<String>();
        let host = if host.is_empty() {
            "webpage".to_string()
        } else {
            host
        };
        let import_result = self.import_file(&screenshot);
        let _ = fs::remove_file(&screenshot);
        let mut asset = import_result?;
        asset.name = format!("{host}.png");
        asset.url = url.to_string();
        asset.notes = format!("Webpage capture · {url}");
        self.update_asset(&asset)?;
        Ok(ImportReport {
            imported: 1,
            reused: 0,
            failed: 0,
            skipped: 0,
            cancelled: false,
            skipped_paths: Vec::new(),
            assets: vec![asset],
            errors: Vec::new(),
        })
    }

    fn import_file(&mut self, source: &Path) -> Result<Asset> {
        self.import_file_with_control(source, None)
    }

    fn import_file_with_control(
        &mut self,
        source: &Path,
        control: Option<Arc<ImportControl>>,
    ) -> Result<Asset> {
        self.import_file_with_id_control(source, None, control)
    }

    fn existing_asset(&self, id: &str) -> Result<Option<Asset>> {
        let mut stmt = self.conn.prepare(&format!("{ASSET_SELECT} WHERE id=?1"))?;
        stmt.query_row(params![id], AssetRow::from_row)
            .optional()?
            .map(|row| row.into_asset(&self.root))
            .transpose()
    }

    fn import_file_with_id(&mut self, source: &Path, requested_id: Option<&str>) -> Result<Asset> {
        self.import_file_with_id_control(source, requested_id, None)
    }

    fn import_file_with_id_control(
        &mut self,
        source: &Path,
        requested_id: Option<&str>,
        control: Option<Arc<ImportControl>>,
    ) -> Result<Asset> {
        let source_size = fs::metadata(source)
            .with_context(|| format!("read metadata for {}", source.display()))?
            .len();
        if source_size == 0 {
            bail!("empty files are not imported");
        }
        ensure_copy_disk_budget(&self.root, source_size)?;
        let requested_id = requested_id
            .map(str::trim)
            .filter(|id| !id.is_empty() && id.len() <= 128)
            .filter(|id| {
                id.chars().all(|character| {
                    character.is_ascii_alphanumeric() || matches!(character, '-' | '_')
                })
            })
            .map(str::to_string);
        let requested_id = if let Some(id) = requested_id {
            let exists = self
                .conn
                .query_row("SELECT 1 FROM assets WHERE id=?1", params![id], |_| Ok(()))
                .optional()?
                .is_some();
            if exists { None } else { Some(id) }
        } else {
            None
        };
        let id = requested_id.unwrap_or_else(|| Uuid::new_v4().simple().to_string());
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
        let guard = ImportArtifactGuard::new(&self.root, &id, &extension)?;
        let managed_path = guard.managed_path();
        let (copied_bytes, sha256) = atomic_copy_file_with_sha256(source, &managed_path, &|| {
            control
                .as_ref()
                .is_some_and(|control| control.is_cancelled())
        })
        .with_context(|| format!("copy {} into the managed library", source.display()))?;
        if copied_bytes != source_size {
            bail!(
                "source file changed while importing: expected {} bytes, copied {} bytes",
                source_size,
                copied_bytes
            );
        }
        if extension == "obj" {
            let _ = manage_obj_sidecars(source, &managed_path, &id);
        }

        let mime = mime_guess::from_path(source)
            .first_or_octet_stream()
            .essence_str()
            .to_string();
        let duration_seconds = if is_video_extension(&extension) || is_audio_extension(&extension) {
            duration_from_ffprobe(&managed_path)
        } else {
            None
        };
        let bpm = if is_audio_extension(&extension) {
            audio_bpm_from_ffprobe(&managed_path)
        } else {
            None
        };
        let exif = if is_raster_extension(&extension) || is_raw_extension(&extension) {
            exif_metadata(&managed_path)
        } else {
            ExifMetadata::default()
        };
        let mut width = None;
        let mut height = None;
        let mut thumbnail_path = None;
        let mut palette = Vec::new();
        let mut palette_ratios = Vec::new();
        if is_raster_extension(&extension) {
            if let Ok((w, h)) = image::image_dimensions(&managed_path) {
                let orientation = exif_orientation(&managed_path);
                if (5..=8).contains(&orientation) {
                    width = Some(h);
                    height = Some(w);
                } else {
                    width = Some(w);
                    height = Some(h);
                }
            }
            if raster_within_decode_limit(&managed_path)
                && let Ok(image) = open_image_oriented(&managed_path)
            {
                let thumb_path = raster_thumbnail_path(&self.root, &id, &image);
                if let Ok((colors, ratios)) = write_thumbnail_and_palette(&image, &thumb_path) {
                    thumbnail_path = Some(thumb_path);
                    palette = colors;
                    palette_ratios = ratios;
                }
            }
        } else if is_video_extension(&extension) {
            let thumb_path = self.root.join("thumbnails").join(format!("{id}.jpg"));
            if video_thumbnail(&managed_path, &thumb_path).is_ok() {
                if let Ok(image) = open_image_guessed(&thumb_path) {
                    width = width.or(image_dimensions_from_ffprobe(&managed_path).map(|(w, _)| w));
                    height =
                        height.or(image_dimensions_from_ffprobe(&managed_path).map(|(_, h)| h));
                    let details = palette_details_from_image(&image);
                    palette = details.0;
                    palette_ratios = details.1;
                    thumbnail_path = Some(thumb_path);
                }
            } else if let Some((w, h)) = image_dimensions_from_ffprobe(&managed_path) {
                width = Some(w);
                height = Some(h);
            }
        } else if is_audio_extension(&extension) {
            let thumb_path = self.root.join("thumbnails").join(format!("{id}.jpg"));
            if audio_waveform_thumbnail(&managed_path, &thumb_path).is_ok() {
                if let Ok(image) = open_image_guessed(&thumb_path) {
                    let details = palette_details_from_image(&image);
                    palette = details.0;
                    palette_ratios = details.1;
                    thumbnail_path = Some(thumb_path);
                }
            }
        } else if is_font_extension(&extension) {
            let thumb_path = self.root.join("thumbnails").join(format!("{id}.jpg"));
            if font_preview_thumbnail(&managed_path, &thumb_path).is_ok() {
                if let Ok(image) = open_image_guessed(&thumb_path) {
                    let details = palette_details_from_image(&image);
                    palette = details.0;
                    palette_ratios = details.1;
                    thumbnail_path = Some(thumb_path);
                }
            }
        } else if extension == "pdf" {
            let thumb_path = self.root.join("thumbnails").join(format!("{id}.jpg"));
            if pdf_preview_thumbnail(&managed_path, &thumb_path).is_ok() {
                if let Ok(image) = open_image_guessed(&thumb_path) {
                    let details = palette_details_from_image(&image);
                    palette = details.0;
                    palette_ratios = details.1;
                    thumbnail_path = Some(thumb_path);
                }
            }
        } else if extension == "epub" {
            let thumb_path = self.root.join("thumbnails").join(format!("{id}.jpg"));
            if epub_preview_thumbnail(&managed_path, &thumb_path).is_ok() {
                if let Ok(image) = open_image_guessed(&thumb_path) {
                    let details = palette_details_from_image(&image);
                    palette = details.0;
                    palette_ratios = details.1;
                    thumbnail_path = Some(thumb_path);
                }
            }
        } else if matches!(
            extension.as_str(),
            "sketch"
                | "xd"
                | "fig"
                | "af"
                | "afpub"
                | "afdesign"
                | "afphoto"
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
                | "key"
                | "pages"
                | "numbers"
                | "number"
        ) {
            let thumb_path = self.root.join("thumbnails").join(format!("{id}.jpg"));
            if design_archive_preview_thumbnail(&managed_path, &thumb_path).is_ok() {
                if let Ok(image) = open_image_guessed(&thumb_path) {
                    let details = palette_details_from_image(&image);
                    palette = details.0;
                    palette_ratios = details.1;
                    thumbnail_path = Some(thumb_path);
                }
            }
        } else if is_model_extension(&extension) {
            let thumb_path = self.root.join("thumbnails").join(format!("{id}.jpg"));
            if model_preview_thumbnail(&managed_path, &thumb_path).is_ok() {
                if let Ok(image) = open_image_guessed(&thumb_path) {
                    let details = palette_details_from_image(&image);
                    palette = details.0;
                    palette_ratios = details.1;
                    thumbnail_path = Some(thumb_path);
                }
            }
        } else if matches!(extension.as_str(), "doc" | "xls" | "ppt") {
            let thumb_path = self.root.join("thumbnails").join(format!("{id}.jpg"));
            if office_layout_preview_thumbnail(&managed_path, &thumb_path)
                .or_else(|_| legacy_office_preview_thumbnail(&managed_path, &thumb_path))
                .is_ok()
            {
                if let Ok(image) = open_image_guessed(&thumb_path) {
                    let details = palette_details_from_image(&image);
                    palette = details.0;
                    palette_ratios = details.1;
                    thumbnail_path = Some(thumb_path);
                }
            }
        } else if matches!(extension.as_str(), "docx" | "xlsx" | "pptx" | "potx") {
            let thumb_path = self.root.join("thumbnails").join(format!("{id}.jpg"));
            if office_layout_preview_thumbnail(&managed_path, &thumb_path)
                .or_else(|_| office_preview_thumbnail(&managed_path, &thumb_path))
                .is_ok()
            {
                if let Ok(image) = open_image_guessed(&thumb_path) {
                    let details = palette_details_from_image(&image);
                    palette = details.0;
                    palette_ratios = details.1;
                    thumbnail_path = Some(thumb_path);
                }
            }
        } else if matches!(
            extension.as_str(),
            "txt" | "md" | "csv" | "url" | "html" | "mhtml"
        ) {
            let thumb_path = self.root.join("thumbnails").join(format!("{id}.jpg"));
            if text_preview_thumbnail(&managed_path, &thumb_path).is_ok() {
                if let Ok(image) = open_image_guessed(&thumb_path) {
                    let details = palette_details_from_image(&image);
                    palette = details.0;
                    palette_ratios = details.1;
                    thumbnail_path = Some(thumb_path);
                }
            }
        }
        if thumbnail_path.is_none() {
            let thumb_path = self.root.join("thumbnails").join(format!("{id}.jpg"));
            if let Ok(result) = crate::plugins::plugin_preview_thumbnail(
                &managed_path,
                &thumb_path,
                &extension,
                &name,
            ) {
                if let Ok(image) = open_image_guessed(&thumb_path) {
                    let details = palette_details_from_image(&image);
                    palette = details.0;
                    palette_ratios = details.1;
                    thumbnail_path = Some(thumb_path.clone());
                    width = result
                        .width
                        .filter(|width| *width > 0)
                        .or(width)
                        .or(Some(image.width()));
                    height = result
                        .height
                        .filter(|height| *height > 0)
                        .or(height)
                        .or(Some(image.height()));
                }
            }
        }
        if thumbnail_path.is_none()
            && matches!(
                extension.as_str(),
                "svg"
                    | "avif"
                    | "heic"
                    | "jxl"
                    | "jfif"
                    | "heif"
                    | "hif"
                    | "icns"
                    | "hdr"
                    | "exr"
                    | "tga"
                    | "dds"
                    | "insp"
                    | "psd"
                    | "psdt"
                    | "psb"
                    | "ai"
                    | "ait"
                    | "eps"
                    | "cr2"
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
        {
            let thumb_path = self.root.join("thumbnails").join(format!("{id}.jpg"));
            if imagemagick_thumbnail(&managed_path, &thumb_path).is_ok() {
                if let Ok(image) = open_image_guessed(&thumb_path) {
                    let details = palette_details_from_image(&image);
                    palette = details.0;
                    palette_ratios = details.1;
                    thumbnail_path = Some(thumb_path);
                    if let Ok((w, h)) = image::image_dimensions(&managed_path) {
                        width = Some(w);
                        height = Some(h);
                    } else if let Some((w, h)) = imagemagick_dimensions(&managed_path) {
                        width = Some(w);
                        height = Some(h);
                    }
                }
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
            attribution: None,
            license: None,
            extension: extension.clone(),
            mime,
            size_bytes: copied_bytes,
            duration_seconds,
            camera: exif.camera,
            iso: exif.iso,
            aperture: exif.aperture,
            focal_length: exif.focal_length,
            shutter_speed: exif.shutter_speed,
            captured_at: exif.captured_at,
            bpm,
            width,
            height,
            rating: 0,
            notes: String::new(),
            tags: Vec::new(),
            folders: Vec::new(),
            order: Default::default(),
            pinned: Default::default(),
            palette,
            palette_ratios,
            sha256,
            imported_at: Utc::now(),
            modified_at,
            trashed: false,
        };
        self.insert_asset(&asset)?;
        guard.commit();
        self.write_sidecar(&asset)?;
        Ok(asset)
    }

    pub fn ensure_perceptual_hashes(&mut self, assets: &[Asset]) {
        let missing = assets
            .iter()
            .filter(|asset| supports_perceptual_hash_extension(&asset.extension))
            .filter(|asset| {
                self.conn
                    .query_row(
                        "SELECT 1 FROM perceptual_hashes WHERE asset_id=?1",
                        params![asset.id],
                        |_| Ok(()),
                    )
                    .optional()
                    .ok()
                    .flatten()
                    .is_none()
            })
            .collect::<Vec<_>>();
        let computed = missing
            .par_iter()
            .filter_map(|asset| {
                calculate_perceptual_hash(asset).map(|hash| (asset.id.clone(), hash))
            })
            .collect::<Vec<_>>();
        for (asset_id, fingerprint) in computed {
            let _ = self.conn.execute(
                "INSERT OR REPLACE INTO perceptual_hashes (asset_id,fingerprint) VALUES (?1,?2)",
                params![asset_id, fingerprint],
            );
        }
    }

    pub fn perceptual_hash_for_asset(&self, asset: &Asset) -> Option<String> {
        if !supports_perceptual_hash_extension(&asset.extension) {
            return None;
        }
        if let Some(stored) = self
            .conn
            .query_row(
                "SELECT fingerprint FROM perceptual_hashes WHERE asset_id=?1",
                params![asset.id],
                |row| row.get::<_, String>(0),
            )
            .optional()
            .ok()
            .flatten()
        {
            return Some(stored);
        }
        let fingerprint = calculate_perceptual_hash(asset)?;
        let _ = self.conn.execute(
            "INSERT OR REPLACE INTO perceptual_hashes (asset_id,fingerprint) VALUES (?1,?2)",
            params![asset.id, fingerprint.clone()],
        );
        Some(fingerprint)
    }

    fn refresh_perceptual_hash(&self, asset: &Asset) {
        self.conn
            .execute(
                "DELETE FROM perceptual_hashes WHERE asset_id=?1",
                params![asset.id],
            )
            .ok();
        let _ = self.perceptual_hash_for_asset(asset);
    }

    pub fn ensure_visual_embeddings(&mut self, assets: &[Asset]) -> usize {
        let missing = assets
            .iter()
            .filter(|asset| {
                self.conn
                    .query_row(
                        "SELECT 1 FROM visual_embeddings WHERE asset_id=?1",
                        params![asset.id],
                        |_| Ok(()),
                    )
                    .optional()
                    .ok()
                    .flatten()
                    .is_none()
            })
            .collect::<Vec<_>>();
        let computed = missing
            .par_iter()
            .filter_map(|asset| {
                calculate_visual_embedding(asset).map(|embedding| (asset.id.clone(), embedding))
            })
            .collect::<Vec<_>>();
        let count = computed.len();
        for (asset_id, embedding) in computed {
            if let Ok(json) = serde_json::to_string(&embedding) {
                let _ = self.conn.execute(
                    "INSERT OR REPLACE INTO visual_embeddings (asset_id,vector_json) VALUES (?1,?2)",
                    params![asset_id, json],
                );
            }
        }
        count
    }

    pub fn visual_embedding_for_asset(&self, asset: &Asset) -> Option<Vec<f32>> {
        if let Some(stored) = self
            .conn
            .query_row(
                "SELECT vector_json FROM visual_embeddings WHERE asset_id=?1",
                params![asset.id],
                |row| row.get::<_, String>(0),
            )
            .optional()
            .ok()
            .flatten()
            .and_then(|json| serde_json::from_str::<Vec<f32>>(&json).ok())
        {
            return Some(stored);
        }
        let embedding = calculate_visual_embedding(asset)?;
        if let Ok(json) = serde_json::to_string(&embedding) {
            let _ = self.conn.execute(
                "INSERT OR REPLACE INTO visual_embeddings (asset_id,vector_json) VALUES (?1,?2)",
                params![asset.id, json],
            );
        }
        Some(embedding)
    }

    pub fn ensure_neural_embeddings(&mut self, assets: &[Asset]) -> usize {
        let missing = assets
            .iter()
            .filter(|asset| {
                self.conn
                    .query_row(
                        "SELECT 1 FROM neural_embeddings WHERE asset_id=?1 AND model=?2",
                        params![asset.id, active_neural_model_id()],
                        |_| Ok(()),
                    )
                    .optional()
                    .ok()
                    .flatten()
                    .is_none()
            })
            .filter_map(|asset| {
                neural_embedding_input_path(asset).map(|path| (asset.id.clone(), path))
            })
            .collect::<Vec<_>>();
        let mut count = 0;
        for chunk in missing.chunks(4) {
            let paths = chunk
                .iter()
                .map(|(_, path)| path.clone())
                .collect::<Vec<_>>();
            let batch = neural_image_embeddings(&paths)
                .filter(|embeddings| embeddings.len() == chunk.len());
            if let Some(embeddings) = batch {
                for ((asset_id, _), embedding) in chunk.iter().zip(embeddings) {
                    count += usize::from(self.store_neural_embedding(asset_id, &embedding));
                }
            } else {
                for (asset_id, path) in chunk {
                    if let Some(embedding) = neural_image_embeddings(std::slice::from_ref(path))
                        .and_then(|mut embeddings| {
                            if embeddings.len() == 1 {
                                embeddings.pop()
                            } else {
                                None
                            }
                        })
                    {
                        count += usize::from(self.store_neural_embedding(asset_id, &embedding));
                    }
                }
            }
        }
        count
    }

    fn store_neural_embedding(&self, asset_id: &str, embedding: &[f32]) -> bool {
        let Ok(json) = serde_json::to_string(embedding) else {
            return false;
        };
        self.conn
            .execute(
                "INSERT OR REPLACE INTO neural_embeddings (asset_id,vector_json,model) VALUES (?1,?2,?3)",
                params![asset_id, json, active_neural_model_id()],
            )
            .is_ok()
    }

    pub fn neural_embedding_for_asset(&self, asset: &Asset) -> Option<Vec<f32>> {
        if let Some(stored) = self
            .conn
            .query_row(
                "SELECT vector_json FROM neural_embeddings WHERE asset_id=?1 AND model=?2",
                params![asset.id, active_neural_model_id()],
                |row| row.get::<_, String>(0),
            )
            .optional()
            .ok()
            .flatten()
            .and_then(|json| serde_json::from_str::<Vec<f32>>(&json).ok())
        {
            return Some(stored);
        }
        let path = neural_embedding_input_path(asset)?;
        let embedding = neural_image_embeddings(&[path])?.into_iter().next()?;
        if let Ok(json) = serde_json::to_string(&embedding) {
            let _ = self.conn.execute(
                "INSERT OR REPLACE INTO neural_embeddings (asset_id,vector_json,model) VALUES (?1,?2,?3)",
                params![asset.id, json, active_neural_model_id()],
            );
        }
        Some(embedding)
    }

    pub fn neural_embedding_map(&self) -> std::collections::HashMap<String, Vec<f32>> {
        let mut statement = match self
            .conn
            .prepare("SELECT asset_id,vector_json FROM neural_embeddings WHERE model=?1")
        {
            Ok(statement) => statement,
            Err(_) => return std::collections::HashMap::new(),
        };
        let rows = match statement.query_map(params![active_neural_model_id()], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        }) {
            Ok(rows) => rows,
            Err(_) => return std::collections::HashMap::new(),
        };
        rows.filter_map(|row| row.ok())
            .filter_map(|(asset_id, json)| {
                serde_json::from_str::<Vec<f32>>(&json)
                    .ok()
                    .map(|embedding| (asset_id, embedding))
            })
            .collect()
    }

    pub fn neural_text_search_scores(
        &mut self,
        assets: &[Asset],
        query: &str,
    ) -> Option<std::collections::HashMap<String, f32>> {
        let query_embedding = neural_text_embedding(query)?;
        self.ensure_neural_embeddings(assets);
        Some(
            self.neural_embedding_map()
                .into_iter()
                .map(|(asset_id, embedding)| {
                    let magnitude_query = query_embedding
                        .iter()
                        .map(|value| value * value)
                        .sum::<f32>()
                        .sqrt();
                    let magnitude_embedding = embedding
                        .iter()
                        .map(|value| value * value)
                        .sum::<f32>()
                        .sqrt();
                    let dot = query_embedding
                        .iter()
                        .zip(embedding.iter())
                        .map(|(left, right)| left * right)
                        .sum::<f32>();
                    let score = if magnitude_query == 0.0 || magnitude_embedding == 0.0 {
                        0.0
                    } else {
                        dot / (magnitude_query * magnitude_embedding)
                    };
                    (asset_id, score)
                })
                .collect(),
        )
    }

    fn refresh_visual_embedding(&self, asset: &Asset) {
        self.conn
            .execute(
                "DELETE FROM visual_embeddings WHERE asset_id=?1",
                params![asset.id],
            )
            .ok();
        self.conn
            .execute(
                "DELETE FROM neural_embeddings WHERE asset_id=?1",
                params![asset.id],
            )
            .ok();
        let _ = self.visual_embedding_for_asset(asset);
    }

    fn insert_asset(&self, asset: &Asset) -> Result<()> {
        let managed_path = library_storage_path(&self.root, &asset.managed_path)?;
        let thumbnail_path = asset
            .thumbnail_path
            .as_ref()
            .map(|path| library_storage_path(&self.root, path))
            .transpose()?;
        self.conn.execute(
            "INSERT INTO assets (id,name,managed_path,thumbnail_path,original_path,url,attribution,license,extension,mime,size_bytes,width,height,rating,notes,tags_json,folders_json,order_json,pinned_json,palette_json,palette_ratios_json,sha256,imported_at,modified_at,trashed,duration_seconds,camera,iso,aperture,focal_length,shutter_speed,captured_at,bpm) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17,?18,?19,?20,?21,?22,?23,?24,?25,?26,?27,?28,?29,?30,?31,?32,?33)",
            params![
                asset.id,
                asset.name,
                managed_path,
                thumbnail_path,
                asset.original_path,
                asset.url,
                asset.attribution,
                asset.license,
                asset.extension,
                asset.mime,
                asset.size_bytes as i64,
                asset.width.map(|v| v as i64),
                asset.height.map(|v| v as i64),
                asset.rating as i64,
                asset.notes,
                serde_json::to_string(&asset.tags)?,
                serde_json::to_string(&asset.folders)?,
                serde_json::to_string(&asset.order)?,
                serde_json::to_string(&asset.pinned)?,
                serde_json::to_string(&asset.palette)?,
                serde_json::to_string(&asset.palette_ratios)?,
                asset.sha256,
                asset.imported_at.to_rfc3339(),
                asset.modified_at.map(|v| v.to_rfc3339()),
                asset.trashed as i64,
                asset.duration_seconds,
                asset.camera,
                asset.iso,
                asset.aperture,
                asset.focal_length,
                asset.shutter_speed,
                asset.captured_at.map(|value| value.to_rfc3339()),
                asset.bpm,
            ],
        )?;
        self.refresh_asset_search_entry(asset)?;
        self.refresh_visual_embedding(asset);
        self.refresh_perceptual_hash(asset);
        Ok(())
    }

    pub fn update_asset(&mut self, asset: &Asset) -> Result<()> {
        let managed_path = library_storage_path(&self.root, &asset.managed_path)?;
        let thumbnail_path = asset
            .thumbnail_path
            .as_ref()
            .map(|path| library_storage_path(&self.root, path))
            .transpose()?;
        self.conn.execute(
            "UPDATE assets SET name=?2,rating=?3,notes=?4,tags_json=?5,folders_json=?6,order_json=?28,pinned_json=?29,trashed=?7,url=?8,thumbnail_path=?9,palette_json=?10,palette_ratios_json=?30,width=?11,height=?12,duration_seconds=?13,camera=?14,iso=?15,aperture=?16,focal_length=?17,shutter_speed=?18,captured_at=?19,bpm=?20,modified_at=?21,original_path=?22,managed_path=?23,extension=?24,mime=?25,size_bytes=?26,sha256=?27,attribution=?31,license=?32 WHERE id=?1",
            params![
                asset.id,
                asset.name,
                asset.rating as i64,
                asset.notes,
                serde_json::to_string(&asset.tags)?,
                serde_json::to_string(&asset.folders)?,
                asset.trashed as i64,
                asset.url,
                thumbnail_path,
                serde_json::to_string(&asset.palette)?,
                asset.width.map(|value| value as i64),
                asset.height.map(|value| value as i64),
                asset.duration_seconds,
                asset.camera,
                asset.iso,
                asset.aperture,
                asset.focal_length,
                asset.shutter_speed,
                asset.captured_at.map(|value| value.to_rfc3339()),
                asset.bpm,
                asset.modified_at.map(|value| value.to_rfc3339()),
                asset.original_path,
                managed_path,
                asset.extension,
                asset.mime,
                asset.size_bytes as i64,
                asset.sha256,
                serde_json::to_string(&asset.order)?,
                serde_json::to_string(&asset.pinned)?,
                serde_json::to_string(&asset.palette_ratios)?,
                asset.attribution,
                asset.license,
            ],
        )?;
        self.refresh_asset_search_entry(asset)?;
        self.refresh_visual_embedding(asset);
        self.refresh_perceptual_hash(asset);
        self.write_sidecar(asset)?;
        Ok(())
    }

    fn asset_managed_files(&self, asset: &Asset) -> Result<Vec<PathBuf>> {
        if asset.id.is_empty()
            || asset.id.contains('/')
            || asset.id.contains('\\')
            || asset.id == "."
            || asset.id == ".."
        {
            bail!("invalid asset id for deletion");
        }
        let mut files = std::collections::BTreeSet::new();
        if let Ok(portable) = library_storage_path(&self.root, &asset.managed_path) {
            files.insert(self.root.join(portable));
        }
        if let Some(thumbnail) = &asset.thumbnail_path
            && let Ok(portable) = library_storage_path(&self.root, thumbnail)
        {
            files.insert(self.root.join(portable));
        }
        files.insert(
            self.root
                .join("metadata")
                .join(format!("{}.json", asset.id)),
        );
        let mut stmt = self
            .conn
            .prepare("SELECT backup_path FROM image_edit_history WHERE asset_id=?1")?;
        let history_paths = stmt
            .query_map(params![asset.id], |row| row.get::<_, String>(0))?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        for backup in history_paths {
            if let Ok(portable) = library_storage_path(&self.root, Path::new(&backup)) {
                files.insert(self.root.join(portable));
            }
        }
        let id_prefix = format!("{}-", asset.id);
        let id_dot_prefix = format!("{}.", asset.id);
        let subtitle_prefix = format!("{}.subtitles.", asset.id);
        let custom_thumb_prefix = format!("custom-{}", asset.id);
        for (directory, is_thumbnail) in [("objects", false), ("thumbnails", true)] {
            let dir = self.root.join(directory);
            let Ok(entries) = fs::read_dir(&dir) else {
                continue;
            };
            for entry in entries.filter_map(std::result::Result::ok) {
                let name = entry.file_name();
                let Some(name) = name.to_str() else {
                    continue;
                };
                let matches = if is_thumbnail {
                    name.starts_with(&custom_thumb_prefix)
                        || name.starts_with(&id_dot_prefix)
                        || name.starts_with(&id_prefix)
                } else {
                    name.starts_with(&id_prefix)
                        || name.starts_with(&id_dot_prefix)
                        || name.starts_with(&subtitle_prefix)
                };
                if matches {
                    files.insert(entry.path());
                }
            }
        }
        let cache = self.root.join("cache");
        if let Ok(entries) = fs::read_dir(&cache) {
            let grayscale_prefix = format!("grayscale-{}-", asset.id);
            let legacy_grayscale = format!("grayscale-{}.png", asset.id);
            for entry in entries.filter_map(std::result::Result::ok) {
                let name = entry.file_name();
                let Some(name) = name.to_str() else {
                    continue;
                };
                if name.starts_with(&grayscale_prefix) || name == legacy_grayscale {
                    files.insert(entry.path());
                }
            }
        }
        for cache_entry in [
            cache.join("gif-frames").join(&asset.id),
            self.root
                .join("thumbnails")
                .join("video-stream-v3")
                .join(&asset.id),
            self.root
                .join("thumbnails")
                .join("pdf-pages")
                .join(&asset.id),
        ] {
            if fs::symlink_metadata(&cache_entry).is_ok() {
                files.insert(cache_entry);
            }
        }
        let office_cache = self
            .root
            .join("thumbnails")
            .join("office-pdf")
            .join(format!("{}.pdf", asset.id));
        if fs::symlink_metadata(&office_cache).is_ok() {
            files.insert(office_cache);
        }
        Ok(files.into_iter().collect())
    }

    fn restore_staged_deletion(staged: &[(PathBuf, PathBuf)]) {
        for (source, staged_path) in staged.iter().rev() {
            if staged_path.exists() && !source.exists() {
                if let Some(parent) = source.parent() {
                    let _ = fs::create_dir_all(parent);
                }
                let _ = fs::rename(staged_path, source);
            }
        }
    }

    pub fn remove_forever(&mut self, asset: &Asset) -> Result<()> {
        let files = self.asset_managed_files(asset)?;
        let staging = self
            .root
            .join(format!(".aerie-delete-staging-{}", Uuid::new_v4().simple()));
        let mut plan = Vec::new();
        for (index, source) in files.into_iter().enumerate() {
            match fs::symlink_metadata(&source) {
                Ok(_) => {}
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
                Err(error) => {
                    return Err(error).with_context(|| {
                        format!("could not inspect asset file {}", source.display())
                    });
                }
            }
            let relative_string = {
                let relative = source.strip_prefix(&self.root).with_context(|| {
                    format!(
                        "asset file is outside the library root: {}",
                        source.display()
                    )
                })?;
                portable_component_path(relative)?
            };
            plan.push((source, relative_string, format!("{index:04}")));
        }
        let mut staged = Vec::new();
        if !plan.is_empty() {
            fs::create_dir_all(&staging)?;
            let manifest = json!({
                "assetId": asset.id,
                "entries": plan.iter().map(|(source, relative, staged_name)| json!({
                    "source": relative,
                    "staged": staged_name,
                    "original": source,
                })).collect::<Vec<_>>(),
            });
            if let Err(error) = fs::write(
                staging.join("manifest.json"),
                serde_json::to_vec_pretty(&manifest)?,
            ) {
                let _ = fs::remove_dir_all(&staging);
                return Err(error).context("could not write delete staging manifest");
            }
            for (source, _, staged_name) in &plan {
                let target = staging.join(staged_name);
                if let Err(error) = fs::rename(source, &target) {
                    Self::restore_staged_deletion(&staged);
                    let _ = fs::remove_dir_all(&staging);
                    return Err(error).with_context(|| {
                        format!("could not stage asset file {}", source.display())
                    });
                }
                staged.push((source.clone(), target));
            }
        }
        let delete_result = (|| -> Result<()> {
            let tx = self.conn.transaction()?;
            for statement in [
                "DELETE FROM assets WHERE id=?1",
                "DELETE FROM asset_search WHERE id=?1",
                "DELETE FROM comments WHERE asset_id=?1",
                "DELETE FROM visual_embeddings WHERE asset_id=?1",
                "DELETE FROM neural_embeddings WHERE asset_id=?1",
                "DELETE FROM perceptual_hashes WHERE asset_id=?1",
                "DELETE FROM asset_source_metadata WHERE asset_id=?1",
                "DELETE FROM image_edit_history WHERE asset_id=?1",
            ] {
                tx.execute(statement, params![asset.id])?;
            }
            tx.commit()?;
            Ok(())
        })();
        if let Err(error) = delete_result {
            Self::restore_staged_deletion(&staged);
            let _ = fs::remove_dir_all(&staging);
            return Err(error);
        }
        if !staged.is_empty() {
            let _ = fs::remove_dir_all(&staging);
        }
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
        let json = serde_json::to_vec_pretty(&portable_asset(asset, &self.root)?)?;
        atomic_write_file(&path, &json)?;
        Ok(())
    }
}

fn is_audio_extension(extension: &str) -> bool {
    matches!(extension, "mp3" | "wav" | "flac" | "aac" | "m4a" | "ogg")
}

fn is_font_extension(extension: &str) -> bool {
    matches!(extension, "ttf" | "ttc" | "otf" | "woff" | "woff2")
}

fn is_model_extension(extension: &str) -> bool {
    matches!(
        extension,
        "obj" | "stl" | "glb" | "dae" | "fbx" | "ply" | "3mf" | "3ds" | "ifc"
    )
}

fn open_image_guessed(path: &Path) -> Result<image::DynamicImage> {
    Ok(image::ImageReader::open(path)?
        .with_guessed_format()?
        .decode()?)
}

fn audio_waveform_thumbnail(source: &Path, destination: &Path) -> Result<()> {
    let status = std::process::Command::new("ffmpeg")
        .args([
            "-y",
            "-v",
            "error",
            "-f",
            "lavfi",
            "-i",
            "color=c=white:s=560x320",
            "-i",
        ])
        .arg(source)
        .args([
            "-filter_complex",
            "[1:a]showwavespic=s=560x320:colors=0x3975f5,format=rgba,colorkey=color=black:similarity=0.08:blend=0[w];[0:v][w]overlay=0:0",
            "-frames:v",
            "1",
        ])
        .arg(destination)
        .status()?;
    if status.success() && destination.exists() {
        Ok(())
    } else {
        bail!("ffmpeg could not create an audio waveform")
    }
}

fn font_preview_thumbnail(source: &Path, destination: &Path) -> Result<()> {
    let status = std::process::Command::new("convert")
        .args(["-size", "560x320", "xc:#f8f9fc", "-font"])
        .arg(source)
        .args([
            "-pointsize",
            "72",
            "-fill",
            "#252830",
            "-gravity",
            "center",
            "-annotate",
            "+0+0",
            "AaBbGg 123",
        ])
        .arg(destination)
        .status()?;
    if status.success() && destination.exists() {
        Ok(())
    } else {
        bail!("ImageMagick could not create a font preview")
    }
}

fn design_archive_preview_thumbnail(source: &Path, destination: &Path) -> Result<()> {
    let file = fs::File::open(source)?;
    let mut archive = zip::ZipArchive::new(file)?;
    let mut best: Option<(usize, String)> = None;
    let mut best_pdf: Option<(usize, String)> = None;
    for index in 0..archive.len() {
        let Ok(entry) = archive.by_index(index) else {
            continue;
        };
        let original_name = entry.name().to_string();
        let name = original_name.to_lowercase();
        let extension = name.rsplit('.').next();
        let score = if name.contains("preview") {
            0
        } else if name.contains("thumbnail") {
            1
        } else if name.contains("cover") {
            2
        } else {
            3
        };
        if matches!(extension, Some("jpg" | "jpeg" | "png" | "gif" | "webp"))
            && best
                .as_ref()
                .is_none_or(|(best_score, _)| score < *best_score)
        {
            best = Some((score, original_name.clone()));
        }
        if extension == Some("pdf")
            && (name.contains("preview") || name.contains("thumbnail"))
            && best_pdf
                .as_ref()
                .is_none_or(|(best_score, _)| score < *best_score)
        {
            best_pdf = Some((score, original_name));
        }
    }
    if let Some((_, name)) = best {
        let mut bytes = Vec::new();
        std::io::Read::read_to_end(&mut archive.by_name(&name)?, &mut bytes)?;
        let image = image::load_from_memory(&bytes)?;
        write_thumbnail_and_palette(&image, destination)?;
        return Ok(());
    }
    if let Some((_, name)) = best_pdf {
        let mut bytes = Vec::new();
        std::io::Read::read_to_end(&mut archive.by_name(&name)?, &mut bytes)?;
        let temp = std::env::temp_dir().join(format!("aerie-preview-{}.pdf", Uuid::new_v4()));
        fs::write(&temp, bytes)?;
        let result = pdf_preview_thumbnail(&temp, destination);
        let _ = fs::remove_file(temp);
        return result;
    }
    bail!("design archive preview image not found");
}

fn epub_preview_thumbnail(source: &Path, destination: &Path) -> Result<()> {
    let file = fs::File::open(source)?;
    let mut archive = zip::ZipArchive::new(file)?;
    let mut cover_name = None;
    let mut fallback_name = None;
    for index in 0..archive.len() {
        let original_name = archive.by_index(index)?.name().to_string();
        let name = original_name.to_lowercase();
        if !matches!(
            name.rsplit('.').next(),
            Some("jpg" | "jpeg" | "png" | "gif" | "webp")
        ) {
            continue;
        }
        if name.contains("cover") {
            cover_name = Some(original_name);
            break;
        }
        if fallback_name.is_none() {
            fallback_name = Some(original_name);
        }
    }
    let Some(name) = cover_name.or(fallback_name) else {
        bail!("EPUB cover image not found");
    };
    let mut bytes = Vec::new();
    std::io::Read::read_to_end(&mut archive.by_name(&name)?, &mut bytes)?;
    let image = image::load_from_memory(&bytes)?;
    write_thumbnail_and_palette(&image, destination)?;
    Ok(())
}

pub fn is_office_document_extension(extension: &str) -> bool {
    matches!(
        extension,
        "doc" | "docx" | "xls" | "xlsx" | "ppt" | "pptx" | "potx"
    )
}

fn converted_office_pdf(source: &Path, thumbnail_destination: &Path) -> Result<PathBuf> {
    let extension = source
        .extension()
        .and_then(|extension| extension.to_str())
        .unwrap_or_default()
        .to_lowercase();
    if !is_office_document_extension(&extension) {
        bail!("not an Office document");
    }
    let Some(id) = thumbnail_destination
        .file_stem()
        .and_then(|stem| stem.to_str())
    else {
        bail!("thumbnail destination has no asset id");
    };
    let Some(thumbnails) = thumbnail_destination.parent() else {
        bail!("thumbnail destination has no parent");
    };
    let cache_root = thumbnails.join("office-pdf");
    fs::create_dir_all(&cache_root)?;
    let target = cache_root.join(format!("{id}.pdf"));
    let source_modified = fs::metadata(source).and_then(|meta| meta.modified()).ok();
    let cached_modified = fs::metadata(&target).and_then(|meta| meta.modified()).ok();
    if target.exists()
        && source_modified.is_some_and(|source_time| {
            cached_modified.is_some_and(|cache_time| cache_time >= source_time)
        })
    {
        return Ok(target);
    }
    let temporary =
        std::env::temp_dir().join(format!("aerie-office-{id}-{}", uuid::Uuid::new_v4()));
    fs::create_dir_all(&temporary)?;
    let profile = temporary.join("profile");
    let mut command = std::process::Command::new("soffice");
    command
        .arg(format!(
            "-env:UserInstallation=file://{}",
            profile.display()
        ))
        .args(["--headless", "--convert-to", "pdf", "--outdir"])
        .arg(&temporary)
        .arg(source)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    let mut child = command.spawn()?;
    let timeout = std::time::Duration::from_secs(30);
    let status = match child.wait_timeout(timeout)? {
        Some(status) => status,
        None => {
            let _ = child.kill();
            let _ = child.wait();
            let _ = fs::remove_dir_all(&temporary);
            bail!("LibreOffice conversion timed out");
        }
    };
    if !status.success() {
        let _ = fs::remove_dir_all(&temporary);
        bail!("LibreOffice conversion failed");
    }
    let mut pdfs = fs::read_dir(&temporary)?
        .filter_map(|entry| entry.ok().map(|entry| entry.path()))
        .filter(|path| {
            path.extension()
                .and_then(|extension| extension.to_str())
                .is_some_and(|extension| extension.eq_ignore_ascii_case("pdf"))
        })
        .collect::<Vec<_>>();
    pdfs.sort();
    let Some(pdf) = pdfs.first() else {
        let _ = fs::remove_dir_all(&temporary);
        bail!("LibreOffice produced no PDF");
    };
    fs::copy(pdf, &target)?;
    let _ = fs::remove_dir_all(&temporary);
    Ok(target)
}

pub fn office_pdf_for_preview(source: &Path, thumbnail_destination: &Path) -> Option<PathBuf> {
    converted_office_pdf(source, thumbnail_destination).ok()
}

fn office_layout_preview_thumbnail(source: &Path, destination: &Path) -> Result<()> {
    let pdf = converted_office_pdf(source, destination)?;
    pdf_preview_thumbnail(&pdf, destination)
}

fn pdf_preview_thumbnail(source: &Path, destination: &Path) -> Result<()> {
    let output_base = std::env::temp_dir().join(format!("aerie-pdf-{}", Uuid::new_v4()));
    let generated = output_base.with_extension("jpg");
    let poppler_status = std::process::Command::new("pdftoppm")
        .args(["-f", "1", "-singlefile", "-jpeg", "-scale-to", "1000"])
        .arg(source)
        .arg(&output_base)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
    if poppler_status.is_ok_and(|status| status.success()) && generated.exists() {
        if let Ok(image) = image::open(&generated) {
            let result = write_thumbnail_and_palette(&image, destination).map(|_| ());
            let _ = fs::remove_file(&generated);
            if result.is_ok() {
                return Ok(());
            }
        }
    }
    let _ = fs::remove_file(&generated);
    let first_page = format!("{}[0]", source.display());
    let status = std::process::Command::new("convert")
        .arg(first_page)
        .args([
            "-background",
            "white",
            "-alpha",
            "remove",
            "-resize",
            "560x320",
        ])
        .arg(destination)
        .status()?;
    if status.success() && destination.exists() {
        Ok(())
    } else {
        bail!("no PDF renderer could create a preview")
    }
}

#[derive(Clone, Debug)]
struct ShadedTexture {
    width: usize,
    height: usize,
    pixels: Vec<[u8; 3]>,
}

#[derive(Clone, Debug)]
struct ShadedFace {
    indices: [usize; 3],
    color: [u8; 3],
    texture: Option<usize>,
    uvs: Option<[[f32; 2]; 3]>,
    normals: Option<[[f32; 3]; 3]>,
}

#[derive(Clone, Debug)]
struct ShadedModel {
    vertices: Vec<[f32; 3]>,
    faces: Vec<ShadedFace>,
    textures: Vec<ShadedTexture>,
}

fn shaded_face(indices: [usize; 3], color: [u8; 3]) -> ShadedFace {
    ShadedFace {
        indices,
        color,
        texture: None,
        uvs: None,
        normals: None,
    }
}

fn shaded_model(vertices: Vec<[f32; 3]>, faces: Vec<ShadedFace>) -> ShadedModel {
    ShadedModel {
        vertices,
        faces,
        textures: Vec::new(),
    }
}

fn load_shaded_texture(bytes: &[u8]) -> Result<ShadedTexture> {
    let decoded = image::load_from_memory(bytes)?.to_rgb8();
    let (mut width, mut height) = (decoded.width() as usize, decoded.height() as usize);
    let resized = if width.max(height) > 512 {
        let scale = 512.0 / width.max(height) as f32;
        let new_width = ((width as f32 * scale).round() as u32).max(1);
        let new_height = ((height as f32 * scale).round() as u32).max(1);
        image::imageops::resize(
            &decoded,
            new_width,
            new_height,
            image::imageops::FilterType::Triangle,
        )
    } else {
        decoded
    };
    width = resized.width() as usize;
    height = resized.height() as usize;
    let pixels = resized.pixels().map(|pixel| pixel.0).collect::<Vec<_>>();
    Ok(ShadedTexture {
        width,
        height,
        pixels,
    })
}

fn sample_shaded_texture(texture: &ShadedTexture, u: f32, v: f32) -> [u8; 3] {
    if texture.width == 0 || texture.height == 0 || texture.pixels.is_empty() {
        return [255, 255, 255];
    }
    let u = u.rem_euclid(1.0);
    let v = v.rem_euclid(1.0);
    let x = (u * (texture.width - 1) as f32).round() as usize;
    let y = (v * (texture.height - 1) as f32).round() as usize;
    texture
        .pixels
        .get(y * texture.width + x)
        .copied()
        .unwrap_or([255, 255, 255])
}

fn safe_model_dependency_reference(reference: &str) -> Option<PathBuf> {
    let normalized = reference.replace('\\', "/");
    if normalized.is_empty() || normalized.contains(':') {
        return None;
    }
    let path = Path::new(&normalized);
    if path.is_absolute()
        || !path
            .components()
            .all(|component| matches!(component, std::path::Component::Normal(_)))
    {
        return None;
    }
    Some(path.to_path_buf())
}

fn sanitize_dependency_component(value: &str) -> String {
    let output = value
        .chars()
        .map(|character| {
            if character.is_ascii_alphanumeric() || matches!(character, '.' | '-' | '_') {
                character
            } else {
                '_'
            }
        })
        .collect::<String>();
    if output.is_empty() {
        "texture".into()
    } else {
        output
    }
}

fn rewrite_obj_material_archive(
    material_path: &Path,
    objects_root: &Path,
    id: &str,
    material_index: usize,
    texture_index: &mut usize,
) -> Result<String> {
    let text = fs::read_to_string(material_path)?;
    let material_root = material_path.parent().unwrap_or_else(|| Path::new("."));
    let mut output = String::new();
    for line in text.lines() {
        let parts = line.split_whitespace().collect::<Vec<_>>();
        if parts
            .first()
            .is_some_and(|part| part.eq_ignore_ascii_case("map_Kd"))
            && parts.len() > 1
        {
            if let Some(reference) = parts
                .last()
                .and_then(|part| safe_model_dependency_reference(part))
            {
                let texture_path = material_root.join(&reference);
                if texture_path.is_file()
                    && fs::metadata(&texture_path)
                        .map(|meta| meta.len())
                        .unwrap_or(0)
                        <= 100 * 1024 * 1024
                {
                    *texture_index += 1;
                    let original_name = texture_path
                        .file_name()
                        .and_then(|name| name.to_str())
                        .unwrap_or("texture");
                    let extension = texture_path
                        .extension()
                        .and_then(|extension| extension.to_str())
                        .map(sanitize_dependency_component)
                        .unwrap_or_else(|| "img".into());
                    let stem = sanitize_dependency_component(
                        original_name
                            .strip_suffix(&format!(".{extension}"))
                            .unwrap_or(original_name),
                    );
                    let managed_name = format!(
                        "{id}-mtl{material_index}-texture{}-{stem}.{extension}",
                        *texture_index
                    );
                    fs::copy(&texture_path, objects_root.join(&managed_name))?;
                    output.push_str(&format!("map_Kd {managed_name}\n"));
                    continue;
                }
            }
        }
        output.push_str(line);
        output.push('\n');
    }
    Ok(output)
}

fn manage_obj_sidecars(source: &Path, managed_path: &Path, id: &str) -> Result<()> {
    let text = fs::read_to_string(managed_path)?;
    let source_root = source.parent().unwrap_or_else(|| Path::new("."));
    let objects_root = managed_path.parent().unwrap_or_else(|| Path::new("."));
    let mut material_names = Vec::new();
    let mut texture_index = 0_usize;
    for line in text.lines() {
        let parts = line.split_whitespace().collect::<Vec<_>>();
        if parts.first() == Some(&"mtllib") && parts.len() > 1 {
            for reference in &parts[1..] {
                let Some(relative) = safe_model_dependency_reference(reference) else {
                    continue;
                };
                let material_path = source_root.join(relative);
                if !material_path.is_file() {
                    continue;
                }
                let material_index = material_names.len() + 1;
                let managed_name = format!("{id}-material{material_index}.mtl");
                let rewritten = rewrite_obj_material_archive(
                    &material_path,
                    objects_root,
                    id,
                    material_index,
                    &mut texture_index,
                )?;
                fs::write(objects_root.join(&managed_name), rewritten)?;
                material_names.push(((*reference).to_string(), managed_name));
            }
        }
    }
    if material_names.is_empty() {
        return Ok(());
    }
    let mut rewritten_obj = String::new();
    for line in text.lines() {
        let parts = line.split_whitespace().collect::<Vec<_>>();
        if parts.first() == Some(&"mtllib") && parts.len() > 1 {
            let names = parts[1..]
                .iter()
                .filter_map(|reference| {
                    material_names
                        .iter()
                        .find(|(original, _)| original == reference)
                        .map(|(_, managed)| managed.clone())
                })
                .collect::<Vec<_>>();
            if !names.is_empty() {
                rewritten_obj.push_str(&format!("mtllib {}\n", names.join(" ")));
                continue;
            }
        }
        rewritten_obj.push_str(line);
        rewritten_obj.push('\n');
    }
    fs::write(managed_path, rewritten_obj)?;
    Ok(())
}

#[derive(Clone, Debug)]
struct ObjMaterial {
    color: [u8; 3],
    texture: Option<PathBuf>,
}

impl Default for ObjMaterial {
    fn default() -> Self {
        Self {
            color: [126, 150, 184],
            texture: None,
        }
    }
}

fn parse_obj_materials(path: &Path) -> Result<std::collections::HashMap<String, ObjMaterial>> {
    let text = fs::read_to_string(path)?;
    let mut materials: std::collections::HashMap<String, ObjMaterial> =
        std::collections::HashMap::new();
    let mut current = None::<String>;
    for line in text.lines() {
        let parts = line.split_whitespace().collect::<Vec<_>>();
        if parts.first() == Some(&"newmtl") && parts.len() > 1 {
            current = Some(parts[1..].join(" "));
        } else if parts.first() == Some(&"Kd") && parts.len() >= 4 {
            if let Some(name) = &current {
                if let (Ok(red), Ok(green), Ok(blue)) = (
                    parts[1].parse::<f32>(),
                    parts[2].parse::<f32>(),
                    parts[3].parse::<f32>(),
                ) {
                    materials.entry(name.clone()).or_default().color = [
                        (red.clamp(0.0, 1.0) * 255.0) as u8,
                        (green.clamp(0.0, 1.0) * 255.0) as u8,
                        (blue.clamp(0.0, 1.0) * 255.0) as u8,
                    ];
                }
            }
        } else if parts.first() == Some(&"map_Kd") && parts.len() > 1 {
            if let Some(name) = &current {
                let texture_name = parts.last().copied().unwrap_or_default();
                if !texture_name.is_empty() {
                    let texture_path = path
                        .parent()
                        .unwrap_or_else(|| Path::new("."))
                        .join(texture_name);
                    materials.entry(name.clone()).or_default().texture = Some(texture_path);
                }
            }
        }
    }
    Ok(materials)
}

fn obj_texture_index(
    path: &Path,
    textures: &mut Vec<ShadedTexture>,
    texture_cache: &mut std::collections::HashMap<String, usize>,
) -> Option<usize> {
    let key = path.to_string_lossy().into_owned();
    if let Some(index) = texture_cache.get(&key) {
        return Some(*index);
    }
    let bytes = fs::read(path).ok()?;
    let texture = load_shaded_texture(&bytes).ok()?;
    let index = textures.len();
    textures.push(texture);
    texture_cache.insert(key, index);
    Some(index)
}

fn obj_component_index(value: Option<&str>, count: usize) -> Option<usize> {
    let value = value?.parse::<isize>().ok()?;
    if value > 0 {
        usize::try_from(value - 1)
            .ok()
            .filter(|index| *index < count)
    } else if value < 0 {
        usize::try_from(count as isize + value)
            .ok()
            .filter(|index| *index < count)
    } else {
        None
    }
}

fn obj_face_indices(
    value: &str,
    vertex_count: usize,
    uv_count: usize,
    normal_count: usize,
) -> Option<(usize, Option<usize>, Option<usize>)> {
    let mut components = value.split('/');
    let vertex = obj_component_index(components.next(), vertex_count)?;
    let uv = components
        .next()
        .filter(|part| !part.is_empty())
        .and_then(|part| obj_component_index(Some(part), uv_count));
    let normal = components
        .next()
        .filter(|part| !part.is_empty())
        .and_then(|part| obj_component_index(Some(part), normal_count));
    Some((vertex, uv, normal))
}

fn parse_obj_shaded(source: &Path) -> Result<ShadedModel> {
    let text = fs::read_to_string(source)?;
    let mut materials = std::collections::HashMap::new();
    for line in text.lines() {
        let parts = line.split_whitespace().collect::<Vec<_>>();
        if parts.first() == Some(&"mtllib") && parts.len() > 1 {
            for material_name in &parts[1..] {
                let material_path = source
                    .parent()
                    .unwrap_or_else(|| Path::new("."))
                    .join(material_name);
                if material_path.is_file() {
                    materials.extend(parse_obj_materials(&material_path)?);
                }
            }
        }
    }
    let mut vertices = Vec::new();
    let mut texture_coordinates = Vec::new();
    let mut normals = Vec::new();
    let mut faces = Vec::new();
    let mut textures = Vec::new();
    let mut texture_cache = std::collections::HashMap::new();
    let mut current_material = ObjMaterial::default();
    for line in text.lines() {
        let parts = line.split_whitespace().collect::<Vec<_>>();
        if parts.first() == Some(&"v") && parts.len() >= 4 {
            if let (Ok(x), Ok(y), Ok(z)) = (
                parts[1].parse::<f32>(),
                parts[2].parse::<f32>(),
                parts[3].parse::<f32>(),
            ) {
                vertices.push([x, y, z]);
            }
        } else if parts.first() == Some(&"vt") && parts.len() >= 3 {
            if let (Ok(u), Ok(v)) = (parts[1].parse::<f32>(), parts[2].parse::<f32>()) {
                texture_coordinates.push([u, 1.0 - v]);
            }
        } else if parts.first() == Some(&"vn") && parts.len() >= 4 {
            if let (Ok(x), Ok(y), Ok(z)) = (
                parts[1].parse::<f32>(),
                parts[2].parse::<f32>(),
                parts[3].parse::<f32>(),
            ) {
                normals.push(normalize_model_direction([x, y, z]));
            }
        } else if parts.first() == Some(&"usemtl") && parts.len() > 1 {
            current_material = materials
                .get(&parts[1..].join(" "))
                .cloned()
                .unwrap_or_else(|| current_material.clone());
        } else if parts.first() == Some(&"f") && parts.len() >= 4 {
            let entries = parts[1..]
                .iter()
                .filter_map(|part| {
                    obj_face_indices(
                        part,
                        vertices.len(),
                        texture_coordinates.len(),
                        normals.len(),
                    )
                })
                .collect::<Vec<_>>();
            if entries.len() >= 3 && faces.len() < 30_000 {
                let texture = current_material
                    .texture
                    .as_deref()
                    .and_then(|path| obj_texture_index(path, &mut textures, &mut texture_cache));
                for triangle in 1..entries.len() - 1 {
                    let triangle_entries = [entries[0], entries[triangle], entries[triangle + 1]];
                    let mut face = shaded_face(
                        [
                            triangle_entries[0].0,
                            triangle_entries[1].0,
                            triangle_entries[2].0,
                        ],
                        current_material.color,
                    );
                    face.texture = texture;
                    if let (Some(a), Some(b), Some(c)) = (
                        triangle_entries[0].1,
                        triangle_entries[1].1,
                        triangle_entries[2].1,
                    ) {
                        face.uvs = Some([
                            texture_coordinates[a],
                            texture_coordinates[b],
                            texture_coordinates[c],
                        ]);
                    }
                    if let (Some(a), Some(b), Some(c)) = (
                        triangle_entries[0].2,
                        triangle_entries[1].2,
                        triangle_entries[2].2,
                    ) {
                        face.normals = Some([normals[a], normals[b], normals[c]]);
                    }
                    faces.push(face);
                }
            }
        }
    }
    if faces.is_empty() {
        bail!("OBJ has no shaded faces");
    }
    Ok(ShadedModel {
        vertices,
        faces,
        textures,
    })
}

fn parse_ply_shaded(source: &Path) -> Result<ShadedModel> {
    let text = fs::read_to_string(source)?;
    let mut lines = text.lines();
    let mut vertex_count = 0_usize;
    let mut face_count = 0_usize;
    for line in &mut lines {
        if line == "end_header" {
            break;
        }
        let parts = line.split_whitespace().collect::<Vec<_>>();
        if parts.len() == 3 && parts[0] == "element" && parts[1] == "vertex" {
            vertex_count = parts[2].parse().unwrap_or(0);
        }
        if parts.len() == 3 && parts[0] == "element" && parts[1] == "face" {
            face_count = parts[2].parse().unwrap_or(0);
        }
    }
    if vertex_count == 0 {
        bail!("PLY vertex count missing");
    }
    let mut vertices = Vec::new();
    for _ in 0..vertex_count.min(100_000) {
        let Some(line) = lines.next() else {
            bail!("PLY vertices truncated");
        };
        let values = line
            .split_whitespace()
            .filter_map(|value| value.parse::<f32>().ok())
            .collect::<Vec<_>>();
        if values.len() < 3 {
            bail!("PLY vertex is incomplete");
        }
        vertices.push([values[0], values[1], values[2]]);
    }
    let mut faces = Vec::new();
    for _ in 0..face_count {
        let Some(line) = lines.next() else {
            break;
        };
        let values = line
            .split_whitespace()
            .filter_map(|value| value.parse::<usize>().ok())
            .collect::<Vec<_>>();
        let Some(count) = values.first().copied() else {
            continue;
        };
        let indexes = values
            .iter()
            .skip(1)
            .take(count)
            .copied()
            .filter(|index| *index < vertices.len())
            .collect::<Vec<_>>();
        for triangle in 1..indexes.len().saturating_sub(1) {
            if faces.len() >= 30_000 {
                break;
            }
            faces.push(shaded_face(
                [indexes[0], indexes[triangle], indexes[triangle + 1]],
                [126, 150, 184],
            ));
        }
    }
    if faces.is_empty() {
        bail!("PLY has no shaded faces");
    }
    Ok(shaded_model(vertices, faces))
}

fn parse_dae_shaded(source: &Path) -> Result<ShadedModel> {
    let text = fs::read_to_string(source)?;
    let source_block = regex::Regex::new(
        r##"(?s)<source[^>]+id=["'][^"']*(?:position|positions)[^"']*["'][^>]*>.*?</source>"##,
    )?
    .find(&text)
    .map(|capture| capture.as_str())
    .unwrap_or(&text);
    let float_array = regex::Regex::new(r"(?s)<float_array[^>]*>(.*?)</float_array>")?
        .captures(source_block)
        .and_then(|captures| captures.get(1))
        .ok_or_else(|| anyhow::anyhow!("COLLADA positions not found"))?
        .as_str();
    let numbers = float_array
        .split_whitespace()
        .filter_map(|value| value.parse::<f32>().ok())
        .collect::<Vec<_>>();
    if numbers.len() < 9 {
        bail!("COLLADA positions are incomplete");
    }
    let vertices = numbers
        .chunks_exact(3)
        .take(100_000)
        .map(|chunk| [chunk[0], chunk[1], chunk[2]])
        .collect::<Vec<_>>();
    let primitive = regex::Regex::new(
        r"(?s)<(?:triangles|polylist|polygons)[^>]*>(.*?)</(?:triangles|polylist|polygons)>",
    )?
    .captures(&text)
    .and_then(|captures| captures.get(1))
    .map(|capture| capture.as_str())
    .unwrap_or_default();
    let stride = regex::Regex::new(r#"offset=["'](\d+)["']"#)?
        .captures_iter(primitive)
        .filter_map(|captures| captures.get(1)?.as_str().parse::<usize>().ok())
        .max()
        .unwrap_or(0)
        + 1;
    let indices_text = regex::Regex::new(r"(?s)<p[^>]*>(.*?)</p>")?
        .captures(primitive)
        .and_then(|captures| captures.get(1))
        .map(|capture| capture.as_str())
        .unwrap_or_default();
    let indices = indices_text
        .split_whitespace()
        .filter_map(|value| value.parse::<usize>().ok())
        .collect::<Vec<_>>();
    let vertex_indices = if indices.is_empty() {
        (0..vertices.len()).collect::<Vec<_>>()
    } else {
        indices
            .chunks_exact(stride)
            .filter_map(|chunk| chunk.first().copied())
            .collect::<Vec<_>>()
    };
    let mut faces = Vec::new();
    for triangle in vertex_indices.chunks(3) {
        if faces.len() >= 30_000 {
            break;
        }
        if triangle.len() == 3 && triangle.iter().all(|index| *index < vertices.len()) {
            faces.push(shaded_face(
                [triangle[0], triangle[1], triangle[2]],
                [126, 150, 184],
            ));
        }
    }
    if faces.is_empty() {
        bail!("COLLADA has no shaded triangles");
    }
    Ok(shaded_model(vertices, faces))
}

fn parse_3mf_shaded(source: &Path) -> Result<ShadedModel> {
    let file = fs::File::open(source)?;
    let mut archive = zip::ZipArchive::new(file)?;
    let mut model_name = None;
    for index in 0..archive.len() {
        let name = archive.by_index(index)?.name().to_string();
        if name.ends_with(".model") {
            model_name = Some(name);
            break;
        }
    }
    let model_name = model_name.ok_or_else(|| anyhow::anyhow!("3MF model XML not found"))?;
    let mut xml = String::new();
    std::io::Read::read_to_string(&mut archive.by_name(&model_name)?, &mut xml)?;
    let vertex_pattern = regex::Regex::new(
        r##"<vertex[^>]+x=["']([^"']+)["'][^>]+y=["']([^"']+)["'][^>]+z=["']([^"']+)["'][^>]*/?>"##,
    )?;
    let vertices = vertex_pattern
        .captures_iter(&xml)
        .take(100_000)
        .filter_map(|captures| {
            Some([
                captures.get(1)?.as_str().parse::<f32>().ok()?,
                captures.get(2)?.as_str().parse::<f32>().ok()?,
                captures.get(3)?.as_str().parse::<f32>().ok()?,
            ])
        })
        .collect::<Vec<_>>();
    let triangle_pattern = regex::Regex::new(
        r##"<triangle[^>]+v1=["'](\d+)["'][^>]+v2=["'](\d+)["'][^>]+v3=["'](\d+)["'][^>]*/?>"##,
    )?;
    let mut faces = Vec::new();
    for captures in triangle_pattern.captures_iter(&xml) {
        if faces.len() >= 30_000 {
            break;
        }
        let triangle = [
            captures
                .get(1)
                .and_then(|value| value.as_str().parse::<usize>().ok()),
            captures
                .get(2)
                .and_then(|value| value.as_str().parse::<usize>().ok()),
            captures
                .get(3)
                .and_then(|value| value.as_str().parse::<usize>().ok()),
        ];
        if let [Some(a), Some(b), Some(c)] = triangle {
            if a < vertices.len() && b < vertices.len() && c < vertices.len() {
                faces.push(shaded_face([a, b, c], [126, 150, 184]));
            }
        }
    }
    if faces.is_empty() {
        bail!("3MF mesh has no shaded triangles");
    }
    Ok(shaded_model(vertices, faces))
}

fn push_triangulated_shaded_polygon(
    polygon: &[usize],
    faces: &mut Vec<ShadedFace>,
    color: [u8; 3],
) {
    for triangle in 1..polygon.len().saturating_sub(1) {
        if faces.len() >= 30_000 {
            break;
        }
        faces.push(shaded_face(
            [polygon[0], polygon[triangle], polygon[triangle + 1]],
            color,
        ));
    }
}

fn collect_binary_fbx_shaded_geometry(
    nodes: &[BinaryFbxNode],
    vertices: &mut Vec<[f32; 3]>,
    faces: &mut Vec<ShadedFace>,
) {
    for node in nodes {
        if node.name == "Geometry" {
            let positions = node
                .children
                .iter()
                .find(|child| child.name == "Vertices")
                .and_then(binary_fbx_positions);
            let indices = node
                .children
                .iter()
                .find(|child| child.name == "PolygonVertexIndex")
                .and_then(binary_fbx_indices);
            if let (Some(positions), Some(indices)) = (positions, indices) {
                let base = vertices.len();
                vertices.extend(
                    positions
                        .chunks_exact(3)
                        .map(|chunk| [chunk[0] as f32, chunk[1] as f32, chunk[2] as f32]),
                );
                let mut polygon = Vec::new();
                for raw in indices {
                    let end = raw < 0;
                    let index = (if end { !raw } else { raw }) as usize + base;
                    polygon.push(index);
                    if end {
                        push_triangulated_shaded_polygon(&polygon, faces, [126, 150, 184]);
                        polygon.clear();
                    }
                }
            }
        }
        collect_binary_fbx_shaded_geometry(&node.children, vertices, faces);
    }
}

fn parse_fbx_shaded(source: &Path) -> Result<ShadedModel> {
    let bytes = fs::read(source)?;
    if bytes.starts_with(b"Kaydara FBX Binary") {
        if bytes.len() < 27 {
            bail!("invalid binary FBX header");
        }
        let version = u32::from_le_bytes(bytes[23..27].try_into()?);
        let wide = version >= 7500;
        let null_width = if wide { 25 } else { 13 };
        let mut offset = 27;
        let mut nodes = Vec::new();
        while offset + null_width <= bytes.len() {
            if binary_fbx_null_record(&bytes, offset, null_width) {
                break;
            }
            let Some(node) = binary_fbx_node(&bytes, &mut offset, wide)? else {
                break;
            };
            nodes.push(node);
        }
        let mut vertices = Vec::new();
        let mut faces = Vec::new();
        collect_binary_fbx_shaded_geometry(&nodes, &mut vertices, &mut faces);
        if faces.is_empty() {
            bail!("binary FBX mesh has no shaded triangles");
        }
        return Ok(shaded_model(vertices, faces));
    }
    let text = String::from_utf8(bytes).context("FBX is neither binary nor valid ASCII")?;
    let array = |name: &str| -> Result<Vec<f64>> {
        let pattern = format!(r"(?s){name}\s*:\s*\*?\d*\s*\{{\s*a:\s*(.*?)\}}");
        let body = regex::Regex::new(&pattern)?
            .captures(&text)
            .and_then(|captures| captures.get(1))
            .ok_or_else(|| anyhow::anyhow!("ASCII FBX {name} array not found"))?
            .as_str();
        Ok(body
            .split(',')
            .filter_map(|value| value.trim().parse::<f64>().ok())
            .collect())
    };
    let positions = array("Vertices")?;
    let vertices = positions
        .chunks_exact(3)
        .take(100_000)
        .map(|chunk| [chunk[0] as f32, chunk[1] as f32, chunk[2] as f32])
        .collect::<Vec<_>>();
    let indices = array("PolygonVertexIndex")?
        .into_iter()
        .map(|index| index as isize)
        .collect::<Vec<_>>();
    let mut faces = Vec::new();
    let mut polygon = Vec::new();
    for raw in indices {
        let end = raw < 0;
        let index = (if end { !raw } else { raw }) as usize;
        if index < vertices.len() {
            polygon.push(index);
        }
        if end {
            push_triangulated_shaded_polygon(&polygon, &mut faces, [126, 150, 184]);
            polygon.clear();
        }
    }
    if faces.is_empty() {
        bail!("ASCII FBX mesh has no shaded triangles");
    }
    Ok(shaded_model(vertices, faces))
}

fn parse_ifc_shaded(source: &Path) -> Result<ShadedModel> {
    let text = fs::read_to_string(source)?;
    let point_pattern =
        regex::Regex::new(r"(?is)#(\d+)\s*=\s*IFCCARTESIANPOINT\s*\(\s*\(([^)]*)\)\s*\)")?;
    let mut point_map = std::collections::HashMap::new();
    for captures in point_pattern.captures_iter(&text) {
        let Some(id) = captures
            .get(1)
            .and_then(|value| value.as_str().parse::<usize>().ok())
        else {
            continue;
        };
        let values = captures
            .get(2)
            .map(|value| value.as_str())
            .unwrap_or_default()
            .split(',')
            .filter_map(|value| value.trim().parse::<f32>().ok())
            .collect::<Vec<_>>();
        if values.len() >= 3 {
            point_map.insert(id, [values[0], values[1], values[2]]);
        }
    }
    let mut point_ids = point_map.keys().copied().collect::<Vec<_>>();
    point_ids.sort_unstable();
    let indexes = point_ids
        .iter()
        .enumerate()
        .map(|(index, id)| (*id, index))
        .collect::<std::collections::HashMap<_, _>>();
    let vertices = point_ids
        .iter()
        .filter_map(|id| point_map.get(id).copied())
        .collect::<Vec<_>>();
    let loop_pattern = regex::Regex::new(r"(?is)IFCPOLYLOOP\s*\(\s*\(([^)]*)\)\s*\)")?;
    let mut faces = Vec::new();
    for captures in loop_pattern.captures_iter(&text) {
        let polygon = captures
            .get(1)
            .map(|value| value.as_str())
            .unwrap_or_default()
            .split(',')
            .filter_map(|reference| {
                reference
                    .trim()
                    .trim_start_matches('#')
                    .parse::<usize>()
                    .ok()
                    .and_then(|id| indexes.get(&id).copied())
            })
            .collect::<Vec<_>>();
        push_triangulated_shaded_polygon(&polygon, &mut faces, [126, 150, 184]);
    }
    if faces.is_empty() {
        bail!("IFC polyloop mesh has no shaded triangles");
    }
    Ok(shaded_model(vertices, faces))
}

fn parse_3ds_shaded(source: &Path) -> Result<ShadedModel> {
    let (vertices, edges) = parse_3ds_wireframe(source)?;
    let mut faces = Vec::new();
    for chunk in edges.chunks_exact(3) {
        if faces.len() >= 30_000 {
            break;
        }
        let (a, b) = chunk[0];
        let (b2, c) = chunk[1];
        let (c2, a2) = chunk[2];
        if b == b2 && c == c2 && a == a2 {
            faces.push(shaded_face([a, b, c], [126, 150, 184]));
        }
    }
    if faces.is_empty() {
        bail!("3DS mesh has no shaded triangles");
    }
    Ok(shaded_model(vertices, faces))
}

fn parse_stl_shaded(source: &Path) -> Result<ShadedModel> {
    let bytes = fs::read(source)?;
    let mut vertices = Vec::new();
    let mut faces = Vec::new();
    let color = [126, 150, 184];
    let binary_count = (bytes.len() >= 84)
        .then(|| u32::from_le_bytes(bytes[80..84].try_into().unwrap_or([0; 4])) as usize)
        .unwrap_or_default();
    if binary_count > 0 && 84 + binary_count.saturating_mul(50) <= bytes.len() {
        for triangle in 0..binary_count.min(30_000) {
            let offset = 84 + triangle * 50;
            let base = vertices.len();
            for vertex in 0..3 {
                let start = offset + 12 + vertex * 12;
                let mut values = [0.0; 3];
                for axis in 0..3 {
                    let at = start + axis * 4;
                    values[axis] = f32::from_le_bytes(bytes[at..at + 4].try_into()?);
                }
                vertices.push(values);
            }
            faces.push(shaded_face([base, base + 1, base + 2], color));
        }
    } else {
        let text = String::from_utf8_lossy(&bytes);
        let mut triangle = Vec::new();
        for line in text.lines() {
            let parts = line.split_whitespace().collect::<Vec<_>>();
            if parts
                .first()
                .is_some_and(|part| part.eq_ignore_ascii_case("vertex"))
                && parts.len() >= 4
            {
                if let (Ok(x), Ok(y), Ok(z)) = (
                    parts[1].parse::<f32>(),
                    parts[2].parse::<f32>(),
                    parts[3].parse::<f32>(),
                ) {
                    vertices.push([x, y, z]);
                    triangle.push(vertices.len() - 1);
                    if triangle.len() == 3 && faces.len() < 30_000 {
                        faces.push(shaded_face([triangle[0], triangle[1], triangle[2]], color));
                        triangle.clear();
                    }
                }
            }
        }
    }
    if faces.is_empty() {
        bail!("STL has no shaded triangles");
    }
    Ok(shaded_model(vertices, faces))
}

type GltfMatrix = [[f32; 4]; 4];

fn gltf_identity_matrix() -> GltfMatrix {
    [
        [1.0, 0.0, 0.0, 0.0],
        [0.0, 1.0, 0.0, 0.0],
        [0.0, 0.0, 1.0, 0.0],
        [0.0, 0.0, 0.0, 1.0],
    ]
}

fn gltf_matrix_multiply(left: GltfMatrix, right: GltfMatrix) -> GltfMatrix {
    let mut output = [[0.0; 4]; 4];
    for row in 0..4 {
        for column in 0..4 {
            output[row][column] = (0..4)
                .map(|index| left[row][index] * right[index][column])
                .sum();
        }
    }
    output
}

fn gltf_node_matrix(node: &Value) -> GltfMatrix {
    if let Some(values) = node.get("matrix").and_then(Value::as_array) {
        if values.len() == 16 {
            let mut output = [[0.0; 4]; 4];
            for column in 0..4 {
                for row in 0..4 {
                    output[row][column] = values[column * 4 + row].as_f64().unwrap_or(0.0) as f32;
                }
            }
            return output;
        }
    }
    let translation = node
        .get("translation")
        .and_then(Value::as_array)
        .map(|values| {
            [
                values.first().and_then(Value::as_f64).unwrap_or(0.0) as f32,
                values.get(1).and_then(Value::as_f64).unwrap_or(0.0) as f32,
                values.get(2).and_then(Value::as_f64).unwrap_or(0.0) as f32,
            ]
        })
        .unwrap_or([0.0, 0.0, 0.0]);
    let rotation = node
        .get("rotation")
        .and_then(Value::as_array)
        .map(|values| {
            [
                values.first().and_then(Value::as_f64).unwrap_or(0.0) as f32,
                values.get(1).and_then(Value::as_f64).unwrap_or(0.0) as f32,
                values.get(2).and_then(Value::as_f64).unwrap_or(0.0) as f32,
                values.get(3).and_then(Value::as_f64).unwrap_or(1.0) as f32,
            ]
        })
        .unwrap_or([0.0, 0.0, 0.0, 1.0]);
    let scale = node
        .get("scale")
        .and_then(Value::as_array)
        .map(|values| {
            [
                values.first().and_then(Value::as_f64).unwrap_or(1.0) as f32,
                values.get(1).and_then(Value::as_f64).unwrap_or(1.0) as f32,
                values.get(2).and_then(Value::as_f64).unwrap_or(1.0) as f32,
            ]
        })
        .unwrap_or([1.0, 1.0, 1.0]);
    let [x, y, z, w] = rotation;
    let length = (x * x + y * y + z * z + w * w).sqrt().max(f32::EPSILON);
    let (x, y, z, w) = (x / length, y / length, z / length, w / length);
    let rotation_matrix = [
        [
            1.0 - 2.0 * (y * y + z * z),
            2.0 * (x * y - z * w),
            2.0 * (x * z + y * w),
        ],
        [
            2.0 * (x * y + z * w),
            1.0 - 2.0 * (x * x + z * z),
            2.0 * (y * z - x * w),
        ],
        [
            2.0 * (x * z - y * w),
            2.0 * (y * z + x * w),
            1.0 - 2.0 * (x * x + y * y),
        ],
    ];
    [
        [
            rotation_matrix[0][0] * scale[0],
            rotation_matrix[0][1] * scale[1],
            rotation_matrix[0][2] * scale[2],
            translation[0],
        ],
        [
            rotation_matrix[1][0] * scale[0],
            rotation_matrix[1][1] * scale[1],
            rotation_matrix[1][2] * scale[2],
            translation[1],
        ],
        [
            rotation_matrix[2][0] * scale[0],
            rotation_matrix[2][1] * scale[1],
            rotation_matrix[2][2] * scale[2],
            translation[2],
        ],
        [0.0, 0.0, 0.0, 1.0],
    ]
}

fn gltf_transform_point(matrix: GltfMatrix, point: [f32; 3]) -> [f32; 3] {
    [
        matrix[0][0] * point[0] + matrix[0][1] * point[1] + matrix[0][2] * point[2] + matrix[0][3],
        matrix[1][0] * point[0] + matrix[1][1] * point[1] + matrix[1][2] * point[2] + matrix[1][3],
        matrix[2][0] * point[0] + matrix[2][1] * point[1] + matrix[2][2] * point[2] + matrix[2][3],
    ]
}

fn gltf_normal_matrix(matrix: GltfMatrix) -> [[f32; 3]; 3] {
    let a = [
        [matrix[0][0], matrix[0][1], matrix[0][2]],
        [matrix[1][0], matrix[1][1], matrix[1][2]],
        [matrix[2][0], matrix[2][1], matrix[2][2]],
    ];
    let determinant = a[0][0] * (a[1][1] * a[2][2] - a[1][2] * a[2][1])
        - a[0][1] * (a[1][0] * a[2][2] - a[1][2] * a[2][0])
        + a[0][2] * (a[1][0] * a[2][1] - a[1][1] * a[2][0]);
    if determinant.abs() <= f32::EPSILON {
        return a;
    }
    let inverse = [
        [
            (a[1][1] * a[2][2] - a[1][2] * a[2][1]) / determinant,
            (a[0][2] * a[2][1] - a[0][1] * a[2][2]) / determinant,
            (a[0][1] * a[1][2] - a[0][2] * a[1][1]) / determinant,
        ],
        [
            (a[1][2] * a[2][0] - a[1][0] * a[2][2]) / determinant,
            (a[0][0] * a[2][2] - a[0][2] * a[2][0]) / determinant,
            (a[0][2] * a[1][0] - a[0][0] * a[1][2]) / determinant,
        ],
        [
            (a[1][0] * a[2][1] - a[1][1] * a[2][0]) / determinant,
            (a[0][1] * a[2][0] - a[0][0] * a[2][1]) / determinant,
            (a[0][0] * a[1][1] - a[0][1] * a[1][0]) / determinant,
        ],
    ];
    [
        [inverse[0][0], inverse[1][0], inverse[2][0]],
        [inverse[0][1], inverse[1][1], inverse[2][1]],
        [inverse[0][2], inverse[1][2], inverse[2][2]],
    ]
}

fn normalize_model_direction(direction: [f32; 3]) -> [f32; 3] {
    let length =
        (direction[0] * direction[0] + direction[1] * direction[1] + direction[2] * direction[2])
            .sqrt();
    if length <= f32::EPSILON {
        [0.0, 0.0, 1.0]
    } else {
        [
            direction[0] / length,
            direction[1] / length,
            direction[2] / length,
        ]
    }
}

fn gltf_transform_normal(matrix: GltfMatrix, normal: [f32; 3]) -> [f32; 3] {
    let transform = gltf_normal_matrix(matrix);
    normalize_model_direction([
        transform[0][0] * normal[0] + transform[0][1] * normal[1] + transform[0][2] * normal[2],
        transform[1][0] * normal[0] + transform[1][1] * normal[1] + transform[1][2] * normal[2],
        transform[2][0] * normal[0] + transform[2][1] * normal[1] + transform[2][2] * normal[2],
    ])
}

fn glb_primitive_material<'a>(json: &'a Value, primitive: &Value) -> Option<&'a Value> {
    primitive
        .get("material")
        .and_then(Value::as_u64)
        .and_then(|material_index| {
            json.get("materials")?
                .as_array()?
                .get(material_index as usize)
        })
}

fn glb_primitive_color(json: &Value, primitive: &Value) -> [u8; 3] {
    glb_primitive_material(json, primitive)
        .and_then(|material| material.get("pbrMetallicRoughness"))
        .and_then(|pbr| pbr.get("baseColorFactor"))
        .and_then(Value::as_array)
        .and_then(|factor| {
            Some([
                (factor.first()?.as_f64()?.clamp(0.0, 1.0) * 255.0) as u8,
                (factor.get(1)?.as_f64()?.clamp(0.0, 1.0) * 255.0) as u8,
                (factor.get(2)?.as_f64()?.clamp(0.0, 1.0) * 255.0) as u8,
            ])
        })
        .unwrap_or([126, 150, 184])
}

fn glb_primitive_texture_index(json: &Value, primitive: &Value) -> Option<u64> {
    glb_primitive_material(json, primitive)?
        .get("pbrMetallicRoughness")?
        .get("baseColorTexture")?
        .get("index")?
        .as_u64()
}

fn glb_buffer_view_data<'a>(json: &Value, bin: &'a [u8], view_index: usize) -> Result<&'a [u8]> {
    let view = json
        .get("bufferViews")
        .and_then(Value::as_array)
        .and_then(|views| views.get(view_index))
        .ok_or_else(|| anyhow::anyhow!("GLB texture bufferView missing"))?;
    let offset = view.get("byteOffset").and_then(Value::as_u64).unwrap_or(0) as usize;
    let length = view
        .get("byteLength")
        .and_then(Value::as_u64)
        .ok_or_else(|| anyhow::anyhow!("GLB texture bufferView length missing"))?
        as usize;
    let end = offset
        .checked_add(length)
        .ok_or_else(|| anyhow::anyhow!("GLB texture bufferView overflow"))?;
    if end > bin.len() {
        bail!("GLB texture bufferView outside binary buffer");
    }
    Ok(&bin[offset..end])
}

fn load_glb_texture(json: &Value, bin: &[u8], texture_index: u64) -> Option<ShadedTexture> {
    let texture = json
        .get("textures")?
        .as_array()?
        .get(texture_index as usize)?;
    let source_index = texture.get("source")?.as_u64()? as usize;
    let image = json.get("images")?.as_array()?.get(source_index)?;
    let bytes = if let Some(view_index) = image.get("bufferView").and_then(Value::as_u64) {
        glb_buffer_view_data(json, bin, view_index as usize)
            .ok()?
            .to_vec()
    } else {
        let uri = image.get("uri")?.as_str()?;
        let (header, encoded) = uri.split_once(',')?;
        if !uri.starts_with("data:") || !header.contains(";base64") {
            return None;
        }
        base64::engine::general_purpose::STANDARD
            .decode(encoded)
            .ok()?
    };
    load_shaded_texture(&bytes).ok()
}

fn append_glb_mesh(
    json: &Value,
    bin: &[u8],
    mesh: &Value,
    transform: GltfMatrix,
    vertices: &mut Vec<[f32; 3]>,
    faces: &mut Vec<ShadedFace>,
    textures: &mut Vec<ShadedTexture>,
    texture_cache: &mut std::collections::HashMap<u64, usize>,
) -> Result<()> {
    let Some(primitives) = mesh.get("primitives").and_then(Value::as_array) else {
        return Ok(());
    };
    for primitive in primitives {
        if primitive.get("mode").and_then(Value::as_u64).unwrap_or(4) != 4 {
            continue;
        }
        let Some(position_index) = primitive
            .get("attributes")
            .and_then(|attributes| attributes.get("POSITION"))
            .and_then(Value::as_u64)
        else {
            continue;
        };
        let positions = glb_vec3_accessor(&json, bin, position_index as usize)?;
        let texcoords = primitive
            .get("attributes")
            .and_then(|attributes| attributes.get("TEXCOORD_0"))
            .and_then(Value::as_u64)
            .and_then(|index| glb_vec2_accessor(json, bin, index as usize).ok())
            .filter(|coordinates| coordinates.len() == positions.len())
            .unwrap_or_default();
        let normals = primitive
            .get("attributes")
            .and_then(|attributes| attributes.get("NORMAL"))
            .and_then(Value::as_u64)
            .and_then(|index| glb_vec3_accessor(json, bin, index as usize).ok())
            .filter(|values| values.len() == positions.len())
            .unwrap_or_default()
            .into_iter()
            .map(|normal| gltf_transform_normal(transform, normal))
            .collect::<Vec<_>>();
        let texture = glb_primitive_texture_index(json, primitive).and_then(|texture_index| {
            if let Some(cached) = texture_cache.get(&texture_index) {
                return Some(*cached);
            }
            let loaded = load_glb_texture(json, bin, texture_index)?;
            let index = textures.len();
            textures.push(loaded);
            texture_cache.insert(texture_index, index);
            Some(index)
        });
        let base = vertices.len();
        vertices.extend(
            positions
                .iter()
                .map(|position| gltf_transform_point(transform, *position)),
        );
        let color = glb_primitive_color(json, primitive);
        if let Some(indices_index) = primitive.get("indices").and_then(Value::as_u64) {
            let indices = glb_index_accessor(&json, bin, indices_index as usize)?;
            for triangle in indices.chunks(3) {
                if faces.len() >= 30_000 {
                    break;
                }
                if triangle.len() == 3 && triangle.iter().all(|index| *index < positions.len()) {
                    let mut face = shaded_face(
                        [base + triangle[0], base + triangle[1], base + triangle[2]],
                        color,
                    );
                    face.texture = texture;
                    if !texcoords.is_empty() {
                        face.uvs = Some([
                            texcoords[triangle[0]],
                            texcoords[triangle[1]],
                            texcoords[triangle[2]],
                        ]);
                    }
                    if !normals.is_empty() {
                        face.normals = Some([
                            normals[triangle[0]],
                            normals[triangle[1]],
                            normals[triangle[2]],
                        ]);
                    }
                    faces.push(face);
                }
            }
        } else {
            for (chunk_index, triangle) in positions.chunks(3).enumerate() {
                if faces.len() >= 30_000 {
                    break;
                }
                if triangle.len() == 3 {
                    let index = chunk_index * 3;
                    let mut face =
                        shaded_face([base + index, base + index + 1, base + index + 2], color);
                    face.texture = texture;
                    if !texcoords.is_empty() {
                        face.uvs =
                            Some([texcoords[index], texcoords[index + 1], texcoords[index + 2]]);
                    }
                    if !normals.is_empty() {
                        face.normals =
                            Some([normals[index], normals[index + 1], normals[index + 2]]);
                    }
                    faces.push(face);
                }
            }
        }
    }
    Ok(())
}

fn append_glb_node(
    json: &Value,
    bin: &[u8],
    node_index: usize,
    parent_transform: GltfMatrix,
    depth: usize,
    vertices: &mut Vec<[f32; 3]>,
    faces: &mut Vec<ShadedFace>,
    textures: &mut Vec<ShadedTexture>,
    texture_cache: &mut std::collections::HashMap<u64, usize>,
) -> Result<()> {
    if depth > 64 {
        return Ok(());
    }
    let Some(nodes) = json.get("nodes").and_then(Value::as_array) else {
        return Ok(());
    };
    let Some(node) = nodes.get(node_index) else {
        return Ok(());
    };
    let transform = gltf_matrix_multiply(parent_transform, gltf_node_matrix(node));
    if let Some(mesh_index) = node.get("mesh").and_then(Value::as_u64) {
        if let Some(mesh) = json
            .get("meshes")
            .and_then(Value::as_array)
            .and_then(|meshes| meshes.get(mesh_index as usize))
        {
            append_glb_mesh(
                json,
                bin,
                mesh,
                transform,
                vertices,
                faces,
                textures,
                texture_cache,
            )?;
        }
    }
    if let Some(children) = node.get("children").and_then(Value::as_array) {
        for child in children.iter().filter_map(Value::as_u64) {
            append_glb_node(
                json,
                bin,
                child as usize,
                transform,
                depth + 1,
                vertices,
                faces,
                textures,
                texture_cache,
            )?;
        }
    }
    Ok(())
}

fn parse_glb_shaded(source: &Path) -> Result<ShadedModel> {
    let bytes = fs::read(source)?;
    if bytes.len() < 20 || &bytes[0..4] != b"glTF" {
        bail!("invalid GLB header");
    }
    let json_length = u32::from_le_bytes(bytes[12..16].try_into()?) as usize;
    if &bytes[16..20] != b"JSON" || 20 + json_length + 8 > bytes.len() {
        bail!("invalid GLB JSON chunk");
    }
    let json_bytes = &bytes[20..20 + json_length];
    let json_length_trimmed = json_bytes
        .iter()
        .rposition(|byte| *byte != 0)
        .map(|index| index + 1)
        .unwrap_or_default();
    let json: Value = serde_json::from_slice(&json_bytes[..json_length_trimmed])?;
    let mut offset = 20 + json_length;
    let bin_length = u32::from_le_bytes(bytes[offset..offset + 4].try_into()?) as usize;
    if &bytes[offset + 4..offset + 8] != b"BIN\0" {
        bail!("invalid GLB binary chunk");
    }
    offset += 8;
    let end = (offset + bin_length).min(bytes.len());
    let bin = &bytes[offset..end];
    let mut vertices = Vec::new();
    let mut faces = Vec::new();
    let mut textures = Vec::new();
    let mut texture_cache = std::collections::HashMap::new();
    let Some(meshes) = json.get("meshes").and_then(Value::as_array) else {
        bail!("GLB has no meshes");
    };
    let scene_nodes = json
        .get("scene")
        .and_then(Value::as_u64)
        .and_then(|scene_index| json.get("scenes")?.as_array()?.get(scene_index as usize))
        .or_else(|| json.get("scenes")?.as_array()?.first())
        .and_then(|scene| scene.get("nodes"))
        .and_then(Value::as_array)
        .map(|nodes| nodes.iter().filter_map(Value::as_u64).collect::<Vec<_>>())
        .unwrap_or_default();
    if !scene_nodes.is_empty() {
        for node_index in scene_nodes {
            append_glb_node(
                &json,
                bin,
                node_index as usize,
                gltf_identity_matrix(),
                0,
                &mut vertices,
                &mut faces,
                &mut textures,
                &mut texture_cache,
            )?;
        }
    } else {
        for mesh in meshes {
            append_glb_mesh(
                &json,
                bin,
                mesh,
                gltf_identity_matrix(),
                &mut vertices,
                &mut faces,
                &mut textures,
                &mut texture_cache,
            )?;
        }
    }
    if faces.is_empty() {
        bail!("GLB has no shaded triangle primitives");
    }
    Ok(ShadedModel {
        vertices,
        faces,
        textures,
    })
}

fn rotate_model_direction(direction: [f32; 3], yaw: f32, pitch: f32) -> [f32; 3] {
    let xz = direction[0] * yaw.cos() + direction[2] * yaw.sin();
    let zz = -direction[0] * yaw.sin() + direction[2] * yaw.cos();
    let yz = direction[1] * pitch.cos() - zz * pitch.sin();
    let depth = direction[1] * pitch.sin() + zz * pitch.cos();
    normalize_model_direction([xz, yz, depth])
}

fn rotate_model_vertex(
    vertex: [f32; 3],
    center: [f32; 3],
    scale: f32,
    yaw: f32,
    pitch: f32,
) -> (f32, f32, f32) {
    let x = (vertex[0] - center[0]) / scale;
    let y = (vertex[1] - center[1]) / scale;
    let z = (vertex[2] - center[2]) / scale;
    let xz = x * yaw.cos() + z * yaw.sin();
    let zz = -x * yaw.sin() + z * yaw.cos();
    let yz = y * pitch.cos() - zz * pitch.sin();
    let depth = y * pitch.sin() + zz * pitch.cos();
    (xz, yz, depth)
}

fn shaded_model_preview(model: &ShadedModel, destination: &Path) -> Result<()> {
    if model.vertices.is_empty() || model.faces.is_empty() {
        bail!("model has no shaded geometry");
    }
    let mut min = [f32::INFINITY; 3];
    let mut max = [f32::NEG_INFINITY; 3];
    for vertex in &model.vertices {
        for axis in 0..3 {
            min[axis] = min[axis].min(vertex[axis]);
            max[axis] = max[axis].max(vertex[axis]);
        }
    }
    let center = [
        (min[0] + max[0]) / 2.0,
        (min[1] + max[1]) / 2.0,
        (min[2] + max[2]) / 2.0,
    ];
    let scale = (max[0] - min[0])
        .max(max[1] - min[1])
        .max(max[2] - min[2])
        .max(0.001);
    let yaw = 0.65_f32;
    let pitch = 0.45_f32;
    let rotated = model
        .vertices
        .iter()
        .map(|vertex| rotate_model_vertex(*vertex, center, scale, yaw, pitch))
        .collect::<Vec<_>>();
    let projected = rotated
        .iter()
        .map(|(x, y, depth)| (280.0 + x * 300.0, 160.0 - y * 250.0, *depth))
        .collect::<Vec<_>>();
    let mut canvas = image::RgbImage::from_pixel(560, 320, image::Rgb([248, 249, 252]));
    let mut zbuffer = vec![f32::NEG_INFINITY; (560 * 320) as usize];
    let light = {
        let x = -0.45_f32;
        let y = -0.72_f32;
        let z = 0.53_f32;
        let length = (x * x + y * y + z * z).sqrt();
        [x / length, y / length, z / length]
    };
    let edge = |a: (f32, f32), b: (f32, f32), point: (f32, f32)| {
        (point.0 - a.0) * (b.1 - a.1) - (point.1 - a.1) * (b.0 - a.0)
    };
    let mut covered = 0_usize;
    for face in model.faces.iter().take(30_000) {
        let [ia, ib, ic] = face.indices;
        let (Some(&ra), Some(&rb), Some(&rc)) = (rotated.get(ia), rotated.get(ib), rotated.get(ic))
        else {
            continue;
        };
        let (Some(&pa), Some(&pb), Some(&pc)) =
            (projected.get(ia), projected.get(ib), projected.get(ic))
        else {
            continue;
        };
        let normal = {
            let ab = [rb.0 - ra.0, rb.1 - ra.1, rb.2 - ra.2];
            let ac = [rc.0 - ra.0, rc.1 - ra.1, rc.2 - ra.2];
            let normal = [
                ab[1] * ac[2] - ab[2] * ac[1],
                ab[2] * ac[0] - ab[0] * ac[2],
                ab[0] * ac[1] - ab[1] * ac[0],
            ];
            let length =
                (normal[0] * normal[0] + normal[1] * normal[1] + normal[2] * normal[2]).sqrt();
            if length <= f32::EPSILON {
                continue;
            }
            [normal[0] / length, normal[1] / length, normal[2] / length]
        };
        let rotated_normals = face
            .normals
            .map(|normals| normals.map(|value| rotate_model_direction(value, yaw, pitch)));
        let a2 = (pa.0, pa.1);
        let b2 = (pb.0, pb.1);
        let c2 = (pc.0, pc.1);
        let area = edge(a2, b2, c2);
        if area.abs() <= f32::EPSILON {
            continue;
        }
        let min_x = pa.0.min(pb.0).min(pc.0).floor().max(0.0) as i32;
        let max_x = pa.0.max(pb.0).max(pc.0).ceil().min(559.0) as i32;
        let min_y = pa.1.min(pb.1).min(pc.1).floor().max(0.0) as i32;
        let max_y = pa.1.max(pb.1).max(pc.1).ceil().min(319.0) as i32;
        for y in min_y..=max_y {
            for x in min_x..=max_x {
                let point = (x as f32 + 0.5, y as f32 + 0.5);
                let wa = edge(b2, c2, point) / area;
                let wb = edge(c2, a2, point) / area;
                let wc = edge(a2, b2, point) / area;
                if wa < -0.0001 || wb < -0.0001 || wc < -0.0001 {
                    continue;
                }
                let depth = pa.2 * wa + pb.2 * wb + pc.2 * wc;
                let zindex = y as usize * 560 + x as usize;
                if depth > zbuffer[zindex] {
                    zbuffer[zindex] = depth;
                    let pixel_normal = if let Some(normals) = rotated_normals {
                        normalize_model_direction([
                            normals[0][0] * wa + normals[1][0] * wb + normals[2][0] * wc,
                            normals[0][1] * wa + normals[1][1] * wb + normals[2][1] * wc,
                            normals[0][2] * wa + normals[1][2] * wb + normals[2][2] * wc,
                        ])
                    } else {
                        normal
                    };
                    let diffuse = (pixel_normal[0] * light[0]
                        + pixel_normal[1] * light[1]
                        + pixel_normal[2] * light[2])
                        .abs();
                    let brightness = 0.34 + diffuse * 0.66;
                    let mut base_color = face.color;
                    if let (Some(texture_index), Some(uvs)) = (face.texture, face.uvs) {
                        if let Some(texture) = model.textures.get(texture_index) {
                            let u = uvs[0][0] * wa + uvs[1][0] * wb + uvs[2][0] * wc;
                            let v = uvs[0][1] * wa + uvs[1][1] * wb + uvs[2][1] * wc;
                            let sampled = sample_shaded_texture(texture, u, v);
                            base_color = [
                                (sampled[0] as u16 * face.color[0] as u16 / 255) as u8,
                                (sampled[1] as u16 * face.color[1] as u16 / 255) as u8,
                                (sampled[2] as u16 * face.color[2] as u16 / 255) as u8,
                            ];
                        }
                    }
                    let shaded = image::Rgb([
                        (base_color[0] as f32 * brightness).clamp(0.0, 255.0) as u8,
                        (base_color[1] as f32 * brightness).clamp(0.0, 255.0) as u8,
                        (base_color[2] as f32 * brightness).clamp(0.0, 255.0) as u8,
                    ]);
                    canvas.put_pixel(x as u32, y as u32, shaded);
                    covered += 1;
                }
            }
        }
    }
    if covered == 0 {
        bail!("shaded model covered no pixels");
    }
    image::DynamicImage::ImageRgb8(canvas).save(destination)?;
    Ok(())
}

fn shaded_model_preview_thumbnail(source: &Path, destination: &Path) -> Result<()> {
    let extension = source
        .extension()
        .and_then(|extension| extension.to_str())
        .unwrap_or_default()
        .to_lowercase();
    let model = match extension.as_str() {
        "obj" => parse_obj_shaded(source)?,
        "glb" => parse_glb_shaded(source)?,
        "stl" => parse_stl_shaded(source)?,
        "ply" => parse_ply_shaded(source)?,
        "dae" => parse_dae_shaded(source)?,
        "3mf" => parse_3mf_shaded(source)?,
        "3ds" => parse_3ds_shaded(source)?,
        "fbx" => parse_fbx_shaded(source)?,
        "ifc" => parse_ifc_shaded(source)?,
        _ => bail!("no shaded parser for this model format"),
    };
    shaded_model_preview(&model, destination)
}

fn model_preview_thumbnail(source: &Path, destination: &Path) -> Result<()> {
    if shaded_model_preview_thumbnail(source, destination).is_ok() {
        return Ok(());
    }
    let extension = source
        .extension()
        .and_then(|extension| extension.to_str())
        .unwrap_or_default()
        .to_lowercase();
    let (vertices, edges) = match extension.as_str() {
        "obj" => parse_obj_wireframe(source)?,
        "glb" => parse_glb_wireframe(source)?,
        "dae" => parse_dae_wireframe(source)?,
        "fbx" => parse_fbx_wireframe(source)?,
        "ply" => parse_ply_wireframe(source)?,
        "3mf" => parse_3mf_wireframe(source)?,
        "3ds" => parse_3ds_wireframe(source)?,
        "ifc" => parse_ifc_wireframe(source)?,
        _ => parse_stl_wireframe(source)?,
    };
    if vertices.len() < 2 || edges.is_empty() {
        bail!("model has no drawable wireframe");
    }
    let mut min = [f32::INFINITY; 3];
    let mut max = [f32::NEG_INFINITY; 3];
    for vertex in &vertices {
        for axis in 0..3 {
            min[axis] = min[axis].min(vertex[axis]);
            max[axis] = max[axis].max(vertex[axis]);
        }
    }
    let center = [
        (min[0] + max[0]) / 2.0,
        (min[1] + max[1]) / 2.0,
        (min[2] + max[2]) / 2.0,
    ];
    let scale = (max[0] - min[0])
        .max(max[1] - min[1])
        .max(max[2] - min[2])
        .max(0.001);
    let yaw = 0.65_f32;
    let pitch = 0.45_f32;
    let project = |vertex: [f32; 3]| -> (i32, i32) {
        let x = (vertex[0] - center[0]) / scale;
        let y = (vertex[1] - center[1]) / scale;
        let z = (vertex[2] - center[2]) / scale;
        let xz = x * yaw.cos() + z * yaw.sin();
        let zz = -x * yaw.sin() + z * yaw.cos();
        let yz = y * pitch.cos() - zz * pitch.sin();
        ((280.0 + xz * 300.0) as i32, (160.0 - yz * 250.0) as i32)
    };
    let mut canvas = image::RgbImage::from_pixel(560, 320, image::Rgb([248, 249, 252]));
    for (a, b) in edges {
        if let (Some(va), Some(vb)) = (vertices.get(a), vertices.get(b)) {
            draw_line(
                &mut canvas,
                project(*va),
                project(*vb),
                image::Rgb([57, 117, 245]),
            );
        }
    }
    image::DynamicImage::ImageRgb8(canvas).save(destination)?;
    Ok(())
}

fn parse_obj_wireframe(source: &Path) -> Result<(Vec<[f32; 3]>, Vec<(usize, usize)>)> {
    let text = fs::read_to_string(source)?;
    let mut vertices = Vec::new();
    let mut edges = Vec::new();
    for line in text.lines() {
        let parts = line.split_whitespace().collect::<Vec<_>>();
        if parts.first() == Some(&"v") && parts.len() >= 4 {
            if let (Ok(x), Ok(y), Ok(z)) = (
                parts[1].parse::<f32>(),
                parts[2].parse::<f32>(),
                parts[3].parse::<f32>(),
            ) {
                vertices.push([x, y, z]);
            }
        } else if parts.first() == Some(&"f") && parts.len() >= 4 {
            let indexes = parts[1..]
                .iter()
                .filter_map(|part| {
                    part.split('/')
                        .next()
                        .and_then(|value| value.parse::<usize>().ok())
                        .and_then(|value| value.checked_sub(1))
                })
                .collect::<Vec<_>>();
            for window in indexes.windows(2) {
                edges.push((window[0], window[1]));
            }
            if let (Some(first), Some(last)) = (indexes.first(), indexes.last()) {
                edges.push((*last, *first));
            }
        }
    }
    Ok((vertices, edges))
}

fn parse_stl_wireframe(source: &Path) -> Result<(Vec<[f32; 3]>, Vec<(usize, usize)>)> {
    let bytes = fs::read(source)?;
    let mut vertices = Vec::new();
    let mut edges = Vec::new();
    if bytes.len() >= 84 {
        let count = u32::from_le_bytes(bytes[80..84].try_into()?) as usize;
        for triangle in 0..count.min(20_000) {
            let offset = 84 + triangle * 50;
            if offset + 50 > bytes.len() {
                break;
            }
            let base = vertices.len();
            for vertex in 0..3 {
                let start = offset + 12 + vertex * 12;
                let mut values = [0.0; 3];
                for axis in 0..3 {
                    let at = start + axis * 4;
                    values[axis] = f32::from_le_bytes(bytes[at..at + 4].try_into()?);
                }
                vertices.push(values);
            }
            edges.extend([(base, base + 1), (base + 1, base + 2), (base + 2, base)]);
        }
    } else {
        let text = String::from_utf8_lossy(&bytes);
        let mut triangle = Vec::new();
        for line in text.lines() {
            let parts = line.split_whitespace().collect::<Vec<_>>();
            if parts
                .first()
                .is_some_and(|part| part.eq_ignore_ascii_case("vertex"))
                && parts.len() >= 4
            {
                if let (Ok(x), Ok(y), Ok(z)) = (
                    parts[1].parse::<f32>(),
                    parts[2].parse::<f32>(),
                    parts[3].parse::<f32>(),
                ) {
                    vertices.push([x, y, z]);
                    triangle.push(vertices.len() - 1);
                    if triangle.len() == 3 {
                        edges.extend([
                            (triangle[0], triangle[1]),
                            (triangle[1], triangle[2]),
                            (triangle[2], triangle[0]),
                        ]);
                        triangle.clear();
                    }
                }
            }
        }
    }
    Ok((vertices, edges))
}

fn parse_ifc_wireframe(source: &Path) -> Result<(Vec<[f32; 3]>, Vec<(usize, usize)>)> {
    let text = fs::read_to_string(source)?;
    let point_pattern =
        regex::Regex::new(r"(?is)#(\d+)\s*=\s*IFCCARTESIANPOINT\s*\(\s*\(([^)]*)\)\s*\)")?;
    let mut point_map = std::collections::HashMap::new();
    for captures in point_pattern.captures_iter(&text) {
        let Some(id) = captures
            .get(1)
            .and_then(|value| value.as_str().parse::<usize>().ok())
        else {
            continue;
        };
        let values = captures
            .get(2)
            .map(|value| value.as_str())
            .unwrap_or_default()
            .split(',')
            .filter_map(|value| value.trim().parse::<f32>().ok())
            .collect::<Vec<_>>();
        if values.len() >= 3 {
            point_map.insert(id, [values[0], values[1], values[2]]);
        }
    }
    let mut point_ids = point_map.keys().copied().collect::<Vec<_>>();
    point_ids.sort_unstable();
    let indexes = point_ids
        .iter()
        .enumerate()
        .map(|(index, id)| (*id, index))
        .collect::<std::collections::HashMap<_, _>>();
    let vertices = point_ids
        .iter()
        .filter_map(|id| point_map.get(id).copied())
        .collect::<Vec<_>>();
    let loop_pattern = regex::Regex::new(r"(?is)IFCPOLYLOOP\s*\(\s*\(([^)]*)\)\s*\)")?;
    let mut edges = Vec::new();
    for captures in loop_pattern.captures_iter(&text) {
        let loop_indexes = captures
            .get(1)
            .map(|value| value.as_str())
            .unwrap_or_default()
            .split(',')
            .filter_map(|reference| {
                reference
                    .trim()
                    .trim_start_matches('#')
                    .parse::<usize>()
                    .ok()
                    .and_then(|id| indexes.get(&id).copied())
            })
            .collect::<Vec<_>>();
        for window in loop_indexes.windows(2) {
            edges.push((window[0], window[1]));
        }
        if let (Some(first), Some(last)) = (loop_indexes.first(), loop_indexes.last()) {
            edges.push((*last, *first));
        }
    }
    if vertices.len() < 2 || edges.is_empty() {
        bail!("IFC polyloop geometry is incomplete");
    }
    Ok((vertices, edges))
}

fn parse_3ds_wireframe(source: &Path) -> Result<(Vec<[f32; 3]>, Vec<(usize, usize)>)> {
    fn chunk_vertices(bytes: &[u8], start: usize, end: usize) -> Vec<[f32; 3]> {
        let mut output = Vec::new();
        if start + 2 > end {
            return output;
        }
        let count =
            u16::from_le_bytes(bytes[start..start + 2].try_into().unwrap_or_default()) as usize;
        let mut offset = start + 2;
        for _ in 0..count {
            if offset + 12 > end {
                break;
            }
            let mut vertex = [0.0; 3];
            for axis in 0..3 {
                let at = offset + axis * 4;
                vertex[axis] = f32::from_le_bytes(bytes[at..at + 4].try_into().unwrap_or_default());
            }
            output.push(vertex);
            offset += 12;
        }
        output
    }

    fn chunk_faces(bytes: &[u8], start: usize, end: usize) -> Vec<[usize; 3]> {
        let mut output = Vec::new();
        if start + 2 > end {
            return output;
        }
        let count =
            u16::from_le_bytes(bytes[start..start + 2].try_into().unwrap_or_default()) as usize;
        let mut offset = start + 2;
        for _ in 0..count {
            if offset + 8 > end {
                break;
            }
            let face = [
                u16::from_le_bytes(bytes[offset..offset + 2].try_into().unwrap_or_default())
                    as usize,
                u16::from_le_bytes(bytes[offset + 2..offset + 4].try_into().unwrap_or_default())
                    as usize,
                u16::from_le_bytes(bytes[offset + 4..offset + 6].try_into().unwrap_or_default())
                    as usize,
            ];
            output.push(face);
            offset += 8;
        }
        output
    }

    fn scan(
        bytes: &[u8],
        start: usize,
        end: usize,
        vertices: &mut Vec<[f32; 3]>,
        edges: &mut Vec<(usize, usize)>,
    ) {
        let mut offset = start;
        while offset + 6 <= end {
            let id = u16::from_le_bytes(bytes[offset..offset + 2].try_into().unwrap_or_default());
            let length =
                u32::from_le_bytes(bytes[offset + 2..offset + 6].try_into().unwrap_or_default())
                    as usize;
            if length < 6 || offset + length > end {
                break;
            }
            let content_start = offset + 6;
            let content_end = offset + length;
            if id == 0x4100 {
                let mut local_vertices = Vec::new();
                let mut local_faces = Vec::new();
                let mut child = content_start;
                while child + 6 <= content_end {
                    let child_id =
                        u16::from_le_bytes(bytes[child..child + 2].try_into().unwrap_or_default());
                    let child_length = u32::from_le_bytes(
                        bytes[child + 2..child + 6].try_into().unwrap_or_default(),
                    ) as usize;
                    if child_length < 6 || child + child_length > content_end {
                        break;
                    }
                    if child_id == 0x4110 {
                        local_vertices = chunk_vertices(bytes, child + 6, child + child_length);
                    } else if child_id == 0x4120 {
                        local_faces = chunk_faces(bytes, child + 6, child + child_length);
                    }
                    child += child_length;
                }
                let base = vertices.len();
                vertices.extend(local_vertices);
                for face in local_faces {
                    let [a, b, c] = face;
                    edges.extend([
                        (a + base, b + base),
                        (b + base, c + base),
                        (c + base, a + base),
                    ]);
                }
            } else {
                let nested_start = if id == 0x4000 {
                    bytes[content_start..content_end]
                        .iter()
                        .position(|byte| *byte == 0)
                        .map(|position| content_start + position + 1)
                        .unwrap_or(content_end)
                } else {
                    content_start
                };
                scan(bytes, nested_start, content_end, vertices, edges);
            }
            offset += length;
        }
    }

    let bytes = fs::read(source)?;
    let mut vertices = Vec::new();
    let mut edges = Vec::new();
    scan(&bytes, 0, bytes.len(), &mut vertices, &mut edges);
    if vertices.len() < 2 || edges.is_empty() {
        bail!("3DS mesh is incomplete");
    }
    Ok((vertices, edges))
}

fn parse_3mf_wireframe(source: &Path) -> Result<(Vec<[f32; 3]>, Vec<(usize, usize)>)> {
    let file = fs::File::open(source)?;
    let mut archive = zip::ZipArchive::new(file)?;
    let mut model_name = None;
    for index in 0..archive.len() {
        let name = archive.by_index(index)?.name().to_string();
        if name.ends_with(".model") {
            model_name = Some(name);
            break;
        }
    }
    let model_name = model_name.ok_or_else(|| anyhow::anyhow!("3MF model XML not found"))?;
    let mut xml = String::new();
    std::io::Read::read_to_string(&mut archive.by_name(&model_name)?, &mut xml)?;
    let vertex_pattern = regex::Regex::new(
        r##"<vertex[^>]+x=["']([^"']+)["'][^>]+y=["']([^"']+)["'][^>]+z=["']([^"']+)["'][^>]*/?>"##,
    )?;
    let vertices = vertex_pattern
        .captures_iter(&xml)
        .filter_map(|captures| {
            Some([
                captures.get(1)?.as_str().parse::<f32>().ok()?,
                captures.get(2)?.as_str().parse::<f32>().ok()?,
                captures.get(3)?.as_str().parse::<f32>().ok()?,
            ])
        })
        .collect::<Vec<_>>();
    let triangle_pattern = regex::Regex::new(
        r##"<triangle[^>]+v1=["'](\d+)["'][^>]+v2=["'](\d+)["'][^>]+v3=["'](\d+)["'][^>]*/?>"##,
    )?;
    let mut edges = Vec::new();
    for captures in triangle_pattern.captures_iter(&xml) {
        let triangle = [
            captures
                .get(1)
                .and_then(|value| value.as_str().parse::<usize>().ok()),
            captures
                .get(2)
                .and_then(|value| value.as_str().parse::<usize>().ok()),
            captures
                .get(3)
                .and_then(|value| value.as_str().parse::<usize>().ok()),
        ];
        if let [Some(a), Some(b), Some(c)] = triangle {
            edges.extend([(a, b), (b, c), (c, a)]);
        }
    }
    if vertices.len() < 2 || edges.is_empty() {
        bail!("3MF mesh is incomplete");
    }
    Ok((vertices, edges))
}

fn parse_ply_wireframe(source: &Path) -> Result<(Vec<[f32; 3]>, Vec<(usize, usize)>)> {
    let text = fs::read_to_string(source)?;
    let mut lines = text.lines();
    let mut vertex_count = 0_usize;
    let mut face_count = 0_usize;
    for line in &mut lines {
        if line == "end_header" {
            break;
        }
        let parts = line.split_whitespace().collect::<Vec<_>>();
        if parts.len() == 3 && parts[0] == "element" && parts[1] == "vertex" {
            vertex_count = parts[2].parse().unwrap_or(0);
        }
        if parts.len() == 3 && parts[0] == "element" && parts[1] == "face" {
            face_count = parts[2].parse().unwrap_or(0);
        }
    }
    if vertex_count == 0 {
        bail!("PLY vertex count missing");
    }
    let mut vertices = Vec::new();
    for _ in 0..vertex_count {
        let Some(line) = lines.next() else {
            bail!("PLY vertices truncated");
        };
        let values = line
            .split_whitespace()
            .filter_map(|value| value.parse::<f32>().ok())
            .collect::<Vec<_>>();
        if values.len() < 3 {
            bail!("PLY vertex is incomplete");
        }
        vertices.push([values[0], values[1], values[2]]);
    }
    let mut edges = Vec::new();
    for _ in 0..face_count {
        let Some(line) = lines.next() else {
            break;
        };
        let values = line
            .split_whitespace()
            .filter_map(|value| value.parse::<usize>().ok())
            .collect::<Vec<_>>();
        let Some(count) = values.first().copied() else {
            continue;
        };
        let indexes = values
            .iter()
            .skip(1)
            .take(count)
            .copied()
            .collect::<Vec<_>>();
        for window in indexes.windows(2) {
            edges.push((window[0], window[1]));
        }
        if let (Some(first), Some(last)) = (indexes.first(), indexes.last()) {
            edges.push((*last, *first));
        }
    }
    Ok((vertices, edges))
}

fn binary_fbx_null_record(bytes: &[u8], offset: usize, width: usize) -> bool {
    bytes
        .get(offset..offset + width)
        .is_some_and(|record| record.iter().all(|byte| *byte == 0))
}

fn binary_fbx_u32(bytes: &[u8], offset: &mut usize) -> Result<u32> {
    let end = *offset + 4;
    let value = u32::from_le_bytes(
        bytes
            .get(*offset..end)
            .context("truncated FBX u32")?
            .try_into()?,
    );
    *offset = end;
    Ok(value)
}

fn binary_fbx_u64(bytes: &[u8], offset: &mut usize) -> Result<u64> {
    let end = *offset + 8;
    let value = u64::from_le_bytes(
        bytes
            .get(*offset..end)
            .context("truncated FBX u64")?
            .try_into()?,
    );
    *offset = end;
    Ok(value)
}

fn binary_fbx_array_payload<'a>(
    bytes: &'a [u8],
    offset: &mut usize,
    element_size: usize,
) -> Result<(usize, Vec<u8>)> {
    let count = binary_fbx_u32(bytes, offset)? as usize;
    let encoding = binary_fbx_u32(bytes, offset)?;
    let compressed_length = binary_fbx_u32(bytes, offset)? as usize;
    let end = *offset + compressed_length;
    let compressed = bytes
        .get(*offset..end)
        .context("truncated FBX array payload")?;
    *offset = end;
    let payload = if encoding == 1 {
        let mut decoded = Vec::with_capacity(count * element_size);
        std::io::Read::read_to_end(
            &mut flate2::read::ZlibDecoder::new(compressed),
            &mut decoded,
        )?;
        decoded
    } else {
        compressed.to_vec()
    };
    if payload.len() < count * element_size {
        bail!("truncated decoded FBX array payload");
    }
    Ok((count, payload))
}

fn binary_fbx_property(bytes: &[u8], offset: &mut usize) -> Result<FbxProperty> {
    let kind = *bytes.get(*offset).context("truncated FBX property")?;
    *offset += 1;
    match kind {
        b'Y' | b'C' => {
            *offset += if kind == b'Y' { 2 } else { 1 };
            Ok(FbxProperty::Other)
        }
        b'I' => {
            *offset += 4;
            Ok(FbxProperty::Other)
        }
        b'F' => {
            *offset += 4;
            Ok(FbxProperty::Other)
        }
        b'D' => {
            *offset += 8;
            Ok(FbxProperty::Other)
        }
        b'L' => {
            *offset += 8;
            Ok(FbxProperty::Other)
        }
        b'S' | b'R' => {
            let length = binary_fbx_u32(bytes, offset)? as usize;
            *offset += length;
            Ok(FbxProperty::Other)
        }
        b'i' | b'l' | b'f' | b'd' | b'b' => {
            let element_size = match kind {
                b'i' | b'f' => 4,
                b'l' | b'd' => 8,
                _ => 1,
            };
            let (count, payload) = binary_fbx_array_payload(bytes, offset, element_size)?;
            Ok(match kind {
                b'i' => FbxProperty::I32Array(
                    payload
                        .chunks_exact(4)
                        .take(count)
                        .map(|chunk| i32::from_le_bytes(chunk.try_into().unwrap_or_default()))
                        .collect(),
                ),
                b'l' => FbxProperty::I64Array(
                    payload
                        .chunks_exact(8)
                        .take(count)
                        .map(|chunk| i64::from_le_bytes(chunk.try_into().unwrap_or_default()))
                        .collect(),
                ),
                b'f' => FbxProperty::F32Array(
                    payload
                        .chunks_exact(4)
                        .take(count)
                        .map(|chunk| f32::from_le_bytes(chunk.try_into().unwrap_or_default()))
                        .collect(),
                ),
                b'd' => FbxProperty::F64Array(
                    payload
                        .chunks_exact(8)
                        .take(count)
                        .map(|chunk| f64::from_le_bytes(chunk.try_into().unwrap_or_default()))
                        .collect(),
                ),
                _ => FbxProperty::Other,
            })
        }
        _ => bail!("unsupported FBX property type {}", kind as char),
    }
}

fn binary_fbx_node(bytes: &[u8], offset: &mut usize, wide: bool) -> Result<Option<BinaryFbxNode>> {
    let null_width = if wide { 25 } else { 13 };
    if binary_fbx_null_record(bytes, *offset, null_width) {
        return Ok(None);
    }
    let (end, property_count, property_length) = if wide {
        (
            binary_fbx_u64(bytes, offset)? as usize,
            binary_fbx_u64(bytes, offset)? as usize,
            binary_fbx_u64(bytes, offset)? as usize,
        )
    } else {
        (
            binary_fbx_u32(bytes, offset)? as usize,
            binary_fbx_u32(bytes, offset)? as usize,
            binary_fbx_u32(bytes, offset)? as usize,
        )
    };
    let name_length = *bytes.get(*offset).context("truncated FBX node name")? as usize;
    *offset += 1;
    let name = String::from_utf8_lossy(
        bytes
            .get(*offset..*offset + name_length)
            .context("truncated FBX node name")?,
    )
    .to_string();
    *offset += name_length;
    let properties_end = *offset + property_length;
    let mut properties = Vec::new();
    for _ in 0..property_count {
        if *offset >= properties_end {
            break;
        }
        properties.push(binary_fbx_property(bytes, offset)?);
    }
    *offset = properties_end;
    let mut children = Vec::new();
    while *offset < end {
        if binary_fbx_null_record(bytes, *offset, null_width) {
            *offset += null_width;
            break;
        }
        let Some(child) = binary_fbx_node(bytes, offset, wide)? else {
            break;
        };
        children.push(child);
    }
    *offset = end.min(bytes.len());
    Ok(Some(BinaryFbxNode {
        name,
        properties,
        children,
    }))
}

fn binary_fbx_positions(node: &BinaryFbxNode) -> Option<Vec<f64>> {
    let property = node.properties.first()?;
    match property {
        FbxProperty::F32Array(values) => Some(values.iter().map(|value| *value as f64).collect()),
        FbxProperty::F64Array(values) => Some(values.clone()),
        _ => None,
    }
}

fn binary_fbx_indices(node: &BinaryFbxNode) -> Option<Vec<isize>> {
    let property = node.properties.first()?;
    match property {
        FbxProperty::I32Array(values) => Some(values.iter().map(|value| *value as isize).collect()),
        FbxProperty::I64Array(values) => Some(values.iter().map(|value| *value as isize).collect()),
        _ => None,
    }
}

fn collect_binary_fbx_geometry(
    nodes: &[BinaryFbxNode],
    vertices: &mut Vec<[f32; 3]>,
    edges: &mut Vec<(usize, usize)>,
) {
    for node in nodes {
        if node.name == "Geometry" {
            let positions = node
                .children
                .iter()
                .find(|child| child.name == "Vertices")
                .and_then(binary_fbx_positions);
            let indices = node
                .children
                .iter()
                .find(|child| child.name == "PolygonVertexIndex")
                .and_then(binary_fbx_indices);
            if let (Some(positions), Some(indices)) = (positions, indices) {
                let base = vertices.len();
                vertices.extend(
                    positions
                        .chunks_exact(3)
                        .map(|chunk| [chunk[0] as f32, chunk[1] as f32, chunk[2] as f32]),
                );
                let mut polygon = Vec::new();
                for raw in indices {
                    let end = raw < 0;
                    let index = if end { !raw } else { raw } as usize + base;
                    polygon.push(index);
                    if end {
                        for window in polygon.windows(2) {
                            edges.push((window[0], window[1]));
                        }
                        if let (Some(first), Some(last)) = (polygon.first(), polygon.last()) {
                            edges.push((*last, *first));
                        }
                        polygon.clear();
                    }
                }
            }
        }
        collect_binary_fbx_geometry(&node.children, vertices, edges);
    }
}

fn parse_binary_fbx_wireframe(bytes: &[u8]) -> Result<(Vec<[f32; 3]>, Vec<(usize, usize)>)> {
    if bytes.len() < 27 || !bytes.starts_with(b"Kaydara FBX Binary") {
        bail!("invalid binary FBX header");
    }
    let version = u32::from_le_bytes(bytes[23..27].try_into()?);
    let wide = version >= 7500;
    let null_width = if wide { 25 } else { 13 };
    let mut offset = 27;
    let mut nodes = Vec::new();
    while offset + null_width <= bytes.len() {
        if binary_fbx_null_record(bytes, offset, null_width) {
            break;
        }
        let Some(node) = binary_fbx_node(bytes, &mut offset, wide)? else {
            break;
        };
        nodes.push(node);
    }
    let mut vertices = Vec::new();
    let mut edges = Vec::new();
    collect_binary_fbx_geometry(&nodes, &mut vertices, &mut edges);
    if vertices.len() < 2 || edges.is_empty() {
        bail!("binary FBX mesh is incomplete");
    }
    Ok((vertices, edges))
}

#[derive(Debug)]
enum FbxProperty {
    I32Array(Vec<i32>),
    I64Array(Vec<i64>),
    F32Array(Vec<f32>),
    F64Array(Vec<f64>),
    Other,
}

#[derive(Debug)]
struct BinaryFbxNode {
    name: String,
    properties: Vec<FbxProperty>,
    children: Vec<BinaryFbxNode>,
}

fn parse_fbx_wireframe(source: &Path) -> Result<(Vec<[f32; 3]>, Vec<(usize, usize)>)> {
    let bytes = fs::read(source)?;
    if bytes.starts_with(b"Kaydara FBX Binary") {
        return parse_binary_fbx_wireframe(&bytes);
    }
    let text = String::from_utf8(bytes).context("FBX is neither binary nor valid ASCII")?;
    let array = |name: &str| -> Result<Vec<f64>> {
        let pattern = format!(r"(?s){name}\s*:\s*\*?\d*\s*\{{\s*a:\s*(.*?)\}}");
        let body = regex::Regex::new(&pattern)?
            .captures(&text)
            .and_then(|captures| captures.get(1))
            .ok_or_else(|| anyhow::anyhow!("ASCII FBX {name} array not found"))?
            .as_str();
        Ok(body
            .split(',')
            .filter_map(|value| value.trim().parse::<f64>().ok())
            .collect())
    };
    let positions = array("Vertices")?;
    let vertices = positions
        .chunks_exact(3)
        .map(|chunk| [chunk[0] as f32, chunk[1] as f32, chunk[2] as f32])
        .collect::<Vec<_>>();
    let indices = array("PolygonVertexIndex")?
        .into_iter()
        .map(|index| index as isize)
        .collect::<Vec<_>>();
    if vertices.len() < 2 || indices.len() < 2 {
        bail!("ASCII FBX geometry is incomplete");
    }
    let mut edges = Vec::new();
    let mut polygon = Vec::new();
    for raw in indices {
        let end = raw < 0;
        let index = if end { !raw } else { raw } as usize;
        polygon.push(index);
        if end {
            for window in polygon.windows(2) {
                edges.push((window[0], window[1]));
            }
            if let (Some(first), Some(last)) = (polygon.first(), polygon.last()) {
                edges.push((*last, *first));
            }
            polygon.clear();
        }
    }
    Ok((vertices, edges))
}

fn parse_dae_wireframe(source: &Path) -> Result<(Vec<[f32; 3]>, Vec<(usize, usize)>)> {
    let text = fs::read_to_string(source)?;
    let source_block = regex::Regex::new(
        r##"(?s)<source[^>]+id=["'][^"']*(?:position|positions)[^"']*["'][^>]*>.*?</source>"##,
    )?
    .find(&text)
    .map(|capture| capture.as_str())
    .unwrap_or(&text);
    let float_array = regex::Regex::new(r"(?s)<float_array[^>]*>(.*?)</float_array>")?
        .captures(source_block)
        .and_then(|captures| captures.get(1))
        .ok_or_else(|| anyhow::anyhow!("COLLADA positions not found"))?
        .as_str();
    let numbers = float_array
        .split_whitespace()
        .filter_map(|value| value.parse::<f32>().ok())
        .collect::<Vec<_>>();
    if numbers.len() < 6 {
        bail!("COLLADA positions are incomplete");
    }
    let vertices = numbers
        .chunks_exact(3)
        .map(|chunk| [chunk[0], chunk[1], chunk[2]])
        .collect::<Vec<_>>();
    let primitive = regex::Regex::new(
        r"(?s)<(?:triangles|polylist|polygons)[^>]*>(.*?)</(?:triangles|polylist|polygons)>",
    )?
    .captures(&text)
    .and_then(|captures| captures.get(1))
    .map(|capture| capture.as_str())
    .unwrap_or_default();
    let stride = regex::Regex::new(r#"offset=["'](\d+)["']"#)?
        .captures_iter(primitive)
        .filter_map(|captures| captures.get(1)?.as_str().parse::<usize>().ok())
        .max()
        .unwrap_or(0)
        + 1;
    let indices_text = regex::Regex::new(r"(?s)<p[^>]*>(.*?)</p>")?
        .captures(primitive)
        .and_then(|captures| captures.get(1))
        .map(|capture| capture.as_str())
        .unwrap_or_default();
    let indices = indices_text
        .split_whitespace()
        .filter_map(|value| value.parse::<usize>().ok())
        .collect::<Vec<_>>();
    let vertex_indices = if indices.is_empty() {
        (0..vertices.len()).collect::<Vec<_>>()
    } else {
        indices
            .chunks_exact(stride)
            .filter_map(|chunk| chunk.first().copied())
            .collect::<Vec<_>>()
    };
    let mut edges = Vec::new();
    for triangle in vertex_indices.chunks(3) {
        if triangle.len() == 3 {
            edges.extend([
                (triangle[0], triangle[1]),
                (triangle[1], triangle[2]),
                (triangle[2], triangle[0]),
            ]);
        }
    }
    if edges.is_empty() && vertex_indices.len() > 1 {
        for window in vertex_indices.windows(2) {
            edges.push((window[0], window[1]));
        }
    }
    Ok((vertices, edges))
}

fn parse_glb_wireframe(source: &Path) -> Result<(Vec<[f32; 3]>, Vec<(usize, usize)>)> {
    let bytes = fs::read(source)?;
    if bytes.len() < 20 || &bytes[0..4] != b"glTF" {
        bail!("invalid GLB header");
    }
    let json_length = u32::from_le_bytes(bytes[12..16].try_into()?) as usize;
    if &bytes[16..20] != b"JSON" || 20 + json_length + 8 > bytes.len() {
        bail!("invalid GLB JSON chunk");
    }
    let json_bytes = &bytes[20..20 + json_length];
    let json_length_trimmed = json_bytes
        .iter()
        .rposition(|byte| *byte != 0)
        .map(|index| index + 1)
        .unwrap_or_default();
    let json: Value = serde_json::from_slice(&json_bytes[..json_length_trimmed])?;
    let mut offset = 20 + json_length;
    let bin_length = u32::from_le_bytes(bytes[offset..offset + 4].try_into()?) as usize;
    if &bytes[offset + 4..offset + 8] != b"BIN\0" {
        bail!("invalid GLB binary chunk");
    }
    offset += 8;
    let end = (offset + bin_length).min(bytes.len());
    let bin = &bytes[offset..end];
    let primitive = json
        .get("meshes")
        .and_then(Value::as_array)
        .and_then(|meshes| meshes.first())
        .and_then(|mesh| mesh.get("primitives"))
        .and_then(Value::as_array)
        .and_then(|primitives| primitives.first())
        .ok_or_else(|| anyhow::anyhow!("GLB has no mesh primitive"))?;
    let position_index = primitive
        .get("attributes")
        .and_then(|attributes| attributes.get("POSITION"))
        .and_then(Value::as_u64)
        .ok_or_else(|| anyhow::anyhow!("GLB mesh has no positions"))?;
    let positions = glb_vec3_accessor(&json, bin, position_index as usize)?;
    let mut edges = std::collections::HashSet::new();
    if let Some(indices_index) = primitive.get("indices").and_then(Value::as_u64) {
        let indices = glb_index_accessor(&json, bin, indices_index as usize)?;
        for triangle in indices.chunks(3).take(60_000) {
            if triangle.len() == 3 {
                for (a, b) in [
                    (triangle[0], triangle[1]),
                    (triangle[1], triangle[2]),
                    (triangle[2], triangle[0]),
                ] {
                    if a < positions.len() && b < positions.len() {
                        edges.insert((a.min(b), a.max(b)));
                    }
                }
            }
        }
    } else {
        for triangle in positions.chunks(3).take(60_000) {
            if triangle.len() == 3 {
                let base = triangle.as_ptr() as usize;
                let _ = base;
                let start = positions
                    .iter()
                    .position(|vertex| std::ptr::eq(vertex, &triangle[0]))
                    .unwrap_or(0);
                for (a, b) in [
                    (start, start + 1),
                    (start + 1, start + 2),
                    (start + 2, start),
                ] {
                    edges.insert((a.min(b), a.max(b)));
                }
            }
        }
    }
    Ok((positions, edges.into_iter().collect()))
}

fn glb_buffer_view_slice<'a>(
    json: &Value,
    bin: &'a [u8],
    accessor_index: usize,
    component_size: usize,
    components: usize,
) -> Result<(usize, usize, usize, usize)> {
    let accessor = json
        .get("accessors")
        .and_then(Value::as_array)
        .and_then(|accessors| accessors.get(accessor_index))
        .ok_or_else(|| anyhow::anyhow!("GLB accessor missing"))?;
    let count = accessor
        .get("count")
        .and_then(Value::as_u64)
        .unwrap_or_default() as usize;
    let view_index = accessor
        .get("bufferView")
        .and_then(Value::as_u64)
        .ok_or_else(|| anyhow::anyhow!("GLB bufferView missing"))? as usize;
    let view = json
        .get("bufferViews")
        .and_then(Value::as_array)
        .and_then(|views| views.get(view_index))
        .ok_or_else(|| anyhow::anyhow!("GLB bufferView missing"))?;
    let base = view.get("byteOffset").and_then(Value::as_u64).unwrap_or(0) as usize
        + accessor
            .get("byteOffset")
            .and_then(Value::as_u64)
            .unwrap_or(0) as usize;
    let stride = view
        .get("byteStride")
        .and_then(Value::as_u64)
        .unwrap_or((component_size * components) as u64) as usize;
    if base >= bin.len() {
        bail!("GLB accessor outside binary buffer");
    }
    Ok((base, stride, count, component_size * components))
}

fn glb_vec2_accessor(json: &Value, bin: &[u8], accessor_index: usize) -> Result<Vec<[f32; 2]>> {
    let accessor = json
        .get("accessors")
        .and_then(Value::as_array)
        .and_then(|accessors| accessors.get(accessor_index))
        .ok_or_else(|| anyhow::anyhow!("GLB accessor missing"))?;
    if accessor.get("type").and_then(Value::as_str) != Some("VEC2") {
        bail!("only VEC2 GLB texture coordinates are supported");
    }
    let component_type = accessor
        .get("componentType")
        .and_then(Value::as_u64)
        .unwrap_or_default();
    let component_size = match component_type {
        5121 => 1,
        5123 => 2,
        5126 => 4,
        _ => bail!("unsupported GLB texture coordinate component type"),
    };
    let normalized = accessor
        .get("normalized")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let (base, stride, count, _) =
        glb_buffer_view_slice(json, bin, accessor_index, component_size, 2)?;
    let mut coordinates = Vec::new();
    for index in 0..count.min(100_000) {
        let at = base + index * stride;
        if at + component_size * 2 > bin.len() {
            break;
        }
        let component = |offset: usize| -> Result<f32> {
            let at = at + offset * component_size;
            Ok(match component_type {
                5121 => {
                    let value = bin[at] as f32;
                    if normalized { value / 255.0 } else { value }
                }
                5123 => {
                    let value = u16::from_le_bytes(bin[at..at + 2].try_into()?) as f32;
                    if normalized { value / 65535.0 } else { value }
                }
                _ => f32::from_le_bytes(bin[at..at + 4].try_into()?),
            })
        };
        coordinates.push([component(0)?, component(1)?]);
    }
    Ok(coordinates)
}

fn glb_vec3_accessor(json: &Value, bin: &[u8], accessor_index: usize) -> Result<Vec<[f32; 3]>> {
    let accessor = json
        .get("accessors")
        .and_then(Value::as_array)
        .and_then(|accessors| accessors.get(accessor_index))
        .ok_or_else(|| anyhow::anyhow!("GLB accessor missing"))?;
    if accessor.get("componentType").and_then(Value::as_u64) != Some(5126)
        || accessor.get("type").and_then(Value::as_str) != Some("VEC3")
    {
        bail!("only float VEC3 GLB positions are supported");
    }
    let (base, stride, count, _) = glb_buffer_view_slice(json, bin, accessor_index, 4, 3)?;
    let mut vertices = Vec::new();
    for index in 0..count.min(100_000) {
        let at = base + index * stride;
        if at + 12 > bin.len() {
            break;
        }
        vertices.push([
            f32::from_le_bytes(bin[at..at + 4].try_into()?),
            f32::from_le_bytes(bin[at + 4..at + 8].try_into()?),
            f32::from_le_bytes(bin[at + 8..at + 12].try_into()?),
        ]);
    }
    Ok(vertices)
}

fn glb_index_accessor(json: &Value, bin: &[u8], accessor_index: usize) -> Result<Vec<usize>> {
    let accessor = json
        .get("accessors")
        .and_then(Value::as_array)
        .and_then(|accessors| accessors.get(accessor_index))
        .ok_or_else(|| anyhow::anyhow!("GLB accessor missing"))?;
    let component_type = accessor
        .get("componentType")
        .and_then(Value::as_u64)
        .unwrap_or_default();
    let component_size = match component_type {
        5121 => 1,
        5123 => 2,
        5125 => 4,
        _ => bail!("unsupported GLB index component type"),
    };
    let (base, stride, count, _) =
        glb_buffer_view_slice(json, bin, accessor_index, component_size, 1)?;
    let mut indices = Vec::new();
    for index in 0..count.min(300_000) {
        let at = base + index * stride;
        if at + component_size > bin.len() {
            break;
        }
        let value = match component_size {
            1 => bin[at] as usize,
            2 => u16::from_le_bytes(bin[at..at + 2].try_into()?) as usize,
            _ => u32::from_le_bytes(bin[at..at + 4].try_into()?) as usize,
        };
        indices.push(value);
    }
    Ok(indices)
}

fn draw_line(image: &mut image::RgbImage, from: (i32, i32), to: (i32, i32), color: image::Rgb<u8>) {
    let (mut x0, mut y0) = from;
    let (x1, y1) = to;
    let dx = (x1 - x0).abs();
    let sx = if x0 < x1 { 1 } else { -1 };
    let dy = -(y1 - y0).abs();
    let sy = if y0 < y1 { 1 } else { -1 };
    let mut error = dx + dy;
    loop {
        if x0 >= 0 && y0 >= 0 && x0 < image.width() as i32 && y0 < image.height() as i32 {
            image.put_pixel(x0 as u32, y0 as u32, color);
        }
        if x0 == x1 && y0 == y1 {
            break;
        }
        let doubled = 2 * error;
        if doubled >= dy {
            error += dy;
            x0 += sx;
        }
        if doubled <= dx {
            error += dx;
            y0 += sy;
        }
    }
}

fn office_preview_thumbnail(source: &Path, destination: &Path) -> Result<()> {
    let file = fs::File::open(source)?;
    let mut archive = zip::ZipArchive::new(file)?;
    let mut names = Vec::new();
    for index in 0..archive.len() {
        if let Ok(file) = archive.by_index(index) {
            names.push(file.name().to_string());
        }
    }
    let mut candidates = names
        .iter()
        .filter(|name| {
            let lower = name.to_lowercase();
            lower.starts_with("docprops/thumbnail")
                && matches!(lower.rsplit('.').next(), Some("png" | "jpg" | "jpeg"))
        })
        .cloned()
        .collect::<Vec<_>>();
    if candidates.is_empty() {
        candidates = names
            .iter()
            .filter(|name| {
                let lower = name.to_lowercase();
                (lower.contains("/media/")
                    || lower.starts_with("word/media/")
                    || lower.starts_with("ppt/media/")
                    || lower.starts_with("xl/media/"))
                    && matches!(
                        lower.rsplit('.').next(),
                        Some("png" | "jpg" | "jpeg" | "gif" | "bmp" | "webp")
                    )
            })
            .cloned()
            .collect();
    }
    if let Some(name) = candidates.first().cloned() {
        let mut bytes = Vec::new();
        std::io::Read::read_to_end(&mut archive.by_name(&name)?, &mut bytes)?;
        if let Ok(image) = image::load_from_memory(&bytes) {
            image.thumbnail(560, 560).save(destination)?;
            return Ok(());
        }
    }
    let text = office_package_text(source, &mut archive)?;
    let temp = std::env::temp_dir().join(format!("aerie-office-text-{}.txt", Uuid::new_v4()));
    fs::write(&temp, text)?;
    let result = text_preview_thumbnail(&temp, destination);
    let _ = fs::remove_file(temp);
    result
}

fn office_package_text(source: &Path, archive: &mut zip::ZipArchive<fs::File>) -> Result<String> {
    let extension = source
        .extension()
        .and_then(|extension| extension.to_str())
        .unwrap_or_default()
        .to_lowercase();
    let mut names = Vec::new();
    for index in 0..archive.len() {
        if let Ok(file) = archive.by_index(index) {
            names.push(file.name().to_string());
        }
    }
    let wanted = match extension.as_str() {
        "docx" => vec!["word/document.xml".to_string()],
        "xlsx" => {
            let mut sheets = names
                .iter()
                .filter(|name| name.starts_with("xl/worksheets/") && name.ends_with(".xml"))
                .cloned()
                .collect::<Vec<_>>();
            sheets.sort();
            let mut result = vec!["xl/sharedStrings.xml".to_string()];
            result.extend(sheets.into_iter().take(3));
            result
        }
        "pptx" | "potx" => {
            let mut slides = names
                .iter()
                .filter(|name| name.starts_with("ppt/slides/slide") && name.ends_with(".xml"))
                .cloned()
                .collect::<Vec<_>>();
            slides.sort();
            slides.into_iter().take(4).collect()
        }
        _ => Vec::new(),
    };
    let mut text = String::new();
    for name in wanted {
        if !names.contains(&name) {
            continue;
        }
        let mut xml = String::new();
        if std::io::Read::read_to_string(&mut archive.by_name(&name)?, &mut xml).is_ok() {
            let extracted = xml_document_text(&xml, extension.as_str());
            if !extracted.trim().is_empty() {
                text.push_str(&extracted);
                text.push('\n');
            }
        }
    }
    let text = text
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .take(80)
        .collect::<Vec<_>>()
        .join("\n");
    if text.is_empty() {
        bail!("office package has no embedded preview image or extractable text")
    }
    Ok(text)
}

fn xml_document_text(xml: &str, extension: &str) -> String {
    let mut xml = xml.to_string();
    match extension {
        "docx" => {
            xml = xml.replace("</w:p>", "\n");
        }
        "xlsx" => {
            xml = xml.replace("</si>", "\n").replace("</row>", "\n");
        }
        "pptx" => {
            xml = xml.replace("</a:p>", "\n");
        }
        _ => {}
    }
    let without_tags = regex::Regex::new(r"<[^>]+>")
        .map(|pattern| pattern.replace_all(&xml, "").to_string())
        .unwrap_or(xml);
    without_tags
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&amp;", "&")
        .lines()
        .map(|line| line.split_whitespace().collect::<Vec<_>>().join(" "))
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

fn legacy_office_preview_thumbnail(source: &Path, destination: &Path) -> Result<()> {
    let program = match source
        .extension()
        .and_then(|extension| extension.to_str())
        .unwrap_or_default()
        .to_lowercase()
        .as_str()
    {
        "doc" => "catdoc",
        "xls" => "xls2csv",
        "ppt" => "catppt",
        _ => bail!("unsupported legacy office format"),
    };
    let output = std::process::Command::new(program).arg(source).output()?;
    let text = String::from_utf8_lossy(&output.stdout)
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .take(90)
        .collect::<Vec<_>>()
        .join("\n");
    if !output.status.success() || text.trim().is_empty() {
        bail!("{program} could not extract legacy office text");
    }
    let temp = std::env::temp_dir().join(format!("aerie-office-text-{}.txt", Uuid::new_v4()));
    fs::write(&temp, text)?;
    let result = text_preview_thumbnail(&temp, destination);
    let _ = fs::remove_file(temp);
    result
}

fn text_preview_thumbnail(source: &Path, destination: &Path) -> Result<()> {
    let text = fs::read_to_string(source).unwrap_or_else(|_| "Document".to_string());
    let excerpt = text
        .chars()
        .take(1400)
        .collect::<String>()
        .replace('%', "％");
    let status = std::process::Command::new("convert")
        .args([
            "-size",
            "560x320",
            "xc:#f8f9fc",
            "-font",
            "DejaVu-Sans",
            "-pointsize",
            "22",
            "-fill",
            "#343842",
            "-gravity",
            "NorthWest",
        ])
        .arg(format!("caption:{excerpt}"))
        .args(["-flatten", "-bordercolor", "#f8f9fc", "-border", "28"])
        .arg(destination)
        .status()?;
    if status.success() && destination.exists() {
        Ok(())
    } else {
        bail!("ImageMagick could not create a text preview")
    }
}

fn imagemagick_thumbnail(source: &Path, destination: &Path) -> Result<()> {
    let status = std::process::Command::new("convert")
        .arg(source)
        .args(["-resize", "560x560"])
        .arg(destination)
        .status()?;
    if status.success() && destination.exists() {
        Ok(())
    } else {
        bail!("ImageMagick could not create an image preview")
    }
}

fn imagemagick_dimensions(source: &Path) -> Option<(u32, u32)> {
    let output = std::process::Command::new("identify")
        .args(["-format", "%w %h"])
        .arg(source)
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&output.stdout);
    let mut parts = text.split_whitespace();
    Some((parts.next()?.parse().ok()?, parts.next()?.parse().ok()?))
}

fn is_video_extension(extension: &str) -> bool {
    matches!(
        extension,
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

pub(crate) fn duration_from_ffprobe(source: &Path) -> Option<f64> {
    let output = std::process::Command::new("ffprobe")
        .args([
            "-v",
            "error",
            "-show_entries",
            "format=duration",
            "-of",
            "default=noprint_wrappers=1:nokey=1",
        ])
        .arg(source)
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    String::from_utf8_lossy(&output.stdout)
        .trim()
        .parse::<f64>()
        .ok()
        .filter(|duration| duration.is_finite() && *duration > 0.0)
}

#[derive(Default)]
struct ExifMetadata {
    camera: Option<String>,
    iso: Option<f64>,
    aperture: Option<f64>,
    focal_length: Option<f64>,
    shutter_speed: Option<f64>,
    captured_at: Option<DateTime<Utc>>,
}

fn exif_metadata(source: &Path) -> ExifMetadata {
    let Ok(file) = fs::File::open(source) else {
        return ExifMetadata::default();
    };
    let mut reader = std::io::BufReader::new(file);
    let Ok(exif) = exif::Reader::new().read_from_container(&mut reader) else {
        return ExifMetadata::default();
    };
    let text = |tag| {
        exif.get_field(tag, exif::In::PRIMARY).map(|field| {
            let value = field.display_value().to_string();
            value
                .strip_prefix('"')
                .and_then(|value| value.strip_suffix('"'))
                .unwrap_or(&value)
                .to_string()
        })
    };
    let make = text(exif::Tag::Make).unwrap_or_default();
    let model = text(exif::Tag::Model).unwrap_or_default();
    let camera = match (make.trim().is_empty(), model.trim().is_empty()) {
        (false, false) if model.starts_with(make.trim()) => Some(model.trim().to_string()),
        (false, false) => Some(format!("{} {}", make.trim(), model.trim())),
        (false, true) => Some(make.trim().to_string()),
        (true, false) => Some(model.trim().to_string()),
        _ => None,
    };
    let camera = camera.map(|value| normalize_camera_value(&value));
    let number = |tag| {
        text(tag).and_then(|value| {
            value
                .split_whitespace()
                .next()
                .unwrap_or_default()
                .parse::<f64>()
                .ok()
        })
    };
    let shutter_speed = text(exif::Tag::ExposureTime).and_then(|value| {
        if let Some((_, denominator)) = value.split_once('/') {
            denominator
                .split_whitespace()
                .next()
                .unwrap_or_default()
                .parse::<f64>()
                .ok()
        } else {
            value
                .split_whitespace()
                .next()
                .unwrap_or_default()
                .parse::<f64>()
                .ok()
        }
    });
    let captured_at = text(exif::Tag::DateTimeOriginal).and_then(|value| {
        chrono::NaiveDateTime::parse_from_str(value.trim(), "%Y:%m:%d %H:%M:%S")
            .ok()
            .map(|date| DateTime::<Utc>::from_naive_utc_and_offset(date, Utc))
    });
    ExifMetadata {
        camera,
        iso: number(exif::Tag::ISOSpeed),
        aperture: number(exif::Tag::FNumber),
        focal_length: number(exif::Tag::FocalLength),
        shutter_speed,
        captured_at,
    }
}

fn audio_bpm_from_ffprobe(source: &Path) -> Option<f64> {
    let output = std::process::Command::new("ffprobe")
        .args(["-v", "error", "-print_format", "json", "-show_format"])
        .arg(source)
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let json: Value = serde_json::from_slice(&output.stdout).ok()?;
    let tags = json.get("format")?.get("tags")?.as_object()?;
    tags.iter().find_map(|(key, value)| {
        if key.eq_ignore_ascii_case("TBPM") || key.eq_ignore_ascii_case("BPM") {
            value.as_str().and_then(|value| value.parse::<f64>().ok())
        } else {
            None
        }
    })
}

fn is_raw_extension(extension: &str) -> bool {
    matches!(
        extension,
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

pub fn perceptual_hamming_distance(left: &str, right: &str) -> Option<usize> {
    if left.len() != right.len() {
        return None;
    }
    Some(
        left.chars()
            .zip(right.chars())
            .filter(|(left, right)| left != right)
            .count(),
    )
}

fn supports_perceptual_hash_extension(extension: &str) -> bool {
    matches!(
        extension,
        "jpg" | "jpeg" | "png" | "webp" | "avif" | "bmp" | "heic" | "heif" | "jfif" | "jxl"
    )
}

fn calculate_perceptual_hash(asset: &Asset) -> Option<String> {
    let path = asset
        .thumbnail_path
        .clone()
        .or_else(|| asset.is_image().then(|| asset.managed_path.clone()))?;
    let image = image::open(path).ok()?;
    let small = image::DynamicImage::ImageRgba8(image::imageops::resize(
        &image,
        40,
        40,
        image::imageops::FilterType::Triangle,
    ))
    .to_rgb8();
    let grayscale = small
        .pixels()
        .map(|pixel| {
            let [red, green, blue] = pixel.0;
            red as f64 * 0.299 + green as f64 * 0.587 + blue as f64 * 0.114
        })
        .collect::<Vec<_>>();
    let pi_n = std::f64::consts::PI / grayscale.len() as f64;
    let dct = (0..grayscale.len())
        .map(|n| {
            let value = 2.0
                * grayscale
                    .iter()
                    .enumerate()
                    .map(|(m, current)| current * (pi_n * (m as f64 + 0.5) * n as f64).cos())
                    .sum::<f64>();
            value.clamp(0.0, 255.0)
        })
        .collect::<Vec<_>>();
    let matrix_size = 40_usize;
    let sampling_size = matrix_size / 4;
    let mut corner = Vec::with_capacity(sampling_size * sampling_size);
    for row in 0..sampling_size {
        let start = row * matrix_size;
        corner.extend_from_slice(&dct[start..start + sampling_size]);
    }
    let average = corner.iter().sum::<f64>() / corner.len() as f64;
    Some(
        corner
            .iter()
            .map(|value| if *value >= average { '1' } else { '0' })
            .collect(),
    )
}

fn neural_embedding_input_path(asset: &Asset) -> Option<PathBuf> {
    if let Some(thumbnail) = asset.thumbnail_path.as_ref().filter(|path| path.exists()) {
        return Some(thumbnail.clone());
    }
    if asset.is_image() && asset.managed_path.exists() {
        return Some(asset.managed_path.clone());
    }
    None
}

fn calculate_visual_embedding(asset: &Asset) -> Option<Vec<f32>> {
    let path = asset
        .thumbnail_path
        .clone()
        .or_else(|| asset.is_image().then(|| asset.managed_path.clone()))?;
    let image = image::open(path).ok()?;
    let small = image::DynamicImage::ImageRgba8(image::imageops::resize(
        &image,
        4,
        4,
        image::imageops::FilterType::Triangle,
    ))
    .to_rgb8();
    let mut embedding = Vec::with_capacity(64);
    let mut brightness_values = Vec::new();
    let mut red_green = 0.0;
    let mut blue_yellow = 0.0;
    for pixel in small.pixels() {
        let [red, green, blue] = pixel.0;
        embedding.push(red as f32 / 255.0);
        embedding.push(green as f32 / 255.0);
        embedding.push(blue as f32 / 255.0);
        brightness_values.push((red as f32 + green as f32 + blue as f32) / (3.0 * 255.0));
        red_green += (red as f32 - green as f32) / 255.0;
        blue_yellow += (blue as f32 - (red as f32 + green as f32) / 2.0) / 255.0;
    }
    let mean = brightness_values.iter().sum::<f32>() / brightness_values.len().max(1) as f32;
    let contrast = (brightness_values
        .iter()
        .map(|value| (value - mean).powi(2))
        .sum::<f32>()
        / brightness_values.len().max(1) as f32)
        .sqrt();
    embedding.push(mean);
    embedding.push(contrast);
    embedding.push(red_green / 16.0);
    embedding.push(blue_yellow / 16.0);
    embedding.push(image.width() as f32 / image.height().max(1) as f32 / 4.0);
    while embedding.len() < 64 {
        embedding.push(0.0);
    }
    let magnitude = embedding
        .iter()
        .map(|value| value * value)
        .sum::<f32>()
        .sqrt();
    if magnitude > 0.0 {
        for value in &mut embedding {
            *value /= magnitude;
        }
    }
    Some(embedding)
}

pub(crate) fn palette_from_image(image: &image::DynamicImage) -> Vec<String> {
    palette_details_from_image(image).0
}

pub(crate) fn palette_details_from_image(image: &image::DynamicImage) -> (Vec<String>, Vec<f64>) {
    let small = image.thumbnail(64, 64);
    let rgb = small.to_rgb8();
    // Twelve hue buckets plus dark/mid/light neutral buckets. Every pixel is
    // counted so grayscale, near-white and very dark images still yield useful
    // palette entries for color search and swatches.
    let mut buckets: Vec<(u64, u64, u64, u64)> = vec![(0, 0, 0, 0); 15];
    for pixel in rgb.pixels() {
        let [r, g, b] = pixel.0;
        let max = r.max(g).max(b);
        let min = r.min(g).min(b);
        let index = if max.saturating_sub(min) < 16 || max < 32 || min > 223 {
            if max < 64 {
                12
            } else if max < 176 {
                13
            } else {
                14
            }
        } else {
            let (h, _, _) = rgb_to_hsl(r, g, b);
            ((h / 30.0).floor() as usize).min(11)
        };
        let bucket = &mut buckets[index];
        bucket.0 += 1;
        bucket.1 += r as u64;
        bucket.2 += g as u64;
        bucket.3 += b as u64;
    }
    let total = (rgb.as_raw().len() / 3).max(1) as f64;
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
                count as f64 * 100.0 / total,
            )
        })
        .collect();
    colors.sort_by_key(|(count, _, _)| std::cmp::Reverse(*count));
    colors
        .into_iter()
        .take(5)
        .map(|(_, color, ratio)| (color, ratio))
        .collect::<Vec<_>>()
        .into_iter()
        .unzip()
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CombineOrientation {
    Vertical,
    Horizontal,
}

pub fn combine_raster_image_files(
    inputs: &[PathBuf],
    output: &Path,
    orientation: CombineOrientation,
) -> Result<(u32, u32)> {
    if inputs.len() < 2 {
        bail!("at least two images are required to combine");
    }
    const MAX_DIMENSION: u32 = 32_768;
    const MAX_INPUT_PIXELS: u64 = 100_000_000;
    const MAX_OUTPUT_PIXELS: u64 = 100_000_000;
    let mut dimensions = Vec::with_capacity(inputs.len());
    for input in inputs {
        let dimension = image::image_dimensions(input)
            .with_context(|| format!("could not read image dimensions {}", input.display()))?;
        let pixels = u64::from(dimension.0) * u64::from(dimension.1);
        if dimension.0 > MAX_DIMENSION || dimension.1 > MAX_DIMENSION {
            bail!(
                "image {} exceeds the supported dimension limit",
                input.display()
            );
        }
        if pixels > MAX_INPUT_PIXELS {
            bail!(
                "image {} exceeds the supported pixel limit",
                input.display()
            );
        }
        dimensions.push(dimension);
    }
    let sum_dimension = |index: usize| {
        dimensions.iter().try_fold(0_u64, |total, dimension| {
            total.checked_add(u64::from(if index == 0 {
                dimension.0
            } else {
                dimension.1
            }))
        })
    };
    let max_dimension = |index: usize| {
        dimensions
            .iter()
            .map(|dimension| u64::from(if index == 0 { dimension.0 } else { dimension.1 }))
            .max()
            .unwrap_or(0)
    };
    let (width, height) = match orientation {
        CombineOrientation::Vertical => (Some(max_dimension(0)), sum_dimension(1)),
        CombineOrientation::Horizontal => (sum_dimension(0), Some(max_dimension(1))),
    };
    let width = width.ok_or_else(|| anyhow::anyhow!("combined image width overflowed"))?;
    let height = height.ok_or_else(|| anyhow::anyhow!("combined image height overflowed"))?;
    if width > u64::from(MAX_DIMENSION) || height > u64::from(MAX_DIMENSION) {
        bail!("combined image exceeds the supported dimension limit");
    }
    if width.checked_mul(height).unwrap_or(u64::MAX) > MAX_OUTPUT_PIXELS {
        bail!("combined image exceeds the supported pixel limit");
    }
    let width = u32::try_from(width).context("combined image width is too large")?;
    let height = u32::try_from(height).context("combined image height is too large")?;
    let mut canvas = image::RgbaImage::from_pixel(width, height, image::Rgba([255, 255, 255, 0]));
    let mut cursor = 0_i64;
    for (input, expected) in inputs.iter().zip(&dimensions) {
        let decoded = image::open(input)
            .with_context(|| format!("could not decode image {}", input.display()))?
            .to_rgba8();
        if (decoded.width(), decoded.height()) != *expected {
            bail!(
                "image {} changed dimensions while decoding",
                input.display()
            );
        }
        let (x, y) = match orientation {
            CombineOrientation::Vertical => {
                (i64::from(width.saturating_sub(decoded.width())) / 2, cursor)
            }
            CombineOrientation::Horizontal => (
                cursor,
                i64::from(height.saturating_sub(decoded.height())) / 2,
            ),
        };
        image::imageops::overlay(&mut canvas, &decoded, x, y);
        cursor += match orientation {
            CombineOrientation::Vertical => i64::from(decoded.height()),
            CombineOrientation::Horizontal => i64::from(decoded.width()),
        };
    }
    if let Some(parent) = output.parent() {
        fs::create_dir_all(parent)?;
    }
    let temporary = output.with_extension("combining.tmp");
    canvas
        .save_with_format(&temporary, image::ImageFormat::Png)
        .with_context(|| format!("could not write combined image {}", output.display()))?;
    fs::rename(&temporary, output)
        .with_context(|| format!("could not finalize combined image {}", output.display()))?;
    Ok((width, height))
}

fn is_raster_extension(extension: &str) -> bool {
    matches!(
        extension,
        "jpg" | "jpeg" | "jpe" | "jfif" | "png" | "gif" | "webp" | "bmp" | "ico" | "tif" | "tiff"
    )
}

fn exif_orientation(path: &Path) -> u32 {
    let Ok(file) = fs::File::open(path) else {
        return 1;
    };
    let mut reader = std::io::BufReader::new(file);
    exif::Reader::new()
        .read_from_container(&mut reader)
        .ok()
        .and_then(|exif| {
            exif.get_field(exif::Tag::Orientation, exif::In::PRIMARY)
                .and_then(|field| field.value.get_uint(0))
        })
        .unwrap_or(1)
}

fn apply_exif_orientation(image: image::DynamicImage, orientation: u32) -> image::DynamicImage {
    if !(2..=8).contains(&orientation) {
        return image;
    }
    let source = image.to_rgba8();
    let (width, height) = source.dimensions();
    let transposed = (5..=8).contains(&orientation);
    let (out_width, out_height) = if transposed {
        (height, width)
    } else {
        (width, height)
    };
    let mut output = image::RgbaImage::new(out_width, out_height);
    for (x, y, pixel) in source.enumerate_pixels() {
        let (out_x, out_y) = match orientation {
            2 => (width - 1 - x, y),
            3 => (width - 1 - x, height - 1 - y),
            4 => (x, height - 1 - y),
            5 => (y, x),
            6 => (height - 1 - y, x),
            7 => (height - 1 - y, width - 1 - x),
            8 => (y, width - 1 - x),
            _ => (x, y),
        };
        output.put_pixel(out_x, out_y, *pixel);
    }
    image::DynamicImage::ImageRgba8(output)
}

pub const MAX_IMAGE_PIXELS: u64 = 120_000_000;

pub fn raster_within_decode_limit(path: &Path) -> bool {
    image::image_dimensions(path)
        .map(|(width, height)| u64::from(width) * u64::from(height) <= MAX_IMAGE_PIXELS)
        .unwrap_or(true)
}

fn open_image_oriented(path: &Path) -> image::ImageResult<image::DynamicImage> {
    image::open(path).map(|image| apply_exif_orientation(image, exif_orientation(path)))
}

fn image_has_transparency(image: &image::DynamicImage) -> bool {
    match image {
        image::DynamicImage::ImageLumaA8(buffer) => {
            buffer.pixels().any(|pixel| pixel.0[1] < u8::MAX)
        }
        image::DynamicImage::ImageRgba8(buffer) => {
            buffer.pixels().any(|pixel| pixel.0[3] < u8::MAX)
        }
        image::DynamicImage::ImageLumaA16(buffer) => {
            buffer.pixels().any(|pixel| pixel.0[1] < u16::MAX)
        }
        image::DynamicImage::ImageRgba16(buffer) => {
            buffer.pixels().any(|pixel| pixel.0[3] < u16::MAX)
        }
        image::DynamicImage::ImageRgba32F(buffer) => buffer.pixels().any(|pixel| pixel.0[3] < 1.0),
        _ => false,
    }
}

fn raster_thumbnail_path(root: &Path, id: &str, image: &image::DynamicImage) -> PathBuf {
    let extension = if image_has_transparency(image) {
        "png"
    } else {
        "jpg"
    };
    root.join("thumbnails").join(format!("{id}.{extension}"))
}

fn write_thumbnail_and_palette(
    image: &image::DynamicImage,
    path: &Path,
) -> Result<(Vec<String>, Vec<f64>)> {
    let thumbnail = if image.width() <= 560 && image.height() <= 560 {
        image.clone()
    } else {
        image.thumbnail(560, 560)
    };
    thumbnail.save(path)?;
    Ok(palette_details_from_image(image))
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

fn eagle_smart_folders(values: &[Value]) -> Vec<SmartFolder> {
    collect_eagle_smart_folders(values, None)
}

fn collect_eagle_smart_folders(values: &[Value], parent: Option<&str>) -> Vec<SmartFolder> {
    let mut result = Vec::new();
    for value in values {
        let Some(name) = value.get("name").and_then(Value::as_str) else {
            continue;
        };
        let id = value
            .get("id")
            .and_then(Value::as_str)
            .map(str::to_string)
            .unwrap_or_else(|| Uuid::new_v4().simple().to_string());
        let mut rules = Vec::new();
        let mut match_any = false;
        let mut conditions = Vec::new();
        if let Some(eagle_conditions) = value.get("conditions").and_then(Value::as_array) {
            conditions.extend(eagle_conditions.iter().filter_map(convert_eagle_condition));
            match_any = eagle_conditions
                .first()
                .and_then(|condition| condition.get("match"))
                .and_then(Value::as_str)
                .is_some_and(|value| value.eq_ignore_ascii_case("OR"));
        } else if let Some(eagle_rules) = value.get("rules").and_then(Value::as_array) {
            match_any = value
                .get("set")
                .and_then(Value::as_str)
                .is_some_and(|value| value == "union");
            rules.extend(eagle_rules.iter().filter_map(convert_eagle_rule));
        }
        if rules.is_empty() && conditions.is_empty() {
            continue;
        }
        if !conditions.is_empty() {
            rules = conditions
                .iter()
                .flat_map(|condition| condition.rules.clone())
                .collect::<Vec<_>>();
        }
        result.push(SmartFolder {
            id: id.clone(),
            name: name.to_string(),
            parent: parent.map(str::to_string),
            match_any,
            rules,
            conditions,
            order_by: value
                .get("orderBy")
                .and_then(Value::as_str)
                .filter(|order| !order.is_empty())
                .map(str::to_string),
            sort_increase: value.get("sortIncrease").and_then(Value::as_bool),
        });
        if let Some(children) = value.get("children").and_then(Value::as_array) {
            result.extend(collect_eagle_smart_folders(children, Some(&id)));
        }
    }
    result
}

pub(crate) fn convert_eagle_condition(condition: &Value) -> Option<SmartCondition> {
    let rules = condition
        .get("rules")
        .and_then(Value::as_array)?
        .iter()
        .filter_map(convert_eagle_rule)
        .collect::<Vec<_>>();
    if rules.is_empty() {
        return None;
    }
    Some(SmartCondition {
        rules,
        match_mode: condition
            .get("match")
            .and_then(Value::as_str)
            .unwrap_or("OR")
            .to_string(),
        boolean: condition
            .get("boolean")
            .and_then(Value::as_str)
            .unwrap_or("TRUE")
            .to_string(),
    })
}

pub(crate) fn convert_eagle_rule(rule: &Value) -> Option<SmartRule> {
    let property = rule.get("property").and_then(Value::as_str)?;
    let method = rule
        .get("method")
        .and_then(Value::as_str)
        .unwrap_or("equal");
    let raw_value = rule.get("value").cloned().unwrap_or(Value::Null);
    let first_value = match &raw_value {
        Value::Array(values) => values.first().cloned().unwrap_or(Value::Null),
        value => value.clone(),
    };
    let scalar_value = match &first_value {
        Value::String(value) => value.clone(),
        Value::Number(value) => value.to_string(),
        Value::Bool(value) => value.to_string(),
        Value::Null => String::new(),
        other => other.to_string(),
    };
    let keep_array = method == "between"
        || matches!(property, "tags" | "folders")
        || (property == "rating" && method == "contain");
    let value = if keep_array && matches!(raw_value, Value::Array(_)) {
        serde_json::to_string(&raw_value).unwrap_or_default()
    } else {
        scalar_value
    };
    let string_op = match method {
        "equal" => "equals",
        "startWith" => "starts_with",
        "endWith" => "ends_with",
        "contain" => "contains",
        "uncontain" => "not_contains",
        "unequal" => "not_equals",
        "empty" => "empty",
        "not-empty" => "not_empty",
        "regex" => "regex",
        _ => "contains",
    };
    let numeric_op = match method {
        "=" | "equal" => "equals",
        ">" => "gt",
        ">=" => "gte",
        "<" => "lt",
        "<=" => "lte",
        "unequal" => "not_equals",
        "between" => "between",
        _ => "equals",
    };
    let set_op = match method {
        "intersection" | "union" | "identity" => method,
        "equal" => "set_equal",
        "empty" => "empty",
        "not-empty" => "not_empty",
        _ => "union",
    };
    let (field, op, value) = match property {
        "name" | "url" | "camera" => (property.to_string(), string_op.to_string(), value),
        "annotation" | "comments" => ("notes".to_string(), string_op.to_string(), value),
        "folderName" => ("folder".to_string(), string_op.to_string(), value),
        "tags" => ("tag".to_string(), set_op.to_string(), value),
        "folders" => ("folder".to_string(), set_op.to_string(), value),
        "width" | "height" => (
            property.to_string(),
            numeric_op.to_string(),
            scaled_numeric_value(&raw_value, 1.0),
        ),
        "fileSize" => {
            let multiplier = match rule.get("unit").and_then(Value::as_str) {
                Some("kb") => 1024.0,
                _ => 1024.0 * 1024.0,
            };
            (
                "size".to_string(),
                numeric_op.to_string(),
                scaled_numeric_value(&raw_value, multiplier),
            )
        }
        "duration" => {
            let multiplier = match rule.get("unit").and_then(Value::as_str) {
                Some("h") => 3600.0,
                Some("m") => 60.0,
                _ => 1.0,
            };
            (
                "duration".to_string(),
                numeric_op.to_string(),
                scaled_numeric_value(&raw_value, multiplier),
            )
        }
        "rating" => {
            let rating = if method == "contain" {
                value
            } else if value == "none" {
                "0".into()
            } else {
                value
            };
            let op = if method == "contain" {
                "contains"
            } else {
                numeric_op
            };
            ("rating".to_string(), op.to_string(), rating)
        }
        "type" => (
            "type".into(),
            if method == "unequal" {
                "not_equals"
            } else {
                "equal"
            }
            .into(),
            value,
        ),
        "shape" => ("shape".to_string(), string_op.to_string(), value),
        "createTime" | "btime" | "timestamp" => (property.to_string(), method.to_string(), value),
        "mtime" => ("mtime".to_string(), method.to_string(), value),
        "color" => ("color".to_string(), method.to_string(), value),
        "fontActivated" => (
            "fontActivated".to_string(),
            method.to_string(),
            String::new(),
        ),
        "bpm" | "iso" | "aperture" | "focalLength" | "shutter" => (
            property.to_string(),
            numeric_op.to_string(),
            scaled_numeric_value(&raw_value, 1.0),
        ),
        _ => return None,
    };
    Some(SmartRule { field, op, value })
}

fn scaled_numeric_value(value: &Value, multiplier: f64) -> String {
    fn scaled(value: &Value, multiplier: f64) -> Value {
        value
            .as_f64()
            .map(|number| Value::from((number * multiplier).round()))
            .unwrap_or_else(|| value.clone())
    }

    match value {
        Value::Array(values) if values.len() > 1 => Value::Array(
            values
                .iter()
                .map(|value| scaled(value, multiplier))
                .collect(),
        )
        .to_string(),
        Value::Array(values) => values
            .first()
            .map(|value| scaled(value, multiplier))
            .unwrap_or(Value::Null)
            .to_string()
            .trim_matches('"')
            .to_string(),
        value => scaled(value, multiplier)
            .to_string()
            .trim_matches('"')
            .to_string(),
    }
}

fn collect_eagle_folder_names(
    folders: &[Value],
    output: &mut std::collections::HashMap<String, String>,
    prefix: &str,
) {
    for folder in folders {
        let mut child_prefix = prefix.to_string();
        if let (Some(id), Some(name)) = (
            folder.get("id").and_then(Value::as_str),
            folder.get("name").and_then(Value::as_str),
        ) {
            let display = if prefix.is_empty() {
                name.to_string()
            } else {
                format!("{prefix}/{name}")
            };
            output.insert(id.to_string(), display.clone());
            child_prefix = display;
        }
        if let Some(children) = folder.get("children").and_then(Value::as_array) {
            collect_eagle_folder_names(children, output, &child_prefix);
        }
    }
}

fn collect_eagle_folder_entries(folders: &[Value], prefix: &str) -> Vec<FolderEntry> {
    let mut output = Vec::new();
    for folder in folders {
        let mut child_prefix = prefix.to_string();
        if let (Some(id), Some(name)) = (
            folder.get("id").and_then(Value::as_str),
            folder.get("name").and_then(Value::as_str),
        ) {
            let display = if prefix.is_empty() {
                name.to_string()
            } else {
                format!("{prefix}/{name}")
            };
            output.push(FolderEntry {
                id: id.to_string(),
                name: display.clone(),
                parent: if prefix.is_empty() {
                    None
                } else {
                    Some(prefix.to_string())
                },
                tags: folder
                    .get("tags")
                    .and_then(Value::as_array)
                    .map(|tags| {
                        tags.iter()
                            .filter_map(Value::as_str)
                            .map(str::to_string)
                            .collect()
                    })
                    .unwrap_or_default(),
                password: folder
                    .get("password")
                    .and_then(Value::as_str)
                    .filter(|password| !password.is_empty())
                    .map(str::to_string),
                password_tips: folder
                    .get("passwordTips")
                    .and_then(Value::as_str)
                    .filter(|tips| !tips.is_empty())
                    .map(str::to_string),
                cover_id: folder
                    .get("coverId")
                    .and_then(Value::as_str)
                    .filter(|cover| !cover.is_empty())
                    .map(str::to_string),
                order_by: folder
                    .get("orderBy")
                    .and_then(Value::as_str)
                    .filter(|order| !order.is_empty())
                    .map(str::to_string),
                sort_increase: folder.get("sortIncrease").and_then(Value::as_bool),
            });
            child_prefix = display;
        }
        if let Some(children) = folder.get("children").and_then(Value::as_array) {
            output.extend(collect_eagle_folder_entries(children, &child_prefix));
        }
    }
    output
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DuplicateImportPolicy {
    #[default]
    KeepBoth,
    ReuseExisting,
}

#[derive(Clone, Debug)]
pub struct ImportOptions {
    pub preserve_folders: bool,
    pub duplicate_policy: DuplicateImportPolicy,
}

impl Default for ImportOptions {
    fn default() -> Self {
        Self {
            preserve_folders: true,
            duplicate_policy: DuplicateImportPolicy::KeepBoth,
        }
    }
}

#[derive(Clone, Debug, serde::Serialize)]
pub struct DuplicateImportCandidate {
    pub path: PathBuf,
    pub existing_id: String,
    pub existing_name: String,
}

#[derive(Debug, Default, serde::Serialize)]
pub struct ImportReport {
    pub imported: usize,
    pub reused: usize,
    pub failed: usize,
    pub skipped: usize,
    pub cancelled: bool,
    pub skipped_paths: Vec<PathBuf>,
    pub assets: Vec<Asset>,
    pub errors: Vec<String>,
}

#[derive(Clone, Debug)]
struct ImportFileSpec {
    path: PathBuf,
    folder: Option<String>,
}

fn collect_regular_import_specs(paths: &[PathBuf]) -> Vec<ImportFileSpec> {
    let mut specs = Vec::new();
    for path in paths {
        if path.is_file()
            && path
                .extension()
                .is_some_and(|extension| extension == "eaglepack")
        {
            continue;
        }
        if path.is_dir()
            && path
                .extension()
                .is_some_and(|extension| extension == "library" || extension == "aerielib")
        {
            continue;
        }
        if path.is_dir() {
            for entry in WalkDir::new(path)
                .follow_links(false)
                .into_iter()
                .filter_entry(|entry| {
                    let name = entry.file_name().to_string_lossy();
                    !name.starts_with('.')
                        && !(entry.file_type().is_dir()
                            && (name.ends_with(".library") || name.ends_with(".aerielib")))
                })
                .filter_map(Result::ok)
            {
                if !entry.file_type().is_file() {
                    continue;
                }
                let relative = entry.path().strip_prefix(path).unwrap_or(entry.path());
                let folder = relative
                    .parent()
                    .filter(|parent| !parent.as_os_str().is_empty())
                    .map(|parent| {
                        parent
                            .components()
                            .filter_map(|component| component.as_os_str().to_str())
                            .collect::<Vec<_>>()
                            .join("/")
                    })
                    .filter(|folder| !folder.is_empty());
                specs.push(ImportFileSpec {
                    path: entry.path().to_path_buf(),
                    folder,
                });
            }
        } else if path.is_file() {
            specs.push(ImportFileSpec {
                path: path.clone(),
                folder: None,
            });
        }
    }
    specs
}

fn numeric_text(value: Option<&Value>) -> Option<f64> {
    match value? {
        Value::Number(number) => number.as_f64(),
        Value::String(text) => text
            .split_whitespace()
            .next()?
            .trim_start_matches('f')
            .trim_start_matches('F')
            .trim_start_matches('/')
            .parse()
            .ok(),
        _ => None,
    }
}

fn shutter_text(value: Option<&Value>) -> Option<f64> {
    let text = value?.as_str()?;
    if let Some((_, denominator)) = text.split_once('/') {
        denominator.split_whitespace().next()?.parse::<f64>().ok()
    } else {
        numeric_text(Some(value?))
    }
}

fn eagle_smart_value(value: &str) -> Value {
    serde_json::from_str(value).unwrap_or_else(|_| Value::from(value))
}

fn eagle_numeric_value(value: &str) -> Value {
    if let Ok(values) = serde_json::from_str::<Vec<f64>>(value) {
        return serde_json::to_value(values).unwrap_or_else(|_| Value::from(value));
    }
    value
        .parse::<f64>()
        .map(Value::from)
        .unwrap_or_else(|_| Value::from(value))
}

fn eagle_string_method(op: &str) -> &'static str {
    match op {
        "equals" => "equal",
        "starts_with" => "startWith",
        "ends_with" => "endWith",
        "contains" => "contain",
        "not_contains" => "uncontain",
        "not_equals" => "unequal",
        "empty" => "empty",
        "not_empty" => "not-empty",
        "regex" => "regex",
        _ => "contain",
    }
}

fn eagle_numeric_method(op: &str) -> &'static str {
    match op {
        "equals" => "=",
        "gt" => ">",
        "gte" => ">=",
        "lt" => "<",
        "lte" => "<=",
        "not_equals" => "unequal",
        "between" => "between",
        _ => "=",
    }
}

fn eagle_scaled_numeric_value(value: &str, divisor: f64) -> Value {
    let scale = |number: f64| Value::from((number / divisor * 1000.0).round() / 1000.0);
    if let Ok(values) = serde_json::from_str::<Vec<f64>>(value) {
        return Value::Array(values.into_iter().map(scale).collect());
    }
    value
        .parse::<f64>()
        .map(scale)
        .unwrap_or_else(|_| Value::from(value))
}

fn eagle_rule_from_smart(rule: &SmartRule) -> Option<Value> {
    let mut output = serde_json::Map::new();
    let array_or_string = || eagle_smart_value(&rule.value);
    let numeric = || eagle_numeric_value(&rule.value);
    match rule.field.as_str() {
        "name" | "url" | "camera" => {
            output.insert("property".into(), Value::from(rule.field.clone()));
            output.insert("method".into(), Value::from(eagle_string_method(&rule.op)));
            output.insert("value".into(), Value::from(rule.value.clone()));
        }
        "notes" => {
            output.insert("property".into(), Value::from("annotation"));
            output.insert("method".into(), Value::from(eagle_string_method(&rule.op)));
            output.insert("value".into(), Value::from(rule.value.clone()));
        }
        "tag" => {
            output.insert("property".into(), Value::from("tags"));
            output.insert(
                "method".into(),
                Value::from(match rule.op.as_str() {
                    "intersection" | "union" | "identity" => rule.op.clone(),
                    "set_equal" => "equal".into(),
                    "empty" => "empty".into(),
                    "not_empty" => "not-empty".into(),
                    _ => "union".into(),
                }),
            );
            output.insert("value".into(), array_or_string());
        }
        "folder"
            if matches!(
                rule.op.as_str(),
                "intersection" | "union" | "identity" | "set_equal" | "empty" | "not_empty"
            ) =>
        {
            output.insert("property".into(), Value::from("folders"));
            output.insert(
                "method".into(),
                Value::from(match rule.op.as_str() {
                    "intersection" | "union" | "identity" => rule.op.clone(),
                    "set_equal" => "equal".into(),
                    "empty" => "empty".into(),
                    "not_empty" => "not-empty".into(),
                    _ => "union".into(),
                }),
            );
            output.insert("value".into(), array_or_string());
        }
        "folder" => {
            output.insert("property".into(), Value::from("folderName"));
            output.insert("method".into(), Value::from(eagle_string_method(&rule.op)));
            output.insert("value".into(), Value::from(rule.value.clone()));
        }
        "width" | "height" => {
            output.insert("property".into(), Value::from(rule.field.clone()));
            output.insert("method".into(), Value::from(eagle_numeric_method(&rule.op)));
            output.insert("value".into(), numeric());
        }
        "size" => {
            output.insert("property".into(), Value::from("fileSize"));
            output.insert("method".into(), Value::from(eagle_numeric_method(&rule.op)));
            output.insert("unit".into(), Value::from("mb"));
            output.insert(
                "value".into(),
                eagle_scaled_numeric_value(&rule.value, 1024.0 * 1024.0),
            );
        }
        "duration" => {
            output.insert("property".into(), Value::from("duration"));
            output.insert("method".into(), Value::from(eagle_numeric_method(&rule.op)));
            output.insert("unit".into(), Value::from("s"));
            output.insert("value".into(), numeric());
        }
        "rating" => {
            output.insert("property".into(), Value::from("rating"));
            output.insert(
                "method".into(),
                Value::from(if rule.op == "contains" {
                    "contain"
                } else {
                    eagle_numeric_method(&rule.op)
                }),
            );
            output.insert("value".into(), array_or_string());
        }
        "type" => {
            output.insert("property".into(), Value::from("type"));
            output.insert(
                "method".into(),
                Value::from(if rule.op == "not_equals" {
                    "unequal"
                } else {
                    "equal"
                }),
            );
            output.insert("value".into(), Value::from(rule.value.clone()));
        }
        "shape" => {
            output.insert("property".into(), Value::from("shape"));
            output.insert("method".into(), Value::from(eagle_string_method(&rule.op)));
            output.insert("value".into(), Value::from(rule.value.clone()));
        }
        "createTime" | "btime" | "timestamp" | "mtime" | "color" => {
            output.insert("property".into(), Value::from(rule.field.clone()));
            output.insert("method".into(), Value::from(rule.op.clone()));
            output.insert("value".into(), array_or_string());
        }
        "fontActivated" => {
            output.insert("property".into(), Value::from("fontActivated"));
            output.insert("method".into(), Value::from(rule.op.clone()));
            output.insert("value".into(), Value::from(rule.value.clone()));
        }
        "bpm" | "iso" | "aperture" | "focalLength" | "shutter" => {
            output.insert("property".into(), Value::from(rule.field.clone()));
            output.insert("method".into(), Value::from(eagle_numeric_method(&rule.op)));
            output.insert("value".into(), numeric());
        }
        _ => return None,
    }
    Some(Value::Object(output))
}

fn eagle_smart_folder_tree(folders: &[SmartFolder]) -> Vec<Value> {
    fn children_at(folders: &[SmartFolder], parent: Option<&str>) -> Vec<Value> {
        folders
            .iter()
            .filter(|folder| folder.parent.as_deref() == parent)
            .map(|folder| {
                let conditions = if folder.conditions.is_empty() {
                    vec![json!({
                        "match": if folder.match_any { "OR" } else { "AND" },
                        "boolean": "TRUE",
                        "rules": folder.rules.iter().filter_map(eagle_rule_from_smart).collect::<Vec<_>>(),
                    })]
                } else {
                    folder
                        .conditions
                        .iter()
                        .map(|condition| {
                            json!({
                                "match": condition.match_mode,
                                "boolean": condition.boolean,
                                "rules": condition.rules.iter().filter_map(eagle_rule_from_smart).collect::<Vec<_>>(),
                            })
                        })
                        .collect::<Vec<_>>()
                };
                json!({
                    "id": folder.id,
                    "name": folder.name,
                    "conditions": conditions,
                    "children": children_at(folders, Some(&folder.id)),
                    "orderBy": folder.order_by,
                    "sortIncrease": folder.sort_increase,
                })
            })
            .collect()
    }
    children_at(folders, None)
}

fn eagle_folder_tree(
    folder_ids: &std::collections::HashMap<String, String>,
    entries: &[FolderEntry],
) -> Vec<Value> {
    fn children_at(
        folder_ids: &std::collections::HashMap<String, String>,
        entries: &[FolderEntry],
        parent: Option<&str>,
    ) -> Vec<Value> {
        let mut names = folder_ids
            .keys()
            .filter(|name| {
                let actual_parent = name.rsplit_once('/').map(|(parent, _)| parent);
                actual_parent == parent
            })
            .cloned()
            .collect::<Vec<_>>();
        names.sort();
        names
            .into_iter()
            .map(|name| {
                let leaf = name.rsplit('/').next().unwrap_or(&name);
                let entry = entries.iter().find(|entry| entry.name == name);
                json!({
                    "id": folder_ids.get(&name).cloned().unwrap_or_else(|| stable_catalog_id("folder", &name)),
                    "name": leaf,
                    "children": children_at(folder_ids, entries, Some(&name)),
                    "isExpand": true,
                    "tags": entry.map(|entry| entry.tags.clone()).unwrap_or_default(),
                    // Password hashes are not reversible; never export verifier material as a password.
                    "password": Value::Null,
                    "passwordTips": entry.and_then(|entry| entry.password_tips.clone()),
                    "coverId": entry.and_then(|entry| entry.cover_id.clone()),
                    "orderBy": entry.and_then(|entry| entry.order_by.clone()),
                    "sortIncrease": entry.and_then(|entry| entry.sort_increase),
                })
            })
            .collect()
    }
    children_at(folder_ids, entries, None)
}

fn parse_eagle_tag_group(value: &Value) -> Option<TagGroup> {
    let object = value.as_object()?;
    let id = object
        .get("id")
        .and_then(Value::as_str)
        .filter(|id| !id.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| Uuid::new_v4().simple().to_string());
    let name = object.get("name").and_then(Value::as_str)?.to_string();
    let tags = object
        .get("tags")
        .and_then(Value::as_array)
        .map(|tags| {
            tags.iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default();
    Some(TagGroup {
        id,
        name,
        tags,
        color: object
            .get("color")
            .and_then(Value::as_str)
            .filter(|color| !color.is_empty())
            .map(str::to_string),
    })
}

fn json_object_with_folder(folder: Option<Value>) -> Value {
    let folders = folder.map(|folder| vec![folder]).unwrap_or_default();
    json!({
        "folders": folders,
        "smartFolders": [],
    })
}

fn stable_catalog_id(prefix: &str, value: &str) -> String {
    let digest = hex::encode(Sha256::digest(value.as_bytes()));
    format!("{prefix}-{}", &digest[..16])
}

fn normalize_camera_value(value: &str) -> String {
    let mut words: Vec<String> = Vec::new();
    for word in value.replace('"', " ").split_whitespace() {
        if words.last().map(String::as_str) != Some(word) {
            words.push(word.to_string());
        }
    }
    words.join(" ")
}

const ASSET_SELECT: &str = "SELECT id,name,managed_path,thumbnail_path,original_path,url,extension,mime,size_bytes,width,height,rating,notes,tags_json,folders_json,order_json,pinned_json,palette_json,sha256,imported_at,modified_at,trashed,duration_seconds,camera,iso,aperture,focal_length,shutter_speed,captured_at,bpm,palette_ratios_json,attribution,license FROM assets";

struct AssetRow {
    id: String,
    name: String,
    managed_path: String,
    thumbnail_path: Option<String>,
    original_path: Option<String>,
    url: String,
    attribution: Option<String>,
    license: Option<String>,
    extension: String,
    mime: String,
    size_bytes: u64,
    duration_seconds: Option<f64>,
    camera: Option<String>,
    iso: Option<f64>,
    aperture: Option<f64>,
    focal_length: Option<f64>,
    shutter_speed: Option<f64>,
    captured_at: Option<String>,
    bpm: Option<f64>,
    width: Option<u32>,
    height: Option<u32>,
    rating: u8,
    notes: String,
    tags_json: String,
    folders_json: String,
    order_json: String,
    pinned_json: String,
    palette_json: String,
    palette_ratios_json: String,
    sha256: String,
    imported_at: String,
    modified_at: Option<String>,
    trashed: bool,
}

impl AssetRow {
    fn from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<Self> {
        Ok(Self {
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
            order_json: row.get(15)?,
            pinned_json: row.get(16)?,
            palette_json: row.get(17)?,
            sha256: row.get(18)?,
            imported_at: row.get(19)?,
            modified_at: row.get(20)?,
            trashed: row.get::<_, i64>(21)? != 0,
            duration_seconds: row.get(22)?,
            camera: row.get(23)?,
            iso: row.get(24)?,
            aperture: row.get(25)?,
            focal_length: row.get(26)?,
            shutter_speed: row.get(27)?,
            captured_at: row.get(28)?,
            bpm: row.get(29)?,
            palette_ratios_json: row.get(30)?,
            attribution: row.get(31)?,
            license: row.get(32)?,
        })
    }

    fn into_asset(self, root: &Path) -> Result<Asset> {
        Ok(Asset {
            id: self.id,
            name: self.name,
            managed_path: rebase_library_path(root, &self.managed_path)?,
            thumbnail_path: self
                .thumbnail_path
                .map(|path| rebase_library_path(root, &path))
                .transpose()?,
            original_path: self.original_path,
            url: self.url,
            attribution: self.attribution,
            license: self.license,
            extension: self.extension,
            mime: self.mime,
            size_bytes: self.size_bytes,
            duration_seconds: self.duration_seconds,
            camera: self
                .camera
                .map(|value| normalize_camera_value(&value))
                .filter(|value| !value.is_empty()),
            iso: self.iso,
            aperture: self.aperture,
            focal_length: self.focal_length,
            shutter_speed: self.shutter_speed,
            captured_at: self
                .captured_at
                .and_then(|value| DateTime::parse_from_rfc3339(&value).ok())
                .map(|value| value.with_timezone(&Utc)),
            bpm: self.bpm,
            width: self.width,
            height: self.height,
            rating: self.rating,
            notes: self.notes,
            tags: serde_json::from_str(&self.tags_json).unwrap_or_default(),
            folders: serde_json::from_str(&self.folders_json).unwrap_or_default(),
            order: serde_json::from_str(&self.order_json).unwrap_or_default(),
            pinned: serde_json::from_str(&self.pinned_json).unwrap_or_default(),
            palette: serde_json::from_str(&self.palette_json).unwrap_or_default(),
            palette_ratios: serde_json::from_str(&self.palette_ratios_json).unwrap_or_default(),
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
    fn copy_disk_budget_reports_insufficient_space_before_copying() {
        let error = validate_copy_disk_budget(1024, 1024).unwrap_err();
        assert!(error.to_string().contains("insufficient disk space"));
        assert!(validate_copy_disk_budget(1024, 17 * 1024 * 1024).is_ok());
    }

    #[test]
    fn atomic_copy_file_with_sha256_streams_content() {
        let root = std::env::temp_dir().join(format!("aerie-copy-hash-test-{}", Uuid::new_v4()));
        fs::create_dir_all(&root).unwrap();
        let source = root.join("source.bin");
        let target = root.join("target.bin");
        let bytes = (0..3 * 1024 * 1024)
            .map(|index| (index % 251) as u8)
            .collect::<Vec<_>>();
        fs::write(&source, &bytes).unwrap();
        let (copied, sha256) = atomic_copy_file_with_sha256(&source, &target, &|| false).unwrap();
        assert_eq!(copied, bytes.len() as u64);
        assert_eq!(sha256, hex::encode(Sha256::digest(&bytes)));
        assert_eq!(fs::read(&target).unwrap(), bytes);
        let leftovers = fs::read_dir(&root)
            .unwrap()
            .filter_map(|entry| entry.ok())
            .filter(|entry| entry.file_name().to_string_lossy().contains(".aerie-tmp-"))
            .count();
        assert_eq!(leftovers, 0);
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn raster_batch_export_cancels_atomically_and_retries_remaining_jobs() {
        let root = std::env::temp_dir().join(format!(
            "aerie-raster-export-cancel-test-{}",
            Uuid::new_v4()
        ));
        let sources = root.join("sources");
        let output = root.join("output");
        fs::create_dir_all(&sources).unwrap();
        fs::create_dir_all(&output).unwrap();
        let first = sources.join("first.png");
        let second = sources.join("second.png");
        image::RgbaImage::from_pixel(24, 24, image::Rgba([40, 120, 220, 255]))
            .save(&first)
            .unwrap();
        image::RgbaImage::from_pixel(24, 24, image::Rgba([220, 80, 40, 255]))
            .save(&second)
            .unwrap();
        let sentinel = output.join("sentinel.txt");
        fs::write(&sentinel, b"keep").unwrap();
        let jobs = vec![
            RasterExportJob {
                source: first,
                file_stem: "first".into(),
                label: "first.png".into(),
            },
            RasterExportJob {
                source: second,
                file_stem: "second".into(),
                label: "second.png".into(),
            },
        ];
        let checks = AtomicUsize::new(0);
        let completions = AtomicUsize::new(0);
        let report = export_raster_jobs_with_options(
            &jobs,
            &output,
            ExportImageFormat::Png,
            None,
            None,
            || checks.fetch_add(1, AtomicOrdering::Relaxed) >= 1,
            || {
                completions.fetch_add(1, AtomicOrdering::Relaxed);
            },
        );
        assert!(report.cancelled);
        assert_eq!(report.exported, 1);
        assert_eq!(report.failed, 0);
        assert_eq!(report.remaining_indices, vec![1]);
        assert_eq!(completions.load(AtomicOrdering::Relaxed), 1);
        assert!(output.join("first.png").is_file());
        assert!(!output.join("second.png").exists());
        assert_eq!(fs::read(&sentinel).unwrap(), b"keep");
        let temp_leftovers = fs::read_dir(&output)
            .unwrap()
            .filter_map(|entry| entry.ok())
            .filter(|entry| {
                entry
                    .file_name()
                    .to_string_lossy()
                    .contains(".aerie-exporting-")
            })
            .count();
        assert_eq!(temp_leftovers, 0);

        let remaining = report
            .remaining_indices
            .iter()
            .map(|index| jobs[*index].clone())
            .collect::<Vec<_>>();
        let retry = export_raster_jobs_with_options(
            &remaining,
            &output,
            ExportImageFormat::Png,
            None,
            None,
            || false,
            || {},
        );
        assert!(!retry.cancelled);
        assert_eq!(retry.exported, 1);
        assert!(output.join("second.png").is_file());
        assert_eq!(fs::read(&sentinel).unwrap(), b"keep");
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn raster_batch_export_reports_errors_without_losing_successes() {
        let root =
            std::env::temp_dir().join(format!("aerie-raster-export-error-test-{}", Uuid::new_v4()));
        fs::create_dir_all(&root).unwrap();
        let valid = root.join("valid-source.png");
        image::RgbaImage::from_pixel(12, 12, image::Rgba([20, 180, 90, 255]))
            .save(&valid)
            .unwrap();
        let jobs = vec![
            RasterExportJob {
                source: valid,
                file_stem: "valid".into(),
                label: "valid.png".into(),
            },
            RasterExportJob {
                source: root.join("missing.png"),
                file_stem: "missing".into(),
                label: "missing.png".into(),
            },
        ];
        let report = export_raster_jobs_with_options(
            &jobs,
            &root,
            ExportImageFormat::Png,
            None,
            None,
            || false,
            || {},
        );
        assert!(!report.cancelled);
        assert_eq!(report.exported, 1);
        assert_eq!(report.failed, 1);
        assert_eq!(report.errors.len(), 1);
        assert!(report.errors[0].contains("missing.png"));
        assert!(root.join("valid.png").is_file());
        assert!(!root.join("missing.png").exists());
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn specified_image_export_resizes_converts_and_flattens_alpha() {
        let root =
            std::env::temp_dir().join(format!("aerie-custom-export-test-{}", Uuid::new_v4()));
        fs::create_dir_all(&root).unwrap();
        let source = root.join("transparent.png");
        image::RgbaImage::from_pixel(10, 5, image::Rgba([255, 0, 0, 128]))
            .save(&source)
            .unwrap();
        let output = export_raster_image_with_options(
            &source,
            &root,
            "transparent.png",
            ExportImageFormat::Jpeg,
            Some(5),
            None,
        )
        .unwrap();
        assert_eq!(
            output.extension().and_then(|value| value.to_str()),
            Some("jpg")
        );
        assert!(
            output
                .file_name()
                .and_then(|value| value.to_str())
                .is_some_and(|name| name.ends_with("-5x3.jpg"))
        );
        let decoded = image::open(&output).unwrap().to_rgb8();
        assert_eq!((decoded.width(), decoded.height()), (5, 3));
        let pixel = decoded.get_pixel(0, 0).0;
        assert!(pixel[0] > 240 && pixel[1] > 100 && pixel[2] > 100);
        let second = export_raster_image_with_options(
            &source,
            &root,
            "transparent.png",
            ExportImageFormat::Png,
            None,
            None,
        )
        .unwrap();
        assert_ne!(output, second);
        assert!(
            export_raster_image_with_options(
                &source,
                &root,
                "transparent.png",
                ExportImageFormat::Png,
                Some(0),
                None,
            )
            .is_err()
        );
        assert_eq!(parse_export_dimension_spec("").unwrap(), (None, None));
        assert_eq!(
            parse_export_dimension_spec("1920").unwrap(),
            (Some(1920), None)
        );
        assert_eq!(
            parse_export_dimension_spec("1920x1080").unwrap(),
            (Some(1920), Some(1080))
        );
        assert_eq!(
            parse_export_dimension_spec("1920×").unwrap(),
            (Some(1920), None)
        );
        assert!(parse_export_dimension_spec("0x100").is_err());
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn combines_raster_images_vertically_and_horizontally() {
        let root = std::env::temp_dir().join(format!("aerie-combine-test-{}", Uuid::new_v4()));
        fs::create_dir_all(&root).unwrap();
        let red = root.join("red.png");
        let blue = root.join("blue.png");
        image::RgbaImage::from_pixel(10, 20, image::Rgba([255, 0, 0, 255]))
            .save(&red)
            .unwrap();
        image::RgbaImage::from_pixel(30, 10, image::Rgba([0, 0, 255, 255]))
            .save(&blue)
            .unwrap();
        let vertical = root.join("vertical.png");
        let (width, height) = combine_raster_image_files(
            &[red.clone(), blue.clone()],
            &vertical,
            CombineOrientation::Vertical,
        )
        .unwrap();
        assert_eq!((width, height), (30, 30));
        let decoded = image::open(&vertical).unwrap().to_rgba8();
        assert_eq!(decoded.get_pixel(10, 0).0, [255, 0, 0, 255]);
        assert_eq!(decoded.get_pixel(15, 20).0, [0, 0, 255, 255]);
        let horizontal = root.join("horizontal.png");
        let (width, height) =
            combine_raster_image_files(&[red, blue], &horizontal, CombineOrientation::Horizontal)
                .unwrap();
        assert_eq!((width, height), (40, 20));
        let decoded = image::open(&horizontal).unwrap().to_rgba8();
        assert_eq!(decoded.get_pixel(0, 0).0, [255, 0, 0, 255]);
        assert_eq!(decoded.get_pixel(10, 5).0, [0, 0, 255, 255]);
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn replace_file_swaps_content_extension_and_metadata_atomically() {
        let root = std::env::temp_dir().join(format!("aerie-replace-lib-{}", Uuid::new_v4()));
        let seed = std::env::temp_dir().join(format!("aerie-replace-seed-{}", Uuid::new_v4()));
        fs::create_dir_all(&seed).unwrap();
        let original = seed.join("original.png");
        let replacement = seed.join("replacement.jpg");
        image::RgbaImage::from_pixel(16, 16, image::Rgba([255, 0, 0, 255]))
            .save(&original)
            .unwrap();
        image::RgbImage::from_pixel(20, 8, image::Rgb([0, 0, 255]))
            .save(&replacement)
            .unwrap();
        let mut library = Library::open(root.clone()).unwrap();
        library.import_paths(&[original]).unwrap();
        let asset = library.assets().unwrap().remove(0);
        let managed_path = asset.managed_path.clone();
        let original_bytes = fs::read(&managed_path).unwrap();
        assert!(
            library
                .replace_file(&asset.id, &seed.join("missing.jpg"))
                .is_err()
        );
        assert_eq!(fs::read(&managed_path).unwrap(), original_bytes);
        let replaced = library.replace_file(&asset.id, &replacement).unwrap();
        assert_eq!(replaced.managed_path, managed_path);
        assert_eq!(replaced.extension, "jpg");
        assert_eq!((replaced.width, replaced.height), (Some(20), Some(8)));
        let replacement_bytes = fs::read(&replacement).unwrap();
        assert_eq!(fs::read(&replaced.managed_path).unwrap(), replacement_bytes);
        assert_eq!(
            replaced.sha256,
            hex::encode(Sha256::digest(&replacement_bytes))
        );
        assert!(replaced.thumbnail_path.is_some());
        assert!(
            !replaced
                .managed_path
                .with_file_name(format!(
                    ".{}.aerie-replace-backup",
                    replaced.managed_path.file_name().unwrap().to_string_lossy()
                ))
                .exists()
        );
        let _ = fs::remove_dir_all(seed);
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn reopening_library_recovers_interrupted_file_replacement() {
        let root = std::env::temp_dir().join(format!("aerie-replace-crash-lib-{}", Uuid::new_v4()));
        let seed =
            std::env::temp_dir().join(format!("aerie-replace-crash-seed-{}", Uuid::new_v4()));
        fs::create_dir_all(&seed).unwrap();
        let original = seed.join("original.png");
        image::RgbaImage::from_pixel(8, 8, image::Rgba([255, 0, 0, 255]))
            .save(&original)
            .unwrap();
        let mut library = Library::open(root.clone()).unwrap();
        library.import_paths(&[original]).unwrap();
        let asset = library.assets().unwrap().remove(0);
        let original_bytes = fs::read(&asset.managed_path).unwrap();
        let file_name = asset
            .managed_path
            .file_name()
            .unwrap()
            .to_string_lossy()
            .to_string();
        let backup = asset
            .managed_path
            .with_file_name(format!(".{file_name}.aerie-replace-backup"));
        let staged = asset
            .managed_path
            .with_file_name(format!(".{file_name}.aerie-replacing"));
        fs::rename(&asset.managed_path, &backup).unwrap();
        fs::write(&staged, b"partial replacement").unwrap();
        drop(library);
        let library = Library::open(root.clone()).unwrap();
        assert_eq!(fs::read(&asset.managed_path).unwrap(), original_bytes);
        assert!(!backup.exists());
        assert!(!staged.exists());
        drop(library);
        let _ = fs::remove_dir_all(seed);
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn transparent_image_thumbnail_preserves_alpha_as_png() {
        let root = std::env::temp_dir().join(format!("aerie-alpha-lib-{}", Uuid::new_v4()));
        let seed = std::env::temp_dir().join(format!("aerie-alpha-seed-{}", Uuid::new_v4()));
        fs::create_dir_all(&seed).unwrap();
        let source = seed.join("transparent.png");
        let mut image = image::RgbaImage::from_pixel(32, 32, image::Rgba([0, 0, 0, 0]));
        for y in 8..24 {
            for x in 8..24 {
                image.put_pixel(x, y, image::Rgba([255, 0, 0, 255]));
            }
        }
        image.save(&source).unwrap();
        let mut library = Library::open(root.clone()).unwrap();
        let report = library.import_paths(&[source]).unwrap();
        assert_eq!(report.imported, 1);
        let asset = library.assets().unwrap().remove(0);
        let thumbnail = asset.thumbnail_path.unwrap();
        assert_eq!(
            thumbnail.extension().and_then(|ext| ext.to_str()),
            Some("png")
        );
        let decoded = image::open(&thumbnail).unwrap().to_rgba8();
        assert_eq!(decoded.get_pixel(0, 0).0[3], 0);
        assert_eq!(decoded.get_pixel(16, 16).0, [255, 0, 0, 255]);
        let _ = fs::remove_dir_all(seed);
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn cancelled_file_copy_leaves_no_managed_partial_object() {
        let root = std::env::temp_dir().join(format!("aerie-copy-cancel-lib-{}", Uuid::new_v4()));
        let seed_dir =
            std::env::temp_dir().join(format!("aerie-copy-cancel-seed-{}", Uuid::new_v4()));
        fs::create_dir_all(&seed_dir).unwrap();
        let source = seed_dir.join("large.bin");
        fs::write(&source, vec![7_u8; 3 * 1024 * 1024]).unwrap();
        let control = Arc::new(ImportControl::default());
        control.cancel();
        let mut library = Library::open(root.clone()).unwrap();
        let error = library
            .import_file_with_control(&source, Some(control))
            .unwrap_err();
        assert!(format!("{error:#}").contains("file copy cancelled"));
        let objects = root.join("objects");
        if objects.exists() {
            assert_eq!(fs::read_dir(&objects).unwrap().count(), 0);
        }
        let _ = fs::remove_dir_all(root);
        let _ = fs::remove_dir_all(seed_dir);
    }

    #[test]
    fn migrates_legacy_comments_for_rectangle_annotations() {
        let root = std::env::temp_dir().join(format!("aerie-migration-test-{}", Uuid::new_v4()));
        fs::create_dir_all(&root).unwrap();
        {
            let conn = Connection::open(root.join("library.db")).unwrap();
            conn.execute_batch(
                "CREATE TABLE comments (
                    id TEXT PRIMARY KEY,
                    asset_id TEXT NOT NULL,
                    text TEXT NOT NULL,
                    created_at TEXT NOT NULL,
                    updated_at TEXT
                );",
            )
            .unwrap();
        }

        let mut library = Library::open(root.clone()).unwrap();
        let mut comment = library.add_comment("asset-id", "legacy migration").unwrap();
        comment.x = Some(2.0);
        comment.y = Some(3.0);
        comment.width = Some(20.0);
        comment.height = Some(10.0);
        library.save_comment(&comment).unwrap();
        let comments = library.comments("asset-id").unwrap();
        assert_eq!(comments[0].x, Some(2.0));
        assert_eq!(comments[0].height, Some(10.0));
        assert_eq!(
            library.annotation_asset_ids().unwrap().get("asset-id"),
            Some(&(1, 1))
        );
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn moves_folder_under_parent_with_nested_paths_and_rejects_cycles_or_conflicts() {
        let root = std::env::temp_dir().join(format!("aerie-move-folder-{}", Uuid::new_v4()));
        let mut library = Library::open(root.clone()).unwrap();
        library.create_folder("Design", None).unwrap();
        library.create_folder("Design/Icons", None).unwrap();
        library.create_folder("Archive", None).unwrap();
        let source = root.join("synthetic-move.png");
        image::DynamicImage::ImageRgb8(image::RgbImage::from_pixel(
            8,
            8,
            image::Rgb([12, 80, 210]),
        ))
        .save(&source)
        .unwrap();
        let report = library.import_paths(&[source]).unwrap();
        assert_eq!(report.imported, 1);
        let mut asset = report.assets[0].clone();
        asset.folders = vec!["Design/Icons".into()];
        library.update_asset(&asset).unwrap();
        assert!(library.move_folder_under("Design", "Design/Icons").is_err());
        assert!(library.move_folder_under("Design", "Design").is_err());
        let moved = library.move_folder_under("Design", "Archive").unwrap();
        assert_eq!(moved, "Archive/Design");
        let entries = library.folder_entries().unwrap();
        assert!(entries.iter().any(|entry| entry.name == "Archive/Design"));
        assert!(
            entries
                .iter()
                .any(|entry| entry.name == "Archive/Design/Icons")
        );
        assert!(entries.iter().any(|entry| entry.name == "Archive"));
        let reloaded = library.assets().unwrap();
        assert!(
            reloaded[0]
                .folders
                .contains(&"Archive/Design/Icons".to_string())
        );
        assert_eq!(
            library
                .move_folder_under("Archive/Design", "Archive")
                .unwrap(),
            "Archive/Design"
        );
        assert!(
            library
                .move_folder_under("Archive/Design", "Archive/Design/Icons")
                .is_err()
        );
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn rename_folder_updates_nested_entries_and_rejects_collisions() {
        let root = std::env::temp_dir().join(format!("aerie-rename-folder-{}", Uuid::new_v4()));
        let seed_dir =
            std::env::temp_dir().join(format!("aerie-rename-folder-seed-{}", Uuid::new_v4()));
        fs::create_dir_all(&seed_dir).unwrap();
        let seed = seed_dir.join("nested.png");
        image::RgbImage::from_fn(8, 8, |_x, _y| image::Rgb([20, 120, 200]))
            .save(&seed)
            .unwrap();
        let mut library = Library::open(root.clone()).unwrap();
        library.create_folder("Design", None).unwrap();
        library.create_folder("Design/Icons", None).unwrap();
        library.create_folder("Design/Icons/Line", None).unwrap();
        library.create_folder("Archive", None).unwrap();
        let asset = library.import_paths(&[seed]).unwrap().assets[0].clone();
        let mut filed = asset.clone();
        filed.folders = vec!["Design/Icons/Line".into()];
        library.update_asset(&filed).unwrap();
        assert!(library.rename_folder("Design", "Archive").is_err());
        library.rename_folder("Design", "Visuals").unwrap();
        let entries = library.folder_entries().unwrap();
        assert!(entries.iter().any(|entry| entry.name == "Visuals"));
        assert!(entries.iter().any(
            |entry| entry.name == "Visuals/Icons" && entry.parent.as_deref() == Some("Visuals")
        ));
        assert!(entries.iter().any(|entry| {
            entry.name == "Visuals/Icons/Line" && entry.parent.as_deref() == Some("Visuals/Icons")
        }));
        assert!(!entries.iter().any(|entry| entry.name.starts_with("Design")));
        let reloaded = library.assets().unwrap();
        assert!(
            reloaded[0]
                .folders
                .contains(&"Visuals/Icons/Line".to_string())
        );
        assert!(library.rename_folder("Visuals", "Visuals").is_ok());
        let first = library.create_folder("Repeatable", None).unwrap();
        let second = library.create_folder("Repeatable", None).unwrap();
        assert_eq!(first.id, second.id);
        library.merge_folders("Visuals", "Visuals").unwrap();
        assert!(
            library
                .folder_entries()
                .unwrap()
                .iter()
                .any(|entry| entry.name == "Visuals")
        );
        let _ = fs::remove_dir_all(root);
        let _ = fs::remove_dir_all(seed_dir);
    }

    #[test]
    fn rename_tag_preserves_order_groups_and_merges_starred_state() {
        let root = std::env::temp_dir().join(format!("aerie-rename-tag-{}", Uuid::new_v4()));
        let library_path = root.clone();
        let mut library = Library::open(root.clone()).unwrap();
        library.upsert_tag("alpha", true).unwrap();
        library.upsert_tag("beta", false).unwrap();
        library.upsert_tag("target", true).unwrap();
        library
            .save_tag_group(&TagGroup {
                id: "group-1".into(),
                name: "Synthetic group".into(),
                tags: vec!["alpha".into(), "beta".into()],
                color: None,
            })
            .unwrap();
        library.rename_tag("alpha", "gamma").unwrap();
        let entries = library.tag_entries().unwrap();
        let gamma = entries
            .iter()
            .find(|entry| entry.name == "gamma")
            .expect("renamed tag");
        assert!(gamma.starred);
        assert!(entries.iter().all(|entry| entry.name != "alpha"));
        let group = library.tag_groups().unwrap().into_iter().next().unwrap();
        assert_eq!(group.tags, vec!["beta".to_string(), "gamma".to_string()]);
        library.rename_tag("target", "gamma").unwrap();
        let entries = library.tag_entries().unwrap();
        assert!(entries.iter().filter(|entry| entry.name == "gamma").count() == 1);
        assert!(
            entries
                .iter()
                .find(|entry| entry.name == "gamma")
                .unwrap()
                .starred
        );
        library.rename_tag("gamma", "gamma").unwrap();
        assert!(
            library
                .tag_entries()
                .unwrap()
                .iter()
                .any(|entry| entry.name == "gamma")
        );
        drop(library);
        let reopened = Library::open(library_path).unwrap();
        let version: i64 = reopened
            .conn
            .query_row("PRAGMA user_version", [], |row| row.get(0))
            .unwrap();
        assert!(version >= 2);
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn corrupt_smart_folders_are_quarantined_and_saved_atomically() {
        let root = std::env::temp_dir().join(format!("aerie-smart-corrupt-{}", Uuid::new_v4()));
        let mut library = Library::open(root.clone()).unwrap();
        let path = root.join("smartfolders.json");
        fs::write(&path, b"{not valid json").unwrap();
        let folders = library.smart_folders().unwrap();
        assert!(!folders.is_empty());
        let quarantined = fs::read_dir(&root)
            .unwrap()
            .filter_map(std::result::Result::ok)
            .map(|entry| entry.path())
            .find(|path| {
                path.file_name()
                    .and_then(|name| name.to_str())
                    .is_some_and(|name| name.starts_with("smartfolders.json.corrupt-"))
            })
            .expect("corrupt state is preserved");
        assert_eq!(fs::read(&quarantined).unwrap(), b"{not valid json");
        let mut folder = default_smart_folders()[0].clone();
        folder.name = "Synthetic saved".into();
        library.save_smart_folder(&folder).unwrap();
        let saved = library.smart_folders().unwrap();
        assert!(saved.iter().any(|entry| entry.name == "Synthetic saved"));
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn migrates_legacy_folder_entries_for_folder_metadata() {
        let root =
            std::env::temp_dir().join(format!("aerie-folder-migration-test-{}", Uuid::new_v4()));
        fs::create_dir_all(&root).unwrap();
        {
            let conn = Connection::open(root.join("library.db")).unwrap();
            conn.execute_batch(
                "CREATE TABLE folder_entries (
                    id TEXT PRIMARY KEY,
                    name TEXT NOT NULL UNIQUE,
                    parent TEXT
                );",
            )
            .unwrap();
        }

        let library = Library::open(root.clone()).unwrap();
        assert!(library.folder_entries().unwrap().is_empty());
        let columns = library
            .conn
            .prepare("PRAGMA table_info(folder_entries)")
            .unwrap()
            .query_map([], |row| row.get::<_, String>(1))
            .unwrap()
            .collect::<std::result::Result<Vec<_>, _>>()
            .unwrap();
        for column in [
            "tags_json",
            "password",
            "password_tips",
            "cover_id",
            "order_by",
            "sort_increase",
        ] {
            assert!(columns.iter().any(|candidate| candidate == column));
        }
        let _ = fs::remove_dir_all(root);
    }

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
        assert_eq!(asset.palette.len(), asset.palette_ratios.len());
        let mut ordered = asset.clone();
        ordered.order.insert("folder".into(), 7.5);
        ordered.pinned.insert("folder".into(), 99);
        library.update_asset(&ordered).unwrap();
        let reloaded = library.assets().unwrap();
        assert_eq!(reloaded[0].order.get("folder"), Some(&7.5));
        assert_eq!(reloaded[0].palette_ratios, asset.palette_ratios);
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
            r#"{"folders":[{"id":"FOLDER1","name":"Inspiration","tags":["folder-auto"],"password":"c2VjcmV0","passwordTips":"hint","coverId":"ITEM001","orderBy":"MANUAL","sortIncrease":false,"children":[]}],"smartFolders":[{"id":"SMART1","name":"Best print","orderBy":"RATING","sortIncrease":false,"conditions":[{"match":"AND","boolean":"TRUE","rules":[{"property":"rating","method":"equal","value":"4"},{"property":"tags","method":"union","value":["print"]}]}],"children":[{"id":"SMART2","name":"Child print","conditions":[{"match":"OR","boolean":"TRUE","rules":[{"property":"tags","method":"intersection","value":["print"]}]}],"children":[]}]}],"tagsGroups":[{"id":"TG1","name":"Print groups","tags":["print","print-ready"],"color":"purple"}],"quickAccess":[{"type":"folder","id":"FOLDER1"}]}"#,
        )
        .unwrap();
        fs::write(eagle.join("tags.json"), r#"{"starredTags":["print"]}"#).unwrap();
        let image = image::RgbImage::from_fn(16, 16, |_x, _y| image::Rgb([200, 40, 60]));
        image.save(info.join("reference.png")).unwrap();
        image::RgbImage::from_fn(4, 4, |_x, _y| image::Rgb([20, 200, 90]))
            .save(info.join("_thumbnail.png"))
            .unwrap();
        fs::write(
            info.join("metadata.json"),
            r#"{"id":"ITEM001","name":"reference","ext":"png","tags":["red","print"],"folders":["FOLDER1"],"isDeleted":false,"url":"https://example.com/reference","attribution":"Synthetic Example Author","license":"CC0-1.0","annotation":"client reference","modificationTime":1760000000000,"comments":[{"id":"COMMENT1","annotation":"rect note","x":2.0,"y":3.0,"width":8.0,"height":6.0,"lastModified":1760000000000}],"star":4,"palettes":[{"color":[200,40,60],"ratio":72.5}],"order":{"FOLDER1":"123.5"},"pinned":{"FOLDER1":1760000000000},"duration":12.5,"bpm":128,"rawMetas":{"camera":"Test Camera","isoSpeed":"400","aperture":"f/2.8","focalLength":"35 mm","shutter":"1/125","timestamp":1760000000000,"cameraSerial":"XYZ"},"orientation":6,"thumbnailBG":"dark","customVendorField":{"nested":true}}"#,
        )
        .unwrap();

        let mut library = Library::open(root.clone()).unwrap();
        let report = library.import_eagle_library(&eagle).unwrap();
        assert_eq!(report.failed, 0, "{:?}", report.errors);
        assert_eq!(report.imported, 1);
        let asset = &report.assets[0];
        assert_eq!(asset.id, "ITEM001");
        assert_eq!(asset.name, "reference.png");
        assert!(asset.tags.contains(&"red".to_string()));
        assert!(asset.tags.contains(&"print".to_string()));
        assert!(asset.tags.contains(&"folder-auto".to_string()));
        assert_eq!(asset.folders, vec!["Inspiration"]);
        assert_eq!(asset.rating, 4);
        assert_eq!(asset.palette, vec!["#c8283c"]);
        assert_eq!(asset.palette_ratios, vec![72.5]);
        assert_eq!(asset.order.get("FOLDER1"), Some(&123.5));
        assert_eq!(asset.pinned.get("FOLDER1"), Some(&1760000000000));
        assert_eq!(asset.notes, "client reference");
        assert_eq!(asset.url, "https://example.com/reference");
        assert!(!asset.trashed);
        assert!(
            asset
                .thumbnail_path
                .as_ref()
                .is_some_and(|path| path.extension().is_some_and(|extension| extension == "png"))
        );
        let comments = library.comments(&asset.id).unwrap();
        assert_eq!(comments.len(), 1);
        assert_eq!(comments[0].text, "rect note");
        assert_eq!(comments[0].width, Some(8.0));
        let persisted = library.assets().unwrap();
        assert_eq!(persisted[0].url, "https://example.com/reference");
        assert_eq!(
            persisted[0].attribution.as_deref(),
            Some("Synthetic Example Author")
        );
        assert_eq!(persisted[0].license.as_deref(), Some("CC0-1.0"));
        let source = library.source_metadata(&asset.id).unwrap();
        assert_eq!(source.get("orientation").and_then(Value::as_i64), Some(6));
        assert_eq!(
            source
                .get("customVendorField")
                .and_then(|value| value.get("nested"))
                .and_then(Value::as_bool),
            Some(true)
        );
        let pack_path =
            std::env::temp_dir().join(format!("aerie-unknown-{}.eaglepack", Uuid::new_v4()));
        library.export_eaglepack(&persisted, &pack_path).unwrap();
        let pack_file = fs::File::open(&pack_path).unwrap();
        let mut archive = zip::ZipArchive::new(pack_file).unwrap();
        let mut exported_metadata = String::new();
        std::io::Read::read_to_string(
            &mut archive.by_name("ITEM001.info/metadata.json").unwrap(),
            &mut exported_metadata,
        )
        .unwrap();
        let exported: Value = serde_json::from_str(&exported_metadata).unwrap();
        assert_eq!(exported.get("orientation").and_then(Value::as_i64), Some(6));
        assert_eq!(
            exported.get("attribution").and_then(Value::as_str),
            Some("Synthetic Example Author")
        );
        assert_eq!(
            exported.get("license").and_then(Value::as_str),
            Some("CC0-1.0")
        );
        assert_eq!(
            exported
                .get("customVendorField")
                .and_then(|value| value.get("nested"))
                .and_then(Value::as_bool),
            Some(true)
        );
        assert_eq!(
            exported
                .get("rawMetas")
                .and_then(|value| value.get("cameraSerial"))
                .and_then(Value::as_str),
            Some("XYZ")
        );
        let _ = fs::remove_file(pack_path);
        let folder_entry = library
            .folder_entries()
            .unwrap()
            .into_iter()
            .find(|entry| entry.name == "Inspiration")
            .unwrap();
        let stored_password = folder_entry.password.as_deref().expect("hashed password");
        assert!(crate::folder_security::is_password_hash(stored_password));
        assert_ne!(stored_password, "c2VjcmV0");
        assert!(crate::folder_security::verify_password(
            stored_password,
            "secret"
        ));
        assert_eq!(folder_entry.password_tips.as_deref(), Some("hint"));
        assert_eq!(folder_entry.cover_id.as_deref(), Some("ITEM001"));
        assert_eq!(folder_entry.order_by.as_deref(), Some("MANUAL"));
        assert_eq!(folder_entry.sort_increase, Some(false));
        let smart_folders = library.smart_folders().unwrap();
        let parent = smart_folders
            .iter()
            .find(|folder| folder.name == "Best print")
            .expect("parent smart folder");
        assert_eq!(parent.conditions.len(), 1);
        assert_eq!(parent.conditions[0].match_mode, "AND");
        assert_eq!(parent.order_by.as_deref(), Some("RATING"));
        assert_eq!(parent.sort_increase, Some(false));
        let child = smart_folders
            .iter()
            .find(|folder| folder.name == "Child print")
            .expect("child smart folder");
        assert_eq!(child.parent.as_deref(), Some("SMART1"));
        let duplicates = std::collections::HashSet::new();
        assert!(child.matches_in_catalog(asset, &duplicates, &smart_folders));
        let group = library
            .tag_groups()
            .unwrap()
            .into_iter()
            .find(|group| group.id == "TG1")
            .expect("tag group");
        assert_eq!(group.color.as_deref(), Some("purple"));
        assert!(
            library
                .tag_entries()
                .unwrap()
                .into_iter()
                .any(|entry| entry.name == "print" && entry.starred)
        );
        assert_eq!(asset.duration_seconds, Some(12.5));
        assert_eq!(asset.bpm, Some(128.0));
        assert_eq!(asset.camera.as_deref(), Some("Test Camera"));
        assert_eq!(asset.iso, Some(400.0));
        assert_eq!(asset.aperture, Some(2.8));
        assert_eq!(asset.focal_length, Some(35.0));
        assert_eq!(asset.shutter_speed, Some(125.0));
        let _ = fs::remove_dir_all(root);
        let _ = fs::remove_dir_all(eagle);
    }

    fn finish_zip(writer: zip::ZipWriter<fs::File>) {
        writer.finish().unwrap();
    }

    fn crc32_test(bytes: &[u8]) -> u32 {
        let mut crc = 0xffff_ffff_u32;
        for byte in bytes {
            crc ^= u32::from(*byte);
            for _ in 0..8 {
                crc = if crc & 1 == 1 {
                    (crc >> 1) ^ 0xedb8_8320
                } else {
                    crc >> 1
                };
            }
        }
        !crc
    }

    fn push_u16(bytes: &mut Vec<u8>, value: u16) {
        bytes.extend(value.to_le_bytes());
    }

    fn push_u32(bytes: &mut Vec<u8>, value: u32) {
        bytes.extend(value.to_le_bytes());
    }

    fn stored_zip_fixture(entries: &[(&str, &[u8])]) -> Vec<u8> {
        let mut output = Vec::new();
        let mut central = Vec::new();
        for (name, data) in entries {
            let offset = output.len() as u32;
            let crc = crc32_test(data);
            push_u32(&mut output, 0x0403_4b50);
            push_u16(&mut output, 20);
            push_u16(&mut output, 0);
            push_u16(&mut output, 0);
            push_u16(&mut output, 0);
            push_u16(&mut output, 0);
            push_u32(&mut output, crc);
            push_u32(&mut output, data.len() as u32);
            push_u32(&mut output, data.len() as u32);
            push_u16(&mut output, name.len() as u16);
            push_u16(&mut output, 0);
            output.extend(name.as_bytes());
            output.extend(*data);

            push_u32(&mut central, 0x0201_4b50);
            push_u16(&mut central, 20);
            push_u16(&mut central, 20);
            push_u16(&mut central, 0);
            push_u16(&mut central, 0);
            push_u16(&mut central, 0);
            push_u16(&mut central, 0);
            push_u32(&mut central, crc);
            push_u32(&mut central, data.len() as u32);
            push_u32(&mut central, data.len() as u32);
            push_u16(&mut central, name.len() as u16);
            push_u16(&mut central, 0);
            push_u16(&mut central, 0);
            push_u16(&mut central, 0);
            push_u16(&mut central, 0);
            push_u32(&mut central, 0);
            push_u32(&mut central, offset);
            central.extend(name.as_bytes());
        }
        let central_offset = output.len() as u32;
        let central_size = central.len() as u32;
        output.extend(central);
        push_u32(&mut output, 0x0605_4b50);
        push_u16(&mut output, 0);
        push_u16(&mut output, 0);
        push_u16(&mut output, entries.len() as u16);
        push_u16(&mut output, entries.len() as u16);
        push_u32(&mut output, central_size);
        push_u32(&mut output, central_offset);
        push_u16(&mut output, 0);
        output
    }

    #[test]
    fn rejects_eaglepack_symlinks_and_repeated_targets_before_staging() {
        let root = std::env::temp_dir().join(format!("aerie-pack-attack-lib-{}", Uuid::new_v4()));
        let archive_path =
            std::env::temp_dir().join(format!("aerie-pack-attack-{}.eaglepack", Uuid::new_v4()));
        {
            let file = fs::File::create(&archive_path).unwrap();
            let mut writer = zip::ZipWriter::new(file);
            let options = zip::write::SimpleFileOptions::default();
            writer.start_file("pack.json", options).unwrap();
            writer.write_all(br#"{"folders":[]}"#).unwrap();
            writer
                .add_symlink("bad.info/evil", "../../outside", options)
                .unwrap();
            finish_zip(writer);
        }
        let mut library = Library::open(root.clone()).unwrap();
        let error = library.import_eaglepack(&archive_path).unwrap_err();
        assert!(format!("{error:#}").contains("symlink"));
        assert!(!root.join("incoming").exists());

        {
            let bytes = stored_zip_fixture(&[
                ("pack.json", br#"{"folders":[]}"#),
                ("a.info/file.txt", b"one"),
                ("a.info/file.txt", b"two"),
            ]);
            fs::write(&archive_path, bytes).unwrap();
        }
        let error = library.import_eaglepack(&archive_path).unwrap_err();
        assert!(format!("{error:#}").contains("repeats target"));
        assert!(!root.join("incoming").exists());
        let _ = fs::remove_dir_all(root);
        let _ = fs::remove_file(archive_path);
    }

    #[test]
    fn malformed_eaglepack_metadata_cleans_staging_without_importing() {
        let root = std::env::temp_dir().join(format!("aerie-pack-bad-lib-{}", Uuid::new_v4()));
        let archive_path =
            std::env::temp_dir().join(format!("aerie-pack-bad-{}.eaglepack", Uuid::new_v4()));
        {
            let file = fs::File::create(&archive_path).unwrap();
            let mut writer = zip::ZipWriter::new(file);
            let options = zip::write::SimpleFileOptions::default();
            writer.start_file("pack.json", options).unwrap();
            writer.write_all(b"{").unwrap();
            writer.start_file("bad.info/file.txt", options).unwrap();
            writer.write_all(b"benign synthetic fixture").unwrap();
            finish_zip(writer);
        }
        let mut library = Library::open(root.clone()).unwrap();
        let error = library.import_eaglepack(&archive_path).unwrap_err();
        assert!(format!("{error:#}").contains("malformed metadata"));
        assert_eq!(library.assets().unwrap().len(), 0);
        assert!(!root.join("incoming").exists());
        let _ = fs::remove_dir_all(root);
        let _ = fs::remove_file(archive_path);
    }

    #[test]
    fn rejects_high_ratio_archive_entry_without_oversized_payload() {
        let root = std::env::temp_dir().join(format!("aerie-pack-ratio-lib-{}", Uuid::new_v4()));
        let archive_path =
            std::env::temp_dir().join(format!("aerie-pack-ratio-{}.eaglepack", Uuid::new_v4()));
        {
            let file = fs::File::create(&archive_path).unwrap();
            let mut writer = zip::ZipWriter::new(file);
            let options = zip::write::SimpleFileOptions::default()
                .compression_method(zip::CompressionMethod::Deflated);
            writer.start_file("pack.json", options).unwrap();
            writer.write_all(br#"{"folders":[]}"#).unwrap();
            writer.start_file("a.info/zero.bin", options).unwrap();
            writer.write_all(&vec![0_u8; 2 * 1024 * 1024]).unwrap();
            finish_zip(writer);
        }
        let mut library = Library::open(root.clone()).unwrap();
        let error = library.import_eaglepack(&archive_path).unwrap_err();
        assert!(format!("{error:#}").contains("compression ratio"));
        assert!(!root.join("incoming").exists());
        let _ = fs::remove_dir_all(root);
        let _ = fs::remove_file(archive_path);
    }

    #[test]
    fn reconciles_interrupted_import_artifacts_without_deleting_committed_assets() {
        let root = std::env::temp_dir().join(format!("aerie-recovery-test-{}", Uuid::new_v4()));
        fs::create_dir_all(root.join("objects")).unwrap();
        fs::create_dir_all(root.join("thumbnails")).unwrap();
        fs::write(root.join("objects").join("orphan.png"), b"partial").unwrap();
        fs::write(root.join("thumbnails").join("orphan.jpg"), b"partial").unwrap();
        fs::write(
            root.join("objects").join(".pending-import-orphan.json"),
            r#"{"kind":"import","id":"orphan","extension":"png"}"#,
        )
        .unwrap();
        let library = Library::open(root.clone()).unwrap();
        assert!(!root.join("objects").join("orphan.png").exists());
        assert!(!root.join("thumbnails").join("orphan.jpg").exists());
        assert!(
            !root
                .join("objects")
                .join(".pending-import-orphan.json")
                .exists()
        );
        drop(library);
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn portable_backup_restore_rebases_paths_and_preserves_source_sentinel() {
        let root_a = std::env::temp_dir().join(format!("aerie-portable-a-{}", Uuid::new_v4()));
        let root_b = std::env::temp_dir().join(format!("aerie-portable-b-{}", Uuid::new_v4()));
        let seed_dir = std::env::temp_dir().join(format!("aerie-portable-seed-{}", Uuid::new_v4()));
        let backup = std::env::temp_dir().join(format!("aerie-portable-backup-{}", Uuid::new_v4()));
        fs::create_dir_all(&seed_dir).unwrap();
        let seed = seed_dir.join("portable.png");
        image::RgbImage::from_fn(20, 10, |x, _y| {
            if x < 10 {
                image::Rgb([255, 0, 0])
            } else {
                image::Rgb([0, 0, 255])
            }
        })
        .save(&seed)
        .unwrap();
        let mut library_a = Library::open(root_a.clone()).unwrap();
        let asset = library_a.import_paths(&[seed]).unwrap().assets[0].clone();
        let stored_managed: String = library_a
            .conn
            .query_row(
                "SELECT managed_path FROM assets WHERE id=?1",
                params![asset.id],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(stored_managed, format!("objects/{}.png", asset.id));
        library_a.transform_image(&asset.id, "rotate90").unwrap();
        library_a.backup_to(&backup).unwrap();
        let source_sentinel = fs::read(&asset.managed_path).unwrap();
        drop(library_a);

        Library::restore_backup(&backup, &root_b).unwrap();
        let mut library_b = Library::open(root_b.clone()).unwrap();
        let restored = library_b
            .assets()
            .unwrap()
            .into_iter()
            .find(|candidate| candidate.id == asset.id)
            .unwrap();
        assert!(restored.managed_path.starts_with(&root_b));
        assert!(!restored.managed_path.starts_with(&root_a));
        let undone = library_b.undo_image_edit(&asset.id).unwrap();
        assert!(undone.managed_path.starts_with(&root_b));
        assert_eq!(fs::read(&asset.managed_path).unwrap(), source_sentinel);
        let stored_b: String = library_b
            .conn
            .query_row(
                "SELECT managed_path FROM assets WHERE id=?1",
                params![asset.id],
                |row| row.get(0),
            )
            .unwrap();
        assert!(stored_b.starts_with("objects/"), "{stored_b}");
        let sidecar: Value = serde_json::from_slice(
            &fs::read(root_b.join("metadata").join(format!("{}.json", asset.id))).unwrap(),
        )
        .unwrap();
        assert!(
            sidecar["managed_path"]
                .as_str()
                .unwrap_or_default()
                .starts_with("objects/"),
            "{sidecar}"
        );
        let manifest: Value =
            serde_json::from_slice(&fs::read(backup.join("backup-manifest.json")).unwrap())
                .unwrap();
        assert!(manifest["files"].as_array().unwrap().iter().any(|entry| {
            entry["path"].as_str() == Some(&format!("objects/{}.png", asset.id))
                && entry["sha256"]
                    .as_str()
                    .is_some_and(|hash| hash.len() == 64)
        }));
        drop(library_b);
        fs::remove_dir_all(&root_a).unwrap();
        let library_b = Library::open(root_b.clone()).unwrap();
        let restored = library_b
            .assets()
            .unwrap()
            .into_iter()
            .find(|candidate| candidate.id == asset.id)
            .unwrap();
        assert!(fs::read(&restored.managed_path).unwrap().len() > 100);
        let _ = fs::remove_dir_all(root_b);
        let _ = fs::remove_dir_all(seed_dir);
        let _ = fs::remove_dir_all(backup);
    }

    #[test]
    fn legacy_absolute_paths_migrate_portably_and_unsafe_paths_fail_closed() {
        let root = std::env::temp_dir().join(format!("aerie-legacy-paths-{}", Uuid::new_v4()));
        let seed_dir = std::env::temp_dir().join(format!("aerie-legacy-seed-{}", Uuid::new_v4()));
        fs::create_dir_all(&seed_dir).unwrap();
        let seed = seed_dir.join("legacy.png");
        image::RgbImage::from_pixel(4, 4, image::Rgb([8, 8, 8]))
            .save(&seed)
            .unwrap();
        let mut library = Library::open(root.clone()).unwrap();
        let asset = library.import_paths(&[seed]).unwrap().assets[0].clone();
        let absolute = asset.managed_path.display().to_string();
        library
            .conn
            .execute(
                "UPDATE assets SET managed_path=?2 WHERE id=?1",
                params![asset.id, absolute],
            )
            .unwrap();
        drop(library);
        let library = Library::open(root.clone()).unwrap();
        let stored: String = library
            .conn
            .query_row(
                "SELECT managed_path FROM assets WHERE id=?1",
                params![asset.id],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(stored, format!("objects/{}.png", asset.id));
        drop(library);

        let bad_root =
            std::env::temp_dir().join(format!("aerie-bad-legacy-paths-{}", Uuid::new_v4()));
        let mut bad = Library::open(bad_root.clone()).unwrap();
        let bad_asset = bad
            .import_paths(&[seed_dir.join("legacy.png")])
            .unwrap()
            .assets[0]
            .clone();
        bad.conn
            .execute(
                "UPDATE assets SET managed_path='/etc/passwd' WHERE id=?1",
                params![bad_asset.id],
            )
            .unwrap();
        drop(bad);
        assert!(Library::open(bad_root.clone()).is_err());
        let _ = fs::remove_dir_all(root);
        let _ = fs::remove_dir_all(seed_dir);
        let _ = fs::remove_dir_all(bad_root);
    }

    #[test]
    fn backup_rejects_nested_destination_and_restore_rejects_tampered_manifest_bytes() {
        let root = std::env::temp_dir().join(format!("aerie-backup-guard-{}", Uuid::new_v4()));
        let seed_dir =
            std::env::temp_dir().join(format!("aerie-backup-guard-seed-{}", Uuid::new_v4()));
        fs::create_dir_all(&seed_dir).unwrap();
        let seed = seed_dir.join("guard.png");
        image::RgbImage::from_pixel(8, 8, image::Rgb([1, 2, 3]))
            .save(&seed)
            .unwrap();
        let mut library = Library::open(root.clone()).unwrap();
        let asset = library.import_paths(&[seed]).unwrap().assets[0].clone();
        let nested = root.join("nested-backup");
        assert!(library.backup_to(&nested).is_err());
        assert!(!nested.exists());
        let cancelled_target =
            std::env::temp_dir().join(format!("aerie-backup-cancelled-{}", Uuid::new_v4()));
        let control = Arc::new(ImportControl::default());
        control.cancel();
        assert!(
            library
                .backup_to_with_control(&cancelled_target, Some(control))
                .is_err()
        );
        assert!(!cancelled_target.exists());
        let backup = std::env::temp_dir().join(format!("aerie-backup-tamper-{}", Uuid::new_v4()));
        library.backup_to(&backup).unwrap();
        let object = backup.join("objects").join(format!("{}.png", asset.id));
        let mut bytes = fs::read(&object).unwrap();
        bytes[0] ^= 0xff;
        fs::write(&object, bytes).unwrap();
        let restore_target =
            std::env::temp_dir().join(format!("aerie-restore-tamper-{}", Uuid::new_v4()));
        assert!(Library::restore_backup(&backup, &restore_target).is_err());
        assert!(!restore_target.exists());
        drop(library);
        let _ = fs::remove_dir_all(root);
        let _ = fs::remove_dir_all(seed_dir);
        let _ = fs::remove_dir_all(backup);
    }

    #[test]
    fn eagle_import_rejects_traversal_original_names() {
        let root = std::env::temp_dir().join(format!("aerie-traversal-root-{}", Uuid::new_v4()));
        let eagle = std::env::temp_dir().join(format!("EagleTraversal-{}.library", Uuid::new_v4()));
        let info = eagle.join("images").join("ITEM001.info");
        fs::create_dir_all(&info).unwrap();
        fs::write(eagle.join("metadata.json"), r#"{"folders":[]}"#).unwrap();
        image::RgbImage::from_pixel(8, 8, image::Rgb([9, 9, 9]))
            .save(eagle.join("images").join("evil.png"))
            .unwrap();
        fs::write(
            info.join("metadata.json"),
            r#"{"id":"ITEM001","name":"../evil","ext":"png"}"#,
        )
        .unwrap();
        let mut library = Library::open(root.clone()).unwrap();
        let report = library.import_eagle_library(&eagle).unwrap();
        assert_eq!(report.imported, 0);
        assert_eq!(report.failed, 1);
        assert!(library.assets().unwrap().is_empty());
        let _ = fs::remove_dir_all(root);
        let _ = fs::remove_dir_all(eagle);
    }

    #[test]
    fn csv_export_has_raw_and_spreadsheet_safe_modes() {
        let root = std::env::temp_dir().join(format!("aerie-csv-safe-{}", Uuid::new_v4()));
        let seed_dir = std::env::temp_dir().join(format!("aerie-csv-seed-{}", Uuid::new_v4()));
        fs::create_dir_all(&seed_dir).unwrap();
        let seed = seed_dir.join("formula.png");
        image::RgbImage::from_pixel(4, 4, image::Rgb([4, 4, 4]))
            .save(&seed)
            .unwrap();
        let mut library = Library::open(root.clone()).unwrap();
        let mut asset = library.import_paths(&[seed]).unwrap().assets[0].clone();
        asset.name = "=HYPERLINK(\"https://example.invalid\")".into();
        let raw = asset_metadata_csv(&[asset.clone()]);
        let safe = asset_metadata_csv_spreadsheet_safe(&[asset]);
        assert!(raw.contains(",\"=HYPERLINK("));
        assert!(safe.contains(",\"'=HYPERLINK("));
        let _ = fs::remove_dir_all(root);
        let _ = fs::remove_dir_all(seed_dir);
    }

    #[test]
    fn eaglepack_export_refuses_overwrite_and_precancelled_export_leaves_no_file() {
        let root = std::env::temp_dir().join(format!("aerie-pack-nooverwrite-{}", Uuid::new_v4()));
        let seed_dir =
            std::env::temp_dir().join(format!("aerie-pack-nooverwrite-seed-{}", Uuid::new_v4()));
        fs::create_dir_all(&seed_dir).unwrap();
        let seed = seed_dir.join("pack.png");
        image::RgbImage::from_pixel(8, 8, image::Rgb([3, 4, 5]))
            .save(&seed)
            .unwrap();
        let mut library = Library::open(root.clone()).unwrap();
        let asset = library.import_paths(&[seed]).unwrap().assets[0].clone();
        let pack = seed_dir.join("selection.eaglepack");
        library.export_eaglepack(&[asset.clone()], &pack).unwrap();
        let original = fs::read(&pack).unwrap();
        assert!(library.export_eaglepack(&[asset.clone()], &pack).is_err());
        assert_eq!(fs::read(&pack).unwrap(), original);
        let collision_recovery = unique_export_path(&seed_dir, "selection.eaglepack");
        assert_eq!(
            collision_recovery
                .file_name()
                .and_then(|name| name.to_str()),
            Some("selection-02.eaglepack")
        );
        library
            .export_eaglepack(&[asset.clone()], &collision_recovery)
            .unwrap();
        assert!(collision_recovery.is_file());
        assert_eq!(fs::read(&pack).unwrap(), original);
        let cancelled = seed_dir.join("cancelled.eaglepack");
        let control = Arc::new(ImportControl::default());
        control.cancel();
        assert!(
            library
                .export_eaglepack_with_control(&[asset], &cancelled, Some(control))
                .is_err()
        );
        assert!(!cancelled.exists());
        assert_eq!(
            fs::read_dir(&seed_dir)
                .unwrap()
                .filter_map(|entry| entry.ok())
                .filter(|entry| entry
                    .file_name()
                    .to_string_lossy()
                    .contains(".aerie-writing-"))
                .count(),
            0
        );
        let _ = fs::remove_dir_all(root);
        let _ = fs::remove_dir_all(seed_dir);
    }

    #[test]
    fn read_only_library_connection_can_export_eaglepack() {
        let root = std::env::temp_dir().join(format!("aerie-pack-readonly-{}", Uuid::new_v4()));
        let output =
            std::env::temp_dir().join(format!("aerie-pack-readonly-out-{}", Uuid::new_v4()));
        fs::create_dir_all(&output).unwrap();
        let seed = output.join("readonly.png");
        image::RgbImage::from_pixel(8, 8, image::Rgb([9, 8, 7]))
            .save(&seed)
            .unwrap();
        let mut library = Library::open(root.clone()).unwrap();
        let asset = library.import_paths(&[seed.clone()]).unwrap().assets[0].clone();
        let read_only = Library::open_read_only(root.clone()).unwrap();
        let pack = output.join("readonly.eaglepack");
        read_only.export_eaglepack(&[asset], &pack).unwrap();
        assert!(pack.is_file());
        let _ = fs::remove_dir_all(root);
        let _ = fs::remove_dir_all(output);
    }

    #[test]
    fn eaglepack_cancel_during_write_retries_and_verifies_content_hash() {
        let root = std::env::temp_dir().join(format!("aerie-pack-cancel-{}", Uuid::new_v4()));
        let output = std::env::temp_dir().join(format!("aerie-pack-cancel-out-{}", Uuid::new_v4()));
        let seed_dir =
            std::env::temp_dir().join(format!("aerie-pack-cancel-seed-{}", Uuid::new_v4()));
        fs::create_dir_all(&output).unwrap();
        fs::create_dir_all(&seed_dir).unwrap();
        let seed = seed_dir.join("noise.png");
        image::RgbImage::from_fn(1536, 1536, |x, y| {
            let value = x
                .wrapping_mul(1_664_525)
                .wrapping_add(y.wrapping_mul(1_013_904_223))
                .wrapping_add(42);
            image::Rgb([
                (value & 0xff) as u8,
                ((value >> 8) & 0xff) as u8,
                ((value >> 16) & 0xff) as u8,
            ])
        })
        .save(&seed)
        .unwrap();
        let mut library = Library::open(root.clone()).unwrap();
        let asset = library.import_paths(&[seed]).unwrap().assets[0].clone();
        let (_, source_hash) = sha256_file(&asset.managed_path).unwrap();
        let sentinel = output.join("sentinel.txt");
        let sentinel_bytes = b"do not remove unrelated export files".to_vec();
        fs::write(&sentinel, &sentinel_bytes).unwrap();
        let pack = output.join("selection.eaglepack");
        let control = Arc::new(ImportControl::default());
        let saw_write = AtomicBool::new(false);
        let cancel_during_write = |copied: u64| {
            if copied > 0 {
                saw_write.store(true, AtomicOrdering::Relaxed);
                control.cancel();
            }
        };
        let error = library
            .export_eaglepack_with_control_and_write_progress(
                &[asset.clone()],
                &pack,
                Some(control.clone()),
                Some(&cancel_during_write),
            )
            .unwrap_err();
        assert!(error.to_string().contains("export cancelled"));
        assert!(saw_write.load(AtomicOrdering::Relaxed));
        assert!(!pack.exists());
        assert_eq!(fs::read(&sentinel).unwrap(), sentinel_bytes);
        assert_eq!(control.progress(), (0, 1));
        assert_eq!(
            fs::read_dir(&output)
                .unwrap()
                .filter_map(|entry| entry.ok())
                .filter(|entry| entry
                    .file_name()
                    .to_string_lossy()
                    .starts_with(".aerie-writing-"))
                .count(),
            0
        );

        let retry_control = Arc::new(ImportControl::default());
        library
            .export_eaglepack_with_control(&[asset.clone()], &pack, Some(retry_control.clone()))
            .unwrap();
        assert!(pack.is_file());
        assert_eq!(retry_control.progress(), (1, 1));
        assert_eq!(fs::read(&sentinel).unwrap(), sentinel_bytes);
        let archive_file = fs::File::open(&pack).unwrap();
        let mut archive = zip::ZipArchive::new(archive_file).unwrap();
        let mut exported_original = Vec::new();
        std::io::Read::read_to_end(
            &mut archive
                .by_name(&format!("{}.info/noise.png", asset.id))
                .expect("exported original"),
            &mut exported_original,
        )
        .unwrap();
        assert_eq!(hex::encode(Sha256::digest(&exported_original)), source_hash);
        assert!(archive.by_name("pack.json").is_ok());
        assert!(
            archive
                .by_name(&format!("{}.info/_thumbnail.png", asset.id))
                .is_ok()
        );
        assert_eq!(
            fs::read_dir(&output)
                .unwrap()
                .filter_map(|entry| entry.ok())
                .filter(|entry| entry
                    .file_name()
                    .to_string_lossy()
                    .starts_with(".aerie-writing-"))
                .count(),
            0
        );
        let _ = fs::remove_dir_all(root);
        let _ = fs::remove_dir_all(output);
        let _ = fs::remove_dir_all(seed_dir);
    }

    #[test]
    fn eaglepack_source_error_preserves_destination_and_retry_recovers() {
        let root = std::env::temp_dir().join(format!("aerie-pack-error-{}", Uuid::new_v4()));
        let output = std::env::temp_dir().join(format!("aerie-pack-error-out-{}", Uuid::new_v4()));
        let seed_dir =
            std::env::temp_dir().join(format!("aerie-pack-error-seed-{}", Uuid::new_v4()));
        fs::create_dir_all(&output).unwrap();
        fs::create_dir_all(&seed_dir).unwrap();
        let seed = seed_dir.join("recover.png");
        image::RgbImage::from_pixel(24, 24, image::Rgb([20, 120, 220]))
            .save(&seed)
            .unwrap();
        let mut library = Library::open(root.clone()).unwrap();
        let asset = library.import_paths(&[seed]).unwrap().assets[0].clone();
        let original_bytes = fs::read(&asset.managed_path).unwrap();
        let sentinel = output.join("sentinel.bin");
        let sentinel_bytes = b"sentinel".to_vec();
        fs::write(&sentinel, &sentinel_bytes).unwrap();
        fs::remove_file(&asset.managed_path).unwrap();
        let pack = output.join("selection.eaglepack");
        assert!(
            library
                .export_eaglepack_with_control(
                    &[asset.clone()],
                    &pack,
                    Some(Arc::new(ImportControl::default())),
                )
                .is_err()
        );
        assert!(!pack.exists());
        assert_eq!(fs::read(&sentinel).unwrap(), sentinel_bytes);
        fs::write(&asset.managed_path, &original_bytes).unwrap();
        library
            .export_eaglepack_with_control(
                &[asset.clone()],
                &pack,
                Some(Arc::new(ImportControl::default())),
            )
            .unwrap();
        assert!(pack.is_file());
        assert_eq!(fs::read(&sentinel).unwrap(), sentinel_bytes);
        assert_eq!(
            fs::read_dir(&output)
                .unwrap()
                .filter_map(|entry| entry.ok())
                .filter(|entry| entry
                    .file_name()
                    .to_string_lossy()
                    .starts_with(".aerie-writing-"))
                .count(),
            0
        );
        let _ = fs::remove_dir_all(root);
        let _ = fs::remove_dir_all(output);
        let _ = fs::remove_dir_all(seed_dir);
    }

    #[test]
    fn bundle_cancel_during_original_copy_retries_and_verifies_all_formats() {
        let root = std::env::temp_dir().join(format!("aerie-bundle-cancel-{}", Uuid::new_v4()));
        let output =
            std::env::temp_dir().join(format!("aerie-bundle-cancel-out-{}", Uuid::new_v4()));
        let seed_dir =
            std::env::temp_dir().join(format!("aerie-bundle-cancel-seed-{}", Uuid::new_v4()));
        fs::create_dir_all(&output).unwrap();
        fs::create_dir_all(&seed_dir).unwrap();
        let seed = seed_dir.join("bundle-noise.png");
        image::RgbImage::from_pixel(24, 24, image::Rgb([80, 20, 120]))
            .save(&seed)
            .unwrap();
        let mut library = Library::open(root.clone()).unwrap();
        let asset = library.import_paths(&[seed]).unwrap().assets[0].clone();
        let large_bytes = (0..3 * 1024 * 1024 + 17)
            .map(|index| ((index * 31 + 7) % 251) as u8)
            .collect::<Vec<_>>();
        fs::write(&asset.managed_path, &large_bytes).unwrap();
        let source_hash = hex::encode(Sha256::digest(&large_bytes));
        let sentinel = output.join("sentinel.txt");
        let sentinel_bytes = b"bundle sentinel".to_vec();
        fs::write(&sentinel, &sentinel_bytes).unwrap();
        let csv_target = output.join("metadata.csv");
        let original_target = output.join(&asset.name);
        let pack_target = output.join("selection.eaglepack");
        let eagle_library_target = output.join("eagle-library");
        let jobs = vec![
            BundleExportJob {
                kind: BundleExportJobKind::MetadataCsv {
                    assets: vec![asset.clone()],
                    target: csv_target.clone(),
                },
                label: "metadata.csv".into(),
            },
            BundleExportJob {
                kind: BundleExportJobKind::OriginalFile {
                    source: asset.managed_path.clone(),
                    target: original_target.clone(),
                },
                label: asset.name.clone(),
            },
            BundleExportJob {
                kind: BundleExportJobKind::Eaglepack {
                    assets: vec![asset.clone()],
                    target: pack_target.clone(),
                },
                label: "selection.eaglepack".into(),
            },
            BundleExportJob {
                kind: BundleExportJobKind::EagleLibrary {
                    assets: vec![asset.clone()],
                    target: eagle_library_target.clone(),
                },
                label: "eagle-library".into(),
            },
        ];
        let control = Arc::new(ImportControl::default());
        let saw_write = AtomicBool::new(false);
        let cancel_during_copy = |copied: u64| {
            if copied > 0 {
                saw_write.store(true, AtomicOrdering::Relaxed);
                control.cancel();
            }
        };
        let report = library.export_bundle_jobs_with_control_and_write_progress(
            &jobs,
            Some(control.clone()),
            Some(&cancel_during_copy),
        );
        assert!(report.cancelled);
        assert!(saw_write.load(AtomicOrdering::Relaxed));
        assert_eq!(report.exported, 1);
        assert_eq!(report.remaining_indices, vec![1, 2, 3]);
        assert_eq!(control.progress(), (1, 4));
        assert!(csv_target.is_file());
        assert!(!original_target.exists());
        assert!(!pack_target.exists());
        assert!(!eagle_library_target.exists());
        assert_eq!(fs::read(&sentinel).unwrap(), sentinel_bytes);
        assert_eq!(
            fs::read_dir(&output)
                .unwrap()
                .filter_map(|entry| entry.ok())
                .filter(|entry| entry.file_name().to_string_lossy().starts_with(".aerie"))
                .count(),
            0
        );

        let retry_jobs = report
            .retry_indices()
            .iter()
            .filter_map(|index| jobs.get(*index).cloned())
            .collect::<Vec<_>>();
        let retry_control = Arc::new(ImportControl::default());
        let read_only = Library::open_read_only(root.clone()).unwrap();
        let retry =
            read_only.export_bundle_jobs_with_control(&retry_jobs, Some(retry_control.clone()));
        assert!(!retry.cancelled, "{:?}", retry.errors);
        assert_eq!(retry.failed, 0, "{:?}", retry.errors);
        assert_eq!(retry.exported, 3);
        assert_eq!(retry_control.progress(), (3, 3));
        assert_eq!(
            hex::encode(Sha256::digest(fs::read(&original_target).unwrap())),
            source_hash
        );
        assert!(fs::read_to_string(&csv_target).unwrap().contains(&asset.id));

        let archive_file = fs::File::open(&pack_target).unwrap();
        let mut archive = zip::ZipArchive::new(archive_file).unwrap();
        let archive_name = safe_archive_file_name(&asset);
        let original_entry = format!("{}.info/{archive_name}", asset.id);
        let mut exported_original = Vec::new();
        std::io::Read::read_to_end(
            &mut archive
                .by_name(&original_entry)
                .expect("bundle original entry"),
            &mut exported_original,
        )
        .unwrap();
        assert_eq!(hex::encode(Sha256::digest(&exported_original)), source_hash);
        assert!(archive.by_name("pack.json").is_ok());
        assert!(
            archive
                .by_name(&format!("{}.info/_thumbnail.png", asset.id))
                .is_ok()
        );

        let library_original = eagle_library_target
            .join("images")
            .join(format!("{}.info", asset.id))
            .join(&archive_name);
        assert_eq!(
            hex::encode(Sha256::digest(fs::read(&library_original).unwrap())),
            source_hash
        );
        assert!(eagle_library_target.join("metadata.json").is_file());
        assert!(eagle_library_target.join("tags.json").is_file());
        assert_eq!(fs::read(&sentinel).unwrap(), sentinel_bytes);
        assert_eq!(
            fs::read_dir(&output)
                .unwrap()
                .filter_map(|entry| entry.ok())
                .filter(|entry| entry.file_name().to_string_lossy().starts_with(".aerie"))
                .count(),
            0
        );
        let _ = fs::remove_dir_all(root);
        let _ = fs::remove_dir_all(output);
        let _ = fs::remove_dir_all(seed_dir);
    }

    #[test]
    fn bundle_collision_and_missing_source_retry_recover_without_overwrite() {
        let root = std::env::temp_dir().join(format!("aerie-bundle-error-{}", Uuid::new_v4()));
        let output =
            std::env::temp_dir().join(format!("aerie-bundle-error-out-{}", Uuid::new_v4()));
        let seed_dir =
            std::env::temp_dir().join(format!("aerie-bundle-error-seed-{}", Uuid::new_v4()));
        fs::create_dir_all(&output).unwrap();
        fs::create_dir_all(&seed_dir).unwrap();
        let seed = seed_dir.join("recover-bundle.png");
        image::RgbImage::from_pixel(16, 16, image::Rgb([1, 90, 180]))
            .save(&seed)
            .unwrap();
        let mut library = Library::open(root.clone()).unwrap();
        let asset = library.import_paths(&[seed]).unwrap().assets[0].clone();
        let original_bytes = fs::read(&asset.managed_path).unwrap();
        let source_hash = hex::encode(Sha256::digest(&original_bytes));

        let missing_target = output.join("missing-recovery.png");
        let missing_job = vec![BundleExportJob {
            kind: BundleExportJobKind::OriginalFile {
                source: asset.managed_path.clone(),
                target: missing_target.clone(),
            },
            label: "missing-recovery.png".into(),
        }];
        fs::remove_file(&asset.managed_path).unwrap();
        let report = library.export_bundle_jobs_with_control(&missing_job, None);
        assert_eq!(report.failed, 1);
        assert!(!missing_target.exists());
        fs::write(&asset.managed_path, &original_bytes).unwrap();
        let retry = library.export_bundle_jobs_with_control(&missing_job, None);
        assert_eq!(retry.failed, 0, "{:?}", retry.errors);
        assert_eq!(
            hex::encode(Sha256::digest(fs::read(&missing_target).unwrap())),
            source_hash
        );

        let collision_target = output.join("collision.png");
        let collision_bytes = b"existing destination".to_vec();
        fs::write(&collision_target, &collision_bytes).unwrap();
        let collision_job = vec![BundleExportJob {
            kind: BundleExportJobKind::OriginalFile {
                source: asset.managed_path.clone(),
                target: collision_target.clone(),
            },
            label: "collision.png".into(),
        }];
        let report = library.export_bundle_jobs_with_control(&collision_job, None);
        assert_eq!(report.failed, 1);
        assert!(report.errors[0].contains("already exists"));
        assert_eq!(fs::read(&collision_target).unwrap(), collision_bytes);
        fs::remove_file(&collision_target).unwrap();
        let retry = library.export_bundle_jobs_with_control(&collision_job, None);
        assert_eq!(retry.failed, 0, "{:?}", retry.errors);
        assert_eq!(
            hex::encode(Sha256::digest(fs::read(&collision_target).unwrap())),
            source_hash
        );

        let library_target = output.join("eagle-library");
        fs::create_dir_all(&library_target).unwrap();
        let library_sentinel = library_target.join("sentinel.txt");
        fs::write(&library_sentinel, b"existing library").unwrap();
        let library_job = vec![BundleExportJob {
            kind: BundleExportJobKind::EagleLibrary {
                assets: vec![asset.clone()],
                target: library_target.clone(),
            },
            label: "eagle-library".into(),
        }];
        let report = library.export_bundle_jobs_with_control(&library_job, None);
        assert_eq!(report.failed, 1);
        assert_eq!(fs::read(&library_sentinel).unwrap(), b"existing library");
        fs::remove_dir_all(&library_target).unwrap();
        let retry = library.export_bundle_jobs_with_control(&library_job, None);
        assert_eq!(retry.failed, 0, "{:?}", retry.errors);
        assert!(library_target.join("metadata.json").is_file());
        assert_eq!(
            fs::read_dir(&output)
                .unwrap()
                .filter_map(|entry| entry.ok())
                .filter(|entry| entry.file_name().to_string_lossy().starts_with(".aerie"))
                .count(),
            0
        );
        let _ = fs::remove_dir_all(root);
        let _ = fs::remove_dir_all(output);
        let _ = fs::remove_dir_all(seed_dir);
    }

    #[test]
    fn invalid_or_absent_imported_subtitles_preserve_existing_sidecar() {
        let root = std::env::temp_dir().join(format!("aerie-subtitle-reimport-{}", Uuid::new_v4()));
        let eagle = std::env::temp_dir().join(format!("EagleSubtitle-{}.library", Uuid::new_v4()));
        let info = eagle.join("images").join("ITEMSUB.info");
        fs::create_dir_all(&info).unwrap();
        fs::write(eagle.join("metadata.json"), r#"{"folders":[]}"#).unwrap();
        image::RgbImage::from_pixel(8, 8, image::Rgb([6, 7, 8]))
            .save(info.join("video.png"))
            .unwrap();
        let valid = "1\n00:00:00,200 --> 00:00:01,500\nPreserved subtitle\n";
        fs::write(info.join("video.srt"), valid).unwrap();
        fs::write(
            info.join("metadata.json"),
            r#"{"id":"ITEMSUB","name":"video","ext":"png"}"#,
        )
        .unwrap();
        let mut library = Library::open(root.clone()).unwrap();
        let report = library.import_eagle_library(&eagle).unwrap();
        assert_eq!(report.failed, 0, "{:?}", report.errors);
        let asset = report.assets[0].clone();
        let sidecar = asset
            .managed_path
            .parent()
            .unwrap()
            .join(format!("{}.subtitles.srt", asset.id));
        assert_eq!(fs::read_to_string(&sidecar).unwrap(), valid);

        fs::write(info.join("video.srt"), "not a subtitle file").unwrap();
        let report = library.import_eagle_library(&eagle).unwrap();
        assert_eq!(report.failed, 0, "{:?}", report.errors);
        assert_eq!(fs::read_to_string(&sidecar).unwrap(), valid);

        fs::remove_file(info.join("video.srt")).unwrap();
        let report = library.import_eagle_library(&eagle).unwrap();
        assert_eq!(report.failed, 0, "{:?}", report.errors);
        assert_eq!(fs::read_to_string(&sidecar).unwrap(), valid);

        let duplicate = library.duplicate_asset(&asset.id).unwrap();
        let duplicate_sidecar = root
            .join("objects")
            .join(format!("{}.subtitles.srt", duplicate.id));
        assert_eq!(fs::read_to_string(&duplicate_sidecar).unwrap(), valid);
        library.remove_forever(&asset).unwrap();
        assert!(!sidecar.exists());
        assert!(duplicate_sidecar.exists());
        let _ = fs::remove_dir_all(root);
        let _ = fs::remove_dir_all(eagle);
    }

    #[test]
    fn backups_use_online_sqlite_snapshot_and_open_as_library() {
        let root = std::env::temp_dir().join(format!("aerie-backup-source-{}", Uuid::new_v4()));
        let seed_dir = std::env::temp_dir().join(format!("aerie-backup-seed-{}", Uuid::new_v4()));
        let backup = std::env::temp_dir().join(format!("aerie-backup-target-{}", Uuid::new_v4()));
        fs::create_dir_all(&seed_dir).unwrap();
        let seed = seed_dir.join("backup.png");
        image::RgbImage::from_fn(8, 8, |_x, _y| image::Rgb([20, 200, 80]))
            .save(&seed)
            .unwrap();
        let mut library = Library::open(root.clone()).unwrap();
        let report = library.import_paths(&[seed]).unwrap();
        let asset_id = report.assets[0].id.clone();
        library.backup_to(&backup).unwrap();
        assert!(backup.join("backup-manifest.json").is_file());
        assert!(backup.join("objects").is_dir());
        let backup_library = Library::open(backup.clone()).unwrap();
        let assets = backup_library.assets().unwrap();
        assert_eq!(assets.len(), 1);
        assert_eq!(assets[0].id, asset_id);
        let integrity: String = backup_library
            .conn
            .query_row("PRAGMA integrity_check", [], |row| row.get(0))
            .unwrap();
        assert_eq!(integrity, "ok");
        let _ = fs::remove_dir_all(root);
        let _ = fs::remove_dir_all(seed_dir);
        let _ = fs::remove_dir_all(backup);
    }

    #[test]
    fn restores_verified_backup_after_explicit_replace() {
        let root = std::env::temp_dir().join(format!("aerie-restore-root-{}", Uuid::new_v4()));
        let seed_dir = std::env::temp_dir().join(format!("aerie-restore-seed-{}", Uuid::new_v4()));
        let backup = std::env::temp_dir().join(format!("aerie-restore-backup-{}", Uuid::new_v4()));
        fs::create_dir_all(&seed_dir).unwrap();
        let first = seed_dir.join("first.png");
        let second = seed_dir.join("second.png");
        image::RgbImage::from_fn(8, 8, |_x, _y| image::Rgb([20, 200, 80]))
            .save(&first)
            .unwrap();
        image::RgbImage::from_fn(8, 8, |_x, _y| image::Rgb([200, 20, 80]))
            .save(&second)
            .unwrap();
        let mut library = Library::open(root.clone()).unwrap();
        library.import_paths(&[first]).unwrap();
        library.backup_to(&backup).unwrap();
        library.import_paths(&[second]).unwrap();
        assert_eq!(library.assets().unwrap().len(), 2);
        drop(library);
        Library::restore_backup(&backup, &root).unwrap();
        let restored = Library::open(root.clone()).unwrap();
        assert_eq!(restored.assets().unwrap().len(), 1);
        drop(restored);
        let _ = fs::remove_dir_all(root);
        let _ = fs::remove_dir_all(seed_dir);
        let _ = fs::remove_dir_all(backup);
    }

    #[test]
    fn reconciles_interrupted_restore_staging() {
        let parent = std::env::temp_dir().join(format!("aerie-restore-parent-{}", Uuid::new_v4()));
        let root = parent.join("target.aerielib");
        let staging = parent.join("staging-copy");
        let rollback = parent.join("rollback-copy");
        let marker = parent.join(".aerie-restore-test.json");
        fs::create_dir_all(&staging).unwrap();
        fs::create_dir_all(&rollback).unwrap();
        crate::library::atomic_write_file(
            &marker,
            serde_json::to_vec(&json!({
                "state": "current-moved",
                "target": root.to_string_lossy(),
                "staging": staging.to_string_lossy(),
                "rollback": rollback.to_string_lossy(),
            }))
            .unwrap()
            .as_slice(),
        )
        .unwrap();
        let library = Library::open(root.clone()).unwrap();
        assert!(root.exists());
        assert!(!staging.exists());
        assert!(!rollback.exists());
        assert!(!marker.exists());
        drop(library);
        let _ = fs::remove_dir_all(parent);
    }

    #[test]
    fn restore_lock_prevents_reopening_target_during_restore() {
        let root = std::env::temp_dir().join(format!("aerie-restore-lock-{}", Uuid::new_v4()));
        let guard = RestoreTargetGuard::begin(&root).unwrap();
        assert!(Library::open(root.clone()).is_err());
        drop(guard);
        let library = Library::open(root.clone()).unwrap();
        drop(library);
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn import_control_cooperatively_cancels_before_files() {
        let root = std::env::temp_dir().join(format!("aerie-import-cancel-{}", Uuid::new_v4()));
        let seed_dir =
            std::env::temp_dir().join(format!("aerie-import-cancel-seed-{}", Uuid::new_v4()));
        fs::create_dir_all(&seed_dir).unwrap();
        let mut paths = Vec::new();
        for index in 0..6 {
            let source = seed_dir.join(format!("cancel-{index}.png"));
            image::RgbImage::from_fn(8, 8, |x, _| image::Rgb([x as u8, index, 20]))
                .save(&source)
                .unwrap();
            paths.push(source);
        }
        let control = Arc::new(ImportControl::default());
        control.cancel();
        let mut library = Library::open(root.clone()).unwrap();
        let report = library
            .import_paths_with_control(&paths, Some(control))
            .unwrap();
        assert!(report.cancelled);
        assert_eq!(report.imported, 0);
        assert_eq!(report.skipped, 6);
        assert_eq!(report.skipped_paths.len(), 6);
        let _ = fs::remove_dir_all(root);
        let _ = fs::remove_dir_all(seed_dir);
    }

    #[test]
    fn eaglepack_import_is_idempotent_for_original_item_ids() {
        let source_root =
            std::env::temp_dir().join(format!("aerie-pack-idem-source-{}", Uuid::new_v4()));
        let target_root =
            std::env::temp_dir().join(format!("aerie-pack-idem-target-{}", Uuid::new_v4()));
        let seed_dir =
            std::env::temp_dir().join(format!("aerie-pack-idem-seed-{}", Uuid::new_v4()));
        fs::create_dir_all(&seed_dir).unwrap();
        let seed = seed_dir.join("idempotent.png");
        image::RgbImage::from_fn(10, 10, |_x, _y| image::Rgb([10, 120, 240]))
            .save(&seed)
            .unwrap();
        let mut source = Library::open(source_root.clone()).unwrap();
        let report = source.import_paths(&[seed]).unwrap();
        let asset = report.assets[0].clone();
        let pack = seed_dir.join("idempotent.eaglepack");
        source.export_eaglepack(&[asset.clone()], &pack).unwrap();

        let mut target = Library::open(target_root.clone()).unwrap();
        let control = Arc::new(ImportControl::default());
        let first = target
            .import_paths_with_control(&[pack.clone()], Some(control.clone()))
            .unwrap();
        assert_eq!(first.failed, 0, "{:?}", first.errors);
        assert_eq!(target.assets().unwrap().len(), 1);
        let (completed, total) = control.progress();
        assert!(total >= 2);
        assert_eq!(completed, total);
        let second = target.import_paths(&[pack]).unwrap();
        assert_eq!(second.failed, 0, "{:?}", second.errors);
        let assets = target.assets().unwrap();
        assert_eq!(assets.len(), 1);
        assert_eq!(assets[0].id, asset.id);
        let _ = fs::remove_dir_all(source_root);
        let _ = fs::remove_dir_all(target_root);
        let _ = fs::remove_dir_all(seed_dir);
    }

    #[test]
    fn cancelled_eaglepack_import_resumes_from_archive_and_cleans_staging() {
        let source_root =
            std::env::temp_dir().join(format!("aerie-pack-cancel-source-{}", Uuid::new_v4()));
        let target_root =
            std::env::temp_dir().join(format!("aerie-pack-cancel-target-{}", Uuid::new_v4()));
        let seed_dir =
            std::env::temp_dir().join(format!("aerie-pack-cancel-seed-{}", Uuid::new_v4()));
        fs::create_dir_all(&seed_dir).unwrap();
        let seed = seed_dir.join("cancel-pack.png");
        image::RgbImage::from_fn(8, 8, |_x, _y| image::Rgb([200, 40, 40]))
            .save(&seed)
            .unwrap();
        let mut source = Library::open(source_root.clone()).unwrap();
        let report = source.import_paths(&[seed]).unwrap();
        let pack = seed_dir.join("cancel.eaglepack");
        source
            .export_eaglepack(&[report.assets[0].clone()], &pack)
            .unwrap();

        let control = Arc::new(ImportControl::default());
        control.cancel();
        let mut target = Library::open(target_root.clone()).unwrap();
        let report = target
            .import_eaglepack_with_control(&pack, Some(control.clone()))
            .unwrap();
        assert!(report.cancelled);
        assert_eq!(report.imported, 0);
        assert_eq!(report.skipped_paths, vec![pack.clone()]);
        let (completed, total) = control.progress();
        assert_eq!(completed, 0);
        assert!(total > 0);
        assert!(target.assets().unwrap().is_empty());
        let incoming = target_root.join("incoming");
        if incoming.exists() {
            assert_eq!(fs::read_dir(&incoming).unwrap().count(), 0);
        }
        let _ = fs::remove_dir_all(source_root);
        let _ = fs::remove_dir_all(target_root);
        let _ = fs::remove_dir_all(seed_dir);
    }

    #[test]
    fn cache_budget_evicts_generated_files_without_touching_objects() {
        let root = std::env::temp_dir().join(format!("aerie-cache-budget-{}", Uuid::new_v4()));
        fs::create_dir_all(root.join("cache/gif-frames/item")).unwrap();
        fs::create_dir_all(root.join("thumbnails/pdf-pages/item")).unwrap();
        fs::create_dir_all(root.join("objects")).unwrap();
        fs::write(
            root.join("cache/gif-frames/item/frame.png"),
            vec![0_u8; 128],
        )
        .unwrap();
        fs::write(
            root.join("thumbnails/pdf-pages/item/page-0001.png"),
            vec![2_u8; 128],
        )
        .unwrap();
        fs::write(root.join("objects/original.png"), vec![1_u8; 128]).unwrap();
        let reclaimed = enforce_cache_budget(&root, 64);
        assert!(reclaimed >= 256);
        assert!(!root.join("cache/gif-frames/item/frame.png").exists());
        assert!(
            !root
                .join("thumbnails/pdf-pages/item/page-0001.png")
                .exists()
        );
        assert!(root.join("objects/original.png").exists());
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn import_url_validation_rejects_internal_and_credential_urls() {
        for raw in [
            "https://127.0.0.1/private.png",
            "https://192.168.1.10/private.png",
            "https://10.0.0.4/private.png",
            "https://169.254.169.254/latest/meta-data",
            "https://0.0.0.0/private.png",
            "https://100.64.0.1/private.png",
            "https://198.18.0.1/private.png",
            "https://240.0.0.1/private.png",
            "https://[::1]/private.png",
            "https://[fe80::1]/private.png",
            "https://[fc00::1]/private.png",
            "https://[2001:db8::1]/private.png",
            "https://[::ffff:127.0.0.1]/private.png",
            "https://user:pass@example.com/image.png",
            "https://example.com/image.png#fragment",
            "http://example.com/image.png",
            "file:///tmp/image.png",
        ] {
            assert!(
                validate_import_url(raw).is_err(),
                "unexpectedly allowed {raw}"
            );
        }
        // Public literal remains accepted without DNS; fail-closed paths above
        // cover private/documentation/CGNAT/metadata/IPv6 special ranges.
        assert!(resolve_import_url_with("https://93.184.216.34/image.png", false).is_ok());
        // Explicit local fixture permission only permits loopback, never private LAN.
        assert!(resolve_import_url_with("http://127.0.0.1:9/fixture.png", true).is_ok());
        assert!(resolve_import_url_with("http://10.0.0.4/fixture.png", true).is_err());
        assert!(resolve_import_url_with("http://169.254.169.254/latest", true).is_err());
        let loopback = resolve_import_url_with("http://127.0.0.1:9/fixture.png", true).unwrap();
        assert!(
            resolve_import_redirect_with(&loopback, "http://169.254.169.254/latest", true).is_err()
        );
        assert!(
            resolve_import_redirect_with(&loopback, "https://10.0.0.4/private.png", true).is_err()
        );
        assert!(
            resolve_import_redirect_with(&loopback, "http://127.0.0.1:9/next.png", false).is_err()
        );
        assert!(
            resolve_import_redirect_with(&loopback, "http://127.0.0.1:9/next.png", true).is_ok()
        );
    }

    #[test]
    fn import_url_fixture_uses_pinned_loopback_and_rejects_redirect_to_metadata() {
        use std::io::Write as _;
        let mut png = Vec::new();
        image::DynamicImage::ImageRgb8(image::RgbImage::from_pixel(
            6,
            6,
            image::Rgb([20, 180, 90]),
        ))
        .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
        .unwrap();
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let body = png.clone();
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut request = [0_u8; 2048];
            let _ = std::io::Read::read(&mut stream, &mut request);
            let header = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: image/png\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            stream.write_all(header.as_bytes()).unwrap();
            stream.write_all(&body).unwrap();
            stream.flush().unwrap();
        });
        let root = std::env::temp_dir().join(format!("aerie-url-fixture-{}", Uuid::new_v4()));
        let mut library = Library::open(root.clone()).unwrap();
        let fixture_url = format!("http://{address}/synthetic.png");
        assert!(
            library
                .import_url_with_fixture(&fixture_url, false)
                .is_err()
        );
        let report = library.import_url_with_fixture(&fixture_url, true).unwrap();
        assert_eq!(report.failed, 0, "{:?}", report.errors);
        assert_eq!(report.imported, 1);
        assert_eq!(report.assets[0].url, fixture_url);
        assert_eq!(report.assets[0].name, "synthetic.png");
        server.join().unwrap();
        drop(library);
        let _ = fs::remove_dir_all(root);

        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut request = [0_u8; 2048];
            let _ = std::io::Read::read(&mut stream, &mut request);
            let response = "HTTP/1.1 302 Found\r\nLocation: https://169.254.169.254/latest/meta-data\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
            stream.write_all(response.as_bytes()).unwrap();
            stream.flush().unwrap();
        });
        let root = std::env::temp_dir().join(format!("aerie-url-redirect-{}", Uuid::new_v4()));
        let mut library = Library::open(root.clone()).unwrap();
        let error = library
            .import_url_with_fixture(&format!("http://{address}/redirect"), true)
            .unwrap_err();
        assert!(
            format!("{error:#}").contains("public network address"),
            "unexpected error: {error:#}"
        );
        server.join().unwrap();
        drop(library);
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn webpage_capture_html_has_fail_closed_csp_and_local_chrome_args() {
        let url = url::Url::parse("https://93.184.216.34/article").unwrap();
        let html = "<html><head><meta http-equiv=\"refresh\" content=\"0;url=http://127.0.0.1/\"><title>x</title></head><body>ok</body></html>";
        let safe = safe_webpage_capture_html(&url, html);
        assert!(safe.contains("Content-Security-Policy"));
        assert!(safe.contains("default-src 'none'"));
        assert!(safe.contains("connect-src 'none'"));
        assert!(safe.contains("frame-src 'none'"));
        assert!(safe.contains("<base href=\"https://93.184.216.34/article\">"));
        assert!(!safe.to_lowercase().contains("http-equiv=\"refresh\""));
        let unicode = safe_webpage_capture_html(
            &url,
            "<html><head>İstanbul<title>x</title></head><body>ok</body></html>",
        );
        assert!(unicode.contains("Content-Security-Policy"));
        assert_eq!(import_url_display_name(&url), Some("article".into()));
        let screenshot = std::path::Path::new("/tmp/synthetic-screenshot.png");
        let args = webpage_capture_chrome_args("file:///tmp/synthetic-page.html", screenshot);
        assert!(
            args.iter()
                .any(|arg| arg == "--host-resolver-rules=MAP * ~NOTFOUND")
        );
        assert!(
            args.iter()
                .any(|arg| arg == "file:///tmp/synthetic-page.html")
        );
        assert!(
            args.iter()
                .any(|arg| arg == "--disable-background-networking")
        );
        assert!(args.iter().any(|arg| arg.starts_with("--screenshot=")));
    }

    #[test]
    fn exports_and_imports_eaglepack_roundtrip() {
        let source_root =
            std::env::temp_dir().join(format!("aerie-pack-source-{}", Uuid::new_v4()));
        let target_root =
            std::env::temp_dir().join(format!("aerie-pack-target-{}", Uuid::new_v4()));
        let seed_dir = std::env::temp_dir().join(format!("aerie-pack-seed-{}", Uuid::new_v4()));
        fs::create_dir_all(&seed_dir).unwrap();
        let seed = seed_dir.join("packed.png");
        image::RgbImage::from_fn(12, 12, |_x, _y| image::Rgb([120, 30, 220]))
            .save(&seed)
            .unwrap();
        let mut source = Library::open(source_root.clone()).unwrap();
        let report = source.import_paths(&[seed]).unwrap();
        let mut asset = report.assets[0].clone();
        asset.name = "packed.png".into();
        asset.rating = 5;
        asset.notes = "pack note".into();
        asset.tags = vec!["pack".into()];
        asset.folders = vec!["Inspiration/Print".into()];
        source.update_asset(&asset).unwrap();
        source
            .save_folder_entry(&FolderEntry {
                id: "FOLDERPRINT".into(),
                name: "Inspiration/Print".into(),
                parent: Some("Inspiration".into()),
                tags: vec!["print-ready".into()],
                password: None,
                password_tips: None,
                cover_id: Some(asset.id.clone()),
                order_by: Some("MANUAL".into()),
                sort_increase: Some(true),
            })
            .unwrap();
        source
            .save_tag_group(&TagGroup {
                id: "TGPRINT".into(),
                name: "Print production".into(),
                tags: vec!["print-ready".into()],
                color: Some("purple".into()),
            })
            .unwrap();
        source
            .save_quick_access(&[QuickAccessItem {
                kind: "folder".into(),
                id: "FOLDERPRINT".into(),
            }])
            .unwrap();
        source
            .save_smart_folder(&SmartFolder {
                id: "SMARTPRINT".into(),
                name: "Print five stars".into(),
                parent: None,
                match_any: false,
                rules: vec![SmartRule {
                    field: "rating".into(),
                    op: "equals".into(),
                    value: "5".into(),
                }],
                conditions: vec![],
                order_by: Some("RATING".into()),
                sort_increase: Some(false),
            })
            .unwrap();
        let subtitle_text = "1\n00:00:00,200 --> 00:00:01,500\nRoundtrip subtitle\n";
        let objects_directory = asset.managed_path.parent().unwrap();
        fs::write(
            objects_directory.join(format!("{}.subtitles.srt", asset.id)),
            subtitle_text,
        )
        .unwrap();
        let pack = seed_dir.join("selection.eaglepack");
        source.export_eaglepack(&[asset.clone()], &pack).unwrap();
        let archive_file = fs::File::open(&pack).unwrap();
        let mut archive = zip::ZipArchive::new(archive_file).unwrap();
        let mut pack_text = String::new();
        std::io::Read::read_to_string(&mut archive.by_name("pack.json").unwrap(), &mut pack_text)
            .unwrap();
        let pack_json: Value = serde_json::from_str(&pack_text).unwrap();
        let print_folder = &pack_json["folders"][0]["children"][0];
        assert_eq!(print_folder["id"], "FOLDERPRINT");
        assert_eq!(print_folder["coverId"], asset.id);
        assert_eq!(print_folder["orderBy"], "MANUAL");
        assert_eq!(print_folder["sortIncrease"], true);
        assert_eq!(pack_json["images"][0]["id"], asset.id);
        let mut exported_subtitle = String::new();
        std::io::Read::read_to_string(
            &mut archive
                .by_name(&format!("{}.info/packed.srt", asset.id))
                .expect("exported subtitle sidecar"),
            &mut exported_subtitle,
        )
        .unwrap();
        assert_eq!(exported_subtitle, subtitle_text);
        assert!(
            pack_json["images"][0]["palettes"][0]["ratio"]
                .as_f64()
                .is_some_and(|ratio| ratio > 90.0)
        );
        let smart_json = pack_json["smartFolders"]
            .as_array()
            .unwrap()
            .iter()
            .find(|folder| folder["id"] == "SMARTPRINT")
            .expect("exported smart folder");
        assert_eq!(
            smart_json["conditions"][0]["rules"][0]["property"],
            "rating"
        );

        let mut target = Library::open(target_root.clone()).unwrap();
        let report = target.import_paths(&[pack]).unwrap();
        assert_eq!(report.failed, 0, "{:?}", report.errors);
        assert_eq!(report.imported, 1);
        let imported = &report.assets[0];
        assert_eq!(imported.name, "packed.png");
        assert_eq!(imported.rating, 5);
        assert_eq!(imported.notes, "pack note");
        assert_eq!(imported.tags, vec!["pack", "print-ready"]);
        assert_eq!(imported.folders, vec!["Inspiration/Print"]);
        assert_eq!(imported.palette.len(), imported.palette_ratios.len());
        let imported_subtitle = crate::subtitles::subtitle_sidecar_path(
            imported.managed_path.parent().unwrap(),
            &imported.id,
        )
        .expect("roundtripped subtitle sidecar");
        assert_eq!(
            fs::read_to_string(imported_subtitle).unwrap(),
            subtitle_text
        );
        assert!(imported.palette_ratios.iter().any(|ratio| *ratio > 90.0));
        let print_entry = target
            .folder_entries()
            .unwrap()
            .into_iter()
            .find(|entry| entry.name == "Inspiration/Print")
            .unwrap();
        assert_eq!(print_entry.cover_id.as_deref(), Some(asset.id.as_str()));
        assert_eq!(print_entry.order_by.as_deref(), Some("MANUAL"));
        let print_group = target
            .tag_groups()
            .unwrap()
            .into_iter()
            .find(|group| group.id == "TGPRINT")
            .expect("roundtripped tag group");
        assert_eq!(print_group.color.as_deref(), Some("purple"));
        assert_eq!(
            target.quick_access().unwrap(),
            vec![QuickAccessItem {
                kind: "folder".into(),
                id: "FOLDERPRINT".into()
            }]
        );
        let smart = target
            .smart_folders()
            .unwrap()
            .into_iter()
            .find(|folder| folder.id == "SMARTPRINT")
            .expect("roundtripped smart folder");
        assert_eq!(smart.order_by.as_deref(), Some("RATING"));
        assert_eq!(smart.sort_increase, Some(false));
        assert_eq!(smart.conditions[0].rules[0].field, "rating");

        let eagle_export = seed_dir.join("exported.library");
        source
            .export_eagle_library(&[asset.clone()], &eagle_export)
            .unwrap();
        assert!(eagle_export.join("metadata.json").exists());
        assert!(eagle_export.join("tags.json").exists());
        assert!(
            eagle_export
                .join("images")
                .join(format!("{}.info", asset.id))
                .join("metadata.json")
                .exists()
        );
        assert_eq!(
            fs::read_to_string(
                eagle_export
                    .join("images")
                    .join(format!("{}.info", asset.id))
                    .join("packed.srt")
            )
            .unwrap(),
            subtitle_text
        );
        let reexported_root =
            std::env::temp_dir().join(format!("aerie-library-roundtrip-{}", Uuid::new_v4()));
        let mut reexported = Library::open(reexported_root.clone()).unwrap();
        let report = reexported.import_eagle_library(&eagle_export).unwrap();
        assert_eq!(report.failed, 0, "{:?}", report.errors);
        assert_eq!(report.imported, 1);
        assert_eq!(report.assets[0].folders, vec!["Inspiration/Print"]);
        assert_eq!(report.assets[0].tags, vec!["pack", "print-ready"]);
        assert!(
            reexported
                .smart_folders()
                .unwrap()
                .into_iter()
                .any(|folder| folder.id == "SMARTPRINT")
        );
        let _ = fs::remove_dir_all(reexported_root);
        let _ = fs::remove_dir_all(source_root);
        let _ = fs::remove_dir_all(target_root);
        let _ = fs::remove_dir_all(seed_dir);
    }

    fn glb_fixture() -> Vec<u8> {
        let vertices: [[f32; 3]; 8] = [
            [-1.0, -1.0, -1.0],
            [1.0, -1.0, -1.0],
            [1.0, 1.0, -1.0],
            [-1.0, 1.0, -1.0],
            [-1.0, -1.0, 1.0],
            [1.0, -1.0, 1.0],
            [1.0, 1.0, 1.0],
            [-1.0, 1.0, 1.0],
        ];
        let indices: [u16; 36] = [
            0, 1, 2, 2, 3, 0, 4, 6, 5, 6, 7, 4, 0, 4, 5, 5, 1, 0, 1, 5, 6, 6, 2, 1, 2, 6, 7, 7, 3,
            2, 3, 7, 4, 4, 0, 3,
        ];
        let mut positions = Vec::new();
        for vertex in vertices {
            for value in vertex {
                positions.extend(value.to_le_bytes());
            }
        }
        let mut index_bytes = Vec::new();
        for index in indices {
            index_bytes.extend(index.to_le_bytes());
        }
        let uv_coordinates: [[f32; 2]; 8] = [
            [0.0, 1.0],
            [1.0, 1.0],
            [1.0, 0.0],
            [0.0, 0.0],
            [0.0, 1.0],
            [1.0, 1.0],
            [1.0, 0.0],
            [0.0, 0.0],
        ];
        let mut uv_bytes = Vec::new();
        for coordinate in uv_coordinates {
            for value in coordinate {
                uv_bytes.extend(value.to_le_bytes());
            }
        }
        let mut normal_bytes = Vec::new();
        for _ in vertices {
            for value in [0.0_f32, 0.0, 1.0] {
                normal_bytes.extend(value.to_le_bytes());
            }
        }
        let mut texture_image = image::RgbImage::new(2, 2);
        texture_image.put_pixel(0, 0, image::Rgb([255, 255, 255]));
        texture_image.put_pixel(1, 0, image::Rgb([80, 80, 80]));
        texture_image.put_pixel(0, 1, image::Rgb([180, 180, 180]));
        texture_image.put_pixel(1, 1, image::Rgb([255, 255, 255]));
        let mut texture_cursor = std::io::Cursor::new(Vec::new());
        image::DynamicImage::ImageRgb8(texture_image)
            .write_to(&mut texture_cursor, image::ImageFormat::Png)
            .unwrap();
        let texture_bytes = texture_cursor.into_inner();
        let binary_length = positions.len()
            + index_bytes.len()
            + uv_bytes.len()
            + normal_bytes.len()
            + texture_bytes.len();
        let mut binary = positions.clone();
        binary.extend(&index_bytes);
        binary.extend(&uv_bytes);
        binary.extend(&normal_bytes);
        binary.extend(&texture_bytes);
        while binary.len() % 4 != 0 {
            binary.push(0);
        }
        let gltf = json!({
            "asset": { "version": "2.0" },
            "buffers": [{ "byteLength": binary_length }],
            "bufferViews": [
                { "buffer": 0, "byteOffset": 0, "byteLength": positions.len() },
                { "buffer": 0, "byteOffset": positions.len(), "byteLength": index_bytes.len() },
                { "buffer": 0, "byteOffset": positions.len() + index_bytes.len(), "byteLength": uv_bytes.len() },
                { "buffer": 0, "byteOffset": positions.len() + index_bytes.len() + uv_bytes.len(), "byteLength": normal_bytes.len() },
                { "buffer": 0, "byteOffset": positions.len() + index_bytes.len() + uv_bytes.len() + normal_bytes.len(), "byteLength": texture_bytes.len() }
            ],
            "accessors": [
                { "bufferView": 0, "componentType": 5126, "count": vertices.len(), "type": "VEC3" },
                { "bufferView": 1, "componentType": 5123, "count": indices.len(), "type": "SCALAR" },
                { "bufferView": 2, "componentType": 5126, "count": uv_coordinates.len(), "type": "VEC2" },
                { "bufferView": 3, "componentType": 5126, "count": vertices.len(), "type": "VEC3" }
            ],
            "materials": [{ "pbrMetallicRoughness": { "baseColorFactor": [1.0, 0.05, 0.02, 1.0], "baseColorTexture": { "index": 0 } } }],
            "textures": [{ "source": 0 }],
            "images": [{ "bufferView": 4, "mimeType": "image/png" }],
            "meshes": [{ "primitives": [{ "attributes": { "POSITION": 0, "TEXCOORD_0": 2, "NORMAL": 3 }, "indices": 1, "material": 0 }] }],
            "scene": 0,
            "scenes": [{ "nodes": [0] }],
            "nodes": [{ "mesh": 0, "translation": [0.2, 0.1, 0.0], "scale": [0.5, 0.5, 0.5] }]
        });
        let mut json_bytes = serde_json::to_vec(&gltf).unwrap();
        while json_bytes.len() % 4 != 0 {
            json_bytes.push(0);
        }
        let length = 12 + 8 + json_bytes.len() + 8 + binary.len();
        let mut output = Vec::new();
        output.extend(0x46546c67u32.to_le_bytes());
        output.extend(2u32.to_le_bytes());
        output.extend((length as u32).to_le_bytes());
        output.extend((json_bytes.len() as u32).to_le_bytes());
        output.extend(b"JSON");
        output.extend(json_bytes);
        output.extend((binary.len() as u32).to_le_bytes());
        output.extend(b"BIN\0");
        output.extend(binary);
        output
    }

    fn binary_fbx_fixture() -> Vec<u8> {
        fn finish_node(
            output: &mut Vec<u8>,
            start: usize,
            property_count: u32,
            property_length: u32,
        ) {
            let end = output.len() as u32;
            output[start..start + 4].copy_from_slice(&end.to_le_bytes());
            output[start + 4..start + 8].copy_from_slice(&property_count.to_le_bytes());
            output[start + 8..start + 12].copy_from_slice(&property_length.to_le_bytes());
            let name_start = start + 13;
            let name_length = output[name_start..]
                .iter()
                .position(|byte| *byte == 0)
                .unwrap_or(0);
            let _ = name_length;
        }

        fn compressed_array_property(kind: u8, values: &[u8], count: u32) -> Vec<u8> {
            use std::io::Write as _;
            let mut encoder =
                flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::fast());
            encoder.write_all(values).unwrap();
            let compressed = encoder.finish().unwrap();
            let mut property = vec![kind];
            property.extend(count.to_le_bytes());
            property.extend(1_u32.to_le_bytes());
            property.extend((compressed.len() as u32).to_le_bytes());
            property.extend(compressed);
            property
        }

        fn leaf_node(output: &mut Vec<u8>, name: &str, property: &[u8]) {
            let start = output.len();
            output.extend([0_u8; 13]);
            output[start + 12] = name.len() as u8;
            output.extend(name.as_bytes());
            output.extend(property);
            finish_node(output, start, 1, property.len() as u32);
        }

        fn array_property(kind: u8, values: &[u8], count: u32) -> Vec<u8> {
            let mut property = vec![kind];
            property.extend(count.to_le_bytes());
            property.extend(0_u32.to_le_bytes());
            property.extend((values.len() as u32).to_le_bytes());
            property.extend(values);
            property
        }

        let mut positions = Vec::new();
        for value in [
            -1.0, -1.0, 0.0, 1.0, -1.0, 0.0, 1.0, 1.0, 0.0, -1.0, 1.0, 0.0,
        ] {
            positions.extend((value as f64).to_le_bytes());
        }
        let mut indices = Vec::new();
        for value in [0_i32, 1, -3, 0, 2, -4] {
            indices.extend(value.to_le_bytes());
        }

        let mut output = b"Kaydara FBX Binary  \x00\x1a\x00".to_vec();
        output.extend(7400_u32.to_le_bytes());
        let objects_start = output.len();
        output.extend([0_u8; 13]);
        output[objects_start + 12] = "Objects".len() as u8;
        output.extend(b"Objects");
        let geometry_start = output.len();
        output.extend([0_u8; 13]);
        output[geometry_start + 12] = "Geometry".len() as u8;
        output.extend(b"Geometry");
        leaf_node(
            &mut output,
            "Vertices",
            &compressed_array_property(b'd', &positions, 12),
        );
        leaf_node(
            &mut output,
            "PolygonVertexIndex",
            &array_property(b'i', &indices, 6),
        );
        output.extend([0_u8; 13]);
        finish_node(&mut output, geometry_start, 0, 0);
        output.extend([0_u8; 13]);
        finish_node(&mut output, objects_start, 0, 0);
        output.extend([0_u8; 13]);
        output
    }

    #[test]
    fn parses_binary_fbx_wireframe_and_generates_thumbnail() {
        let root = std::env::temp_dir().join(format!("aerie-binary-fbx-test-{}", Uuid::new_v4()));
        fs::create_dir_all(&root).unwrap();
        let source = root.join("quad-binary.fbx");
        fs::write(&source, binary_fbx_fixture()).unwrap();
        let (vertices, edges) = parse_fbx_wireframe(&source).unwrap();
        assert_eq!(vertices.len(), 4);
        assert_eq!(edges.len(), 6);
        let thumbnail = root.join("thumbnail.jpg");
        model_preview_thumbnail(&source, &thumbnail).unwrap();
        assert!(thumbnail.exists());
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn applies_folder_auto_tags_to_contained_assets() {
        let root = std::env::temp_dir().join(format!("aerie-autotag-test-{}", Uuid::new_v4()));
        let seed_dir = std::env::temp_dir().join(format!("aerie-autotag-seed-{}", Uuid::new_v4()));
        fs::create_dir_all(&seed_dir).unwrap();
        let seed = seed_dir.join("tagged.png");
        image::RgbImage::from_fn(8, 8, |_x, _y| image::Rgb([80, 120, 200]))
            .save(&seed)
            .unwrap();
        let mut library = Library::open(root.clone()).unwrap();
        let mut asset = library.import_paths(&[seed]).unwrap().assets[0].clone();
        asset.folders = vec!["Projects/Print".into()];
        library.update_asset(&asset).unwrap();
        library
            .save_folder_entry(&FolderEntry {
                id: "folder-test".into(),
                name: "Projects/Print".into(),
                parent: Some("Projects".into()),
                tags: vec!["print-ready".into()],
                password: None,
                password_tips: None,
                cover_id: None,
                order_by: None,
                sort_increase: None,
            })
            .unwrap();
        let persisted = &library.assets().unwrap()[0];
        assert!(persisted.tags.contains(&"print-ready".to_string()));
        let entry = library
            .folder_entries()
            .unwrap()
            .into_iter()
            .find(|entry| entry.name == "Projects/Print")
            .unwrap();
        assert_eq!(entry.tags, vec!["print-ready"]);
        let _ = fs::remove_dir_all(root);
        let _ = fs::remove_dir_all(seed_dir);
    }

    #[test]
    fn converts_raster_image_to_webp() {
        let root = std::env::temp_dir().join(format!("aerie-webp-test-{}", Uuid::new_v4()));
        let seed_dir = std::env::temp_dir().join(format!("aerie-webp-seed-{}", Uuid::new_v4()));
        fs::create_dir_all(&seed_dir).unwrap();
        let seed = seed_dir.join("convert.png");
        image::RgbImage::from_fn(20, 20, |x, _y| image::Rgb([x as u8 * 8, 80, 160]))
            .save(&seed)
            .unwrap();
        let mut library = Library::open(root.clone()).unwrap();
        let asset = library.import_paths(&[seed]).unwrap().assets[0].clone();
        let converted = library.convert_image(&asset.id, "webp").unwrap();
        assert_eq!(converted.extension, "webp");
        assert!(converted.name.ends_with(".webp"));
        assert!(converted.managed_path.exists());
        assert!(
            converted
                .thumbnail_path
                .as_ref()
                .is_some_and(|p| p.exists())
        );
        assert_eq!(library.assets().unwrap()[0].extension, "webp");
        assert_eq!(
            library.image_edit_history_state(&asset.id).unwrap(),
            (true, false)
        );
        let undone = library.undo_image_edit(&asset.id).unwrap();
        assert_eq!(undone.extension, "png");
        assert!(undone.managed_path.exists());
        assert_eq!(library.assets().unwrap()[0].extension, "png");
        assert_eq!(
            library.image_edit_history_state(&asset.id).unwrap(),
            (false, true)
        );
        let redone = library.redo_image_edit(&asset.id).unwrap();
        assert_eq!(redone.extension, "webp");
        assert!(redone.managed_path.exists());
        let _ = fs::remove_dir_all(root);
        let _ = fs::remove_dir_all(seed_dir);
    }

    #[test]
    fn applies_exif_orientation_to_pixels() {
        let source = image::DynamicImage::ImageRgba8(image::RgbaImage::from_fn(2, 3, |x, y| {
            image::Rgba([x as u8, y as u8, 0, 255])
        }));
        let rotated = apply_exif_orientation(source, 6);
        assert_eq!((rotated.width(), rotated.height()), (3, 2));
        let rgba = rotated.to_rgba8();
        assert_eq!(rgba.get_pixel(2, 0).0, [0, 0, 0, 255]);
        assert_eq!(rgba.get_pixel(0, 1).0, [1, 2, 0, 255]);
    }

    #[test]
    fn deletes_folder_hierarchy_without_deleting_assets() {
        let root =
            std::env::temp_dir().join(format!("aerie-delete-folder-test-{}", Uuid::new_v4()));
        let seed_dir =
            std::env::temp_dir().join(format!("aerie-delete-folder-seed-{}", Uuid::new_v4()));
        fs::create_dir_all(&seed_dir).unwrap();
        let seed = seed_dir.join("folder.png");
        image::RgbImage::from_fn(4, 4, |_x, _y| image::Rgb([240, 60, 40]))
            .save(&seed)
            .unwrap();
        let mut library = Library::open(root.clone()).unwrap();
        let report = library.import_paths(&[seed]).unwrap();
        let mut asset = report.assets[0].clone();
        asset.folders = vec!["parent".into(), "parent/child".into(), "other".into()];
        library.update_asset(&asset).unwrap();
        library.create_folder("parent/child", None).unwrap();
        library.delete_folder("parent").unwrap();
        let asset = library
            .assets()
            .unwrap()
            .into_iter()
            .find(|candidate| candidate.id == asset.id)
            .unwrap();
        assert_eq!(asset.folders, vec!["other"]);
        assert!(
            library
                .folder_entries()
                .unwrap()
                .iter()
                .all(|entry| !entry.name.starts_with("parent"))
        );
        let mut asset = library
            .assets()
            .unwrap()
            .into_iter()
            .find(|candidate| candidate.id == asset.id)
            .unwrap();
        asset.folders = vec!["source".into(), "source/child".into()];
        library.update_asset(&asset).unwrap();
        library.create_folder("source/child", None).unwrap();
        library.merge_folders("source", "other").unwrap();
        let asset = library
            .assets()
            .unwrap()
            .into_iter()
            .find(|candidate| candidate.id == asset.id)
            .unwrap();
        assert_eq!(asset.folders, vec!["other", "other/child"]);
        let _ = fs::remove_dir_all(root);
        let _ = fs::remove_dir_all(seed_dir);
    }

    #[test]
    fn duplicates_assets_with_files_metadata_and_comments() {
        let root = std::env::temp_dir().join(format!("aerie-duplicate-test-{}", Uuid::new_v4()));
        let seed_dir =
            std::env::temp_dir().join(format!("aerie-duplicate-seed-{}", Uuid::new_v4()));
        fs::create_dir_all(&seed_dir).unwrap();
        let seed = seed_dir.join("duplicate.png");
        image::RgbImage::from_fn(8, 8, |_x, _y| image::Rgb([100, 30, 220]))
            .save(&seed)
            .unwrap();
        let mut library = Library::open(root.clone()).unwrap();
        let report = library.import_paths(&[seed]).unwrap();
        let mut asset = report.assets[0].clone();
        asset.rating = 4;
        asset.tags = vec!["duplicate".into()];
        library.update_asset(&asset).unwrap();
        library.add_comment(&asset.id, "cloned comment").unwrap();
        let duplicate = library.duplicate_asset(&asset.id).unwrap();
        assert_ne!(duplicate.id, asset.id);
        assert!(duplicate.managed_path.exists());
        assert_eq!(duplicate.sha256, asset.sha256);
        assert_eq!(duplicate.rating, 4);
        assert_eq!(duplicate.tags, vec!["duplicate"]);
        assert_eq!(library.comments(&duplicate.id).unwrap().len(), 1);
        assert_eq!(library.assets().unwrap().len(), 2);
        let _ = fs::remove_dir_all(root);
        let _ = fs::remove_dir_all(seed_dir);
    }

    #[test]
    fn deletes_tags_from_assets_catalog_and_groups() {
        let root = std::env::temp_dir().join(format!("aerie-delete-tag-test-{}", Uuid::new_v4()));
        let seed_dir =
            std::env::temp_dir().join(format!("aerie-delete-tag-seed-{}", Uuid::new_v4()));
        fs::create_dir_all(&seed_dir).unwrap();
        let seed = seed_dir.join("tagged.png");
        image::RgbImage::from_fn(3, 3, |_x, _y| image::Rgb([1, 2, 3]))
            .save(&seed)
            .unwrap();
        let mut library = Library::open(root.clone()).unwrap();
        let report = library.import_paths(&[seed]).unwrap();
        let mut asset = report.assets[0].clone();
        asset.tags = vec!["keep".into(), "remove".into()];
        library.update_asset(&asset).unwrap();
        library.upsert_tag("remove", false).unwrap();
        library
            .save_tag_group(&TagGroup {
                id: "group".into(),
                name: "Group".into(),
                tags: vec!["keep".into(), "remove".into()],
                color: Some("red".into()),
            })
            .unwrap();
        library.delete_tag("remove").unwrap();
        let asset = library
            .assets()
            .unwrap()
            .into_iter()
            .find(|candidate| candidate.id == asset.id)
            .unwrap();
        assert_eq!(asset.tags, vec!["keep"]);
        assert!(
            library
                .tag_entries()
                .unwrap()
                .iter()
                .all(|entry| entry.name != "remove")
        );
        assert_eq!(
            library.tag_groups().unwrap()[0].tags,
            vec!["keep".to_string()]
        );
        let _ = fs::remove_dir_all(root);
        let _ = fs::remove_dir_all(seed_dir);
    }

    #[test]
    fn reorders_tags_and_tag_groups() {
        let root = std::env::temp_dir().join(format!("aerie-tag-order-test-{}", Uuid::new_v4()));
        let mut library = Library::open(root.clone()).unwrap();
        for tag in ["alpha", "beta", "gamma"] {
            library.upsert_tag(tag, false).unwrap();
        }
        library.move_tag("gamma", -1).unwrap();
        assert_eq!(
            library
                .tag_entries()
                .unwrap()
                .into_iter()
                .map(|entry| entry.name)
                .collect::<Vec<_>>(),
            vec!["alpha", "gamma", "beta"]
        );
        for (id, name) in [("one", "One"), ("two", "Two")] {
            library
                .save_tag_group(&TagGroup {
                    id: id.into(),
                    name: name.into(),
                    tags: vec![],
                    color: None,
                })
                .unwrap();
        }
        library.move_tag_group("two", -1).unwrap();
        assert_eq!(
            library
                .tag_groups()
                .unwrap()
                .into_iter()
                .map(|group| group.id)
                .collect::<Vec<_>>(),
            vec!["two", "one"]
        );
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn reorders_folder_entries() {
        let root = std::env::temp_dir().join(format!("aerie-folder-order-test-{}", Uuid::new_v4()));
        let mut library = Library::open(root.clone()).unwrap();
        for name in ["alpha", "beta"] {
            library
                .save_folder_entry(&FolderEntry {
                    id: name.into(),
                    name: name.into(),
                    parent: None,
                    tags: vec![],
                    password: None,
                    password_tips: None,
                    cover_id: None,
                    order_by: None,
                    sort_increase: None,
                })
                .unwrap();
        }
        library.move_folder("beta", -1).unwrap();
        assert_eq!(
            library
                .folder_entries()
                .unwrap()
                .into_iter()
                .map(|entry| entry.name)
                .collect::<Vec<_>>(),
            vec!["beta", "alpha"]
        );
        let snapshot = library.snapshot_catalog_table("folder_entries").unwrap();
        library.move_folder("beta", 1).unwrap();
        library
            .restore_catalog_table("folder_entries", &snapshot)
            .unwrap();
        assert_eq!(
            library
                .folder_entries()
                .unwrap()
                .into_iter()
                .map(|entry| entry.name)
                .collect::<Vec<_>>(),
            vec!["beta", "alpha"]
        );
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn palette_ratios_measure_whole_image_coverage() {
        let image = image::DynamicImage::ImageRgb8(image::RgbImage::from_fn(64, 64, |x, _y| {
            if x < 32 {
                image::Rgb([220, 30, 30])
            } else {
                image::Rgb([245, 245, 245])
            }
        }));
        let (colors, ratios) = palette_details_from_image(&image);
        assert_eq!(colors.len(), 2);
        assert_eq!(ratios.len(), colors.len());
        assert!((ratios.iter().sum::<f64>() - 100.0).abs() < 2.0);
        assert!(
            ratios.iter().all(|ratio| (*ratio - 50.0).abs() < 2.5),
            "expected ~50% per bucket, got {:?}",
            ratios
        );
    }

    #[test]
    fn imports_batches_in_parallel_workers() {
        let root = std::env::temp_dir().join(format!("aerie-parallel-test-{}", Uuid::new_v4()));
        let seed_dir = std::env::temp_dir().join(format!("aerie-parallel-seed-{}", Uuid::new_v4()));
        fs::create_dir_all(&seed_dir).unwrap();
        let mut sources = Vec::new();
        for index in 0..10 {
            let source = seed_dir.join(format!("parallel-{index}.png"));
            image::RgbImage::from_fn(48, 48, |x, y| {
                image::Rgb([
                    (index * 19 + x) as u8,
                    (index * 31 + y) as u8,
                    (index * 47 + x + y) as u8,
                ])
            })
            .save(&source)
            .unwrap();
            sources.push(source);
        }
        let mut library = Library::open(root.clone()).unwrap();
        let report = library.import_paths(&sources).unwrap();
        assert_eq!(report.failed, 0, "{:?}", report.errors);
        assert_eq!(report.imported, 10);
        assert_eq!(library.assets().unwrap().len(), 10);
        let mut ids = report
            .assets
            .iter()
            .map(|asset| asset.id.clone())
            .collect::<Vec<_>>();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), 10);
        assert!(report.assets.iter().all(|asset| {
            asset
                .thumbnail_path
                .as_ref()
                .is_some_and(|path| path.exists())
        }));
        let _ = fs::remove_dir_all(root);
        let _ = fs::remove_dir_all(seed_dir);
    }

    #[test]
    fn caches_perceptual_hashes_for_similar_images() {
        let root = std::env::temp_dir().join(format!("aerie-phash-test-{}", Uuid::new_v4()));
        let seed_dir = std::env::temp_dir().join(format!("aerie-phash-seed-{}", Uuid::new_v4()));
        fs::create_dir_all(&seed_dir).unwrap();
        let first = seed_dir.join("first.png");
        let second = seed_dir.join("second.png");
        let paint = |path: &Path, offset: u32| {
            image::RgbImage::from_fn(64, 64, |x, y| {
                if x >= 8 + offset && x < 40 + offset && y >= 10 && y < 46 {
                    image::Rgb([220, 40, 60])
                } else {
                    image::Rgb([240, 240, 235])
                }
            })
            .save(path)
            .unwrap();
        };
        paint(&first, 0);
        paint(&second, 2);
        let mut library = Library::open(root.clone()).unwrap();
        let report = library.import_paths(&[first, second]).unwrap();
        assert_eq!(report.failed, 0, "{:?}", report.errors);
        let left = library
            .perceptual_hash_for_asset(&report.assets[0])
            .expect("first perceptual hash");
        let right = library
            .perceptual_hash_for_asset(&report.assets[1])
            .expect("second perceptual hash");
        assert_eq!(left.len(), 100);
        let distance = perceptual_hamming_distance(&left, &right).unwrap();
        assert!(distance <= 20, "distance {distance}: {left} vs {right}");
        let stored: String = library
            .conn
            .query_row(
                "SELECT fingerprint FROM perceptual_hashes WHERE asset_id=?1",
                params![report.assets[0].id],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(stored, left);
        let _ = fs::remove_dir_all(root);
        let _ = fs::remove_dir_all(seed_dir);
    }

    #[test]
    fn caches_visual_embeddings_for_imported_assets() {
        let root = std::env::temp_dir().join(format!("aerie-embedding-test-{}", Uuid::new_v4()));
        let seed_dir =
            std::env::temp_dir().join(format!("aerie-embedding-seed-{}", Uuid::new_v4()));
        fs::create_dir_all(&seed_dir).unwrap();
        let source = seed_dir.join("pixel.png");
        image::RgbImage::from_fn(8, 8, |x, y| {
            image::Rgb([(x * 30) as u8, (y * 30) as u8, 180])
        })
        .save(&source)
        .unwrap();
        let mut library = Library::open(root.clone()).unwrap();
        let report = library.import_paths(&[source]).unwrap();
        assert_eq!(report.failed, 0, "{:?}", report.errors);
        let embedding = library
            .visual_embedding_for_asset(&report.assets[0])
            .expect("visual embedding");
        assert_eq!(embedding.len(), 64);
        let stored: String = library
            .conn
            .query_row(
                "SELECT vector_json FROM visual_embeddings WHERE asset_id=?1",
                params![report.assets[0].id],
                |row| row.get(0),
            )
            .unwrap();
        assert!(stored.len() > 100);
        let _ = fs::remove_dir_all(root);
        let _ = fs::remove_dir_all(seed_dir);
    }

    #[test]
    fn renders_pdf_preview_with_available_system_renderer() {
        if std::process::Command::new("pdftoppm")
            .arg("-v")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_err()
        {
            return;
        }
        let root = std::env::temp_dir().join(format!("aerie-pdf-test-{}", Uuid::new_v4()));
        let seed_dir = std::env::temp_dir().join(format!("aerie-pdf-seed-{}", Uuid::new_v4()));
        fs::create_dir_all(&seed_dir).unwrap();
        let source = seed_dir.join("document.pdf");
        fs::write(
            &source,
            br#"%PDF-1.4
1 0 obj
<< /Type /Catalog /Pages 2 0 R >>
endobj
2 0 obj
<< /Type /Pages /Kids [3 0 R] /Count 1 >>
endobj
3 0 obj
<< /Type /Page /Parent 2 0 R /MediaBox [0 0 300 180] /Resources << /Font << /F1 4 0 R >> >> /Contents 5 0 R >>
endobj
4 0 obj
<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>
endobj
5 0 obj
<< /Length 46 >>
stream
BT /F1 24 Tf 40 90 Td (PDF preview test) Tj ET
endstream
endobj
xref
0 6
0000000000 65535 f
0000000009 00000 n
0000000058 00000 n
0000000115 00000 n
0000000241 00000 n
0000000311 00000 n
trailer
<< /Size 6 /Root 1 0 R >>
startxref
407
%%EOF
"#,
        )
        .unwrap();
        let mut library = Library::open(root.clone()).unwrap();
        let report = library.import_paths(&[source]).unwrap();
        assert_eq!(report.failed, 0, "{:?}", report.errors);
        assert!(
            report.assets[0]
                .thumbnail_path
                .as_ref()
                .is_some_and(|path| path.exists())
        );
        let _ = fs::remove_dir_all(root);
        let _ = fs::remove_dir_all(seed_dir);
    }

    #[test]
    fn renders_office_layout_preview_with_libreoffice() {
        if std::process::Command::new("soffice")
            .arg("--version")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_err()
        {
            return;
        }
        let root = std::env::temp_dir().join(format!("aerie-office-test-{}", Uuid::new_v4()));
        let seed_dir = std::env::temp_dir().join(format!("aerie-office-seed-{}", Uuid::new_v4()));
        fs::create_dir_all(&seed_dir).unwrap();
        let source = seed_dir.join("layout-test.docx");
        let file = fs::File::create(&source).unwrap();
        let mut archive = zip::ZipWriter::new(file);
        for (name, content) in [
            (
                "[Content_Types].xml",
                r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/></Types>"#,
            ),
            (
                "_rels/.rels",
                r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/></Relationships>"#,
            ),
            (
                "word/document.xml",
                r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body><w:p><w:r><w:rPr><w:b/><w:color w:val="CC0000"/><w:sz w:val="56"/></w:rPr><w:t>LAYOUT OFFICE TEST</w:t></w:r></w:p><w:sectPr/></w:body></w:document>"#,
            ),
        ] {
            archive
                .start_file(name, zip::write::SimpleFileOptions::default())
                .unwrap();
            std::io::Write::write_all(&mut archive, content.as_bytes()).unwrap();
        }
        archive.finish().unwrap();
        let mut library = Library::open(root.clone()).unwrap();
        let report = library.import_paths(&[source]).unwrap();
        assert_eq!(report.failed, 0, "{:?}", report.errors);
        let asset = &report.assets[0];
        assert!(
            asset
                .thumbnail_path
                .as_ref()
                .is_some_and(|path| path.exists())
        );
        let pdf = root
            .join("thumbnails/office-pdf")
            .join(format!("{}.pdf", asset.id));
        assert!(pdf.exists(), "converted office PDF was not cached");
        let _ = fs::remove_dir_all(root);
        let _ = fs::remove_dir_all(seed_dir);
    }

    #[test]
    fn extracts_design_archive_previews() {
        let root = std::env::temp_dir().join(format!("aerie-sketch-test-{}", Uuid::new_v4()));
        let seed_dir = std::env::temp_dir().join(format!("aerie-sketch-seed-{}", Uuid::new_v4()));
        fs::create_dir_all(&seed_dir).unwrap();
        let source = seed_dir.join("design.sketch");
        let file = fs::File::create(&source).unwrap();
        let mut archive = zip::ZipWriter::new(file);
        archive
            .start_file(
                "previews/preview.png",
                zip::write::SimpleFileOptions::default(),
            )
            .unwrap();
        let mut png = Vec::new();
        image::RgbImage::from_fn(16, 16, |_x, _y| image::Rgb([220, 80, 120]))
            .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
            .unwrap();
        std::io::Write::write_all(&mut archive, &png).unwrap();
        archive.finish().unwrap();
        let xmind_source = seed_dir.join("mindmap.xmind");
        let xmind_file = fs::File::create(&xmind_source).unwrap();
        let mut xmind_archive = zip::ZipWriter::new(xmind_file);
        xmind_archive
            .start_file(
                "Thumbnails/thumbnail.png",
                zip::write::SimpleFileOptions::default(),
            )
            .unwrap();
        std::io::Write::write_all(&mut xmind_archive, &png).unwrap();
        xmind_archive.finish().unwrap();
        assert_eq!(
            xml_document_text(
                r#"<w:document><w:p><w:r><w:t>First paragraph</w:t></w:r></w:p><w:p><w:r><w:t>Second paragraph</w:t></w:r></w:p></w:document>"#,
                "docx"
            ),
            "First paragraph\nSecond paragraph"
        );
        let mut library = Library::open(root.clone()).unwrap();
        let report = library.import_paths(&[source, xmind_source]).unwrap();
        assert_eq!(report.failed, 0, "{:?}", report.errors);
        assert_eq!(report.assets.len(), 2);
        assert!(report.assets.iter().all(|asset| {
            asset
                .thumbnail_path
                .as_ref()
                .is_some_and(|path| path.exists())
        }));
        let _ = fs::remove_dir_all(root);
        let _ = fs::remove_dir_all(seed_dir);
    }

    #[test]
    fn extracts_epub_cover_preview() {
        let root = std::env::temp_dir().join(format!("aerie-epub-test-{}", Uuid::new_v4()));
        let seed_dir = std::env::temp_dir().join(format!("aerie-epub-seed-{}", Uuid::new_v4()));
        fs::create_dir_all(&seed_dir).unwrap();
        let source = seed_dir.join("book.epub");
        let file = fs::File::create(&source).unwrap();
        let mut archive = zip::ZipWriter::new(file);
        archive
            .start_file("OEBPS/cover.png", zip::write::SimpleFileOptions::default())
            .unwrap();
        let mut png = Vec::new();
        image::RgbImage::from_fn(16, 16, |_x, _y| image::Rgb([30, 140, 220]))
            .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
            .unwrap();
        std::io::Write::write_all(&mut archive, &png).unwrap();
        archive.finish().unwrap();
        let mut library = Library::open(root.clone()).unwrap();
        let report = library.import_paths(&[source]).unwrap();
        assert_eq!(report.failed, 0, "{:?}", report.errors);
        assert!(
            report.assets[0]
                .thumbnail_path
                .as_ref()
                .is_some_and(|path| path.exists())
        );
        let _ = fs::remove_dir_all(root);
        let _ = fs::remove_dir_all(seed_dir);
    }

    #[test]
    fn extracts_modern_docx_text_preview_without_media() {
        let root = std::env::temp_dir().join(format!("aerie-docx-test-{}", Uuid::new_v4()));
        let seed_dir = std::env::temp_dir().join(format!("aerie-docx-seed-{}", Uuid::new_v4()));
        fs::create_dir_all(&seed_dir).unwrap();
        let source = seed_dir.join("plain.docx");
        let file = fs::File::create(&source).unwrap();
        let mut archive = zip::ZipWriter::new(file);
        archive
            .start_file(
                "word/document.xml",
                zip::write::SimpleFileOptions::default(),
            )
            .unwrap();
        std::io::Write::write_all(
            &mut archive,
            br#"<w:document><w:body><w:p><w:r><w:t>Quarterly reference board</w:t></w:r></w:p><w:p><w:r><w:t>Second paragraph</w:t></w:r></w:p></w:body></w:document>"#,
        )
        .unwrap();
        archive.finish().unwrap();
        let mut library = Library::open(root.clone()).unwrap();
        let report = library.import_paths(&[source]).unwrap();
        assert_eq!(report.failed, 0, "{:?}", report.errors);
        assert!(
            report.assets[0]
                .thumbnail_path
                .as_ref()
                .is_some_and(|path| path.exists())
        );
        let _ = fs::remove_dir_all(root);
        let _ = fs::remove_dir_all(seed_dir);
    }

    #[test]
    fn extracts_legacy_doc_text_preview() {
        if std::process::Command::new("catdoc")
            .arg("--version")
            .output()
            .is_err()
        {
            // Optional dependency unavailable on this validation host.
            return;
        }
        let root = std::env::temp_dir().join(format!("aerie-doc-test-{}", Uuid::new_v4()));
        let seed_dir = std::env::temp_dir().join(format!("aerie-doc-seed-{}", Uuid::new_v4()));
        fs::create_dir_all(&seed_dir).unwrap();
        let source = seed_dir.join("legacy.doc");
        fs::write(&source, "Hello legacy document\nsecond line\n").unwrap();
        let mut library = Library::open(root.clone()).unwrap();
        let report = library.import_paths(&[source]).unwrap();
        assert_eq!(report.failed, 0, "{:?}", report.errors);
        assert!(
            report.assets[0]
                .thumbnail_path
                .as_ref()
                .is_some_and(|path| path.exists())
        );
        let _ = fs::remove_dir_all(root);
        let _ = fs::remove_dir_all(seed_dir);
    }

    #[test]
    fn parses_ifc_wireframe_and_generates_thumbnail() {
        let root = std::env::temp_dir().join(format!("aerie-ifc-test-{}", Uuid::new_v4()));
        fs::create_dir_all(&root).unwrap();
        let source = root.join("quad.ifc");
        fs::write(
            &source,
            "ISO-10303-21;
DATA;
#1=IFCCARTESIANPOINT((-1.,-1.,0.));
#2=IFCCARTESIANPOINT((1.,-1.,0.));
#3=IFCCARTESIANPOINT((1.,1.,0.));
#4=IFCCARTESIANPOINT((-1.,1.,0.));
#5=IFCPOLYLOOP((#1,#2,#3,#4));
ENDSEC;
END-ISO-10303-21;
",
        )
        .unwrap();
        let (vertices, edges) = parse_ifc_wireframe(&source).unwrap();
        assert_eq!(vertices.len(), 4);
        assert_eq!(edges.len(), 4);
        let thumbnail = root.join("thumbnail.jpg");
        model_preview_thumbnail(&source, &thumbnail).unwrap();
        assert!(thumbnail.exists());
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn parses_3ds_wireframe_and_generates_thumbnail() {
        fn chunk(id: u16, content: &[u8]) -> Vec<u8> {
            let mut output = id.to_le_bytes().to_vec();
            output.extend(((content.len() + 6) as u32).to_le_bytes());
            output.extend(content);
            output
        }

        let root = std::env::temp_dir().join(format!("aerie-3ds-test-{}", Uuid::new_v4()));
        fs::create_dir_all(&root).unwrap();
        let source = root.join("quad.3ds");
        let mut positions = 4_u16.to_le_bytes().to_vec();
        for value in [
            -1.0, -1.0, 0.0, 1.0, -1.0, 0.0, 1.0, 1.0, 0.0, -1.0, 1.0, 0.0,
        ] {
            positions.extend((value as f32).to_le_bytes());
        }
        let mut faces = 2_u16.to_le_bytes().to_vec();
        for face in [[0_u16, 1, 2], [0, 2, 3]] {
            for index in face {
                faces.extend(index.to_le_bytes());
            }
            faces.extend(0_u16.to_le_bytes());
        }
        let mesh = [chunk(0x4110, &positions), chunk(0x4120, &faces)].concat();
        let object = [b"object\x00".as_slice(), &chunk(0x4100, &mesh)].concat();
        let editor = chunk(0x4000, &object);
        let main = chunk(0x3d3d, &editor);
        let file = chunk(0x4d4d, &main);
        fs::write(&source, file).unwrap();
        let (vertices, edges) = parse_3ds_wireframe(&source).unwrap();
        assert_eq!(vertices.len(), 4);
        assert_eq!(edges.len(), 6);
        let thumbnail = root.join("thumbnail.jpg");
        model_preview_thumbnail(&source, &thumbnail).unwrap();
        assert!(thumbnail.exists());
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn parses_3mf_wireframe_and_generates_thumbnail() {
        let root = std::env::temp_dir().join(format!("aerie-3mf-test-{}", Uuid::new_v4()));
        fs::create_dir_all(&root).unwrap();
        let source = root.join("quad.3mf");
        let file = fs::File::create(&source).unwrap();
        let mut archive = zip::ZipWriter::new(file);
        archive
            .start_file("3D/3dmodel.model", zip::write::SimpleFileOptions::default())
            .unwrap();
        std::io::Write::write_all(
            &mut archive,
            br#"<?xml version="1.0"?><model><resources><object><mesh><vertices>
<vertex x="-1" y="-1" z="0"/><vertex x="1" y="-1" z="0"/><vertex x="1" y="1" z="0"/><vertex x="-1" y="1" z="0"/>
</vertices><triangles><triangle v1="0" v2="1" v3="2"/><triangle v1="0" v2="2" v3="3"/></triangles>
</mesh></object></resources></model>"#,
        )
        .unwrap();
        archive.finish().unwrap();
        let (vertices, edges) = parse_3mf_wireframe(&source).unwrap();
        assert_eq!(vertices.len(), 4);
        assert_eq!(edges.len(), 6);
        let thumbnail = root.join("thumbnail.jpg");
        model_preview_thumbnail(&source, &thumbnail).unwrap();
        assert!(thumbnail.exists());
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn parses_ply_wireframe_and_generates_thumbnail() {
        let root = std::env::temp_dir().join(format!("aerie-ply-test-{}", Uuid::new_v4()));
        fs::create_dir_all(&root).unwrap();
        let source = root.join("quad.ply");
        fs::write(
            &source,
            "ply
format ascii 1.0
element vertex 4
property float x
property float y
property float z
element face 2
property list uchar int vertex_indices
end_header
-1 -1 0
1 -1 0
1 1 0
-1 1 0
3 0 1 2
3 0 2 3
",
        )
        .unwrap();
        let (vertices, edges) = parse_ply_wireframe(&source).unwrap();
        assert_eq!(vertices.len(), 4);
        assert_eq!(edges.len(), 6);
        let thumbnail = root.join("thumbnail.jpg");
        model_preview_thumbnail(&source, &thumbnail).unwrap();
        assert!(thumbnail.exists());
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn parses_ascii_fbx_wireframe_and_generates_thumbnail() {
        let root = std::env::temp_dir().join(format!("aerie-fbx-test-{}", Uuid::new_v4()));
        fs::create_dir_all(&root).unwrap();
        let source = root.join("quad.fbx");
        fs::write(
            &source,
            r#"FBXHeaderExtension: {
}
Geometry: {
    Vertices: *12 {
        a: -1,-1,0,1,-1,0,1,1,0,-1,1,0
    }
    PolygonVertexIndex: *8 {
        a: 0,1,-3,0,2,-4
    }
}
"#,
        )
        .unwrap();
        let (vertices, edges) = parse_fbx_wireframe(&source).unwrap();
        assert_eq!(vertices.len(), 4);
        assert_eq!(edges.len(), 6);
        let thumbnail = root.join("thumbnail.jpg");
        model_preview_thumbnail(&source, &thumbnail).unwrap();
        assert!(thumbnail.exists());
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn parses_collada_wireframe_and_generates_thumbnail() {
        let root = std::env::temp_dir().join(format!("aerie-dae-test-{}", Uuid::new_v4()));
        fs::create_dir_all(&root).unwrap();
        let source = root.join("quad.dae");
        fs::write(
            &source,
            r##"<?xml version="1.0"?>
<COLLADA><library_geometries><geometry id="quad" name="quad"><mesh>
<source id="quad-positions"><float_array id="quad-positions-array" count="12">-1 -1 0 1 -1 0 1 1 0 -1 1 0</float_array><technique_common/></source>
<vertices id="quad-vertices"><input semantic="POSITION" source="#quad-positions"/></vertices>
<triangles count="2"><input semantic="VERTEX" source="#quad-vertices" offset="0"/><p>0 1 2 2 3 0</p></triangles>
</mesh></geometry></library_geometries></COLLADA>"##,
        )
        .unwrap();
        let (vertices, edges) = parse_dae_wireframe(&source).unwrap();
        assert_eq!(vertices.len(), 4);
        assert_eq!(edges.len(), 6);
        let thumbnail = root.join("thumbnail.jpg");
        model_preview_thumbnail(&source, &thumbnail).unwrap();
        assert!(thumbnail.exists());
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn parses_glb_wireframe_and_generates_thumbnail() {
        let root = std::env::temp_dir().join(format!("aerie-glb-test-{}", Uuid::new_v4()));
        fs::create_dir_all(&root).unwrap();
        let source = root.join("cube.glb");
        fs::write(&source, glb_fixture()).unwrap();
        let (vertices, edges) = parse_glb_wireframe(&source).unwrap();
        assert_eq!(vertices.len(), 8);
        assert_eq!(edges.len(), 18);
        let thumbnail = root.join("thumbnail.jpg");
        model_preview_thumbnail(&source, &thumbnail).unwrap();
        assert!(thumbnail.exists());
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn merges_aerie_library_metadata() {
        let target_root = std::env::temp_dir().join(format!("aerie-target-{}", Uuid::new_v4()));
        let source_root =
            std::env::temp_dir().join(format!("aerie-source-{}.aerielib", Uuid::new_v4()));
        let seed_dir = std::env::temp_dir().join(format!("aerie-merge-src-{}", Uuid::new_v4()));
        fs::create_dir_all(&seed_dir).unwrap();
        let seed = seed_dir.join("merge.png");
        image::RgbImage::from_fn(8, 8, |_x, _y| image::Rgb([10, 160, 80]))
            .save(&seed)
            .unwrap();

        let mut source = Library::open(source_root.clone()).unwrap();
        let report = source.import_paths(&[seed]).unwrap();
        assert!(
            report.assets[0].managed_path.exists(),
            "object missing immediately after import"
        );
        let mut asset = report.assets[0].clone();
        asset.rating = 5;
        asset.tags = vec!["merged".into()];
        asset.folders = vec!["Archive/Print".into()];
        asset.notes = "merged note".into();
        asset.url = "https://example.com/merged".into();
        asset.order.insert("Archive/Print".into(), 0.5);
        source.update_asset(&asset).unwrap();
        source.add_comment(&asset.id, "merged comment").unwrap();
        fs::write(source_root.join("icon.png"), b"icon").unwrap();
        assert!(
            asset.managed_path.exists(),
            "object missing before source close"
        );
        drop(source);
        assert!(
            asset.managed_path.exists(),
            "object missing after source close"
        );

        {
            let check = Library::open(source_root.clone()).unwrap();
            assert!(
                asset.managed_path.exists(),
                "object missing after verification reopen"
            );
            drop(check);
        }
        assert!(asset.managed_path.exists(), "object missing before merge");
        let mut target = Library::open(target_root.clone()).unwrap();
        assert!(
            asset.managed_path.exists(),
            "object missing after target open"
        );
        let merged = target.import_aerie_library(&source_root).unwrap();
        assert_eq!(merged.failed, 0, "{:?}", merged.errors);
        assert_eq!(merged.imported, 1);
        let persisted = target.assets().unwrap();
        assert_eq!(persisted[0].rating, 5);
        assert_eq!(persisted[0].tags, vec!["merged"]);
        assert_eq!(persisted[0].folders, vec!["Archive/Print"]);
        assert_eq!(persisted[0].notes, "merged note");
        assert_eq!(persisted[0].url, "https://example.com/merged");
        assert_eq!(persisted[0].order.get("Archive/Print").copied(), Some(0.5));
        assert_eq!(target.comments(&persisted[0].id).unwrap().len(), 1);
        assert_eq!(
            target.comments(&persisted[0].id).unwrap()[0].text,
            "merged comment"
        );
        assert!(target_root.join("icon.png").exists());
        let _ = fs::remove_dir_all(target_root);
        let _ = fs::remove_dir_all(source_root);
        let _ = fs::remove_dir_all(seed_dir);
    }

    #[test]
    fn rotates_and_center_crops_raster_images() {
        let root = std::env::temp_dir().join(format!("aerie-test-{}", Uuid::new_v4()));
        let seed_dir = std::env::temp_dir().join(format!("aerie-seed-{}", Uuid::new_v4()));
        fs::create_dir_all(&seed_dir).unwrap();
        let seed = seed_dir.join("wide.png");
        image::RgbImage::from_fn(20, 10, |x, _y| {
            if x < 10 {
                image::Rgb([255, 0, 0])
            } else {
                image::Rgb([0, 0, 255])
            }
        })
        .save(&seed)
        .unwrap();
        let mut library = Library::open(root.clone()).unwrap();
        let asset = library.import_paths(&[seed]).unwrap().assets[0].clone();
        let rotated = library.transform_image(&asset.id, "rotate90").unwrap();
        assert_eq!((rotated.width, rotated.height), (Some(10), Some(20)));
        let undone = library.undo_image_edit(&asset.id).unwrap();
        assert_eq!((undone.width, undone.height), (Some(20), Some(10)));
        let redone = library.redo_image_edit(&asset.id).unwrap();
        assert_eq!((redone.width, redone.height), (Some(10), Some(20)));
        let cropped = library.crop_image_center(&asset.id, 1, 1).unwrap();
        assert_eq!((cropped.width, cropped.height), (Some(10), Some(10)));
        let persisted = library
            .assets()
            .unwrap()
            .into_iter()
            .find(|candidate| candidate.id == asset.id)
            .unwrap();
        assert_eq!((persisted.width, persisted.height), (Some(10), Some(10)));
        assert_eq!(persisted.sha256, cropped.sha256);
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn renders_stl_previews_as_shaded_geometry() {
        let root = std::env::temp_dir().join(format!("aerie-stl-shaded-test-{}", Uuid::new_v4()));
        fs::create_dir_all(&root).unwrap();
        fs::write(
            root.join("test.stl"),
            "solid test\nfacet normal 0 0 1\nouter loop\nvertex -1 -1 0\nvertex 1 -1 0\nvertex 1 1 0\nendloop\nendfacet\nfacet normal 0 0 1\nouter loop\nvertex -1 -1 0\nvertex 1 1 0\nvertex -1 1 0\nendloop\nendfacet\nendsolid test\n",
        )
        .unwrap();
        let output = root.join("stl.jpg");
        model_preview_thumbnail(&root.join("test.stl"), &output).unwrap();
        let image = image::open(&output).unwrap().to_rgb8();
        let shaded = image
            .pixels()
            .filter(|pixel| pixel.0 != [248, 249, 252])
            .count();
        assert!(shaded > 500, "shaded pixels {shaded}");
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn renders_obj_previews_with_material_colors() {
        let root = std::env::temp_dir().join(format!("aerie-obj-material-test-{}", Uuid::new_v4()));
        fs::create_dir_all(&root).unwrap();
        fs::write(
            root.join("test.mtl"),
            "newmtl red\nKd 1.0 0.0 0.0\nnewmtl blue\nKd 0.0 0.0 1.0\n",
        )
        .unwrap();
        fs::write(
            root.join("test.obj"),
            "mtllib test.mtl\nv -1 -1 0\nv 1 -1 0\nv 1 1 0\nv -1 1 0\nusemtl red\nf 1 2 3\nusemtl blue\nf 1 3 4\n",
        )
        .unwrap();
        let output = root.join("obj.jpg");
        model_preview_thumbnail(&root.join("test.obj"), &output).unwrap();
        let image = image::open(&output).unwrap().to_rgb8();
        let red = image
            .pixels()
            .filter(|pixel| {
                pixel[0] > pixel[1].saturating_mul(2) && pixel[0] > pixel[2].saturating_mul(2)
            })
            .count();
        let blue = image
            .pixels()
            .filter(|pixel| {
                pixel[2] > pixel[0].saturating_mul(2) && pixel[2] > pixel[1].saturating_mul(2)
            })
            .count();
        assert!(red > 100, "red pixels {red}");
        assert!(blue > 100, "blue pixels {blue}");
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn imports_obj_material_and_texture_sidecars() {
        let library_root =
            std::env::temp_dir().join(format!("aerie-lib-obj-sidecars-{}", Uuid::new_v4()));
        let source_root =
            std::env::temp_dir().join(format!("aerie-src-obj-sidecars-{}", Uuid::new_v4()));
        fs::create_dir_all(&source_root).unwrap();
        let mut texture_image = image::RgbImage::new(2, 2);
        texture_image.put_pixel(0, 0, image::Rgb([255, 255, 255]));
        texture_image.put_pixel(1, 0, image::Rgb([30, 30, 30]));
        texture_image.put_pixel(0, 1, image::Rgb([180, 180, 180]));
        texture_image.put_pixel(1, 1, image::Rgb([255, 255, 255]));
        texture_image.save(source_root.join("texture.png")).unwrap();
        fs::write(
            source_root.join("test.mtl"),
            "newmtl textured\nKd 1.0 1.0 1.0\nmap_Kd texture.png\n",
        )
        .unwrap();
        let source_obj = source_root.join("test.obj");
        fs::write(
            &source_obj,
            "mtllib test.mtl\nv -1 -1 0\nv 1 -1 0\nv 1 1 0\nvt 0 0\nvt 1 0\nvt 1 1\nvn 0 0 1\nusemtl textured\nf 1/1/1 2/2/1 3/3/1\n",
        )
        .unwrap();
        let mut library = Library::open(library_root.clone()).unwrap();
        let report = library.import_paths(&[source_obj]).unwrap();
        let asset = &report.assets[0];
        let managed_obj = fs::read_to_string(&asset.managed_path).unwrap();
        assert!(managed_obj.contains(&format!("mtllib {}-material1.mtl", asset.id)));
        let managed_mtl = library_root
            .join("objects")
            .join(format!("{}-material1.mtl", asset.id));
        assert!(managed_mtl.is_file());
        let mtl_text = fs::read_to_string(managed_mtl).unwrap();
        assert!(mtl_text.contains("map_Kd "), "{mtl_text}");
        let model = parse_obj_shaded(&asset.managed_path).unwrap();
        assert_eq!(model.textures.len(), 1);
        assert!(asset.thumbnail_path.is_some());
        let _ = fs::remove_dir_all(library_root);
        let _ = fs::remove_dir_all(source_root);
    }

    #[test]
    fn renders_obj_previews_with_texture_maps() {
        let root = std::env::temp_dir().join(format!("aerie-obj-texture-test-{}", Uuid::new_v4()));
        fs::create_dir_all(&root).unwrap();
        let mut texture_image = image::RgbImage::new(2, 2);
        texture_image.put_pixel(0, 0, image::Rgb([255, 255, 255]));
        texture_image.put_pixel(1, 0, image::Rgb([40, 40, 40]));
        texture_image.put_pixel(0, 1, image::Rgb([180, 180, 180]));
        texture_image.put_pixel(1, 1, image::Rgb([255, 255, 255]));
        texture_image.save(root.join("texture.png")).unwrap();
        fs::write(
            root.join("test.mtl"),
            "newmtl textured\nKd 1.0 1.0 1.0\nmap_Kd texture.png\n",
        )
        .unwrap();
        fs::write(
            root.join("test.obj"),
            "mtllib test.mtl\nv -1 -1 0\nv 1 -1 0\nv 1 1 0\nvt 0 0\nvt 1 0\nvt 1 1\nvn 0 0 1\nusemtl textured\nf 1/1/1 2/2/1 3/3/1\n",
        )
        .unwrap();
        let model = parse_obj_shaded(&root.join("test.obj")).unwrap();
        assert_eq!(model.textures.len(), 1);
        assert_eq!(model.faces[0].texture, Some(0));
        assert!(model.faces[0].uvs.is_some());
        assert!(model.faces[0].normals.is_some());
        let output = root.join("obj.jpg");
        model_preview_thumbnail(&root.join("test.obj"), &output).unwrap();
        assert!(output.exists());
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn decodes_additional_raster_formats_natively() {
        let mut tga = vec![0, 0, 2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 2, 0, 1, 0, 24, 0];
        tga.extend([0, 0, 255, 0, 255, 0]);
        let root = std::env::temp_dir().join(format!("aerie-codec-test-{}", Uuid::new_v4()));
        fs::create_dir_all(&root).unwrap();
        let tga_path = root.join("sample.tga");
        fs::write(&tga_path, &tga).unwrap();
        let decoded_tga = image::open(&tga_path).expect("TGA decode");
        assert_eq!((decoded_tga.width(), decoded_tga.height()), (2, 1));

        let mut pnm = b"P6\n2 1\n255\n".to_vec();
        pnm.extend([255, 0, 0, 0, 255, 0]);
        let decoded_pnm = image::load_from_memory(&pnm).expect("PNM decode");
        assert_eq!((decoded_pnm.width(), decoded_pnm.height()), (2, 1));

        let mut qoi = Vec::new();
        image::DynamicImage::ImageRgb8(image::RgbImage::from_pixel(2, 1, image::Rgb([9, 8, 7])))
            .write_to(&mut std::io::Cursor::new(&mut qoi), image::ImageFormat::Qoi)
            .expect("QOI encode");
        let decoded_qoi = image::load_from_memory(&qoi).expect("QOI decode");
        assert_eq!((decoded_qoi.width(), decoded_qoi.height()), (2, 1));
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn renders_glb_previews_with_base_color_materials() {
        let root = std::env::temp_dir().join(format!("aerie-glb-material-test-{}", Uuid::new_v4()));
        fs::create_dir_all(&root).unwrap();
        fs::write(root.join("test.glb"), glb_fixture()).unwrap();
        let model = parse_glb_shaded(&root.join("test.glb")).unwrap();
        let min_x = model
            .vertices
            .iter()
            .map(|vertex| vertex[0])
            .fold(f32::INFINITY, f32::min);
        let max_x = model
            .vertices
            .iter()
            .map(|vertex| vertex[0])
            .fold(f32::NEG_INFINITY, f32::max);
        assert!((min_x + 0.3).abs() < 0.001, "min_x {min_x}");
        assert!((max_x - 0.7).abs() < 0.001, "max_x {max_x}");
        assert_eq!(model.textures.len(), 1);
        assert!(model.faces.iter().all(|face| face.texture == Some(0)));
        assert!(model.faces.iter().all(|face| face.uvs.is_some()));
        assert!(model.faces.iter().all(|face| face.normals.is_some()));
        let output = root.join("glb.jpg");
        model_preview_thumbnail(&root.join("test.glb"), &output).unwrap();
        let image = image::open(&output).unwrap().to_rgb8();
        let reddish = image
            .pixels()
            .filter(|pixel| pixel[0] > pixel[1] && pixel[0] > pixel[2])
            .count();
        assert!(reddish > 500, "reddish pixels {reddish}");
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn resets_custom_thumbnails_to_generated_thumbnails() {
        let root = std::env::temp_dir().join(format!("aerie-thumb-reset-test-{}", Uuid::new_v4()));
        let source_root =
            std::env::temp_dir().join(format!("aerie-thumb-reset-src-{}", Uuid::new_v4()));
        fs::create_dir_all(&source_root).unwrap();
        let source = source_root.join("source.png");
        image::DynamicImage::ImageRgb8(image::RgbImage::from_pixel(
            8,
            8,
            image::Rgb([220, 20, 20]),
        ))
        .save(&source)
        .unwrap();
        let custom = source_root.join("custom.png");
        image::DynamicImage::ImageRgb8(image::RgbImage::from_pixel(
            8,
            8,
            image::Rgb([20, 20, 220]),
        ))
        .save(&custom)
        .unwrap();
        let mut library = Library::open(root.clone()).unwrap();
        let report = library.import_paths(&[source]).unwrap();
        let asset = &report.assets[0];
        let customized = library.set_custom_thumbnail(&asset.id, &custom).unwrap();
        let custom_path = customized.thumbnail_path.clone().unwrap();
        assert!(
            custom_path
                .file_name()
                .unwrap()
                .to_str()
                .unwrap()
                .starts_with("custom-")
        );
        assert!(custom_path.is_file());
        let reset = library.reset_thumbnail(&asset.id).unwrap();
        let reset_path = reset.thumbnail_path.unwrap();
        assert_eq!(
            reset_path,
            root.join("thumbnails").join(format!("{}.jpg", asset.id))
        );
        assert!(reset_path.is_file());
        assert!(!custom_path.exists());
        let _ = fs::remove_dir_all(root);
        let _ = fs::remove_dir_all(source_root);
    }

    #[test]
    fn metadata_csv_preserves_license_attribution_and_escapes_values() {
        let asset = Asset {
            id: "id".into(),
            name: "reference, one.jpg".into(),
            managed_path: Default::default(),
            thumbnail_path: None,
            original_path: None,
            url: "https://example.com".into(),
            attribution: Some("Example \"Author\"".into()),
            license: Some("CC-BY-4.0".into()),
            extension: "jpg".into(),
            mime: "image/jpeg".into(),
            size_bytes: 100,
            duration_seconds: Some(1.5),
            camera: Some("Canon EOS R5".into()),
            iso: Some(100.0),
            aperture: Some(2.8),
            focal_length: Some(50.0),
            shutter_speed: Some(0.01),
            captured_at: None,
            bpm: Some(120.0),
            width: Some(800),
            height: Some(600),
            rating: 5,
            notes: "line one\nline two".into(),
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
        let csv = asset_metadata_csv(&[asset]);
        let mut lines = csv.lines();
        let header = lines.next().unwrap();
        assert!(header.contains("attribution,license,camera"));
        assert!(csv.contains("\"reference, one.jpg\""));
        assert!(csv.contains("\"Example \"\"Author\"\"\",CC-BY-4.0"));
        assert!(csv.contains("\"line one\nline two\""));
    }

    #[test]
    fn normalizes_legacy_quoted_camera_values() {
        assert_eq!(
            normalize_camera_value("\"Canon\" \"Canon EOS R5\""),
            "Canon EOS R5"
        );
        assert_eq!(
            normalize_camera_value("\"Sony\" \"ILCE-7M4\""),
            "Sony ILCE-7M4"
        );
    }

    #[test]
    fn migrates_legacy_base64_folder_passwords_on_open() {
        use base64::Engine as _;
        let root = std::env::temp_dir().join(format!("aerie-pw-migrate-{}", Uuid::new_v4()));
        let library = Library::open(root.clone()).unwrap();
        drop(library);
        let legacy = base64::engine::general_purpose::STANDARD.encode("synthetic-secret");
        let conn = Connection::open(root.join("library.db")).unwrap();
        conn.execute(
            "INSERT INTO folder_entries (id,name,parent,tags_json,password,password_tips) VALUES (?1,?2,?3,?4,?5,?6)",
            params!["legacy-folder", "Legacy", Option::<String>::None, "[]", legacy, "hint"],
        )
        .unwrap();
        drop(conn);
        let library = Library::open(root.clone()).unwrap();
        let entry = library
            .folder_entries()
            .unwrap()
            .into_iter()
            .find(|entry| entry.name == "Legacy")
            .unwrap();
        let stored = entry.password.as_deref().expect("migrated password");
        assert!(crate::folder_security::is_password_hash(stored));
        assert_ne!(stored, legacy);
        assert!(!stored.contains("synthetic-secret"));
        assert!(crate::folder_security::verify_password(
            stored,
            "synthetic-secret"
        ));
        assert!(!crate::folder_security::verify_password(stored, "wrong"));
        let mut ids = std::collections::HashMap::new();
        ids.insert("Legacy".to_string(), "legacy-folder".to_string());
        let tree = eagle_folder_tree(&ids, &library.folder_entries().unwrap());
        assert_eq!(tree[0].get("password"), Some(&Value::Null));
        drop(library);
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn remove_forever_is_atomic_and_cleans_related_data_and_sidecars() {
        let root = std::env::temp_dir().join(format!("aerie-delete-{}", Uuid::new_v4()));
        let source_dir = std::env::temp_dir().join(format!("aerie-delete-src-{}", Uuid::new_v4()));
        fs::create_dir_all(&source_dir).unwrap();
        let source = source_dir.join("delete-me.png");
        image::RgbImage::from_pixel(8, 8, image::Rgb([12, 34, 56]))
            .save(&source)
            .unwrap();
        let mut library = Library::open(root.clone()).unwrap();
        let report = library.import_paths(&[source]).unwrap();
        let asset = report.assets[0].clone();
        let managed = asset.managed_path.clone();
        let thumbnail = asset.thumbnail_path.clone().unwrap();
        let sidecar = root
            .join("objects")
            .join(format!("{}-material0.mtl", asset.id));
        let subtitle = root
            .join("objects")
            .join(format!("{}.subtitles.srt", asset.id));
        let history_dir = root.join("history");
        let history_file = history_dir.join(format!("{}-edit.png", asset.id));
        fs::write(&sidecar, "newmtl synthetic").unwrap();
        fs::write(&subtitle, "1\n00:00:00,000 --> 00:00:01,000\nhi\n").unwrap();
        fs::create_dir_all(&history_dir).unwrap();
        fs::write(&history_file, b"backup").unwrap();
        let grayscale_cache = root
            .join("cache")
            .join(format!("grayscale-{}-synthetic-sha.png", asset.id));
        let gif_frame = root
            .join("cache")
            .join("gif-frames")
            .join(&asset.id)
            .join("frame.png");
        let video_frame = root
            .join("thumbnails")
            .join("video-stream-v3")
            .join(&asset.id)
            .join("frame.jpg");
        let office_pdf = root
            .join("thumbnails")
            .join("office-pdf")
            .join(format!("{}.pdf", asset.id));
        let pdf_page = root
            .join("thumbnails")
            .join("pdf-pages")
            .join(&asset.id)
            .join("page-0001.png");
        for path in [
            &grayscale_cache,
            &gif_frame,
            &video_frame,
            &office_pdf,
            &pdf_page,
        ] {
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, b"cache").unwrap();
        }
        library
            .conn
            .execute(
                "INSERT INTO image_edit_history (asset_id,direction,operation,asset_json,backup_path,created_at) VALUES (?1,'undo','synthetic','{}',?2,'2026-01-01T00:00:00Z')",
                params![asset.id, format!("history/{}-edit.png", asset.id)],
            )
            .unwrap();
        for sql in [
            "INSERT INTO comments (id,asset_id,text,created_at) VALUES ('c1',?1,'note','2026-01-01T00:00:00Z')",
            "INSERT OR REPLACE INTO visual_embeddings (asset_id,vector_json) VALUES (?1,'[]')",
            "INSERT OR REPLACE INTO neural_embeddings (asset_id,vector_json,model) VALUES (?1,'[]','mock')",
            "INSERT OR REPLACE INTO perceptual_hashes (asset_id,fingerprint) VALUES (?1,'fp')",
            "INSERT OR REPLACE INTO asset_source_metadata (asset_id,metadata_json) VALUES (?1,'{}')",
        ] {
            library.conn.execute(sql, params![asset.id]).unwrap();
        }
        let metadata = root.join("metadata").join(format!("{}.json", asset.id));
        assert!(managed.exists());
        assert!(thumbnail.exists());
        assert!(metadata.exists());
        library.remove_forever(&asset).unwrap();
        assert!(!managed.exists());
        assert!(!thumbnail.exists());
        assert!(!metadata.exists());
        assert!(!sidecar.exists());
        assert!(!subtitle.exists());
        assert!(!history_file.exists());
        assert!(!grayscale_cache.exists());
        assert!(!gif_frame.exists());
        assert!(!root.join("cache/gif-frames").join(&asset.id).exists());
        assert!(!video_frame.exists());
        assert!(
            !root
                .join("thumbnails/video-stream-v3")
                .join(&asset.id)
                .exists()
        );
        assert!(!office_pdf.exists());
        assert!(!pdf_page.exists());
        assert!(!root.join("thumbnails/pdf-pages").join(&asset.id).exists());
        for table in [
            "assets",
            "asset_search",
            "comments",
            "visual_embeddings",
            "neural_embeddings",
            "perceptual_hashes",
            "asset_source_metadata",
            "image_edit_history",
        ] {
            let column = if table == "comments" {
                "asset_id"
            } else if table == "asset_search" {
                "id"
            } else if table == "assets" {
                "id"
            } else {
                "asset_id"
            };
            let count: i64 = library
                .conn
                .query_row(
                    &format!("SELECT COUNT(*) FROM {table} WHERE {column}=?1"),
                    params![asset.id],
                    |row| row.get(0),
                )
                .unwrap();
            assert_eq!(count, 0, "{table} still references deleted asset");
        }
        let staging_count = fs::read_dir(&root)
            .unwrap()
            .filter_map(std::result::Result::ok)
            .filter(|entry| {
                entry
                    .file_name()
                    .to_str()
                    .is_some_and(|name| name.starts_with(".aerie-delete-staging-"))
            })
            .count();
        assert_eq!(staging_count, 0);

        // A crash after staging files but before DB deletion must restore them on reopen.
        let source2 = source_dir.join("recover-me.png");
        image::RgbImage::from_pixel(6, 6, image::Rgb([80, 90, 100]))
            .save(&source2)
            .unwrap();
        let report2 = library.import_paths(&[source2]).unwrap();
        let asset2 = report2.assets[0].clone();
        let managed2 = asset2.managed_path.clone();
        let relative2 = managed2
            .strip_prefix(&root)
            .unwrap()
            .to_string_lossy()
            .to_string();
        let staging2 = root.join(".aerie-delete-staging-synthetic");
        fs::create_dir_all(&staging2).unwrap();
        fs::write(
            staging2.join("manifest.json"),
            serde_json::to_vec(&json!({
                "assetId": asset2.id,
                "entries": [{"source": relative2, "staged": "0000"}]
            }))
            .unwrap(),
        )
        .unwrap();
        fs::rename(&managed2, staging2.join("0000")).unwrap();
        assert!(!managed2.exists());
        drop(library);
        let library = Library::open(root.clone()).unwrap();
        assert!(managed2.exists(), "recovery must restore staged asset file");
        assert!(!staging2.exists());
        assert!(
            library
                .assets()
                .unwrap()
                .iter()
                .any(|item| item.id == asset2.id)
        );
        drop(library);
        let _ = fs::remove_dir_all(root);
        let _ = fs::remove_dir_all(source_dir);
    }

    #[test]
    fn indexed_search_supports_query_language_comments_and_schema_migration() {
        let root = std::env::temp_dir().join(format!("aerie-search-{}", Uuid::new_v4()));
        let seed_dir = std::env::temp_dir().join(format!("aerie-search-seed-{}", Uuid::new_v4()));
        fs::create_dir_all(&seed_dir).unwrap();
        let blue = seed_dir.join("blue-tower.png");
        let red = seed_dir.join("red-chair.png");
        image::RgbImage::from_pixel(8, 8, image::Rgb([20, 60, 200]))
            .save(&blue)
            .unwrap();
        image::RgbImage::from_pixel(8, 8, image::Rgb([200, 40, 40]))
            .save(&red)
            .unwrap();
        let mut library = Library::open(root.clone()).unwrap();
        let report = library.import_paths(&[blue, red]).unwrap();
        assert_eq!(report.failed, 0);
        let mut assets = library.assets().unwrap();
        for asset in assets.iter_mut() {
            if asset.name.contains("blue") {
                asset.notes = "Night architecture reference".into();
                asset.tags = vec!["blue".into(), "featured".into()];
                asset.folders = vec!["References/Architecture".into()];
                asset.url = "https://example.com/blue-tower".into();
                asset.rating = 4;
            } else {
                asset.notes = "Red chair studio shot".into();
                asset.tags = vec!["red".into()];
                asset.folders = vec!["References/Portraits".into()];
                asset.rating = 2;
            }
            library.update_asset(asset).unwrap();
        }
        let blue_id = assets
            .iter()
            .find(|asset| asset.name.contains("blue"))
            .unwrap()
            .id
            .clone();
        let red_id = assets
            .iter()
            .find(|asset| asset.name.contains("red"))
            .unwrap()
            .id
            .clone();
        let comment = library
            .add_comment(&blue_id, "client note about facade")
            .unwrap();
        let search = |library: &Library, query: &str| -> Vec<String> {
            let expr = crate::search_query::parse_query(query);
            let candidates = library.search_candidates(&expr).unwrap();
            let comments = library.comment_text_map().unwrap();
            let all = library.assets().unwrap();
            all.into_iter()
                .filter(|asset| {
                    candidates
                        .as_ref()
                        .is_none_or(|candidates| candidates.contains(&asset.id))
                })
                .filter(|asset| {
                    crate::search_query::evaluate_query(
                        &expr,
                        asset,
                        &comments,
                        &|_, _| false,
                        &|_, _| false,
                    )
                })
                .map(|asset| asset.id)
                .collect()
        };
        assert_eq!(search(&library, "tower"), vec![blue_id.clone()]);
        // Trigram index preserves substring semantics ("owe" inside "tower").
        assert_eq!(search(&library, "owe"), vec![blue_id.clone()]);
        assert_eq!(search(&library, "blue -studio"), vec![blue_id.clone()]);
        assert_eq!(search(&library, "studio -blue"), vec![red_id.clone()]);
        assert_eq!(search(&library, "blue OR red").len(), 2);
        assert_eq!(search(&library, "tag:featured"), vec![blue_id.clone()]);
        assert_eq!(search(&library, "folder:portraits"), vec![red_id.clone()]);
        assert_eq!(
            search(&library, "url:example.com/blue"),
            vec![blue_id.clone()]
        );
        assert_eq!(
            search(&library, "\"architecture reference\""),
            vec![blue_id.clone()]
        );
        assert_eq!(search(&library, "comment:facade"), vec![blue_id.clone()]);
        assert_eq!(search(&library, "rating:4"), vec![blue_id.clone()]);
        assert_eq!(search(&library, "ext:png").len(), 2);
        assert_eq!(search(&library, "NOT tower"), vec![red_id.clone()]);
        assert_eq!(search(&library, "a").len(), 2);

        let expr = crate::search_query::parse_query("tower");
        assert!(library.search_candidates(&expr).unwrap().is_some());
        let expr = crate::search_query::parse_query("tower OR rating:5");
        assert!(library.search_candidates(&expr).unwrap().is_none());

        library
            .update_comment(&comment.id, "updated balcony annotation")
            .unwrap();
        assert!(search(&library, "comment:facade").is_empty());
        assert_eq!(search(&library, "comment:balcony"), vec![blue_id.clone()]);
        library.remove_comment(&comment.id).unwrap();
        assert!(search(&library, "comment:balcony").is_empty());

        // Simulate an old unicode61 FTS table without url/comments columns; opening must migrate/rebuild.
        library
            .conn
            .execute_batch(
                "DROP TABLE asset_search;
                 CREATE VIRTUAL TABLE asset_search USING fts5(id UNINDEXED,name,notes,tags,folders,extension);",
            )
            .unwrap();
        drop(library);
        let library = Library::open(root.clone()).unwrap();
        let schema: String = library
            .conn
            .query_row(
                "SELECT sql FROM sqlite_master WHERE type='table' AND name='asset_search'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert!(schema.to_ascii_lowercase().contains("trigram"));
        assert!(schema.contains("comments"));
        let expr = crate::search_query::parse_query("tower");
        let candidates = library.search_candidates(&expr).unwrap().unwrap();
        assert!(candidates.contains(&blue_id));
        drop(library);
        let _ = fs::remove_dir_all(root);
        let _ = fs::remove_dir_all(seed_dir);
    }

    #[test]
    fn directory_import_preserves_folders_and_duplicate_import_policies_work() {
        let root = std::env::temp_dir().join(format!("aerie-import-folders-{}", Uuid::new_v4()));
        let seed_dir =
            std::env::temp_dir().join(format!("aerie-import-folders-seed-{}", Uuid::new_v4()));
        let nested = seed_dir.join("Nested").join("Sub");
        fs::create_dir_all(&nested).unwrap();
        let root_image = seed_dir.join("root.png");
        let nested_image = nested.join("child.png");
        image::RgbImage::from_pixel(8, 8, image::Rgb([20, 90, 180]))
            .save(&root_image)
            .unwrap();
        image::RgbImage::from_pixel(8, 8, image::Rgb([180, 90, 20]))
            .save(&nested_image)
            .unwrap();
        let mut library = Library::open(root.clone()).unwrap();
        let report = library.import_paths(&[seed_dir.clone()]).unwrap();
        assert_eq!(report.failed, 0, "{:?}", report.errors);
        assert_eq!(report.imported, 2);
        let assets = library.assets().unwrap();
        let child = assets
            .iter()
            .find(|asset| asset.name == "child.png")
            .unwrap();
        assert!(child.folders.contains(&"Nested/Sub".to_string()));
        let folder_names = library
            .folder_entries()
            .unwrap()
            .into_iter()
            .map(|entry| entry.name)
            .collect::<Vec<_>>();
        assert!(folder_names.contains(&"Nested".to_string()));
        assert!(folder_names.contains(&"Nested/Sub".to_string()));
        let duplicates = library.find_import_duplicates(&[seed_dir.clone()]).unwrap();
        assert_eq!(duplicates.len(), 2);
        let reused = library
            .import_paths_with_options(
                &[seed_dir.clone()],
                None,
                ImportOptions {
                    preserve_folders: true,
                    duplicate_policy: DuplicateImportPolicy::ReuseExisting,
                },
            )
            .unwrap();
        assert_eq!(reused.imported, 0);
        assert_eq!(reused.reused, 2);
        assert_eq!(library.assets().unwrap().len(), 2);
        let kept = library.import_paths(&[seed_dir.clone()]).unwrap();
        assert_eq!(kept.imported, 2);
        assert_eq!(library.assets().unwrap().len(), 4);

        let mut asset = library.assets().unwrap().into_iter().next().unwrap();
        asset.tags = vec!["blue".into(), "ref".into()];
        asset.imported_at = DateTime::parse_from_rfc3339("2026-03-04T12:00:00Z")
            .unwrap()
            .with_timezone(&Utc);
        asset.modified_at = None;
        assert_eq!(
            expand_rename_pattern("%N-%D-%T-*", &asset, 2),
            "3-2026-03-04-blue-ref-root"
        );
        assert_eq!(
            expand_rename_pattern("s/root/renamed/", &asset, 0),
            "renamed"
        );
        assert_eq!(expand_rename_pattern("{name}_{n:3}", &asset, 6), "root_007");
        let _ = fs::remove_dir_all(root);
        let _ = fs::remove_dir_all(seed_dir);
    }

    #[test]
    fn corrupt_library_open_does_not_create_managed_directories() {
        let root = std::env::temp_dir().join(format!("aerie-corrupt-{}", Uuid::new_v4()));
        fs::create_dir_all(&root).unwrap();
        fs::write(root.join("library.db"), b"not a sqlite database").unwrap();
        assert!(Library::open(root.clone()).is_err());
        let db_bytes = fs::read(root.join("library.db")).unwrap();
        assert_eq!(db_bytes, b"not a sqlite database");
        for directory in ["objects", "thumbnails", "metadata", "history"] {
            assert!(
                !root.join(directory).exists(),
                "corrupt open created {directory}"
            );
        }
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn custom_thumbnail_validates_image_format_bounds_symlinks_and_library_root() {
        let root = std::env::temp_dir().join(format!("aerie-custom-thumb-{}", Uuid::new_v4()));
        let outside = std::env::temp_dir().join(format!("aerie-custom-outside-{}", Uuid::new_v4()));
        fs::create_dir_all(&outside).unwrap();
        let source = outside.join("seed.png");
        image::RgbImage::from_pixel(16, 12, image::Rgb([40, 120, 200]))
            .save(&source)
            .unwrap();
        let secret = outside.join("secret.txt");
        fs::write(&secret, b"synthetic-local-secret").unwrap();
        let outside_png = outside.join("outside.png");
        image::RgbImage::from_pixel(8, 8, image::Rgb([200, 20, 20]))
            .save(&outside_png)
            .unwrap();
        let mut library = Library::open(root.clone()).unwrap();
        let report = library.import_paths(&[source.clone()]).unwrap();
        let asset = report.assets[0].clone();

        assert!(
            library
                .set_custom_thumbnail_inside_library(&asset.id, &secret)
                .is_err()
        );
        assert!(
            library
                .set_custom_thumbnail_inside_library(&asset.id, &outside_png)
                .is_err()
        );
        let inside_secret = root.join("inside-secret.txt");
        fs::write(&inside_secret, b"synthetic-local-secret").unwrap();
        assert!(
            library
                .set_custom_thumbnail_inside_library(&asset.id, &inside_secret)
                .is_err()
        );
        let inside_image = root.join("inside.png");
        image::RgbImage::from_pixel(10, 10, image::Rgb([10, 200, 10]))
            .save(&inside_image)
            .unwrap();
        let link = root.join("inside-link.png");
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(&outside_png, &link).unwrap();
            assert!(
                library
                    .set_custom_thumbnail_inside_library(&asset.id, &link)
                    .is_err()
            );
        }
        let legacy = root
            .join("thumbnails")
            .join(format!("custom-{}.txt", asset.id));
        fs::write(&legacy, b"synthetic-local-secret").unwrap();
        let updated = library
            .set_custom_thumbnail_inside_library(&asset.id, &inside_image)
            .unwrap();
        let thumbnail = updated.thumbnail_path.unwrap();
        assert_eq!(
            thumbnail.extension().and_then(|ext| ext.to_str()),
            Some("png")
        );
        assert!(!legacy.exists());
        assert!(image::open(&thumbnail).is_ok());
        assert_ne!(fs::read(&thumbnail).unwrap(), b"synthetic-local-secret");

        let huge = root.join("too-wide.png");
        image::RgbImage::from_pixel(8193, 1, image::Rgb([1, 2, 3]))
            .save(&huge)
            .unwrap();
        assert!(
            library
                .set_custom_thumbnail_inside_library(&asset.id, &huge)
                .is_err()
        );
        drop(library);
        let _ = fs::remove_dir_all(root);
        let _ = fs::remove_dir_all(outside);
    }

    #[test]
    fn eaglepack_thumbnails_are_always_valid_png_and_import_normalizes_mislabeled_jpeg() {
        let source_root =
            std::env::temp_dir().join(format!("aerie-thumb-pack-src-{}", Uuid::new_v4()));
        let target_root =
            std::env::temp_dir().join(format!("aerie-thumb-pack-dst-{}", Uuid::new_v4()));
        let seed_dir =
            std::env::temp_dir().join(format!("aerie-thumb-pack-seed-{}", Uuid::new_v4()));
        fs::create_dir_all(&seed_dir).unwrap();
        let seed = seed_dir.join("thumb-source.png");
        image::RgbImage::from_pixel(32, 24, image::Rgb([30, 140, 210]))
            .save(&seed)
            .unwrap();
        let mut source = Library::open(source_root.clone()).unwrap();
        let asset = source.import_paths(&[seed.clone()]).unwrap().assets[0].clone();
        // The generated thumbnail is JPEG; export must convert it to a real PNG
        // under the Eagle `_thumbnail.png` name.
        assert!(
            asset
                .thumbnail_path
                .as_ref()
                .is_some_and(|path| path.extension().and_then(|ext| ext.to_str()) == Some("jpg"))
        );
        let pack = seed_dir.join("thumbs.eaglepack");
        source.export_eaglepack(&[asset.clone()], &pack).unwrap();
        let archive_file = fs::File::open(&pack).unwrap();
        let mut archive = zip::ZipArchive::new(archive_file).unwrap();
        let mut exported_thumb = Vec::new();
        std::io::Read::read_to_end(
            &mut archive
                .by_name(&format!("{}.info/_thumbnail.png", asset.id))
                .unwrap(),
            &mut exported_thumb,
        )
        .unwrap();
        assert_eq!(
            image::guess_format(&exported_thumb).unwrap(),
            image::ImageFormat::Png
        );
        assert!(image::load_from_memory(&exported_thumb).is_ok());

        // Also normalize a foreign/mislabeled pack that stores JPEG bytes under
        // the `_thumbnail.png` name.
        let mislabeled = seed_dir.join("mislabeled.eaglepack");
        let output = fs::File::create(&mislabeled).unwrap();
        let mut writer = zip::ZipWriter::new(output);
        let options = zip::write::SimpleFileOptions::default();
        writer.start_file("pack.json", options).unwrap();
        writer
            .write_all(
                serde_json::to_string(&json!({
                    "images": [{ "id": "MISLABELED", "name": "mislabeled", "ext": "png" }],
                    "folders": []
                }))
                .unwrap()
                .as_bytes(),
            )
            .unwrap();
        writer
            .start_file("MISLABELED.info/metadata.json", options)
            .unwrap();
        writer
            .write_all(
                br#"{"id":"MISLABELED","name":"mislabeled","ext":"png","tags":[],"folders":[]}"#,
            )
            .unwrap();
        writer
            .start_file("MISLABELED.info/mislabeled.png", options)
            .unwrap();
        writer.write_all(&fs::read(&seed).unwrap()).unwrap();
        writer
            .start_file("MISLABELED.info/_thumbnail.png", options)
            .unwrap();
        let jpeg_path = seed_dir.join("thumb.jpg");
        image::RgbImage::from_pixel(16, 16, image::Rgb([200, 60, 30]))
            .save(&jpeg_path)
            .unwrap();
        writer.write_all(&fs::read(&jpeg_path).unwrap()).unwrap();
        writer.finish().unwrap();

        let mut target = Library::open(target_root.clone()).unwrap();
        let report = target.import_eaglepack(&mislabeled).unwrap();
        assert_eq!(report.failed, 0, "{:?}", report.errors);
        let imported = &report.assets[0];
        let thumbnail_path = imported.thumbnail_path.clone().unwrap();
        assert_eq!(
            thumbnail_path.extension().and_then(|ext| ext.to_str()),
            Some("png")
        );
        let bytes = fs::read(&thumbnail_path).unwrap();
        assert_eq!(
            image::guess_format(&bytes).unwrap(),
            image::ImageFormat::Png
        );
        assert!(image::open(&thumbnail_path).is_ok());
        let _ = fs::remove_dir_all(source_root);
        let _ = fs::remove_dir_all(target_root);
        let _ = fs::remove_dir_all(seed_dir);
    }
}
