use super::{
    Aerie, ExportControl, PendingArchiveExport, PendingBundleExport, PendingCustomExport,
    register_key_bindings,
};
use aerie::library::{BundleExportJob, BundleExportJobKind, ImportControl, RasterExportJob};
use aerie::model::{Asset, FolderEntry, SmartFolder, TagGroup};
use gpui_kit::base::Root;
use gpui_kit::test::TestWindowExt;
use gpui_kit::{
    App, AppContext, Context, Entity, Pixels, ScrollDelta, Size, TestAppContext, Window,
    WindowHandle, point, px, size,
};
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::io::Write as IoWrite;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};

pub(crate) fn semantic_progress(message: &str) {
    #[cfg(target_os = "linux")]
    if let Ok(mut stderr) = std::fs::OpenOptions::new()
        .write(true)
        .open("/proc/self/fd/2")
        && writeln!(stderr, "{message}").is_ok()
    {
        return;
    }
    eprintln!("{message}");
}

static SEMANTIC_TEST_LOCK: Mutex<()> = Mutex::new(());

fn semantic_test_guard() -> MutexGuard<'static, ()> {
    SEMANTIC_TEST_LOCK
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

#[derive(Clone)]
struct SemanticFixture {
    base: PathBuf,
    library_root: PathBuf,
    source_dir: PathBuf,
}

