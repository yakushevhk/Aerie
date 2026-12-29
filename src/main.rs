mod app_asset_operations;
mod app_catalog;
mod app_context_menus;
mod app_import;
mod app_keyboard_actions;
mod app_layout;
mod app_library_state;
mod app_library_tools;
mod app_navigation;
mod app_overlays;
mod app_playback;
mod app_preview;
mod formatting;
mod i18n;
mod operation_history;
mod preview_geometry;
mod settings;
mod shortcuts;
mod smart_rules;
mod system_dependencies;
mod theme;
mod ui_helpers;

use aerie::query::{numeric_query_match, scaled_size_query_match};
use formatting::{format_duration, format_size, parse_hex};
use i18n::{interface_language, language_from_name, set_interface_language, system_language, tr};
use operation_history::{
    CatalogAssetSnapshot, CatalogOperationSnapshot, OperationHistoryEntry, StoredOperationHistory,
    load_operation_history,
};
use preview_geometry::{
    PreviewDrag, PreviewDragAction, PreviewDragMode, preview_drag_rect, preview_image_metrics,
    preview_scaled_image_origin,
};
use settings::{Preferences, SavedFilter};
use shortcuts::{
    SHORTCUT_SPECS, ShortcutSpec, actions::*, register_key_bindings, shortcut_overrides,
    shortcut_overrides_path,
};
use smart_rules::{
    SmartConditionBuilder, SmartRuleBuilderRow, builder_smart_rule, smart_rule_fields,
};
use system_dependencies::dependency_rows;
use theme::{
    InterfaceTheme, apply_component_theme, interface_theme, preferences_interface_theme,
    set_interface_theme, set_system_dark, th, window_dark,
};
use ui_helpers::{artwork, meta_row, section_label};

use aerie::model::{
    Asset, KindFilter, QuickAccessItem, SidebarSelection, SmartCondition, SmartFolder, SortMode,
    TagGroup, date_query_match, palette_color_similarity_match_with_accuracy,
    sort_assets_by_order_direction, sort_assets_manual_order_direction, sort_assets_pinned,
};
use aerie::{
    api,
    library::{ImportControl, Library},
    subtitles::SubtitleCue,
};
use chrono::{Duration, Utc};
use gpui::Role;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::{Disableable as _, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use image::AnimationDecoder as _;
use rayon::prelude::*;
use std::cell::{Cell, RefCell};
use std::collections::hash_map::DefaultHasher;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::hash::{Hash, Hasher};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering as AtomicOrdering};
use std::sync::{Arc, RwLock};

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
enum LayoutMode {
    Grid,
    Waterfall,
    Justified,
    List,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum DuplicateScanScope {
    All,
    CurrentList,
    Selected,
}

#[derive(Default)]
struct GifPreviewState {
    asset_id: Option<String>,
    frames: Vec<PathBuf>,
    delays: Vec<f32>,
    index: usize,
    elapsed_ms: f32,
    playing: bool,
}

#[derive(Debug, Default)]
struct ExportControl {
    cancelled: AtomicBool,
    completed: AtomicUsize,
    total: AtomicUsize,
}

impl ExportControl {
    fn cancel(&self) {
        self.cancelled.store(true, AtomicOrdering::Relaxed);
    }

    fn is_cancelled(&self) -> bool {
        self.cancelled.load(AtomicOrdering::Relaxed)
    }

    fn set_total(&self, total: usize) {
        self.total.store(total, AtomicOrdering::Relaxed);
    }

    fn complete_one(&self) {
        self.completed.fetch_add(1, AtomicOrdering::Relaxed);
    }

    fn progress(&self) -> (usize, usize) {
        (
            self.completed.load(AtomicOrdering::Relaxed),
            self.total.load(AtomicOrdering::Relaxed),
        )
    }
}

#[derive(Clone, Debug)]
struct PendingCustomExport {
    jobs: Vec<aerie::library::RasterExportJob>,
    destination: PathBuf,
    format: aerie::library::ExportImageFormat,
    max_width: Option<u32>,
    max_height: Option<u32>,
}

#[derive(Clone, Debug)]
struct PendingArchiveExport {
    assets: Vec<Asset>,
    destination_directory: PathBuf,
    library_root: PathBuf,
}

#[derive(Clone, Debug)]
struct PendingBundleExport {
    jobs: Vec<aerie::library::BundleExportJob>,
    library_root: PathBuf,
    asset_count: usize,
}

#[derive(Clone, Debug)]
struct AssetDrag {
    asset_ids: Vec<String>,
    source_index: usize,
    name: String,
    position: gpui::Point<gpui::Pixels>,
}

impl AssetDrag {
    fn new(asset_ids: Vec<String>, source_index: usize, name: String) -> Self {
        Self {
            asset_ids,
            source_index,
            name,
            position: Default::default(),
        }
    }

    fn position(mut self, position: gpui::Point<gpui::Pixels>) -> Self {
        self.position = position;
        self
    }
}

impl Render for AssetDrag {
    fn render(&mut self, _: &mut Window, _: &mut Context<'_, Self>) -> impl IntoElement {
        div()
            .pl(self.position.x - px(72.0))
            .pt(self.position.y - px(24.0))
            .child(
                div()
                    .w(px(144.0))
                    .h(px(48.0))
                    .rounded_lg()
                    .bg(rgb(0x3975f5).opacity(0.88))
                    .text_color(rgb(th(0xffffff, 0x24262d)))
                    .text_xs()
                    .flex()
                    .items_center()
                    .justify_center()
                    .shadow_lg()
                    .child(self.name.clone()),
            )
    }
}

impl LayoutMode {
    fn label(self) -> &'static str {
        match self {
            Self::Grid => "Grid",
            Self::Waterfall => "Waterfall",
            Self::Justified => "Justified",
            Self::List => "List",
        }
    }

