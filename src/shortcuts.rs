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
