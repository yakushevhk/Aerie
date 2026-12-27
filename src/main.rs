use aerie::model::{
    Asset, KindFilter, QuickAccessItem, SidebarSelection, SmartCondition, SmartFolder, SmartRule,
    SortMode, TagGroup, date_query_match, palette_color_similarity_match_with_accuracy,
    sort_assets_by_order_direction, sort_assets_manual_order_direction, sort_assets_pinned,
};
use aerie::{api, library::Library};
use chrono::{Duration, Utc};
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
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::{Arc, RwLock};

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
enum LayoutMode {
    Grid,
    Waterfall,
    Justified,
    List,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PreviewDragMode {
    Annotation,
    Crop,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum PreviewDragAction {
    Create,
    Move(String),
    Resize(String),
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

#[derive(Clone, Debug)]
struct PreviewDrag {
    mode: PreviewDragMode,
    action: PreviewDragAction,
    start_x: f32,
    start_y: f32,
    current_x: f32,
    current_y: f32,
    initial_x: f32,
    initial_y: f32,
    initial_width: f32,
    initial_height: f32,
}

actions!(
    aerie,
    [
        NextAsset,
        PreviousAsset,
        TogglePreview,
        ToggleSlideshow,
        ClosePreview,
        TrashSelection,
        DuplicateAsset,
        SelectAllAssets,
        FocusSearch,
        FocusSearchAll,
        RenameSelection,
        SwitchLibraryShortcut,
        FocusColorFilter,
        FocusDateFilter,
        FocusDurationFilter,
        FocusSizeFilter,
        FocusBpmFilter,
        FocusCameraFilter,
        FocusNoteFilter,
        FocusUrlFilter,
        FocusWidthFilter,
        FocusHeightFilter,
        PasteImport,
        QuickSearchOpen,
        ToggleFilterPanel,
        ResetFilterPanel,
        CopyTagsShortcut,
        PasteTagsShortcut,
        LayoutGridMode,
        LayoutJustifiedMode,
        LayoutWaterfallMode,
        LayoutListMode,
        ViewAllMode,
        ViewUnfiledMode,
        ViewUntaggedMode,
        ViewRecentMode,
        ViewRandomMode,
        ViewTrashMode,
        ZoomInShortcut,
        ZoomOutShortcut,
        ZoomActualSize,
        ZoomFitShortcut,
        ToggleGrayscalePreview,
        PlaybackStepForward,
        PlaybackStepBackward,
        PlaybackVolumeUp,
        PlaybackVolumeDown,
        PlaybackSpeedUp,
        PlaybackSpeedDown,
        PreviousVideoFrame,
        NextVideoFrame,
        PreviousTenVideoFrames,
        NextTenVideoFrames,
        CopyCurrentVideoFrame,
        SaveCurrentVideoFrame,
        CopyPathShortcut,
        CopyFolderPathShortcut,
        CopyNameShortcut,
        CopyEagleLinkShortcut,
        CopyBase64Shortcut,
        CopyThumbnailShortcut,
        RefreshThumbnailShortcut,
        ClipboardThumbnailShortcut,
        FileThumbnailShortcut,
        ResetThumbnailShortcut,
        RotateImageShortcut,
        FlipImageShortcut,
        ExportSelectionShortcut,
        OpenSelectedAsset,
        OpenAssetLink,
        RevealSelectedFile,
        ToggleFolderLock,
        ToggleSidebarPanel,
        ToggleInspectorPanel,
        ToggleAllPanels,
        ToggleCardNames,
        ToggleCardMetadata,
        OpenPreferences,
        ToggleSubfolderItems,
        ToggleCardAnnotations,
        TogglePreviewNavigator,
        AddToLastFolder,
        UndoImageEdit,
        RedoImageEdit
    ]
);

struct ShortcutSpec {
    action: &'static str,
    label: &'static str,
    default: &'static str,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum InterfaceTheme {
    Light = 0,
    LightGray = 1,
    Gray = 2,
    Dark = 3,
    Blue = 4,
    Purple = 5,
    Auto = 6,
}

impl InterfaceTheme {
    fn from_name(name: &str) -> Option<Self> {
        match name.to_ascii_uppercase().as_str() {
            "LIGHT" => Some(Self::Light),
            "LIGHTGRAY" => Some(Self::LightGray),
            "GRAY" => Some(Self::Gray),
            "DARK" => Some(Self::Dark),
            "BLUE" => Some(Self::Blue),
            "PURPLE" => Some(Self::Purple),
            "AUTO" => Some(Self::Auto),
            _ => None,
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::Light => "Light",
            Self::LightGray => "LightGray",
            Self::Gray => "Gray",
            Self::Dark => "Dark",
            Self::Blue => "Blue",
            Self::Purple => "Purple",
            Self::Auto => "Auto",
        }
    }

    fn next(self) -> Self {
        match self {
            Self::Light => Self::LightGray,
            Self::LightGray => Self::Gray,
            Self::Gray => Self::Dark,
            Self::Dark => Self::Blue,
            Self::Blue => Self::Purple,
            Self::Purple => Self::Auto,
            Self::Auto => Self::Light,
        }
    }

    fn is_dark(self) -> bool {
        match self {
            Self::Light | Self::LightGray => false,
            Self::Gray | Self::Dark | Self::Blue | Self::Purple => true,
            Self::Auto => UI_SYSTEM_DARK.load(Ordering::Relaxed),
        }
    }
}

fn window_dark(appearance: gpui::WindowAppearance) -> bool {
    matches!(
        appearance,
        gpui::WindowAppearance::Dark | gpui::WindowAppearance::VibrantDark
    )
}

static UI_THEME: AtomicU8 = AtomicU8::new(InterfaceTheme::Light as u8);
static UI_SYSTEM_DARK: AtomicBool = AtomicBool::new(false);

fn interface_theme() -> InterfaceTheme {
    match UI_THEME.load(Ordering::Relaxed) {
        1 => InterfaceTheme::LightGray,
        2 => InterfaceTheme::Gray,
        3 => InterfaceTheme::Dark,
        4 => InterfaceTheme::Blue,
        5 => InterfaceTheme::Purple,
        6 => InterfaceTheme::Auto,
        _ => InterfaceTheme::Light,
    }
}

fn effective_interface_theme() -> InterfaceTheme {
    if interface_theme() == InterfaceTheme::Auto {
        if UI_SYSTEM_DARK.load(Ordering::Relaxed) {
            InterfaceTheme::Gray
        } else {
            InterfaceTheme::Light
        }
    } else {
        interface_theme()
    }
}

fn set_interface_theme(theme: InterfaceTheme) {
    UI_THEME.store(theme as u8, Ordering::Relaxed);
}

fn preferences_interface_theme(preferences: &Preferences) -> InterfaceTheme {
    preferences
        .interface_theme
        .as_deref()
        .and_then(InterfaceTheme::from_name)
        .unwrap_or(if preferences.dark_mode.unwrap_or(false) {
            InterfaceTheme::Dark
        } else {
            InterfaceTheme::Light
        })
}

fn apply_component_theme(dark: bool, cx: &mut gpui::App) {
    gpui_component::Theme::change(
        if dark {
            gpui_component::ThemeMode::Dark
        } else {
            gpui_component::ThemeMode::Light
        },
        None,
        cx,
    );
}

fn color_luminance(color: u32) -> f32 {
    let red = ((color >> 16) & 0xff) as f32 / 255.0;
    let green = ((color >> 8) & 0xff) as f32 / 255.0;
    let blue = (color & 0xff) as f32 / 255.0;
    red * 0.2126 + green * 0.7152 + blue * 0.0722
}

fn mix_color(color: u32, target: u32, amount: f32) -> u32 {
    let mix = |shift: u32| {
        let component = ((color >> shift) & 0xff) as f32;
        let target_component = ((target >> shift) & 0xff) as f32;
        (component + (target_component - component) * amount).round() as u32
    };
    (mix(16) << 16) | (mix(8) << 8) | mix(0)
}

fn th(light: u32, dark: u32) -> u32 {
    match effective_interface_theme() {
        InterfaceTheme::Light => light,
        InterfaceTheme::LightGray if color_luminance(light) > 0.55 => {
            mix_color(light, 0xe5e5e5, 0.32)
        }
        InterfaceTheme::LightGray => light,
        InterfaceTheme::Gray if color_luminance(dark) < 0.45 => mix_color(dark, 0x303134, 0.48),
        InterfaceTheme::Gray => dark,
        InterfaceTheme::Dark => dark,
        InterfaceTheme::Blue if color_luminance(dark) < 0.45 => mix_color(dark, 0x303342, 0.58),
        InterfaceTheme::Blue => dark,
        InterfaceTheme::Purple if color_luminance(dark) < 0.45 => mix_color(dark, 0x343141, 0.58),
        InterfaceTheme::Purple => dark,
        InterfaceTheme::Auto if UI_SYSTEM_DARK.load(Ordering::Relaxed) => dark,
        InterfaceTheme::Auto => light,
    }
}

const SHORTCUT_SPECS: &[ShortcutSpec] = &[
    ShortcutSpec {
        action: "NextAsset",
        label: "Next asset",
        default: "right",
    },
    ShortcutSpec {
        action: "PreviousAsset",
        label: "Previous asset",
        default: "left",
    },
    ShortcutSpec {
        action: "TogglePreview",
        label: "Quick preview",
        default: "space",
    },
    ShortcutSpec {
        action: "ToggleSlideshow",
        label: "Slideshow",
        default: "f5",
    },
    ShortcutSpec {
        action: "ClosePreview",
        label: "Close preview",
        default: "escape",
    },
    ShortcutSpec {
        action: "TrashSelection",
        label: "Trash selection",
        default: "delete",
    },
    ShortcutSpec {
        action: "DuplicateAsset",
        label: "Duplicate asset",
        default: "ctrl-d",
    },
    ShortcutSpec {
        action: "SelectAllAssets",
        label: "Select all",
        default: "ctrl-a",
    },
    ShortcutSpec {
        action: "FocusSearch",
        label: "Focus search",
        default: "ctrl-f",
    },
    ShortcutSpec {
        action: "FocusSearchAll",
        label: "Search whole library",
        default: "ctrl-alt-f",
    },
    ShortcutSpec {
        action: "RenameSelection",
        label: "Rename selection",
        default: "f2",
    },
    ShortcutSpec {
        action: "SwitchLibraryShortcut",
        label: "Switch library",
        default: "ctrl-l",
    },
    ShortcutSpec {
        action: "FocusColorFilter",
        label: "Color filter",
        default: "alt-c",
    },
    ShortcutSpec {
        action: "FocusDateFilter",
        label: "Date filter",
        default: "alt-d",
    },
    ShortcutSpec {
        action: "FocusDurationFilter",
        label: "Duration filter",
        default: "",
    },
    ShortcutSpec {
        action: "FocusSizeFilter",
        label: "Size filter",
        default: "",
    },
    ShortcutSpec {
        action: "FocusBpmFilter",
        label: "BPM filter",
        default: "",
    },
    ShortcutSpec {
        action: "FocusCameraFilter",
        label: "Camera filter",
        default: "",
    },
    ShortcutSpec {
        action: "FocusNoteFilter",
        label: "Note filter",
        default: "",
    },
    ShortcutSpec {
        action: "FocusUrlFilter",
        label: "URL filter",
        default: "",
    },
    ShortcutSpec {
        action: "FocusWidthFilter",
        label: "Width filter",
        default: "",
    },
    ShortcutSpec {
        action: "FocusHeightFilter",
        label: "Height filter",
        default: "",
    },
    ShortcutSpec {
        action: "QuickSearchOpen",
        label: "Quick search",
        default: "ctrl-j",
    },
    ShortcutSpec {
        action: "PasteImport",
        label: "Paste/import",
        default: "ctrl-v",
    },
    ShortcutSpec {
        action: "ToggleFilterPanel",
        label: "Filter panel",
        default: "ctrl-shift-f",
    },
    ShortcutSpec {
        action: "ResetFilterPanel",
        label: "Reset filters",
        default: "ctrl-shift-alt-f",
    },
    ShortcutSpec {
        action: "CopyTagsShortcut",
        label: "Copy tags",
        default: "ctrl-shift-c",
    },
    ShortcutSpec {
        action: "PasteTagsShortcut",
        label: "Paste tags",
        default: "ctrl-shift-v",
    },
    ShortcutSpec {
        action: "LayoutGridMode",
        label: "Grid layout",
        default: "alt-1",
    },
    ShortcutSpec {
        action: "LayoutJustifiedMode",
        label: "Justified layout",
        default: "alt-2",
    },
    ShortcutSpec {
        action: "LayoutWaterfallMode",
        label: "Waterfall layout",
        default: "alt-3",
    },
    ShortcutSpec {
        action: "LayoutListMode",
        label: "List layout",
        default: "alt-4",
    },
    ShortcutSpec {
        action: "ViewAllMode",
        label: "All assets",
        default: "ctrl-1",
    },
    ShortcutSpec {
        action: "ViewUnfiledMode",
        label: "Unfiled assets",
        default: "ctrl-2",
    },
    ShortcutSpec {
        action: "ViewUntaggedMode",
        label: "Untagged assets",
        default: "ctrl-3",
    },
    ShortcutSpec {
        action: "ViewRecentMode",
        label: "Recent assets",
        default: "ctrl-4",
    },
    ShortcutSpec {
        action: "ViewRandomMode",
        label: "Random assets",
        default: "ctrl-5",
    },
    ShortcutSpec {
        action: "ViewTrashMode",
        label: "Trash",
        default: "ctrl-7",
    },
    ShortcutSpec {
        action: "ZoomInShortcut",
        label: "Zoom in",
        default: "ctrl-=",
    },
    ShortcutSpec {
        action: "ZoomOutShortcut",
        label: "Zoom out",
        default: "ctrl--",
    },
    ShortcutSpec {
        action: "ZoomActualSize",
        label: "Actual size",
        default: "ctrl-0",
    },
    ShortcutSpec {
        action: "ZoomFitShortcut",
        label: "Zoom to fit",
        default: "ctrl-9",
    },
    ShortcutSpec {
        action: "ToggleGrayscalePreview",
        label: "Grayscale preview",
        default: "ctrl-alt-g",
    },
    ShortcutSpec {
        action: "PlaybackStepForward",
        label: "Playback forward 5s",
        default: "ctrl-right",
    },
    ShortcutSpec {
        action: "PlaybackStepBackward",
        label: "Playback backward 5s",
        default: "ctrl-left",
    },
    ShortcutSpec {
        action: "PlaybackVolumeUp",
        label: "Playback volume up",
        default: "ctrl-up",
    },
    ShortcutSpec {
        action: "PlaybackVolumeDown",
        label: "Playback volume down",
        default: "ctrl-down",
    },
    ShortcutSpec {
        action: "PlaybackSpeedUp",
        label: "Playback speed up",
        default: "shift-.",
    },
    ShortcutSpec {
        action: "PlaybackSpeedDown",
        label: "Playback speed down",
        default: "shift-,",
    },
    ShortcutSpec {
        action: "PreviousVideoFrame",
        label: "Previous video frame",
        default: "[",
    },
    ShortcutSpec {
        action: "NextVideoFrame",
        label: "Next video frame",
        default: "]",
    },
    ShortcutSpec {
        action: "PreviousTenVideoFrames",
        label: "Previous ten video frames",
        default: "shift-[",
    },
    ShortcutSpec {
        action: "NextTenVideoFrames",
        label: "Next ten video frames",
        default: "shift-]",
    },
    ShortcutSpec {
        action: "CopyCurrentVideoFrame",
        label: "Copy frame / crop image",
        default: "shift-c",
    },
    ShortcutSpec {
        action: "SaveCurrentVideoFrame",
        label: "Save current video frame",
        default: "shift-s",
    },
    ShortcutSpec {
        action: "CopyPathShortcut",
        label: "Copy file path",
        default: "ctrl-alt-c",
    },
    ShortcutSpec {
        action: "CopyFolderPathShortcut",
        label: "Copy folder path",
        default: "ctrl-alt-shift-c",
    },
    ShortcutSpec {
        action: "CopyNameShortcut",
        label: "Copy asset name",
        default: "",
    },
    ShortcutSpec {
        action: "CopyEagleLinkShortcut",
        label: "Copy Eagle link",
        default: "",
    },
    ShortcutSpec {
        action: "CopyBase64Shortcut",
        label: "Copy base64 data",
        default: "",
    },
    ShortcutSpec {
        action: "CopyThumbnailShortcut",
        label: "Copy thumbnail",
        default: "",
    },
    ShortcutSpec {
        action: "RefreshThumbnailShortcut",
        label: "Refresh thumbnail",
        default: "ctrl-alt-r",
    },
    ShortcutSpec {
        action: "ClipboardThumbnailShortcut",
        label: "Use clipboard thumbnail",
        default: "ctrl-shift-alt-t",
    },
    ShortcutSpec {
        action: "FileThumbnailShortcut",
        label: "Use image file thumbnail",
        default: "ctrl-alt-t",
    },
    ShortcutSpec {
        action: "ResetThumbnailShortcut",
        label: "Reset thumbnail",
        default: "",
    },
    ShortcutSpec {
        action: "RotateImageShortcut",
        label: "Rotate image",
        default: "shift-r",
    },
    ShortcutSpec {
        action: "FlipImageShortcut",
        label: "Flip image",
        default: "shift-f",
    },
    ShortcutSpec {
        action: "ExportSelectionShortcut",
        label: "Export selection",
        default: "ctrl-e",
    },
    ShortcutSpec {
        action: "OpenSelectedAsset",
        label: "Open externally",
        default: "shift-enter",
    },
    ShortcutSpec {
        action: "OpenAssetLink",
        label: "Open source link",
        default: "ctrl-shift-o",
    },
    ShortcutSpec {
        action: "RevealSelectedFile",
        label: "Open containing folder",
        default: "ctrl-enter",
    },
    ShortcutSpec {
        action: "ToggleFolderLock",
        label: "Lock/unlock folder",
        default: "ctrl-shift-l",
    },
    ShortcutSpec {
        action: "ToggleSidebarPanel",
        label: "Toggle sidebar",
        default: "ctrl-alt-1",
    },
    ShortcutSpec {
        action: "ToggleInspectorPanel",
        label: "Toggle inspector",
        default: "ctrl-alt-2",
    },
    ShortcutSpec {
        action: "ToggleAllPanels",
        label: "Toggle both panels",
        default: "ctrl-alt-3",
    },
    ShortcutSpec {
        action: "ToggleCardNames",
        label: "Toggle asset names",
        default: "ctrl-alt-4",
    },
    ShortcutSpec {
        action: "ToggleCardMetadata",
        label: "Toggle asset metadata",
        default: "ctrl-alt-5",
    },
    ShortcutSpec {
        action: "OpenPreferences",
        label: "Open preferences",
        default: "ctrl-,",
    },
    ShortcutSpec {
        action: "ToggleSubfolderItems",
        label: "Toggle subfolder items",
        default: "ctrl-alt-7",
    },
    ShortcutSpec {
        action: "ToggleCardAnnotations",
        label: "Toggle asset annotations",
        default: "ctrl-alt-6",
    },
    ShortcutSpec {
        action: "TogglePreviewNavigator",
        label: "Toggle preview navigator",
        default: "ctrl-alt-8",
    },
    ShortcutSpec {
        action: "AddToLastFolder",
        label: "Add to last folder",
        default: "shift-d",
    },
    ShortcutSpec {
        action: "UndoImageEdit",
        label: "Undo operation",
        default: "ctrl-z",
    },
    ShortcutSpec {
        action: "RedoImageEdit",
        label: "Redo operation",
        default: "ctrl-shift-z",
    },
];

#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
struct Preferences {
    sort_mode: Option<SortMode>,
    kind_filter: Option<KindFilter>,
    minimum_rating: Option<u8>,
    exact_rating: Option<u8>,
    card_width: Option<f32>,
    layout_mode: Option<LayoutMode>,
    show_sidebar: Option<bool>,
    show_inspector: Option<bool>,
    show_card_names: Option<bool>,
    show_card_metadata: Option<bool>,
    include_subfolders: Option<bool>,
    show_card_annotations: Option<bool>,
    show_preview_navigator: Option<bool>,
    last_folder: Option<String>,
    selection: Option<SidebarSelection>,
    filter_panel_open: Option<bool>,
    shape_filter: Option<ShapeFilter>,
    shape_filter_exclude: Option<bool>,
    annotation_filter: Option<AnnotationFilter>,
    font_filter: Option<FontFilter>,
    annotation_filter_exclude: Option<bool>,
    advanced_filter_exclude: Option<bool>,
    duration_filter: Option<String>,
    size_filter: Option<String>,
    bpm_filter: Option<String>,
    camera_filter: Option<String>,
    selected_cameras: Option<Vec<String>>,
    note_filter: Option<String>,
    url_filter: Option<String>,
    width_filter: Option<String>,
    height_filter: Option<String>,
    imported_date_filter: Option<String>,
    modified_date_filter: Option<String>,
    search_all: Option<bool>,
    playback_volume: Option<f32>,
    playback_speed: Option<f32>,
    video_loop: Option<bool>,
    selected_color: Option<String>,
    color_accuracy: Option<f32>,
    dark_mode: Option<bool>,
    interface_theme: Option<String>,
    preview_grayscale: Option<bool>,
    local_api_enabled: Option<bool>,
    cache_budget_mb: Option<u64>,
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

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
struct CatalogAssetSnapshot {
    id: String,
    tags: Vec<String>,
    folders: Vec<String>,
    order: BTreeMap<String, f64>,
    pinned: BTreeMap<String, i64>,
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
struct CatalogOperationSnapshot {
    assets: Vec<CatalogAssetSnapshot>,
    tables: BTreeMap<String, aerie::library::CatalogTableSnapshot>,
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
enum OperationHistoryEntry {
    Metadata(Vec<Asset>),
    ImageEdit(Vec<String>),
    SmartFolders(Vec<SmartFolder>),
    Catalog(CatalogOperationSnapshot),
}

#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
struct StoredOperationHistory {
    undo: Vec<OperationHistoryEntry>,
    redo: Vec<OperationHistoryEntry>,
}

struct SmartRuleBuilderRow {
    value_input: Entity<InputState>,
    field_index: usize,
    op_index: usize,
}

struct SmartConditionBuilder {
    rows: Vec<SmartRuleBuilderRow>,
    match_any: bool,
    boolean_true: bool,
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

#[derive(Clone, Copy)]
struct SmartRuleFieldSpec {
    field: &'static str,
    label: &'static str,
    operators: &'static [&'static str],
    placeholder: &'static str,
}

fn smart_rule_fields() -> &'static [SmartRuleFieldSpec] {
    const TEXT_OPS: &[&str] = &[
        "contain",
        "equal",
        "unequal",
        "startWith",
        "endWith",
        "regex",
        "empty",
        "not-empty",
    ];
    const SET_OPS: &[&str] = &[
        "intersection",
        "union",
        "identity",
        "equal",
        "empty",
        "not-empty",
    ];
    const NUMERIC_OPS: &[&str] = &["=", "unequal", ">", ">=", "<", "<=", "between"];
    const DATE_OPS: &[&str] = &["on", "before", "after", "between", "within"];
    &[
        SmartRuleFieldSpec {
            field: "name",
            label: "Name",
            operators: TEXT_OPS,
            placeholder: "text or regular expression",
        },
        SmartRuleFieldSpec {
            field: "url",
            label: "URL",
            operators: TEXT_OPS,
            placeholder: "URL text",
        },
        SmartRuleFieldSpec {
            field: "annotation",
            label: "Annotation",
            operators: TEXT_OPS,
            placeholder: "annotation text",
        },
        SmartRuleFieldSpec {
            field: "tags",
            label: "Tags",
            operators: SET_OPS,
            placeholder: "tag, other tag",
        },
        SmartRuleFieldSpec {
            field: "folders",
            label: "Folders",
            operators: SET_OPS,
            placeholder: "folder, other folder",
        },
        SmartRuleFieldSpec {
            field: "type",
            label: "Type",
            operators: &["equal", "unequal"],
            placeholder: "png, video, audio, font…",
        },
        SmartRuleFieldSpec {
            field: "rating",
            label: "Rating",
            operators: NUMERIC_OPS,
            placeholder: "0–5 or min, max",
        },
        SmartRuleFieldSpec {
            field: "width",
            label: "Width",
            operators: NUMERIC_OPS,
            placeholder: "pixels or min, max",
        },
        SmartRuleFieldSpec {
            field: "height",
            label: "Height",
            operators: NUMERIC_OPS,
            placeholder: "pixels or min, max",
        },
        SmartRuleFieldSpec {
            field: "fileSize",
            label: "File size",
            operators: NUMERIC_OPS,
            placeholder: "bytes or min, max",
        },
        SmartRuleFieldSpec {
            field: "duration",
            label: "Duration",
            operators: NUMERIC_OPS,
            placeholder: "seconds or min, max",
        },
        SmartRuleFieldSpec {
            field: "shape",
            label: "Shape",
            operators: &["equal", "unequal"],
            placeholder: "landscape, portrait, square…",
        },
        SmartRuleFieldSpec {
            field: "color",
            label: "Color",
            operators: &["similar", "accuracy", "grayscale"],
            placeholder: "#0087ef",
        },
        SmartRuleFieldSpec {
            field: "createTime",
            label: "Import date",
            operators: DATE_OPS,
            placeholder: "YYYY-MM-DD or days",
        },
        SmartRuleFieldSpec {
            field: "mtime",
            label: "Modified date",
            operators: DATE_OPS,
            placeholder: "YYYY-MM-DD or days",
        },
        SmartRuleFieldSpec {
            field: "timestamp",
            label: "Captured date",
            operators: DATE_OPS,
            placeholder: "YYYY-MM-DD or days",
        },
        SmartRuleFieldSpec {
            field: "camera",
            label: "Camera",
            operators: TEXT_OPS,
            placeholder: "camera model",
        },
        SmartRuleFieldSpec {
            field: "iso",
            label: "ISO",
            operators: NUMERIC_OPS,
            placeholder: "ISO or min, max",
        },
        SmartRuleFieldSpec {
            field: "aperture",
            label: "Aperture",
            operators: NUMERIC_OPS,
            placeholder: "f-number or min, max",
        },
        SmartRuleFieldSpec {
            field: "focalLength",
            label: "Focal length",
            operators: NUMERIC_OPS,
            placeholder: "mm or min, max",
        },
        SmartRuleFieldSpec {
            field: "shutter",
            label: "Shutter",
            operators: NUMERIC_OPS,
            placeholder: "denominator or min, max",
        },
        SmartRuleFieldSpec {
            field: "bpm",
            label: "BPM",
            operators: NUMERIC_OPS,
            placeholder: "BPM or min, max",
        },
        SmartRuleFieldSpec {
            field: "fontActivated",
            label: "Font activation",
            operators: &["activate", "deactivate"],
            placeholder: "no value needed",
        },
    ]
}

struct Aerie {
    library: Option<Library>,
    focus_handle: FocusHandle,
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
    ai_search_results: BTreeMap<String, BTreeMap<String, f32>>,
    ai_search_pending: HashSet<String>,
    ai_search_generation: u64,
    quick_search_open: bool,
    quick_query: String,
    quick_history: Vec<String>,
    search_all: bool,
    quick_search_input: Entity<InputState>,
    selected_color: Option<String>,
    color_accuracy: f32,
    filter_panel_open: bool,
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
    audio_progress_bounds: Rc<RefCell<Option<gpui::Bounds<gpui::Pixels>>>>,
    video_progress_bounds: Rc<RefCell<Option<gpui::Bounds<gpui::Pixels>>>>,
    preview_video_progress_bounds: Rc<RefCell<Option<gpui::Bounds<gpui::Pixels>>>>,
    preview_audio_progress_bounds: Rc<RefCell<Option<gpui::Bounds<gpui::Pixels>>>>,
    pdf_preview_state: RefCell<(Option<String>, usize, Option<usize>)>,
    operation_undo: Vec<OperationHistoryEntry>,
    operation_redo: Vec<OperationHistoryEntry>,
    smart_builder_open: bool,
    smart_parent_index: usize,
    editing_smart_folder: Option<String>,
    url_import_open: bool,
    library_actions_open: bool,
    pending_restore: Option<PathBuf>,
    status: String,
    search_input: Entity<InputState>,
    color_filter_input: Entity<InputState>,
    tag_input: Entity<InputState>,
    folder_input: Entity<InputState>,
    notes_input: Entity<InputState>,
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
    similar_duplicate_cache: RefCell<Option<(u64, Vec<Vec<String>>)>>,
    card_annotation_counts: RefCell<HashMap<String, (usize, usize)>>,
    auto_import_seen: HashMap<PathBuf, (u64, u64)>,
    unlocked_folders: HashSet<String>,
    password_folder: Option<String>,
    password_input: Entity<InputState>,
    new_password_input: Entity<InputState>,
    password_status: String,
    shortcut_editor_open: bool,
    shortcut_action_index: usize,
    shortcut_input: Entity<InputState>,
    shortcut_status: String,
    _subscriptions: Vec<Subscription>,
}

fn load_operation_history(root: &std::path::Path) -> StoredOperationHistory {
    std::fs::read(root.join("operation-history.json"))
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

fn load_quick_history(root: &std::path::Path) -> Vec<String> {
    std::fs::read(root.join("quick-search-history.json"))
        .ok()
        .and_then(|bytes| serde_json::from_slice::<Vec<String>>(&bytes).ok())
        .unwrap_or_default()
        .into_iter()
        .filter(|query| !query.trim().is_empty())
        .take(12)
        .collect()
}

fn save_quick_history(root: &std::path::Path, history: &[String]) {
    if let Ok(json) = serde_json::to_vec_pretty(history) {
        let _ = std::fs::write(root.join("quick-search-history.json"), json);
    }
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
            if line.len() > 4 && line[..4].eq_ignore_ascii_case("url=") {
                let url = line[4..].trim();
                if url.starts_with("http://") || url.starts_with("https://") {
                    return Some(url.to_string());
                }
            }
        }
    }
    None
}

fn url_encode_component(text: &str) -> String {
    text.bytes()
        .map(|byte| match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                (byte as char).to_string()
            }
            _ => format!("%{byte:02X}"),
        })
        .collect()
}

fn url_encode_path(path: &str) -> String {
    path.split('/')
        .map(url_encode_component)
        .collect::<Vec<_>>()
        .join("/")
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
        UI_SYSTEM_DARK.store(window_dark(window.appearance()), Ordering::Relaxed);
        let focus_handle = cx.focus_handle();
        window.focus(&focus_handle, cx);
        let search_input = cx.new(|cx| {
            InputState::new(window, cx).placeholder("Search references, tags, formats, ai:query…")
        });
        let quick_search_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("Quick search all assets…"));
        let color_filter_input = cx.new(|cx| InputState::new(window, cx).placeholder("#RRGGBB"));
        let tag_input = cx.new(|cx| InputState::new(window, cx).placeholder("Add tag"));
        let folder_input = cx.new(|cx| InputState::new(window, cx).placeholder("Add folder"));
        let notes_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("Annotation or note"));
        let smart_name_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("Smart folder name"));
        let smart_conditions = vec![SmartConditionBuilder {
            rows: [0_usize, 3, 6]
                .into_iter()
                .map(|index| smart_rule_builder_row(window, cx, index))
                .collect(),
            match_any: false,
            boolean_true: true,
        }];
        let url_input = cx
            .new(|cx| InputState::new(window, cx).placeholder("https://example.com/reference.jpg"));
        let rename_input = cx
            .new(|cx| InputState::new(window, cx).placeholder("New name · use {n} for numbering"));
        let new_folder_input = cx.new(|cx| {
            InputState::new(window, cx).placeholder("Folder, old -> new, or folder :: auto-tags")
        });
        let new_tag_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("Tag or old -> new"));
        let tag_group_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("Group :: tag1, tag2 :: purple"));
        let comment_input = cx.new(|cx| InputState::new(window, cx).placeholder("Add a comment"));
        let password_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("Current folder password"));
        let new_password_input = cx.new(|cx| {
            InputState::new(window, cx).placeholder("New password (for protecting/changing)")
        });
        let shortcut_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("ctrl-shift-c, alt-1, space…"));
        let duration_filter_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("Duration sec · >10 or 10-120"));
        let size_filter_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("File size · >10MB or 1-50MB"));
        let bpm_filter_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("BPM · exact, >120 or 90-140"));
        let camera_filter_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("Camera make or model"));
        let note_filter_input = cx.new(|cx| {
            InputState::new(window, cx).placeholder("Notes/comments contain · ! excludes")
        });
        let url_filter_input = cx
            .new(|cx| InputState::new(window, cx).placeholder("Source URL contains · ! excludes"));
        let width_filter_input = cx.new(|cx| {
            InputState::new(window, cx).placeholder("Width px · >=1920, 800-2000 or !>=1920")
        });
        let height_filter_input = cx.new(|cx| {
            InputState::new(window, cx).placeholder("Height px · >=1080, 600-2000 or !>=1080")
        });
        let imported_date_filter_input = cx
            .new(|cx| InputState::new(window, cx).placeholder("Imported · 7d or after:2024-01-01"));
        let modified_date_filter_input = cx.new(|cx| {
            InputState::new(window, cx).placeholder("Modified · 7d or 2024-01-01..2024-12-31")
        });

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
                    cx.notify();
                }
                InputEvent::PressEnter { .. } => {
                    if let Some(asset) = this.quick_search_results().first().cloned() {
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
            UI_SYSTEM_DARK.store(window_dark(window.appearance()), Ordering::Relaxed);
            if interface_theme() == InterfaceTheme::Auto {
                apply_component_theme(interface_theme().is_dark(), cx);
                appearance_entity.update(cx, |_, cx| cx.notify());
            }
        });

        let initial_root = Library::default_root();
        let library_root = Arc::new(RwLock::new(initial_root.clone()));
        let (library, assets, status, api_port) = match Library::open(initial_root) {
            Ok(library) => {
                let assets = library.assets().unwrap_or_default();
                let api_port = api::start(library_root.clone());
                let api_status = api_port
                    .map(|port| format!(" · API :{port}"))
                    .unwrap_or_else(|| " · API unavailable".to_string());
                let root = library.root.display().to_string();
                (
                    Some(library),
                    assets,
                    format!("Library ready · {root}{api_status}"),
                    api_port,
                )
            }
            Err(error) => (None, Vec::new(), format!("Library error: {error:#}"), None),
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
                            app.reload_assets(cx);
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

        Self {
            library,
            library_root,
            api_port,
            local_api_enabled,
            cache_budget_mb,
            focus_handle,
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
            layout_mode: preferences.layout_mode.unwrap_or(LayoutMode::Grid),
            query: String::new(),
            ai_search_results: BTreeMap::new(),
            ai_search_pending: HashSet::new(),
            ai_search_generation: 0,
            quick_search_open: false,
            quick_query: String::new(),
            quick_history,
            search_all: preferences.search_all.unwrap_or(false),
            quick_search_input,
            selected_color: preferences.selected_color.clone(),
            color_accuracy: preferences.color_accuracy.unwrap_or(20.0).clamp(5.0, 40.0),
            filter_panel_open: preferences.filter_panel_open.unwrap_or(false),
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
            audio_progress_bounds: Rc::new(RefCell::new(None)),
            video_progress_bounds: Rc::new(RefCell::new(None)),
            preview_video_progress_bounds: Rc::new(RefCell::new(None)),
            preview_audio_progress_bounds: Rc::new(RefCell::new(None)),
            pdf_preview_state: RefCell::new((None, 1, None)),
            operation_undo: operation_history.undo,
            operation_redo: operation_history.redo,
            smart_builder_open: false,
            smart_parent_index: 0,
            editing_smart_folder: None,
            url_import_open: false,
            library_actions_open: false,
            pending_restore: None,
            status,
            search_input,
            color_filter_input,
            tag_input,
            folder_input,
            notes_input,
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
            editing_comment: None,
            duplicate_scan_similar: false,
            similar_duplicate_cache: RefCell::new(None),
            card_annotation_counts: RefCell::new(HashMap::new()),
            auto_import_seen: HashMap::new(),
            unlocked_folders: HashSet::new(),
            password_folder: None,
            password_input,
            new_password_input,
            password_status: String::new(),
            shortcut_editor_open: false,
            shortcut_action_index: 0,
            shortcut_input,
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
            ],
        }
    }

    fn reorder_manual_assets(
        &mut self,
        dragged_ids: Vec<String>,
        source_index: usize,
        target_id: String,
        cx: &mut Context<Self>,
    ) {
        if dragged_ids.is_empty()
            || dragged_ids.iter().any(|id| id == &target_id)
            || !matches!(self.selection, SidebarSelection::Folder(_))
        {
            return;
        }
        let mut entry = self.selected_folder_entry().unwrap_or_else(|| {
            let SidebarSelection::Folder(name) = &self.selection else {
                unreachable!()
            };
            aerie::model::FolderEntry {
                id: uuid::Uuid::new_v4().simple().to_string(),
                name: name.clone(),
                parent: name.rsplit_once('/').map(|(parent, _)| parent.to_string()),
                tags: Vec::new(),
                password: None,
                password_tips: None,
                cover_id: None,
                order_by: None,
                sort_increase: None,
            }
        });
        let folder_id = entry.id.clone();
        let mut ordered = self.active_assets();
        let mut moving = Vec::new();
        let mut source_positions = Vec::new();
        for id in &dragged_ids {
            if let Some(position) = ordered.iter().position(|asset| asset.id == *id) {
                source_positions.push(position);
                moving.push(ordered[position].clone());
            }
        }
        if moving.is_empty() {
            return;
        }
        moving.sort_by_key(|asset| {
            ordered
                .iter()
                .position(|candidate| candidate.id == asset.id)
                .unwrap_or(usize::MAX)
        });
        let first_source_position = source_positions
            .iter()
            .copied()
            .min()
            .unwrap_or(source_index);
        let original_target_position = ordered
            .iter()
            .position(|asset| asset.id == target_id)
            .unwrap_or(0);
        let moving_ids: HashSet<String> = moving.iter().map(|asset| asset.id.clone()).collect();
        ordered.retain(|asset| !moving_ids.contains(&asset.id));
        let Some(target_position) = ordered.iter().position(|asset| asset.id == target_id) else {
            return;
        };
        let insertion = if first_source_position < original_target_position {
            target_position + 1
        } else {
            target_position
        }
        .min(ordered.len());
        for (offset, asset) in moving.iter().cloned().enumerate() {
            ordered.insert((insertion + offset).min(ordered.len()), asset);
        }

        let order_value = |asset: &Asset| {
            asset.order.get(&folder_id).copied().unwrap_or_else(|| {
                asset
                    .modified_at
                    .unwrap_or(asset.imported_at)
                    .timestamp_millis() as f64
            })
        };
        let previous = insertion
            .checked_sub(1)
            .and_then(|index| ordered.get(index))
            .map(order_value);
        let next = ordered.get(insertion + moving.len()).map(order_value);
        let sort_increase = entry.sort_increase.unwrap_or(true);
        let count = moving.len() as f64;
        let mut new_orders = match (previous, next) {
            (Some(previous), Some(next)) => moving
                .iter()
                .enumerate()
                .map(|(index, _)| previous + (next - previous) * (index + 1) as f64 / (count + 1.0))
                .collect::<Vec<_>>(),
            (Some(previous), None) => moving
                .iter()
                .enumerate()
                .map(|(index, _)| {
                    if sort_increase {
                        previous - (index + 1) as f64
                    } else {
                        previous + (index + 1) as f64
                    }
                })
                .collect(),
            (None, Some(next)) => moving
                .iter()
                .enumerate()
                .map(|(index, _)| {
                    if sort_increase {
                        next + count - index as f64
                    } else {
                        next - count + index as f64
                    }
                })
                .collect(),
            (None, None) => moving
                .iter()
                .enumerate()
                .map(|(index, _)| index as f64)
                .collect(),
        };
        let collided = match (previous, next) {
            (Some(previous), Some(next)) => {
                let lower = previous.min(next);
                let upper = previous.max(next);
                new_orders
                    .iter()
                    .any(|order| !(*order > lower && *order < upper))
            }
            _ => new_orders.iter().any(|order| !order.is_finite()),
        };
        if collided {
            new_orders = moving
                .iter()
                .enumerate()
                .map(|(index, _)| {
                    if sort_increase {
                        (ordered.len() - insertion - index) as f64
                    } else {
                        (insertion + index) as f64
                    }
                })
                .collect();
        }

        if entry.order_by.as_deref() != Some("MANUAL") {
            entry.order_by = Some("MANUAL".into());
        }
        self.push_catalog_history(&["folder_entries", "quick_access"]);
        let Some(library) = self.library.as_mut() else {
            return;
        };
        if let Err(error) = library.save_folder_entry(&entry) {
            self.status = format!("Manual ordering failed: {error:#}");
            cx.notify();
            return;
        }
        let result = if collided {
            ordered.iter().enumerate().try_for_each(|(index, asset)| {
                let mut asset = asset.clone();
                let value = if sort_increase {
                    (ordered.len() - index) as f64
                } else {
                    index as f64
                };
                asset.order.insert(folder_id.clone(), value);
                library.update_asset(&asset)
            })
        } else {
            moving
                .iter()
                .zip(new_orders.iter())
                .try_for_each(|(asset, order)| {
                    let mut asset = asset.clone();
                    asset.order.insert(folder_id.clone(), *order);
                    library.update_asset(&asset)
                })
        };
        match result {
            Ok(()) => {
                self.status = format!("Manual order updated · {} assets", moving.len());
                self.reload_assets(cx);
            }
            Err(error) => self.status = format!("Manual ordering failed: {error:#}"),
        }
        cx.notify();
    }

    fn toggle_quick_access_selection(&mut self, cx: &mut Context<Self>) {
        let Some((kind, id)) = (match self.selection.clone() {
            SidebarSelection::Folder(_) => self
                .selected_folder_entry()
                .map(|entry| ("folder".to_string(), entry.id)),
            SidebarSelection::SmartFolder(id) => Some(("smartFolder".to_string(), id)),
            _ => None,
        }) else {
            self.status = "Select a folder or smart folder first".into();
            cx.notify();
            return;
        };
        self.push_catalog_history(&["quick_access"]);
        let Some(library) = self.library.as_mut() else {
            return;
        };
        let mut items = library.quick_access().unwrap_or_default();
        if let Some(index) = items
            .iter()
            .position(|item| item.kind == kind && item.id == id)
        {
            items.remove(index);
            self.status = "Removed from quick access".into();
        } else {
            items.push(QuickAccessItem { kind, id });
            self.status = "Added to quick access".into();
        }
        if let Err(error) = library.save_quick_access(&items) {
            self.status = format!("Quick access failed: {error:#}");
        }
        cx.notify();
    }

    fn cycle_selection_order(&mut self, cx: &mut Context<Self>) {
        const ORDERS: [&str; 7] = [
            "IMPORT",
            "NAME",
            "FILESIZE",
            "RESOLUTION",
            "RATING",
            "RANDOM",
            "MANUAL",
        ];
        let current = self.selected_order_by();
        let next = match current.as_deref() {
            None => Some(ORDERS[0].to_string()),
            Some("MANUAL") => None,
            Some(current) => ORDERS
                .iter()
                .position(|order| *order == current)
                .map(|index| ORDERS[(index + 1) % ORDERS.len()].to_string())
                .or(Some(ORDERS[0].to_string())),
        };
        match self.selection.clone() {
            SidebarSelection::Folder(name) => {
                self.push_catalog_history(&["folder_entries", "quick_access"]);
                let Some(library) = self.library.as_mut() else {
                    return;
                };
                let mut entry = library
                    .folder_entries()
                    .unwrap_or_default()
                    .into_iter()
                    .find(|entry| entry.name == name)
                    .unwrap_or(aerie::model::FolderEntry {
                        id: uuid::Uuid::new_v4().simple().to_string(),
                        name: name.clone(),
                        parent: name.rsplit_once('/').map(|(parent, _)| parent.to_string()),
                        tags: Vec::new(),
                        password: None,
                        password_tips: None,
                        cover_id: None,
                        order_by: None,
                        sort_increase: None,
                    });
                entry.order_by = next.clone();
                if let Err(error) = library.save_folder_entry(&entry) {
                    self.status = format!("Folder order failed: {error:#}");
                }
            }
            SidebarSelection::SmartFolder(id) => {
                self.push_smart_folder_history();
                let Some(folder) = self.smart_folders.iter_mut().find(|folder| folder.id == id)
                else {
                    return;
                };
                folder.order_by = next.clone();
                let folder = folder.clone();
                if let Some(library) = self.library.as_mut()
                    && let Err(error) = library.save_smart_folder(&folder)
                {
                    self.status = format!("Smart folder order failed: {error:#}");
                }
            }
            _ => return,
        }
        if next.as_deref() == Some("RANDOM") {
            self.random_seed = self
                .random_seed
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1);
        }
        self.status = format!(
            "View order · {}",
            next.as_deref().unwrap_or("library default")
        );
        cx.notify();
    }

    fn selected_order_by(&self) -> Option<String> {
        match &self.selection {
            SidebarSelection::Folder(name) => self
                .library
                .as_ref()?
                .folder_entries()
                .ok()?
                .into_iter()
                .find(|entry| entry.name == *name)
                .and_then(|entry| entry.order_by),
            SidebarSelection::SmartFolder(id) => self
                .smart_folders
                .iter()
                .find(|folder| folder.id == *id)
                .and_then(|folder| folder.order_by.clone()),
            _ => None,
        }
    }

    fn selected_sort_increase(&self) -> bool {
        match &self.selection {
            SidebarSelection::Folder(name) => self
                .library
                .as_ref()
                .and_then(|library| library.folder_entries().ok())
                .and_then(|entries| entries.into_iter().find(|entry| entry.name == *name))
                .and_then(|entry| entry.sort_increase)
                .unwrap_or(true),
            SidebarSelection::SmartFolder(id) => self
                .smart_folders
                .iter()
                .find(|folder| folder.id == *id)
                .and_then(|folder| folder.sort_increase)
                .unwrap_or(true),
            _ => true,
        }
    }

    fn toggle_selection_sort_direction(&mut self, cx: &mut Context<Self>) {
        let next = !self.selected_sort_increase();
        match self.selection.clone() {
            SidebarSelection::Folder(name) => {
                self.push_catalog_history(&["folder_entries", "quick_access"]);
                let Some(library) = self.library.as_mut() else {
                    return;
                };
                let mut entry = library
                    .folder_entries()
                    .unwrap_or_default()
                    .into_iter()
                    .find(|entry| entry.name == name)
                    .unwrap_or(aerie::model::FolderEntry {
                        id: uuid::Uuid::new_v4().simple().to_string(),
                        name: name.clone(),
                        parent: name.rsplit_once('/').map(|(parent, _)| parent.to_string()),
                        tags: Vec::new(),
                        password: None,
                        password_tips: None,
                        cover_id: None,
                        order_by: None,
                        sort_increase: None,
                    });
                entry.sort_increase = Some(next);
                if entry.order_by.is_none() {
                    entry.order_by = Some("IMPORT".into());
                }
                if let Err(error) = library.save_folder_entry(&entry) {
                    self.status = format!("Sort direction failed: {error:#}");
                }
            }
            SidebarSelection::SmartFolder(id) => {
                self.push_smart_folder_history();
                let Some(folder) = self.smart_folders.iter_mut().find(|folder| folder.id == id)
                else {
                    return;
                };
                folder.sort_increase = Some(next);
                if folder.order_by.is_none() {
                    folder.order_by = Some("IMPORT".into());
                }
                let folder = folder.clone();
                if let Some(library) = self.library.as_mut()
                    && let Err(error) = library.save_smart_folder(&folder)
                {
                    self.status = format!("Sort direction failed: {error:#}");
                }
            }
            _ => return,
        }
        self.status = format!(
            "Sort direction · {}",
            if next { "increasing" } else { "decreasing" }
        );
        cx.notify();
    }

    fn selected_folder_entry(&self) -> Option<aerie::model::FolderEntry> {
        let SidebarSelection::Folder(name) = &self.selection else {
            return None;
        };
        self.library
            .as_ref()?
            .folder_entries()
            .ok()?
            .into_iter()
            .find(|entry| entry.name == *name)
    }

    fn active_assets(&self) -> Vec<Asset> {
        let duplicate_hashes = self.duplicate_hashes();
        let similar_duplicate_ids = self.similar_duplicate_ids();
        let locked_folders = self.locked_folder_names();
        let annotations = self
            .library
            .as_ref()
            .and_then(|library| library.annotation_asset_ids().ok())
            .unwrap_or_default();
        let advanced_filter_active = self.shape_filter != ShapeFilter::Any
            || self.annotation_filter != AnnotationFilter::Any
            || self.font_filter != FontFilter::Any
            || !self.selected_cameras.is_empty()
            || [
                &self.duration_filter,
                &self.bpm_filter,
                &self.size_filter,
                &self.camera_filter,
                &self.note_filter,
                &self.url_filter,
                &self.width_filter,
                &self.height_filter,
                &self.imported_date_filter,
                &self.modified_date_filter,
            ]
            .iter()
            .any(|value| !value.is_empty());
        let matches_advanced_filters = |asset: &Asset| {
            let matches_filter =
                |active: bool, matches: bool| !active || matches != self.advanced_filter_exclude;
            let (count, rectangles) = annotations.get(&asset.id).copied().unwrap_or((0, 0));
            (self.shape_filter == ShapeFilter::Any
                || self.shape_filter.matches(asset) != self.shape_filter_exclude)
                && (self.annotation_filter == AnnotationFilter::Any
                    || match self.annotation_filter {
                        AnnotationFilter::Any => true,
                        AnnotationFilter::Has => count > 0,
                        AnnotationFilter::None => count == 0,
                        AnnotationFilter::Rectangles => rectangles > 0,
                    } != self.annotation_filter_exclude)
                && (self.font_filter == FontFilter::Any || self.font_filter.matches(asset))
                && matches_filter(
                    !self.duration_filter.is_empty(),
                    numeric_query_match(asset.duration_seconds, &self.duration_filter),
                )
                && matches_filter(
                    !self.bpm_filter.is_empty(),
                    numeric_query_match(asset.bpm, &self.bpm_filter),
                )
                && matches_filter(
                    !self.size_filter.is_empty(),
                    scaled_size_query_match(asset.size_bytes as f64, &self.size_filter),
                )
                && matches_filter(!self.camera_filter.is_empty(), {
                    let query = self.camera_filter.trim().to_lowercase();
                    let (negated, query) = query
                        .strip_prefix('!')
                        .map_or((false, query.as_str()), |query| (true, query));
                    asset
                        .camera
                        .as_deref()
                        .unwrap_or_default()
                        .to_lowercase()
                        .contains(query)
                        != negated
                })
                && matches_filter(!self.selected_cameras.is_empty(), {
                    asset.camera.as_deref().is_some_and(|camera| {
                        self.selected_cameras
                            .iter()
                            .any(|selected| selected == camera.trim())
                    })
                })
                && matches_filter(!self.note_filter.is_empty(), {
                    let query = self.note_filter.trim().to_lowercase();
                    let (negated, query) = query
                        .strip_prefix('!')
                        .map_or((false, query.as_str()), |query| (true, query));
                    asset.notes.to_lowercase().contains(query) != negated
                })
                && matches_filter(!self.url_filter.is_empty(), {
                    let query = self.url_filter.trim().to_lowercase();
                    let (negated, query) = query
                        .strip_prefix('!')
                        .map_or((false, query.as_str()), |query| (true, query));
                    asset.url.to_lowercase().contains(query) != negated
                })
                && matches_filter(
                    !self.width_filter.is_empty(),
                    asset.width.is_some_and(|width| {
                        numeric_query_match(Some(width as f64), &self.width_filter)
                    }),
                )
                && matches_filter(
                    !self.height_filter.is_empty(),
                    asset.height.is_some_and(|height| {
                        numeric_query_match(Some(height as f64), &self.height_filter)
                    }),
                )
                && matches_filter(
                    !self.imported_date_filter.is_empty(),
                    date_query_match(asset.imported_at, &self.imported_date_filter),
                )
                && matches_filter(
                    !self.modified_date_filter.is_empty(),
                    asset.modified_at.is_some_and(|modified| {
                        date_query_match(modified, &self.modified_date_filter)
                    }),
                )
        };
        let global_search = self.search_all && !self.query.trim().is_empty();
        let mut assets: Vec<Asset> = self
            .assets
            .iter()
            .filter(|asset| {
                !asset.folders.iter().any(|folder| {
                    locked_folders
                        .iter()
                        .any(|locked| folder == locked || folder.starts_with(&format!("{locked}/")))
                })
            })
            .filter(|asset| {
                global_search
                    || self.matches_sidebar(asset, &duplicate_hashes, &similar_duplicate_ids)
            })
            .filter(|asset| self.kind_filter.matches(asset))
            .filter(|asset| {
                self.exact_rating
                    .map_or(asset.rating >= self.minimum_rating, |rating| {
                        asset.rating == rating
                    })
            })
            .filter(|asset| self.matches_query(asset))
            .filter(|asset| {
                self.selected_color.as_ref().is_none_or(|color| {
                    palette_color_similarity_match_with_accuracy(
                        asset,
                        color,
                        f64::from(self.color_accuracy),
                    )
                })
            })
            .filter(|asset| !advanced_filter_active || matches_advanced_filters(asset))
            .cloned()
            .collect();
        match self.sort_mode {
            SortMode::Newest => assets.sort_by(|a, b| b.imported_at.cmp(&a.imported_at)),
            SortMode::Oldest => assets.sort_by_key(|a| a.imported_at),
            SortMode::Name => assets.sort_by_key(|a| a.name.to_lowercase()),
            SortMode::Size => assets.sort_by(|a, b| b.size_bytes.cmp(&a.size_bytes)),
            SortMode::Rating => assets.sort_by(|a, b| b.rating.cmp(&a.rating)),
            SortMode::Duration => assets.sort_by(|a, b| {
                b.duration_seconds
                    .unwrap_or(0.0)
                    .partial_cmp(&a.duration_seconds.unwrap_or(0.0))
                    .unwrap_or(std::cmp::Ordering::Equal)
            }),
        }
        if let Some(order_by) = self.selected_order_by() {
            if order_by
                .trim_start_matches('-')
                .eq_ignore_ascii_case("manual")
            {
                if let Some(entry) = self.selected_folder_entry() {
                    sort_assets_manual_order_direction(
                        &mut assets,
                        &entry.id,
                        self.selected_sort_increase(),
                    );
                } else {
                    sort_assets_by_order_direction(
                        &mut assets,
                        &order_by,
                        self.random_seed,
                        self.selected_sort_increase(),
                    );
                }
            } else {
                sort_assets_by_order_direction(
                    &mut assets,
                    &order_by,
                    self.random_seed,
                    self.selected_sort_increase(),
                );
            }
        }
        if self.selection == SidebarSelection::Random {
            let seed = self.random_seed;
            assets.sort_by_key(|asset| {
                let mut hasher = DefaultHasher::new();
                seed.hash(&mut hasher);
                asset.id.hash(&mut hasher);
                hasher.finish()
            });
        }
        if let Some(entry) = self.selected_folder_entry()
            && entry.order_by.as_deref() != Some("RANDOM")
        {
            sort_assets_pinned(&mut assets, &entry.id);
        }
        if let Some(key) = self.ai_search_keys().first().cloned()
            && let Some(scores) = self.ai_search_results.get(&key)
        {
            assets.sort_by(|left, right| {
                let right_score = scores.get(&right.id).copied().unwrap_or(0.0);
                let left_score = scores.get(&left.id).copied().unwrap_or(0.0);
                right_score
                    .partial_cmp(&left_score)
                    .unwrap_or(std::cmp::Ordering::Equal)
            });
        }
        *self.card_annotation_counts.borrow_mut() = annotations;
        assets
    }

    fn duplicate_hashes(&self) -> HashSet<String> {
        let mut counts = HashMap::new();
        for asset in &self.assets {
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

    fn duplicate_cache_signature(&self) -> u64 {
        let mut hasher = DefaultHasher::new();
        for asset in self.assets.iter().filter(|asset| !asset.trashed) {
            asset.id.hash(&mut hasher);
            asset.sha256.hash(&mut hasher);
            asset.width.hash(&mut hasher);
            asset.height.hash(&mut hasher);
        }
        hasher.finish()
    }

    fn similar_duplicate_groups(&self) -> Vec<Vec<String>> {
        if !self.duplicate_scan_similar {
            return Vec::new();
        }
        let signature = self.duplicate_cache_signature();
        if let Some((cached_signature, groups)) = &*self.similar_duplicate_cache.borrow()
            && *cached_signature == signature
        {
            return groups.clone();
        }
        let Some(library) = self.library.as_ref() else {
            return Vec::new();
        };
        let assets = self
            .assets
            .iter()
            .filter(|asset| !asset.trashed)
            .filter_map(|asset| {
                library
                    .perceptual_hash_for_asset(asset)
                    .map(|fingerprint| (asset, fingerprint))
            })
            .collect::<Vec<_>>();
        let edges = (0..assets.len())
            .into_par_iter()
            .flat_map_iter(|index| {
                let (asset, fingerprint) = &assets[index];
                let mut matches = Vec::new();
                let Some((width, height)) = asset.width.zip(asset.height) else {
                    return matches;
                };
                if height == 0 {
                    return matches;
                }
                let ratio = width as f64 / height as f64;
                for other_index in index + 1..assets.len() {
                    let (other, other_fingerprint) = &assets[other_index];
                    let Some((other_width, other_height)) = other.width.zip(other.height) else {
                        continue;
                    };
                    if other_height == 0 {
                        continue;
                    }
                    let other_ratio = other_width as f64 / other_height as f64;
                    if (ratio - other_ratio).abs() > 0.1 {
                        continue;
                    }
                    let Some(distance) =
                        aerie::library::perceptual_hamming_distance(fingerprint, other_fingerprint)
                    else {
                        continue;
                    };
                    if 1.0 - distance as f64 / fingerprint.len() as f64 >= 0.8 {
                        matches.push((index, other_index));
                    }
                }
                matches
            })
            .collect::<Vec<_>>();
        let mut parents = (0..assets.len()).collect::<Vec<_>>();
        fn find(parents: &mut [usize], index: usize) -> usize {
            if parents[index] != index {
                parents[index] = find(parents, parents[index]);
            }
            parents[index]
        }
        for (left, right) in edges {
            let left_root = find(&mut parents, left);
            let right_root = find(&mut parents, right);
            if left_root != right_root {
                parents[right_root] = left_root;
            }
        }
        let mut grouped = BTreeMap::<usize, Vec<String>>::new();
        for index in 0..assets.len() {
            let root = find(&mut parents, index);
            grouped
                .entry(root)
                .or_default()
                .push(assets[index].0.id.clone());
        }
        let groups = grouped
            .into_values()
            .filter(|group| group.len() > 1)
            .collect::<Vec<_>>();
        *self.similar_duplicate_cache.borrow_mut() = Some((signature, groups.clone()));
        groups
    }

    fn similar_duplicate_ids(&self) -> HashSet<String> {
        self.similar_duplicate_groups()
            .into_iter()
            .flatten()
            .collect()
    }

    fn matches_sidebar(
        &self,
        asset: &Asset,
        duplicate_hashes: &HashSet<String>,
        similar_duplicate_ids: &HashSet<String>,
    ) -> bool {
        match &self.selection {
            SidebarSelection::All => !asset.trashed,
            SidebarSelection::Unfiled => !asset.trashed && asset.folders.is_empty(),
            SidebarSelection::Untagged => !asset.trashed && asset.tags.is_empty(),
            SidebarSelection::Trash => asset.trashed,
            SidebarSelection::Recent => {
                !asset.trashed && asset.imported_at > Utc::now() - Duration::days(7)
            }
            SidebarSelection::Random => !asset.trashed,
            SidebarSelection::FiveStars => !asset.trashed && asset.rating == 5,
            SidebarSelection::Duplicates => {
                !asset.trashed
                    && if self.duplicate_scan_similar {
                        similar_duplicate_ids.contains(&asset.id)
                    } else {
                        duplicate_hashes.contains(&asset.sha256)
                    }
            }
            SidebarSelection::Folder(folder) => {
                !asset.trashed
                    && asset.folders.iter().any(|f| {
                        f == folder
                            || (self.include_subfolders && f.starts_with(&format!("{folder}/")))
                    })
            }
            SidebarSelection::Tag(tag) => !asset.trashed && asset.tags.iter().any(|t| t == tag),
            SidebarSelection::TagGroup(id) => {
                !asset.trashed
                    && self
                        .library
                        .as_ref()
                        .and_then(|library| library.tag_groups().ok())
                        .unwrap_or_default()
                        .into_iter()
                        .find(|group| group.id == *id)
                        .is_some_and(|group| group.tags.iter().any(|tag| asset.tags.contains(tag)))
            }
            SidebarSelection::SmartFolder(id) => {
                !asset.trashed
                    && self
                        .smart_folders
                        .iter()
                        .find(|folder| &folder.id == id)
                        .is_some_and(|folder| {
                            folder.matches_in_catalog(asset, duplicate_hashes, &self.smart_folders)
                        })
            }
        }
    }

    fn quick_search_results(&self) -> Vec<Asset> {
        let query = self.quick_query.trim().to_lowercase();
        if query.is_empty() {
            return Vec::new();
        }
        let locked_folders = self.locked_folder_names();
        let mut assets = self
            .assets
            .iter()
            .filter(|asset| !asset.trashed)
            .filter(|asset| {
                !asset.folders.iter().any(|folder| {
                    locked_folders
                        .iter()
                        .any(|locked| folder == locked || folder.starts_with(&format!("{locked}/")))
                })
            })
            .filter(|asset| {
                asset.name.to_lowercase().contains(&query)
                    || asset.notes.to_lowercase().contains(&query)
                    || asset.extension.to_lowercase() == query
                    || asset
                        .tags
                        .iter()
                        .any(|tag| tag.to_lowercase().contains(&query))
                    || asset
                        .folders
                        .iter()
                        .any(|folder| folder.to_lowercase().contains(&query))
            })
            .cloned()
            .collect::<Vec<_>>();
        assets.sort_by_key(|asset| {
            if asset.name.to_lowercase().starts_with(&query) {
                0
            } else if asset.name.to_lowercase().contains(&query) {
                1
            } else {
                2
            }
        });
        assets.truncate(10);
        assets
    }

    fn select_quick_result(&mut self, id: String, cx: &mut Context<Self>) {
        let query = self.quick_query.trim().to_string();
        if !query.is_empty() {
            self.quick_history
                .retain(|entry| !entry.eq_ignore_ascii_case(&query));
            self.quick_history.insert(0, query);
            self.quick_history.truncate(12);
            if let Some(library) = &self.library {
                save_quick_history(&library.root, &self.quick_history);
            }
        }
        self.selection = SidebarSelection::All;
        self.selected_color = None;
        self.selected_asset = Some(id.clone());
        self.selected_assets.clear();
        self.selected_assets.insert(id);
        self.quick_search_open = false;
        cx.notify();
    }

    fn on_quick_search_open(
        &mut self,
        _: &QuickSearchOpen,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.quick_search_open = true;
        let handle = self.quick_search_input.read(cx).focus_handle(cx);
        window.focus(&handle, cx);
        cx.notify();
    }

    fn ai_search_keys(&self) -> Vec<String> {
        let query = self.query.trim().to_lowercase();
        if let Some(value) = query.strip_prefix("ai:") {
            return value
                .trim()
                .is_empty()
                .then(Vec::new)
                .unwrap_or_else(|| vec![value.trim().to_string()]);
        }
        query
            .split_whitespace()
            .filter_map(|token| {
                token
                    .strip_prefix("ai:")
                    .map(str::trim)
                    .filter(|value| !value.is_empty())
                    .map(str::to_string)
            })
            .collect()
    }

    fn spawn_ai_search_tasks(&mut self, cx: &mut Context<Self>) {
        let Some(root) = self.library_root.read().ok().map(|root| root.clone()) else {
            return;
        };
        for key in self.ai_search_keys() {
            if self.ai_search_results.contains_key(&key) || self.ai_search_pending.contains(&key) {
                continue;
            }
            self.ai_search_pending.insert(key.clone());
            self.status = format!("AI search indexing · {key}");
            let task_root = root.clone();
            let task_query = key.clone();
            let task = cx.background_spawn(async move {
                let mut library = Library::open(task_root)?;
                let assets = library.assets()?;
                anyhow::Ok(library.neural_text_search_scores(&assets, &task_query))
            });
            let completed_query = key.clone();
            cx.spawn(async move |this, cx| {
                let result = task.await;
                this.update(cx, |app, cx| {
                    app.ai_search_pending.remove(&completed_query);
                    match result {
                        Ok(Some(scores)) => {
                            let mut ranked = scores.into_iter().collect::<Vec<_>>();
                            ranked.sort_by(|(_, left), (_, right)| {
                                right.partial_cmp(left).unwrap_or(std::cmp::Ordering::Equal)
                            });
                            let maximum = ranked.first().map(|(_, score)| *score).unwrap_or(0.0);
                            let cutoff = (maximum - 0.06).max(0.19);
                            let scores = ranked
                                .into_iter()
                                .filter(|(_, score)| *score >= cutoff)
                                .take(24)
                                .collect::<BTreeMap<_, _>>();
                            let matches = scores.len();
                            app.ai_search_results
                                .insert(completed_query.clone(), scores);
                            app.status =
                                if aerie::neural::neural_uses_mock() {
                                format!("AI search ready · offline deterministic mock · {matches} matches · {completed_query}")
                            } else {
                                format!("AI search ready · local CLIP · {matches} matches · {completed_query}")
                            };
                        }
                        Ok(None) => {
                            app.status = "AI search model unavailable".into();
                        }
                        Err(error) => {
                            app.status = format!("AI search failed: {error:#}");
                        }
                    }
                    cx.notify();
                })
                .ok();
            })
            .detach();
        }
    }

    fn ai_query_match(&self, asset: &Asset, key: &str) -> bool {
        if self.ai_search_pending.contains(key) {
            return true;
        }
        let Some(scores) = self.ai_search_results.get(key) else {
            return true;
        };
        scores.contains_key(&asset.id)
    }

    fn matches_query(&self, asset: &Asset) -> bool {
        let query = self.query.trim().to_lowercase();
        if query.is_empty() {
            return true;
        }
        if let Some(value) = query.strip_prefix("ai:") {
            let value = value.trim();
            return value.is_empty() || self.ai_query_match(asset, value);
        }
        query.split_whitespace().all(|token| {
            if let Some(value) = token.strip_prefix("ai:") {
                return self.ai_query_match(asset, value);
            }
            if let Some(value) = token.strip_prefix("ext:") {
                return asset.extension == value;
            }
            if let Some(value) = token.strip_prefix("tag:") {
                return asset
                    .tags
                    .iter()
                    .any(|tag| tag.to_lowercase().contains(value));
            }
            if let Some(value) = token.strip_prefix("folder:") {
                return asset
                    .folders
                    .iter()
                    .any(|folder| folder.to_lowercase().contains(value));
            }
            if let Some(value) = token.strip_prefix("rating:") {
                return value
                    .parse::<u8>()
                    .is_ok_and(|rating| asset.rating >= rating);
            }
            if let Some(value) = token.strip_prefix("type:") {
                return asset.kind().to_lowercase().replace(' ', "-") == value;
            }
            if let Some(value) = token.strip_prefix("duration:") {
                return numeric_query_match(asset.duration_seconds, value);
            }
            if let Some(value) = token.strip_prefix("bpm:") {
                return numeric_query_match(asset.bpm, value);
            }
            if let Some(value) = token.strip_prefix("width:") {
                return numeric_query_match(asset.width.map(f64::from), value);
            }
            if let Some(value) = token.strip_prefix("height:") {
                return numeric_query_match(asset.height.map(f64::from), value);
            }
            if let Some(value) = token.strip_prefix("size:") {
                return numeric_query_match(Some(asset.size_bytes as f64), value);
            }
            if let Some(value) = token.strip_prefix("iso:") {
                return numeric_query_match(asset.iso, value);
            }
            if let Some(value) = token.strip_prefix("aperture:") {
                return numeric_query_match(asset.aperture, value);
            }
            if let Some(value) = token.strip_prefix("focal:") {
                return numeric_query_match(asset.focal_length, value);
            }
            if let Some(value) = token.strip_prefix("shutter:") {
                return numeric_query_match(asset.shutter_speed, value);
            }
            if let Some(value) = token.strip_prefix("camera:") {
                return asset
                    .camera
                    .as_deref()
                    .unwrap_or_default()
                    .to_lowercase()
                    .contains(value);
            }
            if let Some(value) = token.strip_prefix("shape:") {
                let shape = match (asset.width, asset.height) {
                    (Some(width), Some(height)) if (width as f64) / (height as f64) >= 2.5 => {
                        "panoramic-landscape"
                    }
                    (Some(width), Some(height)) if width > height => "landscape",
                    (Some(width), Some(height)) if (height as f64) / (width as f64) >= 2.5 => {
                        "panoramic-portrait"
                    }
                    (Some(width), Some(height)) if height > width => "portrait",
                    (Some(_), Some(_)) => "square",
                    _ => "",
                };
                if value.contains(':') {
                    return match (asset.width, asset.height) {
                        (Some(width), Some(height)) => {
                            aerie::model::aspect_ratio_query_match(width, height, value)
                        }
                        _ => false,
                    };
                }
                return shape == value;
            }
            if let Some(value) = token.strip_prefix("similar:") {
                let Some(reference) = self.assets.iter().find(|candidate| candidate.id == value)
                else {
                    return false;
                };
                if reference.id == asset.id {
                    return false;
                }
                let visual_similarity = self.library.as_ref().is_some_and(|library| {
                    match (
                        library.visual_embedding_for_asset(reference),
                        library.visual_embedding_for_asset(asset),
                    ) {
                        (Some(left), Some(right)) => {
                            let magnitude_left =
                                left.iter().map(|value| value * value).sum::<f32>().sqrt();
                            let magnitude_right =
                                right.iter().map(|value| value * value).sum::<f32>().sqrt();
                            if magnitude_left == 0.0 || magnitude_right == 0.0 {
                                return false;
                            }
                            left.iter()
                                .zip(right.iter())
                                .map(|(left, right)| left * right)
                                .sum::<f32>()
                                / (magnitude_left * magnitude_right)
                                >= 0.72
                        }
                        _ => false,
                    }
                });
                if visual_similarity {
                    return true;
                }
                return self.library.as_ref().is_some_and(|library| {
                    match (
                        library.perceptual_hash_for_asset(reference),
                        library.perceptual_hash_for_asset(asset),
                    ) {
                        (Some(left), Some(right)) => aerie::library::perceptual_hamming_distance(
                            &left, &right,
                        )
                        .is_some_and(|distance| 1.0 - distance as f64 / left.len() as f64 >= 0.68),
                        _ => false,
                    }
                });
            }
            if let Some(value) = token.strip_prefix("url:") {
                return asset.url.to_lowercase().contains(value);
            }
            asset.name.to_lowercase().contains(token)
                || asset.extension.to_lowercase().contains(token)
                || asset.notes.to_lowercase().contains(token)
                || asset.url.to_lowercase().contains(token)
                || asset
                    .tags
                    .iter()
                    .any(|tag| tag.to_lowercase().contains(token))
                || asset
                    .folders
                    .iter()
                    .any(|folder| folder.to_lowercase().contains(token))
        })
    }

    fn selected(&self) -> Option<&Asset> {
        self.selected_asset
            .as_ref()
            .and_then(|id| self.assets.iter().find(|asset| &asset.id == id))
    }

    fn locked_folder_names(&self) -> HashSet<String> {
        let Some(library) = &self.library else {
            return HashSet::new();
        };
        let entries = library.folder_entries().unwrap_or_default();
        let locked_roots = entries
            .iter()
            .filter(|entry| entry.password.is_some())
            .map(|entry| entry.name.clone())
            .collect::<Vec<_>>();
        entries
            .iter()
            .filter(|entry| {
                locked_roots.iter().any(|locked| {
                    entry.name == *locked || entry.name.starts_with(&format!("{locked}/"))
                })
            })
            .map(|entry| entry.name.clone())
            .filter(|name| {
                !self
                    .unlocked_folders
                    .iter()
                    .any(|unlocked| name == unlocked || name.starts_with(&format!("{unlocked}/")))
            })
            .collect()
    }

    fn folder_is_locked(&self, folder: &str) -> bool {
        self.locked_folder_names().contains(folder)
    }

    fn unlock_password_folder(&mut self, cx: &mut Context<Self>) {
        let Some(folder) = self.password_folder.clone() else {
            return;
        };
        let current_password = self.password_input.read(cx).value();
        let new_password = self.new_password_input.read(cx).value();
        let password = if new_password.trim().is_empty() {
            current_password.clone()
        } else {
            new_password
        };
        let Some(library) = &self.library else {
            return;
        };
        let entry = library
            .folder_entries()
            .unwrap_or_default()
            .into_iter()
            .find(|entry| entry.name == folder);
        let Some(entry) = entry else {
            self.password_status = "Folder not found".into();
            cx.notify();
            return;
        };
        if entry.password.is_none() {
            if password.trim().is_empty() {
                self.password_status = "Enter a password to protect this folder".into();
            } else {
                use base64::Engine as _;
                let encoded = base64::engine::general_purpose::STANDARD.encode(password.as_bytes());
                let mut entry = entry;
                entry.password = Some(encoded);
                self.push_catalog_history(&["folder_entries", "quick_access"]);
                if let Some(library) = self.library.as_mut() {
                    match library.save_folder_entry(&entry) {
                        Ok(_) => {
                            self.unlocked_folders.remove(&folder);
                            self.password_folder = None;
                            self.password_status.clear();
                            self.status = format!("Folder protected · {folder}");
                            self.reload_assets(cx);
                        }
                        Err(error) => self.password_status = format!("Protect failed: {error:#}"),
                    }
                }
            }
        } else if entry.password.as_deref().is_some_and(|stored| {
            use base64::Engine as _;
            base64::engine::general_purpose::STANDARD
                .decode(stored)
                .ok()
                .and_then(|bytes| String::from_utf8(bytes).ok())
                .as_deref()
                == Some(current_password.as_str())
        }) {
            self.unlocked_folders.insert(folder.clone());
            self.password_folder = None;
            self.password_status.clear();
            self.status = format!("Folder unlocked · {folder}");
        } else {
            self.password_status = entry
                .password_tips
                .map(|tips| format!("Wrong password · hint: {tips}"))
                .unwrap_or_else(|| "Wrong password".into());
        }
        cx.notify();
    }

    fn change_folder_password(&mut self, cx: &mut Context<Self>) {
        let Some(folder) = self.password_folder.clone() else {
            return;
        };
        let current = self.password_input.read(cx).value();
        let new_password = self.new_password_input.read(cx).value();
        if new_password.trim().is_empty() {
            self.password_status = "Enter a new password".into();
            cx.notify();
            return;
        }
        let Some(entry) = self.library.as_ref().and_then(|library| {
            library
                .folder_entries()
                .unwrap_or_default()
                .into_iter()
                .find(|entry| entry.name == folder)
        }) else {
            return;
        };
        let valid = entry.password.as_deref().is_some_and(|stored| {
            use base64::Engine as _;
            base64::engine::general_purpose::STANDARD
                .decode(stored)
                .ok()
                .and_then(|bytes| String::from_utf8(bytes).ok())
                .as_deref()
                == Some(current.as_str())
        });
        if !valid {
            self.password_status = "Current password is wrong".into();
            cx.notify();
            return;
        }
        use base64::Engine as _;
        let mut entry = entry;
        entry.password =
            Some(base64::engine::general_purpose::STANDARD.encode(new_password.as_bytes()));
        self.push_catalog_history(&["folder_entries", "quick_access"]);
        if let Some(library) = self.library.as_mut() {
            match library.save_folder_entry(&entry) {
                Ok(_) => {
                    self.unlocked_folders.remove(&folder);
                    self.password_folder = None;
                    self.password_status.clear();
                    self.status = format!("Folder password changed · {folder}");
                    self.reload_assets(cx);
                }
                Err(error) => self.password_status = format!("Change failed: {error:#}"),
            }
        }
        cx.notify();
    }

    fn reset_folder_password(&mut self, cx: &mut Context<Self>) {
        let Some(folder) = self.password_folder.clone() else {
            return;
        };
        let password = self.password_input.read(cx).value();
        let Some(entry) = self.library.as_ref().and_then(|library| {
            library
                .folder_entries()
                .unwrap_or_default()
                .into_iter()
                .find(|entry| entry.name == folder)
        }) else {
            return;
        };
        let valid = entry.password.as_deref().is_some_and(|stored| {
            use base64::Engine as _;
            base64::engine::general_purpose::STANDARD
                .decode(stored)
                .ok()
                .and_then(|bytes| String::from_utf8(bytes).ok())
                .as_deref()
                == Some(password.as_str())
        });
        if !valid {
            self.password_status = "Enter current password to reset protection".into();
            cx.notify();
            return;
        }
        let mut entry = entry;
        entry.password = None;
        entry.password_tips = None;
        self.push_catalog_history(&["folder_entries", "quick_access"]);
        if let Some(library) = self.library.as_mut() {
            match library.save_folder_entry(&entry) {
                Ok(_) => {
                    self.password_folder = None;
                    self.password_status.clear();
                    self.status = format!("Folder password removed · {folder}");
                    self.reload_assets(cx);
                }
                Err(error) => self.password_status = format!("Reset failed: {error:#}"),
            }
        }
        cx.notify();
    }

    fn folder_counts(&self) -> Vec<(String, usize)> {
        let mut counts = BTreeMap::new();
        if let Some(library) = &self.library {
            for entry in library.folder_entries().unwrap_or_default() {
                counts.entry(entry.name).or_insert(0);
            }
        }
        for asset in &self.assets {
            if !asset.trashed {
                for folder in &asset.folders {
                    *counts.entry(folder.clone()).or_insert(0) += 1;
                }
            }
        }
        counts.into_iter().collect()
    }

    fn tag_counts(&self) -> Vec<(String, usize)> {
        let mut counts = BTreeMap::new();
        if let Some(library) = &self.library {
            for entry in library.tag_entries().unwrap_or_default() {
                counts.entry(entry.name).or_insert(0);
            }
        }
        for asset in &self.assets {
            if !asset.trashed {
                for tag in &asset.tags {
                    *counts.entry(tag.clone()).or_insert(0) += 1;
                }
            }
        }
        counts.into_iter().collect()
    }

    fn palette_counts(&self) -> Vec<(String, usize)> {
        let mut counts = BTreeMap::new();
        for asset in &self.assets {
            if !asset.trashed
                && let Some(color) = asset.palette.first()
            {
                *counts.entry(color.clone()).or_insert(0) += 1;
            }
        }
        let mut colors: Vec<_> = counts.into_iter().collect();
        colors.sort_by_key(|(_, count)| std::cmp::Reverse(*count));
        colors.truncate(14);
        colors
    }

    fn reload_assets(&mut self, cx: &mut Context<Self>) {
        let shared_root = self.library_root.read().ok().map(|root| root.clone());
        if let Some(shared_root) = shared_root {
            let needs_switch = self
                .library
                .as_ref()
                .is_none_or(|library| library.root != *shared_root);
            if needs_switch {
                self.stop_playback();
                match Library::open(shared_root.clone()) {
                    Ok(library) => {
                        let preferences = load_preferences(&library.root);
                        let theme = preferences_interface_theme(&preferences);
                        set_interface_theme(theme);
                        apply_component_theme(theme.is_dark(), cx);
                        self.sort_mode = preferences.sort_mode.unwrap_or(SortMode::Newest);
                        self.kind_filter = preferences.kind_filter.unwrap_or(KindFilter::All);
                        self.minimum_rating = preferences.minimum_rating.unwrap_or(0);
                        self.exact_rating = preferences.exact_rating;
                        self.card_width = preferences.card_width.unwrap_or(176.0);
                        self.layout_mode = preferences.layout_mode.unwrap_or(LayoutMode::Grid);
                        self.show_sidebar = preferences.show_sidebar.unwrap_or(true);
                        self.show_inspector = preferences.show_inspector.unwrap_or(true);
                        self.show_card_names = preferences.show_card_names.unwrap_or(true);
                        self.show_card_metadata = preferences.show_card_metadata.unwrap_or(true);
                        self.include_subfolders = preferences.include_subfolders.unwrap_or(true);
                        self.show_card_annotations =
                            preferences.show_card_annotations.unwrap_or(true);
                        self.selected_color = preferences.selected_color.clone();
                        self.color_accuracy =
                            preferences.color_accuracy.unwrap_or(20.0).clamp(5.0, 40.0);
                        self.selection = preferences
                            .selection
                            .clone()
                            .unwrap_or(SidebarSelection::All);
                        let operation_history = load_operation_history(&library.root);
                        self.quick_history = load_quick_history(&library.root);
                        self.operation_undo = operation_history.undo;
                        self.operation_redo = operation_history.redo;
                        self.library = Some(library);
                        self.selected_asset = None;
                        self.selected_assets.clear();
                    }
                    Err(error) => {
                        self.status = format!("Library open failed: {error:#}");
                        cx.notify();
                        return;
                    }
                }
            }
        }
        if let Some(library) = &self.library {
            match library.assets() {
                Ok(assets) => {
                    let count_changed = assets.len() != self.assets.len();
                    self.assets = assets;
                    self.smart_folders = library.smart_folders().unwrap_or_default();
                    let existing: HashSet<String> =
                        self.assets.iter().map(|asset| asset.id.clone()).collect();
                    self.selected_assets.retain(|id| existing.contains(id));
                    if self
                        .selected_asset
                        .as_ref()
                        .is_some_and(|id| !existing.contains(id))
                    {
                        self.selected_asset = None;
                    }
                    if count_changed {
                        self.status = format!("Library updated · {} assets", self.assets.len());
                    }
                }
                Err(error) => self.status = format!("Could not reload library: {error:#}"),
            }
        }
        cx.notify();
    }

    fn import_with(&mut self, directories: bool, cx: &mut Context<Self>) {
        if self.library.is_none() {
            self.status = "Library is not available".into();
            cx.notify();
            return;
        }
        let title = if directories {
            "Choose folders to import"
        } else {
            "Choose files to import"
        };
        let receiver = cx.prompt_for_paths(PathPromptOptions {
            files: !directories,
            directories,
            multiple: true,
            prompt: Some(title.into()),
        });
        self.status = "Waiting for import selection…".into();
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = receiver.await;
            this.update(cx, |app, cx| {
                match result {
                    Ok(Ok(Some(paths))) => app.import_paths(paths, cx),
                    Ok(Ok(None)) => app.status = "Import cancelled".into(),
                    Ok(Err(error)) => app.status = format!("File picker error: {error:#}"),
                    Err(error) => app.status = format!("File picker channel closed: {error:#}"),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn import_paths(&mut self, paths: Vec<PathBuf>, cx: &mut Context<Self>) {
        let Some(root) = self.library.as_ref().map(|library| library.root.clone()) else {
            self.status = "Library is not available".into();
            cx.notify();
            return;
        };
        self.status = format!("Importing {} paths…", paths.len());
        cx.notify();
        let task = cx.background_spawn(async move {
            let mut library = Library::open(root)?;
            library.import_paths(&paths)
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            this.update(cx, |app, cx| match result {
                Ok(report) => {
                    app.status = if report.failed == 0 {
                        format!("Imported {} assets", report.imported)
                    } else {
                        format!(
                            "Imported {} assets · {} failed",
                            report.imported, report.failed
                        )
                    };
                    app.reload_assets(cx);
                    if let Some(first) = report.assets.first() {
                        app.selected_asset = Some(first.id.clone());
                    }
                }
                Err(error) => {
                    app.status = format!("Import failed: {error:#}");
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    fn scan_auto_import(&mut self, cx: &mut Context<Self>) {
        let Some(library) = self.library.as_mut() else {
            return;
        };
        let directory = auto_import_dir(&library.root);
        if std::fs::create_dir_all(&directory).is_err() {
            return;
        }
        let mut files = std::fs::read_dir(&directory)
            .ok()
            .into_iter()
            .flatten()
            .filter_map(|entry| entry.ok().map(|entry| entry.path()))
            .filter(|path| path.is_file())
            .filter(|path| {
                let name = path
                    .file_name()
                    .map(|name| name.to_string_lossy().to_string())
                    .unwrap_or_default();
                !name.starts_with('.') && !name.contains(".tmp")
            })
            .collect::<Vec<_>>();
        files.sort();
        let mut stable = Vec::new();
        let mut present = HashSet::new();
        for path in files {
            present.insert(path.clone());
            let Ok(metadata) = std::fs::metadata(&path) else {
                continue;
            };
            let modified = metadata
                .modified()
                .ok()
                .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|duration| duration.as_millis() as u64)
                .unwrap_or_default();
            let signature = (metadata.len(), modified);
            let minimum_size = if path.extension().is_some_and(|extension| extension == "svg") {
                1
            } else {
                1000
            };
            if metadata.len() < minimum_size {
                continue;
            }
            if self.auto_import_seen.get(&path) == Some(&signature) {
                stable.push(path);
            } else {
                self.auto_import_seen.insert(path, signature);
            }
        }
        self.auto_import_seen
            .retain(|path, _| present.contains(path));
        if stable.is_empty() {
            return;
        }
        let mut imported = 0;
        let mut failed = 0;
        for path in stable.into_iter().take(8) {
            match library.import_paths(std::slice::from_ref(&path)) {
                Ok(report) if report.imported > 0 => {
                    imported += report.imported;
                    let _ = std::fs::remove_file(&path);
                    self.auto_import_seen.remove(&path);
                }
                Ok(report) => {
                    failed += report.failed.max(1);
                }
                Err(_) => failed += 1,
            }
        }
        if imported > 0 || failed > 0 {
            self.reload_assets(cx);
            self.status = if failed > 0 {
                format!(
                    "Auto-imported {imported} file(s) · {failed} failed · {}",
                    directory.display()
                )
            } else {
                format!(
                    "Auto-imported {imported} file(s) · drop files in {}",
                    directory.display()
                )
            };
            cx.notify();
        }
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
                cache_budget_mb: Some(self.cache_budget_mb),
            };
            if let Ok(json) = serde_json::to_vec_pretty(&preferences) {
                let _ = std::fs::write(library.root.join("preferences.json"), json);
            }
        }
    }

    fn persist_operation_history(&self) {
        if let Some(library) = &self.library {
            let history = StoredOperationHistory {
                undo: self.operation_undo.clone(),
                redo: self.operation_redo.clone(),
            };
            if let Ok(json) = serde_json::to_vec(&history) {
                let _ = std::fs::write(library.root.join("operation-history.json"), json);
            }
        }
    }

    fn import_clipboard_image(&mut self, image: gpui_kit::Image, cx: &mut Context<Self>) {
        let Some(root) = self.library.as_ref().map(|library| library.root.clone()) else {
            self.status = "Library is not available".into();
            cx.notify();
            return;
        };
        let extension = image.format.extension().to_string();
        let name = format!(
            "clipboard-{}.{}",
            chrono::Utc::now().format("%Y%m%d-%H%M%S"),
            extension
        );
        self.status = "Importing clipboard image…".into();
        cx.notify();
        let task = cx.background_spawn(async move {
            let mut library = Library::open(root)?;
            library.import_bytes(&name, &image.bytes)
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            this.update(cx, |app, cx| match result {
                Ok(asset) => {
                    app.status = format!("Imported clipboard image · {}", asset.name);
                    app.selected_assets.clear();
                    app.selected_asset = Some(asset.id.clone());
                    app.reload_assets(cx);
                }
                Err(error) => {
                    app.status = format!("Clipboard image import failed: {error:#}");
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    fn on_toggle_filter_panel(
        &mut self,
        _: &ToggleFilterPanel,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.filter_panel_open = !self.filter_panel_open;
        self.save_preferences();
        cx.notify();
    }

    fn on_reset_filter_panel(
        &mut self,
        _: &ResetFilterPanel,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        for input in [
            &self.duration_filter_input,
            &self.size_filter_input,
            &self.bpm_filter_input,
            &self.camera_filter_input,
            &self.width_filter_input,
            &self.height_filter_input,
            &self.imported_date_filter_input,
            &self.modified_date_filter_input,
        ] {
            input.update(cx, |input, cx| input.set_value("", window, cx));
        }
        self.filter_panel_open = false;
        self.shape_filter = ShapeFilter::Any;
        self.shape_filter_exclude = false;
        self.annotation_filter = AnnotationFilter::Any;
        self.annotation_filter_exclude = false;
        self.advanced_filter_exclude = false;
        self.duration_filter.clear();
        self.size_filter.clear();
        self.bpm_filter.clear();
        self.camera_filter.clear();
        self.width_filter.clear();
        self.height_filter.clear();
        self.imported_date_filter.clear();
        self.modified_date_filter.clear();
        self.selected_color = None;
        self.minimum_rating = 0;
        self.kind_filter = KindFilter::All;
        cx.notify();
    }

    fn on_copy_tags_shortcut(
        &mut self,
        _: &CopyTagsShortcut,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.copy_tags(cx);
    }

    fn on_paste_tags_shortcut(
        &mut self,
        _: &PasteTagsShortcut,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.paste_tags(cx);
    }

    fn on_layout_grid(&mut self, _: &LayoutGridMode, _: &mut Window, cx: &mut Context<Self>) {
        self.layout_mode = LayoutMode::Grid;
        self.save_preferences();
        cx.notify();
    }

    fn on_layout_justified(
        &mut self,
        _: &LayoutJustifiedMode,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.layout_mode = LayoutMode::Justified;
        self.save_preferences();
        cx.notify();
    }

    fn on_layout_waterfall(
        &mut self,
        _: &LayoutWaterfallMode,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.layout_mode = LayoutMode::Waterfall;
        self.save_preferences();
        cx.notify();
    }

    fn on_layout_list(&mut self, _: &LayoutListMode, _: &mut Window, cx: &mut Context<Self>) {
        self.layout_mode = LayoutMode::List;
        self.save_preferences();
        cx.notify();
    }

    fn on_view_all(&mut self, _: &ViewAllMode, _: &mut Window, cx: &mut Context<Self>) {
        self.selection = SidebarSelection::All;
        self.save_preferences();
        cx.notify();
    }

    fn on_view_unfiled(&mut self, _: &ViewUnfiledMode, _: &mut Window, cx: &mut Context<Self>) {
        self.selection = SidebarSelection::Unfiled;
        self.save_preferences();
        cx.notify();
    }

    fn on_view_untagged(&mut self, _: &ViewUntaggedMode, _: &mut Window, cx: &mut Context<Self>) {
        self.selection = SidebarSelection::Untagged;
        self.save_preferences();
        cx.notify();
    }

    fn on_view_recent(&mut self, _: &ViewRecentMode, _: &mut Window, cx: &mut Context<Self>) {
        self.selection = SidebarSelection::Recent;
        self.save_preferences();
        cx.notify();
    }

    fn on_view_random(&mut self, _: &ViewRandomMode, _: &mut Window, cx: &mut Context<Self>) {
        self.selection = SidebarSelection::Random;
        self.random_seed = self
            .random_seed
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1);
        cx.notify();
    }

    fn on_view_trash(&mut self, _: &ViewTrashMode, _: &mut Window, cx: &mut Context<Self>) {
        self.selection = SidebarSelection::Trash;
        self.save_preferences();
        cx.notify();
    }

    fn on_zoom_in(&mut self, _: &ZoomInShortcut, window: &mut Window, cx: &mut Context<Self>) {
        if self.preview_open && self.selected().is_some_and(|asset| asset.is_image()) {
            self.adjust_preview_zoom(1.25, window, cx);
            return;
        }
        self.card_width = (self.card_width + 24.0).min(320.0);
        self.save_preferences();
        cx.notify();
    }

    fn on_zoom_out(&mut self, _: &ZoomOutShortcut, window: &mut Window, cx: &mut Context<Self>) {
        if self.preview_open && self.selected().is_some_and(|asset| asset.is_image()) {
            self.adjust_preview_zoom(0.8, window, cx);
            return;
        }
        self.card_width = (self.card_width - 24.0).max(112.0);
        self.save_preferences();
        cx.notify();
    }

    fn on_zoom_actual(&mut self, _: &ZoomActualSize, window: &mut Window, cx: &mut Context<Self>) {
        if self.preview_open && self.selected().is_some_and(|asset| asset.is_image()) {
            self.set_preview_actual_size(window, cx);
            return;
        }
        self.card_width = 176.0;
        self.save_preferences();
        cx.notify();
    }

    fn on_zoom_fit(&mut self, _: &ZoomFitShortcut, window: &mut Window, cx: &mut Context<Self>) {
        if self.preview_open {
            self.set_preview_zoom(1.0, window, cx, false);
        }
    }

    fn on_toggle_grayscale_preview(
        &mut self,
        _: &ToggleGrayscalePreview,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.preview_open {
            self.toggle_preview_grayscale(cx);
        }
    }

    fn on_playback_step_forward(
        &mut self,
        _: &PlaybackStepForward,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.selected().is_some_and(|asset| asset.is_video()) {
            self.seek_video(5.0, cx);
        } else if self.selected().is_some_and(|asset| asset.is_audio()) {
            self.seek_audio(5.0, cx);
        }
    }

    fn on_playback_step_backward(
        &mut self,
        _: &PlaybackStepBackward,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.selected().is_some_and(|asset| asset.is_video()) {
            self.seek_video(-5.0, cx);
        } else if self.selected().is_some_and(|asset| asset.is_audio()) {
            self.seek_audio(-5.0, cx);
        }
    }

    fn on_playback_volume_up(
        &mut self,
        _: &PlaybackVolumeUp,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.adjust_audio_volume(0.1, cx);
    }

    fn on_playback_volume_down(
        &mut self,
        _: &PlaybackVolumeDown,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.adjust_audio_volume(-0.1, cx);
    }

    fn on_playback_speed_up(
        &mut self,
        _: &PlaybackSpeedUp,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.adjust_playback_speed(0.25, cx);
    }

    fn on_playback_speed_down(
        &mut self,
        _: &PlaybackSpeedDown,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.adjust_playback_speed(-0.25, cx);
    }

    fn on_previous_video_frame(
        &mut self,
        _: &PreviousVideoFrame,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.step_video_frames(-1, cx);
    }

    fn on_next_video_frame(&mut self, _: &NextVideoFrame, _: &mut Window, cx: &mut Context<Self>) {
        self.step_video_frames(1, cx);
    }

    fn on_previous_ten_video_frames(
        &mut self,
        _: &PreviousTenVideoFrames,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.step_video_frames(-10, cx);
    }

    fn on_next_ten_video_frames(
        &mut self,
        _: &NextTenVideoFrames,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.step_video_frames(10, cx);
    }

    fn on_save_current_video_frame(
        &mut self,
        _: &SaveCurrentVideoFrame,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.save_current_video_frame(cx);
    }

    fn on_copy_current_video_frame(
        &mut self,
        _: &CopyCurrentVideoFrame,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.selected().is_some_and(|asset| asset.is_image()) {
            self.preview_open = true;
            self.preview_drag_mode = Some(PreviewDragMode::Crop);
            self.status = "Crop: drag on the image".into();
            cx.notify();
            return;
        }
        self.copy_current_video_frame(cx);
    }

    fn on_copy_path_shortcut(
        &mut self,
        _: &CopyPathShortcut,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.copy_selected_paths(cx);
    }

    fn on_copy_folder_path_shortcut(
        &mut self,
        _: &CopyFolderPathShortcut,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.copy_selected_folder_paths(cx);
    }

    fn on_copy_name_shortcut(
        &mut self,
        _: &CopyNameShortcut,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.copy_selected_names(cx);
    }

    fn on_copy_eagle_link_shortcut(
        &mut self,
        _: &CopyEagleLinkShortcut,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.copy_selected_eagle_links(cx);
    }

    fn on_copy_base64_shortcut(
        &mut self,
        _: &CopyBase64Shortcut,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.copy_selected_base64(cx);
    }

    fn on_copy_thumbnail_shortcut(
        &mut self,
        _: &CopyThumbnailShortcut,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.copy_selected_thumbnail(cx);
    }

    fn on_refresh_thumbnail_shortcut(
        &mut self,
        _: &RefreshThumbnailShortcut,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.refresh_selected_thumbnail(cx);
    }

    fn on_clipboard_thumbnail_shortcut(
        &mut self,
        _: &ClipboardThumbnailShortcut,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.set_custom_thumbnail_from_clipboard(cx);
    }

    fn on_file_thumbnail_shortcut(
        &mut self,
        _: &FileThumbnailShortcut,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.set_custom_thumbnail_from_file(cx);
    }

    fn on_reset_thumbnail_shortcut(
        &mut self,
        _: &ResetThumbnailShortcut,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.reset_selected_thumbnail(cx);
    }

    fn on_rotate_image_shortcut(
        &mut self,
        _: &RotateImageShortcut,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.transform_selected_images("rotate90", cx);
    }

    fn on_flip_image_shortcut(
        &mut self,
        _: &FlipImageShortcut,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.transform_selected_images("flip-horizontal", cx);
    }

    fn on_export_selection_shortcut(
        &mut self,
        _: &ExportSelectionShortcut,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.export_selected(cx);
    }

    fn on_open_selected(&mut self, _: &OpenSelectedAsset, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(asset) = self.selected().cloned() {
            cx.open_with_system(&asset.managed_path);
            self.status = format!("Opened externally · {}", asset.name);
            cx.notify();
        }
    }

    fn on_open_asset_link(&mut self, _: &OpenAssetLink, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(asset) = self.selected().cloned() {
            if let Some(url) = asset_bookmark_url(&asset) {
                cx.open_url(&url);
                self.status = format!("Opened source link · {}", asset.name);
            } else {
                self.status = format!("No source link · {}", asset.name);
            }
            cx.notify();
        }
    }

    fn on_reveal_selected_file(
        &mut self,
        _: &RevealSelectedFile,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.reveal_selected_file(cx);
    }

    fn on_toggle_folder_lock(
        &mut self,
        _: &ToggleFolderLock,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let folder = match &self.selection {
            SidebarSelection::Folder(folder) => Some(folder.clone()),
            _ => self
                .selected()
                .and_then(|asset| asset.folders.first().cloned()),
        };
        let Some(folder) = folder else {
            self.status = "Select a folder or filed asset first".into();
            cx.notify();
            return;
        };
        if self.folder_is_locked(&folder) {
            self.password_folder = Some(folder.clone());
            self.password_status.clear();
            let handle = self.password_input.read(cx).focus_handle(cx);
            window.focus(&handle, cx);
            self.status = format!("Unlock folder · {folder}");
        } else {
            let protected = self.library.as_ref().is_some_and(|library| {
                library
                    .folder_entries()
                    .unwrap_or_default()
                    .iter()
                    .any(|entry| entry.name == folder && entry.password.is_some())
            });
            if protected {
                let unlocked = self
                    .unlocked_folders
                    .iter()
                    .filter(|unlocked| {
                        &folder == *unlocked
                            || folder.starts_with(&format!("{unlocked}/"))
                            || unlocked.starts_with(&format!("{folder}/"))
                    })
                    .cloned()
                    .collect::<Vec<_>>();
                for unlocked in unlocked {
                    self.unlocked_folders.remove(&unlocked);
                }
                self.status = format!("Folder locked · {folder}");
                self.reload_assets(cx);
            } else {
                self.password_folder = Some(folder.clone());
                self.password_status.clear();
                let handle = self.password_input.read(cx).focus_handle(cx);
                window.focus(&handle, cx);
                self.status = format!("Protect folder · {folder}");
            }
        }
        cx.notify();
    }

    fn on_undo_image_edit(&mut self, _: &UndoImageEdit, _: &mut Window, cx: &mut Context<Self>) {
        self.undo_selected_image_edit(cx);
    }

    fn on_redo_image_edit(&mut self, _: &RedoImageEdit, _: &mut Window, cx: &mut Context<Self>) {
        self.redo_selected_image_edit(cx);
    }

    fn on_toggle_sidebar_panel(
        &mut self,
        _: &ToggleSidebarPanel,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.show_sidebar = !self.show_sidebar;
        self.save_preferences();
        cx.notify();
    }

    fn on_toggle_inspector_panel(
        &mut self,
        _: &ToggleInspectorPanel,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.show_inspector = !self.show_inspector;
        self.save_preferences();
        cx.notify();
    }

    fn on_toggle_all_panels(
        &mut self,
        _: &ToggleAllPanels,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let show = !(self.show_sidebar || self.show_inspector);
        self.show_sidebar = show;
        self.show_inspector = show;
        self.save_preferences();
        cx.notify();
    }

    fn on_toggle_card_names(
        &mut self,
        _: &ToggleCardNames,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.show_card_names = !self.show_card_names;
        self.save_preferences();
        cx.notify();
    }

    fn on_toggle_card_metadata(
        &mut self,
        _: &ToggleCardMetadata,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.show_card_metadata = !self.show_card_metadata;
        self.save_preferences();
        cx.notify();
    }

    fn on_open_preferences(
        &mut self,
        _: &OpenPreferences,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_shortcut_editor(window, cx);
    }

    fn on_toggle_subfolder_items(
        &mut self,
        _: &ToggleSubfolderItems,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.include_subfolders = !self.include_subfolders;
        self.status = if self.include_subfolders {
            "Subfolder items shown".into()
        } else {
            "Subfolder items hidden".into()
        };
        self.save_preferences();
        cx.notify();
    }

    fn on_toggle_card_annotations(
        &mut self,
        _: &ToggleCardAnnotations,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.show_card_annotations = !self.show_card_annotations;
        self.save_preferences();
        cx.notify();
    }

    fn on_toggle_preview_navigator(
        &mut self,
        _: &TogglePreviewNavigator,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.show_preview_navigator = !self.show_preview_navigator;
        self.status = if self.show_preview_navigator {
            "Preview navigator shown".into()
        } else {
            "Preview navigator hidden".into()
        };
        self.save_preferences();
        cx.notify();
    }

    fn on_add_to_last_folder(
        &mut self,
        _: &AddToLastFolder,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(folder) = self.last_folder.clone() else {
            self.status = "No recently used folder".into();
            cx.notify();
            return;
        };
        self.add_folder_value(folder, cx);
    }

    fn on_duplicate_asset(&mut self, _: &DuplicateAsset, _: &mut Window, cx: &mut Context<Self>) {
        self.duplicate_selected(cx);
    }

    fn on_paste_import(&mut self, _: &PasteImport, _: &mut Window, cx: &mut Context<Self>) {
        let Some(item) = cx.read_from_clipboard() else {
            self.status = "Clipboard is empty".into();
            cx.notify();
            return;
        };
        let mut paths = Vec::new();
        let mut urls = Vec::new();
        let mut images = Vec::new();
        for entry in item.entries {
            match entry {
                ClipboardEntry::ExternalPaths(external) => {
                    paths.extend(external.paths().iter().cloned());
                }
                ClipboardEntry::String(text) => {
                    for line in text
                        .text
                        .lines()
                        .map(str::trim)
                        .filter(|line| !line.is_empty())
                    {
                        if line.starts_with("http://") || line.starts_with("https://") {
                            urls.push(line.to_string());
                        } else {
                            let path = PathBuf::from(line);
                            if path.exists() {
                                paths.push(path);
                            }
                        }
                    }
                }
                ClipboardEntry::Image(image) => images.push(image),
            }
        }
        if !paths.is_empty() {
            self.import_paths(paths, cx);
        } else if let Some(image) = images.into_iter().next() {
            self.import_clipboard_image(image, cx);
        } else if let Some(url) = urls.first() {
            self.start_url_import(url.clone(), cx);
        } else {
            self.status = "Clipboard has no files or URLs".into();
            cx.notify();
        }
    }

    fn select_asset_at_offset(&mut self, delta: isize, wrap: bool) {
        let assets = self.active_assets();
        if assets.is_empty() {
            return;
        }
        let current = self
            .selected_asset
            .as_ref()
            .and_then(|id| assets.iter().position(|asset| &asset.id == id));
        let next = match current {
            Some(index) if wrap => {
                (index as isize + delta).rem_euclid(assets.len() as isize) as usize
            }
            Some(index) => (index as isize + delta).clamp(0, assets.len() as isize - 1) as usize,
            None => 0,
        };
        let id = assets[next].id.clone();
        self.selected_assets.clear();
        self.selected_asset = Some(id);
        self.preview_zoom = 1.0;
        self.preview_pan_x = 0.0;
        self.preview_pan_y = 0.0;
        self.preview_pan_drag = None;
    }

    fn navigate_assets(&mut self, delta: isize, window: &mut Window, cx: &mut Context<Self>) {
        self.select_asset_at_offset(delta, false);
        self.sync_inspector_inputs(window, cx);
        cx.notify();
    }

    fn on_next_asset(&mut self, _: &NextAsset, window: &mut Window, cx: &mut Context<Self>) {
        if self.preview_open
            && self.selected().is_some_and(|asset| {
                self.pdf_preview_source_path(asset).is_some_and(|source| {
                    let (page, pages) = self.pdf_preview_page(asset, &source);
                    page < pages
                })
            })
        {
            self.adjust_pdf_page(1, cx);
            return;
        }
        self.navigate_assets(1, window, cx);
    }

    fn on_previous_asset(
        &mut self,
        _: &PreviousAsset,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.preview_open
            && self.selected().is_some_and(|asset| {
                self.pdf_preview_source_path(asset).is_some_and(|source| {
                    let (page, _) = self.pdf_preview_page(asset, &source);
                    page > 1
                })
            })
        {
            self.adjust_pdf_page(-1, cx);
            return;
        }
        self.navigate_assets(-1, window, cx);
    }

    fn on_toggle_preview(&mut self, _: &TogglePreview, _: &mut Window, cx: &mut Context<Self>) {
        if self.preview_open
            && self
                .selected()
                .is_some_and(|asset| matches!(asset.extension.as_str(), "gif" | "webp"))
        {
            let mut state = self.gif_preview_state.borrow_mut();
            state.playing = !state.playing;
            self.status = if state.playing {
                "Animation playback resumed".into()
            } else {
                "Animation playback paused".into()
            };
            drop(state);
            cx.notify();
            return;
        }
        if self.preview_open
            && self
                .selected()
                .is_some_and(|asset| asset.is_audio() || asset.is_video())
        {
            self.toggle_playback(cx);
            return;
        }
        if self.selected_asset.is_some() {
            self.preview_open = !self.preview_open;
            if self.preview_open {
                self.preview_zoom = 1.0;
                self.preview_pan_x = 0.0;
                self.preview_pan_y = 0.0;
                self.preview_pan_drag = None;
            }
            cx.notify();
        }
    }

    fn on_toggle_slideshow(&mut self, _: &ToggleSlideshow, _: &mut Window, cx: &mut Context<Self>) {
        if self.selected_asset.is_none() {
            return;
        }
        self.slideshow_active = !self.slideshow_active;
        self.slideshow_elapsed_ms = 0;
        self.preview_open = self.slideshow_active || self.preview_open;
        self.status = if self.slideshow_active {
            "Slideshow started".into()
        } else {
            "Slideshow stopped".into()
        };
        cx.notify();
    }

    fn on_close_preview(&mut self, _: &ClosePreview, _: &mut Window, cx: &mut Context<Self>) {
        if self.preview_open {
            self.preview_open = false;
            self.slideshow_active = false;
        } else {
            self.selected_assets.clear();
            self.selected_asset = None;
        }
        cx.notify();
    }

    fn on_trash_selection(&mut self, _: &TrashSelection, _: &mut Window, cx: &mut Context<Self>) {
        self.trash_or_restore(cx);
    }

    fn on_select_all(&mut self, _: &SelectAllAssets, _: &mut Window, cx: &mut Context<Self>) {
        self.selected_assets = self
            .active_assets()
            .into_iter()
            .map(|asset| asset.id)
            .collect();
        cx.notify();
    }

    fn on_focus_search(&mut self, _: &FocusSearch, window: &mut Window, cx: &mut Context<Self>) {
        self.search_all = false;
        self.save_preferences();
        let handle = self.search_input.read(cx).focus_handle(cx);
        window.focus(&handle, cx);
        cx.notify();
    }

    fn on_focus_search_all(
        &mut self,
        _: &FocusSearchAll,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.search_all = true;
        self.save_preferences();
        let handle = self.search_input.read(cx).focus_handle(cx);
        window.focus(&handle, cx);
        cx.notify();
    }

    fn on_rename_selection(
        &mut self,
        _: &RenameSelection,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.selected_asset.is_none() {
            return;
        }
        self.show_inspector = true;
        let handle = self.rename_input.read(cx).focus_handle(cx);
        window.focus(&handle, cx);
        cx.notify();
    }

    fn on_switch_library_shortcut(
        &mut self,
        _: &SwitchLibraryShortcut,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.switch_library(cx);
    }

    fn focus_filter_input(
        &mut self,
        input: Entity<InputState>,
        label: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.filter_panel_open = true;
        let handle = input.read(cx).focus_handle(cx);
        window.focus(&handle, cx);
        self.status = format!("{label} filter");
        cx.notify();
    }

    fn on_focus_color_filter(
        &mut self,
        _: &FocusColorFilter,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let input = self.color_filter_input.clone();
        self.focus_filter_input(input, "Color", window, cx);
    }

    fn on_focus_date_filter(
        &mut self,
        _: &FocusDateFilter,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let input = self.imported_date_filter_input.clone();
        self.focus_filter_input(input, "Date", window, cx);
    }

    fn on_focus_duration_filter(
        &mut self,
        _: &FocusDurationFilter,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let input = self.duration_filter_input.clone();
        self.focus_filter_input(input, "Duration", window, cx);
    }

    fn on_focus_size_filter(
        &mut self,
        _: &FocusSizeFilter,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let input = self.size_filter_input.clone();
        self.focus_filter_input(input, "Size", window, cx);
    }

    fn on_focus_bpm_filter(
        &mut self,
        _: &FocusBpmFilter,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let input = self.bpm_filter_input.clone();
        self.focus_filter_input(input, "BPM", window, cx);
    }

    fn on_focus_camera_filter(
        &mut self,
        _: &FocusCameraFilter,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let input = self.camera_filter_input.clone();
        self.focus_filter_input(input, "Camera", window, cx);
    }

    fn on_focus_note_filter(
        &mut self,
        _: &FocusNoteFilter,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let input = self.note_filter_input.clone();
        self.focus_filter_input(input, "Note", window, cx);
    }

    fn on_focus_url_filter(
        &mut self,
        _: &FocusUrlFilter,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let input = self.url_filter_input.clone();
        self.focus_filter_input(input, "URL", window, cx);
    }

    fn on_focus_width_filter(
        &mut self,
        _: &FocusWidthFilter,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let input = self.width_filter_input.clone();
        self.focus_filter_input(input, "Width", window, cx);
    }

    fn on_focus_height_filter(
        &mut self,
        _: &FocusHeightFilter,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let input = self.height_filter_input.clone();
        self.focus_filter_input(input, "Height", window, cx);
    }

    fn selected_ids(&self) -> Vec<String> {
        if self.selected_assets.is_empty() {
            self.selected_asset.iter().cloned().collect()
        } else {
            self.assets
                .iter()
                .filter(|asset| self.selected_assets.contains(&asset.id))
                .map(|asset| asset.id.clone())
                .collect()
        }
    }

    fn set_selected_folder_cover(&mut self, cx: &mut Context<Self>) {
        let Some(asset) = self.selected().cloned() else {
            return;
        };
        if !matches!(self.selection, SidebarSelection::Folder(_)) {
            self.status = "Select a folder before setting its cover".into();
            cx.notify();
            return;
        }
        let mut entry = self.selected_folder_entry().unwrap_or_else(|| {
            let SidebarSelection::Folder(name) = &self.selection else {
                unreachable!()
            };
            aerie::model::FolderEntry {
                id: uuid::Uuid::new_v4().simple().to_string(),
                name: name.clone(),
                parent: name.rsplit_once('/').map(|(parent, _)| parent.to_string()),
                tags: Vec::new(),
                password: None,
                password_tips: None,
                cover_id: None,
                order_by: None,
                sort_increase: None,
            }
        });
        entry.cover_id = Some(asset.id.clone());
        self.push_catalog_history(&["folder_entries", "quick_access"]);
        if let Some(library) = self.library.as_mut() {
            match library.save_folder_entry(&entry) {
                Ok(()) => self.status = format!("Folder cover set · {}", asset.name),
                Err(error) => self.status = format!("Folder cover failed: {error:#}"),
            }
        }
        cx.notify();
    }

    fn toggle_pin_selected(&mut self, cx: &mut Context<Self>) {
        let Some(entry) = self.selected_folder_entry() else {
            self.status = "Pin is available inside a folder".into();
            cx.notify();
            return;
        };
        let ids = self.selected_ids();
        if ids.is_empty() {
            return;
        }
        let before = self.snapshot_assets(&ids);
        let all_pinned = ids.iter().all(|id| {
            self.assets
                .iter()
                .find(|asset| asset.id == *id)
                .is_some_and(|asset| asset.pinned.contains_key(&entry.id))
        });
        let now = Utc::now().timestamp_millis();
        let mut changed = Vec::new();
        for (index, id) in ids.iter().enumerate() {
            if let Some(asset_index) = self.assets.iter().position(|asset| asset.id == *id) {
                let asset = &mut self.assets[asset_index];
                if all_pinned {
                    asset.pinned.remove(&entry.id);
                } else {
                    asset.pinned.insert(entry.id.clone(), now - index as i64);
                }
                changed.push(asset.clone());
            }
        }
        self.push_metadata_history(before);
        if let Some(library) = self.library.as_mut() {
            let mut failed = 0;
            for asset in &changed {
                if library.update_asset(asset).is_err() {
                    failed += 1;
                }
            }
            self.status = if failed == 0 {
                format!(
                    "{} · {} assets",
                    if all_pinned { "Unpinned" } else { "Pinned" },
                    changed.len()
                )
            } else {
                format!("Pin update failed for {failed} assets")
            };
        }
        cx.notify();
    }

    fn snapshot_assets(&self, ids: &[String]) -> Vec<Asset> {
        ids.iter()
            .filter_map(|id| self.assets.iter().find(|asset| asset.id == *id).cloned())
            .collect()
    }

    fn push_metadata_history(&mut self, snapshot: Vec<Asset>) {
        if !snapshot.is_empty() {
            self.operation_undo
                .push(OperationHistoryEntry::Metadata(snapshot));
            self.operation_redo.clear();
            self.persist_operation_history();
        }
    }

    fn capture_catalog_snapshot(&self, table_names: &[&str]) -> CatalogOperationSnapshot {
        let tables = self
            .library
            .as_ref()
            .map(|library| {
                table_names
                    .iter()
                    .filter_map(|table| {
                        library
                            .snapshot_catalog_table(table)
                            .ok()
                            .map(|snapshot| ((*table).to_string(), snapshot))
                    })
                    .collect()
            })
            .unwrap_or_default();
        CatalogOperationSnapshot {
            assets: self
                .assets
                .iter()
                .map(|asset| CatalogAssetSnapshot {
                    id: asset.id.clone(),
                    tags: asset.tags.clone(),
                    folders: asset.folders.clone(),
                    order: asset.order.clone(),
                    pinned: asset.pinned.clone(),
                })
                .collect(),
            tables,
        }
    }

    fn push_catalog_history(&mut self, table_names: &[&str]) {
        let snapshot = self.capture_catalog_snapshot(table_names);
        self.operation_undo
            .push(OperationHistoryEntry::Catalog(snapshot));
        self.operation_redo.clear();
        self.persist_operation_history();
    }

    fn replace_catalog_from_snapshot(
        &mut self,
        snapshot: &CatalogOperationSnapshot,
    ) -> CatalogOperationSnapshot {
        let table_names = snapshot
            .tables
            .keys()
            .map(String::as_str)
            .collect::<Vec<_>>();
        let current = self.capture_catalog_snapshot(&table_names);
        if let Some(library) = self.library.as_mut() {
            for (table, table_snapshot) in &snapshot.tables {
                let _ = library.restore_catalog_table(table, table_snapshot);
            }
            for before in &snapshot.assets {
                if let Some(asset) = self
                    .assets
                    .iter()
                    .find(|asset| asset.id == before.id)
                    .cloned()
                    .map(|mut asset| {
                        asset.tags = before.tags.clone();
                        asset.folders = before.folders.clone();
                        asset.order = before.order.clone();
                        asset.pinned = before.pinned.clone();
                        asset
                    })
                {
                    let _ = library.update_asset(&asset);
                }
            }
        }
        for before in &snapshot.assets {
            if let Some(index) = self.assets.iter().position(|asset| asset.id == before.id) {
                self.assets[index].tags = before.tags.clone();
                self.assets[index].folders = before.folders.clone();
                self.assets[index].order = before.order.clone();
                self.assets[index].pinned = before.pinned.clone();
            }
        }
        current
    }

    fn push_smart_folder_history(&mut self) {
        self.operation_undo
            .push(OperationHistoryEntry::SmartFolders(
                self.smart_folders.clone(),
            ));
        self.operation_redo.clear();
        self.persist_operation_history();
    }

    fn replace_smart_folders_from_snapshot(
        &mut self,
        snapshot: &[SmartFolder],
    ) -> Vec<SmartFolder> {
        let current = self.smart_folders.clone();
        if let Some(library) = self.library.as_mut() {
            let _ = library.replace_smart_folders(snapshot);
        }
        self.smart_folders = snapshot.to_vec();
        current
    }

    fn mutate_selected(&mut self, cx: &mut Context<Self>, mutate: impl Fn(&mut Asset)) {
        let ids = self.selected_ids();
        self.mutate_assets(ids, cx, mutate);
    }

    fn mutate_assets(
        &mut self,
        ids: Vec<String>,
        cx: &mut Context<Self>,
        mutate: impl Fn(&mut Asset),
    ) {
        if ids.is_empty() {
            return;
        }
        let before = self.snapshot_assets(&ids);
        let mut changed = Vec::new();
        for id in ids {
            if let Some(index) = self.assets.iter().position(|asset| asset.id == id) {
                mutate(&mut self.assets[index]);
                changed.push(self.assets[index].clone());
            }
        }
        if before != changed {
            self.push_metadata_history(before);
        }
        if let Some(library) = self.library.as_mut() {
            let mut failed = 0;
            for asset in &changed {
                if library.update_asset(asset).is_err() {
                    failed += 1;
                }
            }
            self.status = if failed == 0 {
                format!("Saved · {} assets", changed.len())
            } else {
                format!(
                    "Saved {} assets · {} failed",
                    changed.len() - failed,
                    failed
                )
            };
        }
        cx.notify();
    }

    fn assign_dragged_assets_to_folder(
        &mut self,
        ids: Vec<String>,
        folder: String,
        cx: &mut Context<Self>,
    ) {
        let count = ids.len();
        let target = folder.clone();
        self.last_folder = Some(folder.clone());
        self.save_preferences();
        self.mutate_assets(ids, cx, |asset| {
            if !asset.folders.iter().any(|existing| existing == &target) {
                asset.folders.push(target.clone());
                asset.folders.sort();
            }
        });
        self.status = format!("Assigned {count} assets to {folder}");
        cx.notify();
    }

    fn assign_dragged_assets_to_tag(
        &mut self,
        ids: Vec<String>,
        tag: String,
        cx: &mut Context<Self>,
    ) {
        let count = ids.len();
        let target = tag.clone();
        self.mutate_assets(ids, cx, |asset| {
            if !asset.tags.iter().any(|existing| existing == &target) {
                asset.tags.push(target.clone());
                asset.tags.sort();
            }
        });
        self.status = format!("Tagged {count} assets with {tag}");
        cx.notify();
    }

    fn open_asset_context_menu(
        &mut self,
        id: String,
        position: gpui::Point<gpui::Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.selected_assets.contains(&id) {
            self.selected_assets.clear();
            self.selected_asset = Some(id.clone());
            self.sync_inspector_inputs(window, cx);
        }
        self.asset_context_menu_section = None;
        self.asset_context_menu = Some((
            id,
            position.x.as_f32().max(12.0),
            position.y.as_f32().max(12.0),
        ));
        cx.notify();
    }

    fn open_catalog_context_menu(
        &mut self,
        target: SidebarSelection,
        position: gpui::Point<gpui::Pixels>,
        cx: &mut Context<Self>,
    ) {
        self.selection = target.clone();
        self.catalog_context_menu = Some((
            target,
            position.x.as_f32().max(12.0),
            position.y.as_f32().max(12.0),
        ));
        self.save_preferences();
        cx.notify();
    }

    fn select_asset(
        &mut self,
        id: String,
        additive: bool,
        range: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if range {
            if let Some(anchor) = self.selected_asset.clone() {
                let ordered = self.active_assets();
                if let (Some(start), Some(end)) = (
                    ordered.iter().position(|asset| asset.id == anchor),
                    ordered.iter().position(|asset| asset.id == id),
                ) {
                    let (start, end) = if start <= end {
                        (start, end)
                    } else {
                        (end, start)
                    };
                    self.selected_assets = ordered[start..=end]
                        .iter()
                        .map(|asset| asset.id.clone())
                        .collect();
                }
            }
            self.selected_asset = Some(id);
        } else if additive {
            if !self.selected_assets.remove(&id) {
                self.selected_assets.insert(id.clone());
            }
            self.selected_asset = Some(id);
        } else {
            self.selected_assets.clear();
            self.selected_asset = Some(id);
        }
        self.preview_open = false;
        self.sync_inspector_inputs(window, cx);
        cx.notify();
    }

    fn sync_inspector_inputs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let notes = self
            .selected()
            .map(|asset| asset.notes.clone())
            .unwrap_or_default();
        self.notes_input
            .update(cx, |input, cx| input.set_value(notes, window, cx));
        let name = self
            .selected()
            .map(|asset| asset.name.clone())
            .unwrap_or_default();
        self.rename_input
            .update(cx, |input, cx| input.set_value(name, window, cx));
        self.tag_input
            .update(cx, |input, cx| input.set_value("", window, cx));
        self.folder_input
            .update(cx, |input, cx| input.set_value("", window, cx));
    }

    fn add_tag(&mut self, cx: &mut Context<Self>) {
        let tag = self.tag_input.read(cx).value().trim().to_string();
        if tag.is_empty() {
            return;
        }
        self.mutate_selected(cx, |asset| {
            if !asset
                .tags
                .iter()
                .any(|existing| existing.eq_ignore_ascii_case(&tag))
            {
                asset.tags.push(tag.clone());
                asset.tags.sort();
            }
        });
    }

    fn add_tag_value(&mut self, tag: String, cx: &mut Context<Self>) {
        self.mutate_selected(cx, |asset| {
            if !asset
                .tags
                .iter()
                .any(|existing| existing.eq_ignore_ascii_case(&tag))
            {
                asset.tags.push(tag.clone());
                asset.tags.sort();
            }
        });
    }

    fn copy_tags(&mut self, cx: &mut Context<Self>) {
        let Some(asset) = self.selected() else {
            return;
        };
        cx.write_to_clipboard(ClipboardItem::new_string(asset.tags.join(", ")));
        self.status = format!("Copied {} tags", asset.tags.len());
        cx.notify();
    }

    fn paste_tags(&mut self, cx: &mut Context<Self>) {
        let text = cx
            .read_from_clipboard()
            .and_then(|item| item.text())
            .unwrap_or_default();
        let tags = text
            .split([',', '\n', ';'])
            .map(str::trim)
            .filter(|tag| !tag.is_empty())
            .map(str::to_string)
            .collect::<Vec<_>>();
        if tags.is_empty() {
            self.status = "Clipboard has no tags".into();
            cx.notify();
            return;
        }
        self.mutate_selected(cx, |asset| {
            for tag in &tags {
                if !asset.tags.iter().any(|existing| existing == tag) {
                    asset.tags.push(tag.clone());
                }
            }
            asset.tags.sort();
        });
    }

    fn clear_tags(&mut self, cx: &mut Context<Self>) {
        self.mutate_selected(cx, |asset| asset.tags.clear());
    }

    fn add_folder(&mut self, cx: &mut Context<Self>) {
        let folder = self.folder_input.read(cx).value().trim().to_string();
        if folder.is_empty() {
            return;
        }
        self.last_folder = Some(folder.clone());
        self.save_preferences();
        self.mutate_selected(cx, |asset| {
            if !asset
                .folders
                .iter()
                .any(|existing| existing.eq_ignore_ascii_case(&folder))
            {
                asset.folders.push(folder.clone());
                asset.folders.sort();
            }
        });
        if let Some(library) = self.library.as_mut() {
            let _ = library.apply_folder_auto_tags(&folder);
        }
        self.reload_assets(cx);
    }

    fn move_to_folder(&mut self, cx: &mut Context<Self>) {
        let folder = self.folder_input.read(cx).value().trim().to_string();
        if folder.is_empty() {
            return;
        }
        self.last_folder = Some(folder.clone());
        self.save_preferences();
        self.mutate_selected(cx, |asset| {
            asset.folders = vec![folder.clone()];
        });
        if let Some(library) = self.library.as_mut() {
            let _ = library.apply_folder_auto_tags(&folder);
        }
        self.status = format!("Moved selection to {folder}");
        self.reload_assets(cx);
    }

    fn add_folder_value(&mut self, folder: String, cx: &mut Context<Self>) {
        self.last_folder = Some(folder.clone());
        self.save_preferences();
        self.mutate_selected(cx, |asset| {
            if !asset
                .folders
                .iter()
                .any(|existing| existing.eq_ignore_ascii_case(&folder))
            {
                asset.folders.push(folder.clone());
                asset.folders.sort();
            }
        });
        if let Some(library) = self.library.as_mut() {
            let _ = library.apply_folder_auto_tags(&folder);
        }
        self.reload_assets(cx);
    }

    fn copy_folders(&mut self, cx: &mut Context<Self>) {
        let Some(asset) = self.selected() else {
            return;
        };
        cx.write_to_clipboard(ClipboardItem::new_string(asset.folders.join(", ")));
        self.status = format!("Copied {} folders", asset.folders.len());
        cx.notify();
    }

    fn paste_folders(&mut self, cx: &mut Context<Self>) {
        let text = cx
            .read_from_clipboard()
            .and_then(|item| item.text())
            .unwrap_or_default();
        let folders = text
            .split([',', '\n', ';'])
            .map(str::trim)
            .filter(|folder| !folder.is_empty())
            .map(str::to_string)
            .collect::<Vec<_>>();
        if folders.is_empty() {
            self.status = "Clipboard has no folders".into();
            cx.notify();
            return;
        }
        self.last_folder = folders.last().cloned();
        self.save_preferences();
        self.mutate_selected(cx, |asset| {
            for folder in &folders {
                if !asset.folders.iter().any(|existing| existing == folder) {
                    asset.folders.push(folder.clone());
                }
            }
            asset.folders.sort();
        });
        if let Some(library) = self.library.as_mut() {
            for folder in &folders {
                let _ = library.apply_folder_auto_tags(folder);
            }
        }
        self.reload_assets(cx);
    }

    fn clear_folders(&mut self, cx: &mut Context<Self>) {
        self.mutate_selected(cx, |asset| asset.folders.clear());
    }

    fn rename_selected(&mut self, cx: &mut Context<Self>) {
        let pattern = self.rename_input.read(cx).value().trim().to_string();
        if pattern.is_empty() {
            return;
        }
        let ids = self.selected_ids();
        let before = self.snapshot_assets(&ids);
        let mut changed = Vec::new();
        for (index, id) in ids.iter().enumerate() {
            if let Some(asset_index) = self.assets.iter().position(|asset| &asset.id == id) {
                let asset = &mut self.assets[asset_index];
                let original_stem = asset
                    .name
                    .strip_suffix(&format!(".{}", asset.extension))
                    .unwrap_or(&asset.name);
                let mut name = pattern
                    .replace("{name}", original_stem)
                    .replace("{ext}", &asset.extension)
                    .replace("{index}", &(index + 1).to_string());
                let numbered = regex::Regex::new(r"\{n(?::(\d+))?\}")
                    .unwrap()
                    .replace_all(&name, |captures: &regex::Captures<'_>| {
                        let width = captures
                            .get(1)
                            .and_then(|capture| capture.as_str().parse::<usize>().ok())
                            .unwrap_or(0);
                        format!("{:0width$}", index + 1, width = width)
                    })
                    .to_string();
                name = numbered;
                if ids.len() > 1 && !pattern.contains("{n}") && !pattern.contains("{index}") {
                    let path = std::path::Path::new(&name);
                    let stem = path
                        .file_stem()
                        .and_then(|value| value.to_str())
                        .unwrap_or(&name);
                    let extension = path.extension().and_then(|value| value.to_str());
                    name = match extension {
                        Some(extension) => format!("{stem}-{}.{extension}", index + 1),
                        None => format!("{name}-{}", index + 1),
                    };
                }
                if std::path::Path::new(&name).extension().is_none() && !asset.extension.is_empty()
                {
                    name = format!("{}.{}", name, asset.extension);
                }
                asset.name = name;
                changed.push(asset.clone());
            }
        }
        self.push_metadata_history(before);
        if let Some(library) = self.library.as_mut() {
            let mut failed = 0;
            for asset in &changed {
                if library.update_asset(asset).is_err() {
                    failed += 1;
                }
            }
            self.status = if failed == 0 {
                format!("Renamed {} assets", changed.len())
            } else {
                format!(
                    "Renamed {} assets · {} failed",
                    changed.len() - failed,
                    failed
                )
            };
        }
        cx.notify();
    }

    fn remove_tag(&mut self, tag: String, cx: &mut Context<Self>) {
        self.mutate_selected(cx, |asset| {
            asset.tags.retain(|existing| existing != &tag);
        });
    }

    fn remove_folder(&mut self, folder: String, cx: &mut Context<Self>) {
        self.mutate_selected(cx, |asset| {
            asset.folders.retain(|existing| existing != &folder);
        });
    }

    fn editable_badges(
        &self,
        items: Vec<String>,
        is_tag: bool,
        bg: u32,
        fg: u32,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if items.is_empty() {
            return div()
                .text_xs()
                .text_color(rgb(th(0x969aa3, 0xaab1bc)))
                .child("None yet")
                .into_any_element();
        }
        h_flex()
            .flex_wrap()
            .gap_1()
            .children(items.into_iter().enumerate().map(|(index, item)| {
                let value = item.clone();
                div()
                    .id((
                        "editable-badge",
                        if is_tag { index } else { index + 10_000 },
                    ))
                    .px_2()
                    .h(px(22.0))
                    .rounded_full()
                    .flex()
                    .items_center()
                    .bg(rgb(bg))
                    .text_color(rgb(fg))
                    .text_xs()
                    .cursor_pointer()
                    .hover(|this| {
                        this.bg(rgb(th(0xf4d8d8, 0x5b3030)))
                            .text_color(rgb(0x9c2f2f))
                    })
                    .child(format!("{item} ×"))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if is_tag {
                            this.remove_tag(value.clone(), cx);
                        } else {
                            this.remove_folder(value.clone(), cx);
                        }
                    }))
            }))
            .into_any_element()
    }

    fn save_notes(&mut self, cx: &mut Context<Self>) {
        let notes = self.notes_input.read(cx).value().to_string();
        self.mutate_selected(cx, |asset| asset.notes = notes.clone());
    }

    fn find_similar_selected(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(asset) = self.selected().cloned() else {
            return;
        };
        self.query = format!("similar:{}", asset.id);
        self.selection = SidebarSelection::All;
        self.search_input.update(cx, |input, cx| {
            input.set_value(self.query.clone(), window, cx)
        });
        self.save_preferences();
        self.status = format!("Finding visually similar assets · {}", asset.name);
        cx.notify();
    }

    fn copy_selected_files(&mut self, cx: &mut Context<Self>) {
        let paths = self
            .selected_ids()
            .into_iter()
            .filter_map(|id| {
                self.assets
                    .iter()
                    .find(|asset| asset.id == id)
                    .map(|asset| asset.managed_path.clone())
            })
            .collect::<Vec<_>>();
        if paths.is_empty() {
            return;
        }
        let mut external = gpui::ExternalPaths(Default::default());
        for path in &paths {
            external.0.push(path.clone());
        }
        cx.write_to_clipboard(gpui::ClipboardItem {
            entries: vec![gpui::ClipboardEntry::ExternalPaths(external)],
        });
        self.status = format!("Copied {} file(s)", paths.len());
        cx.notify();
    }

    fn copy_selected_paths(&mut self, cx: &mut Context<Self>) {
        let paths = self
            .selected_ids()
            .into_iter()
            .filter_map(|id| {
                self.assets
                    .iter()
                    .find(|asset| asset.id == id)
                    .map(|asset| asset.managed_path.display().to_string())
            })
            .collect::<Vec<_>>();
        if paths.is_empty() {
            return;
        }
        cx.write_to_clipboard(gpui::ClipboardItem::new_string(paths.join(
            "
",
        )));
        self.status = format!("Copied {} path(s)", paths.len());
        cx.notify();
    }

    fn copy_selected_folder_paths(&mut self, cx: &mut Context<Self>) {
        let paths = self
            .selected_ids()
            .into_iter()
            .filter_map(|id| {
                self.assets
                    .iter()
                    .find(|asset| asset.id == id)
                    .and_then(|asset| asset.managed_path.parent())
                    .map(|path| path.display().to_string())
            })
            .collect::<Vec<_>>();
        if paths.is_empty() {
            return;
        }
        cx.write_to_clipboard(gpui::ClipboardItem::new_string(paths.join("\n")));
        self.status = format!("Copied {} folder path(s)", paths.len());
        cx.notify();
    }

    fn copy_selected_names(&mut self, cx: &mut Context<Self>) {
        let names = self
            .selected_ids()
            .into_iter()
            .filter_map(|id| {
                self.assets
                    .iter()
                    .find(|asset| asset.id == id)
                    .map(|asset| asset.name.clone())
            })
            .collect::<Vec<_>>();
        if names.is_empty() {
            return;
        }
        cx.write_to_clipboard(gpui::ClipboardItem::new_string(names.join("\n")));
        self.status = format!("Copied {} name(s)", names.len());
        cx.notify();
    }

    fn copy_selected_eagle_links(&mut self, cx: &mut Context<Self>) {
        let links = self
            .selected_ids()
            .into_iter()
            .map(|id| format!("http://127.0.0.1:41595/item?id={id}"))
            .collect::<Vec<_>>();
        if links.is_empty() {
            return;
        }
        cx.write_to_clipboard(gpui::ClipboardItem::new_string(links.join("\n")));
        self.status = format!("Copied {} Eagle link(s)", links.len());
        cx.notify();
    }

    fn copy_selected_base64(&mut self, cx: &mut Context<Self>) {
        let Some(asset) = self.selected().cloned() else {
            return;
        };
        match std::fs::read(&asset.managed_path) {
            Ok(bytes) => {
                use base64::Engine as _;
                let mime = if asset.mime.is_empty() {
                    mime_guess::from_path(&asset.managed_path)
                        .first_or_octet_stream()
                        .essence_str()
                        .to_string()
                } else {
                    asset.mime.clone()
                };
                let encoded = base64::engine::general_purpose::STANDARD.encode(bytes);
                cx.write_to_clipboard(gpui::ClipboardItem::new_string(format!(
                    "data:{mime};base64,{encoded}"
                )));
                self.status = format!("Copied base64 data · {}", asset.name);
            }
            Err(error) => self.status = format!("Copy base64 failed: {error:#}"),
        }
        cx.notify();
    }

    fn copy_image_path_to_clipboard(
        &mut self,
        path: &std::path::Path,
        label: &str,
        cx: &mut Context<Self>,
    ) {
        let extension = path
            .extension()
            .and_then(|extension| extension.to_str())
            .unwrap_or_default();
        let format = match extension.to_ascii_lowercase().as_str() {
            "png" => gpui::ImageFormat::Png,
            "jpg" | "jpeg" | "jfif" => gpui::ImageFormat::Jpeg,
            "webp" => gpui::ImageFormat::Webp,
            "gif" => gpui::ImageFormat::Gif,
            "svg" => gpui::ImageFormat::Svg,
            "bmp" => gpui::ImageFormat::Bmp,
            "tif" | "tiff" => gpui::ImageFormat::Tiff,
            "ico" => gpui::ImageFormat::Ico,
            _ => {
                self.status = "Clipboard image format unsupported".into();
                cx.notify();
                return;
            }
        };
        match std::fs::read(path) {
            Ok(bytes) => {
                let image = gpui::Image::from_bytes(format, bytes);
                cx.write_to_clipboard(gpui::ClipboardItem::new_image(&image));
                self.status = label.to_string();
            }
            Err(error) => self.status = format!("Copy image failed: {error:#}"),
        }
        cx.notify();
    }

    fn copy_selected_image(&mut self, cx: &mut Context<Self>) {
        let Some(asset) = self.selected().cloned() else {
            return;
        };
        self.copy_image_path_to_clipboard(
            &asset.managed_path.clone(),
            &format!("Copied image · {}", asset.name),
            cx,
        );
    }

    fn copy_selected_thumbnail(&mut self, cx: &mut Context<Self>) {
        let Some(asset) = self.selected().cloned() else {
            return;
        };
        let Some(path) = asset.thumbnail_path.clone().filter(|path| path.is_file()) else {
            self.status = format!("No thumbnail · {}", asset.name);
            cx.notify();
            return;
        };
        self.copy_image_path_to_clipboard(&path, &format!("Copied thumbnail · {}", asset.name), cx);
    }

    fn refresh_selected_thumbnail(&mut self, cx: &mut Context<Self>) {
        let ids = self.selected_ids();
        if let Some(library) = self.library.as_mut() {
            let mut refreshed = 0;
            for id in ids {
                if library.refresh_thumbnail(&id).is_ok() {
                    refreshed += 1;
                }
            }
            self.status = format!("Refreshed {refreshed} thumbnails");
        }
        self.reload_assets(cx);
        cx.notify();
    }

    fn set_custom_thumbnail_from_clipboard(&mut self, cx: &mut Context<Self>) {
        let Some(asset) = self.selected().cloned() else {
            return;
        };
        let Some(item) = cx.read_from_clipboard() else {
            self.status = "Clipboard is empty".into();
            cx.notify();
            return;
        };
        let image = item.entries.iter().find_map(|entry| match entry {
            ClipboardEntry::Image(image) => Some(image.clone()),
            _ => None,
        });
        let Some(image) = image else {
            self.status = "Clipboard has no image".into();
            cx.notify();
            return;
        };
        let Some(root) = self.library.as_ref().map(|library| library.root.clone()) else {
            return;
        };
        let extension = match image.format {
            gpui::ImageFormat::Png => "png",
            gpui::ImageFormat::Jpeg => "jpg",
            gpui::ImageFormat::Webp => "webp",
            gpui::ImageFormat::Gif => "gif",
            gpui::ImageFormat::Bmp => "bmp",
            gpui::ImageFormat::Tiff => "tiff",
            gpui::ImageFormat::Ico => "ico",
            _ => "png",
        };
        let temporary = root
            .join("thumbnails")
            .join(format!("clipboard-custom-{}.{}", asset.id, extension));
        if let Err(error) = std::fs::write(&temporary, &image.bytes) {
            self.status = format!("Custom thumbnail failed: {error:#}");
            cx.notify();
            return;
        }
        if let Some(library) = self.library.as_mut() {
            match library.set_custom_thumbnail(&asset.id, &temporary) {
                Ok(_) => {
                    self.status = format!("Custom thumbnail set · {}", asset.name);
                    self.reload_assets(cx);
                }
                Err(error) => self.status = format!("Custom thumbnail failed: {error:#}"),
            }
        }
        let _ = std::fs::remove_file(temporary);
        cx.notify();
    }

    fn set_custom_thumbnail_from_file(&mut self, cx: &mut Context<Self>) {
        let Some(asset) = self.selected().cloned() else {
            return;
        };
        let receiver = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Choose a thumbnail image".into()),
        });
        cx.spawn(async move |this, cx| {
            let result = receiver.await;
            this.update(cx, |app, cx| {
                match result {
                    Ok(Ok(Some(paths))) => {
                        if let Some(path) = paths.first()
                            && let Some(library) = app.library.as_mut()
                        {
                            match library.set_custom_thumbnail(&asset.id, path) {
                                Ok(_) => {
                                    app.status = format!("Custom thumbnail set · {}", asset.name);
                                    app.reload_assets(cx);
                                }
                                Err(error) => {
                                    app.status = format!("Custom thumbnail failed: {error:#}")
                                }
                            }
                        }
                    }
                    Ok(Ok(None)) => app.status = "Thumbnail selection cancelled".into(),
                    Ok(Err(error)) => app.status = format!("File picker error: {error:#}"),
                    Err(error) => app.status = format!("File picker channel closed: {error:#}"),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn reset_selected_thumbnail(&mut self, cx: &mut Context<Self>) {
        let ids = self.selected_ids();
        if let Some(library) = self.library.as_mut() {
            let mut reset = 0;
            for id in ids {
                if library.reset_thumbnail(&id).is_ok() {
                    reset += 1;
                }
            }
            self.status = format!("Reset {reset} thumbnails");
        }
        self.reload_assets(cx);
        cx.notify();
    }

    fn current_video_frame(&mut self, cx: &mut Context<Self>) -> Option<(Asset, PathBuf)> {
        let Some(asset) = self.selected().cloned() else {
            return None;
        };
        if !asset.is_video() || self.playback_asset.as_deref() != Some(asset.id.as_str()) {
            self.status = "Start video playback before capturing a frame".into();
            cx.notify();
            return None;
        }
        let Some(frame) = self.video_frames.get(self.video_frame_index).cloned() else {
            self.status = "No decoded video frame is available yet".into();
            cx.notify();
            return None;
        };
        Some((asset, frame))
    }

    fn copy_current_video_frame(&mut self, cx: &mut Context<Self>) {
        let Some((asset, frame)) = self.current_video_frame(cx) else {
            return;
        };
        match std::fs::read(&frame) {
            Ok(bytes) => {
                let image = gpui::Image::from_bytes(gpui::ImageFormat::Jpeg, bytes);
                cx.write_to_clipboard(gpui::ClipboardItem::new_image(&image));
                self.status = format!("Copied current video frame · {}", asset.name);
            }
            Err(error) => self.status = format!("Copy video frame failed: {error:#}"),
        }
        cx.notify();
    }

    fn save_current_video_frame(&mut self, cx: &mut Context<Self>) {
        let Some((asset, frame)) = self.current_video_frame(cx) else {
            return;
        };
        let position = self.video_position_seconds;
        let result = (|| -> anyhow::Result<Asset> {
            let bytes = std::fs::read(&frame)?;
            let name = format!("{} - {:.2}.jpg", asset.name, position);
            let Some(library) = self.library.as_mut() else {
                anyhow::bail!("library unavailable");
            };
            let mut captured = library.import_bytes(&name, &bytes)?;
            captured.url = asset.url.clone();
            captured.name = name;
            library.update_asset(&captured)?;
            Ok(captured)
        })();
        match result {
            Ok(captured) => {
                self.status = format!("Saved video frame to library · {}", captured.name);
                self.reload_assets(cx);
            }
            Err(error) => self.status = format!("Save video frame failed: {error:#}"),
        }
        cx.notify();
    }

    fn set_video_frame_thumbnail(&mut self, cx: &mut Context<Self>) {
        let Some((asset, frame)) = self.current_video_frame(cx) else {
            return;
        };
        if let Some(library) = self.library.as_mut() {
            match library.set_custom_thumbnail(&asset.id, &frame) {
                Ok(_) => {
                    self.status = format!("Video frame thumbnail set · {}", asset.name);
                    self.reload_assets(cx);
                }
                Err(error) => self.status = format!("Video frame thumbnail failed: {error:#}"),
            }
        }
        cx.notify();
    }

    fn reveal_selected_file(&mut self, cx: &mut Context<Self>) {
        let Some(asset) = self.selected().cloned() else {
            return;
        };
        if let Some(parent) = asset.managed_path.parent() {
            cx.open_with_system(parent);
            self.status = format!("Opened containing folder · {}", asset.name);
        } else {
            self.status = "Containing folder is unavailable".into();
        }
        cx.notify();
    }

    fn duplicate_selected(&mut self, cx: &mut Context<Self>) {
        let ids = self.selected_ids();
        if ids.is_empty() {
            return;
        }
        let mut duplicated = Vec::new();
        if let Some(library) = self.library.as_mut() {
            for id in ids {
                match library.duplicate_asset(&id) {
                    Ok(asset) => duplicated.push(asset),
                    Err(error) => self.status = format!("Duplicate failed: {error:#}"),
                }
            }
        }
        if !duplicated.is_empty() {
            self.status = format!("Duplicated {} assets", duplicated.len());
            self.reload_assets(cx);
        }
        cx.notify();
    }

    fn trash_or_restore(&mut self, cx: &mut Context<Self>) {
        let in_trash = self.selection == SidebarSelection::Trash;
        self.mutate_selected(cx, |asset| asset.trashed = !in_trash);
    }

    fn switch_library(&mut self, cx: &mut Context<Self>) {
        let receiver = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("Choose or create an Aerie library folder".into()),
        });
        cx.spawn(async move |this, cx| {
            let result = receiver.await;
            this.update(cx, |app, cx| {
                match result {
                    Ok(Ok(Some(paths))) => {
                        if let Some(path) = paths.first() {
                            match Library::open(path.clone()) {
                                Ok(library) => {
                                    let assets = library.assets().unwrap_or_default();
                                    let smart_folders = library.smart_folders().unwrap_or_default();
                                    let preferences = load_preferences(&library.root);
                                    let theme = preferences_interface_theme(&preferences);
                                    set_interface_theme(theme);
                                    apply_component_theme(theme.is_dark(), cx);
                                    if let Ok(mut root) = app.library_root.write() {
                                        *root = library.root.clone();
                                    }
                                    app.status =
                                        format!("Library switched · {}", library.root.display());
                                    let operation_history = load_operation_history(&library.root);
                                    app.quick_history = load_quick_history(&library.root);
                                    app.library = Some(library);
                                    app.ai_search_results.clear();
                                    app.ai_search_pending.clear();
                                    app.assets = assets;
                                    app.smart_folders = smart_folders;
                                    app.sort_mode =
                                        preferences.sort_mode.unwrap_or(SortMode::Newest);
                                    app.kind_filter =
                                        preferences.kind_filter.unwrap_or(KindFilter::All);
                                    app.minimum_rating = preferences.minimum_rating.unwrap_or(0);
                                    app.exact_rating = preferences.exact_rating;
                                    app.card_width = preferences.card_width.unwrap_or(176.0);
                                    app.layout_mode =
                                        preferences.layout_mode.unwrap_or(LayoutMode::Grid);
                                    app.show_sidebar = preferences.show_sidebar.unwrap_or(true);
                                    app.show_inspector = preferences.show_inspector.unwrap_or(true);
                                    app.show_card_names =
                                        preferences.show_card_names.unwrap_or(true);
                                    app.show_card_metadata =
                                        preferences.show_card_metadata.unwrap_or(true);
                                    app.include_subfolders =
                                        preferences.include_subfolders.unwrap_or(true);
                                    app.show_card_annotations =
                                        preferences.show_card_annotations.unwrap_or(true);
                                    app.show_preview_navigator =
                                        preferences.show_preview_navigator.unwrap_or(true);
                                    app.last_folder = preferences.last_folder.clone();
                                    app.selected_color = preferences.selected_color.clone();
                                    app.color_accuracy =
                                        preferences.color_accuracy.unwrap_or(20.0).clamp(5.0, 40.0);
                                    app.selection = preferences
                                        .selection
                                        .clone()
                                        .unwrap_or(SidebarSelection::All);
                                    app.filter_panel_open =
                                        preferences.filter_panel_open.unwrap_or(false);
                                    app.shape_filter =
                                        preferences.shape_filter.unwrap_or(ShapeFilter::Any);
                                    app.shape_filter_exclude =
                                        preferences.shape_filter_exclude.unwrap_or(false);
                                    app.annotation_filter = preferences
                                        .annotation_filter
                                        .unwrap_or(AnnotationFilter::Any);
                                    app.font_filter =
                                        preferences.font_filter.unwrap_or(FontFilter::Any);
                                    app.annotation_filter_exclude =
                                        preferences.annotation_filter_exclude.unwrap_or(false);
                                    app.advanced_filter_exclude =
                                        preferences.advanced_filter_exclude.unwrap_or(false);
                                    app.duration_filter =
                                        preferences.duration_filter.clone().unwrap_or_default();
                                    app.size_filter =
                                        preferences.size_filter.clone().unwrap_or_default();
                                    app.bpm_filter =
                                        preferences.bpm_filter.clone().unwrap_or_default();
                                    app.camera_filter =
                                        preferences.camera_filter.clone().unwrap_or_default();
                                    app.selected_cameras =
                                        preferences.selected_cameras.clone().unwrap_or_default();
                                    app.note_filter =
                                        preferences.note_filter.clone().unwrap_or_default();
                                    app.url_filter =
                                        preferences.url_filter.clone().unwrap_or_default();
                                    app.width_filter =
                                        preferences.width_filter.clone().unwrap_or_default();
                                    app.height_filter =
                                        preferences.height_filter.clone().unwrap_or_default();
                                    app.imported_date_filter = preferences
                                        .imported_date_filter
                                        .clone()
                                        .unwrap_or_default();
                                    app.modified_date_filter = preferences
                                        .modified_date_filter
                                        .clone()
                                        .unwrap_or_default();
                                    app.preview_grayscale =
                                        preferences.preview_grayscale.unwrap_or(false);
                                    app.preview_grayscale_images.borrow_mut().clear();
                                    app.preview_grayscale_pending.borrow_mut().clear();
                                    app.pending_preferences_sync = Some(preferences.clone());
                                    app.operation_undo = operation_history.undo;
                                    app.operation_redo = operation_history.redo;
                                    app.selected_asset = None;
                                    app.selected_assets.clear();
                                }
                                Err(error) => {
                                    app.status = format!("Library switch failed: {error:#}")
                                }
                            }
                        }
                    }
                    Ok(Ok(None)) => app.status = "Library switch cancelled".into(),
                    Ok(Err(error)) => app.status = format!("Library picker error: {error:#}"),
                    Err(error) => app.status = format!("Library picker closed: {error:#}"),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn resolve_duplicates(&mut self, keep_newest: bool, cx: &mut Context<Self>) {
        let groups = if self.duplicate_scan_similar {
            self.similar_duplicate_groups()
                .into_iter()
                .map(|group| {
                    group
                        .into_iter()
                        .filter_map(|id| self.assets.iter().position(|asset| asset.id == id))
                        .collect::<Vec<_>>()
                })
                .collect::<Vec<_>>()
        } else {
            let mut exact_groups: HashMap<String, Vec<usize>> = HashMap::new();
            for (index, asset) in self.assets.iter().enumerate() {
                if !asset.trashed {
                    exact_groups
                        .entry(asset.sha256.clone())
                        .or_default()
                        .push(index);
                }
            }
            exact_groups.into_values().collect::<Vec<_>>()
        };
        let mut trash_indexes = Vec::new();
        for indexes in groups.iter().filter(|indexes| indexes.len() > 1) {
            let mut ordered = indexes.clone();
            ordered.sort_by_key(|index| self.assets[*index].imported_at);
            if keep_newest {
                ordered.pop();
            } else {
                ordered.remove(0);
            }
            trash_indexes.extend(ordered);
        }
        trash_indexes.sort_unstable();
        trash_indexes.dedup();
        let before = trash_indexes
            .iter()
            .map(|index| self.assets[*index].clone())
            .collect::<Vec<_>>();
        if !before.is_empty() {
            self.push_metadata_history(before);
        }
        let mut changed = Vec::new();
        for index in trash_indexes {
            let asset = &mut self.assets[index];
            asset.trashed = true;
            changed.push(asset.clone());
        }
        if let Some(library) = self.library.as_mut() {
            let mut failed = 0;
            for asset in &changed {
                if library.update_asset(asset).is_err() {
                    failed += 1;
                }
            }
            self.status = if failed == 0 {
                format!("Moved {} duplicate copies to trash", changed.len())
            } else {
                format!(
                    "Moved {} duplicates · {} failed",
                    changed.len() - failed,
                    failed
                )
            };
        }
        self.selected_assets.clear();
        self.selected_asset = None;
        cx.notify();
    }

    fn duplicate_resolution_bar(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.selection != SidebarSelection::Duplicates {
            return None;
        }
        let groups = if self.duplicate_scan_similar {
            self.similar_duplicate_groups().len()
        } else {
            let hashes = self.duplicate_hashes();
            let mut counts = HashMap::new();
            for asset in &self.assets {
                if !asset.trashed && hashes.contains(&asset.sha256) {
                    *counts.entry(asset.sha256.clone()).or_insert(0usize) += 1;
                }
            }
            counts.values().filter(|count| **count > 1).count()
        };
        let scan_mode = if self.duplicate_scan_similar {
            "perceptual similar"
        } else {
            "exact file"
        };
        Some(
            h_flex()
                .mx_5()
                .mb_2()
                .p_3()
                .rounded_lg()
                .bg(rgb(th(0xfff6df, 0x5a4720)))
                .border_1()
                .border_color(rgb(th(0xead28f, 0x6c5520)))
                .items_center()
                .justify_between()
                .child(
                    v_flex()
                        .gap_1()
                        .child(
                            div()
                                .text_sm()
                                .font_weight(FontWeight::SEMIBOLD)
                                .child("Duplicate scan"),
                        )
                        .child(div().text_xs().text_color(rgb(0x766238)).child(format!(
                            "{groups} {scan_mode} duplicate groups · choose which copies to keep"
                        ))),
                )
                .child(
                    h_flex()
                        .gap_2()
                        .child(
                            Button::new("toggle-duplicate-scan-mode")
                                .outline()
                                .xsmall()
                                .label(if self.duplicate_scan_similar {
                                    "Similar scan"
                                } else {
                                    "Exact scan"
                                })
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.duplicate_scan_similar = !this.duplicate_scan_similar;
                                    if this.duplicate_scan_similar
                                        && let Some(library) = this.library.as_mut()
                                    {
                                        library.ensure_perceptual_hashes(&this.assets);
                                    }
                                    this.status = if this.duplicate_scan_similar {
                                        "Perceptual similar-image duplicate scan".into()
                                    } else {
                                        "Exact file duplicate scan".into()
                                    };
                                    cx.notify();
                                })),
                        )
                        .child(
                            Button::new("keep-newest-duplicates")
                                .outline()
                                .xsmall()
                                .label("Keep newest")
                                .on_click(
                                    cx.listener(|this, _, _, cx| this.resolve_duplicates(true, cx)),
                                ),
                        )
                        .child(
                            Button::new("keep-oldest-duplicates")
                                .outline()
                                .xsmall()
                                .label("Keep oldest")
                                .on_click(
                                    cx.listener(|this, _, _, cx| {
                                        this.resolve_duplicates(false, cx)
                                    }),
                                ),
                        ),
                )
                .into_any_element(),
        )
    }

    fn convert_selected_images(&mut self, cx: &mut Context<Self>) {
        let ids = self.selected_ids();
        let Some(library) = self.library.as_mut() else {
            return;
        };
        let mut converted = 0;
        let mut changed_ids = Vec::new();
        let mut errors = Vec::new();
        for id in ids {
            match library.convert_image(&id, "webp") {
                Ok(_) => {
                    converted += 1;
                    changed_ids.push(id);
                }
                Err(error) => errors.push(format!("{error:#}")),
            }
        }
        self.record_image_edit(changed_ids);
        self.status = if errors.is_empty() {
            format!("Converted {converted} image(s) to WebP")
        } else {
            format!("Converted {converted}; {} failed", errors.len())
        };
        self.reload_assets(cx);
        cx.notify();
    }

    fn transform_selected_images(&mut self, operation: &'static str, cx: &mut Context<Self>) {
        let ids = self.selected_ids();
        let Some(library) = self.library.as_mut() else {
            return;
        };
        let mut changed = 0;
        let mut changed_ids = Vec::new();
        let mut failed = 0;
        for id in ids {
            match library.transform_image(&id, operation) {
                Ok(_) => {
                    changed += 1;
                    changed_ids.push(id);
                }
                Err(_) => failed += 1,
            }
        }
        self.record_image_edit(changed_ids);
        self.status = if failed == 0 {
            format!("Transformed {changed} image(s)")
        } else {
            format!("Transformed {changed}; {failed} failed")
        };
        self.reload_assets(cx);
        cx.notify();
    }

    fn crop_selected_images_center(
        &mut self,
        aspect_width: u32,
        aspect_height: u32,
        cx: &mut Context<Self>,
    ) {
        let ids = self.selected_ids();
        let Some(library) = self.library.as_mut() else {
            return;
        };
        let mut changed = 0;
        let mut changed_ids = Vec::new();
        let mut failed = 0;
        for id in ids {
            match library.crop_image_center(&id, aspect_width, aspect_height) {
                Ok(_) => {
                    changed += 1;
                    changed_ids.push(id);
                }
                Err(_) => failed += 1,
            }
        }
        self.record_image_edit(changed_ids);
        self.status = if failed == 0 {
            format!("Center-cropped {changed} image(s) to {aspect_width}:{aspect_height}")
        } else {
            format!("Center-cropped {changed}; {failed} failed")
        };
        self.reload_assets(cx);
        cx.notify();
    }

    fn record_image_edit(&mut self, ids: Vec<String>) {
        if !ids.is_empty() {
            self.operation_undo
                .push(OperationHistoryEntry::ImageEdit(ids));
            self.operation_redo.clear();
            self.persist_operation_history();
        }
    }

    fn replace_assets_from_snapshot(&mut self, snapshot: &[Asset]) -> Vec<Asset> {
        let mut current = Vec::new();
        for before in snapshot {
            if let Some(index) = self.assets.iter().position(|asset| asset.id == before.id) {
                current.push(self.assets[index].clone());
                self.assets[index] = before.clone();
            }
        }
        if let Some(library) = self.library.as_mut() {
            for asset in snapshot {
                let _ = library.update_asset(asset);
            }
        }
        current
    }

    fn undo_selected_image_edit(&mut self, cx: &mut Context<Self>) {
        if let Some(entry) = self.operation_undo.pop() {
            match entry {
                OperationHistoryEntry::Metadata(snapshot) => {
                    let current = self.replace_assets_from_snapshot(&snapshot);
                    if !current.is_empty() {
                        self.operation_redo
                            .push(OperationHistoryEntry::Metadata(current));
                    }
                    self.status = format!("Undid metadata edit · {} assets", snapshot.len());
                    self.reload_assets(cx);
                }
                OperationHistoryEntry::ImageEdit(ids) => {
                    let mut undone = Vec::new();
                    if let Some(library) = self.library.as_mut() {
                        for id in &ids {
                            if library.undo_image_edit(id).is_ok() {
                                undone.push(id.clone());
                            }
                        }
                    }
                    if undone.is_empty() {
                        self.status = "Undo unavailable for image edit".into();
                    } else {
                        self.operation_redo
                            .push(OperationHistoryEntry::ImageEdit(undone.clone()));
                        self.status = format!("Undid image edit · {} assets", undone.len());
                        self.reload_assets(cx);
                    }
                }
                OperationHistoryEntry::SmartFolders(snapshot) => {
                    let current = self.replace_smart_folders_from_snapshot(&snapshot);
                    self.operation_redo
                        .push(OperationHistoryEntry::SmartFolders(current));
                    self.status = "Undid smart folder edit".into();
                    self.reload_assets(cx);
                }
                OperationHistoryEntry::Catalog(snapshot) => {
                    let current = self.replace_catalog_from_snapshot(&snapshot);
                    self.operation_redo
                        .push(OperationHistoryEntry::Catalog(current));
                    self.status = "Undid catalog edit".into();
                    self.reload_assets(cx);
                }
            }
            self.persist_operation_history();
            cx.notify();
            return;
        }

        let Some(asset) = self.selected().cloned() else {
            return;
        };
        if !asset.is_image() {
            return;
        }
        let Some(library) = self.library.as_mut() else {
            return;
        };
        match library.undo_image_edit(&asset.id) {
            Ok(_) => {
                self.status = format!("Undid image edit · {}", asset.name);
                self.reload_assets(cx);
            }
            Err(error) => self.status = format!("Undo unavailable: {error:#}"),
        }
        cx.notify();
    }

    fn redo_selected_image_edit(&mut self, cx: &mut Context<Self>) {
        if let Some(entry) = self.operation_redo.pop() {
            match entry {
                OperationHistoryEntry::Metadata(snapshot) => {
                    let current = self.replace_assets_from_snapshot(&snapshot);
                    if !current.is_empty() {
                        self.operation_undo
                            .push(OperationHistoryEntry::Metadata(current));
                    }
                    self.status = format!("Redid metadata edit · {} assets", snapshot.len());
                    self.reload_assets(cx);
                }
                OperationHistoryEntry::ImageEdit(ids) => {
                    let mut redone = Vec::new();
                    if let Some(library) = self.library.as_mut() {
                        for id in &ids {
                            if library.redo_image_edit(id).is_ok() {
                                redone.push(id.clone());
                            }
                        }
                    }
                    if redone.is_empty() {
                        self.status = "Redo unavailable for image edit".into();
                    } else {
                        self.operation_undo
                            .push(OperationHistoryEntry::ImageEdit(redone.clone()));
                        self.status = format!("Redid image edit · {} assets", redone.len());
                        self.reload_assets(cx);
                    }
                }
                OperationHistoryEntry::SmartFolders(snapshot) => {
                    let current = self.replace_smart_folders_from_snapshot(&snapshot);
                    self.operation_undo
                        .push(OperationHistoryEntry::SmartFolders(current));
                    self.status = "Redid smart folder edit".into();
                    self.reload_assets(cx);
                }
                OperationHistoryEntry::Catalog(snapshot) => {
                    let current = self.replace_catalog_from_snapshot(&snapshot);
                    self.operation_undo
                        .push(OperationHistoryEntry::Catalog(current));
                    self.status = "Redid catalog edit".into();
                    self.reload_assets(cx);
                }
            }
            self.persist_operation_history();
            cx.notify();
            return;
        }

        let Some(asset) = self.selected().cloned() else {
            return;
        };
        if !asset.is_image() {
            return;
        }
        let Some(library) = self.library.as_mut() else {
            return;
        };
        match library.redo_image_edit(&asset.id) {
            Ok(_) => {
                self.status = format!("Redid image edit · {}", asset.name);
                self.reload_assets(cx);
            }
            Err(error) => self.status = format!("Redo unavailable: {error:#}"),
        }
        cx.notify();
    }

    fn toggle_font_activation(&mut self, cx: &mut Context<Self>) {
        let Some(asset) = self.selected().cloned() else {
            return;
        };
        if !asset.is_font() {
            return;
        }
        let Some(home) = dirs::home_dir() else {
            self.status = "No home directory for font activation".into();
            cx.notify();
            return;
        };
        let directory = home.join(".local/share/fonts/aerie");
        let target = directory.join(format!("{}.{}", asset.id, asset.extension));
        let result = if target.exists() {
            std::fs::remove_file(&target)
                .map(|_| false)
                .map_err(anyhow::Error::from)
        } else {
            std::fs::create_dir_all(&directory)
                .and_then(|_| std::fs::copy(&asset.managed_path, &target).map(|_| ()))
                .map(|_| true)
                .map_err(anyhow::Error::from)
        };
        match result {
            Ok(active) => {
                let _ = Command::new("fc-cache")
                    .arg("-f")
                    .arg(&directory)
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .status();
                self.status = if active {
                    format!("Font activated · {}", asset.name)
                } else {
                    format!("Font deactivated · {}", asset.name)
                };
            }
            Err(error) => self.status = format!("Font activation failed: {error:#}"),
        }
        cx.notify();
    }

    fn spawn_video_decoder(
        &mut self,
        source: &std::path::Path,
        directory: &std::path::Path,
        fps: f64,
        offset: f64,
    ) -> anyhow::Result<()> {
        if let Some(mut child) = self.playback_process.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
        let _ = std::fs::remove_dir_all(directory);
        std::fs::create_dir_all(directory)?;
        let mut command = Command::new("ffmpeg");
        command.args(["-y", "-v", "error"]);
        if offset > 0.05 {
            command.arg("-ss").arg(format!("{offset:.3}"));
        }
        command
            .arg("-i")
            .arg(source)
            .args([
                "-vf",
                &format!("fps={fps:.3},scale=854:-2"),
                "-frames:v",
                "1200",
            ])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        self.video_decode_generation += 1;
        let generation = self.video_decode_generation;
        command.arg(directory.join(format!("stream-{generation:04}-frame-%04d.jpg")));
        self.playback_process = Some(command.spawn()?);
        self.video_stream_offset = offset;
        self.video_decoder_complete = false;
        self.video_frames.clear();
        self.video_frame_index = 0;
        Ok(())
    }

    fn restart_video_stream_if_needed(&mut self, position: f64) {
        if self.video_decoder_complete {
            return;
        }
        let Some(asset_id) = self.playback_asset.clone() else {
            return;
        };
        let Some(asset) = self
            .assets
            .iter()
            .find(|asset| asset.id == asset_id)
            .cloned()
        else {
            return;
        };
        let Some(directory) = self.video_directory.clone() else {
            return;
        };
        if let Err(error) = self.spawn_video_decoder(
            &asset.managed_path,
            &directory,
            self.video_fps,
            position.max(0.0),
        ) {
            self.status = format!("Video seek failed: {error:#}");
        }
    }

    fn toggle_playback(&mut self, cx: &mut Context<Self>) {
        let Some(asset) = self.selected().cloned() else {
            return;
        };
        if asset.is_audio() {
            if self.playback_asset.as_deref() != Some(asset.id.as_str()) {
                self.stop_playback();
            }
            if let Some(sink) = &self.audio_sink {
                if sink.is_paused() {
                    sink.play();
                    self.status = format!("Playing · {}", asset.name);
                } else {
                    sink.pause();
                    self.status = format!("Paused · {}", asset.name);
                }
                cx.notify();
                return;
            }
            let result = (|| -> anyhow::Result<(rodio::OutputStream, rodio::Sink)> {
                let stream = rodio::OutputStreamBuilder::open_default_stream()?;
                let sink = rodio::Sink::connect_new(stream.mixer());
                sink.set_volume(self.playback_volume);
                sink.set_speed(self.playback_speed);
                let file = std::fs::File::open(&asset.managed_path)?;
                sink.append(rodio::Decoder::try_from(file)?);
                sink.play();
                Ok((stream, sink))
            })();
            match result {
                Ok((stream, sink)) => {
                    self.audio_stream = Some(stream);
                    self.audio_sink = Some(sink);
                    self.playback_asset = Some(asset.id.clone());
                    self.status = format!("Playing embedded audio · {}", asset.name);
                }
                Err(error) => self.status = format!("Audio playback failed: {error:#}"),
            }
            cx.notify();
            return;
        }
        if !asset.is_video() {
            return;
        }
        if self.playback_asset.as_deref() == Some(asset.id.as_str())
            && !self.video_frames.is_empty()
        {
            self.video_playing = !self.video_playing;
            if self.video_playing {
                if self.video_frame_index + 1 >= self.video_frames.len()
                    && self
                        .selected()
                        .and_then(|asset| asset.duration_seconds)
                        .is_some_and(|duration| self.video_position_seconds >= duration - 0.1)
                {
                    self.video_frame_index = 0;
                    self.video_position_seconds = 0.0;
                    if let Some(sink) = &self.audio_sink {
                        let _ = sink.try_seek(std::time::Duration::ZERO);
                    }
                    if !self.video_decoder_complete {
                        self.restart_video_stream_if_needed(0.0);
                    }
                } else if !self.video_decoder_complete && self.playback_process.is_none() {
                    let position = self.video_position_seconds;
                    self.restart_video_stream_if_needed(position);
                }
            } else if let Some(mut child) = self.playback_process.take() {
                let _ = child.kill();
                let _ = child.wait();
            }
            if let Some(sink) = &self.audio_sink {
                if self.video_playing {
                    sink.play();
                } else {
                    sink.pause();
                }
            }
            self.status = if self.video_playing {
                format!("Playing embedded video · {}", asset.name)
            } else {
                format!("Paused · {}", asset.name)
            };
            cx.notify();
            return;
        }
        if self.video_preparing.as_deref() == Some(asset.id.as_str()) {
            self.status = format!("Preparing video · {}", asset.name);
            cx.notify();
            return;
        }
        self.stop_playback();
        let Some(root) = self.library.as_ref().map(|library| library.root.clone()) else {
            return;
        };
        let source = asset.managed_path.clone();
        let asset_id = asset.id.clone();
        let asset_name = asset.name.clone();
        let duration = asset.duration_seconds.unwrap_or(0.0);
        let fps = if duration > 100.0 {
            1200.0 / duration
        } else {
            12.0
        };
        let directory = root
            .join("thumbnails")
            .join("video-stream-v3")
            .join(&asset_id);
        let cached_frames = scan_video_frames(&directory);
        let cached_complete = directory.join("complete").is_file() && !cached_frames.is_empty();
        self.video_directory = Some(directory.clone());
        self.video_fps = fps;
        self.video_stream_offset = 0.0;
        self.video_decoder_complete = cached_complete;
        self.video_frames = cached_frames;
        self.video_frame_index = 0;
        self.video_position_seconds = 0.0;
        self.video_playing = true;
        if cached_complete {
            self.video_preparing = None;
        } else {
            self.video_preparing = Some(asset_id.clone());
            if let Err(error) = self.spawn_video_decoder(&source, &directory, fps, 0.0) {
                self.status = format!("Video playback failed: {error:#}");
                self.video_preparing = None;
                cx.notify();
                return;
            }
        }
        if let Ok(stream) = rodio::OutputStreamBuilder::open_default_stream()
            && let Ok(file) = std::fs::File::open(&source)
            && let Ok(decoder) = rodio::Decoder::try_from(file)
        {
            let sink = rodio::Sink::connect_new(stream.mixer());
            sink.set_volume(self.playback_volume);
            sink.set_speed(self.playback_speed);
            sink.append(decoder);
            sink.play();
            self.audio_sink = Some(sink);
            self.audio_stream = Some(stream);
        }
        self.playback_asset = Some(asset_id);
        self.status = if cached_complete {
            format!("Playing embedded video · {asset_name}")
        } else {
            format!("Streaming embedded video · {asset_name}")
        };
        cx.notify();
    }

    fn seek_audio(&mut self, seconds: f64, cx: &mut Context<Self>) {
        let Some(sink) = &self.audio_sink else {
            return;
        };
        let current = sink.get_pos().as_secs_f64();
        let target = (current + seconds).max(0.0);
        if let Some(duration) = self
            .selected()
            .and_then(|asset| asset.duration_seconds)
            .filter(|_| self.playback_asset.as_deref() == self.selected_asset.as_deref())
        {
            let _ = sink.try_seek(std::time::Duration::from_secs_f64(target.min(duration)));
        } else {
            let _ = sink.try_seek(std::time::Duration::from_secs_f64(target));
        }
        cx.notify();
    }

    fn seek_playback_position(&mut self, seconds: f64, cx: &mut Context<Self>) {
        let Some(asset) = self.selected().cloned() else {
            return;
        };
        if self.playback_asset.as_deref() != Some(asset.id.as_str()) {
            if asset.is_video() {
                self.pending_video_seek = Some(seconds.max(0.0));
            }
            self.toggle_playback(cx);
        }
        let Some(duration) = asset.duration_seconds.filter(|duration| *duration > 0.0) else {
            return;
        };
        let fraction = (seconds / duration).clamp(0.0, 1.0);
        if asset.is_video() {
            self.seek_video_fraction(fraction, cx);
        } else if asset.is_audio() {
            self.seek_audio_fraction(fraction, cx);
        }
    }

    fn seek_video_fraction(&mut self, fraction: f64, cx: &mut Context<Self>) {
        if self.video_frames.len() < 2 {
            return;
        }
        let Some(duration) = self
            .selected()
            .and_then(|asset| asset.duration_seconds)
            .filter(|duration| *duration > 0.0)
        else {
            return;
        };
        let position = duration * fraction.clamp(0.0, 1.0);
        self.video_position_seconds = position;
        let last = self.video_frames.len() - 1;
        let stream_position = (position - self.video_stream_offset).max(0.0);
        self.video_frame_index = (stream_position * self.video_fps)
            .floor()
            .clamp(0.0, last as f64) as usize;
        if let Some(sink) = &self.audio_sink {
            let _ = sink.try_seek(std::time::Duration::from_secs_f64(position));
        }
        self.restart_video_stream_if_needed(position);
        cx.notify();
    }

    fn seek_video(&mut self, seconds: f64, cx: &mut Context<Self>) {
        if self.video_frames.len() < 2 {
            return;
        }
        let Some(duration) = self
            .selected()
            .and_then(|asset| asset.duration_seconds)
            .filter(|duration| *duration > 0.0)
        else {
            return;
        };
        let current = self
            .audio_sink
            .as_ref()
            .map(|sink| sink.get_pos().as_secs_f64())
            .unwrap_or(self.video_position_seconds);
        let position = (current + seconds).clamp(0.0, duration);
        self.video_position_seconds = position;
        let last = self.video_frames.len() - 1;
        let stream_position = (position - self.video_stream_offset).max(0.0);
        self.video_frame_index = (stream_position * self.video_fps)
            .floor()
            .clamp(0.0, last as f64) as usize;
        if let Some(sink) = &self.audio_sink {
            let _ = sink.try_seek(std::time::Duration::from_secs_f64(position));
        }
        self.restart_video_stream_if_needed(position);
        cx.notify();
    }

    fn seek_audio_fraction(&mut self, fraction: f64, cx: &mut Context<Self>) {
        let Some(sink) = &self.audio_sink else {
            return;
        };
        let Some(duration) = self
            .selected()
            .and_then(|asset| asset.duration_seconds)
            .filter(|_| self.playback_asset.as_deref() == self.selected_asset.as_deref())
        else {
            return;
        };
        let _ = sink.try_seek(std::time::Duration::from_secs_f64(
            duration * fraction.clamp(0.0, 1.0),
        ));
        cx.notify();
    }

    fn cycle_playback_speed(&mut self, cx: &mut Context<Self>) {
        let speeds = [0.5, 1.0, 1.5, 2.0];
        let index = speeds
            .iter()
            .position(|speed| (*speed - self.playback_speed).abs() < 0.01)
            .unwrap_or(1);
        self.playback_speed = speeds[(index + 1) % speeds.len()];
        if let Some(sink) = &self.audio_sink {
            sink.set_speed(self.playback_speed);
        }
        self.status = format!("Playback speed · {}×", self.playback_speed);
        self.save_preferences();
        cx.notify();
    }

    fn adjust_playback_speed(&mut self, delta: f32, cx: &mut Context<Self>) {
        self.playback_speed = (self.playback_speed + delta).clamp(0.25, 4.0);
        if let Some(sink) = &self.audio_sink {
            sink.set_speed(self.playback_speed);
        }
        self.status = format!("Playback speed · {:.2}×", self.playback_speed);
        self.save_preferences();
        cx.notify();
    }

    fn step_video_frames(&mut self, frames: isize, cx: &mut Context<Self>) {
        let Some(asset) = self.selected().cloned() else {
            return;
        };
        if matches!(asset.extension.as_str(), "gif" | "webp") {
            let mut state = self.gif_preview_state.borrow_mut();
            if state.asset_id.as_deref() != Some(asset.id.as_str()) || state.frames.is_empty() {
                return;
            }
            state.playing = false;
            let last = state.frames.len().saturating_sub(1) as isize;
            let index = (state.index as isize + frames).clamp(0, last) as usize;
            state.index = index;
            state.elapsed_ms = 0.0;
            self.status = format!("Animation frame {} · {}", index + 1, asset.name);
            drop(state);
            cx.notify();
            return;
        }
        if !asset.is_video() || self.playback_asset.as_deref() != Some(asset.id.as_str()) {
            return;
        }
        if self.video_frames.is_empty() {
            return;
        }
        self.video_playing = false;
        if let Some(sink) = &self.audio_sink {
            sink.pause();
        }
        let last = self.video_frames.len().saturating_sub(1) as isize;
        let index = (self.video_frame_index as isize + frames).clamp(0, last) as usize;
        self.video_frame_index = index;
        self.video_position_seconds =
            self.video_stream_offset + index as f64 / self.video_fps.max(1.0);
        if let Some(sink) = &self.audio_sink {
            let _ = sink.try_seek(std::time::Duration::from_secs_f64(
                self.video_position_seconds.max(0.0),
            ));
        }
        self.status = format!("Video frame {} · {}", index + 1, asset.name);
        cx.notify();
    }

    fn adjust_audio_volume(&mut self, delta: f32, cx: &mut Context<Self>) {
        let volume = (self.playback_volume + delta).clamp(0.0, 1.5);
        if let Some(sink) = &self.audio_sink {
            sink.set_volume(volume);
        }
        self.playback_volume = volume;
        self.status = format!("Playback volume · {:.0}%", volume * 100.0);
        self.save_preferences();
        cx.notify();
    }

    fn stop_playback(&mut self) {
        if let Some(mut child) = self.playback_process.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
        if let Some(sink) = self.audio_sink.take() {
            sink.stop();
        }
        self.audio_stream = None;
        self.playback_asset = None;
        self.video_frames.clear();
        self.video_frame_index = 0;
        self.video_position_seconds = 0.0;
        self.video_playing = false;
        self.video_preparing = None;
        self.pending_video_seek = None;
        self.video_directory = None;
        self.video_fps = 12.0;
        self.video_stream_offset = 0.0;
        self.video_decoder_complete = false;
        self.video_decode_generation = 0;
    }

    fn playback_position_seconds(&self, asset: &Asset) -> Option<f64> {
        if self.playback_asset.as_deref() != Some(asset.id.as_str()) {
            return None;
        }
        if asset.is_audio() {
            return self
                .audio_sink
                .as_ref()
                .map(|sink| sink.get_pos().as_secs_f64());
        }
        if asset.is_video() {
            return Some(self.video_position_seconds);
        }
        None
    }

    fn add_comment(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.comment_input.read(cx).value().trim().to_string();
        let Some(asset) = self.selected().cloned() else {
            return;
        };
        if text.is_empty() {
            return;
        }
        let playback_position = self.playback_position_seconds(&asset);
        if let Some(library) = self.library.as_mut() {
            let result = if let Some(comment_id) = self.editing_comment.clone() {
                library.update_comment(&comment_id, &text).map(|_| ())
            } else {
                library.add_comment(&asset.id, &text).and_then(|comment| {
                    if let Some(position) = playback_position {
                        let mut timed = comment;
                        timed.duration = Some(position);
                        library.save_comment(&timed)?;
                    }
                    Ok(())
                })
            };
            match result {
                Ok(()) => {
                    self.status = if self.editing_comment.is_some() {
                        "Comment updated".into()
                    } else {
                        "Comment added".into()
                    };
                    self.editing_comment = None;
                    self.comment_input
                        .update(cx, |input, cx| input.set_value("", window, cx));
                }
                Err(error) => self.status = format!("Comment failed: {error:#}"),
            }
        }
        cx.notify();
    }

    fn edit_comment(
        &mut self,
        id: String,
        text: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.editing_comment = Some(id);
        self.comment_input
            .update(cx, |input, cx| input.set_value(text, window, cx));
        cx.notify();
    }

    fn remove_comment(&mut self, id: String, cx: &mut Context<Self>) {
        if let Some(library) = self.library.as_mut() {
            match library.remove_comment(&id) {
                Ok(()) => {
                    if self.editing_comment.as_ref() == Some(&id) {
                        self.editing_comment = None;
                    }
                    self.status = "Comment removed".into();
                }
                Err(error) => self.status = format!("Comment remove failed: {error:#}"),
            }
        }
        cx.notify();
    }

    fn set_library_icon(&mut self, cx: &mut Context<Self>) {
        let Some(root) = self.library.as_ref().map(|library| library.root.clone()) else {
            return;
        };
        let receiver = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Choose a library icon image".into()),
        });
        cx.spawn(async move |this, cx| {
            let result = receiver.await;
            this.update(cx, |app, cx| {
                match result {
                    Ok(Ok(Some(paths))) => {
                        if let Some(path) = paths.first() {
                            let outcome = image::open(path).and_then(|image| {
                                image.thumbnail(512, 512).save(root.join("icon.png"))
                            });
                            app.status = match outcome {
                                Ok(()) => "Library icon updated".into(),
                                Err(error) => format!("Library icon failed: {error:#}"),
                            };
                        }
                    }
                    Ok(Ok(None)) => app.status = "Library icon selection cancelled".into(),
                    Ok(Err(error)) => app.status = format!("File picker error: {error:#}"),
                    Err(error) => app.status = format!("File picker channel closed: {error:#}"),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn cycle_cache_budget(&mut self, cx: &mut Context<Self>) {
        self.cache_budget_mb = match self.cache_budget_mb {
            0..=256 => 1024,
            257..=1024 => 4096,
            _ => 256,
        };
        self.save_preferences();
        if let Some(library) = self.library.as_ref() {
            let reclaimed = aerie::library::enforce_cache_budget(
                &library.root,
                self.cache_budget_mb.saturating_mul(1024 * 1024),
            );
            self.status = format!(
                "Generated cache budget · {} MiB · reclaimed {} MiB",
                self.cache_budget_mb,
                reclaimed / (1024 * 1024)
            );
        }
        cx.notify();
    }

    fn enable_ai_model_download(&mut self, cx: &mut Context<Self>) {
        if aerie::neural::neural_cache_ready() {
            self.status = "Local CLIP model cache is already available · no download needed".into();
            cx.notify();
            return;
        }
        match aerie::neural::grant_neural_download_consent() {
            Ok(()) => {
                self.status = "AI model download consented · downloading local OpenAI CLIP ViT-B/32 text+vision ONNX models (~580 MB, MIT license, Qdrant FastEmbed Hugging Face source)…".into();
                let task =
                    cx.background_spawn(async move { aerie::neural::prewarm_neural_models() });
                cx.spawn(async move |this, cx| {
                    let ready = task.await;
                    this.update(cx, |app, cx| {
                        app.status = if ready {
                            "Local CLIP models ready · neural AI search runs offline".into()
                        } else {
                            "CLIP download failed or incomplete · deterministic offline mock remains active".into()
                        };
                        cx.notify();
                    }).ok();
                }).detach();
            }
            Err(error) => self.status = format!("AI consent could not be saved: {error:#}"),
        }
        cx.notify();
    }

    fn copy_api_pairing_code(&mut self, cx: &mut Context<Self>) {
        if let Some(code) = api::pairing_code() {
            cx.write_to_clipboard(gpui::ClipboardItem::new_string(code));
            self.status =
                "API pairing code copied · paste it in the Aerie browser extension".into();
        } else {
            self.status = "API pairing code is unavailable until the local API starts".into();
        }
        cx.notify();
    }

    fn toggle_local_api(&mut self, cx: &mut Context<Self>) {
        let enabled = !self.local_api_enabled;
        if api::set_local_api_enabled(enabled) {
            self.local_api_enabled = enabled;
            self.save_preferences();
            self.status = if enabled {
                "Local API enabled · extension and plugin access use installation-bound tokens"
                    .into()
            } else {
                "Local API disabled · only minimal health and isolated plugin shell remain".into()
            };
        } else {
            self.status = "Local API security state is unavailable".into();
        }
        cx.notify();
    }

    fn backup_library(&mut self, cx: &mut Context<Self>) {
        let Some(root) = self.library.as_ref().map(|library| library.root.clone()) else {
            self.status = "Library is not available".into();
            cx.notify();
            return;
        };
        let receiver = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("Choose backup destination".into()),
        });
        cx.spawn(async move |this, cx| {
            let result = receiver.await;
            this.update(cx, |app, cx| {
                match result {
                    Ok(Ok(Some(paths))) => {
                        if let Some(parent) = paths.first().cloned() {
                            app.status = "Backing up library…".into();
                            cx.notify();
                            let task = cx.background_spawn(async move {
                                let name = root
                                    .file_name()
                                    .and_then(|name| name.to_str())
                                    .unwrap_or("library.aerielib");
                                let stamp = chrono::Utc::now().format("%Y%m%d-%H%M%S");
                                let target = parent.join(format!(
                                    "{}-{stamp}",
                                    name.trim_end_matches(".aerielib")
                                ));
                                let library = Library::open(root.clone())?;
                                library.backup_to(&target)?;
                                anyhow::Ok(target)
                            });
                            cx.spawn(async move |this, cx| {
                                let result = task.await;
                                this.update(cx, |app, cx| {
                                    app.status = match result {
                                        Ok(target) => {
                                            format!("Library backup created · {}", target.display())
                                        }
                                        Err(error) => format!("Backup failed: {error:#}"),
                                    };
                                    cx.notify();
                                })
                                .ok();
                            })
                            .detach();
                        }
                    }
                    Ok(Ok(None)) => app.status = "Backup cancelled".into(),
                    Ok(Err(error)) => app.status = format!("Backup picker error: {error:#}"),
                    Err(error) => app.status = format!("Backup picker closed: {error:#}"),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn restore_library(&mut self, cx: &mut Context<Self>) {
        if let Some(backup) = self.pending_restore.take() {
            let Some(root) = self.library.as_ref().map(|library| library.root.clone()) else {
                self.status = "Library is not available".into();
                cx.notify();
                return;
            };
            self.library = None;
            self.status = format!(
                "Restoring backup {} · current library will be replaced",
                backup.display()
            );
            cx.notify();
            let task = cx.background_spawn(async move { Library::restore_backup(&backup, &root) });
            cx.spawn(async move |this, cx| {
                let result = task.await;
                this.update(cx, |app, cx| {
                    app.status = match result {
                        Ok(()) => "Library restored from verified backup".into(),
                        Err(error) => format!("Restore failed: {error:#}"),
                    };
                    app.reload_assets(cx);
                    cx.notify();
                })
                .ok();
            })
            .detach();
            return;
        }
        if self.library.is_none() {
            self.status = "Library is not available".into();
            cx.notify();
            return;
        }
        let receiver = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("Choose a verified Aerie backup".into()),
        });
        cx.spawn(async move |this, cx| {
            let result = receiver.await;
            this.update(cx, |app, cx| {
                match result {
                    Ok(Ok(Some(paths))) => {
                        if let Some(path) = paths.first().cloned() {
                            app.pending_restore = Some(path.clone());
                            app.status = format!(
                                "Destructive restore armed · click Confirm restore to replace this library with {}",
                                path.display()
                            );
                        }
                    }
                    Ok(Ok(None)) => app.status = "Restore cancelled".into(),
                    Ok(Err(error)) => app.status = format!("Restore picker error: {error:#}"),
                    Err(error) => app.status = format!("Restore picker closed: {error:#}"),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn export_selected(&mut self, cx: &mut Context<Self>) {
        let assets: Vec<Asset> = self
            .selected_ids()
            .into_iter()
            .filter_map(|id| self.assets.iter().find(|asset| asset.id == id).cloned())
            .collect();
        if assets.is_empty() {
            return;
        }
        let receiver = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("Choose export folder".into()),
        });
        cx.spawn(async move |this, cx| {
            let result = receiver.await;
            this.update(cx, |app, cx| {
                match result {
                    Ok(Ok(Some(paths))) => {
                        if let Some(destination) = paths.first() {
                            let mut exported = 0;
                            let mut failed = 0;
                            for asset in &assets {
                                let target = unique_export_path(destination, &asset.name);
                                match std::fs::copy(&asset.managed_path, target) {
                                    Ok(_) => exported += 1,
                                    Err(_) => failed += 1,
                                }
                            }
                            let mut csv = String::from(
                                "id,name,extension,mime,size_bytes,width,height,rating,tags,folders,notes,url,imported_at\n",
                            );
                            for asset in &assets {
                                csv.push_str(&format!(
                                    "{}\n",
                                    [
                                        asset.id.clone(),
                                        asset.name.clone(),
                                        asset.extension.clone(),
                                        asset.mime.clone(),
                                        asset.size_bytes.to_string(),
                                        asset.width.map(|v| v.to_string()).unwrap_or_default(),
                                        asset.height.map(|v| v.to_string()).unwrap_or_default(),
                                        asset.rating.to_string(),
                                        asset.tags.join("|"),
                                        asset.folders.join("|"),
                                        asset.notes.clone(),
                                        asset.url.clone(),
                                        asset.imported_at.to_rfc3339(),
                                    ]
                                    .iter()
                                    .map(|value| csv_escape(value))
                                    .collect::<Vec<_>>()
                                    .join(",")
                                ));
                            }
                            let metadata_written =
                                std::fs::write(destination.join("metadata.csv"), csv).is_ok();
                            let pack_written = app.library.as_ref().is_some_and(|library| {
                                library
                                    .export_eaglepack(
                                        &assets,
                                        &destination.join("selection.eaglepack"),
                                    )
                                    .is_ok()
                            });
                            let eagle_library_written = app.library.as_ref().is_some_and(|library| {
                                library
                                    .export_eagle_library(
                                        &assets,
                                        &destination.join("eagle-library"),
                                    )
                                    .is_ok()
                            });
                            app.status = if failed == 0 {
                                format!(
                                    "Exported {exported} assets{}{}{}",
                                    if metadata_written { " + metadata.csv" } else { "" },
                                    if pack_written { " + selection.eaglepack" } else { "" },
                                    if eagle_library_written { " + eagle-library" } else { "" }
                                )
                            } else {
                                format!("Exported {exported} assets · {failed} failed")
                            };
                        }
                    }
                    Ok(Ok(None)) => app.status = "Export cancelled".into(),
                    Ok(Err(error)) => app.status = format!("Export picker error: {error:#}"),
                    Err(error) => app.status = format!("Export picker closed: {error:#}"),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn remove_forever(&mut self, cx: &mut Context<Self>) {
        let ids = self.selected_ids();
        if ids.is_empty() {
            return;
        }
        if let Some(library) = self.library.as_mut() {
            let mut deleted = 0;
            let mut failed = 0;
            for id in &ids {
                if let Some(asset) = self.assets.iter().find(|asset| &asset.id == id).cloned() {
                    match library.remove_forever(&asset) {
                        Ok(()) => deleted += 1,
                        Err(_) => failed += 1,
                    }
                }
            }
            self.status = if failed == 0 {
                format!("Deleted · {deleted} assets")
            } else {
                format!("Deleted {deleted} assets · {failed} failed")
            };
            self.selected_asset = None;
            self.selected_assets.clear();
            self.reload_assets(cx);
        }
        cx.notify();
    }

    fn import_url(&mut self, cx: &mut Context<Self>) {
        let url = self.url_input.read(cx).value().trim().to_string();
        if url.is_empty() {
            return;
        }
        self.start_url_import(url, cx);
    }

    fn start_url_import(&mut self, url: String, cx: &mut Context<Self>) {
        let Some(root) = self.library.as_ref().map(|library| library.root.clone()) else {
            self.status = "Library is not available".into();
            cx.notify();
            return;
        };
        self.status = "Downloading URL…".into();
        cx.notify();
        let task = cx.background_spawn(async move {
            let mut library = Library::open(root)?;
            library.import_url(&url)
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            this.update(cx, |app, cx| match result {
                Ok(report) => {
                    app.status = if report.failed == 0 {
                        format!("Imported {} URL assets", report.imported)
                    } else {
                        format!(
                            "Imported {} URL assets · {} failed",
                            report.imported, report.failed
                        )
                    };
                    app.url_import_open = false;
                    app.reload_assets(cx);
                    if let Some(first) = report.assets.first() {
                        app.selected_assets.clear();
                        app.selected_asset = Some(first.id.clone());
                    }
                }
                Err(error) => {
                    app.status = format!("URL import failed: {error:#}");
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    fn create_smart_folder(&mut self, cx: &mut Context<Self>) {
        let name = self.smart_name_input.read(cx).value().trim().to_string();
        if name.is_empty() {
            self.status = "Smart folder needs a name".into();
            cx.notify();
            return;
        }
        let fields = smart_rule_fields();
        let mut conditions = Vec::new();
        for condition_builder in &self.smart_conditions {
            let mut rules = Vec::new();
            for row in &condition_builder.rows {
                let value = row.value_input.read(cx).value().trim().to_string();
                let spec = fields[row.field_index.min(fields.len() - 1)];
                let op = spec.operators[row.op_index.min(spec.operators.len() - 1)];
                let requires_value = !matches!(
                    op,
                    "empty" | "not-empty" | "activate" | "deactivate" | "grayscale"
                );
                if value.is_empty() && requires_value {
                    continue;
                }
                rules.push(builder_smart_rule(spec.field, op, &value));
            }
            if !rules.is_empty() {
                conditions.push(SmartCondition {
                    rules,
                    match_mode: if condition_builder.match_any {
                        "OR".into()
                    } else {
                        "AND".into()
                    },
                    boolean: if condition_builder.boolean_true {
                        "TRUE".into()
                    } else {
                        "FALSE".into()
                    },
                });
            }
        }
        if conditions.is_empty() {
            self.status = "Smart folder needs at least one complete rule".into();
            cx.notify();
            return;
        }
        let rules = conditions
            .iter()
            .flat_map(|condition| condition.rules.clone())
            .collect::<Vec<_>>();
        let folder = SmartFolder {
            id: self
                .editing_smart_folder
                .clone()
                .unwrap_or_else(|| uuid::Uuid::new_v4().simple().to_string()),
            name,
            parent: if self.smart_parent_index == 0 {
                None
            } else {
                self.smart_folders
                    .get(self.smart_parent_index - 1)
                    .map(|folder| folder.id.clone())
            },
            match_any: conditions
                .first()
                .is_some_and(|condition| condition.match_mode == "OR"),
            rules,
            conditions,
            order_by: self.editing_smart_folder.as_ref().and_then(|id| {
                self.smart_folders
                    .iter()
                    .find(|existing| existing.id == *id)
                    .and_then(|existing| existing.order_by.clone())
            }),
            sort_increase: self.editing_smart_folder.as_ref().and_then(|id| {
                self.smart_folders
                    .iter()
                    .find(|existing| existing.id == *id)
                    .and_then(|existing| existing.sort_increase)
            }),
        };
        self.push_smart_folder_history();
        if let Some(library) = self.library.as_mut() {
            match library.save_smart_folder(&folder) {
                Ok(()) => {
                    self.status = format!("Smart folder saved · {}", folder.name);
                    self.smart_builder_open = false;
                    self.editing_smart_folder = None;
                    self.reload_assets(cx);
                }
                Err(error) => self.status = format!("Smart folder failed: {error:#}"),
            }
        }
        cx.notify()
    }

    fn move_selected_folder(&mut self, direction: i32, cx: &mut Context<Self>) {
        let SidebarSelection::Folder(folder) = self.selection.clone() else {
            return;
        };
        self.push_catalog_history(&["folder_entries", "quick_access"]);
        if let Some(library) = self.library.as_mut() {
            match library.move_folder(&folder, direction) {
                Ok(()) => {
                    self.status = format!("Folder reordered · {folder}");
                    self.reload_assets(cx);
                }
                Err(error) => self.status = format!("Folder reorder failed: {error:#}"),
            }
        }
        cx.notify();
    }

    fn rename_selected_folder(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let SidebarSelection::Folder(old_name) = self.selection.clone() else {
            return;
        };
        let new_name = self.new_folder_input.read(cx).value().trim().to_string();
        if new_name.is_empty() {
            self.status = "Type the new folder name first".into();
            cx.notify();
            return;
        }
        self.push_catalog_history(&["folder_entries", "quick_access"]);
        if let Some(library) = self.library.as_mut() {
            match library.rename_folder(&old_name, &new_name) {
                Ok(()) => {
                    let resolved = if new_name.contains('/') {
                        new_name.clone()
                    } else if let Some((parent, _)) = old_name.rsplit_once('/') {
                        format!("{parent}/{new_name}")
                    } else {
                        new_name.clone()
                    };
                    self.selection = SidebarSelection::Folder(resolved.clone());
                    self.status = format!("Folder renamed · {resolved}");
                    self.new_folder_input
                        .update(cx, |input, cx| input.set_value("", window, cx));
                    self.reload_assets(cx);
                }
                Err(error) => self.status = format!("Folder rename failed: {error:#}"),
            }
        }
        cx.notify();
    }

    fn merge_selected_folder(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let SidebarSelection::Folder(source) = self.selection.clone() else {
            return;
        };
        let target = self.new_folder_input.read(cx).value().trim().to_string();
        if target.is_empty() {
            self.status = "Type the merge target folder first".into();
            cx.notify();
            return;
        }
        self.push_catalog_history(&["folder_entries", "quick_access"]);
        if let Some(library) = self.library.as_mut() {
            match library.merge_folders(&source, &target) {
                Ok(()) => {
                    self.selection = SidebarSelection::Folder(target.clone());
                    self.status = format!("Folder merged · {source} → {target}");
                    self.new_folder_input
                        .update(cx, |input, cx| input.set_value("", window, cx));
                    self.reload_assets(cx);
                }
                Err(error) => self.status = format!("Folder merge failed: {error:#}"),
            }
        }
        cx.notify();
    }

    fn delete_selected_folder(&mut self, cx: &mut Context<Self>) {
        let SidebarSelection::Folder(folder) = self.selection.clone() else {
            return;
        };
        self.push_catalog_history(&["folder_entries", "quick_access"]);
        if let Some(library) = self.library.as_mut() {
            match library.delete_folder(&folder) {
                Ok(()) => {
                    self.selection = SidebarSelection::All;
                    self.status = format!("Folder removed · {folder}");
                    self.reload_assets(cx);
                }
                Err(error) => self.status = format!("Folder delete failed: {error:#}"),
            }
        }
        cx.notify();
    }

    fn delete_selected_smart_folder(&mut self, cx: &mut Context<Self>) {
        let SidebarSelection::SmartFolder(id) = self.selection.clone() else {
            return;
        };
        self.push_smart_folder_history();
        if let Some(library) = self.library.as_mut() {
            match library.remove_smart_folder(&id) {
                Ok(()) => {
                    self.selection = SidebarSelection::All;
                    self.status = "Smart folder removed".into();
                    self.reload_assets(cx);
                }
                Err(error) => self.status = format!("Smart folder delete failed: {error:#}"),
            }
        }
        cx.notify();
    }

    fn create_folder_entry(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let name = self.new_folder_input.read(cx).value().trim().to_string();
        if name.is_empty() {
            return;
        }
        if let Some((folder_name, tag_text)) = name.split_once("::") {
            self.push_catalog_history(&["folder_entries", "quick_access"]);
            if let Some(library) = self.library.as_mut() {
                let folder_name = folder_name.trim().trim_matches('/').to_string();
                let mut entry = library
                    .folder_entries()
                    .unwrap_or_default()
                    .into_iter()
                    .find(|entry| entry.name == folder_name)
                    .unwrap_or_else(|| aerie::model::FolderEntry {
                        id: uuid::Uuid::new_v4().simple().to_string(),
                        name: folder_name.clone(),
                        parent: folder_name
                            .rsplit_once('/')
                            .map(|(parent, _)| parent.to_string()),
                        tags: Vec::new(),
                        password: None,
                        password_tips: None,
                        cover_id: None,
                        order_by: None,
                        sort_increase: None,
                    });
                entry.tags = tag_text
                    .split(',')
                    .map(str::trim)
                    .filter(|tag| !tag.is_empty())
                    .map(str::to_string)
                    .collect();
                match library.save_folder_entry(&entry) {
                    Ok(()) => {
                        self.status = format!(
                            "Folder auto-tags saved · {} · {}",
                            entry.name,
                            entry.tags.join(", ")
                        );
                        self.new_folder_input
                            .update(cx, |input, cx| input.set_value("", window, cx));
                        self.reload_assets(cx);
                    }
                    Err(error) => self.status = format!("Folder auto-tags failed: {error:#}"),
                }
            }
            cx.notify();
            return;
        }
        if let Some((old_name, new_name)) = name.split_once("->") {
            self.push_catalog_history(&["folder_entries", "quick_access"]);
            if let Some(library) = self.library.as_mut() {
                match library.rename_folder(old_name.trim(), new_name.trim()) {
                    Ok(()) => {
                        self.status = format!("Folder renamed · {}", new_name.trim());
                        self.new_folder_input
                            .update(cx, |input, cx| input.set_value("", window, cx));
                        self.reload_assets(cx);
                    }
                    Err(error) => self.status = format!("Folder rename failed: {error:#}"),
                }
            }
            cx.notify();
            return;
        }
        self.push_catalog_history(&["folder_entries", "quick_access"]);
        if let Some(library) = self.library.as_mut() {
            match library.create_folder(&name, None) {
                Ok(entry) => {
                    self.status = format!("Folder created · {}", entry.name);
                    self.new_folder_input
                        .update(cx, |input, cx| input.set_value("", window, cx));
                }
                Err(error) => self.status = format!("Folder create failed: {error:#}"),
            }
        }
        cx.notify();
    }

    fn create_tag_group(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.tag_group_input.read(cx).value().trim().to_string();
        let mut parts = text.split("::");
        let Some(name) = parts.next() else {
            self.status = "Use Group :: tag1, tag2 :: color".into();
            cx.notify();
            return;
        };
        let Some(tag_text) = parts.next() else {
            self.status = "Use Group :: tag1, tag2 :: color".into();
            cx.notify();
            return;
        };
        let color = parts
            .next()
            .map(str::trim)
            .filter(|color| !color.is_empty());
        let name = name.trim();
        if name.is_empty() {
            return;
        }
        let tags = tag_text
            .split(',')
            .map(str::trim)
            .filter(|tag| !tag.is_empty())
            .map(str::to_string)
            .collect::<Vec<_>>();
        self.push_catalog_history(&["tag_entries", "tag_groups"]);
        let Some(library) = self.library.as_mut() else {
            return;
        };
        let mut groups = library.tag_groups().unwrap_or_default();
        let group = if let Some(existing) = groups.iter_mut().find(|group| group.name == name) {
            existing.tags = tags;
            if let Some(color) = color {
                existing.color = Some(color.to_string());
            }
            existing.clone()
        } else {
            TagGroup {
                id: uuid::Uuid::new_v4().simple().to_string(),
                name: name.to_string(),
                tags,
                color: color.map(str::to_string),
            }
        };
        match library.save_tag_group(&group) {
            Ok(_) => {
                self.status = format!("Tag group saved · {name}");
                self.tag_group_input
                    .update(cx, |input, cx| input.set_value("", window, cx));
                self.tag_groups_open = true;
            }
            Err(error) => self.status = format!("Tag group failed: {error:#}"),
        }
        cx.notify();
    }

    fn rename_selected_tag(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let SidebarSelection::Tag(old_name) = self.selection.clone() else {
            return;
        };
        let new_name = self.new_tag_input.read(cx).value().trim().to_string();
        if new_name.is_empty() {
            self.status = "Type the new tag name first".into();
            cx.notify();
            return;
        }
        self.push_catalog_history(&["tag_entries", "tag_groups"]);
        if let Some(library) = self.library.as_mut() {
            match library.rename_tag(&old_name, &new_name) {
                Ok(()) => {
                    self.selection = SidebarSelection::Tag(new_name.clone());
                    self.status = format!("Tag renamed · {new_name}");
                    self.new_tag_input
                        .update(cx, |input, cx| input.set_value("", window, cx));
                    self.reload_assets(cx);
                }
                Err(error) => self.status = format!("Tag rename failed: {error:#}"),
            }
        }
        cx.notify();
    }

    fn merge_selected_tag(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let SidebarSelection::Tag(source) = self.selection.clone() else {
            return;
        };
        let target = self.new_tag_input.read(cx).value().trim().to_string();
        if target.is_empty() {
            self.status = "Type the merge target tag first".into();
            cx.notify();
            return;
        }
        self.push_catalog_history(&["tag_entries", "tag_groups"]);
        if let Some(library) = self.library.as_mut() {
            match library.merge_tags(&source, &target) {
                Ok(()) => {
                    self.selection = SidebarSelection::Tag(target.clone());
                    self.status = format!("Tag merged · {source} → {target}");
                    self.new_tag_input
                        .update(cx, |input, cx| input.set_value("", window, cx));
                    self.reload_assets(cx);
                }
                Err(error) => self.status = format!("Tag merge failed: {error:#}"),
            }
        }
        cx.notify();
    }

    fn delete_selected_tag(&mut self, cx: &mut Context<Self>) {
        let SidebarSelection::Tag(tag) = self.selection.clone() else {
            return;
        };
        self.push_catalog_history(&["tag_entries", "tag_groups"]);
        if let Some(library) = self.library.as_mut() {
            match library.delete_tag(&tag) {
                Ok(()) => {
                    self.selection = SidebarSelection::All;
                    self.status = format!("Tag removed · {tag}");
                    self.reload_assets(cx);
                }
                Err(error) => self.status = format!("Tag delete failed: {error:#}"),
            }
        }
        cx.notify();
    }

    fn move_selected_tag(&mut self, direction: i32, cx: &mut Context<Self>) {
        let SidebarSelection::Tag(tag) = self.selection.clone() else {
            return;
        };
        self.push_catalog_history(&["tag_entries", "tag_groups"]);
        if let Some(library) = self.library.as_mut() {
            match library.move_tag(&tag, direction) {
                Ok(()) => self.status = "Tag order updated".into(),
                Err(error) => self.status = format!("Tag reorder failed: {error:#}"),
            }
        }
        cx.notify();
    }

    fn move_selected_tag_group(&mut self, direction: i32, cx: &mut Context<Self>) {
        let SidebarSelection::TagGroup(id) = self.selection.clone() else {
            return;
        };
        self.push_catalog_history(&["tag_entries", "tag_groups"]);
        if let Some(library) = self.library.as_mut() {
            match library.move_tag_group(&id, direction) {
                Ok(()) => self.status = "Tag group order updated".into(),
                Err(error) => self.status = format!("Tag group reorder failed: {error:#}"),
            }
        }
        cx.notify();
    }

    fn remove_selected_tag_group(&mut self, cx: &mut Context<Self>) {
        let SidebarSelection::TagGroup(id) = &self.selection else {
            return;
        };
        let id = id.clone();
        self.push_catalog_history(&["tag_entries", "tag_groups"]);
        if let Some(library) = self.library.as_mut() {
            match library.remove_tag_group(&id) {
                Ok(_) => {
                    self.selection = SidebarSelection::All;
                    self.status = "Tag group removed".into();
                }
                Err(error) => self.status = format!("Remove tag group failed: {error:#}"),
            }
        }
        cx.notify();
    }

    fn toggle_selected_tag_star(&mut self, cx: &mut Context<Self>) {
        let SidebarSelection::Tag(tag) = self.selection.clone() else {
            return;
        };
        self.push_catalog_history(&["tag_entries", "tag_groups"]);
        let Some(library) = self.library.as_mut() else {
            return;
        };
        let starred = library
            .tag_entries()
            .unwrap_or_default()
            .into_iter()
            .find(|entry| entry.name == tag)
            .is_some_and(|entry| entry.starred);
        match library.upsert_tag(&tag, !starred) {
            Ok(_) => {
                self.status = format!(
                    "Tag {} · {tag}",
                    if starred { "unstarred" } else { "starred" }
                );
            }
            Err(error) => self.status = format!("Tag star failed: {error:#}"),
        }
        cx.notify();
    }

    fn create_tag_entry(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let name = self.new_tag_input.read(cx).value().trim().to_string();
        if name.is_empty() {
            return;
        }
        if let Some((old_name, new_name)) = name.split_once("->") {
            self.push_catalog_history(&["tag_entries", "tag_groups"]);
            if let Some(library) = self.library.as_mut() {
                match library.rename_tag(old_name.trim(), new_name.trim()) {
                    Ok(()) => {
                        self.status = format!("Tag renamed · {}", new_name.trim());
                        self.new_tag_input
                            .update(cx, |input, cx| input.set_value("", window, cx));
                        self.reload_assets(cx);
                    }
                    Err(error) => self.status = format!("Tag rename failed: {error:#}"),
                }
            }
            cx.notify();
            return;
        }
        self.push_catalog_history(&["tag_entries", "tag_groups"]);
        if let Some(library) = self.library.as_mut() {
            match library.upsert_tag(&name, false) {
                Ok(entry) => {
                    self.status = format!("Tag created · {}", entry.name);
                    self.new_tag_input
                        .update(cx, |input, cx| input.set_value("", window, cx));
                }
                Err(error) => self.status = format!("Tag create failed: {error:#}"),
            }
        }
        cx.notify();
    }

    fn edit_selected_smart_folder(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let SidebarSelection::SmartFolder(id) = &self.selection else {
            return;
        };
        let Some(folder) = self
            .smart_folders
            .iter()
            .find(|folder| folder.id == *id)
            .cloned()
        else {
            return;
        };
        self.smart_name_input.update(cx, |input, cx| {
            input.set_value(folder.name.clone(), window, cx)
        });
        self.smart_parent_index = folder
            .parent
            .as_ref()
            .and_then(|parent| {
                self.smart_folders
                    .iter()
                    .position(|candidate| candidate.id == *parent)
            })
            .map(|index| index + 1)
            .unwrap_or(0);
        let fields = smart_rule_fields();
        let source_conditions = if folder.conditions.is_empty() {
            vec![SmartCondition {
                rules: folder.rules.clone(),
                match_mode: if folder.match_any { "OR" } else { "AND" }.into(),
                boolean: "TRUE".into(),
            }]
        } else {
            folder.conditions.clone()
        };
        self.smart_conditions = source_conditions
            .into_iter()
            .map(|condition| {
                let rows = condition
                    .rules
                    .iter()
                    .map(|rule| {
                        let builder_field = match rule.field.as_str() {
                            "notes" => "annotation",
                            "size" => "fileSize",
                            other => other,
                        };
                        let field_index = fields
                            .iter()
                            .position(|spec| spec.field == builder_field)
                            .unwrap_or(0);
                        let mut row = smart_rule_builder_row(window, cx, field_index);
                        let operators = fields[field_index].operators;
                        row.op_index = operators
                            .iter()
                            .position(|operator| *operator == rule.op)
                            .unwrap_or(0);
                        row.value_input.update(cx, |input, cx| {
                            input.set_value(rule.value.clone(), window, cx)
                        });
                        row
                    })
                    .collect::<Vec<_>>();
                SmartConditionBuilder {
                    rows: if rows.is_empty() {
                        vec![smart_rule_builder_row(window, cx, 0)]
                    } else {
                        rows
                    },
                    match_any: condition.match_mode == "OR",
                    boolean_true: condition.boolean != "FALSE",
                }
            })
            .collect();
        if self.smart_conditions.is_empty() {
            self.smart_conditions.push(SmartConditionBuilder {
                rows: vec![smart_rule_builder_row(window, cx, 0)],
                match_any: false,
                boolean_true: true,
            });
        }
        self.editing_smart_folder = Some(id.clone());
        self.smart_builder_open = true;
        self.status = format!("Editing smart folder · {}", folder.name);
        cx.notify();
    }

    fn add_smart_condition(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.smart_conditions.push(SmartConditionBuilder {
            rows: vec![smart_rule_builder_row(window, cx, 0)],
            match_any: false,
            boolean_true: true,
        });
        cx.notify();
    }

    fn add_smart_rule_row(
        &mut self,
        condition_index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(condition) = self.smart_conditions.get_mut(condition_index) {
            condition.rows.push(smart_rule_builder_row(window, cx, 0));
        }
        cx.notify();
    }

    fn smart_condition_editor(&self, condition_index: usize, cx: &mut Context<Self>) -> AnyElement {
        let Some(condition) = self.smart_conditions.get(condition_index) else {
            return div().into_any_element();
        };
        v_flex()
            .w_full()
            .gap_1()
            .p_2()
            .rounded_md()
            .bg(rgb(th(0xf7f8fb, 0x252830)))
            .border_1()
            .border_color(rgb(th(0xe4e6ec, 0x343842)))
            .child(
                h_flex()
                    .w_full()
                    .items_center()
                    .gap_1()
                    .child(
                        div()
                            .flex_1()
                            .text_xs()
                            .text_color(rgb(th(0x6d7280, 0x969da8)))
                            .child(format!("Condition group {}", condition_index + 1)),
                    )
                    .child(
                        Button::new(SharedString::from(format!(
                            "smart-condition-boolean-{condition_index}"
                        )))
                        .outline()
                        .xsmall()
                        .label(if condition.boolean_true {
                            "TRUE"
                        } else {
                            "FALSE"
                        })
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if let Some(condition) = this.smart_conditions.get_mut(condition_index)
                            {
                                condition.boolean_true = !condition.boolean_true;
                            }
                            cx.notify();
                        })),
                    )
                    .child(
                        Button::new(SharedString::from(format!(
                            "smart-condition-match-{condition_index}"
                        )))
                        .outline()
                        .xsmall()
                        .label(if condition.match_any { "ANY" } else { "ALL" })
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if let Some(condition) = this.smart_conditions.get_mut(condition_index)
                            {
                                condition.match_any = !condition.match_any;
                            }
                            cx.notify();
                        })),
                    )
                    .child(
                        Button::new(SharedString::from(format!(
                            "smart-condition-remove-{condition_index}"
                        )))
                        .ghost()
                        .xsmall()
                        .label("×")
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if this.smart_conditions.len() > 1 {
                                this.smart_conditions.remove(condition_index);
                            }
                            cx.notify();
                        })),
                    ),
            )
            .children(
                (0..condition.rows.len())
                    .map(|row_index| self.smart_rule_row(condition_index, row_index, cx)),
            )
            .child(
                Button::new(SharedString::from(format!(
                    "smart-add-rule-{condition_index}"
                )))
                .ghost()
                .xsmall()
                .label("Add rule")
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.add_smart_rule_row(condition_index, window, cx)
                })),
            )
            .into_any_element()
    }

    fn smart_rule_row(
        &self,
        condition_index: usize,
        row_index: usize,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(row) = self
            .smart_conditions
            .get(condition_index)
            .and_then(|condition| condition.rows.get(row_index))
        else {
            return div().into_any_element();
        };
        let fields = smart_rule_fields();
        let spec = fields[row.field_index.min(fields.len() - 1)];
        let op = spec.operators[row.op_index.min(spec.operators.len() - 1)];
        h_flex()
            .w_full()
            .items_center()
            .gap_1()
            .child(
                Button::new(SharedString::from(format!(
                    "smart-field-{condition_index}-{row_index}"
                )))
                .outline()
                .xsmall()
                .label(spec.label)
                .on_click(cx.listener(move |this, _, window, cx| {
                    if let Some(row) = this
                        .smart_conditions
                        .get_mut(condition_index)
                        .and_then(|condition| condition.rows.get_mut(row_index))
                    {
                        row.field_index = (row.field_index + 1) % smart_rule_fields().len();
                        row.op_index = 0;
                        let spec = smart_rule_fields()[row.field_index];
                        row.value_input.update(cx, |input, cx| {
                            input.set_placeholder(spec.placeholder, window, cx)
                        });
                    }
                    cx.notify();
                })),
            )
            .child(
                Button::new(SharedString::from(format!(
                    "smart-op-{condition_index}-{row_index}"
                )))
                .outline()
                .xsmall()
                .label(op)
                .on_click(cx.listener(move |this, _, _, cx| {
                    if let Some(row) = this
                        .smart_conditions
                        .get_mut(condition_index)
                        .and_then(|condition| condition.rows.get_mut(row_index))
                    {
                        let spec =
                            smart_rule_fields()[row.field_index.min(smart_rule_fields().len() - 1)];
                        row.op_index = (row.op_index + 1) % spec.operators.len();
                    }
                    cx.notify();
                })),
            )
            .child(div().flex_1().child(Input::new(&row.value_input).small()))
            .child(
                Button::new(SharedString::from(format!(
                    "smart-remove-{condition_index}-{row_index}"
                )))
                .ghost()
                .xsmall()
                .label("×")
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.remove_smart_rule_row(condition_index, row_index, cx)
                })),
            )
            .into_any_element()
    }

    fn remove_smart_rule_row(
        &mut self,
        condition_index: usize,
        row_index: usize,
        cx: &mut Context<Self>,
    ) {
        if let Some(condition) = self.smart_conditions.get_mut(condition_index)
            && condition.rows.len() > 1
            && row_index < condition.rows.len()
        {
            condition.rows.remove(row_index);
        }
        cx.notify();
    }

    fn nav_row(
        &self,
        id: &'static str,
        label: impl Into<SharedString>,
        count: usize,
        selection: SidebarSelection,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let selected = self.selection == selection;
        let label = label.into();
        h_flex()
            .id(id)
            .w_full()
            .h(px(30.0))
            .px_3()
            .rounded_md()
            .items_center()
            .justify_between()
            .cursor_pointer()
            .bg(if selected {
                rgb(th(0xe8eefc, 0x284b87))
            } else {
                rgb(th(0xf7f7f8, 0x202329))
            })
            .hover(|this| {
                this.bg(if selected {
                    rgb(th(0xe8eefc, 0x284b87))
                } else {
                    rgb(th(0xf0f1f4, 0x2b2e35))
                })
            })
            .text_color(if selected {
                rgb(th(0x1d4fbe, 0x9fc0ff))
            } else {
                rgb(0x3d4149)
            })
            .on_click(cx.listener(move |this, _, window, cx| {
                this.selection = selection.clone();
                this.selected_color = None;
                this.preview_open = false;
                this.save_preferences();
                cx.notify();
                let _ = window;
            }))
            .child(div().text_sm().text_ellipsis().child(label))
            .child(
                div()
                    .text_xs()
                    .text_color(rgb(th(0x8a8f99, 0xa6adb8)))
                    .child(count.to_string()),
            )
            .into_any_element()
    }

    fn sidebar(&self, cx: &mut Context<Self>) -> AnyElement {
        let total = self.assets.iter().filter(|asset| !asset.trashed).count();
        let unfiled = self
            .assets
            .iter()
            .filter(|asset| !asset.trashed && asset.folders.is_empty())
            .count();
        let untagged = self
            .assets
            .iter()
            .filter(|asset| !asset.trashed && asset.tags.is_empty())
            .count();
        let trash = self.assets.iter().filter(|asset| asset.trashed).count();
        let duplicate_hashes = self.duplicate_hashes();
        let smart_rows: Vec<_> = self
            .smart_folders
            .iter()
            .map(|folder| {
                let count = self
                    .assets
                    .iter()
                    .filter(|asset| {
                        !asset.trashed
                            && folder.matches_in_catalog(
                                asset,
                                &duplicate_hashes,
                                &self.smart_folders,
                            )
                    })
                    .count();
                (folder.id.clone(), folder.name.clone(), count)
            })
            .collect();
        let folders = self.folder_counts();
        let tags = self.tag_counts();
        let starred_tags: HashSet<String> = self
            .library
            .as_ref()
            .and_then(|library| library.tag_entries().ok())
            .unwrap_or_default()
            .into_iter()
            .filter(|entry| entry.starred)
            .map(|entry| entry.name)
            .collect();
        let tag_groups = self
            .library
            .as_ref()
            .and_then(|library| library.tag_groups().ok())
            .unwrap_or_default();
        let folder_entries = self
            .library
            .as_ref()
            .and_then(|library| library.folder_entries().ok())
            .unwrap_or_default();
        let quick_rows: Vec<(String, usize, SidebarSelection, Option<PathBuf>)> = self
            .library
            .as_ref()
            .and_then(|library| library.quick_access().ok())
            .unwrap_or_default()
            .into_iter()
            .filter_map(|item| {
                match item.kind.as_str() {
                    "folder" => {
                        folder_entries
                            .iter()
                            .find(|entry| entry.id == item.id)
                            .map(|entry| {
                                let count = folders
                                    .iter()
                                    .find(|(folder, _)| folder == &entry.name)
                                    .map(|(_, count)| *count)
                                    .unwrap_or(0);
                                (
                                    entry.name.clone(),
                                    count,
                                    SidebarSelection::Folder(entry.name.clone()),
                                    self.folder_cover_path(&entry.name),
                                )
                            })
                    }
                    "smartFolder" => smart_rows.iter().find(|(id, _, _)| id == &item.id).map(
                        |(_, name, count)| {
                            (
                                name.clone(),
                                *count,
                                SidebarSelection::SmartFolder(item.id.clone()),
                                None,
                            )
                        },
                    ),
                    _ => None,
                }
                .map(|row| (row.0, row.1, row.2, row.3))
            })
            .collect();
        let library_icon = self
            .library
            .as_ref()
            .map(|library| library.root.join("icon.png"))
            .filter(|path| path.exists());

        v_flex()
            .w(px(252.0))
            .h_full()
            .flex_shrink_0()
            .bg(rgb(th(0xf7f7f8, 0x202329)))
            .border_r_1()
            .border_color(rgb(th(0xe3e4e8, 0x343842)))
            .px_3()
            .py_4()
            .gap_4()
            .child(
                h_flex()
                    .items_center()
                    .gap_3()
                    .children(library_icon.map(|path| {
                        div()
                            .size(px(38.0))
                            .rounded_lg()
                            .overflow_hidden()
                            .bg(rgb(th(0xe8eaf0, 0x2e323a)))
                            .child(img(path).object_fit(ObjectFit::Cover).size_full())
                            .into_any_element()
                    }))
                    .child(
                        v_flex()
                            .gap(px(2.0))
                            .child(
                                div()
                                    .text_xl()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(rgb(th(0x191b20, 0xe8eaf0)))
                                    .child("Aerie"),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(rgb(th(0x828792, 0x9aa1ad)))
                                    .child("Reference library"),
                            ),
                    ),
            )
            .child(
                v_flex()
                    .gap(px(2.0))
                    .child(section_label("Library"))
                    .child(self.nav_row("nav-all", "All", total, SidebarSelection::All, cx))
                    .child(self.nav_row(
                        "nav-unfiled",
                        "Unfiled",
                        unfiled,
                        SidebarSelection::Unfiled,
                        cx,
                    ))
                    .child(self.nav_row(
                        "nav-untagged",
                        "Untagged",
                        untagged,
                        SidebarSelection::Untagged,
                        cx,
                    ))
                    .child(self.nav_row(
                        "nav-random",
                        "Random",
                        total,
                        SidebarSelection::Random,
                        cx,
                    ))
                    .child(self.nav_row("nav-trash", "Trash", trash, SidebarSelection::Trash, cx))
                    .child(
                        Button::new("toggle-library-actions")
                            .ghost()
                            .xsmall()
                            .label(if self.library_actions_open {
                                "Library tools ▾"
                            } else {
                                "Library tools ▸"
                            })
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.library_actions_open = !this.library_actions_open;
                                cx.notify();
                            })),
                    )
                    .when(self.library_actions_open, |parent| {
                        parent
                            .child(
                                Button::new("switch-library")
                                    .ghost()
                                    .xsmall()
                                    .label("Open library…")
                                    .on_click(
                                        cx.listener(|this, _, _, cx| this.switch_library(cx)),
                                    ),
                            )
                            .child(
                                Button::new("backup-library")
                                    .ghost()
                                    .xsmall()
                                    .label("Backup library…")
                                    .on_click(
                                        cx.listener(|this, _, _, cx| this.backup_library(cx)),
                                    ),
                            )
                            .child(
                                Button::new("restore-library")
                                    .ghost()
                                    .xsmall()
                                    .label(if self.pending_restore.is_some() {
                                        "Confirm destructive restore"
                                    } else {
                                        "Restore backup…"
                                    })
                                    .on_click(
                                        cx.listener(|this, _, _, cx| this.restore_library(cx)),
                                    ),
                            )
                            .child(
                                Button::new("set-library-icon")
                                    .ghost()
                                    .xsmall()
                                    .label("Set library icon…")
                                    .on_click(
                                        cx.listener(|this, _, _, cx| this.set_library_icon(cx)),
                                    ),
                            )
                            .child(
                                Button::new("open-auto-import")
                                    .ghost()
                                    .xsmall()
                                    .label("Auto-import folder…")
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        if let Some(library) = this.library.as_ref() {
                                            let directory = auto_import_dir(&library.root);
                                            let _ = std::fs::create_dir_all(&directory);
                                            cx.open_with_system(&directory);
                                            this.status = format!(
                                                "Drop files into auto-import folder · {}",
                                                directory.display()
                                            );
                                            cx.notify();
                                        }
                                    })),
                            )
                            .child(
                                Button::new("edit-shortcuts")
                                    .ghost()
                                    .xsmall()
                                    .label("Keyboard shortcuts…")
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.open_shortcut_editor(window, cx)
                                    })),
                            )
                            .child(
                                Button::new("toggle-local-api")
                                    .ghost()
                                    .xsmall()
                                    .label(if self.local_api_enabled {
                                        "Local API: On"
                                    } else {
                                        "Local API: Off"
                                    })
                                    .on_click(
                                        cx.listener(|this, _, _, cx| this.toggle_local_api(cx)),
                                    ),
                            )
                            .child(
                                Button::new("cycle-cache-budget")
                                    .ghost()
                                    .xsmall()
                                    .label(format!("Cache budget: {} MiB", self.cache_budget_mb))
                                    .on_click(
                                        cx.listener(|this, _, _, cx| this.cycle_cache_budget(cx)),
                                    ),
                            )
                            .child(
                                Button::new("enable-ai-model-download")
                                    .ghost()
                                    .xsmall()
                                    .label(if aerie::neural::neural_cache_ready() {
                                        "AI model: Cached"
                                    } else if aerie::neural::neural_download_consent() {
                                        "AI model: Download enabled"
                                    } else {
                                        "Enable AI model download…"
                                    })
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.enable_ai_model_download(cx)
                                    })),
                            )
                            .child(
                                Button::new("copy-api-pairing-code")
                                    .ghost()
                                    .xsmall()
                                    .label("Copy API pairing code")
                                    .on_click(
                                        cx.listener(|this, _, _, cx| {
                                            this.copy_api_pairing_code(cx)
                                        }),
                                    ),
                            )
                            .child(
                                Button::new("open-plugins")
                                    .ghost()
                                    .xsmall()
                                    .label("Plugins…")
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        if let Some(port) = this.api_port {
                                            cx.open_url(&format!(
                                                "http://localhost:{port}/plugins/"
                                            ));
                                        } else {
                                            this.status =
                                                "Plugin host unavailable · API is not running"
                                                    .into();
                                        }
                                    })),
                            )
                    })
                    .children(
                        if matches!(
                            self.selection,
                            SidebarSelection::Folder(_) | SidebarSelection::SmartFolder(_)
                        ) {
                            vec![
                                Button::new("toggle-quick-access")
                                    .ghost()
                                    .xsmall()
                                    .label("Toggle quick access")
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.toggle_quick_access_selection(cx)
                                    }))
                                    .into_any_element(),
                            ]
                        } else {
                            Vec::new()
                        },
                    ),
            )
            .children(if quick_rows.is_empty() {
                Vec::new()
            } else {
                vec![
                    v_flex()
                        .gap(px(2.0))
                        .child(section_label("Quick access"))
                        .children(quick_rows.into_iter().enumerate().map(
                            |(index, (label, count, selection, cover))| {
                                self.nav_row_dynamic(
                                    SharedString::from(format!("quick-row-{index}")),
                                    &label,
                                    count,
                                    selection,
                                    0,
                                    cover,
                                    None,
                                    cx,
                                )
                            },
                        ))
                        .into_any_element(),
                ]
            })
            .child(
                v_flex()
                    .gap(px(2.0))
                    .child(section_label("Smart folders"))
                    .children(smart_rows.into_iter().enumerate().map(
                        |(index, (id, name, count))| {
                            self.nav_row_dynamic(
                                SharedString::from(format!("smart-row-{index}")),
                                &name,
                                count,
                                SidebarSelection::SmartFolder(id),
                                0,
                                None,
                                None,
                                cx,
                            )
                        },
                    ))
                    .child(
                        Button::new("new-smart-folder")
                            .outline()
                            .xsmall()
                            .label(if self.smart_builder_open {
                                "Close builder"
                            } else {
                                "New smart folder"
                            })
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.smart_builder_open = !this.smart_builder_open;
                                cx.notify();
                            })),
                    )
                    .children(
                        if matches!(self.selection, SidebarSelection::SmartFolder(_)) {
                            vec![
                                Button::new("edit-smart-folder")
                                    .ghost()
                                    .xsmall()
                                    .label("Edit selected smart folder")
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.edit_selected_smart_folder(window, cx)
                                    }))
                                    .into_any_element(),
                                Button::new("delete-smart-folder")
                                    .danger()
                                    .xsmall()
                                    .label("Delete smart folder")
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.delete_selected_smart_folder(cx)
                                    }))
                                    .into_any_element(),
                            ]
                        } else {
                            Vec::new()
                        },
                    )
                    .children(if self.smart_builder_open {
                        vec![
                            v_flex()
                                .gap_2()
                                .p_2()
                                .rounded_md()
                                .bg(rgb(th(0xffffff, 0x24262d)))
                                .border_1()
                                .border_color(rgb(th(0xe0e2e8, 0x3a3e47)))
                                .child(Input::new(&self.smart_name_input).small())
                                .children(
                                    (0..self.smart_conditions.len())
                                        .map(|index| self.smart_condition_editor(index, cx)),
                                )
                                .child(
                                    Button::new("smart-parent")
                                        .outline()
                                        .xsmall()
                                        .label(if self.smart_parent_index == 0 {
                                            "Parent: none".to_string()
                                        } else {
                                            format!(
                                                "Parent: {}",
                                                self.smart_folders
                                                    .get(self.smart_parent_index - 1)
                                                    .map(|folder| folder.name.as_str())
                                                    .unwrap_or("missing")
                                            )
                                        })
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.smart_parent_index = (this.smart_parent_index + 1)
                                                % (this.smart_folders.len() + 1);
                                            cx.notify();
                                        })),
                                )
                                .child(
                                    Button::new("add-smart-condition")
                                        .ghost()
                                        .xsmall()
                                        .label("Add condition group")
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.add_smart_condition(window, cx)
                                        })),
                                )
                                .child(
                                    Button::new("save-smart-folder")
                                        .primary()
                                        .xsmall()
                                        .label(if self.editing_smart_folder.is_some() {
                                            "Update smart folder"
                                        } else {
                                            "Save smart folder"
                                        })
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.create_smart_folder(cx)
                                        })),
                                )
                                .into_any_element(),
                        ]
                    } else {
                        Vec::new()
                    }),
            )
            .child(
                v_flex()
                    .flex_1()
                    .min_h(px(0.0))
                    .gap(px(6.0))
                    .child(section_label("Folders"))
                    .child(
                        h_flex()
                            .gap_1()
                            .child(Input::new(&self.new_folder_input).small())
                            .child(
                                Button::new("create-folder-entry")
                                    .outline()
                                    .xsmall()
                                    .label("Add")
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.create_folder_entry(window, cx)
                                    })),
                            ),
                    )
                    .children(if let SidebarSelection::Folder(folder) = &self.selection {
                        vec![
                            Button::new("protect-folder")
                                .ghost()
                                .xsmall()
                                .label("Protect / unlock selected folder")
                                .on_click(cx.listener({
                                    let folder = folder.clone();
                                    move |this, _, _, cx| {
                                        this.password_folder = Some(folder.clone());
                                        this.password_status.clear();
                                        cx.notify();
                                    }
                                }))
                                .into_any_element(),
                            Button::new("move-folder-up")
                                .ghost()
                                .xsmall()
                                .label("Move up")
                                .on_click(
                                    cx.listener(|this, _, _, cx| this.move_selected_folder(-1, cx)),
                                )
                                .into_any_element(),
                            Button::new("move-folder-down")
                                .ghost()
                                .xsmall()
                                .label("Move down")
                                .on_click(
                                    cx.listener(|this, _, _, cx| this.move_selected_folder(1, cx)),
                                )
                                .into_any_element(),
                            Button::new("rename-selected-folder")
                                .ghost()
                                .xsmall()
                                .label("Rename from input")
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.rename_selected_folder(window, cx)
                                }))
                                .into_any_element(),
                            Button::new("merge-selected-folder")
                                .ghost()
                                .xsmall()
                                .label("Merge into input")
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.merge_selected_folder(window, cx)
                                }))
                                .into_any_element(),
                            Button::new("delete-selected-folder")
                                .danger()
                                .xsmall()
                                .label("Delete folder")
                                .on_click(
                                    cx.listener(|this, _, _, cx| this.delete_selected_folder(cx)),
                                )
                                .into_any_element(),
                        ]
                    } else {
                        Vec::new()
                    })
                    .child(
                        v_flex()
                            .id("folder-list")
                            .flex_1()
                            .min_h(px(0.0))
                            .overflow_y_scroll()
                            .gap(px(2.0))
                            .children(folders.into_iter().enumerate().map(
                                |(index, (folder, count))| {
                                    let row_id = SharedString::from(format!("folder-row-{index}"));
                                    let depth = folder.matches('/').count();
                                    let base_label = folder.rsplit('/').next().unwrap_or(&folder);
                                    let label = if self.folder_is_locked(&folder) {
                                        format!("{base_label} [locked]")
                                    } else {
                                        base_label.to_string()
                                    };
                                    self.nav_row_dynamic(
                                        row_id,
                                        &label,
                                        count,
                                        SidebarSelection::Folder(folder.clone()),
                                        depth,
                                        self.folder_cover_path(&folder),
                                        None,
                                        cx,
                                    )
                                },
                            )),
                    )
                    .child(section_label("Tags"))
                    .child(
                        h_flex()
                            .gap_1()
                            .child(Input::new(&self.new_tag_input).small())
                            .child(
                                Button::new("create-tag-entry")
                                    .outline()
                                    .xsmall()
                                    .label("Add")
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.create_tag_entry(window, cx)
                                    })),
                            ),
                    )
                    .child(
                        h_flex()
                            .gap_1()
                            .child(
                                Button::new("toggle-tag-groups")
                                    .ghost()
                                    .xsmall()
                                    .label(if self.tag_groups_open {
                                        "Hide groups"
                                    } else {
                                        "Tag groups"
                                    })
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.tag_groups_open = !this.tag_groups_open;
                                        cx.notify();
                                    })),
                            )
                            .children(if matches!(self.selection, SidebarSelection::TagGroup(_)) {
                                vec![
                                    Button::new("move-tag-group-up")
                                        .ghost()
                                        .xsmall()
                                        .label("Up")
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.move_selected_tag_group(-1, cx)
                                        }))
                                        .into_any_element(),
                                    Button::new("move-tag-group-down")
                                        .ghost()
                                        .xsmall()
                                        .label("Down")
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.move_selected_tag_group(1, cx)
                                        }))
                                        .into_any_element(),
                                    Button::new("remove-tag-group")
                                        .ghost()
                                        .xsmall()
                                        .label("Remove group")
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.remove_selected_tag_group(cx)
                                        }))
                                        .into_any_element(),
                                ]
                            } else {
                                Vec::new()
                            })
                            .children(if matches!(self.selection, SidebarSelection::Tag(_)) {
                                vec![
                                    Button::new("move-tag-up")
                                        .ghost()
                                        .xsmall()
                                        .label("Up")
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.move_selected_tag(-1, cx)
                                        }))
                                        .into_any_element(),
                                    Button::new("move-tag-down")
                                        .ghost()
                                        .xsmall()
                                        .label("Down")
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.move_selected_tag(1, cx)
                                        }))
                                        .into_any_element(),
                                    Button::new("rename-selected-tag")
                                        .ghost()
                                        .xsmall()
                                        .label("Rename")
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.rename_selected_tag(window, cx)
                                        }))
                                        .into_any_element(),
                                    Button::new("merge-selected-tag")
                                        .ghost()
                                        .xsmall()
                                        .label("Merge into input")
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.merge_selected_tag(window, cx)
                                        }))
                                        .into_any_element(),
                                    Button::new("toggle-tag-star")
                                        .ghost()
                                        .xsmall()
                                        .label("Star / unstar")
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.toggle_selected_tag_star(cx)
                                        }))
                                        .into_any_element(),
                                    Button::new("delete-selected-tag")
                                        .danger()
                                        .xsmall()
                                        .label("Delete tag")
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.delete_selected_tag(cx)
                                        }))
                                        .into_any_element(),
                                ]
                            } else {
                                Vec::new()
                            }),
                    )
                    .children(if self.tag_groups_open {
                        vec![
                            v_flex()
                                .gap(px(2.0))
                                .child(Input::new(&self.tag_group_input).small())
                                .child(
                                    Button::new("create-tag-group")
                                        .outline()
                                        .xsmall()
                                        .label("Save tag group")
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.create_tag_group(window, cx)
                                        })),
                                )
                                .children(tag_groups.iter().enumerate().map(|(index, group)| {
                                    self.nav_row_dynamic(
                                        SharedString::from(format!("tag-group-row-{index}")),
                                        &group.name,
                                        self.assets
                                            .iter()
                                            .filter(|asset| {
                                                !asset.trashed
                                                    && group
                                                        .tags
                                                        .iter()
                                                        .any(|tag| asset.tags.contains(tag))
                                            })
                                            .count(),
                                        SidebarSelection::TagGroup(group.id.clone()),
                                        0,
                                        None,
                                        tag_color_value(group.color.as_deref()),
                                        cx,
                                    )
                                }))
                                .into_any_element(),
                        ]
                    } else {
                        Vec::new()
                    })
                    .child(
                        v_flex()
                            .id("tag-list")
                            .flex_1()
                            .min_h(px(0.0))
                            .overflow_y_scroll()
                            .gap(px(2.0))
                            .children(tags.into_iter().enumerate().map(|(index, (tag, count))| {
                                let row_id = SharedString::from(format!("tag-row-{index}"));
                                self.nav_row_dynamic(
                                    row_id,
                                    &tag,
                                    count,
                                    SidebarSelection::Tag(tag.clone()),
                                    0,
                                    None,
                                    starred_tags.contains(&tag).then_some(0xe8bd42),
                                    cx,
                                )
                            })),
                    ),
            )
            .into_any_element()
    }

    fn folder_cover_path(&self, folder_name: &str) -> Option<PathBuf> {
        let entries = self.library.as_ref()?.folder_entries().ok()?;
        let entry = entries.iter().find(|entry| entry.name == folder_name);
        if let Some(asset) = entry
            .and_then(|entry| entry.cover_id.as_ref())
            .and_then(|cover_id| self.assets.iter().find(|asset| asset.id == *cover_id))
        {
            return asset
                .thumbnail_path
                .clone()
                .or_else(|| asset.is_image().then(|| asset.managed_path.clone()));
        }
        self.assets
            .iter()
            .find(|asset| {
                !asset.trashed
                    && asset.folders.iter().any(|folder| {
                        folder == folder_name || folder.starts_with(&format!("{folder_name}/"))
                    })
            })
            .and_then(|asset| {
                asset
                    .thumbnail_path
                    .clone()
                    .or_else(|| asset.is_image().then(|| asset.managed_path.clone()))
            })
    }

    fn nav_row_dynamic(
        &self,
        id: SharedString,
        label: &str,
        count: usize,
        selection: SidebarSelection,
        depth: usize,
        cover: Option<PathBuf>,
        accent_color: Option<u32>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let selected = self.selection == selection;
        let click_selection = selection.clone();
        let context_selection = selection.clone();
        let row = h_flex()
            .id(id)
            .w_full()
            .h(px(29.0))
            .pl(px(12.0 + depth.min(6) as f32 * 14.0))
            .pr_3()
            .rounded_md()
            .items_center()
            .justify_between()
            .cursor_pointer()
            .bg(if selected {
                rgb(th(0xe8eefc, 0x284b87))
            } else {
                rgb(th(0xf7f7f8, 0x202329))
            })
            .hover(|this| {
                this.bg(if selected {
                    rgb(th(0xe8eefc, 0x284b87))
                } else {
                    rgb(th(0xf0f1f4, 0x2b2e35))
                })
            })
            .text_color(if selected {
                rgb(th(0x1d4fbe, 0x9fc0ff))
            } else {
                rgb(th(0x4a4e56, 0xc9ced7))
            })
            .on_click(cx.listener(move |this, _, _, cx| {
                if let SidebarSelection::Folder(folder) = &click_selection
                    && this.folder_is_locked(folder)
                {
                    this.password_folder = Some(folder.clone());
                    this.password_status.clear();
                }
                this.selection = click_selection.clone();
                this.selected_color = None;
                this.save_preferences();
                cx.notify();
            }))
            .on_mouse_down(
                gpui::MouseButton::Right,
                cx.listener(move |this, event: &gpui::MouseDownEvent, _, cx| {
                    this.open_catalog_context_menu(context_selection.clone(), event.position, cx);
                }),
            )
            .child(
                h_flex()
                    .min_w_0()
                    .items_center()
                    .gap_2()
                    .children(accent_color.map(|color| {
                        div()
                            .size(px(8.0))
                            .rounded_full()
                            .bg(rgb(color))
                            .into_any_element()
                    }))
                    .children(cover.map(|path| {
                        div()
                            .size(px(18.0))
                            .rounded_sm()
                            .overflow_hidden()
                            .bg(rgb(th(0xe6e7eb, 0x343842)))
                            .child(img(path).object_fit(ObjectFit::Cover).size_full())
                            .into_any_element()
                    }))
                    .child(
                        div()
                            .min_w_0()
                            .text_sm()
                            .text_ellipsis()
                            .child(label.to_string()),
                    ),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(rgb(th(0x8a8f99, 0xa6adb8)))
                    .child(count.to_string()),
            );
        match selection {
            SidebarSelection::Folder(folder) => row
                .on_drop(cx.listener(move |this, drag: &AssetDrag, _, cx| {
                    this.assign_dragged_assets_to_folder(
                        drag.asset_ids.clone(),
                        folder.clone(),
                        cx,
                    );
                }))
                .into_any_element(),
            SidebarSelection::Tag(tag) => row
                .on_drop(cx.listener(move |this, drag: &AssetDrag, _, cx| {
                    this.assign_dragged_assets_to_tag(drag.asset_ids.clone(), tag.clone(), cx);
                }))
                .into_any_element(),
            _ => row.into_any_element(),
        }
    }

    fn toolbar(&self, cx: &mut Context<Self>) -> AnyElement {
        let sort_label = match self.sort_mode {
            SortMode::Newest => "Newest",
            SortMode::Oldest => "Oldest",
            SortMode::Name => "Name",
            SortMode::Size => "Size",
            SortMode::Rating => "Rating",
            SortMode::Duration => "Duration",
        };
        let selection_order = self.selected_order_by();
        let selection_sort_increase = self.selected_sort_increase();
        let has_custom_order_target = matches!(
            self.selection,
            SidebarSelection::Folder(_) | SidebarSelection::SmartFolder(_)
        );
        let color_label = self
            .selected_color
            .clone()
            .unwrap_or_else(|| "Color".into());
        let mut camera_counts: BTreeMap<String, usize> = BTreeMap::new();
        for camera in self
            .assets
            .iter()
            .filter_map(|asset| asset.camera.as_deref())
        {
            let camera = camera.trim();
            if !camera.is_empty() {
                *camera_counts.entry(camera.to_string()).or_default() += 1;
            }
        }
        v_flex()
            .w_full()
            .gap_3()
            .px_5()
            .py_4()
            .border_b_1()
            .border_color(rgb(th(0xe4e5e9, 0x343842)))
            .bg(rgb(th(0xffffff, 0x24262d)))
            .child(
                h_flex()
                    .w_full()
                    .items_center()
                    .gap_3()
                    .child(
                        div()
                            .flex_1()
                            .child(Input::new(&self.search_input).cleanable(true)),
                    )
                    .child(
                        Button::new("toggle-ai-search")
                            .outline()
                            .small()
                            .label(if !self.ai_search_pending.is_empty() {
                                "AI…"
                            } else if self.query.to_lowercase().starts_with("ai:") {
                                "AI on"
                            } else {
                                "AI"
                            })
                            .on_click(cx.listener(|this, _, window, cx| {
                                let next = if this.query.to_lowercase().starts_with("ai:") {
                                    this.query.get(3..).unwrap_or_default().trim().to_string()
                                } else if this.query.trim().is_empty() {
                                    "ai:".to_string()
                                } else {
                                    format!("ai: {}", this.query.trim())
                                };
                                this.query = next.clone();
                                this.search_input
                                    .update(cx, |input, cx| input.set_value(next, window, cx));
                                this.spawn_ai_search_tasks(cx);
                                cx.notify();
                            })),
                    )
                    .child(
                        Button::new("toggle-search-scope")
                            .outline()
                            .small()
                            .label(if self.search_all { "All" } else { "Current" })
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.search_all = !this.search_all;
                                this.save_preferences();
                                this.status = if this.search_all {
                                    "Search scope: whole library".into()
                                } else {
                                    "Search scope: current view".into()
                                };
                                cx.notify();
                            })),
                    )
                    .child(
                        Button::new("toggle-url-import")
                            .outline()
                            .small()
                            .label("URL")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.url_import_open = !this.url_import_open;
                                cx.notify();
                            })),
                    )
                    .child(
                        Button::new("import-files")
                            .primary()
                            .small()
                            .label("Import files")
                            .on_click(cx.listener(|this, _, _, cx| this.import_with(false, cx))),
                    )
                    .child(
                        Button::new("import-folder")
                            .secondary()
                            .small()
                            .label("Import folder")
                            .on_click(cx.listener(|this, _, _, cx| this.import_with(true, cx))),
                    )
                    .child(
                        Button::new("cycle-sort")
                            .outline()
                            .small()
                            .label(format!("Sort · {sort_label}"))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.sort_mode = match this.sort_mode {
                                    SortMode::Newest => SortMode::Oldest,
                                    SortMode::Oldest => SortMode::Name,
                                    SortMode::Name => SortMode::Size,
                                    SortMode::Size => SortMode::Rating,
                                    SortMode::Rating => SortMode::Duration,
                                    SortMode::Duration => SortMode::Newest,
                                };
                                this.save_preferences();
                                cx.notify();
                            })),
                    )
                    .children(if has_custom_order_target {
                        vec![
                            Button::new("cycle-selection-order")
                                .outline()
                                .small()
                                .label(format!(
                                    "Order · {}",
                                    selection_order.as_deref().unwrap_or("Default")
                                ))
                                .on_click(
                                    cx.listener(|this, _, _, cx| this.cycle_selection_order(cx)),
                                )
                                .into_any_element(),
                            Button::new("toggle-selection-sort-direction")
                                .outline()
                                .small()
                                .label(if selection_sort_increase {
                                    "Increase"
                                } else {
                                    "Decrease"
                                })
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.toggle_selection_sort_direction(cx)
                                }))
                                .into_any_element(),
                        ]
                    } else {
                        Vec::new()
                    })
                    .child(
                        Button::new("cycle-layout")
                            .outline()
                            .small()
                            .label(format!("Layout · {}", self.layout_mode.label()))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.layout_mode = this.layout_mode.next();
                                this.save_preferences();
                                cx.notify();
                            })),
                    )
                    .child(
                        Button::new("cycle-interface-theme")
                            .outline()
                            .small()
                            .label(interface_theme().name())
                            .on_click(cx.listener(|this, _, _, cx| {
                                let theme = interface_theme().next();
                                set_interface_theme(theme);
                                apply_component_theme(theme.is_dark(), cx);
                                this.save_preferences();
                                cx.notify();
                            })),
                    ),
            )
            .child(
                h_flex()
                    .w_full()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .text_xs()
                            .text_color(rgb(th(0x777d89, 0x9aa1ad)))
                            .child("Palette"),
                    )
                    .children(if self.url_import_open {
                        vec![
                            div()
                                .w(px(260.0))
                                .child(Input::new(&self.url_input).small())
                                .into_any_element(),
                            Button::new("import-url")
                                .secondary()
                                .xsmall()
                                .label("Add URL")
                                .on_click(cx.listener(|this, _, _, cx| this.import_url(cx)))
                                .into_any_element(),
                        ]
                    } else {
                        Vec::new()
                    })
                    .child({
                        let selected = self.selected_color.as_deref() == Some("gray");
                        div()
                            .id("palette-grayscale")
                            .size(px(20.0))
                            .rounded_full()
                            .bg(rgb(0x9e9e9e))
                            .border_2()
                            .border_color(if selected {
                                rgb(th(0x1d4fbe, 0x9fc0ff))
                            } else {
                                rgb(th(0xffffff, 0x24262d))
                            })
                            .cursor_pointer()
                            .on_click(cx.listener(|this, _, window, cx| {
                                let next = (this.selected_color.as_deref() != Some("gray"))
                                    .then(|| "gray".to_string());
                                this.selected_color = next.clone();
                                this.color_filter_input.update(cx, |input, cx| {
                                    input.set_value(next.unwrap_or_default(), window, cx)
                                });
                                this.save_preferences();
                                cx.notify();
                            }))
                    })
                    .children(self.palette_counts().into_iter().enumerate().map(
                        |(index, (color, _))| {
                            let selected = self.selected_color.as_ref() == Some(&color);
                            let parsed = parse_hex(&color).unwrap_or(0x999999);
                            div()
                                .id(("palette", index))
                                .size(px(20.0))
                                .rounded_full()
                                .bg(rgb(parsed))
                                .border_2()
                                .border_color(if selected {
                                    rgb(th(0x1d4fbe, 0x9fc0ff))
                                } else {
                                    rgb(th(0xffffff, 0x24262d))
                                })
                                .cursor_pointer()
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    let next = if this.selected_color.as_ref() == Some(&color) {
                                        None
                                    } else {
                                        Some(color.clone())
                                    };
                                    this.selected_color = next.clone();
                                    this.color_filter_input.update(cx, |input, cx| {
                                        input.set_value(next.unwrap_or_default(), window, cx)
                                    });
                                    this.save_preferences();
                                    cx.notify();
                                }))
                        },
                    ))
                    .child(
                        Button::new("cycle-kind")
                            .outline()
                            .xsmall()
                            .label(self.kind_filter.label())
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.kind_filter = this.kind_filter.next();
                                this.save_preferences();
                                cx.notify();
                            })),
                    )
                    .child(
                        Button::new("cycle-rating")
                            .outline()
                            .xsmall()
                            .label(format!("Rating {}+", self.minimum_rating))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.minimum_rating = match this.minimum_rating {
                                    0 => 1,
                                    1 => 3,
                                    3 => 5,
                                    _ => 0,
                                };
                                this.save_preferences();
                                cx.notify();
                            })),
                    )
                    .child(
                        Button::new("toggle-filter-panel")
                            .outline()
                            .xsmall()
                            .label(if self.filter_panel_open {
                                "Hide filters"
                            } else {
                                "Filters"
                            })
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.filter_panel_open = !this.filter_panel_open;
                                this.save_preferences();
                                cx.notify();
                            })),
                    )
                    .child(
                        Button::new("zoom-out")
                            .ghost()
                            .xsmall()
                            .label("−")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.card_width = (this.card_width - 24.0).max(112.0);
                                this.save_preferences();
                                cx.notify();
                            })),
                    )
                    .child(Button::new("zoom-in").ghost().xsmall().label("+").on_click(
                        cx.listener(|this, _, _, cx| {
                            this.card_width = (this.card_width + 24.0).min(320.0);
                            this.save_preferences();
                            cx.notify();
                        }),
                    ))
                    .child(
                        Button::new("clear-color")
                            .ghost()
                            .xsmall()
                            .label(color_label)
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.selected_color = None;
                                this.color_filter_input
                                    .update(cx, |input, cx| input.set_value("", window, cx));
                                this.save_preferences();
                                cx.notify();
                            })),
                    ),
            )
            .children(if self.filter_panel_open {
                vec![
                    h_flex()
                        .w_full()
                        .items_center()
                        .gap_2()
                        .flex_wrap()
                        .child(
                            div()
                                .w(px(92.0))
                                .child(Input::new(&self.color_filter_input).small()),
                        )
                        .child(
                            Button::new("cycle-color-accuracy")
                                .outline()
                                .xsmall()
                                .label(format!("±{}", self.color_accuracy.round() as u32))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.color_accuracy = match this.color_accuracy.round() as u32 {
                                        5 => 10.0,
                                        10 => 20.0,
                                        20 => 30.0,
                                        30 => 40.0,
                                        _ => 5.0,
                                    };
                                    this.save_preferences();
                                    cx.notify();
                                })),
                        )
                        .child(
                            Button::new("cycle-exact-rating")
                                .outline()
                                .xsmall()
                                .label(
                                    self.exact_rating
                                        .map(|rating| format!("Rating ={rating}"))
                                        .unwrap_or_else(|| "Exact rating".into()),
                                )
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.exact_rating = match this.exact_rating {
                                        None => Some(0),
                                        Some(0) => Some(1),
                                        Some(1) => Some(2),
                                        Some(2) => Some(3),
                                        Some(3) => Some(4),
                                        Some(4) => Some(5),
                                        _ => None,
                                    };
                                    this.save_preferences();
                                    cx.notify();
                                })),
                        )
                        .child(
                            Button::new("cycle-shape-filter")
                                .outline()
                                .xsmall()
                                .label(self.shape_filter.label())
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.shape_filter = this.shape_filter.next();
                                    this.save_preferences();
                                    cx.notify();
                                })),
                        )
                        .child(
                            Button::new("cycle-annotation-filter")
                                .outline()
                                .xsmall()
                                .label(self.annotation_filter.label())
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.annotation_filter = this.annotation_filter.next();
                                    this.save_preferences();
                                    cx.notify();
                                })),
                        )
                        .child(
                            Button::new("cycle-font-filter")
                                .outline()
                                .xsmall()
                                .label(self.font_filter.label())
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.font_filter = this.font_filter.next();
                                    this.save_preferences();
                                    cx.notify();
                                })),
                        )
                        .child(
                            Button::new("toggle-camera-picker")
                                .outline()
                                .xsmall()
                                .label(if self.selected_cameras.is_empty() {
                                    format!("Cameras · {}", camera_counts.len())
                                } else {
                                    format!("Cameras · {}", self.selected_cameras.len())
                                })
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.camera_picker_open = !this.camera_picker_open;
                                    cx.notify();
                                })),
                        )
                        .child(
                            Button::new("toggle-shape-filter-mode")
                                .outline()
                                .xsmall()
                                .label(if self.shape_filter_exclude {
                                    "Shape: exclude"
                                } else {
                                    "Shape: include"
                                })
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.shape_filter_exclude = !this.shape_filter_exclude;
                                    this.save_preferences();
                                    cx.notify();
                                })),
                        )
                        .child(
                            Button::new("toggle-annotation-filter-mode")
                                .outline()
                                .xsmall()
                                .label(if self.annotation_filter_exclude {
                                    "Notes: exclude"
                                } else {
                                    "Notes: include"
                                })
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.annotation_filter_exclude =
                                        !this.annotation_filter_exclude;
                                    this.save_preferences();
                                    cx.notify();
                                })),
                        )
                        .child(
                            Button::new("toggle-advanced-filter-mode")
                                .outline()
                                .xsmall()
                                .label(if self.advanced_filter_exclude {
                                    "Exclude matches"
                                } else {
                                    "Include matches"
                                })
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.advanced_filter_exclude = !this.advanced_filter_exclude;
                                    this.save_preferences();
                                    cx.notify();
                                })),
                        )
                        .child(
                            div()
                                .w(px(170.0))
                                .child(Input::new(&self.duration_filter_input).small()),
                        )
                        .child(
                            div()
                                .w(px(180.0))
                                .child(Input::new(&self.size_filter_input).small()),
                        )
                        .child(
                            div()
                                .w(px(150.0))
                                .child(Input::new(&self.bpm_filter_input).small()),
                        )
                        .child(
                            div()
                                .w(px(180.0))
                                .child(Input::new(&self.camera_filter_input).small()),
                        )
                        .child(
                            div()
                                .w(px(190.0))
                                .child(Input::new(&self.note_filter_input).small()),
                        )
                        .child(
                            div()
                                .w(px(180.0))
                                .child(Input::new(&self.url_filter_input).small()),
                        )
                        .child(
                            div()
                                .w(px(190.0))
                                .child(Input::new(&self.width_filter_input).small()),
                        )
                        .child(
                            div()
                                .w(px(190.0))
                                .child(Input::new(&self.height_filter_input).small()),
                        )
                        .child(
                            div()
                                .w(px(230.0))
                                .child(Input::new(&self.imported_date_filter_input).small()),
                        )
                        .child(
                            div()
                                .w(px(260.0))
                                .child(Input::new(&self.modified_date_filter_input).small()),
                        )
                        .child(
                            Button::new("clear-advanced-filters")
                                .ghost()
                                .xsmall()
                                .label("Clear filters")
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.shape_filter = ShapeFilter::Any;
                                    this.shape_filter_exclude = false;
                                    this.annotation_filter_exclude = false;
                                    this.font_filter = FontFilter::Any;
                                    this.advanced_filter_exclude = false;
                                    this.save_preferences();
                                    this.duration_filter.clear();
                                    this.size_filter.clear();
                                    this.bpm_filter.clear();
                                    this.camera_filter.clear();
                                    this.selected_cameras.clear();
                                    this.note_filter.clear();
                                    this.url_filter.clear();
                                    this.width_filter.clear();
                                    this.height_filter.clear();
                                    this.imported_date_filter.clear();
                                    this.modified_date_filter.clear();
                                    for input in [
                                        &this.duration_filter_input,
                                        &this.size_filter_input,
                                        &this.bpm_filter_input,
                                        &this.camera_filter_input,
                                        &this.note_filter_input,
                                        &this.url_filter_input,
                                        &this.width_filter_input,
                                        &this.height_filter_input,
                                        &this.imported_date_filter_input,
                                        &this.modified_date_filter_input,
                                    ] {
                                        input.update(cx, |input, cx| {
                                            input.set_value("", window, cx)
                                        });
                                    }
                                    cx.notify();
                                })),
                        )
                        .into_any_element(),
                    if self.camera_picker_open {
                        h_flex()
                            .w_full()
                            .items_center()
                            .gap_1()
                            .flex_wrap()
                            .children(camera_counts.iter().enumerate().map(
                                |(index, (camera, count))| {
                                    let selected =
                                        self.selected_cameras.iter().any(|value| value == camera);
                                    let camera_value = camera.clone();
                                    let button = if selected {
                                        Button::new(("camera-filter-option", index)).primary()
                                    } else {
                                        Button::new(("camera-filter-option", index)).outline()
                                    };
                                    button
                                        .xsmall()
                                        .label(format!("{camera} · {count}"))
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            if let Some(position) = this
                                                .selected_cameras
                                                .iter()
                                                .position(|value| value == &camera_value)
                                            {
                                                this.selected_cameras.remove(position);
                                            } else {
                                                this.selected_cameras.push(camera_value.clone());
                                            }
                                            this.save_preferences();
                                            cx.notify();
                                        }))
                                        .into_any_element()
                                },
                            ))
                            .into_any_element()
                    } else {
                        div().into_any_element()
                    },
                ]
            } else {
                Vec::new()
            })
            .into_any_element()
    }

    fn card_details_height(&self) -> f32 {
        match (self.show_card_names, self.show_card_metadata) {
            (true, true) => 108.0,
            (true, false) | (false, true) => 76.0,
            (false, false) => 42.0,
        }
    }

    fn asset_card(&self, asset: Asset, index: usize, cx: &mut Context<Self>) -> AnyElement {
        let art_height = if self.layout_mode == LayoutMode::Waterfall {
            let ratio = match (asset.width, asset.height) {
                (Some(width), Some(height)) if width > 0 => height as f32 / width as f32,
                _ => 0.727,
            };
            px((self.card_width * ratio).clamp(104.0, 320.0))
        } else {
            px(self.card_width * 0.727)
        };
        self.asset_card_layout(asset, index, px(self.card_width), art_height, None, cx)
    }

    fn asset_card_layout(
        &self,
        asset: Asset,
        index: usize,
        card_width: Pixels,
        art_height: Pixels,
        flex_ratio: Option<f32>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let selected = self.selected_asset.as_ref() == Some(&asset.id)
            || self.selected_assets.contains(&asset.id);
        let id = asset.id.clone();
        let drop_target_id = asset.id.clone();
        let title = asset.name.clone();
        let mut drag_ids = self.selected_ids();
        if !drag_ids.iter().any(|id| id == &asset.id) {
            drag_ids.clear();
            drag_ids.push(asset.id.clone());
        }
        let drag_label = if drag_ids.len() > 1 {
            format!("{} assets", drag_ids.len())
        } else {
            title.clone()
        };
        let drag = AssetDrag::new(drag_ids, index, drag_label);
        let detail = if let Some(duration) = asset.duration_seconds {
            let mut detail = format_duration(duration);
            if let Some(bpm) = asset.bpm {
                detail.push_str(&format!(" · {bpm:.0} BPM"));
            }
            detail
        } else if asset.width.is_some() && asset.height.is_some() {
            format!("{}×{}", asset.width.unwrap(), asset.height.unwrap())
        } else {
            format_size(asset.size_bytes)
        };
        let pinned_in_folder = self
            .selected_folder_entry()
            .is_some_and(|entry| asset.pinned.contains_key(&entry.id));
        let mut meta = format!(
            "{}{} · {}",
            if pinned_in_folder { "PIN · " } else { "" },
            asset.kind(),
            detail
        );
        if self.show_card_annotations
            && let Some((count, rectangles)) = self.card_annotation_counts.borrow().get(&asset.id)
            && *count > 0
        {
            meta.push_str(&format!(" · {count} annotations/{rectangles} rects"));
        }
        let art = artwork(&asset, card_width, art_height, false);
        let card = v_flex()
            .id(("asset", index))
            .rounded_lg()
            .overflow_hidden()
            .bg(rgb(th(0xffffff, 0x24262d)))
            .border_1()
            .border_color(if selected {
                rgb(0x3975f5)
            } else {
                rgb(th(0xe5e6eb, 0x343842))
            })
            .shadow_sm()
            .cursor_pointer()
            .hover(|this| this.border_color(rgb(0xaeb8c8)).shadow_md())
            .on_drag(drag, |info, position, _, cx| {
                cx.new(|_| info.clone().position(position))
            })
            .on_drop(cx.listener(move |this, drag: &AssetDrag, _, cx| {
                this.reorder_manual_assets(
                    drag.asset_ids.clone(),
                    drag.source_index,
                    drop_target_id.clone(),
                    cx,
                );
            }))
            .on_mouse_down(
                gpui::MouseButton::Right,
                cx.listener({
                    let id = id.clone();
                    move |this, event: &gpui::MouseDownEvent, window, cx| {
                        this.open_asset_context_menu(id.clone(), event.position, window, cx);
                    }
                }),
            )
            .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                let modifiers = event.modifiers();
                this.select_asset(
                    id.clone(),
                    modifiers.control || modifiers.platform,
                    modifiers.shift,
                    window,
                    cx,
                );
                if event.click_count() >= 2 {
                    this.preview_open = true;
                    cx.notify();
                }
            }))
            .child(art)
            .child(
                v_flex()
                    .gap(px(4.0))
                    .p_3()
                    .children(self.show_card_names.then(|| {
                        div()
                            .text_sm()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(rgb(th(0x252830, 0xe8ebef)))
                            .text_ellipsis()
                            .child(title)
                            .into_any_element()
                    }))
                    .children(self.show_card_metadata.then(|| {
                        div()
                            .text_xs()
                            .text_color(rgb(th(0x858a95, 0xa3a9b4)))
                            .child(meta)
                            .into_any_element()
                    }))
                    .children(self.show_card_metadata.then(|| {
                        h_flex()
                            .gap_1()
                            .children(asset.palette.iter().take(4).filter_map(|color| {
                                parse_hex(color).map(|parsed| {
                                    div()
                                        .size(px(10.0))
                                        .rounded_full()
                                        .bg(rgb(parsed))
                                        .into_any_element()
                                })
                            }))
                            .into_any_element()
                    })),
            );
        let card = if let Some(ratio) = flex_ratio {
            card.flex_grow(ratio).flex_basis(card_width)
        } else {
            card.w(card_width)
        };
        card.into_any_element()
    }

    fn grid(&self, assets: &[Asset], window: &Window, cx: &mut Context<Self>) -> AnyElement {
        if assets.is_empty() {
            return v_flex()
                .size_full()
                .items_center()
                .justify_center()
                .gap_3()
                .child(div().text_2xl().font_weight(FontWeight::SEMIBOLD).text_color(rgb(0x2b2e35)).child("Build your reference library"))
                .child(div().text_sm().text_color(rgb(th(0x7c828e, 0xa0a7b2))).child("Import images, videos, fonts and design files. Aerie copies them into an open library you control."))
                .child(
                    Button::new("empty-import")
                        .primary()
                        .label("Import files")
                        .on_click(cx.listener(|this, _, _, cx| this.import_with(false, cx))),
                )
                .into_any_element();
        }

        let panel_width = 42.0
            + if self.show_sidebar { 252.0 } else { 0.0 }
            + if self.show_inspector { 322.0 } else { 0.0 };
        let available_width = (window.viewport_size().width.as_f32() - panel_width).max(420.0);
        match self.layout_mode {
            LayoutMode::Grid => {
                let column_count = ((available_width - 40.0) / (self.card_width + 16.0))
                    .floor()
                    .max(1.0) as usize;
                let row_height = self.card_width * 0.727 + self.card_details_height();
                let grid_assets = assets.to_vec();
                let row_count = grid_assets.len().div_ceil(column_count);
                div()
                    .size_full()
                    .p_5()
                    .child(
                        uniform_list(
                            "asset-grid-rows",
                            row_count,
                            cx.processor(move |this, range: std::ops::Range<usize>, _, cx| {
                                range
                                    .map(|row_index| {
                                        let start = row_index * column_count;
                                        let end =
                                            ((row_index + 1) * column_count).min(grid_assets.len());
                                        h_flex()
                                            .id(("asset-grid-row", row_index))
                                            .h(px(row_height))
                                            .gap_4()
                                            .children((start..end).filter_map(|index| {
                                                grid_assets
                                                    .get(index)
                                                    .cloned()
                                                    .map(|asset| this.asset_card(asset, index, cx))
                                            }))
                                            .into_any_element()
                                    })
                                    .collect::<Vec<_>>()
                            }),
                        )
                        .size_full(),
                    )
                    .into_any_element()
            }
            LayoutMode::Waterfall => {
                let column_count =
                    (((available_width - 40.0) / (self.card_width + 16.0)).floor() as usize).max(2);
                let band_height = 720.0_f32;
                let gap = 16.0_f32;
                let mut column_heights = vec![0.0_f32; column_count];
                let mut positioned = Vec::with_capacity(assets.len());
                for (index, asset) in assets.iter().cloned().enumerate() {
                    let ratio = match (asset.width, asset.height) {
                        (Some(width), Some(height)) if width > 0 => height as f32 / width as f32,
                        _ => 0.727,
                    };
                    let art_height = (self.card_width * ratio).clamp(104.0, 320.0);
                    let estimated = art_height + self.card_details_height();
                    let column = column_heights
                        .iter()
                        .enumerate()
                        .min_by(|(_, a), (_, b)| a.total_cmp(b))
                        .map(|(index, _)| index)
                        .unwrap_or(0);
                    let top = column_heights[column];
                    column_heights[column] += estimated + gap;
                    positioned.push((index, asset, column, top, estimated));
                }
                let content_height = column_heights.iter().copied().fold(0.0, f32::max);
                let row_count = ((content_height / band_height).ceil() as usize).max(1);
                let mut rows: Vec<Vec<(usize, Asset, usize, f32, f32)>> =
                    vec![Vec::new(); row_count];
                for item in positioned {
                    let band = ((item.3 / band_height).floor() as usize).min(row_count - 1);
                    rows[band].push(item);
                }
                let mut hasher = DefaultHasher::new();
                assets.len().hash(&mut hasher);
                self.card_width.to_bits().hash(&mut hasher);
                column_count.hash(&mut hasher);
                for asset in assets.iter() {
                    asset.id.hash(&mut hasher);
                    asset.width.hash(&mut hasher);
                    asset.height.hash(&mut hasher);
                }
                let signature = hasher.finish();
                if self.waterfall_layout_signature.get() != signature {
                    self.waterfall_list_state.reset(row_count);
                    self.waterfall_layout_signature.set(signature);
                }
                let state = self.waterfall_list_state.clone();
                div()
                    .size_full()
                    .p_5()
                    .child(
                        gpui::list(
                            state,
                            cx.processor(move |this, row_index, _, cx| {
                                rows.get(row_index)
                                    .map(|row: &Vec<(usize, Asset, usize, f32, f32)>| {
                                        div()
                                            .relative()
                                            .w_full()
                                            .h(px(band_height))
                                            .children(row.iter().cloned().map(
                                                |(index, asset, column, top, _)| {
                                                    div()
                                                        .absolute()
                                                        .left(px(
                                                            column as f32 * (this.card_width + gap)
                                                        ))
                                                        .top(px(
                                                            top - row_index as f32 * band_height
                                                        ))
                                                        .child(this.asset_card(asset, index, cx))
                                                        .into_any_element()
                                                },
                                            ))
                                            .into_any_element()
                                    })
                                    .unwrap_or_else(|| div().into_any_element())
                            }),
                        )
                        .size_full(),
                    )
                    .into_any_element()
            }
            LayoutMode::Justified => {
                let target_art_height = (self.card_width * 0.68).clamp(96.0, 176.0);
                let mut rows: Vec<Vec<(usize, Asset, f32)>> = vec![Vec::new()];
                let mut row_ratio = 0.0_f32;
                for (index, asset) in assets.iter().cloned().enumerate() {
                    let ratio = match (asset.width, asset.height) {
                        (Some(width), Some(height)) if width > 0 && height > 0 => {
                            (width as f32 / height as f32).clamp(0.45, 3.2)
                        }
                        _ => 1.375,
                    };
                    if row_ratio * target_art_height > available_width - 60.0
                        && !rows.last().is_none_or(|row| row.is_empty())
                    {
                        rows.push(Vec::new());
                        row_ratio = 0.0;
                    }
                    row_ratio += ratio;
                    rows.last_mut().unwrap().push((index, asset, ratio));
                }
                rows.retain(|row| !row.is_empty());
                let row_height = target_art_height + self.card_details_height();
                let row_count = rows.len();
                div()
                    .size_full()
                    .p_5()
                    .child(
                        uniform_list(
                            "asset-justified-rows",
                            row_count,
                            cx.processor(move |this, range: std::ops::Range<usize>, _, cx| {
                                range
                                    .filter_map(|row_index| {
                                        rows.get(row_index).map(|row| {
                                            let total_ratio: f32 =
                                                row.iter().map(|(_, _, ratio)| ratio).sum();
                                            let row_width = (available_width - 40.0).max(240.0);
                                            let gap_width =
                                                16.0 * row.len().saturating_sub(1) as f32;
                                            h_flex()
                                                .id(("asset-justified-row", row_index))
                                                .h(px(row_height))
                                                .w_full()
                                                .gap_4()
                                                .children(row.iter().cloned().map(
                                                    |(index, asset, ratio)| {
                                                        this.asset_card_layout(
                                                            asset,
                                                            index,
                                                            px(((row_width - gap_width) * ratio
                                                                / total_ratio)
                                                                .max(32.0)),
                                                            px(target_art_height),
                                                            None,
                                                            cx,
                                                        )
                                                    },
                                                ))
                                                .into_any_element()
                                        })
                                    })
                                    .collect::<Vec<_>>()
                            }),
                        )
                        .size_full(),
                    )
                    .into_any_element()
            }
            LayoutMode::List => {
                let list_assets = assets.to_vec();
                div()
                    .size_full()
                    .p_2()
                    .child(
                        uniform_list(
                            "asset-list-rows",
                            list_assets.len(),
                            cx.processor(move |this, range: std::ops::Range<usize>, _, cx| {
                                range
                                    .filter_map(|index| {
                                        list_assets
                                            .get(index)
                                            .cloned()
                                            .map(|asset| this.asset_list_row(asset, index, cx))
                                    })
                                    .collect::<Vec<_>>()
                            }),
                        )
                        .size_full(),
                    )
                    .into_any_element()
            }
        }
    }

    fn asset_list_row(&self, asset: Asset, index: usize, cx: &mut Context<Self>) -> AnyElement {
        let id = asset.id.clone();
        let selected = self.selected_asset.as_ref() == Some(&asset.id)
            || self.selected_assets.contains(&asset.id);
        let dimensions = match (asset.width, asset.height) {
            (Some(width), Some(height)) => format!("{width}×{height}"),
            _ => "—".into(),
        };
        h_flex()
            .id(("asset-list", index))
            .w_full()
            .h(px(64.0))
            .px_2()
            .rounded_lg()
            .items_center()
            .gap_3()
            .bg(rgb(th(0xffffff, 0x24262d)))
            .border_1()
            .border_color(if selected {
                rgb(0x3975f5)
            } else {
                rgb(th(0xe5e6eb, 0x343842))
            })
            .cursor_pointer()
            .hover(|this| this.border_color(rgb(0xaeb8c8)).shadow_sm())
            .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                let modifiers = event.modifiers();
                this.select_asset(
                    id.clone(),
                    modifiers.control || modifiers.platform,
                    modifiers.shift,
                    window,
                    cx,
                );
                if event.click_count() >= 2 {
                    this.preview_open = true;
                    cx.notify();
                }
            }))
            .child(artwork(&asset, px(48.0), px(48.0), false))
            .child(
                v_flex()
                    .w(px(270.0))
                    .gap(px(2.0))
                    .child(
                        div()
                            .text_sm()
                            .font_weight(FontWeight::MEDIUM)
                            .text_ellipsis()
                            .child(asset.name.clone()),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(rgb(th(0x858a95, 0xa3a9b4)))
                            .child(format!("{} · {}", asset.kind(), dimensions)),
                    ),
            )
            .child(
                div()
                    .flex_1()
                    .text_xs()
                    .text_color(rgb(th(0x6f7480, 0x969da8)))
                    .text_ellipsis()
                    .child(if asset.tags.is_empty() {
                        "No tags".into()
                    } else {
                        asset.tags.join(", ")
                    }),
            )
            .child(
                div()
                    .w(px(74.0))
                    .text_xs()
                    .text_color(rgb(th(0x858a95, 0xa3a9b4)))
                    .child(format_size(asset.size_bytes)),
            )
            .child(
                div()
                    .w(px(44.0))
                    .text_xs()
                    .text_color(rgb(th(0x858a95, 0xa3a9b4)))
                    .child(format!("{}★", asset.rating)),
            )
            .into_any_element()
    }

    fn inspector(&self, cx: &mut Context<Self>) -> AnyElement {
        let panel = v_flex()
            .id("inspector-panel")
            .w(px(322.0))
            .h_full()
            .flex_shrink_0()
            .bg(rgb(th(0xfbfbfc, 0x24262d)))
            .border_l_1()
            .border_color(rgb(th(0xe2e3e8, 0x3a3e47)))
            .p_4()
            .gap_4()
            .overflow_y_scroll();

        let Some(asset) = self.selected().cloned() else {
            return panel
                .items_center()
                .justify_center()
                .child(
                    div()
                        .text_sm()
                        .text_color(rgb(th(0x878c96, 0xa3a9b4)))
                        .text_center()
                        .child(
                            "Select an asset to inspect metadata, tags, folders, notes and rating.",
                        ),
                )
                .into_any_element();
        };

        let preview = artwork(&asset, px(288.0), px(190.0), true);
        let dimensions = match (asset.width, asset.height) {
            (Some(width), Some(height)) => format!("{width}×{height}"),
            _ => "—".into(),
        };
        let id = asset.id.clone();
        let in_trash = self.selection == SidebarSelection::Trash;
        let selection_count = self.selected_ids().len();
        let comments = self
            .library
            .as_ref()
            .and_then(|library| library.comments(&asset.id).ok())
            .unwrap_or_default();
        let tag_query = self.tag_input.read(cx).value().trim().to_lowercase();
        let tag_suggestions = if tag_query.is_empty() {
            Vec::new()
        } else {
            self.tag_counts()
                .into_iter()
                .filter(|(tag, _)| {
                    tag.to_lowercase().contains(&tag_query)
                        && !asset.tags.iter().any(|existing| existing == tag)
                })
                .take(4)
                .map(|(tag, _)| tag)
                .collect::<Vec<_>>()
        };
        let folder_query = self.folder_input.read(cx).value().trim().to_lowercase();
        let folder_suggestions = if folder_query.is_empty() {
            Vec::new()
        } else {
            self.folder_counts()
                .into_iter()
                .filter(|(folder, _)| {
                    folder.to_lowercase().contains(&folder_query)
                        && !asset.folders.iter().any(|existing| existing == folder)
                })
                .take(4)
                .map(|(folder, _)| folder)
                .collect::<Vec<_>>()
        };
        let open_asset = asset.clone();
        let playable = asset.is_audio() || asset.is_video();
        let plugin_page = aerie::plugins::preview_page_for_extension(&asset.extension, "viewer")
            .or_else(|| aerie::plugins::preview_page_for_extension(&asset.extension, "inspector"));
        let font_active = asset.is_font()
            && dirs::home_dir().is_some_and(|home| {
                home.join(".local/share/fonts/aerie")
                    .join(format!("{}.{}", asset.id, asset.extension))
                    .exists()
            });
        let pin_label = self.selected_folder_entry().map(|entry| {
            let ids = self.selected_ids();
            if !ids.is_empty()
                && ids.iter().all(|id| {
                    self.assets
                        .iter()
                        .find(|asset| asset.id == *id)
                        .is_some_and(|asset| asset.pinned.contains_key(&entry.id))
                })
            {
                "Unpin"
            } else {
                "Pin"
            }
        });
        let (asset_can_undo_edit, asset_can_redo_edit) = if asset.is_image() {
            self.library
                .as_ref()
                .and_then(|library| library.image_edit_history_state(&asset.id).ok())
                .unwrap_or((false, false))
        } else {
            (false, false)
        };
        let can_undo_edit = asset_can_undo_edit || !self.operation_undo.is_empty();
        let can_redo_edit = asset_can_redo_edit || !self.operation_redo.is_empty();

        panel
            .child(preview)
            .child(
                v_flex()
                    .gap(px(3.0))
                    .child(
                        div()
                            .text_lg()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgb(th(0x20232a, 0xe8eaf0)))
                            .text_ellipsis()
                            .child(asset.name.clone()),
                    )
                    .child(div().text_xs().text_color(rgb(th(0x828792, 0x9aa1ad))).child(format!(
                        "{} · {} · {}{}",
                        asset.kind(),
                        asset.extension.to_uppercase(),
                        format_size(asset.size_bytes),
                        if selection_count > 1 {
                            format!(" · {selection_count} selected")
                        } else {
                            String::new()
                        }
                    ))),
            )
            .child(
                v_flex()
                    .gap_2()
                    .child(section_label("Rename"))
                    .child(Input::new(&self.rename_input).small())
                    .child(
                        Button::new("rename-assets")
                            .secondary()
                            .xsmall()
                            .label("Apply rename")
                            .on_click(cx.listener(|this, _, _, cx| this.rename_selected(cx))),
                    ),
            )
            .child(v_flex().gap_2().child(section_label("Rating")).child(
                h_flex().gap_1().children((1..=5).map(|rating| {
                    let active = asset.rating >= rating;
                    div()
                        .id(("rating", rating as usize))
                        .size(px(22.0))
                        .rounded_full()
                        .border_1()
                        .border_color(if active { rgb(0xe2a917) } else { rgb(th(0xd8dbe1, 0x454b58)) })
                        .bg(if active { rgb(0xffc94d) } else { rgb(th(0xf6f7f9, 0x24272e)) })
                        .cursor_pointer()
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.mutate_selected(cx, |asset| {
                                asset.rating = if asset.rating == rating { 0 } else { rating };
                            });
                        }))
                })),
            ))
            .child(
                v_flex()
                    .gap_2()
                    .child(section_label("Tags"))
                    .child(self.editable_badges(asset.tags.clone(), true, 0xe8eefc, 0x1d4fbe, cx))
                    .child(Input::new(&self.tag_input).small())
                    .child(
                        h_flex()
                            .gap_1()
                            .flex_wrap()
                            .children(tag_suggestions.into_iter().map(|tag| {
                                let value = tag.clone();
                                div()
                                    .id(SharedString::from(format!("tag-suggestion-{tag}")))
                                    .px_2()
                                    .h(px(22.0))
                                    .rounded_full()
                                    .flex()
                                    .items_center()
                                    .bg(rgb(th(0xeef2fb, 0x2d3749)))
                                    .text_xs()
                                    .text_color(rgb(th(0x3866b8, 0x8fb5ff)))
                                    .cursor_pointer()
                                    .hover(|row| row.bg(rgb(th(0xdfe8fa, 0x2d466f))))
                                    .child(tag)
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.add_tag_value(value.clone(), cx)
                                    }))
                                    .into_any_element()
                            })),
                    )
                    .child(
                        h_flex()
                            .gap_1()
                            .flex_wrap()
                            .child(
                                Button::new("add-tag")
                                    .secondary()
                                    .xsmall()
                                    .label("Add")
                                    .on_click(cx.listener(|this, _, _, cx| this.add_tag(cx))),
                            )
                            .child(
                                Button::new("copy-tags")
                                    .ghost()
                                    .xsmall()
                                    .label("Copy")
                                    .on_click(cx.listener(|this, _, _, cx| this.copy_tags(cx))),
                            )
                            .child(
                                Button::new("paste-tags")
                                    .ghost()
                                    .xsmall()
                                    .label("Paste")
                                    .on_click(cx.listener(|this, _, _, cx| this.paste_tags(cx))),
                            )
                            .child(
                                Button::new("clear-tags")
                                    .ghost()
                                    .xsmall()
                                    .label("Clear")
                                    .on_click(cx.listener(|this, _, _, cx| this.clear_tags(cx))),
                            ),
                    ),
            )
            .child(
                v_flex()
                    .gap_2()
                    .child(section_label("Folders"))
                    .child(self.editable_badges(
                        asset.folders.clone(),
                        false,
                        0xeaf6ec,
                        0x27723a,
                        cx,
                    ))
                    .child(Input::new(&self.folder_input).small())
                    .child(h_flex().gap_1().flex_wrap().children(
                        folder_suggestions.into_iter().map(|folder| {
                            let value = folder.clone();
                            div()
                                .id(SharedString::from(format!("folder-suggestion-{folder}")))
                                .px_2()
                                .h(px(22.0))
                                .rounded_full()
                                .flex()
                                .items_center()
                                .bg(rgb(0xecf6ef))
                                .text_xs()
                                .text_color(rgb(0x317346))
                                .cursor_pointer()
                                .hover(|row| row.bg(rgb(th(0xdff0e5, 0x214733))))
                                .child(folder)
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.add_folder_value(value.clone(), cx)
                                }))
                                .into_any_element()
                        }),
                    ))
                    .child(
                        h_flex()
                            .gap_1()
                            .flex_wrap()
                            .child(
                                Button::new("add-folder")
                                    .secondary()
                                    .xsmall()
                                    .label("Add")
                                    .on_click(cx.listener(|this, _, _, cx| this.add_folder(cx))),
                            )
                            .child(
                                Button::new("move-folder")
                                    .outline()
                                    .xsmall()
                                    .label("Move")
                                    .on_click(
                                        cx.listener(|this, _, _, cx| this.move_to_folder(cx)),
                                    ),
                            )
                            .child(
                                Button::new("copy-folders")
                                    .ghost()
                                    .xsmall()
                                    .label("Copy")
                                    .on_click(cx.listener(|this, _, _, cx| this.copy_folders(cx))),
                            )
                            .child(
                                Button::new("paste-folders")
                                    .ghost()
                                    .xsmall()
                                    .label("Paste")
                                    .on_click(cx.listener(|this, _, _, cx| this.paste_folders(cx))),
                            )
                            .child(
                                Button::new("clear-folders")
                                    .ghost()
                                    .xsmall()
                                    .label("Clear")
                                    .on_click(cx.listener(|this, _, _, cx| this.clear_folders(cx))),
                            )
                            .children(if matches!(self.selection, SidebarSelection::Folder(_)) {
                                vec![
                                    Button::new("set-folder-cover")
                                        .ghost()
                                        .xsmall()
                                        .label("Set cover")
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.set_selected_folder_cover(cx)
                                        }))
                                        .into_any_element(),
                                ]
                            } else {
                                Vec::new()
                            })
                            .children(pin_label.map(|label| {
                                Button::new("toggle-pin")
                                    .ghost()
                                    .xsmall()
                                    .label(label)
                                    .on_click(
                                        cx.listener(|this, _, _, cx| this.toggle_pin_selected(cx)),
                                    )
                                    .into_any_element()
                            })),
                    ),
            )
            .child(
                v_flex()
                    .gap_2()
                    .child(section_label("Annotation"))
                    .child(Input::new(&self.notes_input).small())
                    .child(
                        Button::new("save-note")
                            .secondary()
                            .xsmall()
                            .label("Save note")
                            .on_click(cx.listener(|this, _, _, cx| this.save_notes(cx))),
                    ),
            )
            .child(
                v_flex()
                    .gap_2()
                    .child(section_label("Comments"))
                    .children(if comments.is_empty() {
                        vec![
                            div()
                                .text_xs()
                                .text_color(rgb(th(0x9297a1, 0xa6adb8)))
                                .child("No comments yet")
                                .into_any_element(),
                        ]
                    } else {
                        comments
                            .iter()
                            .map(|comment| {
                                let comment_duration = comment.duration;
                                v_flex()
                                    .gap(px(2.0))
                                    .p_2()
                                    .rounded_md()
                                    .bg(rgb(th(0xf3f4f7, 0x292c33)))
                                    .child(div().text_sm().child(comment.text.clone()))
                                    .child(
                                        h_flex()
                                            .items_center()
                                            .justify_between()
                                            .child(
                                                div()
                                                    .id(SharedString::from(format!(
                                                        "comment-time-{}",
                                                        comment.id
                                                    )))
                                                    .text_xs()
                                                    .text_color(rgb(th(0x878d98, 0xa3a9b4)))
                                                    .cursor_pointer()
                                                    .hover(|row| row.text_color(rgb(th(0x3866b8, 0x8fb5ff))))
                                                    .child(format!(
                                                        "{}{}",
                                                        comment
                                                            .duration
                                                            .map(|duration| format!(
                                                                "{} · ",
                                                                format_duration(duration)
                                                            ))
                                                            .unwrap_or_default(),
                                                        comment.created_at.format("%Y/%m/%d %H:%M")
                                                    ))
                                                    .on_click(cx.listener(move |this, _, _, cx| {
                                                        if let Some(duration) = comment_duration {
                                                            this.seek_playback_position(duration, cx);
                                                        }
                                                    })),
                                            )
                                            .child(
                                                h_flex()
                                                    .gap_1()
                                                    .child(
                                                        Button::new(SharedString::from(format!(
                                                            "edit-comment-{}",
                                                            comment.id
                                                        )))
                                                        .ghost()
                                                        .xsmall()
                                                        .label("Edit")
                                                        .on_click(cx.listener({
                                                            let id = comment.id.clone();
                                                            let text = comment.text.clone();
                                                            move |this, _, window, cx| {
                                                                this.edit_comment(
                                                                    id.clone(),
                                                                    text.clone(),
                                                                    window,
                                                                    cx,
                                                                )
                                                            }
                                                        })),
                                                    )
                                                    .child(
                                                        Button::new(SharedString::from(format!(
                                                            "remove-comment-{}",
                                                            comment.id
                                                        )))
                                                        .ghost()
                                                        .xsmall()
                                                        .label("Delete")
                                                        .on_click(cx.listener({
                                                            let id = comment.id.clone();
                                                            move |this, _, _, cx| {
                                                                this.remove_comment(id.clone(), cx)
                                                            }
                                                        })),
                                                    ),
                                            ),
                                    )
                                    .into_any_element()
                            })
                            .collect::<Vec<_>>()
                    })
                    .child(Input::new(&self.comment_input).small())
                    .child(
                        Button::new("add-comment")
                            .secondary()
                            .xsmall()
                            .label(if self.editing_comment.is_some() {
                                "Update comment"
                            } else {
                                "Add comment"
                            })
                            .on_click(
                                cx.listener(|this, _, window, cx| this.add_comment(window, cx)),
                            ),
                    ),
            )
            .child(
                v_flex()
                    .gap(px(5.0))
                    .child(section_label("Metadata"))
                    .child(meta_row("Dimensions", dimensions))
                    .child(meta_row("Size", format_size(asset.size_bytes)))
                    .children(asset.duration_seconds.map(|duration| {
                        meta_row("Duration", format_duration(duration)).into_any_element()
                    }))
                    .children(
                        asset
                            .bpm
                            .map(|bpm| meta_row("BPM", format!("{bpm:.0}")).into_any_element()),
                    )
                    .children(
                        asset
                            .camera
                            .clone()
                            .map(|camera| meta_row("Camera", camera).into_any_element()),
                    )
                    .children(
                        asset
                            .iso
                            .map(|iso| meta_row("ISO", format!("{iso:.0}")).into_any_element()),
                    )
                    .children(asset.aperture.map(|aperture| {
                        meta_row("Aperture", format!("f/{aperture:.1}")).into_any_element()
                    }))
                    .children(asset.focal_length.map(|focal| {
                        meta_row("Focal length", format!("{focal:.1} mm")).into_any_element()
                    }))
                    .children(asset.shutter_speed.map(|shutter| {
                        meta_row("Shutter", format!("1/{shutter:.0} s")).into_any_element()
                    }))
                    .children(asset.captured_at.map(|captured| {
                        meta_row("Captured", captured.format("%Y/%m/%d %H:%M").to_string())
                            .into_any_element()
                    }))
                    .child(meta_row("Format", asset.extension.to_uppercase()))
                    .children(if asset.url.is_empty() {
                        Vec::new()
                    } else {
                        vec![meta_row("URL", asset.url.clone()).into_any_element()]
                    })
                    .child(meta_row(
                        "Imported",
                        asset.imported_at.format("%Y/%m/%d %H:%M").to_string(),
                    ))
                    .child(meta_row(
                        "SHA-256",
                        asset.sha256.chars().take(16).collect::<String>(),
                    )),
            )
            .child(
                h_flex()
                    .gap_2()
                    .flex_wrap()
                    .child(
                        Button::new("export-file")
                            .outline()
                            .xsmall()
                            .label("Export")
                            .on_click(cx.listener(|this, _, _, cx| this.export_selected(cx))),
                    )
                    .child(
                        Button::new("open-file")
                            .outline()
                            .xsmall()
                            .label("Open")
                            .on_click(cx.listener(move |_, _, _, cx| {
                                open_asset_externally(&open_asset, cx);
                            })),
                    )
                    .children(plugin_page.clone().into_iter().map(|hook| {
                        let api_port = self.api_port;
                        let asset_id = asset.id.clone();
                        Button::new("plugin-preview-page")
                            .outline()
                            .xsmall()
                            .label("Plugin view")
                            .on_click(cx.listener(move |_, _, _, cx| {
                                let Some(port) = api_port else {
                                    return;
                                };
                                let plugin = url_encode_component(&hook.plugin_id);
                                let path = url_encode_path(&hook.path);
                                cx.open_url(&format!(
                                    "http://localhost:{port}/plugins/{plugin}/{path}?itemId={asset_id}"
                                ));
                            }))
                    }))
                    .children(if playable {
                        vec![
                            Button::new("play-file")
                                .outline()
                                .xsmall()
                                .label(
                                    if self.playback_asset.as_deref() == Some(asset.id.as_str()) {
                                        if asset.is_video() {
                                            if self.video_playing {
                                                "Pause"
                                            } else {
                                                "Resume"
                                            }
                                        } else if self
                                            .audio_sink
                                            .as_ref()
                                            .is_some_and(|sink| sink.is_paused())
                                        {
                                            "Resume"
                                        } else {
                                            "Pause"
                                        }
                                    } else if self.video_preparing.as_deref()
                                        == Some(asset.id.as_str())
                                    {
                                        "Preparing"
                                    } else {
                                        "Play"
                                    },
                                )
                                .on_click(cx.listener(|this, _, _, cx| this.toggle_playback(cx)))
                                .into_any_element(),
                        ]
                    } else {
                        Vec::new()
                    })
                    .children(
                        if asset.is_audio()
                            && self.playback_asset.as_deref() == Some(asset.id.as_str())
                        {
                            let position = self
                                .audio_sink
                                .as_ref()
                                .map(|sink| sink.get_pos().as_secs_f64())
                                .unwrap_or(0.0);
                            let volume = self
                                .audio_sink
                                .as_ref()
                                .map(|sink| sink.volume())
                                .unwrap_or(1.0);
                            let progress = asset
                                .duration_seconds
                                .filter(|duration| *duration > 0.0)
                                .map(|duration| (position / duration).clamp(0.0, 1.0))
                                .unwrap_or(0.0);
                            vec![
                                {
                                    let bounds_cell = self.audio_progress_bounds.clone();
                                    let click_bounds = self.audio_progress_bounds.clone();
                                    div()
                                        .relative()
                                        .w(px(140.0))
                                        .h(px(7.0))
                                        .rounded_full()
                                        .bg(rgb(th(0xe2e5eb, 0x3a3e47)))
                                        .cursor_pointer()
                                        .on_mouse_down(
                                            gpui::MouseButton::Left,
                                            cx.listener(
                                                move |this, event: &gpui::MouseDownEvent, _, cx| {
                                                    let fraction = click_bounds
                                                        .borrow()
                                                        .map(|bounds| {
                                                            (event.position.x.as_f32()
                                                                - bounds.origin.x.as_f32())
                                                                / bounds
                                                                    .size
                                                                    .width
                                                                    .as_f32()
                                                                    .max(1.0)
                                                        })
                                                        .unwrap_or(0.0);
                                                    this.seek_audio_fraction(fraction as f64, cx);
                                                },
                                            ),
                                        )
                                        .child(
                                            div()
                                                .w(px((140.0 * progress as f32).max(2.0)))
                                                .h_full()
                                                .rounded_full()
                                                .bg(rgb(0x3975f5)),
                                        )
                                        .child(
                                            canvas(
                                                move |bounds, _, _| {
                                                    *bounds_cell.borrow_mut() = Some(bounds);
                                                },
                                                |_, _, _, _| {},
                                            )
                                            .absolute()
                                            .inset_0(),
                                        )
                                        .into_any_element()
                                },
                                Button::new("seek-back")
                                    .ghost()
                                    .xsmall()
                                    .label("-10s")
                                    .on_click(
                                        cx.listener(|this, _, _, cx| this.seek_audio(-10.0, cx)),
                                    )
                                    .into_any_element(),
                                Button::new("seek-forward")
                                    .ghost()
                                    .xsmall()
                                    .label("+10s")
                                    .on_click(
                                        cx.listener(|this, _, _, cx| this.seek_audio(10.0, cx)),
                                    )
                                    .into_any_element(),
                                Button::new("volume-down")
                                    .ghost()
                                    .xsmall()
                                    .label("Vol-")
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.adjust_audio_volume(-0.1, cx)
                                    }))
                                    .into_any_element(),
                                Button::new("volume-up")
                                    .ghost()
                                    .xsmall()
                                    .label("Vol+")
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.adjust_audio_volume(0.1, cx)
                                    }))
                                    .into_any_element(),
                                div()
                                    .text_xs()
                                    .text_color(rgb(th(0x777d89, 0x9aa1ad)))
                                    .child(format!(
                                        "{} / {} · vol {:.0}%",
                                        format_duration(position),
                                        asset
                                            .duration_seconds
                                            .map(format_duration)
                                            .unwrap_or_else(|| "--:--".into()),
                                        volume * 100.0
                                    ))
                                    .into_any_element(),
                            ]
                        } else {
                            Vec::new()
                        },
                    )
                    .children(
                        if asset.is_video()
                            && self.playback_asset.as_deref() == Some(asset.id.as_str())
                            && self.video_frames.len() > 1
                        {
                            let position = self.video_position_seconds;
                            vec![
                                {
                                    let progress = asset
                                        .duration_seconds
                                        .filter(|duration| *duration > 0.0)
                                        .map(|duration| {
                                            (position / duration).clamp(0.0, 1.0) as f32
                                        })
                                        .unwrap_or(0.0);
                                    let bounds_cell = self.video_progress_bounds.clone();
                                    let click_bounds = self.video_progress_bounds.clone();
                                    div()
                                        .relative()
                                        .w(px(140.0))
                                        .h(px(7.0))
                                        .rounded_full()
                                        .bg(rgb(th(0xe2e5eb, 0x3a3e47)))
                                        .cursor_pointer()
                                        .on_mouse_down(
                                            gpui::MouseButton::Left,
                                            cx.listener(
                                                move |this, event: &gpui::MouseDownEvent, _, cx| {
                                                    let fraction = click_bounds
                                                        .borrow()
                                                        .map(|bounds| {
                                                            (event.position.x.as_f32()
                                                                - bounds.origin.x.as_f32())
                                                                / bounds
                                                                    .size
                                                                    .width
                                                                    .as_f32()
                                                                    .max(1.0)
                                                        })
                                                        .unwrap_or(0.0);
                                                    this.seek_video_fraction(fraction as f64, cx);
                                                },
                                            ),
                                        )
                                        .child(
                                            div()
                                                .w(px((140.0 * progress).max(2.0)))
                                                .h_full()
                                                .rounded_full()
                                                .bg(rgb(0x3975f5)),
                                        )
                                        .child(
                                            canvas(
                                                move |bounds, _, _| {
                                                    *bounds_cell.borrow_mut() = Some(bounds);
                                                },
                                                |_, _, _, _| {},
                                            )
                                            .absolute()
                                            .inset_0(),
                                        )
                                        .into_any_element()
                                },
                                Button::new("video-seek-back")
                                    .ghost()
                                    .xsmall()
                                    .label("-5s")
                                    .on_click(
                                        cx.listener(|this, _, _, cx| this.seek_video(-5.0, cx)),
                                    )
                                    .into_any_element(),
                                Button::new("video-seek-forward")
                                    .ghost()
                                    .xsmall()
                                    .label("+5s")
                                    .on_click(
                                        cx.listener(|this, _, _, cx| this.seek_video(5.0, cx)),
                                    )
                                    .into_any_element(),
                                div()
                                    .text_xs()
                                    .text_color(rgb(th(0x777d89, 0x9aa1ad)))
                                    .child(format!(
                                        "{} / {} · frame {}/{}",
                                        format_duration(position),
                                        asset
                                            .duration_seconds
                                            .map(format_duration)
                                            .unwrap_or_else(|| "--:--".into()),
                                        self.video_frame_index + 1,
                                        self.video_frames.len()
                                    ))
                                    .into_any_element(),
                            ]
                        } else {
                            Vec::new()
                        },
                    )
                    .children(if asset.is_image() {
                        vec![
                            Button::new("convert-webp")
                                .outline()
                                .xsmall()
                                .label("WebP")
                                .on_click(
                                    cx.listener(|this, _, _, cx| this.convert_selected_images(cx)),
                                )
                                .into_any_element(),
                            Button::new("rotate-left")
                                .ghost()
                                .xsmall()
                                .label("Rotate left")
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.transform_selected_images("rotate270", cx)
                                }))
                                .into_any_element(),
                            Button::new("rotate-right")
                                .ghost()
                                .xsmall()
                                .label("Rotate right")
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.transform_selected_images("rotate90", cx)
                                }))
                                .into_any_element(),
                            Button::new("flip-horizontal")
                                .ghost()
                                .xsmall()
                                .label("Flip H")
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.transform_selected_images("flip-horizontal", cx)
                                }))
                                .into_any_element(),
                            Button::new("crop-square")
                                .ghost()
                                .xsmall()
                                .label("Crop 1:1")
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.crop_selected_images_center(1, 1, cx)
                                }))
                                .into_any_element(),
                            Button::new("crop-wide")
                                .ghost()
                                .xsmall()
                                .label("Crop 16:9")
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.crop_selected_images_center(16, 9, cx)
                                }))
                                .into_any_element(),
                            Button::new("undo-image-edit")
                                .ghost()
                                .xsmall()
                                .label("Undo edit")
                                .disabled(!can_undo_edit)
                                .on_click(
                                    cx.listener(|this, _, _, cx| this.undo_selected_image_edit(cx)),
                                )
                                .into_any_element(),
                            Button::new("redo-image-edit")
                                .ghost()
                                .xsmall()
                                .label("Redo edit")
                                .disabled(!can_redo_edit)
                                .on_click(
                                    cx.listener(|this, _, _, cx| this.redo_selected_image_edit(cx)),
                                )
                                .into_any_element(),
                        ]
                    } else {
                        Vec::new()
                    })
                    .children(if asset.is_font() {
                        vec![
                            Button::new("activate-font")
                                .outline()
                                .xsmall()
                                .label(if font_active {
                                    "Deactivate font"
                                } else {
                                    "Activate font"
                                })
                                .on_click(
                                    cx.listener(|this, _, _, cx| this.toggle_font_activation(cx)),
                                )
                                .into_any_element(),
                        ]
                    } else {
                        Vec::new()
                    })
                    .child(
                        h_flex()
                            .gap_1()
                            .child(
                                Button::new("copy-files")
                                    .ghost()
                                    .xsmall()
                                    .label("Copy file")
                                    .on_click(
                                        cx.listener(|this, _, _, cx| this.copy_selected_files(cx)),
                                    ),
                            )
                            .child(
                                Button::new("copy-paths")
                                    .ghost()
                                    .xsmall()
                                    .label("Copy path")
                                    .on_click(
                                        cx.listener(|this, _, _, cx| this.copy_selected_paths(cx)),
                                    ),
                            )
                            .child(
                                Button::new("copy-image")
                                    .ghost()
                                    .xsmall()
                                    .label("Copy image")
                                    .on_click(
                                        cx.listener(|this, _, _, cx| this.copy_selected_image(cx)),
                                    ),
                            )
                            .child(
                                Button::new("find-similar")
                                    .outline()
                                    .xsmall()
                                    .label("Similar")
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.find_similar_selected(window, cx)
                                    })),
                            ),
                    )
                    .child(
                        h_flex()
                            .gap_1()
                            .child(
                                Button::new("refresh-thumbnail")
                                    .ghost()
                                    .xsmall()
                                    .label("Refresh thumb")
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.refresh_selected_thumbnail(cx)
                                    })),
                            )
                            .child(
                                Button::new("custom-thumbnail-clipboard")
                                    .ghost()
                                    .xsmall()
                                    .label("Clipboard thumb")
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.set_custom_thumbnail_from_clipboard(cx)
                                    })),
                            )
                            .child(
                                Button::new("custom-thumbnail-video-frame")
                                    .ghost()
                                    .xsmall()
                                    .label("Frame thumb")
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.set_video_frame_thumbnail(cx)
                                    })),
                            ),
                    )
                    .child(
                        Button::new("duplicate-file")
                            .outline()
                            .xsmall()
                            .label("Duplicate")
                            .on_click(cx.listener(|this, _, _, cx| this.duplicate_selected(cx))),
                    )
                    .child(
                        Button::new("trash-file")
                            .danger()
                            .xsmall()
                            .label(if in_trash { "Restore" } else { "Trash" })
                            .on_click(cx.listener(|this, _, _, cx| this.trash_or_restore(cx))),
                    )
                    .child(
                        Button::new("delete-file")
                            .danger()
                            .xsmall()
                            .label("Delete")
                            .disabled(!in_trash)
                            .on_click(cx.listener(|this, _, _, cx| this.remove_forever(cx))),
                    ),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(rgb(th(0x9297a1, 0xa6adb8)))
                    .child(format!("id {id}")),
            )
            .into_any_element()
    }

    fn clamp_preview_pan(&mut self, viewport_width: f32, viewport_height: f32) {
        let Some(asset) = self.selected() else {
            return;
        };
        let (fit_scale, fit_width, fit_height) =
            preview_image_metrics(asset, viewport_width, viewport_height);
        let zoomed_width = asset.width.unwrap_or(1).max(1) as f32 * fit_scale * self.preview_zoom;
        let zoomed_height = asset.height.unwrap_or(1).max(1) as f32 * fit_scale * self.preview_zoom;
        if zoomed_width <= fit_width {
            self.preview_pan_x = 0.0;
        } else {
            self.preview_pan_x = self.preview_pan_x.clamp(fit_width - zoomed_width, 0.0);
        }
        if zoomed_height <= fit_height {
            self.preview_pan_y = 0.0;
        } else {
            self.preview_pan_y = self.preview_pan_y.clamp(fit_height - zoomed_height, 0.0);
        }
    }

    fn toggle_preview_grayscale(&mut self, cx: &mut Context<Self>) {
        if self.selected().is_none_or(|asset| !asset.is_image()) {
            return;
        }
        self.preview_grayscale = !self.preview_grayscale;
        self.status = if self.preview_grayscale {
            "Grayscale preview enabled".into()
        } else {
            "Grayscale preview disabled".into()
        };
        self.save_preferences();
        cx.notify();
    }

    fn gif_preview_frame_path(&self, asset: &Asset, cx: &mut Context<Self>) -> Option<PathBuf> {
        if !matches!(asset.extension.as_str(), "gif" | "webp") {
            return None;
        }
        let probe_key = format!("{}:{}", asset.id, asset.sha256);
        let animated = if let Some(animated) = self.animated_probe_cache.borrow().get(&probe_key) {
            *animated
        } else {
            let animated = probe_animated_image(&asset.managed_path, &asset.extension);
            self.animated_probe_cache
                .borrow_mut()
                .insert(probe_key, animated);
            animated
        };
        if !animated {
            return None;
        }
        let Some(root) = self.library.as_ref().map(|library| library.root.clone()) else {
            return None;
        };
        let directory = root.join("cache").join("gif-frames").join(&asset.id);
        {
            let mut state = self.gif_preview_state.borrow_mut();
            if state.asset_id.as_deref() != Some(asset.id.as_str()) {
                if let Some((frames, delays)) = load_gif_cache(&directory) {
                    *state = GifPreviewState {
                        asset_id: Some(asset.id.clone()),
                        frames,
                        delays,
                        index: 0,
                        elapsed_ms: 0.0,
                        playing: true,
                    };
                } else {
                    *state = GifPreviewState {
                        asset_id: Some(asset.id.clone()),
                        playing: true,
                        ..Default::default()
                    };
                }
            }
            if !state.frames.is_empty() {
                let index = state.index.min(state.frames.len() - 1);
                return state.frames.get(index).cloned();
            }
        }
        if !self
            .gif_preview_pending
            .borrow_mut()
            .insert(asset.id.clone())
        {
            return None;
        }
        let source = asset.managed_path.clone();
        let asset_id = asset.id.clone();
        let extension = asset.extension.clone();
        let task =
            cx.background_spawn(
                async move { extract_animated_frames(&source, &directory, &extension) },
            );
        cx.spawn(async move |this, cx| {
            let result = task.await;
            this.update(cx, |app, cx| {
                app.gif_preview_pending.borrow_mut().remove(&asset_id);
                match result {
                    Ok((frames, delays)) => {
                        let mut state = app.gif_preview_state.borrow_mut();
                        if state.asset_id.as_deref() == Some(asset_id.as_str()) {
                            state.frames = frames;
                            state.delays = delays;
                            state.index = 0;
                            state.elapsed_ms = 0.0;
                            state.playing = true;
                        }
                    }
                    Err(error) => app.status = format!("Animation decode failed: {error:#}"),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
        None
    }

    fn preview_source_path(&self, asset: &Asset, cx: &mut Context<Self>) -> PathBuf {
        if let Some(path) = self.gif_preview_frame_path(asset, cx) {
            return path;
        }
        if !self.preview_grayscale {
            return asset.managed_path.clone();
        }
        let fingerprint = if asset.sha256.is_empty() {
            asset.id.clone()
        } else {
            asset.sha256.clone()
        };
        let cache_key = format!("{}:{fingerprint}", asset.id);
        if let Some(path) = self.preview_grayscale_images.borrow().get(&cache_key) {
            return path.clone();
        }
        let Some(root) = self.library.as_ref().map(|library| library.root.clone()) else {
            return asset.managed_path.clone();
        };
        let output = root
            .join("cache")
            .join(format!("grayscale-{}-{fingerprint}.png", asset.id));
        if output.is_file() {
            self.preview_grayscale_images
                .borrow_mut()
                .insert(cache_key.clone(), output.clone());
            return output;
        }
        if !self
            .preview_grayscale_pending
            .borrow_mut()
            .insert(cache_key.clone())
        {
            return asset.managed_path.clone();
        }
        let source = asset.managed_path.clone();
        let task = cx.background_spawn(async move {
            if let Some(parent) = output.parent() {
                std::fs::create_dir_all(parent)?;
            }
            let image = image::open(&source)?;
            image.grayscale().save(&output)?;
            Ok::<PathBuf, anyhow::Error>(output)
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            this.update(cx, |app, cx| {
                app.preview_grayscale_pending
                    .borrow_mut()
                    .remove(&cache_key);
                match result {
                    Ok(path) => {
                        app.preview_grayscale_images
                            .borrow_mut()
                            .insert(cache_key.clone(), path);
                    }
                    Err(error) => {
                        app.status = format!("Grayscale preview failed: {error:#}");
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
        asset.managed_path.clone()
    }

    fn set_preview_zoom(
        &mut self,
        zoom: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
        keep_position: bool,
    ) {
        if self.selected().is_none_or(|asset| !asset.is_image()) {
            return;
        }
        self.preview_zoom = zoom.clamp(0.05, 32.0);
        if !keep_position || self.preview_zoom <= 1.0 {
            self.preview_pan_x = 0.0;
            self.preview_pan_y = 0.0;
        }
        let viewport = window.viewport_size();
        self.clamp_preview_pan(viewport.width.as_f32(), viewport.height.as_f32());
        cx.notify();
    }

    fn adjust_preview_zoom(&mut self, factor: f32, window: &mut Window, cx: &mut Context<Self>) {
        let zoom = self.preview_zoom * factor;
        self.set_preview_zoom(zoom, window, cx, true);
    }

    fn set_preview_zoom_percent(
        &mut self,
        percent: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(asset) = self.selected().cloned() else {
            return;
        };
        let viewport = window.viewport_size();
        let (fit_scale, _, _) =
            preview_image_metrics(&asset, viewport.width.as_f32(), viewport.height.as_f32());
        let zoom = (percent / 100.0) / fit_scale.max(0.001);
        self.set_preview_zoom(zoom, window, cx, true);
    }

    fn set_preview_actual_size(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(asset) = self.selected().cloned() else {
            return;
        };
        let viewport = window.viewport_size();
        let (fit_scale, _, _) =
            preview_image_metrics(&asset, viewport.width.as_f32(), viewport.height.as_f32());
        self.set_preview_zoom(1.0 / fit_scale.max(0.001), window, cx, true);
    }

    fn update_preview_drag(
        &mut self,
        position: gpui::Point<gpui::Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some((start_x, start_y, initial_x, initial_y)) = self.preview_pan_drag {
            self.preview_pan_x = initial_x + position.x.as_f32() - start_x;
            self.preview_pan_y = initial_y + position.y.as_f32() - start_y;
            let viewport = window.viewport_size();
            self.clamp_preview_pan(viewport.width.as_f32(), viewport.height.as_f32());
            cx.notify();
            return;
        }
        let (Some(draft), Some(asset)) = (self.preview_drag.clone(), self.selected().cloned())
        else {
            return;
        };
        let viewport = window.viewport_size();
        let (fit_scale, _, _) =
            preview_image_metrics(&asset, viewport.width.as_f32(), viewport.height.as_f32());
        let scale = fit_scale * self.preview_zoom;
        let (origin_x, origin_y) = preview_scaled_image_origin(window, &asset, self.preview_zoom);
        let source_width = asset.width.unwrap_or(1) as f32;
        let source_height = asset.height.unwrap_or(1) as f32;
        let x = ((position.x.as_f32() - origin_x - self.preview_pan_x) / scale)
            .clamp(0.0, source_width);
        let y = ((position.y.as_f32() - origin_y - self.preview_pan_y) / scale)
            .clamp(0.0, source_height);
        self.preview_drag = Some(PreviewDrag {
            current_x: x,
            current_y: y,
            ..draft
        });
        cx.notify();
    }

    fn finish_preview_drag(
        &mut self,
        position: gpui::Point<gpui::Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.update_preview_drag(position, window, cx);
        if self.preview_pan_drag.take().is_some() {
            cx.notify();
            return;
        }
        let (Some(draft), Some(asset)) = (self.preview_drag.take(), self.selected().cloned())
        else {
            return;
        };
        let (x, y, width, height) = preview_drag_rect(&draft);
        let source_width = asset.width.unwrap_or(1) as f32;
        let source_height = asset.height.unwrap_or(1) as f32;
        let x = x.clamp(0.0, (source_width - width).max(0.0));
        let y = y.clamp(0.0, (source_height - height).max(0.0));
        if width < 4.0 || height < 4.0 {
            cx.notify();
            return;
        }
        match draft.mode {
            PreviewDragMode::Annotation => {
                if let Some(library) = self.library.as_mut() {
                    match draft.action.clone() {
                        PreviewDragAction::Create => {
                            let text = self.comment_input.read(cx).value().trim().to_string();
                            let text = if text.is_empty() {
                                "Annotation".to_string()
                            } else {
                                text
                            };
                            match library.add_comment(&asset.id, &text) {
                                Ok(mut comment) => {
                                    comment.x = Some(f64::from(x.round()));
                                    comment.y = Some(f64::from(y.round()));
                                    comment.width = Some(f64::from(width.round()));
                                    comment.height = Some(f64::from(height.round()));
                                    match library.save_comment(&comment) {
                                        Ok(_) => {
                                            self.status = "Rectangle annotation added".into();
                                            self.preview_drag_mode = None;
                                        }
                                        Err(error) => {
                                            self.status = format!("Annotation failed: {error:#}")
                                        }
                                    }
                                }
                                Err(error) => self.status = format!("Annotation failed: {error:#}"),
                            }
                        }
                        PreviewDragAction::Move(comment_id)
                        | PreviewDragAction::Resize(comment_id) => {
                            let result = library
                                .comments(&asset.id)
                                .ok()
                                .and_then(|comments| {
                                    comments
                                        .into_iter()
                                        .find(|comment| comment.id == comment_id)
                                })
                                .map(|mut comment| {
                                    comment.x = Some(f64::from(x.round()));
                                    comment.y = Some(f64::from(y.round()));
                                    comment.width = Some(f64::from(width.round()));
                                    comment.height = Some(f64::from(height.round()));
                                    comment.updated_at = Some(Utc::now());
                                    library.save_comment(&comment)
                                });
                            match result {
                                Some(Ok(_)) => self.status = "Rectangle annotation updated".into(),
                                Some(Err(error)) => {
                                    self.status = format!("Annotation update failed: {error:#}")
                                }
                                None => self.status = "Annotation not found".into(),
                            }
                        }
                    }
                }
            }
            PreviewDragMode::Crop => {
                if let Some(library) = self.library.as_mut() {
                    match library.crop_image(
                        &asset.id,
                        x.round() as u32,
                        y.round() as u32,
                        width.round() as u32,
                        height.round() as u32,
                    ) {
                        Ok(_) => {
                            self.record_image_edit(vec![asset.id.clone()]);
                            self.status = "Image cropped".into();
                            self.preview_drag_mode = None;
                            self.reload_assets(cx);
                        }
                        Err(error) => self.status = format!("Crop failed: {error:#}"),
                    }
                }
            }
        }
        cx.notify();
    }

    fn catalog_context_menu_overlay(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (target, x, y) = self.catalog_context_menu.clone()?;
        let item = |key: &'static str,
                    label: &'static str,
                    action: std::rc::Rc<dyn Fn(&mut Self, &mut Window, &mut Context<Self>)>,
                    cx: &mut Context<Self>| {
            div()
                .id(key)
                .w_full()
                .h(px(30.0))
                .px_3()
                .rounded_md()
                .flex()
                .items_center()
                .cursor_pointer()
                .hover(|row| row.bg(rgb(th(0xf0f3f8, 0x171a20))))
                .text_sm()
                .text_color(rgb(th(0x343943, 0xc9ced7)))
                .child(label)
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.catalog_context_menu = None;
                    action(this, window, cx);
                    cx.notify();
                }))
                .into_any_element()
        };
        let mut items = Vec::new();
        match &target {
            SidebarSelection::Folder(folder) => {
                let password_folder = folder.clone();
                items.push(item(
                    "catalog-folder-password",
                    "Protect / unlock…",
                    Rc::new(move |this, _, cx| {
                        this.password_folder = Some(password_folder.clone());
                        this.password_status.clear();
                        cx.notify();
                    }),
                    cx,
                ));
                items.push(item(
                    "catalog-folder-up",
                    "Move up",
                    Rc::new(|this, _, cx| this.move_selected_folder(-1, cx)),
                    cx,
                ));
                items.push(item(
                    "catalog-folder-down",
                    "Move down",
                    Rc::new(|this, _, cx| this.move_selected_folder(1, cx)),
                    cx,
                ));
                items.push(item(
                    "catalog-folder-rename",
                    "Rename from input",
                    Rc::new(|this, window, cx| this.rename_selected_folder(window, cx)),
                    cx,
                ));
                items.push(item(
                    "catalog-folder-merge",
                    "Merge into input",
                    Rc::new(|this, window, cx| this.merge_selected_folder(window, cx)),
                    cx,
                ));
                items.push(item(
                    "catalog-folder-quick-access",
                    "Toggle quick access",
                    Rc::new(|this, _, cx| this.toggle_quick_access_selection(cx)),
                    cx,
                ));
                items.push(item(
                    "catalog-folder-delete",
                    "Delete folder",
                    Rc::new(|this, _, cx| this.delete_selected_folder(cx)),
                    cx,
                ));
            }
            SidebarSelection::SmartFolder(_) => {
                items.push(item(
                    "catalog-smart-edit",
                    "Edit smart folder…",
                    Rc::new(|this, window, cx| this.edit_selected_smart_folder(window, cx)),
                    cx,
                ));
                items.push(item(
                    "catalog-smart-quick-access",
                    "Toggle quick access",
                    Rc::new(|this, _, cx| this.toggle_quick_access_selection(cx)),
                    cx,
                ));
                items.push(item(
                    "catalog-smart-delete",
                    "Delete smart folder",
                    Rc::new(|this, _, cx| this.delete_selected_smart_folder(cx)),
                    cx,
                ));
            }
            SidebarSelection::Tag(_) => {
                items.push(item(
                    "catalog-tag-up",
                    "Move up",
                    Rc::new(|this, _, cx| this.move_selected_tag(-1, cx)),
                    cx,
                ));
                items.push(item(
                    "catalog-tag-down",
                    "Move down",
                    Rc::new(|this, _, cx| this.move_selected_tag(1, cx)),
                    cx,
                ));
                items.push(item(
                    "catalog-tag-rename",
                    "Rename from input",
                    Rc::new(|this, window, cx| this.rename_selected_tag(window, cx)),
                    cx,
                ));
                items.push(item(
                    "catalog-tag-merge",
                    "Merge into input",
                    Rc::new(|this, window, cx| this.merge_selected_tag(window, cx)),
                    cx,
                ));
                items.push(item(
                    "catalog-tag-star",
                    "Star / unstar",
                    Rc::new(|this, _, cx| this.toggle_selected_tag_star(cx)),
                    cx,
                ));
                items.push(item(
                    "catalog-tag-delete",
                    "Delete tag",
                    Rc::new(|this, _, cx| this.delete_selected_tag(cx)),
                    cx,
                ));
            }
            SidebarSelection::TagGroup(_) => {
                items.push(item(
                    "catalog-tag-group-up",
                    "Move up",
                    Rc::new(|this, _, cx| this.move_selected_tag_group(-1, cx)),
                    cx,
                ));
                items.push(item(
                    "catalog-tag-group-down",
                    "Move down",
                    Rc::new(|this, _, cx| this.move_selected_tag_group(1, cx)),
                    cx,
                ));
                items.push(item(
                    "catalog-tag-group-remove",
                    "Remove group",
                    Rc::new(|this, _, cx| this.remove_selected_tag_group(cx)),
                    cx,
                ));
            }
            _ => return None,
        }
        Some(
            div()
                .id("catalog-context-backdrop")
                .absolute()
                .inset_0()
                .on_click(cx.listener(|this, _, _, cx| {
                    this.catalog_context_menu = None;
                    cx.notify();
                }))
                .child(
                    v_flex()
                        .id("catalog-context-menu")
                        .absolute()
                        .left(px(x.min(1190.0)))
                        .top(px(y.min(540.0)))
                        .w(px(224.0))
                        .p_1()
                        .gap(px(1.0))
                        .rounded_lg()
                        .border_1()
                        .border_color(rgb(th(0xdfe2e8, 0x3a3e47)))
                        .bg(rgb(th(0xffffff, 0x24262d)))
                        .shadow_lg()
                        .on_click(cx.listener(|_, _, _, cx| cx.stop_propagation()))
                        .children(items)
                        .into_any_element(),
                )
                .into_any_element(),
        )
    }

    fn asset_context_menu_overlay(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (id, x, y) = self.asset_context_menu.clone()?;
        let asset = self.assets.iter().find(|asset| asset.id == id)?.clone();
        let in_trash = asset.trashed;
        let item = |key: &'static str,
                    label: &'static str,
                    action: std::rc::Rc<dyn Fn(&mut Self, &mut Window, &mut Context<Self>)>,
                    cx: &mut Context<Self>| {
            div()
                .id(key)
                .w_full()
                .h(px(30.0))
                .px_3()
                .rounded_md()
                .flex()
                .items_center()
                .cursor_pointer()
                .hover(|row| row.bg(rgb(th(0xf0f3f8, 0x171a20))))
                .text_sm()
                .text_color(rgb(th(0x343943, 0xc9ced7)))
                .child(label)
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.asset_context_menu = None;
                    this.asset_context_menu_section = None;
                    action(this, window, cx);
                    cx.notify();
                }))
                .into_any_element()
        };
        let section =
            |key: &'static str, label: &'static str, active: bool, cx: &mut Context<Self>| {
                div()
                    .id(key)
                    .w_full()
                    .h(px(30.0))
                    .px_3()
                    .rounded_md()
                    .flex()
                    .items_center()
                    .cursor_pointer()
                    .hover(|row| row.bg(rgb(th(0xf0f3f8, 0x171a20))))
                    .text_sm()
                    .text_color(rgb(th(0x343943, 0xc9ced7)))
                    .child(div().flex_1().child(label))
                    .child(
                        div()
                            .text_xs()
                            .text_color(rgb(th(0x858b96, 0xa3a9b4)))
                            .child(if active { "v" } else { ">" }),
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.asset_context_menu_section = if active { None } else { Some(key) };
                        cx.notify();
                    }))
                    .into_any_element()
            };
        let selected_section = self.asset_context_menu_section;
        let copy_items = (selected_section == Some("context-section-copy")).then(|| {
            vec![
                item(
                    "context-copy-file",
                    "· Copy file",
                    Rc::new(|this, _, cx| this.copy_selected_files(cx)),
                    cx,
                ),
                item(
                    "context-copy-path",
                    "· Copy path",
                    Rc::new(|this, _, cx| this.copy_selected_paths(cx)),
                    cx,
                ),
                item(
                    "context-copy-folder-path",
                    "· Copy folder path",
                    Rc::new(|this, _, cx| this.copy_selected_folder_paths(cx)),
                    cx,
                ),
                item(
                    "context-copy-name",
                    "· Copy name",
                    Rc::new(|this, _, cx| this.copy_selected_names(cx)),
                    cx,
                ),
                item(
                    "context-copy-eagle-link",
                    "· Copy Eagle link",
                    Rc::new(|this, _, cx| this.copy_selected_eagle_links(cx)),
                    cx,
                ),
                item(
                    "context-copy-base64",
                    "· Copy base64 data",
                    Rc::new(|this, _, cx| this.copy_selected_base64(cx)),
                    cx,
                ),
                item(
                    "context-copy-image",
                    "· Copy image",
                    Rc::new(|this, _, cx| this.copy_selected_image(cx)),
                    cx,
                ),
                item(
                    "context-copy-thumbnail",
                    "· Copy thumbnail",
                    Rc::new(|this, _, cx| this.copy_selected_thumbnail(cx)),
                    cx,
                ),
            ]
        });
        let tag_items = (selected_section == Some("context-section-tags")).then(|| {
            vec![
                item(
                    "context-copy-tags",
                    "· Copy tags",
                    Rc::new(|this, _, cx| this.copy_tags(cx)),
                    cx,
                ),
                item(
                    "context-paste-tags",
                    "· Paste tags",
                    Rc::new(|this, _, cx| this.paste_tags(cx)),
                    cx,
                ),
                item(
                    "context-clear-tags",
                    "· Clear tags",
                    Rc::new(|this, _, cx| this.clear_tags(cx)),
                    cx,
                ),
            ]
        });
        let folder_items = (selected_section == Some("context-section-folders")).then(|| {
            vec![
                item(
                    "context-copy-folders",
                    "· Copy folders",
                    Rc::new(|this, _, cx| this.copy_folders(cx)),
                    cx,
                ),
                item(
                    "context-paste-folders",
                    "· Paste folders",
                    Rc::new(|this, _, cx| this.paste_folders(cx)),
                    cx,
                ),
                item(
                    "context-clear-folders",
                    "· Clear folders",
                    Rc::new(|this, _, cx| this.clear_folders(cx)),
                    cx,
                ),
            ]
        });
        let rating_items = (selected_section == Some("context-section-rating")).then(|| {
            vec![
                item(
                    "context-no-rating",
                    "· No rating",
                    Rc::new(|this, _, cx| this.mutate_selected(cx, |asset| asset.rating = 0)),
                    cx,
                ),
                item(
                    "context-rating-1",
                    "· Rating 1",
                    Rc::new(|this, _, cx| this.mutate_selected(cx, |asset| asset.rating = 1)),
                    cx,
                ),
                item(
                    "context-rating-2",
                    "· Rating 2",
                    Rc::new(|this, _, cx| this.mutate_selected(cx, |asset| asset.rating = 2)),
                    cx,
                ),
                item(
                    "context-rating-3",
                    "· Rating 3",
                    Rc::new(|this, _, cx| this.mutate_selected(cx, |asset| asset.rating = 3)),
                    cx,
                ),
                item(
                    "context-rating-4",
                    "· Rating 4",
                    Rc::new(|this, _, cx| this.mutate_selected(cx, |asset| asset.rating = 4)),
                    cx,
                ),
                item(
                    "context-rating-5",
                    "· Rating 5",
                    Rc::new(|this, _, cx| this.mutate_selected(cx, |asset| asset.rating = 5)),
                    cx,
                ),
            ]
        });
        let thumbnail_items = (selected_section == Some("context-section-thumbnail")).then(|| {
            vec![
                item(
                    "context-refresh-thumbnail",
                    "· Refresh thumbnail",
                    Rc::new(|this, _, cx| this.refresh_selected_thumbnail(cx)),
                    cx,
                ),
                item(
                    "context-custom-thumbnail",
                    "· Use clipboard as thumbnail",
                    Rc::new(|this, _, cx| this.set_custom_thumbnail_from_clipboard(cx)),
                    cx,
                ),
                item(
                    "context-file-thumbnail",
                    "· Use image file as thumbnail",
                    Rc::new(|this, _, cx| this.set_custom_thumbnail_from_file(cx)),
                    cx,
                ),
                item(
                    "context-reset-thumbnail",
                    "· Reset thumbnail",
                    Rc::new(|this, _, cx| this.reset_selected_thumbnail(cx)),
                    cx,
                ),
                item(
                    "context-video-frame-thumbnail",
                    "· Use current video frame",
                    Rc::new(|this, _, cx| this.set_video_frame_thumbnail(cx)),
                    cx,
                ),
                item(
                    "context-copy-video-frame",
                    "· Copy current frame",
                    Rc::new(|this, _, cx| this.copy_current_video_frame(cx)),
                    cx,
                ),
                item(
                    "context-save-video-frame",
                    "· Save current frame to library",
                    Rc::new(|this, _, cx| this.save_current_video_frame(cx)),
                    cx,
                ),
            ]
        });
        let edit_items = (selected_section == Some("context-section-edit")).then(|| {
            vec![
                item(
                    "context-rotate-left",
                    "· Rotate left",
                    Rc::new(|this, _, cx| this.transform_selected_images("rotate270", cx)),
                    cx,
                ),
                item(
                    "context-rotate-right",
                    "· Rotate right",
                    Rc::new(|this, _, cx| this.transform_selected_images("rotate90", cx)),
                    cx,
                ),
                item(
                    "context-flip-horizontal",
                    "· Flip horizontal",
                    Rc::new(|this, _, cx| this.transform_selected_images("flip-horizontal", cx)),
                    cx,
                ),
                item(
                    "context-convert-webp",
                    "· Convert image to WebP",
                    Rc::new(|this, _, cx| this.convert_selected_images(cx)),
                    cx,
                ),
            ]
        });
        let open_asset = asset.clone();
        Some(
            div()
                .id("asset-context-backdrop")
                .absolute()
                .inset_0()
                .on_click(cx.listener(|this, _, _, cx| {
                    this.asset_context_menu = None;
                    this.asset_context_menu_section = None;
                    cx.notify();
                }))
                .child(
                    v_flex()
                        .id("asset-context-menu")
                        .absolute()
                        .left(px(x.min(1184.0)))
                        .top(px(y.min(330.0)))
                        .w(px(236.0))
                        .h(px(470.0))
                        .overflow_y_scroll()
                        .p_1()
                        .gap(px(1.0))
                        .rounded_lg()
                        .border_1()
                        .border_color(rgb(th(0xdfe2e8, 0x3a3e47)))
                        .bg(rgb(th(0xffffff, 0x24262d)))
                        .shadow_lg()
                        .on_click(cx.listener(|_, _, _, cx| cx.stop_propagation()))
                        .child(item(
                            "context-open",
                            "Open externally",
                            Rc::new(move |_, _, cx| open_asset_externally(&open_asset, cx)),
                            cx,
                        ))
                        .child(item(
                            "context-reveal-file",
                            "Open containing folder",
                            Rc::new(|this, _, cx| this.reveal_selected_file(cx)),
                            cx,
                        ))
                        .child(item(
                            "context-duplicate",
                            "Duplicate",
                            Rc::new(|this, _, cx| this.duplicate_selected(cx)),
                            cx,
                        ))
                        .child(section(
                            "context-section-copy",
                            "Copy",
                            selected_section == Some("context-section-copy"),
                            cx,
                        ))
                        .children(
                            copy_items
                                .map(|items| v_flex().pl_4().children(items).into_any_element()),
                        )
                        .child(section(
                            "context-section-tags",
                            "Tags",
                            selected_section == Some("context-section-tags"),
                            cx,
                        ))
                        .children(
                            tag_items
                                .map(|items| v_flex().pl_4().children(items).into_any_element()),
                        )
                        .child(section(
                            "context-section-folders",
                            "Folders",
                            selected_section == Some("context-section-folders"),
                            cx,
                        ))
                        .children(
                            folder_items
                                .map(|items| v_flex().pl_4().children(items).into_any_element()),
                        )
                        .child(div().h(px(1.0)).mx_2().bg(rgb(0xe8eaef)))
                        .child(item(
                            "context-pin",
                            "Pin / unpin in folder",
                            Rc::new(|this, _, cx| this.toggle_pin_selected(cx)),
                            cx,
                        ))
                        .child(item(
                            "context-folder-cover",
                            "Set as folder cover",
                            Rc::new(|this, _, cx| this.set_selected_folder_cover(cx)),
                            cx,
                        ))
                        .child(section(
                            "context-section-rating",
                            "Rating",
                            selected_section == Some("context-section-rating"),
                            cx,
                        ))
                        .children(
                            rating_items
                                .map(|items| v_flex().pl_4().children(items).into_any_element()),
                        )
                        .child(div().h(px(1.0)).mx_2().bg(rgb(0xe8eaef)))
                        .child(section(
                            "context-section-thumbnail",
                            "Thumbnail",
                            selected_section == Some("context-section-thumbnail"),
                            cx,
                        ))
                        .children(
                            thumbnail_items
                                .map(|items| v_flex().pl_4().children(items).into_any_element()),
                        )
                        .child(section(
                            "context-section-edit",
                            "Edit image",
                            selected_section == Some("context-section-edit"),
                            cx,
                        ))
                        .children(
                            edit_items
                                .map(|items| v_flex().pl_4().children(items).into_any_element()),
                        )
                        .child(item(
                            "context-export",
                            "Export selected…",
                            Rc::new(|this, _, cx| this.export_selected(cx)),
                            cx,
                        ))
                        .child(item(
                            "context-similar",
                            "Find similar",
                            Rc::new(|this, window, cx| this.find_similar_selected(window, cx)),
                            cx,
                        ))
                        .child(div().h(px(1.0)).mx_2().bg(rgb(0xe8eaef)))
                        .child(item(
                            "context-trash",
                            if in_trash { "Restore" } else { "Move to trash" },
                            Rc::new(|this, _, cx| this.trash_or_restore(cx)),
                            cx,
                        ))
                        .into_any_element(),
                )
                .into_any_element(),
        )
    }

    fn quick_search_overlay(&self, cx: &mut Context<Self>) -> Option<impl IntoElement> {
        if !self.quick_search_open {
            return None;
        }
        let results = self.quick_search_results();
        let empty_state = if self.quick_query.trim().is_empty() && !self.quick_history.is_empty() {
            let mut rows = vec![
                div()
                    .px_2()
                    .pt_2()
                    .text_xs()
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .text_color(rgb(th(0x858b96, 0xa3a9b4)))
                    .child("RECENT SEARCHES")
                    .into_any_element(),
            ];
            rows.extend(
                self.quick_history
                    .iter()
                    .take(6)
                    .enumerate()
                    .map(|(index, query)| {
                        let query_value = query.clone();
                        h_flex()
                            .id(SharedString::from(format!("quick-history-{index}")))
                            .w_full()
                            .h(px(34.0))
                            .px_2()
                            .rounded_md()
                            .items_center()
                            .cursor_pointer()
                            .hover(|row| row.bg(rgb(th(0xf1f4fa, 0x2d3542))))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.quick_query = query_value.clone();
                                this.quick_search_input.update(cx, |input, cx| {
                                    input.set_value(query_value.clone(), window, cx)
                                });
                                cx.notify();
                            }))
                            .child(
                                div()
                                    .flex_1()
                                    .text_sm()
                                    .text_ellipsis()
                                    .child(query.clone()),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(rgb(th(0x9aa1ac, 0xb0b6c1)))
                                    .child("Enter"),
                            )
                            .into_any_element()
                    })
                    .collect::<Vec<_>>(),
            );
            rows
        } else {
            vec![
                div()
                    .px_2()
                    .py_4()
                    .text_sm()
                    .text_color(rgb(th(0x858b96, 0xa3a9b4)))
                    .child(if self.quick_query.is_empty() {
                        "Type to search across names, tags, folders, notes and formats"
                    } else {
                        "No matching assets"
                    })
                    .into_any_element(),
            ]
        };
        Some(
            div()
                .id("quick-search-backdrop")
                .absolute()
                .inset_0()
                .flex()
                .justify_center()
                .pt(px(92.0))
                .bg(rgb(0x000000).opacity(0.38))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.quick_search_open = false;
                    cx.notify();
                }))
                .child(
                    v_flex()
                        .id("quick-search-panel")
                        .w(px(560.0))
                        .max_h(px(520.0))
                        .gap_2()
                        .p_3()
                        .rounded_xl()
                        .bg(rgb(th(0xffffff, 0x24262d)))
                        .shadow_lg()
                        .on_click(cx.listener(|_, _, _, cx| cx.stop_propagation()))
                        .child(Input::new(&self.quick_search_input))
                        .children(if results.is_empty() {
                            empty_state
                        } else {
                            results
                                .iter()
                                .enumerate()
                                .map(|(index, asset)| {
                                    let id = asset.id.clone();
                                    h_flex()
                                        .id(SharedString::from(format!("quick-result-{index}")))
                                        .w_full()
                                        .h(px(42.0))
                                        .px_2()
                                        .rounded_md()
                                        .items_center()
                                        .gap_2()
                                        .cursor_pointer()
                                        .hover(|row| row.bg(rgb(th(0xf1f4fa, 0x2d3542))))
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.select_quick_result(id.clone(), cx)
                                        }))
                                        .child(
                                            div()
                                                .size(px(28.0))
                                                .rounded_md()
                                                .bg(rgb(th(0xedf0f5, 0x2b2f38)))
                                                .flex()
                                                .items_center()
                                                .justify_center()
                                                .text_xs()
                                                .text_color(rgb(th(0x626975, 0xa0a7b2)))
                                                .child(asset.extension.to_uppercase()),
                                        )
                                        .child(
                                            v_flex()
                                                .flex_1()
                                                .min_w_0()
                                                .child(
                                                    div()
                                                        .text_sm()
                                                        .text_ellipsis()
                                                        .child(asset.name.clone()),
                                                )
                                                .child(
                                                    div()
                                                        .text_xs()
                                                        .text_color(rgb(th(0x858b96, 0xa3a9b4)))
                                                        .text_ellipsis()
                                                        .child(format!(
                                                            "{} · {}",
                                                            asset.kind(),
                                                            asset.tags.join(", ")
                                                        )),
                                                ),
                                        )
                                        .into_any_element()
                                })
                                .collect::<Vec<_>>()
                        }),
                ),
        )
    }

    fn effective_shortcut(&self, spec: &ShortcutSpec) -> String {
        shortcut_overrides()
            .get(spec.action)
            .cloned()
            .unwrap_or_else(|| spec.default.to_string())
    }

    fn sync_shortcut_input(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(spec) = SHORTCUT_SPECS.get(self.shortcut_action_index) else {
            return;
        };
        let value = self.effective_shortcut(spec);
        self.shortcut_input
            .update(cx, |input, cx| input.set_value(value, window, cx));
    }

    fn open_shortcut_editor(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.shortcut_editor_open = true;
        self.shortcut_status.clear();
        self.sync_shortcut_input(window, cx);
        cx.notify();
    }

    fn select_shortcut_action(
        &mut self,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.shortcut_action_index = index;
        self.shortcut_status.clear();
        self.sync_shortcut_input(window, cx);
        let handle = self.shortcut_input.read(cx).focus_handle(cx);
        window.focus(&handle, cx);
        cx.notify();
    }

    fn save_selected_shortcut(&mut self, reset: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(spec) = SHORTCUT_SPECS.get(self.shortcut_action_index) else {
            return;
        };
        let value = self.shortcut_input.read(cx).value().trim().to_string();
        let validation_value: &'static str = Box::leak(value.clone().into_boxed_str());
        if !reset && !value.is_empty() && gpui::Keystroke::parse(validation_value).is_err() {
            self.shortcut_status = "Invalid GPUI keystroke syntax".into();
            cx.notify();
            return;
        }
        let path = shortcut_overrides_path();
        let mut object = std::fs::read_to_string(&path)
            .ok()
            .and_then(|text| serde_json::from_str::<serde_json::Value>(&text).ok())
            .and_then(|value| value.as_object().cloned())
            .unwrap_or_default();
        if reset {
            object.remove(spec.action);
        } else {
            object.insert(
                spec.action.to_string(),
                serde_json::Value::String(value.clone()),
            );
        }
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        match std::fs::write(
            &path,
            serde_json::to_vec_pretty(&object).unwrap_or_default(),
        ) {
            Ok(()) => {
                register_key_bindings(cx);
                self.shortcut_status = if reset {
                    format!("{} reset to {}", spec.label, spec.default)
                } else {
                    format!("{} now uses {value}", spec.label)
                };
                self.sync_shortcut_input(window, cx);
            }
            Err(error) => self.shortcut_status = format!("Shortcut save failed: {error:#}"),
        }
        cx.notify();
    }

    fn shortcut_overlay(
        &self,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement> {
        if !self.shortcut_editor_open {
            return None;
        }
        let overrides = shortcut_overrides();
        let selected = SHORTCUT_SPECS.get(self.shortcut_action_index);
        let rows = SHORTCUT_SPECS
            .iter()
            .enumerate()
            .map(|(index, spec)| {
                let is_selected = index == self.shortcut_action_index;
                let effective = overrides
                    .get(spec.action)
                    .cloned()
                    .unwrap_or_else(|| spec.default.to_string());
                div()
                    .id(("shortcut-row", index))
                    .h(px(34.0))
                    .px_3()
                    .rounded_md()
                    .bg(if is_selected {
                        rgb(th(0xeaf1ff, 0x2d466f))
                    } else {
                        rgb(th(0xffffff, 0x24262d))
                    })
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_3()
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.select_shortcut_action(index, window, cx)
                    }))
                    .child(div().text_sm().child(spec.label))
                    .child(
                        div()
                            .text_xs()
                            .font_weight(if overrides.contains_key(spec.action) {
                                FontWeight::SEMIBOLD
                            } else {
                                FontWeight::NORMAL
                            })
                            .text_color(if overrides.contains_key(spec.action) {
                                rgb(0x3975f5)
                            } else {
                                rgb(th(0x626873, 0xa0a7b2))
                            })
                            .child(effective),
                    )
                    .into_any_element()
            })
            .collect::<Vec<_>>();
        Some(
            div()
                .absolute()
                .inset_0()
                .flex()
                .items_center()
                .justify_center()
                .bg(rgb(0x000000).opacity(0.55))
                .child(
                    v_flex()
                        .id("shortcut-panel")
                        .w(px(560.0))
                        .h(px(620.0))
                        .gap_3()
                        .p_5()
                        .rounded_xl()
                        .bg(rgb(th(0xffffff, 0x24262d)))
                        .shadow_lg()
                        .on_click(cx.listener(|_, _, _, cx| cx.stop_propagation()))
                        .child(
                            h_flex()
                                .items_center()
                                .justify_between()
                                .child(
                                    div()
                                        .text_lg()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .child("Keyboard shortcuts"),
                                )
                                .child(
                                    Button::new("close-shortcuts")
                                        .ghost()
                                        .xsmall()
                                        .label("Close")
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.shortcut_editor_open = false;
                                            cx.notify();
                                        })),
                                ),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(rgb(th(0x626873, 0xa0a7b2)))
                                .child("Select an action, edit its GPUI keystroke syntax, then save. Changes apply immediately and persist in shortcuts.json."),
                        )
                        .child(
                            v_flex()
                                .id("shortcut-list")
                                .flex_1()
                                .min_h(px(0.0))
                                .gap_1()
                                .overflow_y_scroll()
                                .children(rows),
                        )
                        .child(
                            v_flex()
                                .gap_2()
                                .pt_2()
                                .border_t_1()
                                .border_color(rgb(th(0xe6e8ec, 0x33363e)))
                                .child(
                                    div()
                                        .text_sm()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .child(selected.map(|spec| spec.label).unwrap_or("Shortcut")),
                                )
                                .child(Input::new(&self.shortcut_input).small())
                                .child(
                                    h_flex()
                                        .gap_2()
                                        .child(
                                            Button::new("save-shortcut")
                                                .primary()
                                                .xsmall()
                                                .label("Save shortcut")
                                                .on_click(cx.listener(|this, _, window, cx| {
                                                    this.save_selected_shortcut(false, window, cx)
                                                })),
                                        )
                                        .child(
                                            Button::new("clear-shortcut-input")
                                                .outline()
                                                .xsmall()
                                                .label("Clear input")
                                                .on_click(cx.listener(|this, _, window, cx| {
                                                    this.shortcut_input.update(cx, |input, cx| {
                                                        input.set_value("", window, cx)
                                                    });
                                                    cx.notify();
                                                })),
                                        )
                                        .child(
                                            Button::new("reset-shortcut")
                                                .outline()
                                                .xsmall()
                                                .label("Reset default")
                                                .on_click(cx.listener(|this, _, window, cx| {
                                                    this.save_selected_shortcut(true, window, cx)
                                                })),
                                        ),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(rgb(th(0x626873, 0xa0a7b2)))
                                        .child(if self.shortcut_status.is_empty() {
                                            "Examples: ctrl-shift-c, alt-1, shift-enter, space".into()
                                        } else {
                                            self.shortcut_status.clone()
                                        }),
                                ),
                        ),
                ),
        )
    }

    fn password_overlay(&self, cx: &mut Context<Self>) -> Option<impl IntoElement> {
        let folder = self.password_folder.clone()?;
        let entry = self.library.as_ref().and_then(|library| {
            library
                .folder_entries()
                .unwrap_or_default()
                .into_iter()
                .find(|entry| entry.name == folder)
        });
        let protected = entry.as_ref().is_some_and(|entry| entry.password.is_some());
        let hint = entry
            .as_ref()
            .and_then(|entry| entry.password_tips.clone())
            .unwrap_or_else(|| "No hint".into());
        Some(
            div()
                .absolute()
                .inset_0()
                .flex()
                .items_center()
                .justify_center()
                .bg(rgb(0x000000).opacity(0.55))
                .child(
                    v_flex()
                        .id("password-panel")
                        .w(px(360.0))
                        .gap_3()
                        .p_5()
                        .rounded_xl()
                        .bg(rgb(th(0xffffff, 0x24262d)))
                        .shadow_lg()
                        .on_click(cx.listener(|_, _, _, cx| cx.stop_propagation()))
                        .child(
                            div()
                                .text_lg()
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(if protected {
                                    "Locked folder"
                                } else {
                                    "Protect folder"
                                }),
                        )
                        .child(
                            div()
                                .text_sm()
                                .text_color(rgb(th(0x626873, 0xa0a7b2)))
                                .child(folder.clone()),
                        )
                        .child(Input::new(&self.password_input).small())
                        .child(Input::new(&self.new_password_input).small())
                        .child(
                            div()
                                .text_xs()
                                .text_color(rgb(th(0x8a8f99, 0xa6adb8)))
                                .child(if protected {
                                    if self.password_status.is_empty() {
                                        format!("Hint: {hint}")
                                    } else {
                                        self.password_status.clone()
                                    }
                                } else if self.password_status.is_empty() {
                                    "Uses Eagle-compatible folder lock metadata; this is access control, not encryption.".into()
                                } else {
                                    self.password_status.clone()
                                }),
                        )
                        .child(
                            h_flex()
                                .gap_2()
                                .child(
                                    Button::new("password-submit")
                                        .primary()
                                        .xsmall()
                                        .label(if protected { "Unlock" } else { "Protect" })
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.unlock_password_folder(cx)
                                        })),
                                )
                                .children(if protected {
                                    vec![
                                        Button::new("password-change")
                                            .outline()
                                            .xsmall()
                                            .label("Change")
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.change_folder_password(cx)
                                            }))
                                            .into_any_element(),
                                        Button::new("password-reset")
                                            .outline()
                                            .xsmall()
                                            .label("Remove lock")
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.reset_folder_password(cx)
                                            }))
                                            .into_any_element(),
                                    ]
                                } else {
                                    Vec::new()
                                })
                                .child(
                                    Button::new("password-cancel")
                                        .ghost()
                                        .xsmall()
                                        .label("Cancel")
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.password_folder = None;
                                            this.password_status.clear();
                                            cx.notify();
                                        })),
                                ),
                        ),
                ),
        )
    }

    fn pdf_preview_source_path(&self, asset: &Asset) -> Option<PathBuf> {
        if asset.extension == "pdf" {
            return Some(asset.managed_path.clone());
        }
        if !aerie::library::is_office_document_extension(&asset.extension) {
            return None;
        }
        let thumbnail = asset.thumbnail_path.as_ref()?;
        aerie::library::office_pdf_for_preview(&asset.managed_path, thumbnail)
    }

    fn pdf_preview_page(&self, asset: &Asset, source: &std::path::Path) -> (usize, usize) {
        let mut state = self.pdf_preview_state.borrow_mut();
        if state.0.as_deref() != Some(asset.id.as_str()) {
            *state = (Some(asset.id.clone()), 1, None);
        }
        if state.2.is_none() {
            let pages = Command::new("pdfinfo")
                .arg(source)
                .stdin(Stdio::null())
                .stderr(Stdio::null())
                .output()
                .ok()
                .filter(|output| output.status.success())
                .and_then(|output| String::from_utf8(output.stdout).ok())
                .and_then(|text| {
                    text.lines().find_map(|line| {
                        line.strip_prefix("Pages:")?
                            .split_whitespace()
                            .next()?
                            .parse::<usize>()
                            .ok()
                    })
                })
                .unwrap_or(1)
                .clamp(1, 500);
            state.2 = Some(pages);
        }
        let pages = state.2.unwrap_or(1);
        state.1 = state.1.clamp(1, pages);
        (state.1, pages)
    }

    fn pdf_page_image(
        &self,
        asset: &Asset,
        source: &std::path::Path,
        page: usize,
    ) -> Option<PathBuf> {
        let directory = asset
            .thumbnail_path
            .as_ref()
            .and_then(|path| path.parent())
            .map(|path| path.join("pdf-pages").join(&asset.id))?;
        std::fs::create_dir_all(&directory).ok()?;
        let target = directory.join(format!("page-{page:04}.png"));
        if target.exists() {
            return Some(target);
        }
        let temporary = directory.join(format!("render-{page:04}"));
        let _ = std::fs::remove_dir_all(&temporary);
        std::fs::create_dir_all(&temporary).ok()?;
        let prefix = temporary.join("page");
        let status = Command::new("pdftoppm")
            .arg("-f")
            .arg(page.to_string())
            .arg("-l")
            .arg(page.to_string())
            .arg("-scale-to")
            .arg("1600")
            .arg("-png")
            .arg(source)
            .arg(&prefix)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .ok()?;
        if !status.success() {
            let _ = std::fs::remove_dir_all(&temporary);
            return None;
        }
        let mut rendered = std::fs::read_dir(&temporary)
            .ok()?
            .filter_map(|entry| entry.ok().map(|entry| entry.path()))
            .filter(|path| path.extension().is_some_and(|extension| extension == "png"))
            .collect::<Vec<_>>();
        rendered.sort();
        let source = rendered.first()?;
        std::fs::rename(source, &target).ok()?;
        let _ = std::fs::remove_dir_all(&temporary);
        Some(target)
    }

    fn adjust_pdf_page(&mut self, delta: isize, cx: &mut Context<Self>) {
        let Some(asset) = self.selected().cloned() else {
            return;
        };
        let Some(source) = self.pdf_preview_source_path(&asset) else {
            return;
        };
        let (page, pages) = self.pdf_preview_page(&asset, &source);
        let next = (page as isize + delta).clamp(1, pages as isize) as usize;
        self.pdf_preview_state.borrow_mut().1 = next;
        cx.notify();
    }

    fn text_preview_content(&self, asset: &Asset) -> Option<Rc<String>> {
        if !matches!(
            asset.extension.as_str(),
            "txt"
                | "md"
                | "csv"
                | "json"
                | "xml"
                | "html"
                | "css"
                | "js"
                | "ts"
                | "rs"
                | "py"
                | "log"
                | "yaml"
                | "yml"
                | "toml"
                | "url"
                | "mhtml"
        ) {
            return None;
        }
        if let Some((id, text)) = self.text_preview_cache.borrow().as_ref()
            && id == &asset.id
        {
            return Some(text.clone());
        }
        let metadata = std::fs::metadata(&asset.managed_path).ok()?;
        let limit = 256_usize * 1024;
        let mut bytes = if metadata.len() as usize <= limit {
            std::fs::read(&asset.managed_path).ok()?
        } else {
            let mut file = std::fs::File::open(&asset.managed_path).ok()?;
            let mut buffer = vec![0_u8; limit];
            let read = std::io::Read::read(&mut file, &mut buffer).ok()?;
            buffer.truncate(read);
            buffer
        };
        if bytes.iter().take(1024).any(|byte| *byte == 0) {
            return None;
        }
        let truncated = metadata.len() as usize > bytes.len();
        let mut text = String::from_utf8_lossy(&bytes).into_owned();
        if truncated {
            text.push_str(
                "

… preview truncated …",
            );
        }
        bytes.clear();
        let text = Rc::new(text);
        *self.text_preview_cache.borrow_mut() = Some((asset.id.clone(), text.clone()));
        Some(text)
    }

    fn preview_overlay(&self, window: &Window, cx: &mut Context<Self>) -> Option<impl IntoElement> {
        if !self.preview_open {
            return None;
        }
        let asset = self.selected()?.clone();
        let content = if asset.is_image() {
            let viewport = window.viewport_size();
            let (fit_scale, preview_width, preview_height) =
                preview_image_metrics(&asset, viewport.width.as_f32(), viewport.height.as_f32());
            let scale = fit_scale * self.preview_zoom;
            let source_width = asset.width.unwrap_or(1).max(1) as f32;
            let source_height = asset.height.unwrap_or(1).max(1) as f32;
            let zoomed_width = (source_width * scale).max(1.0);
            let zoomed_height = (source_height * scale).max(1.0);
            let center_x = ((preview_width - zoomed_width) / 2.0).max(0.0);
            let center_y = ((preview_height - zoomed_height) / 2.0).max(0.0);
            let pan_x = self.preview_pan_x;
            let pan_y = self.preview_pan_y;
            let drag_asset = asset.clone();
            let mut annotations = self
                .library
                .as_ref()
                .and_then(|library| library.comments(&asset.id).ok())
                .unwrap_or_default()
                .into_iter()
                .filter_map(|comment| {
                    Some((
                        comment.x?,
                        comment.y?,
                        comment.width?,
                        comment.height?,
                        comment.text,
                        comment.id,
                    ))
                })
                .map(|(x, y, width, height, text, comment_id)| {
                    let label_text = text.clone();
                    let edit_text = text.clone();
                    let annotation_id = comment_id.clone();
                    let edit_asset = drag_asset.clone();
                    div()
                        .id(SharedString::from(format!("preview-comment-{comment_id}")))
                        .absolute()
                        .left(px((x as f32 * scale).max(0.0)))
                        .top(px((y as f32 * scale).max(0.0)))
                        .w(px((width as f32 * scale).max(4.0)))
                        .h(px((height as f32 * scale).max(4.0)))
                        .border_2()
                        .border_color(rgb(0xffc531))
                        .bg(rgb(0xffc531).opacity(0.08))
                        .on_mouse_down(
                            gpui::MouseButton::Left,
                            cx.listener(move |this, event: &gpui::MouseDownEvent, window, cx| {
                                let viewport = window.viewport_size();
                                let (fit_scale, _, _) = preview_image_metrics(
                                    &edit_asset,
                                    viewport.width.as_f32(),
                                    viewport.height.as_f32(),
                                );
                                let scale = fit_scale * this.preview_zoom;
                                let (origin_x, origin_y) = preview_scaled_image_origin(
                                    window,
                                    &edit_asset,
                                    this.preview_zoom,
                                );
                                let source_width = edit_asset.width.unwrap_or(1) as f32;
                                let source_height = edit_asset.height.unwrap_or(1) as f32;
                                let source_x =
                                    ((event.position.x.as_f32() - origin_x - this.preview_pan_x)
                                        / scale)
                                        .clamp(0.0, source_width);
                                let source_y =
                                    ((event.position.y.as_f32() - origin_y - this.preview_pan_y)
                                        / scale)
                                        .clamp(0.0, source_height);
                                let right = x as f32 + width as f32;
                                let bottom = y as f32 + height as f32;
                                let resize_slop = 14.0 / scale.max(0.01);
                                let action = if (source_x - right).abs() <= resize_slop
                                    && (source_y - bottom).abs() <= resize_slop
                                {
                                    PreviewDragAction::Resize(annotation_id.clone())
                                } else {
                                    PreviewDragAction::Move(annotation_id.clone())
                                };
                                this.preview_drag = Some(PreviewDrag {
                                    mode: PreviewDragMode::Annotation,
                                    action,
                                    start_x: source_x,
                                    start_y: source_y,
                                    current_x: source_x,
                                    current_y: source_y,
                                    initial_x: x as f32,
                                    initial_y: y as f32,
                                    initial_width: width as f32,
                                    initial_height: height as f32,
                                });
                                this.edit_comment(
                                    annotation_id.clone(),
                                    edit_text.clone(),
                                    window,
                                    cx,
                                );
                                cx.stop_propagation();
                                cx.notify();
                            }),
                        )
                        .child(
                            div()
                                .absolute()
                                .left_0()
                                .top(px(-22.0))
                                .px_2()
                                .py(px(1.0))
                                .rounded_md()
                                .bg(rgb(0xffc531))
                                .text_xs()
                                .text_color(rgb(0x1c1c1c))
                                .child(label_text),
                        )
                        .into_any_element()
                })
                .collect::<Vec<_>>();
            if let Some(draft) = self.preview_drag.clone() {
                let (x, y, width, height) = preview_drag_rect(&draft);
                let x = x * scale;
                let y = y * scale;
                let width = width * scale;
                let height = height * scale;
                let color = match draft.mode {
                    PreviewDragMode::Annotation => 0xffc531,
                    PreviewDragMode::Crop => 0x3b82f6,
                };
                annotations.push(
                    div()
                        .absolute()
                        .left(px(x.max(0.0)))
                        .top(px(y.max(0.0)))
                        .w(px(width.max(4.0)))
                        .h(px(height.max(4.0)))
                        .border_2()
                        .border_color(rgb(color))
                        .bg(rgb(color).opacity(0.12))
                        .into_any_element(),
                );
            }
            let drag_mode = self.preview_drag_mode;
            let preview_source = self.preview_source_path(&asset, cx);
            div()
                .id("preview-image-surface")
                .relative()
                .w(px(preview_width))
                .h(px(preview_height))
                .rounded_xl()
                .overflow_hidden()
                .bg(rgb(0x17181c))
                .shadow_lg()
                .on_mouse_down(
                    gpui::MouseButton::Left,
                    cx.listener(move |this, event: &gpui::MouseDownEvent, window, cx| {
                        let Some(mode) = drag_mode else {
                            if this.preview_zoom > 1.0 {
                                this.preview_pan_drag = Some((
                                    event.position.x.as_f32(),
                                    event.position.y.as_f32(),
                                    this.preview_pan_x,
                                    this.preview_pan_y,
                                ));
                                cx.stop_propagation();
                                cx.notify();
                            }
                            return;
                        };
                        let viewport = window.viewport_size();
                        let (fit_scale, _, _) = preview_image_metrics(
                            &drag_asset,
                            viewport.width.as_f32(),
                            viewport.height.as_f32(),
                        );
                        let scale = fit_scale * this.preview_zoom;
                        let (origin_x, origin_y) =
                            preview_scaled_image_origin(window, &drag_asset, this.preview_zoom);
                        let source_width = drag_asset.width.unwrap_or(1) as f32;
                        let source_height = drag_asset.height.unwrap_or(1) as f32;
                        let x = ((event.position.x.as_f32() - origin_x - this.preview_pan_x)
                            / scale)
                            .clamp(0.0, source_width);
                        let y = ((event.position.y.as_f32() - origin_y - this.preview_pan_y)
                            / scale)
                            .clamp(0.0, source_height);
                        this.preview_drag = Some(PreviewDrag {
                            mode,
                            action: PreviewDragAction::Create,
                            start_x: x,
                            start_y: y,
                            current_x: x,
                            current_y: y,
                            initial_x: x,
                            initial_y: y,
                            initial_width: 0.0,
                            initial_height: 0.0,
                        });
                        cx.stop_propagation();
                        cx.notify();
                    }),
                )
                .child(
                    div()
                        .absolute()
                        .left(px(pan_x + center_x))
                        .top(px(pan_y + center_y))
                        .w(px(zoomed_width))
                        .h(px(zoomed_height))
                        .child(
                            img(preview_source)
                                .w(px(zoomed_width))
                                .h(px(zoomed_height))
                                .object_fit(ObjectFit::Contain),
                        )
                        .children(annotations),
                )
                .into_any_element()
        } else if let Some(text) = self.text_preview_content(&asset) {
            let line_count = text.lines().count();
            let viewport = window.viewport_size();
            let preview_width = (viewport.width.as_f32() - 64.0).clamp(320.0, 760.0);
            let preview_height = (viewport.height.as_f32() - 120.0).clamp(260.0, 520.0);
            v_flex()
                .w(px(preview_width))
                .h(px(preview_height))
                .rounded_xl()
                .overflow_hidden()
                .bg(rgb(0x10141b))
                .shadow_lg()
                .child(
                    h_flex()
                        .h(px(42.0))
                        .px_4()
                        .items_center()
                        .justify_between()
                        .bg(rgb(0x171c25))
                        .child(
                            div()
                                .text_sm()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(rgb(th(0xe8edf5, 0x2d3542)))
                                .child(asset.extension.to_uppercase()),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(rgb(th(0x8792a3, 0xa3a9b4)))
                                .child(format!("{line_count} lines")),
                        ),
                )
                .child(
                    v_flex()
                        .id("preview-text-scroll")
                        .flex_1()
                        .min_h(px(0.0))
                        .overflow_y_scroll()
                        .p_4()
                        .child(
                            div()
                                .font_family("monospace")
                                .text_xs()
                                .line_height(px(18.0))
                                .text_color(rgb(th(0xd6e0ee, 0x455064)))
                                .child(text.as_str().to_string()),
                        ),
                )
                .into_any_element()
        } else if asset.is_video() {
            let playing_here = self.playback_asset.as_deref() == Some(asset.id.as_str());
            let frame = playing_here
                .then(|| self.video_frames.get(self.video_frame_index).cloned())
                .flatten();
            let image_path = frame.or_else(|| asset.thumbnail_path.clone());
            if let Some(path) = image_path {
                let progress = if playing_here && self.video_frames.len() > 1 {
                    asset
                        .duration_seconds
                        .filter(|duration| *duration > 0.0)
                        .map(|duration| {
                            (self.video_position_seconds / duration).clamp(0.0, 1.0) as f32
                        })
                        .unwrap_or(0.0)
                } else {
                    0.0
                };
                let bounds_cell = self.preview_video_progress_bounds.clone();
                let click_bounds = self.preview_video_progress_bounds.clone();
                div()
                    .relative()
                    .max_w(px(760.0))
                    .max_h(px(520.0))
                    .rounded_xl()
                    .overflow_hidden()
                    .bg(rgb(0x17181c))
                    .shadow_lg()
                    .child(img(path).object_fit(ObjectFit::Contain))
                    .children((playing_here && self.video_frames.len() > 1).then(|| {
                        div()
                            .absolute()
                            .bottom_0()
                            .left_0()
                            .h(px(4.0))
                            .w(px(760.0 * progress))
                            .bg(rgb(0x3975f5))
                            .into_any_element()
                    }))
                    .child(
                        div()
                            .absolute()
                            .bottom_0()
                            .left_0()
                            .right_0()
                            .h(px(10.0))
                            .cursor_pointer()
                            .on_mouse_down(
                                gpui::MouseButton::Left,
                                cx.listener(move |this, event: &gpui::MouseDownEvent, _, cx| {
                                    let fraction = click_bounds
                                        .borrow()
                                        .map(|bounds| {
                                            (event.position.x.as_f32() - bounds.origin.x.as_f32())
                                                / bounds.size.width.as_f32().max(1.0)
                                        })
                                        .unwrap_or(0.0);
                                    cx.stop_propagation();
                                    this.seek_video_fraction(fraction as f64, cx);
                                }),
                            )
                            .child(
                                canvas(
                                    move |bounds, _, _| {
                                        *bounds_cell.borrow_mut() = Some(bounds);
                                    },
                                    |_, _, _, _| {},
                                )
                                .absolute()
                                .inset_0(),
                            ),
                    )
                    .child(
                        div()
                            .absolute()
                            .bottom_0()
                            .left_0()
                            .right_0()
                            .flex()
                            .justify_center()
                            .pb_3()
                            .child(
                                h_flex()
                                    .id("preview-video-transport")
                                    .gap_1()
                                    .px_2()
                                    .py_1()
                                    .on_click(cx.listener(|_, _, _, cx| cx.stop_propagation()))
                                    .rounded_full()
                                    .bg(rgba(0x17181cd8))
                                    .child(
                                        Button::new("preview-video-back")
                                            .ghost()
                                            .xsmall()
                                            .label("-5s")
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.seek_video(-5.0, cx)
                                            })),
                                    )
                                    .child(
                                        Button::new("preview-video-toggle")
                                            .secondary()
                                            .xsmall()
                                            .label(if playing_here && self.video_playing {
                                                "Pause"
                                            } else {
                                                "Play"
                                            })
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.toggle_playback(cx)
                                            })),
                                    )
                                    .child(
                                        Button::new("preview-video-forward")
                                            .ghost()
                                            .xsmall()
                                            .label("+5s")
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.seek_video(5.0, cx)
                                            })),
                                    )
                                    .child(
                                        Button::new("preview-video-loop")
                                            .ghost()
                                            .xsmall()
                                            .label(if self.video_loop { "Loop on" } else { "Loop" })
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.video_loop = !this.video_loop;
                                                this.status = if this.video_loop {
                                                    "Video loop enabled".into()
                                                } else {
                                                    "Video loop disabled".into()
                                                };
                                                this.save_preferences();
                                                cx.notify();
                                            })),
                                    )
                                    .child(
                                        Button::new("preview-video-speed")
                                            .ghost()
                                            .xsmall()
                                            .label(format!("{}×", self.playback_speed))
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.cycle_playback_speed(cx)
                                            })),
                                    )
                                    .child(
                                        Button::new("preview-video-volume-down")
                                            .ghost()
                                            .xsmall()
                                            .label("Vol-")
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.adjust_audio_volume(-0.1, cx)
                                            })),
                                    )
                                    .child(
                                        Button::new("preview-video-volume-up")
                                            .ghost()
                                            .xsmall()
                                            .label("Vol+")
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.adjust_audio_volume(0.1, cx)
                                            })),
                                    ),
                            ),
                    )
                    .into_any_element()
            } else {
                div()
                    .w(px(640.0))
                    .h(px(360.0))
                    .rounded_xl()
                    .bg(rgb(0x17181c))
                    .shadow_lg()
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_color(rgb(th(0xffffff, 0x24262d)))
                    .child("Video preview unavailable")
                    .into_any_element()
            }
        } else if asset.is_audio() {
            let playing_here = self.playback_asset.as_deref() == Some(asset.id.as_str());
            let position = if playing_here {
                self.audio_sink
                    .as_ref()
                    .map(|sink| sink.get_pos().as_secs_f64())
                    .unwrap_or(0.0)
            } else {
                0.0
            };
            let progress = asset
                .duration_seconds
                .filter(|duration| *duration > 0.0)
                .map(|duration| (position / duration).clamp(0.0, 1.0) as f32)
                .unwrap_or(0.0);
            let bounds_cell = self.preview_audio_progress_bounds.clone();
            let click_bounds = self.preview_audio_progress_bounds.clone();
            let mut surface = div()
                .relative()
                .max_w(px(760.0))
                .max_h(px(520.0))
                .rounded_xl()
                .overflow_hidden()
                .bg(rgb(0x17181c))
                .shadow_lg();
            if let Some(thumbnail) = asset.thumbnail_path.clone() {
                surface = surface.child(img(thumbnail).object_fit(ObjectFit::Contain));
            } else {
                surface = surface.child(
                    div()
                        .w(px(640.0))
                        .h(px(280.0))
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_color(rgb(th(0xffffff, 0x24262d)))
                        .child(asset.extension.to_uppercase()),
                );
            }
            surface
                .children(playing_here.then(|| {
                    div()
                        .absolute()
                        .bottom_0()
                        .left_0()
                        .h(px(4.0))
                        .w(px(760.0 * progress))
                        .bg(rgb(0x3975f5))
                        .into_any_element()
                }))
                .child(
                    div()
                        .absolute()
                        .bottom_0()
                        .left_0()
                        .right_0()
                        .h(px(10.0))
                        .cursor_pointer()
                        .on_mouse_down(
                            gpui::MouseButton::Left,
                            cx.listener(move |this, event: &gpui::MouseDownEvent, _, cx| {
                                let fraction = click_bounds
                                    .borrow()
                                    .map(|bounds| {
                                        (event.position.x.as_f32() - bounds.origin.x.as_f32())
                                            / bounds.size.width.as_f32().max(1.0)
                                    })
                                    .unwrap_or(0.0);
                                cx.stop_propagation();
                                this.seek_audio_fraction(fraction as f64, cx);
                            }),
                        )
                        .child(
                            canvas(
                                move |bounds, _, _| {
                                    *bounds_cell.borrow_mut() = Some(bounds);
                                },
                                |_, _, _, _| {},
                            )
                            .absolute()
                            .inset_0(),
                        ),
                )
                .child(
                    div()
                        .absolute()
                        .bottom_0()
                        .left_0()
                        .right_0()
                        .flex()
                        .justify_center()
                        .pb_3()
                        .child(
                            h_flex()
                                .id("preview-audio-transport")
                                .gap_1()
                                .px_2()
                                .py_1()
                                .on_click(cx.listener(|_, _, _, cx| cx.stop_propagation()))
                                .rounded_full()
                                .bg(rgba(0x17181cd8))
                                .child(
                                    Button::new("preview-audio-back")
                                        .ghost()
                                        .xsmall()
                                        .label("-5s")
                                        .on_click(
                                            cx.listener(|this, _, _, cx| this.seek_audio(-5.0, cx)),
                                        ),
                                )
                                .child(
                                    Button::new("preview-audio-toggle")
                                        .secondary()
                                        .xsmall()
                                        .label(
                                            if playing_here
                                                && self
                                                    .audio_sink
                                                    .as_ref()
                                                    .is_some_and(|sink| !sink.is_paused())
                                            {
                                                "Pause"
                                            } else {
                                                "Play"
                                            },
                                        )
                                        .on_click(
                                            cx.listener(|this, _, _, cx| this.toggle_playback(cx)),
                                        ),
                                )
                                .child(
                                    Button::new("preview-audio-forward")
                                        .ghost()
                                        .xsmall()
                                        .label("+5s")
                                        .on_click(
                                            cx.listener(|this, _, _, cx| this.seek_audio(5.0, cx)),
                                        ),
                                )
                                .child(
                                    Button::new("preview-audio-speed")
                                        .ghost()
                                        .xsmall()
                                        .label(format!("{}×", self.playback_speed))
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.cycle_playback_speed(cx)
                                        })),
                                )
                                .child(
                                    Button::new("preview-audio-volume-down")
                                        .ghost()
                                        .xsmall()
                                        .label("Vol-")
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.adjust_audio_volume(-0.1, cx)
                                        })),
                                )
                                .child(
                                    Button::new("preview-audio-volume-up")
                                        .ghost()
                                        .xsmall()
                                        .label("Vol+")
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.adjust_audio_volume(0.1, cx)
                                        })),
                                ),
                        ),
                )
                .into_any_element()
        } else if let Some(pdf_source) = self.pdf_preview_source_path(&asset) {
            let (page, page_count) = self.pdf_preview_page(&asset, &pdf_source);
            let image_path = self
                .pdf_page_image(&asset, &pdf_source, page)
                .or_else(|| asset.thumbnail_path.clone());
            let mut surface = div()
                .relative()
                .max_w(px(760.0))
                .max_h(px(520.0))
                .rounded_xl()
                .overflow_hidden()
                .bg(rgb(0x17181c))
                .shadow_lg();
            if let Some(path) = image_path {
                surface = surface.child(img(path).object_fit(ObjectFit::Contain));
            } else {
                surface = surface.child(
                    div()
                        .w(px(640.0))
                        .h(px(360.0))
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_color(rgb(th(0xffffff, 0x24262d)))
                        .child("PDF preview unavailable"),
                );
            }
            surface
                .child(
                    div()
                        .absolute()
                        .bottom_0()
                        .left_0()
                        .right_0()
                        .flex()
                        .justify_center()
                        .pb_3()
                        .child(
                            h_flex()
                                .id("preview-pdf-transport")
                                .gap_2()
                                .px_2()
                                .py_1()
                                .items_center()
                                .on_click(cx.listener(|_, _, _, cx| cx.stop_propagation()))
                                .rounded_full()
                                .bg(rgba(0x17181cd8))
                                .child(
                                    Button::new("preview-pdf-previous")
                                        .ghost()
                                        .xsmall()
                                        .label("Prev")
                                        .disabled(page <= 1)
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.adjust_pdf_page(-1, cx)
                                        })),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(rgb(th(0xffffff, 0x24262d)))
                                        .child(format!("{page} / {page_count}")),
                                )
                                .child(
                                    Button::new("preview-pdf-next")
                                        .ghost()
                                        .xsmall()
                                        .label("Next")
                                        .disabled(page >= page_count)
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.adjust_pdf_page(1, cx)
                                        })),
                                ),
                        ),
                )
                .into_any_element()
        } else if let Some(thumbnail) = asset.thumbnail_path.clone() {
            div()
                .max_w(px(760.0))
                .max_h(px(520.0))
                .rounded_xl()
                .overflow_hidden()
                .bg(rgb(0x17181c))
                .shadow_lg()
                .child(img(thumbnail).object_fit(ObjectFit::Contain))
                .into_any_element()
        } else {
            v_flex()
                .w(px(520.0))
                .h(px(320.0))
                .rounded_xl()
                .bg(rgb(th(0xffffff, 0x24262d)))
                .items_center()
                .justify_center()
                .gap_3()
                .shadow_lg()
                .child(
                    div()
                        .text_3xl()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(asset.extension.to_uppercase()),
                )
                .child(
                    div()
                        .text_sm()
                        .text_color(rgb(th(0x777d88, 0x9aa1ad)))
                        .child("Quick preview for this file type is not implemented yet."),
                )
                .into_any_element()
        };
        let preview_fit_scale = if asset.is_image() {
            let viewport = window.viewport_size();
            preview_image_metrics(&asset, viewport.width.as_f32(), viewport.height.as_f32()).0
        } else {
            1.0
        };
        let effective_zoom_percent = preview_fit_scale * self.preview_zoom * 100.0;
        let navigator = if self.show_preview_navigator {
            let assets = self.active_assets();
            let selected_index = assets
                .iter()
                .position(|candidate| candidate.id == asset.id)
                .unwrap_or(0);
            let mut start = selected_index.saturating_sub(4);
            let end = (start + 9).min(assets.len());
            start = end.saturating_sub(9);
            let items = (start..end)
                .filter_map(|index| {
                    let item = assets.get(index)?.clone();
                    let click_id = item.id.clone();
                    let selected_item = item.id == asset.id;
                    let image_path = item
                        .thumbnail_path
                        .clone()
                        .or_else(|| item.is_image().then(|| item.managed_path.clone()));
                    let mut tile = div()
                        .id(("preview-navigator-item", index))
                        .size(px(52.0))
                        .rounded_md()
                        .overflow_hidden()
                        .flex()
                        .items_center()
                        .justify_center()
                        .bg(rgb(th(0x252830, 0xd8dce2)))
                        .border_2()
                        .border_color(if selected_item {
                            rgb(0x3975f5)
                        } else {
                            rgba(0x00000000)
                        })
                        .cursor_pointer()
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.selected_assets.clear();
                            this.selected_asset = Some(click_id.clone());
                            this.preview_open = true;
                            this.preview_zoom = 1.0;
                            this.preview_pan_x = 0.0;
                            this.preview_pan_y = 0.0;
                            this.preview_pan_drag = None;
                            this.sync_inspector_inputs(window, cx);
                            cx.stop_propagation();
                            cx.notify();
                        }));
                    if let Some(path) = image_path {
                        tile = tile.child(img(path).object_fit(ObjectFit::Cover).size_full());
                    } else {
                        tile = tile.child(
                            div()
                                .text_xs()
                                .text_color(rgb(th(0xdde2ea, 0x4d5562)))
                                .child(item.extension.to_uppercase()),
                        );
                    }
                    Some(tile.into_any_element())
                })
                .collect::<Vec<_>>();
            vec![
                h_flex()
                    .id("preview-navigator")
                    .gap_1()
                    .p_1()
                    .rounded_lg()
                    .bg(rgba(0x17181cd8))
                    .children(items)
                    .into_any_element(),
            ]
        } else {
            Vec::new()
        };
        Some(
            div()
                .id("preview-backdrop")
                .absolute()
                .inset_0()
                .flex()
                .items_center()
                .justify_center()
                .bg(rgb(0x000000).opacity(0.72))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.preview_open = false;
                    cx.notify();
                }))
                .on_mouse_move(
                    cx.listener(|this, event: &gpui::MouseMoveEvent, window, cx| {
                        this.update_preview_drag(event.position, window, cx)
                    }),
                )
                .on_mouse_up(
                    gpui::MouseButton::Left,
                    cx.listener(|this, event: &gpui::MouseUpEvent, window, cx| {
                        this.finish_preview_drag(event.position, window, cx)
                    }),
                )
                .on_mouse_up_out(
                    gpui::MouseButton::Left,
                    cx.listener(|this, event: &gpui::MouseUpEvent, window, cx| {
                        this.finish_preview_drag(event.position, window, cx)
                    }),
                )
                .child(
                    v_flex()
                        .id("preview-content")
                        .gap_3()
                        .items_center()
                        .on_click(cx.listener(|_, _, _, cx| cx.stop_propagation()))
                        .child(content)
                        .child(
                            div()
                                .text_sm()
                                .text_color(rgb(th(0xffffff, 0x24262d)))
                                .child(asset.name.clone()),
                        )
                        .children(if asset.is_image() {
                            vec![
                                h_flex()
                                    .gap_2()
                                    .items_center()
                                    .child(
                                        Button::new("preview-zoom-out")
                                            .outline()
                                            .xsmall()
                                            .label("-")
                                            .on_click(cx.listener(|this, _, window, cx| {
                                                this.adjust_preview_zoom(0.8, window, cx)
                                            })),
                                    )
                                    .child(
                                        div()
                                            .id("preview-zoom-percent")
                                            .cursor_pointer()
                                            .text_xs()
                                            .text_color(rgb(th(0xffffff, 0x24262d)))
                                            .child(format!("{effective_zoom_percent:.0}%"))
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.preview_zoom_presets_open =
                                                    !this.preview_zoom_presets_open;
                                                cx.notify();
                                            })),
                                    )
                                    .child(
                                        Button::new("preview-zoom-in")
                                            .outline()
                                            .xsmall()
                                            .label("+")
                                            .on_click(cx.listener(|this, _, window, cx| {
                                                this.adjust_preview_zoom(1.25, window, cx)
                                            })),
                                    )
                                    .child(
                                        Button::new("preview-zoom-actual")
                                            .outline()
                                            .xsmall()
                                            .label("1:1")
                                            .on_click(cx.listener(|this, _, window, cx| {
                                                this.set_preview_actual_size(window, cx)
                                            })),
                                    )
                                    .child(
                                        Button::new("preview-zoom-fit")
                                            .outline()
                                            .xsmall()
                                            .label("Fit")
                                            .on_click(cx.listener(|this, _, window, cx| {
                                                this.set_preview_zoom(1.0, window, cx, false)
                                            })),
                                    )
                                    .child(
                                        Button::new("preview-toggle-grayscale")
                                            .outline()
                                            .xsmall()
                                            .label(if self.preview_grayscale {
                                                "B&W on"
                                            } else {
                                                "B&W"
                                            })
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.toggle_preview_grayscale(cx)
                                            })),
                                    )
                                    .child(
                                        Button::new("preview-annotate")
                                            .outline()
                                            .xsmall()
                                            .label(
                                                if self.preview_drag_mode
                                                    == Some(PreviewDragMode::Annotation)
                                                {
                                                    "Annotating: drag on image"
                                                } else {
                                                    "Annotate"
                                                },
                                            )
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.preview_drag_mode = if this.preview_drag_mode
                                                    == Some(PreviewDragMode::Annotation)
                                                {
                                                    None
                                                } else {
                                                    Some(PreviewDragMode::Annotation)
                                                };
                                                cx.notify();
                                            })),
                                    )
                                    .child(
                                        Button::new("preview-crop")
                                            .outline()
                                            .xsmall()
                                            .label(
                                                if self.preview_drag_mode
                                                    == Some(PreviewDragMode::Crop)
                                                {
                                                    "Crop: drag on image"
                                                } else {
                                                    "Crop"
                                                },
                                            )
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.preview_drag_mode = if this.preview_drag_mode
                                                    == Some(PreviewDragMode::Crop)
                                                {
                                                    None
                                                } else {
                                                    Some(PreviewDragMode::Crop)
                                                };
                                                cx.notify();
                                            })),
                                    )
                                    .into_any_element(),
                                if self.preview_zoom_presets_open {
                                    h_flex()
                                        .gap_1()
                                        .items_center()
                                        .flex_wrap()
                                        .children(
                                            [
                                                5_usize, 10, 25, 50, 100, 125, 150, 200, 300, 400,
                                                800,
                                            ]
                                            .into_iter()
                                            .map(
                                                |percent| {
                                                    let selected = effective_zoom_percent.round()
                                                        as usize
                                                        == percent;
                                                    let button = if selected {
                                                        Button::new((
                                                            "preview-zoom-preset",
                                                            percent,
                                                        ))
                                                        .primary()
                                                    } else {
                                                        Button::new((
                                                            "preview-zoom-preset",
                                                            percent,
                                                        ))
                                                        .outline()
                                                    };
                                                    button
                                                        .xsmall()
                                                        .label(format!("{percent}%"))
                                                        .on_click(cx.listener(
                                                            move |this, _, window, cx| {
                                                                this.preview_zoom_presets_open =
                                                                    false;
                                                                this.set_preview_zoom_percent(
                                                                    percent as f32,
                                                                    window,
                                                                    cx,
                                                                );
                                                            },
                                                        ))
                                                        .into_any_element()
                                                },
                                            ),
                                        )
                                        .into_any_element()
                                } else {
                                    div().into_any_element()
                                },
                            ]
                        } else {
                            Vec::new()
                        })
                        .children(navigator),
                ),
        )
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
        let assets = self.active_assets();
        let count = assets.len();
        let sidebar = self.sidebar(cx);
        let toolbar = self.toolbar(cx);
        let grid = self.grid(&assets, window, cx);
        let duplicate_bar = self.duplicate_resolution_bar(cx);
        let inspector = self.inspector(cx);

        div()
            .id("aerie-root")
            .key_context("Aerie")
            .track_focus(&self.focus_handle)
            .on_action(cx.listener(Self::on_next_asset))
            .on_action(cx.listener(Self::on_previous_asset))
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
                                .child(
                                    v_flex()
                                        .flex_1()
                                        .min_w_0()
                                        .h_full()
                                        .child(
                                            h_flex()
                                                .h(px(34.0))
                                                .px_5()
                                                .items_center()
                                                .justify_between()
                                                .child(
                                                    div()
                                                        .text_xs()
                                                        .text_color(rgb(th(0x777d89, 0x9aa1ad)))
                                                        .child(format!("{count} assets")),
                                                )
                                                .child(
                                                    div()
                                                        .text_xs()
                                                        .text_color(rgb(th(0x777d89, 0x9aa1ad)))
                                                        .child(self.status.clone()),
                                                ),
                                        )
                                        .children(duplicate_bar)
                                        .child(div().flex_1().min_h(px(0.0)).child(grid)),
                                )
                                .children(if self.show_inspector {
                                    vec![inspector]
                                } else {
                                    Vec::new()
                                }),
                        ),
                    ),
            )
            .children(self.catalog_context_menu_overlay(cx))
            .children(self.asset_context_menu_overlay(cx))
            .children(self.quick_search_overlay(cx))
            .children(self.preview_overlay(window, cx))
            .children(self.shortcut_overlay(window, cx))
            .children(self.password_overlay(cx))
    }
}

fn shortcut_overrides_path() -> PathBuf {
    dirs::data_local_dir()
        .unwrap_or_else(|| dirs::home_dir().unwrap_or_else(|| PathBuf::from(".")))
        .join("aerie")
        .join("shortcuts.json")
}

fn shortcut_overrides() -> HashMap<String, String> {
    let path = shortcut_overrides_path();
    std::fs::read_to_string(path)
        .ok()
        .and_then(|text| serde_json::from_str::<serde_json::Value>(&text).ok())
        .and_then(|value| value.as_object().cloned())
        .map(|object| {
            object
                .iter()
                .filter_map(|(action, key)| {
                    key.as_str().map(|key| (action.clone(), key.to_string()))
                })
                .collect()
        })
        .unwrap_or_default()
}

fn binding<A: gpui::Action>(
    _cx: &gpui::App,
    overrides: &HashMap<String, String>,
    action_name: &str,
    default: &'static str,
    action: A,
) -> Option<KeyBinding> {
    let configured = overrides
        .get(action_name)
        .cloned()
        .unwrap_or_else(|| default.to_string());
    if configured.trim().is_empty() {
        return None;
    }
    let configured: &'static str = Box::leak(configured.into_boxed_str());
    let keystrokes = if gpui::Keystroke::parse(configured).is_ok() {
        configured
    } else {
        default
    };
    if keystrokes.trim().is_empty() || gpui::Keystroke::parse(keystrokes).is_err() {
        return None;
    }
    Some(KeyBinding::new(keystrokes, action, Some("Aerie && !Input")))
}

fn register_key_bindings(cx: &mut gpui::App) {
    let overrides = shortcut_overrides();
    cx.clear_key_bindings();
    cx.bind_keys(
        [
            binding(cx, &overrides, "NextAsset", "right", NextAsset),
            binding(cx, &overrides, "PreviousAsset", "left", PreviousAsset),
            binding(cx, &overrides, "TogglePreview", "space", TogglePreview),
            binding(cx, &overrides, "ToggleSlideshow", "f5", ToggleSlideshow),
            binding(cx, &overrides, "ClosePreview", "escape", ClosePreview),
            binding(cx, &overrides, "TrashSelection", "delete", TrashSelection),
            binding(
                cx,
                &overrides,
                "TrashSelection",
                "backspace",
                TrashSelection,
            ),
            binding(cx, &overrides, "DuplicateAsset", "ctrl-d", DuplicateAsset),
            binding(cx, &overrides, "SelectAllAssets", "ctrl-a", SelectAllAssets),
            binding(cx, &overrides, "FocusSearch", "ctrl-f", FocusSearch),
            binding(
                cx,
                &overrides,
                "FocusSearchAll",
                "ctrl-alt-f",
                FocusSearchAll,
            ),
            binding(cx, &overrides, "RenameSelection", "f2", RenameSelection),
            binding(
                cx,
                &overrides,
                "SwitchLibraryShortcut",
                "ctrl-l",
                SwitchLibraryShortcut,
            ),
            binding(
                cx,
                &overrides,
                "FocusColorFilter",
                "alt-c",
                FocusColorFilter,
            ),
            binding(cx, &overrides, "FocusDateFilter", "alt-d", FocusDateFilter),
            binding(
                cx,
                &overrides,
                "FocusDurationFilter",
                "",
                FocusDurationFilter,
            ),
            binding(cx, &overrides, "FocusSizeFilter", "", FocusSizeFilter),
            binding(cx, &overrides, "FocusBpmFilter", "", FocusBpmFilter),
            binding(cx, &overrides, "FocusCameraFilter", "", FocusCameraFilter),
            binding(cx, &overrides, "FocusNoteFilter", "", FocusNoteFilter),
            binding(cx, &overrides, "FocusUrlFilter", "", FocusUrlFilter),
            binding(cx, &overrides, "FocusWidthFilter", "", FocusWidthFilter),
            binding(cx, &overrides, "FocusHeightFilter", "", FocusHeightFilter),
            binding(cx, &overrides, "QuickSearchOpen", "ctrl-j", QuickSearchOpen),
            binding(cx, &overrides, "PasteImport", "ctrl-v", PasteImport),
            binding(
                cx,
                &overrides,
                "ToggleFilterPanel",
                "ctrl-shift-f",
                ToggleFilterPanel,
            ),
            binding(
                cx,
                &overrides,
                "ResetFilterPanel",
                "ctrl-shift-alt-f",
                ResetFilterPanel,
            ),
            binding(
                cx,
                &overrides,
                "CopyTagsShortcut",
                "ctrl-shift-c",
                CopyTagsShortcut,
            ),
            binding(
                cx,
                &overrides,
                "PasteTagsShortcut",
                "ctrl-shift-v",
                PasteTagsShortcut,
            ),
            binding(cx, &overrides, "LayoutGridMode", "alt-1", LayoutGridMode),
            binding(
                cx,
                &overrides,
                "LayoutJustifiedMode",
                "alt-2",
                LayoutJustifiedMode,
            ),
            binding(
                cx,
                &overrides,
                "LayoutWaterfallMode",
                "alt-3",
                LayoutWaterfallMode,
            ),
            binding(cx, &overrides, "LayoutListMode", "alt-4", LayoutListMode),
            binding(cx, &overrides, "ViewAllMode", "ctrl-1", ViewAllMode),
            binding(cx, &overrides, "ViewUnfiledMode", "ctrl-2", ViewUnfiledMode),
            binding(
                cx,
                &overrides,
                "ViewUntaggedMode",
                "ctrl-3",
                ViewUntaggedMode,
            ),
            binding(cx, &overrides, "ViewRecentMode", "ctrl-4", ViewRecentMode),
            binding(cx, &overrides, "ViewRandomMode", "ctrl-5", ViewRandomMode),
            binding(cx, &overrides, "ViewTrashMode", "ctrl-7", ViewTrashMode),
            binding(cx, &overrides, "ZoomInShortcut", "ctrl-=", ZoomInShortcut),
            binding(cx, &overrides, "ZoomOutShortcut", "ctrl--", ZoomOutShortcut),
            binding(cx, &overrides, "ZoomActualSize", "ctrl-0", ZoomActualSize),
            binding(cx, &overrides, "ZoomFitShortcut", "ctrl-9", ZoomFitShortcut),
            binding(
                cx,
                &overrides,
                "ToggleGrayscalePreview",
                "ctrl-alt-g",
                ToggleGrayscalePreview,
            ),
            binding(
                cx,
                &overrides,
                "PlaybackStepForward",
                "ctrl-right",
                PlaybackStepForward,
            ),
            binding(
                cx,
                &overrides,
                "PlaybackStepBackward",
                "ctrl-left",
                PlaybackStepBackward,
            ),
            binding(
                cx,
                &overrides,
                "PlaybackVolumeUp",
                "ctrl-up",
                PlaybackVolumeUp,
            ),
            binding(
                cx,
                &overrides,
                "PlaybackVolumeDown",
                "ctrl-down",
                PlaybackVolumeDown,
            ),
            binding(
                cx,
                &overrides,
                "PlaybackSpeedUp",
                "shift-.",
                PlaybackSpeedUp,
            ),
            binding(
                cx,
                &overrides,
                "PlaybackSpeedDown",
                "shift-,",
                PlaybackSpeedDown,
            ),
            binding(
                cx,
                &overrides,
                "PreviousVideoFrame",
                "[",
                PreviousVideoFrame,
            ),
            binding(cx, &overrides, "NextVideoFrame", "]", NextVideoFrame),
            binding(
                cx,
                &overrides,
                "PreviousTenVideoFrames",
                "shift-[",
                PreviousTenVideoFrames,
            ),
            binding(
                cx,
                &overrides,
                "NextTenVideoFrames",
                "shift-]",
                NextTenVideoFrames,
            ),
            binding(
                cx,
                &overrides,
                "CopyCurrentVideoFrame",
                "shift-c",
                CopyCurrentVideoFrame,
            ),
            binding(
                cx,
                &overrides,
                "SaveCurrentVideoFrame",
                "shift-s",
                SaveCurrentVideoFrame,
            ),
            binding(
                cx,
                &overrides,
                "CopyPathShortcut",
                "ctrl-alt-c",
                CopyPathShortcut,
            ),
            binding(
                cx,
                &overrides,
                "CopyFolderPathShortcut",
                "ctrl-alt-shift-c",
                CopyFolderPathShortcut,
            ),
            binding(cx, &overrides, "CopyNameShortcut", "", CopyNameShortcut),
            binding(
                cx,
                &overrides,
                "CopyEagleLinkShortcut",
                "",
                CopyEagleLinkShortcut,
            ),
            binding(cx, &overrides, "CopyBase64Shortcut", "", CopyBase64Shortcut),
            binding(
                cx,
                &overrides,
                "CopyThumbnailShortcut",
                "",
                CopyThumbnailShortcut,
            ),
            binding(
                cx,
                &overrides,
                "RefreshThumbnailShortcut",
                "ctrl-alt-r",
                RefreshThumbnailShortcut,
            ),
            binding(
                cx,
                &overrides,
                "ClipboardThumbnailShortcut",
                "ctrl-shift-alt-t",
                ClipboardThumbnailShortcut,
            ),
            binding(
                cx,
                &overrides,
                "FileThumbnailShortcut",
                "ctrl-alt-t",
                FileThumbnailShortcut,
            ),
            binding(
                cx,
                &overrides,
                "ResetThumbnailShortcut",
                "",
                ResetThumbnailShortcut,
            ),
            binding(
                cx,
                &overrides,
                "RotateImageShortcut",
                "shift-r",
                RotateImageShortcut,
            ),
            binding(
                cx,
                &overrides,
                "FlipImageShortcut",
                "shift-f",
                FlipImageShortcut,
            ),
            binding(
                cx,
                &overrides,
                "ExportSelectionShortcut",
                "ctrl-e",
                ExportSelectionShortcut,
            ),
            binding(
                cx,
                &overrides,
                "OpenSelectedAsset",
                "shift-enter",
                OpenSelectedAsset,
            ),
            binding(
                cx,
                &overrides,
                "OpenAssetLink",
                "ctrl-shift-o",
                OpenAssetLink,
            ),
            binding(
                cx,
                &overrides,
                "RevealSelectedFile",
                "ctrl-enter",
                RevealSelectedFile,
            ),
            binding(
                cx,
                &overrides,
                "ToggleFolderLock",
                "ctrl-shift-l",
                ToggleFolderLock,
            ),
            binding(
                cx,
                &overrides,
                "ToggleSidebarPanel",
                "ctrl-alt-1",
                ToggleSidebarPanel,
            ),
            binding(
                cx,
                &overrides,
                "ToggleInspectorPanel",
                "ctrl-alt-2",
                ToggleInspectorPanel,
            ),
            binding(
                cx,
                &overrides,
                "ToggleAllPanels",
                "ctrl-alt-3",
                ToggleAllPanels,
            ),
            binding(
                cx,
                &overrides,
                "ToggleCardNames",
                "ctrl-alt-4",
                ToggleCardNames,
            ),
            binding(
                cx,
                &overrides,
                "ToggleCardMetadata",
                "ctrl-alt-5",
                ToggleCardMetadata,
            ),
            binding(cx, &overrides, "OpenPreferences", "ctrl-,", OpenPreferences),
            binding(
                cx,
                &overrides,
                "ToggleSubfolderItems",
                "ctrl-alt-7",
                ToggleSubfolderItems,
            ),
            binding(
                cx,
                &overrides,
                "ToggleCardAnnotations",
                "ctrl-alt-6",
                ToggleCardAnnotations,
            ),
            binding(
                cx,
                &overrides,
                "TogglePreviewNavigator",
                "ctrl-alt-8",
                TogglePreviewNavigator,
            ),
            binding(
                cx,
                &overrides,
                "AddToLastFolder",
                "shift-d",
                AddToLastFolder,
            ),
            binding(cx, &overrides, "UndoImageEdit", "ctrl-z", UndoImageEdit),
            binding(
                cx,
                &overrides,
                "RedoImageEdit",
                "ctrl-shift-z",
                RedoImageEdit,
            ),
        ]
        .into_iter()
        .flatten(),
    );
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

fn csv_escape(value: &str) -> String {
    if value.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", value.replace('"', "\"\""))
    } else {
        value.to_string()
    }
}

fn load_preferences(root: &std::path::Path) -> Preferences {
    std::fs::read(root.join("preferences.json"))
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

fn unique_export_path(directory: &std::path::Path, name: &str) -> PathBuf {
    let candidate = directory.join(name);
    if !candidate.exists() {
        return candidate;
    }
    let path = std::path::Path::new(name);
    let stem = path
        .file_stem()
        .and_then(|value| value.to_str())
        .unwrap_or("asset");
    let extension = path.extension().and_then(|value| value.to_str());
    for index in 2..10_000 {
        let filename = match extension {
            Some(extension) => format!("{stem}-{index}.{extension}"),
            None => format!("{stem}-{index}"),
        };
        let candidate = directory.join(filename);
        if !candidate.exists() {
            return candidate;
        }
    }
    directory.join(format!("{}-{}", uuid::Uuid::new_v4(), name))
}

fn builder_smart_rule(field: &str, op: &str, value: &str) -> SmartRule {
    let (field, value) = match field {
        "annotation" => ("notes", value),
        "fileSize" => ("size", value),
        other => (other, value),
    };
    SmartRule {
        field: field.to_string(),
        op: op.to_string(),
        value: value.to_string(),
    }
}

fn section_label(text: &'static str) -> impl IntoElement {
    div()
        .text_xs()
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(rgb(th(0x858a94, 0xa3a9b4)))
        .child(text)
}

fn meta_row(label: &'static str, value: String) -> impl IntoElement {
    h_flex()
        .justify_between()
        .gap_3()
        .child(
            div()
                .text_xs()
                .text_color(rgb(th(0x878c96, 0xa3a9b4)))
                .child(label),
        )
        .child(
            div()
                .text_xs()
                .text_color(rgb(0x343842))
                .text_ellipsis()
                .child(value),
        )
}

fn artwork(asset: &Asset, width: Pixels, height: Pixels, large: bool) -> AnyElement {
    let image_path = if large {
        if asset.is_image() {
            Some(asset.managed_path.clone())
        } else {
            asset.thumbnail_path.clone()
        }
    } else if asset.is_image() {
        asset
            .thumbnail_path
            .clone()
            .or_else(|| Some(asset.managed_path.clone()))
    } else {
        asset.thumbnail_path.clone()
    };
    if let Some(path) = image_path {
        return div()
            .w(width)
            .h(height)
            .bg(rgb(th(0xe8e9ed, 0x33363e)))
            .child(img(path).object_fit(ObjectFit::Cover).size_full())
            .into_any_element();
    }
    let accent = match asset.kind() {
        "Video" => 0x7357d9,
        "Audio" => 0x209a77,
        "Font" => 0xc16b31,
        _ => 0x677181,
    };
    v_flex()
        .w(width)
        .h(height)
        .bg(rgb(th(0xecedf1, 0x30343c)))
        .items_center()
        .justify_center()
        .gap_2()
        .child(
            div()
                .px_3()
                .py_1()
                .rounded_md()
                .bg(rgb(accent))
                .text_color(rgb(th(0xffffff, 0x24262d)))
                .text_xs()
                .font_weight(FontWeight::SEMIBOLD)
                .child(asset.extension.to_uppercase()),
        )
        .child(
            div()
                .text_xs()
                .text_color(rgb(th(0x777d88, 0x9aa1ad)))
                .child(asset.kind()),
        )
        .into_any_element()
}

fn preview_drag_rect(draft: &PreviewDrag) -> (f32, f32, f32, f32) {
    let dx = draft.current_x - draft.start_x;
    let dy = draft.current_y - draft.start_y;
    match draft.action {
        PreviewDragAction::Create => (
            draft.start_x.min(draft.current_x),
            draft.start_y.min(draft.current_y),
            (draft.start_x - draft.current_x).abs(),
            (draft.start_y - draft.current_y).abs(),
        ),
        PreviewDragAction::Move(_) => (
            draft.initial_x + dx,
            draft.initial_y + dy,
            draft.initial_width,
            draft.initial_height,
        ),
        PreviewDragAction::Resize(_) => (
            draft.initial_x,
            draft.initial_y,
            (draft.initial_width + dx).max(4.0),
            (draft.initial_height + dy).max(4.0),
        ),
    }
}

fn preview_image_metrics(
    asset: &Asset,
    viewport_width: f32,
    viewport_height: f32,
) -> (f32, f32, f32) {
    let source_width = asset.width.unwrap_or(1).max(1) as f32;
    let source_height = asset.height.unwrap_or(1).max(1) as f32;
    let max_width = (viewport_width * 0.82).clamp(220.0, 980.0);
    let max_height = (viewport_height * 0.68).clamp(180.0, 680.0);
    let scale = (max_width / source_width).min(max_height / source_height);
    (
        scale,
        (source_width * scale).max(1.0),
        (source_height * scale).max(1.0),
    )
}

fn preview_image_origin(window: &Window, asset: &Asset) -> (f32, f32) {
    let viewport = window.viewport_size();
    let (_, preview_width, preview_height) =
        preview_image_metrics(asset, viewport.width.as_f32(), viewport.height.as_f32());
    let overlay_extra_height = 76.0;
    (
        (viewport.width.as_f32() - preview_width) / 2.0,
        (viewport.height.as_f32() - preview_height - overlay_extra_height) / 2.0,
    )
}

fn preview_scaled_image_origin(window: &Window, asset: &Asset, zoom: f32) -> (f32, f32) {
    let (origin_x, origin_y) = preview_image_origin(window, asset);
    let viewport = window.viewport_size();
    let (fit_scale, preview_width, preview_height) =
        preview_image_metrics(asset, viewport.width.as_f32(), viewport.height.as_f32());
    let scale = fit_scale * zoom;
    let zoomed_width = asset.width.unwrap_or(1).max(1) as f32 * scale;
    let zoomed_height = asset.height.unwrap_or(1).max(1) as f32 * scale;
    (
        origin_x + ((preview_width - zoomed_width) / 2.0).max(0.0),
        origin_y + ((preview_height - zoomed_height) / 2.0).max(0.0),
    )
}

fn parse_hex(color: &str) -> Option<u32> {
    let hex = color.trim_start_matches('#');
    if hex.len() == 6 {
        u32::from_str_radix(hex, 16).ok()
    } else {
        None
    }
}

fn parse_scaled_size(value: &str) -> Option<f64> {
    let lower = value.trim().to_lowercase();
    let multiplier = if lower.ends_with("gb") {
        1_000_000_000.0
    } else if lower.ends_with("mb") {
        1_000_000.0
    } else if lower.ends_with("kb") {
        1_000.0
    } else if lower.ends_with('g') {
        1_000_000_000.0
    } else if lower.ends_with('m') {
        1_000_000.0
    } else if lower.ends_with('k') {
        1_000.0
    } else {
        1.0
    };
    let numeric = lower
        .trim_end_matches("gb")
        .trim_end_matches("mb")
        .trim_end_matches("kb")
        .trim_end_matches(['g', 'm', 'k', 'b'])
        .trim();
    numeric.parse::<f64>().ok().map(|value| value * multiplier)
}

fn scaled_size_query_match(actual: f64, query: &str) -> bool {
    let query = query.trim();
    if let Some(negated) = query.strip_prefix('!') {
        return !scaled_size_query_match(actual, negated);
    }
    if let Some(value) = query.strip_prefix(">=") {
        return parse_scaled_size(value).is_some_and(|value| actual >= value);
    }
    if let Some(value) = query.strip_prefix("<=") {
        return parse_scaled_size(value).is_some_and(|value| actual <= value);
    }
    if let Some(value) = query.strip_prefix('>') {
        return parse_scaled_size(value).is_some_and(|value| actual > value);
    }
    if let Some(value) = query.strip_prefix('<') {
        return parse_scaled_size(value).is_some_and(|value| actual < value);
    }
    let separator = if query.contains("..") { ".." } else { "-" };
    if let Some((minimum, maximum)) = query.split_once(separator) {
        return parse_scaled_size(minimum).is_some_and(|minimum| actual >= minimum)
            && parse_scaled_size(maximum).is_some_and(|maximum| actual <= maximum);
    }
    parse_scaled_size(query).is_some_and(|value| actual >= value)
}

fn numeric_query_match(actual: Option<f64>, query: &str) -> bool {
    let query = query.trim();
    if let Some(negated) = query.strip_prefix('!') {
        return actual.is_some() && !numeric_query_match(actual, negated);
    }
    let Some(actual) = actual else {
        return false;
    };
    if let Some(value) = query.strip_prefix(">=") {
        return value.parse::<f64>().is_ok_and(|value| actual >= value);
    }
    if let Some(value) = query.strip_prefix("<=") {
        return value.parse::<f64>().is_ok_and(|value| actual <= value);
    }
    if let Some(value) = query.strip_prefix('>') {
        return value.parse::<f64>().is_ok_and(|value| actual > value);
    }
    if let Some(value) = query.strip_prefix('<') {
        return value.parse::<f64>().is_ok_and(|value| actual < value);
    }
    let separator = if query.contains("..") { ".." } else { "-" };
    if let Some((minimum, maximum)) = query.split_once(separator) {
        return minimum
            .parse::<f64>()
            .is_ok_and(|minimum| actual >= minimum)
            && maximum
                .parse::<f64>()
                .is_ok_and(|maximum| actual <= maximum);
    }
    query
        .parse::<f64>()
        .is_ok_and(|value| (actual - value).abs() < 0.001)
}

fn format_duration(seconds: f64) -> String {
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

fn format_size(bytes: u64) -> String {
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
