use crate::{AnnotationFilter, FontFilter, LayoutMode, ShapeFilter};
use aerie::model::{KindFilter, SidebarSelection, SortMode};

#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct SavedFilter {
    pub id: String,
    pub name: String,
    pub kind_filter: Option<KindFilter>,
    pub minimum_rating: Option<u8>,
    pub exact_rating: Option<u8>,
    pub selected_color: Option<String>,
    pub color_accuracy: Option<f32>,
    pub shape_filter: Option<ShapeFilter>,
    pub shape_filter_exclude: Option<bool>,
    pub annotation_filter: Option<AnnotationFilter>,
    pub annotation_filter_exclude: Option<bool>,
    pub font_filter: Option<FontFilter>,
    pub advanced_filter_exclude: Option<bool>,
    pub duration_filter: Option<String>,
    pub size_filter: Option<String>,
    pub bpm_filter: Option<String>,
    pub camera_filter: Option<String>,
    pub selected_cameras: Option<Vec<String>>,
    pub note_filter: Option<String>,
    pub url_filter: Option<String>,
    pub width_filter: Option<String>,
    pub height_filter: Option<String>,
    pub imported_date_filter: Option<String>,
    pub modified_date_filter: Option<String>,
    pub query: Option<String>,
    pub search_all: Option<bool>,
}

#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct Preferences {
    pub sort_mode: Option<SortMode>,
    pub kind_filter: Option<KindFilter>,
    pub minimum_rating: Option<u8>,
    pub exact_rating: Option<u8>,
    pub card_width: Option<f32>,
    pub layout_mode: Option<LayoutMode>,
    pub show_sidebar: Option<bool>,
    pub show_inspector: Option<bool>,
    pub show_card_names: Option<bool>,
    pub show_card_metadata: Option<bool>,
    pub include_subfolders: Option<bool>,
    pub show_card_annotations: Option<bool>,
    pub show_preview_navigator: Option<bool>,
    pub thumbnail_background: Option<crate::ThumbnailBackground>,
    pub last_folder: Option<String>,
    pub selection: Option<SidebarSelection>,
    pub filter_panel_open: Option<bool>,
    pub shape_filter: Option<ShapeFilter>,
    pub shape_filter_exclude: Option<bool>,
    pub annotation_filter: Option<AnnotationFilter>,
    pub font_filter: Option<FontFilter>,
    pub annotation_filter_exclude: Option<bool>,
    pub advanced_filter_exclude: Option<bool>,
    pub duration_filter: Option<String>,
    pub size_filter: Option<String>,
    pub bpm_filter: Option<String>,
    pub camera_filter: Option<String>,
    pub selected_cameras: Option<Vec<String>>,
    pub note_filter: Option<String>,
    pub url_filter: Option<String>,
    pub width_filter: Option<String>,
    pub height_filter: Option<String>,
    pub imported_date_filter: Option<String>,
    pub modified_date_filter: Option<String>,
    pub search_all: Option<bool>,
    pub playback_volume: Option<f32>,
    pub playback_speed: Option<f32>,
    pub video_loop: Option<bool>,
    pub selected_color: Option<String>,
    pub color_accuracy: Option<f32>,
    pub dark_mode: Option<bool>,
    pub interface_theme: Option<String>,
    pub preview_grayscale: Option<bool>,
    pub local_api_enabled: Option<bool>,
    pub auto_import_enabled: Option<bool>,
    pub cache_budget_mb: Option<u64>,
    pub language: Option<String>,
    pub collapsed_folders: Option<Vec<String>>,
    pub saved_filters: Option<Vec<SavedFilter>>,
    pub recent_tags: Option<Vec<String>>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saved_filters_roundtrip_and_legacy_preferences_remain_compatible() {
        let legacy: Preferences = serde_json::from_str("{}").unwrap();
        assert!(legacy.saved_filters.is_none());
        let mut preferences = Preferences::default();
        let _ = &legacy;
        assert!(legacy.recent_tags.is_none());
        preferences.saved_filters = Some(vec![SavedFilter {
            id: "f1".into(),
            name: "Five stars".into(),
            minimum_rating: Some(5),
            selected_color: Some("#ff0000".into()),
            ..Default::default()
        }]);
        preferences.recent_tags = Some(vec!["recent-a".into(), "recent-b".into()]);
        let json = serde_json::to_string(&preferences).unwrap();
        let loaded: Preferences = serde_json::from_str(&json).unwrap();
        let filters = loaded.saved_filters.unwrap();
        assert_eq!(filters.len(), 1);
        assert_eq!(filters[0].name, "Five stars");
        assert_eq!(filters[0].minimum_rating, Some(5));
        assert_eq!(
            loaded.recent_tags,
            Some(vec!["recent-a".into(), "recent-b".into()])
        );
    }
}