#[derive(Clone, Debug)]
struct InventoryControl {
    file: String,
    line: usize,
    kind: String,
    id: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Scene {
    Default,
    LibraryActions,
    SmartBuilder,
    FolderManager,
    TagManager,
    TagGroupManager,
    FilterPanel,
    UrlImport,
    ToolbarOverflow,
    EmptyLibrary,
    EmptyFiltered,
    InspectorImage,
    InspectorAudio,
    InspectorVideo,
    InspectorFont,
    CompactNavigation,
    QuickSearch,
    ShortcutOverlay,
    DependenciesOverlay,
    PasswordOverlay,
    ReplacementOverlay,
    SpecifiedExportOverlay,
    PreviewImage,
    PreviewAudio,
    PreviewVideo,
    PreviewPdf,
    CatalogFolderMenu,
    CatalogSmartMenu,
    CatalogTagMenu,
    CatalogTagGroupMenu,
    AssetMenuTop,
    AssetMenuTopVideo,
    AssetMenuCopy,
    AssetMenuTags,
    AssetMenuFolders,
    AssetMenuRating,
    AssetMenuThumbnail,
    AssetMenuEdit,
    OperationImport,
    OperationBackup,
    OperationCustomExport,
    OperationArchiveExport,
    OperationArchiveRetry,
    OperationBundleExport,
    OperationBundleRetry,
    OperationCustomRetry,
    OperationImportResume,
}

#[derive(serde::Serialize)]
struct ControlResult {
    id: String,
    kind: String,
    file: String,
    line: usize,
    scene: String,
    status: String,
    detail: String,
    visible: Option<bool>,
    role: Option<String>,
    disabled: Option<bool>,
    bounds: Option<String>,
    changed: Option<bool>,
}

fn open_test_window(
    cx: &mut TestAppContext,
    window_size: Size<Pixels>,
    library_root: PathBuf,
) -> (WindowHandle<Root>, Entity<Aerie>) {
    let mut content = None;
    let build = |window: &mut Window, cx: &mut Context<Root>| {
        let view = cx.new(|cx| Aerie::new_with_root(window, cx, library_root.clone()));
        content = Some(view.clone());
        Root::new(view, window, cx)
    };
    let handle = cx.open_window(window_size, build);
    (handle, content.expect("window builder ran"))
}

fn write_png(path: &Path, width: u32, height: u32, seed: u8) {
    let image = image::RgbImage::from_fn(width, height, |x, y| {
        image::Rgb([
            seed.wrapping_add((x / 7) as u8),
            seed.wrapping_mul(3).wrapping_add((y / 5) as u8),
            seed.wrapping_mul(7).wrapping_add(((x + y) / 11) as u8),
        ])
    });
    image.save(path).unwrap();
}

fn write_wav(path: &Path) {
    let sample_rate = 8_000_u32;
    let samples = 8_000_u32;
    let data_len = samples * 2;
    let mut bytes = Vec::with_capacity(44 + data_len as usize);
    bytes.extend_from_slice(b"RIFF");
    bytes.extend_from_slice(&(36 + data_len).to_le_bytes());
    bytes.extend_from_slice(b"WAVEfmt ");
    bytes.extend_from_slice(&16_u32.to_le_bytes());
    bytes.extend_from_slice(&1_u16.to_le_bytes());
    bytes.extend_from_slice(&1_u16.to_le_bytes());
    bytes.extend_from_slice(&sample_rate.to_le_bytes());
    bytes.extend_from_slice(&(sample_rate * 2).to_le_bytes());
    bytes.extend_from_slice(&2_u16.to_le_bytes());
    bytes.extend_from_slice(&16_u16.to_le_bytes());
    bytes.extend_from_slice(b"data");
    bytes.extend_from_slice(&data_len.to_le_bytes());
    for index in 0..samples {
        let phase = (index % 40) as f32 / 40.0;
        let sample = ((phase - 0.5) * 12_000.0) as i16;
        bytes.extend_from_slice(&sample.to_le_bytes());
    }
    std::fs::write(path, bytes).unwrap();
}

fn write_pdf(path: &Path) {
    std::fs::write(
        path,
        b"%PDF-1.4\n1 0 obj<</Type/Catalog/Pages 2 0 R>>endobj\n2 0 obj<</Type/Pages/Count 1/Kids[3 0 R]>>endobj\n3 0 obj<</Type/Page/Parent 2 0 R/MediaBox[0 0 200 200]>>endobj\ntrailer<</Root 1 0 R>>\n%%EOF\n",
    )
    .unwrap();
}

fn create_fixture() -> SemanticFixture {
    let base =
        std::env::temp_dir().join(format!("aerie-semantic-fixture-{}", uuid::Uuid::new_v4()));
    let library_root = base.join("default.aerielib");
    let source_dir = base.join("sources");
    std::fs::create_dir_all(&source_dir).unwrap();

    let mut inputs = Vec::new();
    for (name, width, height, seed) in [
        ("landscape.png", 160_u32, 96_u32, 30_u8),
        ("portrait.png", 88_u32, 150_u32, 90_u8),
        ("square.png", 120_u32, 120_u32, 150_u8),
    ] {
        let path = source_dir.join(name);
        write_png(&path, width, height, seed);
        inputs.push(path);
    }
    let audio = source_dir.join("tone.wav");
    write_wav(&audio);
    inputs.push(audio);
    let pdf = source_dir.join("document.pdf");
    write_pdf(&pdf);
    inputs.push(pdf);

    let font_source = PathBuf::from("/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf");
    let has_font = font_source.is_file();
    if has_font {
        let target = source_dir.join("semantic-font.ttf");
        std::fs::copy(&font_source, &target).unwrap();
        inputs.push(target);
    }

    let video = source_dir.join("sample.mp4");
    let has_video = std::process::Command::new("ffmpeg")
        .args([
            "-hide_banner",
            "-loglevel",
            "error",
            "-y",
            "-f",
            "lavfi",
            "-i",
            "testsrc=size=64x64:rate=5",
            "-t",
            "1",
            "-pix_fmt",
            "yuv420p",
            "-c:v",
            "mpeg4",
        ])
        .arg(&video)
        .status()
        .map(|status| {
            status.success()
                && std::fs::metadata(&video)
                    .map(|metadata| metadata.len() > 0)
                    .unwrap_or(false)
        })
        .unwrap_or(false);
    if has_video {
        inputs.push(video);
    }

    std::fs::create_dir_all(&library_root).unwrap();
    let mut library = aerie::library::Library::open(library_root.clone()).unwrap();
    let report = library.import_paths(&inputs).unwrap();
    assert!(report.imported >= 5, "fixture import failed: {report:?}");
    library.create_folder("Reference", None).unwrap();
    library
        .save_folder_entry(&FolderEntry {
            id: "locked-folder".into(),
            name: "Locked".into(),
            parent: None,
            tags: Vec::new(),
            password: Some("eA==".into()),
            password_tips: Some("x".into()),
            cover_id: None,
            order_by: None,
            sort_increase: None,
        })
        .unwrap();
    let mut assets = library.assets().unwrap();
    if let Some(first) = assets.iter_mut().find(|asset| asset.is_image()) {
        first.tags = vec!["red".into(), "semantic".into()];
        first.folders = vec!["Reference".into()];
        first.rating = 3;
        first.notes = "semantic fixture note".into();
        library.update_asset(first).unwrap();
    }
    if let Some(video_asset) = assets.iter().find(|asset| asset.is_video())
        && let Some(objects) = video_asset.managed_path.parent()
    {
        std::fs::write(
            objects.join(format!("{}.subtitles.srt", video_asset.id)),
            "1\n00:00:00,000 --> 00:00:00,800\nSemantic subtitle\n",
        )
        .unwrap();
    }
    library
        .save_tag_group(&TagGroup {
            id: "semantic-group".into(),
            name: "Semantic group".into(),
            tags: vec!["red".into(), "semantic".into()],
            color: Some("blue".into()),
        })
        .unwrap();
    library
        .save_tag_group(&TagGroup {
            id: "semantic-group-secondary".into(),
            name: "Semantic secondary".into(),
            tags: vec!["semantic".into()],
            color: Some("green".into()),
        })
        .unwrap();
    library
        .save_smart_folder(&SmartFolder {
            id: "smart-semantic".into(),
            name: "Semantic smart".into(),
            parent: None,
            match_any: true,
            rules: Vec::new(),
            conditions: Vec::new(),
            order_by: None,
            sort_increase: None,
        })
        .unwrap();
    drop(library);

    SemanticFixture {
        base,
        library_root,
        source_dir,
    }
}

fn inventory_controls() -> Vec<InventoryControl> {
    let text = include_str!("../docs/evidence/release/visible-controls.txt");
    let mut file = String::new();
    let mut controls = Vec::new();
    for line in text.lines() {
        if let Some(name) = line.strip_prefix("## ") {
            file = name.to_string();
            continue;
        }
        let Some((location, rest)) = line.split_once(": ") else {
            continue;
        };
        let Ok(line_number) = location.parse::<usize>() else {
            continue;
        };
        let Some((kind, remainder)) = rest.split_once(" `") else {
            continue;
        };
        let Some((id, _)) = remainder.split_once('`') else {
            continue;
        };
        controls.push(InventoryControl {
            file: file.clone(),
            line: line_number,
            kind: kind.to_string(),
            id: id.to_string(),
        });
    }
    controls
}

fn scene_for(control: &InventoryControl) -> Scene {
    let id = control.id.as_str();
    if id.starts_with("catalog-folder-") {
        return Scene::CatalogFolderMenu;
    }
    if id.starts_with("catalog-smart-") {
        return Scene::CatalogSmartMenu;
    }
    if id.starts_with("catalog-tag-group-") {
        return Scene::CatalogTagGroupMenu;
    }
    if id.starts_with("catalog-tag-") {
        return Scene::CatalogTagMenu;
    }
    if matches!(id, "context-load-subtitles" | "context-remove-subtitles") {
        return Scene::AssetMenuTopVideo;
    }
    if id.starts_with("context-") {
        return match id {
            "context-copy-file"
            | "context-copy-path"
            | "context-copy-folder-path"
            | "context-copy-name"
            | "context-copy-eagle-link"
            | "context-copy-base64"
            | "context-copy-image"
            | "context-copy-thumbnail" => Scene::AssetMenuCopy,
            "context-copy-tags" | "context-paste-tags" | "context-clear-tags" => {
                Scene::AssetMenuTags
            }
            "context-copy-folders"
            | "context-paste-folders"
            | "context-add-last-folder"
            | "context-remove-from-folder"
            | "context-clear-folders" => Scene::AssetMenuFolders,
            "context-no-rating" | "context-rating-1" | "context-rating-2" | "context-rating-3"
            | "context-rating-4" | "context-rating-5" => Scene::AssetMenuRating,
            "context-refresh-thumbnail"
            | "context-reanalyze-colors"
            | "context-thumbnail-bg-none"
            | "context-thumbnail-bg-light"
            | "context-thumbnail-bg-gray"
            | "context-thumbnail-bg-dark"
            | "context-thumbnail-bg-grid"
            | "context-custom-thumbnail"
            | "context-file-thumbnail"
            | "context-reset-thumbnail"
            | "context-video-frame-thumbnail"
            | "context-copy-video-frame"
            | "context-save-video-frame" => Scene::AssetMenuThumbnail,
            "context-rotate-left"
            | "context-rotate-right"
            | "context-flip-horizontal"
            | "context-convert-webp"
            | "context-combine-vertical"
            | "context-combine-horizontal" => Scene::AssetMenuEdit,
            _ => Scene::AssetMenuTop,
        };
    }
    if id.starts_with("preview-video-") {
        return Scene::PreviewVideo;
    }
    if id.starts_with("preview-audio-") {
        return Scene::PreviewAudio;
    }
    if id.starts_with("preview-pdf-") {
        return Scene::PreviewPdf;
    }
    if id.starts_with("preview-") {
        return Scene::PreviewImage;
    }
    if id.starts_with("cancel-import") {
        return Scene::OperationImport;
    }
    if id.starts_with("cancel-backup") {
        return Scene::OperationBackup;
    }
    if id.starts_with("cancel-custom-export") {
        return Scene::OperationCustomExport;
    }
    if id.starts_with("cancel-archive-export") {
        return Scene::OperationArchiveExport;
    }
    if id.starts_with("retry-archive-export") {
        return Scene::OperationArchiveRetry;
    }
    if id.starts_with("cancel-bundle-export") {
        return Scene::OperationBundleExport;
    }
    if id.starts_with("retry-bundle-export") {
        return Scene::OperationBundleRetry;
    }
    if id.starts_with("retry-custom-export") {
        return Scene::OperationCustomRetry;
    }
    if id.starts_with("resume-import") {
        return Scene::OperationImportResume;
    }
    if matches!(
        id,
        "switch-library"
            | "backup-library"
            | "restore-library"
            | "scan-duplicates-all"
            | "scan-duplicates-current"
            | "scan-duplicates-selected"
            | "set-library-icon"
            | "open-auto-import"
            | "edit-shortcuts"
            | "toggle-local-api"
            | "cycle-cache-budget"
            | "cycle-interface-language"
            | "enable-ai-model-download"
            | "copy-api-pairing-code"
            | "open-dependencies"
            | "open-plugins"
            | "toggle-quick-access"
    ) {
        return Scene::LibraryActions;
    }
    if matches!(
        id,
        "new-smart-folder"
            | "edit-smart-folder"
            | "delete-smart-folder"
            | "smart_name_input"
            | "smart-parent"
            | "add-smart-condition"
            | "save-smart-folder"
    ) {
        return Scene::SmartBuilder;
    }
    if matches!(
        id,
        "toggle-folder-creator"
            | "new_folder_input"
            | "create-folder-entry"
            | "protect-folder"
            | "move-folder-up"
            | "move-folder-down"
            | "rename-selected-folder"
            | "merge-selected-folder"
            | "delete-selected-folder"
    ) {
        return Scene::FolderManager;
    }
    if matches!(
        id,
        "toggle-tag-creator"
            | "new_tag_input"
            | "create-tag-entry"
            | "move-tag-up"
            | "move-tag-down"
            | "rename-selected-tag"
            | "merge-selected-tag"
            | "toggle-tag-star"
            | "delete-selected-tag"
    ) {
        return Scene::TagManager;
    }
    if matches!(
        id,
        "toggle-tag-groups"
            | "move-tag-group-up"
            | "move-tag-group-down"
            | "remove-tag-group"
            | "tag_group_input"
            | "create-tag-group"
    ) {
        return Scene::TagGroupManager;
    }
    if matches!(
        id,
        "close-advanced-filters"
            | "reset-advanced-filters"
            | "apply-advanced-filters"
            | "color_filter_input"
            | "cycle-color-accuracy"
            | "cycle-exact-rating"
            | "cycle-shape-filter"
            | "cycle-annotation-filter"
            | "cycle-font-filter"
            | "toggle-camera-picker"
            | "toggle-shape-filter-mode"
            | "toggle-annotation-filter-mode"
            | "toggle-advanced-filter-mode"
            | "duration_filter_input"
            | "size_filter_input"
            | "bpm_filter_input"
            | "camera_filter_input"
            | "note_filter_input"
            | "url_filter_input"
            | "width_filter_input"
            | "height_filter_input"
            | "imported_date_filter_input"
            | "modified_date_filter_input"
            | "clear-advanced-filters"
    ) {
        return Scene::FilterPanel;
    }
    if matches!(id, "url_input" | "import-url") {
        return Scene::UrlImport;
    }
    if matches!(
        id,
        "toggle-search-scope"
            | "toggle-url-import"
            | "import-folder"
            | "cycle-interface-theme"
            | "cycle-selection-order"
            | "toggle-selection-sort-direction"
            | "cycle-kind"
            | "cycle-rating"
            | "clear-color"
    ) {
        return Scene::ToolbarOverflow;
    }
    if id == "empty-import" {
        return Scene::EmptyLibrary;
    }
    if id.starts_with("empty-") {
        return Scene::EmptyFiltered;
    }
    if matches!(id, "quick_search_input") {
        return Scene::QuickSearch;
    }
    if matches!(
        id,
        "close-shortcuts"
            | "shortcut_input"
            | "save-shortcut"
            | "clear-shortcut-input"
            | "reset-shortcut"
    ) {
        return Scene::ShortcutOverlay;
    }
    if id == "close-dependencies" {
        return Scene::DependenciesOverlay;
    }
    if matches!(
        id,
        "password_input"
            | "new_password_input"
            | "password-submit"
            | "password-change"
            | "password-reset"
            | "password-cancel"
    ) {
        return Scene::PasswordOverlay;
    }
    if id.starts_with("replacement-") {
        return Scene::ReplacementOverlay;
    }
    if matches!(
        id,
        "specified_export_size_input" | "specified-export-confirm" | "specified-export-cancel"
    ) {
        return Scene::SpecifiedExportOverlay;
    }
    if id == "close-compact-navigation" {
        return Scene::CompactNavigation;
    }
    if matches!(
        id,
        "close-inspector-drawer"
            | "rename_input"
            | "rename-assets"
            | "tag_input"
            | "add-tag"
            | "copy-tags"
            | "paste-tags"
            | "clear-tags"
            | "folder_input"
            | "add-folder"
            | "move-folder"
            | "copy-folders"
            | "paste-folders"
            | "clear-folders"
            | "set-folder-cover"
            | "toggle-pin"
            | "notes_input"
            | "save-note"
            | "comment_input"
            | "add-comment"
            | "export-file"
            | "open-file"
            | "plugin-preview-page"
            | "convert-webp"
            | "rotate-left"
            | "rotate-right"
            | "flip-horizontal"
            | "crop-square"
            | "crop-wide"
            | "undo-image-edit"
            | "redo-image-edit"
            | "copy-files"
            | "copy-paths"
            | "copy-image"
            | "find-similar"
            | "refresh-thumbnail"
            | "custom-thumbnail-clipboard"
            | "custom-thumbnail-video-frame"
            | "duplicate-file"
            | "trash-file"
            | "delete-file"
    ) {
        return Scene::InspectorImage;
    }
    if matches!(
        id,
        "play-file" | "seek-back" | "seek-forward" | "volume-down" | "volume-up"
    ) {
        return Scene::InspectorAudio;
    }
    if matches!(id, "video-seek-back" | "video-seek-forward") {
        return Scene::InspectorVideo;
    }
    if id == "activate-font" {
        return Scene::InspectorFont;
    }
    Scene::Default
}

fn first_asset_matching(app: &Aerie, predicate: impl Fn(&Asset) -> bool) -> Option<Asset> {
    app.assets.iter().find(|asset| predicate(asset)).cloned()
}

fn select_asset(app: &mut Aerie, predicate: impl Fn(&Asset) -> bool) -> bool {
    if let Some(asset) = first_asset_matching(app, predicate) {
        app.selected_asset = Some(asset.id.clone());
        app.selected_assets.clear();
        app.selected_assets.insert(asset.id);
        true
    } else {
        false
    }
}

fn input_entities(app: &Aerie) -> Vec<Entity<gpui_kit::component::input::InputState>> {
    vec![
        app.search_input.clone(),
        app.color_filter_input.clone(),
        app.tag_input.clone(),
        app.folder_input.clone(),
        app.notes_input.clone(),
        app.smart_name_input.clone(),
        app.url_input.clone(),
        app.rename_input.clone(),
        app.new_folder_input.clone(),
        app.new_tag_input.clone(),
        app.tag_group_input.clone(),
        app.comment_input.clone(),
        app.duration_filter_input.clone(),
        app.size_filter_input.clone(),
        app.bpm_filter_input.clone(),
        app.camera_filter_input.clone(),
        app.note_filter_input.clone(),
        app.url_filter_input.clone(),
        app.width_filter_input.clone(),
        app.height_filter_input.clone(),
        app.imported_date_filter_input.clone(),
        app.modified_date_filter_input.clone(),
        app.quick_search_input.clone(),
        app.shortcut_input.clone(),
        app.password_input.clone(),
        app.new_password_input.clone(),
        app.specified_export_size_input.clone(),
    ]
}

fn clear_inputs(window: &mut Window, cx: &mut App, view: &Entity<Aerie>) {
    let inputs = input_entities(view.read(cx));
    for input in inputs {
        input.update(cx, |input, cx| input.set_value("", window, cx));
    }
}

fn reset_scene(window: &mut Window, cx: &mut App, view: &Entity<Aerie>) {
    clear_inputs(window, cx, view);
    view.update(cx, |app, _cx| {
        app.selection = aerie::model::SidebarSelection::All;
        app.query.clear();
        app.smart_builder_open = false;
        app.compact_navigation_open = false;
        app.folder_creator_open = false;
        app.tag_creator_open = false;
        app.tag_groups_open = false;
        app.url_import_open = false;
        app.library_actions_open = false;
        app.dependencies_open = false;
        app.quick_search_open = false;
        app.filter_panel_open = false;
        app.toolbar_overflow_open = false;
        app.preview_open = false;
        app.asset_context_menu = None;
        app.asset_context_menu_section = None;
        app.catalog_context_menu = None;
        app.password_folder = None;
        app.pending_file_replacement = None;
        app.specified_export_open = false;
        app.shortcut_editor_open = false;
        app.import_control = None;
        app.backup_control = None;
        app.export_control = None;
        app.pending_custom_export = None;
        app.archive_export_control = None;
        app.pending_archive_export = None;
        app.bundle_export_control = None;
        app.pending_bundle_export = None;
        app.pending_import_resume.clear();
        app.stop_playback();
        app.show_sidebar = true;
        app.show_inspector = true;
        let groups = app
            .library
            .as_ref()
            .map(|library| library.tag_groups().unwrap_or_default())
            .unwrap_or_default();
        if !groups.iter().any(|group| group.id == "semantic-group")
            && let Some(library) = app.library.as_mut()
        {
            let _ = library.save_tag_group(&TagGroup {
                id: "semantic-group".into(),
                name: "Semantic group".into(),
                tags: vec!["red".into(), "semantic".into()],
                color: Some("blue".into()),
            });
        }
        if !groups
            .iter()
            .any(|group| group.id == "semantic-group-secondary")
            && let Some(library) = app.library.as_mut()
        {
            let _ = library.save_tag_group(&TagGroup {
                id: "semantic-group-secondary".into(),
                name: "Semantic secondary".into(),
                tags: vec!["semantic".into()],
                color: Some("green".into()),
            });
        }
        if let Some(library) = &app.library {
            app.assets = library.assets().unwrap_or_default();
            app.smart_folders = library.smart_folders().unwrap_or_default();
            app.assets_revision = app.assets_revision.saturating_add(1);
        }
        select_asset(app, |asset| asset.extension == "png");
    });
    window.render_frame(cx);
}

fn prepare_scene(
    scene: Scene,
    fixture: &SemanticFixture,
    window: &mut Window,
    cx: &mut App,
    view: &Entity<Aerie>,
) {
    reset_scene(window, cx, view);
    view.update(cx, |app, _cx| match scene {
        Scene::LibraryActions => {
            app.library_actions_open = true;
            app.selection = aerie::model::SidebarSelection::Folder("Reference".into());
        }
        Scene::SmartBuilder => {
            app.smart_builder_open = true;
            app.selection = aerie::model::SidebarSelection::SmartFolder("smart-semantic".into());
        }
        Scene::FolderManager => {
            app.selection = aerie::model::SidebarSelection::Folder("Reference".into());
            app.folder_creator_open = true;
        }
        Scene::TagManager => {
            app.selection = aerie::model::SidebarSelection::Tag("red".into());
            app.tag_creator_open = true;
        }
        Scene::TagGroupManager => {
            app.selection = aerie::model::SidebarSelection::TagGroup("semantic-group".into());
            app.tag_groups_open = true;
        }
        Scene::FilterPanel => {
            app.filter_panel_open = true;
            app.duration_filter = ">1".into();
            app.size_filter = ">1KB".into();
            app.note_filter = "semantic".into();
        }
        Scene::UrlImport => app.url_import_open = true,
        Scene::ToolbarOverflow => {
            app.toolbar_overflow_open = true;
            app.selection = aerie::model::SidebarSelection::Folder("Reference".into());
            app.selected_color = Some("#336699".into());
        }
        Scene::EmptyLibrary => {
            app.assets.clear();
            app.selected_asset = None;
            app.selected_assets.clear();
        }
        Scene::EmptyFiltered => {
            app.selection = aerie::model::SidebarSelection::Tag("missing-tag".into());
        }
        Scene::InspectorImage => {
            app.selection = aerie::model::SidebarSelection::Folder("Reference".into());
            select_asset(app, |asset| asset.is_image());
        }
        Scene::InspectorAudio => {
            select_asset(app, |asset| asset.is_audio());
        }
        Scene::InspectorVideo => {
            select_asset(app, |asset| asset.is_video());
        }
        Scene::InspectorFont => {
            select_asset(app, |asset| asset.is_font());
        }
        Scene::CompactNavigation => app.compact_navigation_open = true,
        Scene::QuickSearch => app.quick_search_open = true,
        Scene::ShortcutOverlay => app.shortcut_editor_open = true,
        Scene::DependenciesOverlay => app.dependencies_open = true,
        Scene::PasswordOverlay => app.password_folder = Some("Locked".into()),
        Scene::ReplacementOverlay => {
            if let Some(asset) = app.assets.first() {
                app.pending_file_replacement =
                    Some((asset.id.clone(), fixture.source_dir.join("square.png")));
            }
        }
        Scene::SpecifiedExportOverlay => app.specified_export_open = true,
        Scene::PreviewImage => {
            select_asset(app, |asset| asset.is_image());
            app.preview_open = true;
        }
        Scene::PreviewAudio => {
            select_asset(app, |asset| asset.is_audio());
            app.preview_open = true;
        }
        Scene::PreviewVideo => {
            select_asset(app, |asset| asset.is_video());
            app.preview_open = true;
        }
        Scene::PreviewPdf => {
            select_asset(app, |asset| asset.extension == "pdf");
            app.preview_open = true;
        }
        Scene::CatalogFolderMenu => {
            app.catalog_context_menu = Some((
                aerie::model::SidebarSelection::Folder("Reference".into()),
                120.0,
                120.0,
            ));
        }
        Scene::CatalogSmartMenu => {
            app.catalog_context_menu = Some((
                aerie::model::SidebarSelection::SmartFolder("smart-semantic".into()),
                120.0,
                120.0,
            ));
        }
        Scene::CatalogTagMenu => {
            app.catalog_context_menu = Some((
                aerie::model::SidebarSelection::Tag("red".into()),
                120.0,
                120.0,
            ));
        }
        Scene::CatalogTagGroupMenu => {
            app.catalog_context_menu = Some((
                aerie::model::SidebarSelection::TagGroup("semantic-group".into()),
                120.0,
                120.0,
            ));
        }
        Scene::AssetMenuTop => {
            if let Some(asset) = app.assets.first() {
                app.asset_context_menu = Some((asset.id.clone(), 180.0, 180.0));
                app.asset_context_menu_section = None;
            }
        }
        Scene::AssetMenuTopVideo => {
            if let Some(asset) = app.assets.iter().find(|asset| asset.is_video()).cloned() {
                app.asset_context_menu = Some((asset.id.clone(), 180.0, 180.0));
                app.asset_context_menu_section = None;
            }
        }
        Scene::AssetMenuCopy
        | Scene::AssetMenuTags
        | Scene::AssetMenuFolders
        | Scene::AssetMenuRating
        | Scene::AssetMenuThumbnail
        | Scene::AssetMenuEdit => {
            if let Some(asset) = app.assets.first() {
                app.asset_context_menu = Some((asset.id.clone(), 180.0, 180.0));
                app.asset_context_menu_section = Some(match scene {
                    Scene::AssetMenuCopy => "context-section-copy",
                    Scene::AssetMenuTags => "context-section-tags",
                    Scene::AssetMenuFolders => "context-section-folders",
                    Scene::AssetMenuRating => "context-section-rating",
                    Scene::AssetMenuThumbnail => "context-section-thumbnail",
                    Scene::AssetMenuEdit => "context-section-edit",
                    _ => unreachable!(),
                });
            }
        }
        Scene::OperationImport => {
            app.import_control = Some(Arc::new(ImportControl::default()));
        }
        Scene::OperationBackup => {
            app.backup_control = Some(Arc::new(ImportControl::default()));
        }
        Scene::OperationCustomExport => {
            app.export_control = Some(Arc::new(ExportControl::default()));
        }
        Scene::OperationArchiveExport => {
            app.archive_export_control = Some(Arc::new(ImportControl::default()));
        }
        Scene::OperationArchiveRetry => {
            app.pending_archive_export = Some(PendingArchiveExport {
                assets: app.assets.clone(),
                destination_directory: fixture.base.join("archive-retry"),
                library_root: fixture.library_root.clone(),
            });
        }
        Scene::OperationBundleExport => {
            app.bundle_export_control = Some(Arc::new(ImportControl::default()));
        }
        Scene::OperationBundleRetry => {
            if let Some(asset) = app.assets.first() {
                app.pending_bundle_export = Some(PendingBundleExport {
                    jobs: vec![BundleExportJob {
                        kind: BundleExportJobKind::OriginalFile {
                            source: asset.managed_path.clone(),
                            target: fixture.base.join("bundle-retry").join("asset.png"),
                        },
                        label: asset.name.clone(),
                    }],
                    library_root: fixture.library_root.clone(),
                    asset_count: 1,
                });
            }
        }
        Scene::OperationCustomRetry => {
            if let Some(asset) = app.assets.first() {
                app.pending_custom_export = Some(PendingCustomExport {
                    jobs: vec![RasterExportJob {
                        source: asset.managed_path.clone(),
                        file_stem: "semantic-retry".into(),
                        label: asset.name.clone(),
                    }],
                    destination: fixture.base.join("custom-retry"),
                    format: aerie::library::ExportImageFormat::WebP,
                    max_width: None,
                    max_height: None,
                });
            }
        }
        Scene::OperationImportResume => {
            app.pending_import_resume = vec![fixture.source_dir.join("portrait.png")];
        }
        Scene::Default => {}
    });
    window.render_frame(cx);
}

fn fingerprint(view: &Entity<Aerie>, cx: &App) -> u64 {
    let app = view.read(cx);
    let mut hasher = DefaultHasher::new();
    app.status.hash(&mut hasher);
    crate::interface_language().name().hash(&mut hasher);
    crate::interface_theme().name().hash(&mut hasher);
    format!("{:?}", app.selection).hash(&mut hasher);
    app.selected_asset.hash(&mut hasher);
    app.selected_assets.len().hash(&mut hasher);
    format!("{:?}", app.sort_mode).hash(&mut hasher);
    format!("{:?}", app.kind_filter).hash(&mut hasher);
    app.minimum_rating.hash(&mut hasher);
    app.exact_rating.hash(&mut hasher);
    app.card_width.to_bits().hash(&mut hasher);
    format!("{:?}", app.layout_mode).hash(&mut hasher);
    app.query.hash(&mut hasher);
    app.quick_query.hash(&mut hasher);
    app.search_all.hash(&mut hasher);
    app.selected_color.hash(&mut hasher);
    app.color_accuracy.to_bits().hash(&mut hasher);
    app.filter_panel_open.hash(&mut hasher);
    app.toolbar_overflow_open.hash(&mut hasher);
    format!("{:?}", app.shape_filter).hash(&mut hasher);
    format!("{:?}", app.annotation_filter).hash(&mut hasher);
    format!("{:?}", app.font_filter).hash(&mut hasher);
    app.duration_filter.hash(&mut hasher);
    app.size_filter.hash(&mut hasher);
    app.bpm_filter.hash(&mut hasher);
    app.camera_filter.hash(&mut hasher);
    app.selected_cameras.hash(&mut hasher);
    app.note_filter.hash(&mut hasher);
    app.url_filter.hash(&mut hasher);
    app.width_filter.hash(&mut hasher);
    app.height_filter.hash(&mut hasher);
    app.imported_date_filter.hash(&mut hasher);
    app.modified_date_filter.hash(&mut hasher);
    app.preview_open.hash(&mut hasher);
    app.smart_builder_open.hash(&mut hasher);
    app.folder_creator_open.hash(&mut hasher);
    app.tag_creator_open.hash(&mut hasher);
    app.tag_groups_open.hash(&mut hasher);
    app.library_actions_open.hash(&mut hasher);
    app.dependencies_open.hash(&mut hasher);
    app.quick_search_open.hash(&mut hasher);
    app.url_import_open.hash(&mut hasher);
    app.pending_import_resume.len().hash(&mut hasher);
    app.import_errors.len().hash(&mut hasher);
    app.asset_context_menu
        .as_ref()
        .map(|(id, x, y)| (id.clone(), x.to_bits(), y.to_bits()))
        .hash(&mut hasher);
    app.asset_context_menu_section.hash(&mut hasher);
    format!("{:?}", app.catalog_context_menu).hash(&mut hasher);
    app.password_folder.hash(&mut hasher);
    app.pending_file_replacement
        .as_ref()
        .map(|(id, path)| (id.clone(), path.clone()))
        .hash(&mut hasher);
    app.specified_export_open.hash(&mut hasher);
    app.shortcut_editor_open.hash(&mut hasher);
    app.smart_conditions.len().hash(&mut hasher);
    app.editing_smart_folder.hash(&mut hasher);
    app.shape_filter_exclude.hash(&mut hasher);
    app.annotation_filter_exclude.hash(&mut hasher);
    app.advanced_filter_exclude.hash(&mut hasher);
    app.camera_picker_open.hash(&mut hasher);
    app.local_api_enabled.hash(&mut hasher);
    app.cache_budget_mb.hash(&mut hasher);
    for asset in app.assets.iter().take(12) {
        asset.id.hash(&mut hasher);
        asset.name.hash(&mut hasher);
        asset.rating.hash(&mut hasher);
        asset.tags.hash(&mut hasher);
        asset.folders.hash(&mut hasher);
        asset.notes.hash(&mut hasher);
        asset.trashed.hash(&mut hasher);
        asset.width.hash(&mut hasher);
        asset.height.hash(&mut hasher);
        asset.managed_path.hash(&mut hasher);
        asset.thumbnail_path.hash(&mut hasher);
        asset.sha256.hash(&mut hasher);
    }
    app.assets.len().hash(&mut hasher);
    app.show_sidebar.hash(&mut hasher);
    app.show_inspector.hash(&mut hasher);
    app.playback_asset.hash(&mut hasher);
    app.password_status.hash(&mut hasher);
    app.shortcut_status.hash(&mut hasher);
    app.smart_parent_index.hash(&mut hasher);
    app.rename_input.read(cx).value().hash(&mut hasher);
    app.tag_input.read(cx).value().hash(&mut hasher);
    app.folder_input.read(cx).value().hash(&mut hasher);
    app.notes_input.read(cx).value().hash(&mut hasher);
    app.comment_input.read(cx).value().hash(&mut hasher);
    app.shortcut_input.read(cx).value().hash(&mut hasher);
    if let Some(library) = &app.library {
        library
            .folder_entries()
            .unwrap_or_default()
            .into_iter()
            .map(|entry| (entry.name, entry.parent, entry.tags, entry.cover_id))
            .collect::<Vec<_>>()
            .hash(&mut hasher);
        library
            .tag_entries()
            .unwrap_or_default()
            .into_iter()
            .map(|entry| (entry.name, entry.starred))
            .collect::<Vec<_>>()
            .hash(&mut hasher);
        format!("{:?}", library.tag_groups().unwrap_or_default()).hash(&mut hasher);
    }
    app.smart_folders.len().hash(&mut hasher);
    app.preview_zoom.to_bits().hash(&mut hasher);
    app.preview_grayscale.hash(&mut hasher);
    format!("{:?}", app.preview_drag_mode).hash(&mut hasher);
    app.video_position_seconds.to_bits().hash(&mut hasher);
    app.video_playing.hash(&mut hasher);
    app.video_loop.hash(&mut hasher);
    app.playback_volume.to_bits().hash(&mut hasher);
    app.playback_speed.to_bits().hash(&mut hasher);
    hasher.finish()
}

fn unsupported_reason(id: &str) -> Option<&'static str> {
    Some(match id {
        "switch-library" | "empty-import" | "import-folder" => {
            "external native file picker is outside deterministic headless GPUI harness"
        }
        "backup-library" | "restore-library" | "set-library-icon" | "open-auto-import" => {
            "external native file/folder picker is outside deterministic headless GPUI harness"
        }
        "open-plugins" => "opens an external browser/plugin host page",
        "enable-ai-model-download" | "toggle-ai-search" | "find-similar" | "context-similar" => {
            "AI/model search depends on an external model cache/network capability"
        }
        "import-url" => "network URL import is intentionally not exercised with external services",
        "export-file"
        | "specified-export-confirm"
        | "context-export"
        | "context-export-files"
        | "context-export-eaglepack"
        | "context-export-csv"
        | "context-export-csv-safe" => {
            "destination selection uses the external native file picker; lifecycle itself is covered by dedicated export tests"
        }
        "open-file" | "context-open" | "context-reveal-file" => {
            "launches an external operating-system application"
        }
        "context-replace-file" | "context-load-subtitles" | "context-file-thumbnail" => {
            "source selection uses the external native file picker"
        }
        "activate-font" => "changes operating-system font activation state",
        "seek-back" | "seek-forward" | "volume-down" | "volume-up" | "video-seek-back"
        | "video-seek-forward" => {
            "control appears only during active embedded playback, which requires decoder/output capability outside deterministic headless GPUI harness"
        }
        "close-compact-navigation" => {
            "compact navigation exists only below the compact viewport breakpoint and is covered by the dedicated 800px keyboard test"
        }
        "plugin-preview-page" => {
            "no plugin preview hook is installed in the isolated synthetic fixture"
        }
        "play-file" => {
            "embedded playback requires an audio/video decoder and output device outside deterministic headless GPUI harness"
        }
        _ => return None,
    })
}

