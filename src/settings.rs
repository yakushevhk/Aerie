use crate::{AnnotationFilter, FontFilter, LayoutMode, ShapeFilter};
use aerie::model::{KindFilter, SidebarSelection, SortMode};

#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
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

impl Preferences {
    pub fn normalize(&mut self) {
        if let Some(width) = self.card_width.as_mut() {
            *width = if width.is_finite() {
                width.clamp(112.0, 320.0)
            } else {
                176.0
            };
        }
        if let Some(accuracy) = self.color_accuracy.as_mut() {
            *accuracy = if accuracy.is_finite() {
                accuracy.clamp(5.0, 40.0)
            } else {
                20.0
            };
        }
        if let Some(volume) = self.playback_volume.as_mut() {
            *volume = if volume.is_finite() {
                volume.clamp(0.0, 1.5)
            } else {
                1.0
            };
        }
        if let Some(speed) = self.playback_speed.as_mut() {
            *speed = if speed.is_finite() {
                speed.clamp(0.25, 4.0)
            } else {
                1.0
            };
        }
        if let Some(budget) = self.cache_budget_mb.as_mut() {
            *budget = (*budget).clamp(64, 8192);
        }
        if let Some(filters) = self.saved_filters.as_mut() {
            for filter in filters.iter_mut() {
                if filter.id.trim().is_empty() {
                    filter.id = uuid::Uuid::new_v4().simple().to_string();
                }
                filter.name = filter.name.trim().chars().take(80).collect();
                if let Some(accuracy) = filter.color_accuracy.as_mut() {
                    *accuracy = if accuracy.is_finite() {
                        accuracy.clamp(5.0, 40.0)
                    } else {
                        20.0
                    };
                }
            }
            filters.retain(|filter| !filter.name.is_empty());
            filters.truncate(50);
        }
        if let Some(tags) = self.recent_tags.as_mut() {
            tags.retain(|tag| !tag.trim().is_empty());
            tags.truncate(12);
        }
    }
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

    #[test]
    fn normalize_clamps_preferences_and_repairs_saved_filters() {
        let mut preferences: Preferences = serde_json::from_str(
            r#"{"card_width":-5,"color_accuracy":999,"playback_volume":9,"playback_speed":0,"cache_budget_mb":1,"saved_filters":[{"id":"","name":"  Keep me  ","color_accuracy":-3},{"id":"x","name":"   "}],"recent_tags":["a","","b","c","d","e","f","g","h","i","j","k","l","m"]}"#,
        )
        .unwrap();
        preferences.normalize();
        assert_eq!(preferences.card_width, Some(112.0));
        assert_eq!(preferences.color_accuracy, Some(40.0));
        assert_eq!(preferences.playback_volume, Some(1.5));
        assert_eq!(preferences.playback_speed, Some(0.25));
        assert_eq!(preferences.cache_budget_mb, Some(64));
        let filters = preferences.saved_filters.unwrap();
        assert_eq!(filters.len(), 1);
        assert_eq!(filters[0].name, "Keep me");
        assert!(!filters[0].id.is_empty());
        assert_eq!(filters[0].color_accuracy, Some(5.0));
        assert_eq!(preferences.recent_tags.unwrap().len(), 12);
    }
}
