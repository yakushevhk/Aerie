use gpui_kit::KeyBinding;
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::PathBuf;

pub mod actions {
    gpui_kit::actions!(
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
            QuickSearchNext,
            QuickSearchPrevious,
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
}

use actions::*;

pub fn shortcut_overrides_path() -> PathBuf {
    dirs::data_local_dir()
        .unwrap_or_else(|| dirs::home_dir().unwrap_or_else(|| PathBuf::from(".")))
        .join("aerie")
        .join("shortcuts.json")
}

pub fn shortcut_overrides() -> HashMap<String, String> {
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

fn binding<A: gpui_kit::Action>(
    _cx: &gpui_kit::App,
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
    let keystrokes = if gpui_kit::Keystroke::parse(configured).is_ok() {
        configured
    } else {
        default
    };
    if keystrokes.trim().is_empty() || gpui_kit::Keystroke::parse(keystrokes).is_err() {
        return None;
    }
    let context = if action_name == "QuickSearchOpen" {
        "Aerie"
    } else {
        "Aerie && !Input"
    };
    Some(KeyBinding::new(keystrokes, action, Some(context)))
}

pub fn register_key_bindings(cx: &mut gpui_kit::App) {
    let overrides = shortcut_overrides();
    thread_local! {
        static PLATFORM_KEY_BINDINGS: RefCell<Option<Vec<KeyBinding>>> = const { RefCell::new(None) };
    }
    let platform_bindings = PLATFORM_KEY_BINDINGS.with(|stored| {
        let mut stored = stored.borrow_mut();
        if let Some(bindings) = stored.as_ref() {
            return bindings.clone();
        }
        let bindings = cx
            .key_bindings()
            .borrow()
            .bindings()
            .cloned()
            .collect::<Vec<_>>();
        *stored = Some(bindings.clone());
        bindings
    });
    cx.clear_key_bindings();
    cx.bind_keys(platform_bindings);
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
    // Active modal panels set the "Modal" key context so Escape closes the
    // topmost dialog even while a text input has focus (the normal
    // ClosePreview binding is intentionally suppressed while Input is active).
    cx.bind_keys([
        KeyBinding::new(
            "up",
            QuickSearchPrevious,
            Some("Aerie && Modal && QuickSearch"),
        ),
        KeyBinding::new(
            "down",
            QuickSearchNext,
            Some("Aerie && Modal && QuickSearch"),
        ),
        KeyBinding::new("d", NextAsset, Some("Aerie && !Input")),
        KeyBinding::new("a", PreviousAsset, Some("Aerie && !Input")),
        KeyBinding::new("enter", TogglePreview, Some("Aerie && !Input")),
        KeyBinding::new("ctrl-r", RenameSelection, Some("Aerie && !Input")),
    ]);
    if !overrides
        .get("ClosePreview")
        .is_some_and(|value| value.trim().is_empty())
    {
        let modal_escape = overrides
            .get("ClosePreview")
            .cloned()
            .unwrap_or_else(|| "escape".to_string());
        let modal_escape: &'static str = Box::leak(modal_escape.into_boxed_str());
        if gpui_kit::Keystroke::parse(modal_escape).is_ok() {
            cx.bind_keys([KeyBinding::new(
                modal_escape,
                ClosePreview,
                Some("Aerie && Modal"),
            )]);
        }
    }
}

/// Additional key bindings registered outside the primary shortcut list.
/// These still participate in conflict detection in the shortcut editor.
const SECONDARY_SHORTCUT_BINDINGS: &[(&str, &str)] = &[
    ("TrashSelection", "backspace"),
    ("NextAsset", "d"),
    ("PreviousAsset", "a"),
    ("TogglePreview", "enter"),
    ("RenameSelection", "ctrl-r"),
    ("QuickSearchPrevious", "up"),
    ("QuickSearchNext", "down"),
];

pub fn shortcut_conflict(
    action: &str,
    value: &str,
    overrides: &HashMap<String, String>,
) -> Option<(String, String)> {
    let candidate_key = value.trim();
    if candidate_key.is_empty() {
        return None;
    }
    for spec in SHORTCUT_SPECS {
        if spec.action == action {
            continue;
        }
        let configured = overrides
            .get(spec.action)
            .cloned()
            .unwrap_or_else(|| spec.default.to_string());
        if !configured.trim().is_empty() && configured.trim().eq_ignore_ascii_case(candidate_key) {
            return Some((spec.action.to_string(), configured.trim().to_string()));
        }
        if !overrides.contains_key(spec.action) {
            for (extra_action, extra) in SECONDARY_SHORTCUT_BINDINGS {
                if *extra_action == spec.action && extra.eq_ignore_ascii_case(candidate_key) {
                    return Some((spec.action.to_string(), (*extra).to_string()));
                }
            }
        }
    }
    for (extra_action, extra) in SECONDARY_SHORTCUT_BINDINGS {
        if *extra_action == action || overrides.contains_key(*extra_action) {
            continue;
        }
        if extra.eq_ignore_ascii_case(candidate_key) {
            return Some(((*extra_action).to_string(), (*extra).to_string()));
        }
    }
    None
}

pub struct ShortcutSpec {
    pub action: &'static str,
    pub label: &'static str,
    pub default: &'static str,
}

pub const SHORTCUT_SPECS: &[ShortcutSpec] = &[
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn conflict_detection_covers_primary_and_secondary_bindings() {
        let overrides = HashMap::new();
        for (action, key, expected) in [
            ("NextAsset", "right", None),
            ("NextAsset", "alt-1", Some("LayoutGridMode")),
            ("NextAsset", "backspace", Some("TrashSelection")),
            ("PreviousAsset", "d", Some("NextAsset")),
            ("TogglePreview", "backspace", Some("TrashSelection")),
            ("NextAsset", "enter", Some("TogglePreview")),
            ("NextAsset", "ctrl-r", Some("RenameSelection")),
            ("NextAsset", "up", Some("QuickSearchPrevious")),
            ("NextAsset", "down", Some("QuickSearchNext")),
        ] {
            let conflict = shortcut_conflict(action, key, &overrides).map(|(other, _)| other);
            assert_eq!(conflict.as_deref(), expected, "conflict for {action}={key}");
        }
        let mut overrides = HashMap::new();
        overrides.insert("LayoutGridMode".into(), "ctrl-alt-9".into());
        assert_eq!(shortcut_conflict("NextAsset", "alt-1", &overrides), None);
    }
}