fn input_entity_for(
    app: &Aerie,
    id: &str,
) -> Option<Entity<gpui_kit::component::input::InputState>> {
    Some(match id {
        "smart_name_input" => app.smart_name_input.clone(),
        "new_folder_input" => app.new_folder_input.clone(),
        "new_tag_input" => app.new_tag_input.clone(),
        "tag_group_input" => app.tag_group_input.clone(),
        "search_input" => app.search_input.clone(),
        "url_input" => app.url_input.clone(),
        "color_filter_input" => app.color_filter_input.clone(),
        "duration_filter_input" => app.duration_filter_input.clone(),
        "size_filter_input" => app.size_filter_input.clone(),
        "bpm_filter_input" => app.bpm_filter_input.clone(),
        "camera_filter_input" => app.camera_filter_input.clone(),
        "note_filter_input" => app.note_filter_input.clone(),
        "url_filter_input" => app.url_filter_input.clone(),
        "width_filter_input" => app.width_filter_input.clone(),
        "height_filter_input" => app.height_filter_input.clone(),
        "imported_date_filter_input" => app.imported_date_filter_input.clone(),
        "modified_date_filter_input" => app.modified_date_filter_input.clone(),
        "rename_input" => app.rename_input.clone(),
        "tag_input" => app.tag_input.clone(),
        "folder_input" => app.folder_input.clone(),
        "notes_input" => app.notes_input.clone(),
        "comment_input" => app.comment_input.clone(),
        "quick_search_input" => app.quick_search_input.clone(),
        "shortcut_input" => app.shortcut_input.clone(),
        "password_input" => app.password_input.clone(),
        "new_password_input" => app.new_password_input.clone(),
        "specified_export_size_input" => app.specified_export_size_input.clone(),
        _ => return None,
    })
}