    fn next(self) -> Self {
        match self {
            Self::Grid => Self::Waterfall,
            Self::Waterfall => Self::Justified,
            Self::Justified => Self::List,
            Self::List => Self::Grid,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
enum ThumbnailBackground {
    None,
    Light,
    Gray,
    Dark,
    Grid,
}

impl ThumbnailBackground {
    fn label(self) -> &'static str {
        match self {
            Self::None => "None",
            Self::Light => "White",
            Self::Gray => "Gray",
            Self::Dark => "Black",
            Self::Grid => "Grid",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
enum ShapeFilter {
    Any,
    Landscape,
    Portrait,
    Square,
    Panoramic,
    FourThree,
    ThreeFour,
    SixteenNine,
    NineSixteen,
}

impl ShapeFilter {
    fn label(self) -> &'static str {
        match self {
            Self::Any => "Shape",
            Self::Landscape => "Landscape",
            Self::Portrait => "Portrait",
            Self::Square => "Square",
            Self::Panoramic => "Panoramic",
            Self::FourThree => "4:3",
            Self::ThreeFour => "3:4",
            Self::SixteenNine => "16:9",
            Self::NineSixteen => "9:16",
        }
    }

    fn next(self) -> Self {
        match self {
            Self::Any => Self::Landscape,
            Self::Landscape => Self::Portrait,
            Self::Portrait => Self::Square,
            Self::Square => Self::Panoramic,
            Self::Panoramic => Self::FourThree,
            Self::FourThree => Self::ThreeFour,
            Self::ThreeFour => Self::SixteenNine,
            Self::SixteenNine => Self::NineSixteen,
            Self::NineSixteen => Self::Any,
        }
    }

    fn matches(self, asset: &Asset) -> bool {
        let (Some(width), Some(height)) = (asset.width, asset.height) else {
            return self == Self::Any;
        };
        if width == 0 || height == 0 {
            return self == Self::Any;
        }
        match self {
            Self::Any => true,
            Self::Landscape => width > height && (width as f64) / (height as f64) < 2.5,
            Self::Portrait => height > width && (height as f64) / (width as f64) < 2.5,
            Self::Square => width == height,
            Self::Panoramic => {
                (width as f64) / (height as f64) >= 2.5 || (height as f64) / (width as f64) >= 2.5
            }
            Self::FourThree => aerie::model::aspect_ratio_query_match(width, height, "4:3"),
            Self::ThreeFour => aerie::model::aspect_ratio_query_match(width, height, "3:4"),
            Self::SixteenNine => aerie::model::aspect_ratio_query_match(width, height, "16:9"),
            Self::NineSixteen => aerie::model::aspect_ratio_query_match(width, height, "9:16"),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
enum FontFilter {
    Any,
    Activated,
    Deactivated,
}

impl FontFilter {
    fn label(self) -> &'static str {
        match self {
            Self::Any => "Fonts",
            Self::Activated => "Fonts: active",
            Self::Deactivated => "Fonts: inactive",
        }
    }

    fn next(self) -> Self {
        match self {
            Self::Any => Self::Activated,
            Self::Activated => Self::Deactivated,
            Self::Deactivated => Self::Any,
        }
    }

    fn matches(self, asset: &Asset) -> bool {
        match self {
            Self::Any => true,
            Self::Activated | Self::Deactivated => {
                if !asset.is_font() {
                    return false;
                }
                let activated = dirs::home_dir().is_some_and(|home| {
                    home.join(".local/share/fonts/aerie")
                        .join(format!("{}.{}", asset.id, asset.extension))
                        .exists()
                });
                if self == Self::Activated {
                    activated
                } else {
                    !activated
                }
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
enum AnnotationFilter {
    Any,
    Has,
    None,
    Rectangles,
}

impl AnnotationFilter {
    fn label(self) -> &'static str {
        match self {
            Self::Any => "Annotations",
            Self::Has => "Has annotations",
            Self::None => "No annotations",
            Self::Rectangles => "Rect annotations",
        }
    }

    fn next(self) -> Self {
        match self {
            Self::Any => Self::Has,
            Self::Has => Self::Rectangles,
            Self::Rectangles => Self::None,
            Self::None => Self::Any,
        }
    }
}

fn smart_rule_builder_row(
    window: &mut Window,
    cx: &mut Context<Aerie>,
    field_index: usize,
) -> SmartRuleBuilderRow {
    let value_input = cx.new(|cx| {
        InputState::new(window, cx).placeholder(smart_rule_fields()[field_index].placeholder)
    });
    SmartRuleBuilderRow {
        value_input,
        field_index,
        op_index: 0,
    }
}

struct SearchCache {
    expr: aerie::search_query::SearchExpr,
    candidates: Option<HashSet<String>>,
    comments: HashMap<String, String>,
    error: Option<String>,
}

struct Aerie {
    library: Option<Library>,
    library_error: Option<String>,
    focus_handle: FocusHandle,
    compact_navigation_focus: FocusHandle,
    modal_focus: FocusHandle,
    library_root: Arc<RwLock<PathBuf>>,
    api_port: Option<u16>,
    local_api_enabled: bool,
    cache_budget_mb: u64,
    assets: Vec<Asset>,
    smart_folders: Vec<SmartFolder>,
    selection: SidebarSelection,
    selected_asset: Option<String>,
    selected_assets: HashSet<String>,
    sort_mode: SortMode,
    kind_filter: KindFilter,
    minimum_rating: u8,
    exact_rating: Option<u8>,
    card_width: f32,
    waterfall_list_state: gpui::ListState,
    waterfall_layout_signature: Cell<u64>,
    layout_mode: LayoutMode,
    query: String,
    search_cache: RefCell<Option<(String, Rc<SearchCache>)>>,
    ai_search_results: BTreeMap<String, BTreeMap<String, f32>>,
    ai_search_pending: HashSet<String>,
    ai_search_generation: u64,
    quick_search_open: bool,
    quick_search_selected: usize,
    pending_quick_selection: Option<String>,
    quick_query: String,
    quick_history: Vec<String>,
    search_all: bool,
    quick_search_input: Entity<InputState>,
    selected_color: Option<String>,
    color_accuracy: f32,
    filter_panel_open: bool,
    toolbar_overflow_open: bool,
    shape_filter: ShapeFilter,
    shape_filter_exclude: bool,
    annotation_filter: AnnotationFilter,
    font_filter: FontFilter,
    annotation_filter_exclude: bool,
    advanced_filter_exclude: bool,
    duration_filter: String,
    size_filter: String,
    bpm_filter: String,
    camera_filter: String,
    selected_cameras: Vec<String>,
    camera_picker_open: bool,
    note_filter: String,
    url_filter: String,
    width_filter: String,
    height_filter: String,
    imported_date_filter: String,
    modified_date_filter: String,
    saved_filters: Vec<SavedFilter>,
    recent_tags: Vec<String>,
    saved_filter_name_input: Entity<InputState>,
    saved_filter_status: String,
    pending_preferences_sync: Option<Preferences>,
    preview_open: bool,
    asset_context_menu: Option<(String, f32, f32)>,
    asset_context_menu_section: Option<&'static str>,
    catalog_context_menu: Option<(SidebarSelection, f32, f32)>,
    slideshow_active: bool,
    slideshow_elapsed_ms: u64,
    preview_drag_mode: Option<PreviewDragMode>,
    preview_drag: Option<PreviewDrag>,
    preview_zoom: f32,
    preview_pan_x: f32,
    preview_pan_y: f32,
    preview_pan_drag: Option<(f32, f32, f32, f32)>,
    preview_zoom_presets_open: bool,
    preview_image_bounds: Rc<RefCell<Option<gpui::Bounds<gpui::Pixels>>>>,
    preview_grayscale: bool,
    preview_grayscale_images: Rc<RefCell<HashMap<String, PathBuf>>>,
    preview_grayscale_pending: Rc<RefCell<HashSet<String>>>,
    gif_preview_state: Rc<RefCell<GifPreviewState>>,
    gif_preview_pending: Rc<RefCell<HashSet<String>>>,
    animated_probe_cache: Rc<RefCell<HashMap<String, bool>>>,
    text_preview_cache: Rc<RefCell<Option<(String, Rc<String>)>>>,
    random_seed: u64,
    show_sidebar: bool,
    show_inspector: bool,
    show_card_names: bool,
    show_card_metadata: bool,
    include_subfolders: bool,
    show_card_annotations: bool,
    show_preview_navigator: bool,
    thumbnail_background: ThumbnailBackground,
    last_folder: Option<String>,
    playback_process: Option<Child>,
    audio_stream: Option<rodio::OutputStream>,
    audio_sink: Option<rodio::Sink>,
    playback_asset: Option<String>,
    video_frames: Vec<PathBuf>,
    video_frame_index: usize,
    video_position_seconds: f64,
    video_playing: bool,
    video_loop: bool,
    playback_volume: f32,
    playback_speed: f32,
    video_preparing: Option<String>,
    pending_video_seek: Option<f64>,
    video_directory: Option<PathBuf>,
    video_fps: f64,
    video_stream_offset: f64,
    video_decoder_complete: bool,
    video_decode_generation: u64,
    video_subtitle_cache: RefCell<(Option<String>, Rc<Vec<SubtitleCue>>)>,
    audio_progress_bounds: Rc<RefCell<Option<gpui::Bounds<gpui::Pixels>>>>,
    video_progress_bounds: Rc<RefCell<Option<gpui::Bounds<gpui::Pixels>>>>,
    preview_video_progress_bounds: Rc<RefCell<Option<gpui::Bounds<gpui::Pixels>>>>,
    preview_audio_progress_bounds: Rc<RefCell<Option<gpui::Bounds<gpui::Pixels>>>>,
    pdf_preview_state: RefCell<(Option<String>, usize, Option<usize>)>,
    operation_undo: Vec<OperationHistoryEntry>,
    operation_redo: Vec<OperationHistoryEntry>,
    smart_builder_open: bool,
    compact_navigation_open: bool,
    folder_creator_open: bool,
    collapsed_folders: HashSet<String>,
    tag_creator_open: bool,
    smart_parent_index: usize,
    editing_smart_folder: Option<String>,
    url_import_open: bool,
    pending_urls_after_import: Vec<String>,
    library_actions_open: bool,
    dependencies_open: bool,
    pending_restore: Option<PathBuf>,
    import_control: Option<Arc<ImportControl>>,
    backup_control: Option<Arc<ImportControl>>,
    export_control: Option<Arc<ExportControl>>,
    pending_custom_export: Option<PendingCustomExport>,
    archive_export_control: Option<Arc<ImportControl>>,
    pending_archive_export: Option<PendingArchiveExport>,
    bundle_export_control: Option<Arc<ImportControl>>,
    pending_bundle_export: Option<PendingBundleExport>,
    pending_import_resume: Vec<PathBuf>,
    import_errors: Vec<String>,
    status: String,
    search_input: Entity<InputState>,
    color_filter_input: Entity<InputState>,
    tag_input: Entity<InputState>,
    folder_input: Entity<InputState>,
    notes_input: Entity<InputState>,
    url_edit_input: Entity<InputState>,
    smart_name_input: Entity<InputState>,
    smart_conditions: Vec<SmartConditionBuilder>,
    url_input: Entity<InputState>,
    rename_input: Entity<InputState>,
    new_folder_input: Entity<InputState>,
    new_tag_input: Entity<InputState>,
    tag_group_input: Entity<InputState>,
    tag_groups_open: bool,
    comment_input: Entity<InputState>,
    duration_filter_input: Entity<InputState>,
    size_filter_input: Entity<InputState>,
    bpm_filter_input: Entity<InputState>,
    camera_filter_input: Entity<InputState>,
    note_filter_input: Entity<InputState>,
    url_filter_input: Entity<InputState>,
    width_filter_input: Entity<InputState>,
    height_filter_input: Entity<InputState>,
    imported_date_filter_input: Entity<InputState>,
    modified_date_filter_input: Entity<InputState>,
    editing_comment: Option<String>,
    duplicate_scan_similar: bool,
    duplicate_scan_scope: DuplicateScanScope,
    duplicate_scope_ids: HashSet<String>,
    similar_duplicate_cache: RefCell<Option<(u64, Vec<Vec<String>>)>>,
    scan_duplicate_hash_cache: aerie::model::DuplicateHashCache,
    card_annotation_counts: RefCell<HashMap<String, (usize, usize)>>,
    locked_folder_cache: RefCell<Option<(u64, HashSet<String>)>>,
    auto_import_seen: HashMap<PathBuf, (u64, u64)>,
    auto_import_enabled: bool,
    auto_import_running: bool,
    library_change_signature: u64,
    unlocked_folders: HashSet<String>,
    password_folder: Option<String>,
    pending_file_replacement: Option<(String, PathBuf)>,
    specified_export_open: bool,
    specified_export_format: aerie::library::ExportImageFormat,
    specified_export_size_input: Entity<InputState>,
    password_input: Entity<InputState>,
    new_password_input: Entity<InputState>,
    password_status: String,
    pending_delete_ids: Option<Vec<String>>,
    pending_import_duplicates:
        Option<(Vec<PathBuf>, Vec<aerie::library::DuplicateImportCandidate>)>,
    shortcut_editor_open: bool,
    shortcut_action_index: usize,
    shortcut_input: Entity<InputState>,
    shortcut_filter_input: Entity<InputState>,
    shortcut_status: String,
    _subscriptions: Vec<Subscription>,
}

fn load_quick_history(root: &std::path::Path) -> Vec<String> {
    aerie::library::read_json_with_quarantine::<Vec<String>>(
        &root.join("quick-search-history.json"),
    )
    .unwrap_or_default()
    .into_iter()
    .filter(|query| !query.trim().is_empty())
    .take(12)
    .collect()
}

fn save_quick_history(root: &std::path::Path, history: &[String]) {
    let _ = aerie::library::write_json_atomic(
        &root.join("quick-search-history.json"),
        &history.to_vec(),
    );
}

fn database_change_signature(root: &std::path::Path) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hasher = DefaultHasher::new();
    for name in ["library.db", "library.db-wal", "smartfolders.json"] {
        let path = root.join(name);
        if let Ok(metadata) = std::fs::metadata(&path) {
            metadata.len().hash(&mut hasher);
            if let Ok(modified) = metadata.modified()
                && let Ok(duration) = modified.duration_since(std::time::UNIX_EPOCH)
            {
                duration.as_nanos().hash(&mut hasher);
            }
        }
    }
    hasher.finish()
}

fn auto_import_dir(library_root: &std::path::Path) -> PathBuf {
    let base = dirs::data_dir()
        .unwrap_or_else(|| PathBuf::from(".local/share"))
        .join("aerie")
        .join("auto-import");
    let name = library_root
        .file_stem()
        .and_then(|name| name.to_str())
        .filter(|name| !name.is_empty())
        .unwrap_or("default");
    base.join(name)
}

fn tag_color_value(color: Option<&str>) -> Option<u32> {
    match color?.to_lowercase().as_str() {
        "red" => Some(0xe35d6a),
        "orange" => Some(0xf08a3c),
        "yellow" => Some(0xe8bd42),
        "green" => Some(0x43aa68),
        "aqua" | "cyan" => Some(0x38a8ad),
        "blue" => Some(0x3975f5),
        "purple" => Some(0x8c5bd6),
        "pink" => Some(0xe46cae),
        "gray" | "grey" => Some(0x8d939e),
        value => value
            .strip_prefix('#')
            .and_then(|hex| u32::from_str_radix(hex, 16).ok()),
    }
}

fn asset_bookmark_url(asset: &Asset) -> Option<String> {
    let direct = asset.url.trim();
    if direct.starts_with("http://") || direct.starts_with("https://") {
        return Some(direct.to_string());
    }
    if asset.extension == "url"
        && let Ok(contents) = std::fs::read_to_string(&asset.managed_path)
    {
        for line in contents.lines() {
            let line = line.trim();
            if line
                .get(..4)
                .is_some_and(|prefix| prefix.eq_ignore_ascii_case("url="))
                && let Some(rest) = line.get(4..)
            {
                let url = rest.trim();
                if url.starts_with("http://") || url.starts_with("https://") {
                    return Some(url.to_string());
                }
            }
        }
    }
    None
}

fn scan_video_frames(directory: &std::path::Path) -> Vec<PathBuf> {
    let mut frames = std::fs::read_dir(directory)
        .ok()
        .map(|entries| {
            entries
                .filter_map(|entry| entry.ok().map(|entry| entry.path()))
                .filter(|path| path.extension().is_some_and(|extension| extension == "jpg"))
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    frames.sort();
    frames
}

fn gif_cache_frames(directory: &std::path::Path) -> Vec<PathBuf> {
    let mut frames = std::fs::read_dir(directory)
        .ok()
        .map(|entries| {
            entries
                .filter_map(|entry| entry.ok().map(|entry| entry.path()))
                .filter(|path| path.extension().is_some_and(|extension| extension == "png"))
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    frames.sort();
    frames
}

fn load_gif_cache(directory: &std::path::Path) -> Option<(Vec<PathBuf>, Vec<f32>)> {
    if !directory.join("complete").is_file() {
        return None;
    }
    let frames = gif_cache_frames(directory);
    if frames.is_empty() {
        return None;
    }
    let delays = std::fs::read_to_string(directory.join("delays.txt"))
        .ok()?
        .lines()
        .filter_map(|line| line.parse::<f32>().ok())
        .collect::<Vec<_>>();
    if delays.len() != frames.len() {
        return None;
    }
    Some((frames, delays))
}

fn probe_animated_image(source: &std::path::Path, extension: &str) -> bool {
    if extension.eq_ignore_ascii_case("gif") {
        return true;
    }
    let Ok(bytes) = std::fs::read(source) else {
        return false;
    };
    if extension.eq_ignore_ascii_case("webp") {
        return bytes
            .get(..131072)
            .unwrap_or(&bytes)
            .windows(4)
            .any(|window| window == b"ANIM");
    }
    false
}

fn extract_animated_frames(
    source: &std::path::Path,
    directory: &std::path::Path,
    extension: &str,
) -> anyhow::Result<(Vec<PathBuf>, Vec<f32>)> {
    let _ = std::fs::remove_dir_all(directory);
    std::fs::create_dir_all(directory)?;
    let file = std::fs::File::open(source)?;
    let reader = std::io::BufReader::new(file);
    let frames = if extension.eq_ignore_ascii_case("webp") {
        image::codecs::webp::WebPDecoder::new(reader)?
            .into_frames()
            .collect_frames()?
    } else {
        image::codecs::gif::GifDecoder::new(reader)?
            .into_frames()
            .collect_frames()?
    };
    if frames.is_empty() {
        anyhow::bail!("animation contains no frames");
    }
    let mut paths = Vec::new();
    let mut delays = Vec::new();
    for (index, frame) in frames.iter().enumerate() {
        let path = directory.join(format!("frame-{index:04}.png"));
        frame.buffer().save(&path)?;
        let (numerator, denominator) = frame.delay().numer_denom_ms();
        let milliseconds = numerator as f32 / denominator.max(1) as f32;
        delays.push(if milliseconds <= 0.0 {
            100.0
        } else {
            milliseconds.max(10.0)
        });
        paths.push(path);
    }
    std::fs::write(
        directory.join("delays.txt"),
        delays
            .iter()
            .map(|delay| delay.to_string())
            .collect::<Vec<_>>()
            .join("\n"),
    )?;
    std::fs::write(directory.join("complete"), b"complete")?;
    Ok((paths, delays))
}

fn open_asset_externally(asset: &Asset, cx: &mut Context<Aerie>) {
    if let Some(url) = asset_bookmark_url(asset) {
        cx.open_url(&url);
    } else {
        cx.open_with_system(&asset.managed_path);
    }
}

impl Aerie {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        set_system_dark(window_dark(window.appearance()));
        let startup_preferences = load_preferences(&Library::default_root());
        set_interface_language(
            startup_preferences
                .language
                .as_deref()
                .and_then(language_from_name)
                .unwrap_or_else(system_language),
        );
        let focus_handle = cx.focus_handle();
        let compact_navigation_focus = cx.focus_handle().tab_stop(true);
        let modal_focus = cx.focus_handle().tab_stop(false);
        window.focus(&focus_handle, cx);
        let search_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(tr("Search references, tags, formats, ai:query…"))
        });
        let quick_search_input =
            cx.new(|cx| InputState::new(window, cx).placeholder(tr("Quick search all assets…")));
        let color_filter_input = cx.new(|cx| InputState::new(window, cx).placeholder("#RRGGBB"));
        let tag_input = cx.new(|cx| InputState::new(window, cx).placeholder(tr("Add tag")));
        let folder_input = cx.new(|cx| InputState::new(window, cx).placeholder(tr("Add folder")));
        let notes_input =
            cx.new(|cx| InputState::new(window, cx).placeholder(tr("Annotation or note")));
        let url_edit_input = cx.new(|cx| InputState::new(window, cx).placeholder(tr("Source URL")));
        let smart_name_input =
            cx.new(|cx| InputState::new(window, cx).placeholder(tr("Smart folder name")));
        let smart_conditions = vec![SmartConditionBuilder {
            rows: [0_usize, 3, 6]
                .into_iter()
                .map(|index| smart_rule_builder_row(window, cx, index))
                .collect(),
            match_any: false,
            boolean_true: true,
        }];
        let url_input = cx.new(|cx| {
            InputState::new(window, cx).placeholder("Paste one or more URLs (whitespace separated)")
        });
        let rename_input = cx
            .new(|cx| InputState::new(window, cx).placeholder("New name · use {n} for numbering"));
        let new_folder_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(tr("Folder, old -> new, or folder :: auto-tags"))
        });
        let new_tag_input =
            cx.new(|cx| InputState::new(window, cx).placeholder(tr("Tag or old -> new")));
        let tag_group_input = cx
            .new(|cx| InputState::new(window, cx).placeholder(tr("Group :: tag1, tag2 :: purple")));
        let comment_input =
            cx.new(|cx| InputState::new(window, cx).placeholder(tr("Add a comment")));
        let password_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("Current folder password"));
        let new_password_input = cx.new(|cx| {
            InputState::new(window, cx).placeholder("New password (for protecting/changing)")
        });
        let shortcut_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("ctrl-shift-c, alt-1, space…"));
        let shortcut_filter_input =
            cx.new(|cx| InputState::new(window, cx).placeholder(tr("Search shortcut actions")));
        let shortcut_filter_events = cx.subscribe(&shortcut_filter_input, |_, _, event, cx| {
            if matches!(event, InputEvent::Change) {
                cx.notify();
            }
        });
        let specified_export_size_input = cx.new(|cx| {
            InputState::new(window, cx).placeholder("Dimensions · empty, 1920 or 1920x1080")
        });
        let duration_filter_input = cx
            .new(|cx| InputState::new(window, cx).placeholder(tr("Duration sec · >10 or 10-120")));
        let size_filter_input =
            cx.new(|cx| InputState::new(window, cx).placeholder(tr("File size · >10MB or 1-50MB")));
        let bpm_filter_input =
            cx.new(|cx| InputState::new(window, cx).placeholder(tr("BPM · exact, >120 or 90-140")));
        let camera_filter_input =
            cx.new(|cx| InputState::new(window, cx).placeholder(tr("Camera make or model")));
        let note_filter_input = cx.new(|cx| {
            InputState::new(window, cx).placeholder(tr("Notes/comments contain · ! excludes"))
        });
        let url_filter_input = cx.new(|cx| {
            InputState::new(window, cx).placeholder(tr("Source URL contains · ! excludes"))
        });
        let width_filter_input = cx.new(|cx| {
            InputState::new(window, cx).placeholder(tr("Width px · >=1920, 800-2000 or !>=1920"))
        });
        let height_filter_input = cx.new(|cx| {
            InputState::new(window, cx).placeholder(tr("Height px · >=1080, 600-2000 or !>=1080"))
        });
        let imported_date_filter_input = cx.new(|cx| {
            InputState::new(window, cx).placeholder(tr("Imported · 7d or after:2024-01-01"))
        });
        let modified_date_filter_input = cx.new(|cx| {
            InputState::new(window, cx).placeholder(tr("Modified · 7d or 2024-01-01..2024-12-31"))
        });
        let saved_filter_name_input =
            cx.new(|cx| InputState::new(window, cx).placeholder(tr("Filter name")));

        let search_events = cx.subscribe(&search_input, |this, input, event, cx| {
            if matches!(event, InputEvent::Change) {
                this.query = input.read(cx).value().trim().to_string();
                this.ai_search_generation += 1;
                let generation = this.ai_search_generation;
                cx.spawn(async move |this, cx| {
                    cx.background_executor()
                        .timer(std::time::Duration::from_millis(700))
                        .await;
                    this.update(cx, |app, cx| {
                        if app.ai_search_generation == generation {
                            app.spawn_ai_search_tasks(cx);
                            cx.notify();
                        }
                    })
                    .ok();
                })
                .detach();
                cx.notify();
            }
        });
        let quick_search_events =
            cx.subscribe(&quick_search_input, |this, input, event, cx| match event {
                InputEvent::Change => {
                    this.quick_query = input.read(cx).value().trim().to_string();
                    this.quick_search_selected = 0;
                    cx.notify();
                }
                InputEvent::PressEnter { .. } => {
                    if let Some(asset) = this
                        .quick_search_results()
                        .get(this.quick_search_selected)
                        .cloned()
                    {
                        this.select_quick_result(asset.id, cx);
                    }
                }
                _ => {}
            });
        let color_filter_events = cx.subscribe(&color_filter_input, |this, input, event, cx| {
            if matches!(event, InputEvent::Change) {
                let value = input.read(cx).value().trim().to_string();
                if value.is_empty() {
                    this.selected_color = None;
                    this.save_preferences();
                    cx.notify();
                } else if value.eq_ignore_ascii_case("gray")
                    || value.eq_ignore_ascii_case("grayscale")
                {
                    this.selected_color = Some("gray".into());
                    this.save_preferences();
                    cx.notify();
                } else if let Some(parsed) = parse_hex(&value) {
                    this.selected_color = Some(format!("#{parsed:06x}"));
                    this.save_preferences();
                    cx.notify();
                }
            }
        });
        let duration_filter_events =
            cx.subscribe(&duration_filter_input, |this, input, event, cx| {
                if matches!(event, InputEvent::Change) {
                    this.duration_filter = input.read(cx).value().trim().to_string();
                    this.save_preferences();
                    cx.notify();
                }
            });
        let size_filter_events = cx.subscribe(&size_filter_input, |this, input, event, cx| {
            if matches!(event, InputEvent::Change) {
                this.size_filter = input.read(cx).value().trim().to_string();
                this.save_preferences();
                cx.notify();
            }
        });
        let bpm_filter_events = cx.subscribe(&bpm_filter_input, |this, input, event, cx| {
            if matches!(event, InputEvent::Change) {
                this.bpm_filter = input.read(cx).value().trim().to_string();
                this.save_preferences();
                cx.notify();
            }
        });
        let camera_filter_events = cx.subscribe(&camera_filter_input, |this, input, event, cx| {
            if matches!(event, InputEvent::Change) {
                this.camera_filter = input.read(cx).value().trim().to_string();
                this.save_preferences();
                cx.notify();
            }
        });
        let note_filter_events = cx.subscribe(&note_filter_input, |this, input, event, cx| {
            if matches!(event, InputEvent::Change) {
                this.note_filter = input.read(cx).value().trim().to_string();
                this.save_preferences();
                cx.notify();
            }
        });
        let url_filter_events = cx.subscribe(&url_filter_input, |this, input, event, cx| {
            if matches!(event, InputEvent::Change) {
                this.url_filter = input.read(cx).value().trim().to_string();
                this.save_preferences();
                cx.notify();
            }
        });
        let width_filter_events = cx.subscribe(&width_filter_input, |this, input, event, cx| {
            if matches!(event, InputEvent::Change) {
                this.width_filter = input.read(cx).value().trim().to_string();
                this.save_preferences();
                cx.notify();
            }
        });
        let height_filter_events = cx.subscribe(&height_filter_input, |this, input, event, cx| {
            if matches!(event, InputEvent::Change) {
                this.height_filter = input.read(cx).value().trim().to_string();
                this.save_preferences();
                cx.notify();
            }
        });
        let imported_date_filter_events =
            cx.subscribe(&imported_date_filter_input, |this, input, event, cx| {
                if matches!(event, InputEvent::Change) {
                    this.imported_date_filter = input.read(cx).value().trim().to_string();
                    this.save_preferences();
                    cx.notify();
                }
            });
        let modified_date_filter_events =
            cx.subscribe(&modified_date_filter_input, |this, input, event, cx| {
                if matches!(event, InputEvent::Change) {
                    this.modified_date_filter = input.read(cx).value().trim().to_string();
                    this.save_preferences();
                    cx.notify();
                }
            });

        let appearance_entity = cx.entity();
        let appearance_events = window.observe_window_appearance(move |window, cx| {
            set_system_dark(window_dark(window.appearance()));
            if interface_theme() == InterfaceTheme::Auto {
                apply_component_theme(interface_theme().is_dark(), cx);
                appearance_entity.update(cx, |_, cx| cx.notify());
            }
        });

        let initial_root = Library::default_root();
        let library_root = Arc::new(RwLock::new(initial_root.clone()));
        let (library, assets, status, api_port, library_error) = match Library::open(initial_root) {
            Ok(library) => {
                let assets = library.assets().unwrap_or_default();
                let api_port = api::start(library_root.clone());
                let api_status = api_port
                    .map(|_| String::new())
                    .unwrap_or_else(|| " · API unavailable".to_string());
                (
                    Some(library),
                    assets,
                    format!("{}{api_status}", tr("Library ready")),
                    api_port,
                    None,
                )
            }
            Err(error) => {
                let message = format!("{error:#}");
                (
                    None,
                    Vec::new(),
                    format!("Library error: {message}"),
                    None,
                    Some(message),
                )
            }
        };

        let smart_folders = library
            .as_ref()
            .and_then(|library| library.smart_folders().ok())
            .unwrap_or_default();
        let preferences = library
            .as_ref()
            .map(|library| load_preferences(&library.root))
            .unwrap_or_default();
        let local_api_enabled = preferences.local_api_enabled.unwrap_or(false);
        if api_port.is_some() {
            let _ = api::set_local_api_enabled(local_api_enabled);
        }
        let cache_budget_mb = preferences.cache_budget_mb.unwrap_or(1024).clamp(64, 8192);
        if let Some(library) = library.as_ref() {
            let reclaimed = aerie::library::enforce_cache_budget(
                &library.root,
                cache_budget_mb.saturating_mul(1024 * 1024),
            );
            let _ = reclaimed;
        }
        let initial_language = preferences
            .language
            .as_deref()
            .and_then(language_from_name)
            .unwrap_or_else(system_language);
        set_interface_language(initial_language);
        let initial_theme = preferences_interface_theme(&preferences);
        set_interface_theme(initial_theme);
        apply_component_theme(initial_theme.is_dark(), cx);
        let operation_history = library
            .as_ref()
            .map(|library| load_operation_history(&library.root))
            .unwrap_or_default();
        let quick_history = library
            .as_ref()
            .map(|library| load_quick_history(&library.root))
            .unwrap_or_default();

        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(std::time::Duration::from_secs(3))
                    .await;
                if this
                    .update(cx, |app, cx| {
                        app.scan_auto_import(cx);
                        if !app.preview_open {
                            app.reload_assets_if_changed(cx);
                        }
                    })
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();

        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(66))
                    .await;
                let result = this.update(cx, |this, cx| {
                    if this.slideshow_active && this.preview_open {
                        this.slideshow_elapsed_ms += 66;
                        if this.slideshow_elapsed_ms >= 3000 {
                            this.slideshow_elapsed_ms = 0;
                            this.select_asset_at_offset(1, true);
                        }
                    }
                    if let Some(directory) = this.video_directory.clone() {
                        let frames = scan_video_frames(&directory);
                        if frames.len() != this.video_frames.len() {
                            this.video_frames = frames;
                        }
                        if !this.video_frames.is_empty() {
                            this.video_preparing = None;
                        }
                        if this.video_frames.len() >= 2
                            && let Some(position) = this.pending_video_seek.take()
                        {
                            this.video_position_seconds = position;
                            let last = this.video_frames.len() - 1;
                            let stream_position = (position - this.video_stream_offset).max(0.0);
                            this.video_frame_index = (stream_position * this.video_fps)
                                .floor()
                                .clamp(0.0, last as f64)
                                as usize;
                            if let Some(sink) = &this.audio_sink {
                                let _ = sink.try_seek(std::time::Duration::from_secs_f64(position));
                            }
                            this.restart_video_stream_if_needed(position);
                        }
                        let finished = this
                            .playback_process
                            .as_mut()
                            .and_then(|child| child.try_wait().ok().flatten());
                        if let Some(status) = finished {
                            this.playback_process = None;
                            this.video_decoder_complete = status.success();
                            if status.success() && this.video_stream_offset == 0.0 {
                                let _ = std::fs::write(directory.join("complete"), b"complete");
                            }
                        }
                    }
                    let mut gif_active = false;
                    if this.preview_open
                        && this
                            .selected()
                            .is_some_and(|asset| matches!(asset.extension.as_str(), "gif" | "webp"))
                    {
                        let selected_id = this.selected_asset.clone();
                        let mut state = this.gif_preview_state.borrow_mut();
                        if state.asset_id == selected_id && state.playing && state.frames.len() > 1
                        {
                            gif_active = true;
                            state.elapsed_ms += 66.0;
                            while state.elapsed_ms
                                >= state
                                    .delays
                                    .get(state.index)
                                    .copied()
                                    .unwrap_or(100.0)
                                    .max(10.0)
                            {
                                state.elapsed_ms -= state
                                    .delays
                                    .get(state.index)
                                    .copied()
                                    .unwrap_or(100.0)
                                    .max(10.0);
                                state.index = (state.index + 1) % state.frames.len();
                            }
                        }
                    }
                    let video_active = this.video_playing && !this.video_frames.is_empty();
                    if video_active {
                        let audio_position = this.audio_sink.as_ref().map(|sink| sink.get_pos());
                        let duration = this
                            .playback_asset
                            .as_deref()
                            .and_then(|id| this.assets.iter().find(|asset| asset.id == id))
                            .and_then(|asset| asset.duration_seconds)
                            .filter(|duration| *duration > 0.0);
                        if let Some(duration) = duration {
                            let position = if let Some(position) = audio_position {
                                position.as_secs_f64()
                            } else {
                                this.video_position_seconds +=
                                    0.066 * f64::from(this.playback_speed);
                                this.video_position_seconds
                            };
                            this.video_position_seconds = position;
                            let last = this.video_frames.len() - 1;
                            let stream_position = (position - this.video_stream_offset).max(0.0);
                            let target = (stream_position * this.video_fps)
                                .floor()
                                .clamp(0.0, last as f64)
                                as usize;
                            this.video_frame_index = target;
                            if position >= duration - 0.04 {
                                if this.video_loop {
                                    this.video_position_seconds = 0.0;
                                    this.video_frame_index = 0;
                                    if let Some(sink) = &this.audio_sink {
                                        let _ = sink.try_seek(std::time::Duration::ZERO);
                                        sink.play();
                                    }
                                    if !this.video_decoder_complete {
                                        this.restart_video_stream_if_needed(0.0);
                                    }
                                } else {
                                    this.video_playing = false;
                                }
                            }
                        } else if this.video_frame_index + 1 >= this.video_frames.len() {
                            this.video_playing = false;
                        } else {
                            this.video_frame_index += 1;
                        }
                    }
                    if video_active
                        || gif_active
                        || this.slideshow_active
                        || this
                            .audio_sink
                            .as_ref()
                            .is_some_and(|sink| !sink.is_paused())
                    {
                        cx.notify();
                    }
                });
                if result.is_err() {
                    break;
                }
            }
        })
        .detach();

        for (input, value) in [
            (&color_filter_input, &preferences.selected_color),
            (&duration_filter_input, &preferences.duration_filter),
            (&size_filter_input, &preferences.size_filter),
            (&bpm_filter_input, &preferences.bpm_filter),
            (&camera_filter_input, &preferences.camera_filter),
            (&note_filter_input, &preferences.note_filter),
            (&url_filter_input, &preferences.url_filter),
            (&width_filter_input, &preferences.width_filter),
            (&height_filter_input, &preferences.height_filter),
            (
                &imported_date_filter_input,
                &preferences.imported_date_filter,
            ),
            (
                &modified_date_filter_input,
                &preferences.modified_date_filter,
            ),
        ] {
            if let Some(value) = value {
                input.update(cx, |input, cx| input.set_value(value.clone(), window, cx));
            }
        }

        let initial_library_signature = library
            .as_ref()
            .map(|library| database_change_signature(&library.root))
            .unwrap_or(0);
        let mut app = Self {
            library,
            library_error,
            library_root,
            api_port,
            local_api_enabled,
            cache_budget_mb,
            focus_handle,
            compact_navigation_focus,
            modal_focus,
            assets,
            smart_folders,
            selection: preferences
                .selection
                .clone()
                .unwrap_or(SidebarSelection::All),
            selected_asset: None,
            selected_assets: HashSet::new(),
            sort_mode: preferences.sort_mode.unwrap_or(SortMode::Newest),
            kind_filter: preferences.kind_filter.unwrap_or(KindFilter::All),
            minimum_rating: preferences.minimum_rating.unwrap_or(0),
            exact_rating: preferences.exact_rating,
            card_width: preferences.card_width.unwrap_or(176.0),
            waterfall_list_state: gpui::ListState::new(0, gpui::ListAlignment::Top, px(560.0)),
            waterfall_layout_signature: Cell::new(0),
            layout_mode: preferences.layout_mode.unwrap_or(LayoutMode::Waterfall),
            query: String::new(),
            search_cache: RefCell::new(None),
            ai_search_results: BTreeMap::new(),
            ai_search_pending: HashSet::new(),
            ai_search_generation: 0,
            quick_search_open: false,
            quick_search_selected: 0,
            pending_quick_selection: None,
            quick_query: String::new(),
            quick_history,
            search_all: preferences.search_all.unwrap_or(false),
            quick_search_input,
            selected_color: preferences.selected_color.clone(),
            color_accuracy: preferences.color_accuracy.unwrap_or(20.0).clamp(5.0, 40.0),
            filter_panel_open: preferences.filter_panel_open.unwrap_or(false),
            toolbar_overflow_open: false,
            shape_filter: preferences.shape_filter.unwrap_or(ShapeFilter::Any),
            shape_filter_exclude: preferences.shape_filter_exclude.unwrap_or(false),
            annotation_filter: preferences
                .annotation_filter
                .unwrap_or(AnnotationFilter::Any),
            font_filter: preferences.font_filter.unwrap_or(FontFilter::Any),
            annotation_filter_exclude: preferences.annotation_filter_exclude.unwrap_or(false),
            advanced_filter_exclude: preferences.advanced_filter_exclude.unwrap_or(false),
            duration_filter: preferences.duration_filter.clone().unwrap_or_default(),
            size_filter: preferences.size_filter.clone().unwrap_or_default(),
            bpm_filter: preferences.bpm_filter.clone().unwrap_or_default(),
            camera_filter: preferences.camera_filter.clone().unwrap_or_default(),
            selected_cameras: preferences.selected_cameras.clone().unwrap_or_default(),
            camera_picker_open: false,
            note_filter: preferences.note_filter.clone().unwrap_or_default(),
            url_filter: preferences.url_filter.clone().unwrap_or_default(),
            width_filter: preferences.width_filter.clone().unwrap_or_default(),
            height_filter: preferences.height_filter.clone().unwrap_or_default(),
            imported_date_filter: preferences.imported_date_filter.clone().unwrap_or_default(),
            modified_date_filter: preferences.modified_date_filter.clone().unwrap_or_default(),
            saved_filters: preferences.saved_filters.clone().unwrap_or_default(),
            recent_tags: preferences.recent_tags.clone().unwrap_or_default(),
            saved_filter_status: String::new(),
            pending_preferences_sync: None,
            preview_open: false,
            asset_context_menu: None,
            asset_context_menu_section: None,
            catalog_context_menu: None,
            slideshow_active: false,
            slideshow_elapsed_ms: 0,
            preview_drag_mode: None,
            preview_drag: None,
            preview_zoom: 1.0,
            preview_pan_x: 0.0,
            preview_pan_y: 0.0,
            preview_pan_drag: None,
            preview_zoom_presets_open: false,
            preview_image_bounds: Rc::new(RefCell::new(None)),
            preview_grayscale: preferences.preview_grayscale.unwrap_or(false),
            preview_grayscale_images: Rc::new(RefCell::new(HashMap::new())),
            preview_grayscale_pending: Rc::new(RefCell::new(HashSet::new())),
            gif_preview_state: Rc::new(RefCell::new(GifPreviewState::default())),
            gif_preview_pending: Rc::new(RefCell::new(HashSet::new())),
            animated_probe_cache: Rc::new(RefCell::new(HashMap::new())),
            text_preview_cache: Rc::new(RefCell::new(None)),
            random_seed: Utc::now().timestamp() as u64,
            show_sidebar: preferences.show_sidebar.unwrap_or(true),
            show_inspector: preferences.show_inspector.unwrap_or(true),
            show_card_names: preferences.show_card_names.unwrap_or(true),
            show_card_metadata: preferences.show_card_metadata.unwrap_or(true),
            include_subfolders: preferences.include_subfolders.unwrap_or(true),
            show_card_annotations: preferences.show_card_annotations.unwrap_or(true),
            show_preview_navigator: preferences.show_preview_navigator.unwrap_or(true),
            thumbnail_background: preferences
                .thumbnail_background
                .unwrap_or(ThumbnailBackground::None),
            last_folder: preferences.last_folder.clone(),
            playback_process: None,
            audio_stream: None,
            audio_sink: None,
            playback_asset: None,
            video_frames: Vec::new(),
            video_frame_index: 0,
            video_position_seconds: 0.0,
            video_playing: false,
            video_loop: preferences.video_loop.unwrap_or(false),
            playback_volume: preferences.playback_volume.unwrap_or(1.0).clamp(0.0, 1.5),
            playback_speed: preferences.playback_speed.unwrap_or(1.0).clamp(0.25, 4.0),
            video_preparing: None,
            pending_video_seek: None,
            video_directory: None,
            video_fps: 12.0,
            video_stream_offset: 0.0,
            video_decoder_complete: false,
            video_decode_generation: 0,
            video_subtitle_cache: RefCell::new((None, Rc::new(Vec::new()))),
            audio_progress_bounds: Rc::new(RefCell::new(None)),
            video_progress_bounds: Rc::new(RefCell::new(None)),
            preview_video_progress_bounds: Rc::new(RefCell::new(None)),
            preview_audio_progress_bounds: Rc::new(RefCell::new(None)),
            pdf_preview_state: RefCell::new((None, 1, None)),
            operation_undo: operation_history.undo,
            operation_redo: operation_history.redo,
            smart_builder_open: false,
            compact_navigation_open: false,
            folder_creator_open: false,
            collapsed_folders: preferences
                .collapsed_folders
                .clone()
                .unwrap_or_default()
                .into_iter()
                .collect(),
            tag_creator_open: false,
            smart_parent_index: 0,
            editing_smart_folder: None,
            url_import_open: false,
            pending_urls_after_import: Vec::new(),
            library_actions_open: false,
            dependencies_open: false,
            pending_restore: None,
            import_control: None,
            backup_control: None,
            export_control: None,
            pending_custom_export: None,
            archive_export_control: None,
            pending_archive_export: None,
            bundle_export_control: None,
            pending_bundle_export: None,
            pending_import_resume: Vec::new(),
            import_errors: Vec::new(),
            status,
            search_input,
            color_filter_input,
            tag_input,
            folder_input,
            notes_input,
            url_edit_input,
            smart_name_input,
            smart_conditions,
            url_input,
            rename_input,
            new_folder_input,
            new_tag_input,
            tag_group_input,
            tag_groups_open: false,
            comment_input,
            duration_filter_input,
            size_filter_input,
            bpm_filter_input,
            camera_filter_input,
            note_filter_input,
            url_filter_input,
            width_filter_input,
            height_filter_input,
            imported_date_filter_input,
            modified_date_filter_input,
            saved_filter_name_input,
            editing_comment: None,
            duplicate_scan_similar: false,
            duplicate_scan_scope: DuplicateScanScope::All,
            duplicate_scope_ids: HashSet::new(),
            similar_duplicate_cache: RefCell::new(None),
            scan_duplicate_hash_cache: aerie::model::DuplicateHashCache::default(),
            card_annotation_counts: RefCell::new(HashMap::new()),
            locked_folder_cache: RefCell::new(None),
            auto_import_seen: HashMap::new(),
            auto_import_enabled: preferences.auto_import_enabled.unwrap_or(false),
            auto_import_running: false,
            library_change_signature: initial_library_signature,
            unlocked_folders: HashSet::new(),
            password_folder: None,
            pending_file_replacement: None,
            specified_export_open: false,
            specified_export_format: aerie::library::ExportImageFormat::Png,
            specified_export_size_input,
            password_input,
            new_password_input,
            password_status: String::new(),
            pending_delete_ids: None,
            pending_import_duplicates: None,
            shortcut_editor_open: false,
            shortcut_action_index: 0,
            shortcut_input,
            shortcut_filter_input,
            shortcut_status: String::new(),
            _subscriptions: vec![
                appearance_events,
                search_events,
                quick_search_events,
                color_filter_events,
                duration_filter_events,
                size_filter_events,
                bpm_filter_events,
                camera_filter_events,
                note_filter_events,
                url_filter_events,
                width_filter_events,
                height_filter_events,
                imported_date_filter_events,
                modified_date_filter_events,
                shortcut_filter_events,
            ],
        };
        app.sanitize_loaded_selection();
        app
    }

    fn save_preferences(&self) {
        if let Some(library) = &self.library {
            let preferences = Preferences {
                sort_mode: Some(self.sort_mode),
                kind_filter: Some(self.kind_filter),
                minimum_rating: Some(self.minimum_rating),
                exact_rating: self.exact_rating,
                card_width: Some(self.card_width),
                layout_mode: Some(self.layout_mode),
                show_sidebar: Some(self.show_sidebar),
                show_inspector: Some(self.show_inspector),
                show_card_names: Some(self.show_card_names),
                show_card_metadata: Some(self.show_card_metadata),
                include_subfolders: Some(self.include_subfolders),
                show_card_annotations: Some(self.show_card_annotations),
                show_preview_navigator: Some(self.show_preview_navigator),
                thumbnail_background: Some(self.thumbnail_background),
                last_folder: self.last_folder.clone(),
                selection: Some(self.selection.clone()),
                filter_panel_open: Some(self.filter_panel_open),
                shape_filter: Some(self.shape_filter),
                shape_filter_exclude: Some(self.shape_filter_exclude),
                annotation_filter: Some(self.annotation_filter),
                font_filter: Some(self.font_filter),
                annotation_filter_exclude: Some(self.annotation_filter_exclude),
                advanced_filter_exclude: Some(self.advanced_filter_exclude),
                duration_filter: Some(self.duration_filter.clone()),
                size_filter: Some(self.size_filter.clone()),
                bpm_filter: Some(self.bpm_filter.clone()),
                camera_filter: Some(self.camera_filter.clone()),
                selected_cameras: Some(self.selected_cameras.clone()),
                note_filter: Some(self.note_filter.clone()),
                url_filter: Some(self.url_filter.clone()),
                width_filter: Some(self.width_filter.clone()),
                height_filter: Some(self.height_filter.clone()),
                imported_date_filter: Some(self.imported_date_filter.clone()),
                modified_date_filter: Some(self.modified_date_filter.clone()),
                search_all: Some(self.search_all),
                playback_volume: Some(self.playback_volume),
                playback_speed: Some(self.playback_speed),
                video_loop: Some(self.video_loop),
                selected_color: self.selected_color.clone(),
                color_accuracy: Some(self.color_accuracy),
                dark_mode: Some(interface_theme().is_dark()),
                interface_theme: Some(interface_theme().name().to_ascii_uppercase()),
                preview_grayscale: Some(self.preview_grayscale),
                local_api_enabled: Some(self.local_api_enabled),
                auto_import_enabled: Some(self.auto_import_enabled),
                cache_budget_mb: Some(self.cache_budget_mb),
                language: Some(interface_language().name().to_string()),
                collapsed_folders: Some({
                    let mut folded = self.collapsed_folders.iter().cloned().collect::<Vec<_>>();
                    folded.sort();
                    folded
                }),
                saved_filters: Some(self.saved_filters.clone()),
                recent_tags: Some(self.recent_tags.clone()),
            };
            let _ = aerie::library::write_json_atomic(
                &library.root.join("preferences.json"),
                &preferences,
            );
        }
    }

    fn persist_operation_history(&mut self) {
        const OPERATION_HISTORY_LIMIT: usize = 64;
        if self.operation_undo.len() > OPERATION_HISTORY_LIMIT {
            let excess = self.operation_undo.len() - OPERATION_HISTORY_LIMIT;
            self.operation_undo.drain(..excess);
        }
        if self.operation_redo.len() > OPERATION_HISTORY_LIMIT {
            let excess = self.operation_redo.len() - OPERATION_HISTORY_LIMIT;
            self.operation_redo.drain(..excess);
        }
        if let Some(library) = &self.library {
            let history = StoredOperationHistory {
                undo: self.operation_undo.clone(),
                redo: self.operation_redo.clone(),
            };
            let _ = aerie::library::write_json_atomic(
                &library.root.join("operation-history.json"),
                &history,
            );
        }
    }
}

impl Render for Aerie {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if let Some(preferences) = self.pending_preferences_sync.take() {
            for (input, value) in [
                (&self.color_filter_input, preferences.selected_color),
                (&self.duration_filter_input, preferences.duration_filter),
                (&self.size_filter_input, preferences.size_filter),
                (&self.bpm_filter_input, preferences.bpm_filter),
                (&self.camera_filter_input, preferences.camera_filter),
                (&self.note_filter_input, preferences.note_filter),
                (&self.url_filter_input, preferences.url_filter),
                (&self.width_filter_input, preferences.width_filter),
                (&self.height_filter_input, preferences.height_filter),
                (
                    &self.imported_date_filter_input,
                    preferences.imported_date_filter,
                ),
                (
                    &self.modified_date_filter_input,
                    preferences.modified_date_filter,
                ),
            ] {
                input.update(cx, |input, cx| {
                    input.set_value(value.unwrap_or_default(), window, cx)
                });
            }
        }
        if self.pending_quick_selection.take().is_some() {
            self.query.clear();
            self.search_input
                .update(cx, |input, cx| input.set_value("", window, cx));
            self.kind_filter = KindFilter::All;
            self.minimum_rating = 0;
            self.exact_rating = None;
            self.clear_advanced_filters(window, cx);
            self.sync_inspector_inputs(window, cx);
            self.save_preferences();
            self.focus_handle.focus(window, cx);
        }
        let assets = self.active_assets();
        let count = assets.len();
        let viewport_width = f32::from(window.viewport_size().width);
        let compact_chrome = viewport_width < 1360.0;
        let narrow_sidebar = viewport_width < 960.0;
        let inspector_drawer = viewport_width < 960.0;
        let sidebar = if narrow_sidebar {
            self.compact_sidebar(cx)
        } else {
            self.sidebar(cx)
        };
        let toolbar = self.toolbar(compact_chrome, cx);
        let grid = self.grid(&assets, window, cx);
        let duplicate_bar = self.duplicate_resolution_bar(cx);
        let import_error_bar = self.import_error_bar(cx);
        let inspector = self.inspector(compact_chrome, cx);