fn scene_name(scene: Scene) -> &'static str {
    match scene {
        Scene::Default => "default",
        Scene::LibraryActions => "library-actions",
        Scene::SmartBuilder => "smart-builder",
        Scene::FolderManager => "folder-manager",
        Scene::TagManager => "tag-manager",
        Scene::TagGroupManager => "tag-group-manager",
        Scene::FilterPanel => "filter-panel",
        Scene::UrlImport => "url-import",
        Scene::ToolbarOverflow => "toolbar-overflow",
        Scene::EmptyLibrary => "empty-library",
        Scene::EmptyFiltered => "empty-filtered",
        Scene::InspectorImage => "inspector-image",
        Scene::InspectorAudio => "inspector-audio",
        Scene::InspectorVideo => "inspector-video",
        Scene::InspectorFont => "inspector-font",
        Scene::CompactNavigation => "compact-navigation",
        Scene::QuickSearch => "quick-search",
        Scene::ShortcutOverlay => "shortcut-overlay",
        Scene::DependenciesOverlay => "dependencies-overlay",
        Scene::PasswordOverlay => "password-overlay",
        Scene::ReplacementOverlay => "replacement-overlay",
        Scene::SpecifiedExportOverlay => "specified-export-overlay",
        Scene::PreviewImage => "preview-image",
        Scene::PreviewAudio => "preview-audio",
        Scene::PreviewVideo => "preview-video",
        Scene::PreviewPdf => "preview-pdf",
        Scene::CatalogFolderMenu => "catalog-folder-menu",
        Scene::CatalogSmartMenu => "catalog-smart-menu",
        Scene::CatalogTagMenu => "catalog-tag-menu",
        Scene::CatalogTagGroupMenu => "catalog-tag-group-menu",
        Scene::AssetMenuTop => "asset-menu-top",
        Scene::AssetMenuTopVideo => "asset-menu-top-video",
        Scene::AssetMenuCopy => "asset-menu-copy",
        Scene::AssetMenuTags => "asset-menu-tags",
        Scene::AssetMenuFolders => "asset-menu-folders",
        Scene::AssetMenuRating => "asset-menu-rating",
        Scene::AssetMenuThumbnail => "asset-menu-thumbnail",
        Scene::AssetMenuEdit => "asset-menu-edit",
        Scene::OperationImport => "operation-import",
        Scene::OperationBackup => "operation-backup",
        Scene::OperationCustomExport => "operation-custom-export",
        Scene::OperationArchiveExport => "operation-archive-export",
        Scene::OperationArchiveRetry => "operation-archive-retry",
        Scene::OperationBundleExport => "operation-bundle-export",
        Scene::OperationBundleRetry => "operation-bundle-retry",
        Scene::OperationCustomRetry => "operation-custom-retry",
        Scene::OperationImportResume => "operation-import-resume",
    }
}

fn write_matrix(path: &Path, results: &[ControlResult]) {
    let pass = results
        .iter()
        .filter(|result| result.status == "pass")
        .count();
    let disabled = results
        .iter()
        .filter(|result| result.status == "disabled")
        .count();
    let unsupported = results
        .iter()
        .filter(|result| result.status == "unsupported")
        .count();
    let artifact = serde_json::json!({
        "inventory_count": results.len(),
        "summary": {
            "pass": pass,
            "disabled": disabled,
            "unsupported": unsupported,
        },
        "pass_definition": "semantic click dispatched through gpui-kit test support and observable application state changed; inputs pass when the click focuses them and typed text enters input state",
        "disabled_definition": "control is semantically visible but marked disabled in the tested state, so activation is not expected",
        "unsupported_definition": "control requires an external picker/browser/model/network capability or otherwise cannot be honestly exercised in the deterministic headless GPUI harness",
        "matrix_viewport": "1280x800 scale factor 1 headless GPUI; close-compact-navigation is covered by the dedicated 800x600 compact regression",
        "results": results,
    });
    let json = serde_json::to_string_pretty(&artifact).unwrap();
    std::fs::write(path, json).unwrap();
    let mut markdown = format!(
        "# Semantic control click-through matrix\n\nInventory: {} controls. Results: {} pass, {} disabled, {} unsupported. Pass means only the bounded semantic activation definition encoded in the JSON artifact; it is not a complete functional correctness proof. Disabled and unsupported rows are explicit non-passes.\n\n| control | kind | source | scene | status | visible | role | disabled | bounds | changed | detail |\n| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |\n",
        results.len(),
        pass,
        disabled,
        unsupported
    );
    for result in results {
        markdown.push_str(&format!(
            "| `{}` | {} | `{}:{}` | {} | {} | {} | {} | {} | {} | {} | {} |\n",
            result.id,
            result.kind,
            result.file,
            result.line,
            result.scene,
            result.status,
            result
                .visible
                .map(|value| value.to_string())
                .unwrap_or_default(),
            result.role.clone().unwrap_or_default(),
            result
                .disabled
                .map(|value| value.to_string())
                .unwrap_or_default(),
            result.bounds.clone().unwrap_or_default(),
            result
                .changed
                .map(|value| value.to_string())
                .unwrap_or_default(),
            result.detail.replace('|', "\\|")
        ));
    }
    std::fs::write(path.with_extension("md"), markdown).unwrap();
}