        div()
            .id("aerie-root")
            .role(Role::Application)
            .aria_label("Aerie")
            .key_context("Aerie")
            .track_focus(&self.focus_handle)
            .on_action(cx.listener(Self::on_next_asset))
            .on_action(cx.listener(Self::on_previous_asset))
            .on_action(cx.listener(Self::on_quick_search_next))
            .on_action(cx.listener(Self::on_quick_search_previous))
            .on_action(cx.listener(Self::on_toggle_preview))
            .on_action(cx.listener(Self::on_toggle_slideshow))
            .on_action(cx.listener(Self::on_close_preview))
            .on_action(cx.listener(Self::on_trash_selection))
            .on_action(cx.listener(Self::on_duplicate_asset))
            .on_action(cx.listener(Self::on_select_all))
            .on_action(cx.listener(Self::on_focus_search))
            .on_action(cx.listener(Self::on_focus_search_all))
            .on_action(cx.listener(Self::on_rename_selection))
            .on_action(cx.listener(Self::on_switch_library_shortcut))
            .on_action(cx.listener(Self::on_focus_color_filter))
            .on_action(cx.listener(Self::on_focus_date_filter))
            .on_action(cx.listener(Self::on_focus_duration_filter))
            .on_action(cx.listener(Self::on_focus_size_filter))
            .on_action(cx.listener(Self::on_focus_bpm_filter))
            .on_action(cx.listener(Self::on_focus_camera_filter))
            .on_action(cx.listener(Self::on_focus_note_filter))
            .on_action(cx.listener(Self::on_focus_url_filter))
            .on_action(cx.listener(Self::on_focus_width_filter))
            .on_action(cx.listener(Self::on_focus_height_filter))
            .on_action(cx.listener(Self::on_paste_import))
            .on_action(cx.listener(Self::on_quick_search_open))
            .on_action(cx.listener(Self::on_toggle_filter_panel))
            .on_action(cx.listener(Self::on_reset_filter_panel))
            .on_action(cx.listener(Self::on_copy_tags_shortcut))
            .on_action(cx.listener(Self::on_paste_tags_shortcut))
            .on_action(cx.listener(Self::on_layout_grid))
            .on_action(cx.listener(Self::on_layout_justified))
            .on_action(cx.listener(Self::on_layout_waterfall))
            .on_action(cx.listener(Self::on_layout_list))
            .on_action(cx.listener(Self::on_view_all))
            .on_action(cx.listener(Self::on_view_unfiled))
            .on_action(cx.listener(Self::on_view_untagged))
            .on_action(cx.listener(Self::on_view_recent))
            .on_action(cx.listener(Self::on_view_random))
            .on_action(cx.listener(Self::on_view_trash))
            .on_action(cx.listener(Self::on_zoom_in))
            .on_action(cx.listener(Self::on_zoom_out))
            .on_action(cx.listener(Self::on_zoom_actual))
            .on_action(cx.listener(Self::on_zoom_fit))
            .on_action(cx.listener(Self::on_toggle_grayscale_preview))
            .on_action(cx.listener(Self::on_playback_step_forward))
            .on_action(cx.listener(Self::on_playback_step_backward))
            .on_action(cx.listener(Self::on_playback_volume_up))
            .on_action(cx.listener(Self::on_playback_volume_down))
            .on_action(cx.listener(Self::on_playback_speed_up))
            .on_action(cx.listener(Self::on_playback_speed_down))
            .on_action(cx.listener(Self::on_previous_video_frame))
            .on_action(cx.listener(Self::on_next_video_frame))
            .on_action(cx.listener(Self::on_previous_ten_video_frames))
            .on_action(cx.listener(Self::on_next_ten_video_frames))
            .on_action(cx.listener(Self::on_copy_current_video_frame))
            .on_action(cx.listener(Self::on_save_current_video_frame))
            .on_action(cx.listener(Self::on_copy_path_shortcut))
            .on_action(cx.listener(Self::on_copy_folder_path_shortcut))
            .on_action(cx.listener(Self::on_copy_name_shortcut))
            .on_action(cx.listener(Self::on_copy_eagle_link_shortcut))
            .on_action(cx.listener(Self::on_copy_base64_shortcut))
            .on_action(cx.listener(Self::on_copy_thumbnail_shortcut))
            .on_action(cx.listener(Self::on_refresh_thumbnail_shortcut))
            .on_action(cx.listener(Self::on_clipboard_thumbnail_shortcut))
            .on_action(cx.listener(Self::on_file_thumbnail_shortcut))
            .on_action(cx.listener(Self::on_reset_thumbnail_shortcut))
            .on_action(cx.listener(Self::on_rotate_image_shortcut))
            .on_action(cx.listener(Self::on_flip_image_shortcut))
            .on_action(cx.listener(Self::on_export_selection_shortcut))
            .on_action(cx.listener(Self::on_open_selected))
            .on_action(cx.listener(Self::on_open_asset_link))
            .on_action(cx.listener(Self::on_reveal_selected_file))
            .on_action(cx.listener(Self::on_toggle_folder_lock))
            .on_action(cx.listener(Self::on_toggle_sidebar_panel))
            .on_action(cx.listener(Self::on_toggle_inspector_panel))
            .on_action(cx.listener(Self::on_toggle_all_panels))
            .on_action(cx.listener(Self::on_toggle_card_names))
            .on_action(cx.listener(Self::on_toggle_card_metadata))
            .on_action(cx.listener(Self::on_open_preferences))
            .on_action(cx.listener(Self::on_toggle_subfolder_items))
            .on_action(cx.listener(Self::on_toggle_card_annotations))
            .on_action(cx.listener(Self::on_toggle_preview_navigator))
            .on_action(cx.listener(Self::on_add_to_last_folder))
            .on_action(cx.listener(Self::on_undo_image_edit))
            .on_action(cx.listener(Self::on_redo_image_edit))
            .on_drop(cx.listener(|this, paths: &ExternalPaths, _, cx| {
                this.import_paths(paths.paths().to_vec(), cx);
            }))
            .relative()
            .size_full()
            .bg(rgb(th(0xf1f2f4, 0x292c33)))
            .text_color(rgb(th(0x22252b, 0xe8eaf0)))
            .child(
                h_flex()
                    .size_full()
                    .children(if self.show_sidebar {
                        vec![sidebar]
                    } else {
                        Vec::new()
                    })
                    .child(
                        v_flex().flex_1().min_w_0().h_full().child(toolbar).child(
                            h_flex()
                                .flex_1()
                                .min_h(px(0.0))
                                .on_mouse_down(
                                    gpui::MouseButton::Left,
                                    cx.listener(|this, _, _, cx| {
                                        if this.toolbar_overflow_open {
                                            this.toolbar_overflow_open = false;
                                            cx.notify();
                                        }
                                    }),
                                )
                                .child(
                                    v_flex()
                                        .flex_1()
                                        .min_w_0()
                                        .h_full()
                                        .children(duplicate_bar)
                                        .children(import_error_bar)
                                        .child(div().flex_1().min_h(px(0.0)).child(grid))
                                        .child(
                                            h_flex()
                                                .h(px(24.0))
                                                .px_4()
                                                .items_center()
                                                .justify_between()
                                                .gap_3()
                                                .border_t_1()
                                                .border_color(rgb(th(0xe7e8eb, 0x343842)))
                                                .child(
                                                    div()
                                                        .flex_shrink_0()
                                                        .text_xs()
                                                        .text_color(rgb(th(0x666d79, 0xb0b7c3)))
                                                        .child(format!("{count} {}", tr("assets"))),
                                                )
                                                .child(
                                                    div()
                                                        .flex_1()
                                                        .min_w_0()
                                                        .text_xs()
                                                        .text_ellipsis()
                                                        .text_color(rgb(th(0x666d79, 0xb0b7c3)))
                                                        .child(self.status.clone()),
                                                ),
                                        ),
                                )
                                .children(
                                    if self.show_inspector
                                        && self.selected().is_some()
                                        && !inspector_drawer
                                    {
                                        vec![inspector]
                                    } else {
                                        Vec::new()
                                    },
                                ),
                        ),
                    ),
            )
            .children(self.advanced_filters_overlay(cx))
            .children(if inspector_drawer {
                self.inspector_drawer_overlay(cx)
            } else {
                None
            })
            .children(if inspector_drawer {
                self.compact_navigation_overlay(cx)
            } else {
                None
            })
            .children(self.catalog_context_menu_overlay(window, cx))
            .children(self.asset_context_menu_overlay(window, cx))
            .children(self.quick_search_overlay(cx))
            .children(self.smart_builder_overlay(cx))
            .children(self.preview_overlay(window, cx))
            .children(self.shortcut_overlay(window, cx))
            .children(self.dependencies_overlay(cx))
            .children(self.password_overlay(cx))
            .children(self.specified_export_overlay(cx))
            .children(self.replacement_overlay(cx))
            .children(self.delete_confirmation_overlay(cx))
            .children(self.duplicate_import_overlay(cx))
    }
}

fn main() {
    gpui_kit::application()
        .with_assets(gpui_kit::assets::Assets)
        .run(|cx| {
            gpui_kit::init(cx);
            register_key_bindings(cx);
            let bounds = Bounds::centered(None, size(px(1440.0), px(920.0)), cx);
            gpui_kit::open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(bounds)),
                    titlebar: Some(TitlebarOptions {
                        title: Some("Aerie".into()),
                        ..Default::default()
                    }),
                    ..Default::default()
                },
                cx,
                |window, cx| cx.new(|cx| Aerie::new(window, cx)),
            )
            .detach_and_log_err(cx);
        });
}

fn load_preferences(root: &std::path::Path) -> Preferences {
    let mut preferences =
        aerie::library::read_json_with_quarantine::<Preferences>(&root.join("preferences.json"))
            .unwrap_or_default();
    preferences.normalize();
    preferences
}

fn unique_export_path(directory: &std::path::Path, name: &str) -> PathBuf {
    aerie::library::unique_export_path(directory, name)
}