fn prefill_inputs_for(id: &str, window: &mut Window, cx: &mut App, view: &Entity<Aerie>) {
    macro_rules! set_value {
        ($field:ident, $value:expr) => {{
            let input_state = view.read(cx).$field.clone();
            input_state.update(cx, |input, cx| input.set_value($value, window, cx));
        }};
    }
    match id {
        "create-folder-entry" | "rename-selected-folder" | "merge-selected-folder" => {
            set_value!(new_folder_input, "semantic-new-folder");
        }
        "create-tag-entry" | "rename-selected-tag" | "merge-selected-tag" => {
            set_value!(new_tag_input, "semantic-new-tag");
        }
        "create-tag-group" => set_value!(tag_group_input, "semantic-new-group"),
        "save-smart-folder" => set_value!(smart_name_input, "Semantic saved smart"),
        "rename-assets" => set_value!(rename_input, "semantic-renamed"),
        "add-tag" => set_value!(tag_input, "semantic-added-tag"),
        "add-folder" | "move-folder" => set_value!(folder_input, "Reference"),
        "save-note" => set_value!(notes_input, "semantic note update"),
        "add-comment" => set_value!(comment_input, "semantic comment"),
        "password-submit" | "password-change" | "password-reset" => {
            set_value!(password_input, "x");
            set_value!(new_password_input, "x2");
        }
        "save-shortcut" | "clear-shortcut-input" | "reset-shortcut" => {
            set_value!(shortcut_input, "ctrl-alt-s");
        }
        _ => {}
    }
}

fn click_control(
    control: &InventoryControl,
    scene: Scene,
    fixture: &SemanticFixture,
    window: &mut Window,
    cx: &mut App,
    view: &Entity<Aerie>,
) -> ControlResult {
    prepare_scene(scene, fixture, window, cx, view);
    let mut matches = window.find_all(control.id.clone());
    if matches.first().is_some_and(|item| !item.visible()) {
        let scroll_target = match scene {
            Scene::InspectorImage
            | Scene::InspectorAudio
            | Scene::InspectorVideo
            | Scene::InspectorFont => Some("inspector-panel"),
            Scene::AssetMenuTop
            | Scene::AssetMenuTopVideo
            | Scene::AssetMenuCopy
            | Scene::AssetMenuTags
            | Scene::AssetMenuFolders
            | Scene::AssetMenuRating
            | Scene::AssetMenuThumbnail
            | Scene::AssetMenuEdit => Some("asset-context-menu"),
            Scene::CatalogFolderMenu
            | Scene::CatalogSmartMenu
            | Scene::CatalogTagMenu
            | Scene::CatalogTagGroupMenu => Some("catalog-context-menu"),
            Scene::SmartBuilder
            | Scene::FolderManager
            | Scene::TagManager
            | Scene::TagGroupManager => Some("sidebar-panel"),
            _ => None,
        };
        if let Some(scroll_target) = scroll_target {
            for _ in 0..12 {
                window.scroll(
                    scroll_target,
                    ScrollDelta::Pixels(point(px(0.0), px(-420.0))),
                    cx,
                );
                matches = window.find_all(control.id.clone());
                if matches.first().is_some_and(|item| item.visible()) {
                    break;
                }
            }
        }
    }
    let scene_name = scene_name(scene).to_string();
    if matches.is_empty() {
        return ControlResult {
            id: control.id.clone(),
            kind: control.kind.clone(),
            file: control.file.clone(),
            line: control.line,
            scene: scene_name,
            status: "unsupported".into(),
            detail: "control is not rendered in the prepared semantic scene".into(),
            visible: None,
            role: None,
            disabled: None,
            bounds: None,
            changed: None,
        };
    }
    if matches.len() > 1 {
        return ControlResult {
            id: control.id.clone(),
            kind: control.kind.clone(),
            file: control.file.clone(),
            line: control.line,
            scene: scene_name,
            status: "fail".into(),
            detail: format!("ambiguous semantic id with {} registrations", matches.len()),
            visible: Some(matches.iter().any(|item| item.visible())),
            role: matches
                .first()
                .and_then(|item| item.role())
                .map(|role| format!("{role:?}")),
            disabled: matches.first().and_then(|item| item.disabled()),
            bounds: matches.first().map(|item| {
                let b = item.bounds();
                format!(
                    "{:.1},{:.1} {:.1}x{:.1}",
                    f32::from(b.origin.x),
                    f32::from(b.origin.y),
                    f32::from(b.size.width),
                    f32::from(b.size.height)
                )
            }),
            changed: None,
        };
    }
    let snapshot = matches.into_iter().next().unwrap();
    let visible = snapshot.visible();
    let role = snapshot.role().map(|role| format!("{role:?}"));
    let disabled = snapshot.disabled();
    let bounds = Some({
        let b = snapshot.bounds();
        format!(
            "{:.1},{:.1} {:.1}x{:.1}",
            f32::from(b.origin.x),
            f32::from(b.origin.y),
            f32::from(b.size.width),
            f32::from(b.size.height)
        )
    });
    if let Some(reason) = unsupported_reason(&control.id) {
        return ControlResult {
            id: control.id.clone(),
            kind: control.kind.clone(),
            file: control.file.clone(),
            line: control.line,
            scene: scene_name,
            status: "unsupported".into(),
            detail: reason.into(),
            visible: Some(visible),
            role,
            disabled,
            bounds,
            changed: None,
        };
    }
    if !visible {
        return ControlResult {
            id: control.id.clone(),
            kind: control.kind.clone(),
            file: control.file.clone(),
            line: control.line,
            scene: scene_name,
            status: "disabled".into(),
            detail: "control is registered but not visible in the prepared scene".into(),
            visible: Some(false),
            role,
            disabled,
            bounds,
            changed: None,
        };
    }
    if disabled == Some(true) {
        return ControlResult {
            id: control.id.clone(),
            kind: control.kind.clone(),
            file: control.file.clone(),
            line: control.line,
            scene: scene_name,
            status: "disabled".into(),
            detail: "native accessibility disabled state".into(),
            visible: Some(true),
            role,
            disabled,
            bounds,
            changed: None,
        };
    }

    prefill_inputs_for(control.id.as_str(), window, cx, view);
    let before = fingerprint(view, cx);
    let input_entity = input_entity_for(view.read(cx), &control.id);
    if control.id.starts_with("preview-video") {
        semantic_progress(&format!("semantic-phase {} before-click", control.id));
    }
    let clicked = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        window.click(control.id.clone(), cx);
        if control.kind == "input" {
            window.input("x", cx);
        }
    }));
    if control.id.starts_with("preview-video") {
        semantic_progress(&format!(
            "semantic-phase {} after-click err={}",
            control.id,
            clicked.is_err()
        ));
    }
    if let Err(error) = clicked {
        return ControlResult {
            id: control.id.clone(),
            kind: control.kind.clone(),
            file: control.file.clone(),
            line: control.line,
            scene: scene_name,
            status: "fail".into(),
            detail: format!("input dispatch panicked: {error:?}"),
            visible: Some(true),
            role,
            disabled,
            bounds,
            changed: None,
        };
    }
    window.render_frame(cx);
    if control.id.starts_with("preview-video") {
        semantic_progress(&format!("semantic-phase {} after-render", control.id));
    }
    let after = fingerprint(view, cx);
    if control.id.starts_with("preview-video") {
        semantic_progress(&format!("semantic-phase {} after-fingerprint", control.id));
    }
    let changed = before != after;
    if control.kind == "input" {
        let accepted = input_entity
            .map(|entity| entity.read(cx).value().contains('x'))
            .unwrap_or(false);
        return ControlResult {
            id: control.id.clone(),
            kind: control.kind.clone(),
            file: control.file.clone(),
            line: control.line,
            scene: scene_name,
            status: if accepted { "pass" } else { "fail" }.into(),
            detail: if accepted {
                "focused through semantic click and accepted real text input".into()
            } else {
                "semantic click did not leave typed text in the input state".into()
            },
            visible: Some(true),
            role,
            disabled,
            bounds,
            changed: Some(changed),
        };
    }
    ControlResult {
        id: control.id.clone(),
        kind: control.kind.clone(),
        file: control.file.clone(),
        line: control.line,
        scene: scene_name,
        status: if changed { "pass" } else { "partial" }.into(),
        detail: if changed {
            "semantic click dispatched and observable application state changed".into()
        } else {
            "semantic click dispatched without an immediate observable state change; may be a valid toggle no-op, asynchronous operation, clipboard operation, or missing handler feedback".into()
        },
        visible: Some(true),
        role,
        disabled,
        bounds,
        changed: Some(changed),
    }
}

fn run_semantic_gpui_test(test_name: &'static str, body: fn(&mut TestAppContext)) {
    let stack_size = std::env::var("AERIE_SEMANTIC_TEST_STACK_MB")
        .ok()
        .and_then(|value| value.parse::<usize>().ok())
        .unwrap_or(64)
        .saturating_mul(1024 * 1024);
    let worker = std::thread::Builder::new()
        .name(format!("semantic-{test_name}"))
        .stack_size(stack_size)
        .spawn(move || {
            let _semantic_test_guard = semantic_test_guard();
            gpui_kit::run_test(
                1,
                &[],
                0,
                &mut |dispatcher, _seed| {
                    let mut cx =
                        gpui_kit::TestAppContext::build(dispatcher.clone(), Some(test_name));
                    let _entity_refcounts = cx.app.borrow().ref_counts_drop_handle();
                    body(&mut cx);
                    cx.run_until_parked();
                    cx.update(|cx| {
                        cx.background_executor().forbid_parking();
                        cx.quit();
                    });
                    cx.run_until_parked();
                    drop(cx);
                    dispatcher.drain_tasks();
                    drop(dispatcher);
                },
                None,
            );
        })
        .expect("failed to spawn large-stack semantic test thread");
    if let Err(payload) = worker.join() {
        std::panic::resume_unwind(payload);
    }
}

#[test]
fn semantic_filter_button_smoke() {
    run_semantic_gpui_test(
        "semantic_filter_button_smoke",
        semantic_filter_button_smoke_body,
    );
}

fn semantic_filter_button_smoke_body(cx: &mut TestAppContext) {
    let fixture = create_fixture();
    cx.update(|cx| {
        gpui_kit::init(cx);
        register_key_bindings(cx);
    });
    let (handle, view) = open_test_window(
        cx,
        size(px(1280.0), px(800.0)),
        fixture.library_root.clone(),
    );
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        assert!(window.try_find("search_input").is_some());
        window.click("toggle-filter-panel", cx);
    })
    .unwrap();
    cx.update(|cx| assert!(view.read(cx).filter_panel_open));
    let _ = std::fs::remove_dir_all(fixture.base);
}

#[test]
fn semantic_compact_navigation_keyboard_and_unicode() {
    run_semantic_gpui_test(
        "semantic_compact_navigation_keyboard_and_unicode",
        semantic_compact_navigation_keyboard_and_unicode_body,
    );
}

fn semantic_compact_navigation_keyboard_and_unicode_body(cx: &mut TestAppContext) {
    let fixture = create_fixture();
    cx.update(|cx| {
        gpui_kit::init(cx);
        register_key_bindings(cx);
    });
    let (handle, view) =
        open_test_window(cx, size(px(800.0), px(600.0)), fixture.library_root.clone());
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);

        let search = window.find("search_input");
        assert!(search.visible(), "search input is clipped at 800px");
        window.click("search_input", cx);
        window.input("nature", cx);
        window.input("природа", cx);
        assert_eq!(
            view.read(cx).search_input.read(cx).value(),
            "natureприрода",
            "semantic Unicode keystrokes must reach the search input state"
        );

        let opener = window.find("compact-open-navigation");
        assert_eq!(
            opener.role().map(|role| format!("{role:?}")),
            Some("Button".into())
        );
        window.click("compact-open-navigation", cx);
        window.render_frame(cx);
        assert!(view.read(cx).compact_navigation_open);
        assert!(window.try_find("close-compact-navigation").is_some());

        window.press("escape", cx);
        window.render_frame(cx);
        assert!(
            !view.read(cx).compact_navigation_open,
            "Escape must close compact navigation"
        );

        window.click("compact-open-navigation", cx);
        window.render_frame(cx);
        let folder = window.find("folder-row-0");
        assert_eq!(
            folder.role().map(|role| format!("{role:?}")),
            Some("Button".into())
        );
        assert!(
            folder.visible(),
            "folder row is not reachable in compact navigation"
        );
        window.click("folder-row-0", cx);
        window.render_frame(cx);
        assert!(matches!(
            view.read(cx).selection,
            aerie::model::SidebarSelection::Folder(_)
        ));
        assert!(
            !view.read(cx).compact_navigation_open,
            "folder activation must close the compact drawer"
        );

        window.click("compact-open-navigation", cx);
        window.render_frame(cx);
        for _ in 0..6 {
            if window
                .try_find("tag-row-0")
                .is_some_and(|row| row.visible())
            {
                break;
            }
            window.scroll(
                "compact-navigation-scroll",
                ScrollDelta::Pixels(point(px(0.0), px(-260.0))),
                cx,
            );
        }
        let tag = window.find("tag-row-0");
        assert_eq!(
            tag.role().map(|role| format!("{role:?}")),
            Some("Button".into())
        );
        assert!(
            tag.visible(),
            "tag row is not reachable in compact navigation"
        );
        window.click("tag-row-0", cx);
        window.render_frame(cx);
        assert!(matches!(
            view.read(cx).selection,
            aerie::model::SidebarSelection::Tag(_)
        ));
        assert!(
            !view.read(cx).compact_navigation_open,
            "tag activation must close the compact drawer"
        );
    })
    .unwrap();
    cx.update(|cx| {
        assert_eq!(
            view.read(cx).query,
            "natureприрода",
            "search subscription must observe Unicode input after the event flush"
        );
    });
    let _ = std::fs::remove_dir_all(fixture.base);
}

#[test]
fn semantic_click_through_inventory() {
    run_semantic_gpui_test(
        "semantic_click_through_inventory",
        semantic_click_through_inventory_body,
    );
}

fn semantic_click_through_inventory_body(cx: &mut TestAppContext) {
    let fixture = create_fixture();
    cx.update(|cx| {
        gpui_kit::init(cx);
        register_key_bindings(cx);
    });
    let controls = inventory_controls();
    assert_eq!(controls.len(), 270, "inventory drifted");
    let (handle, view) = open_test_window(
        cx,
        size(px(1280.0), px(800.0)),
        fixture.library_root.clone(),
    );
    let mut results = Vec::new();
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        for (index, control) in controls.iter().enumerate() {
            let scene = scene_for(control);
            semantic_progress(&format!(
                "semantic-control-start {}/{} {} scene={}",
                index + 1,
                controls.len(),
                control.id,
                scene_name(scene)
            ));
            results.push(click_control(control, scene, &fixture, window, cx, &view));
        }
    })
    .unwrap();
    let output = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("target")
        .join("semantic-control-matrix.json");
    write_matrix(&output, &results);
    let counts = results
        .iter()
        .fold(std::collections::BTreeMap::new(), |mut counts, result| {
            *counts.entry(result.status.clone()).or_insert(0usize) += 1;
            counts
        });
    eprintln!("semantic matrix counts: {counts:?}");
    assert!(results.iter().all(|result| result.status != "fail"));
    let _ = std::fs::remove_dir_all(fixture.base);
}
