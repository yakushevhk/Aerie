use aerie::model::Asset;
use gpui_kit::Window;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PreviewDragMode {
    Annotation,
    Crop,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum PreviewDragAction {
    Create,
    Move(String),
    Resize(String),
}

#[derive(Clone, Debug)]
pub(crate) struct PreviewDrag {
    pub(crate) mode: PreviewDragMode,
    pub(crate) action: PreviewDragAction,
    pub(crate) start_x: f32,
    pub(crate) start_y: f32,
    pub(crate) current_x: f32,
    pub(crate) current_y: f32,
    pub(crate) initial_x: f32,
    pub(crate) initial_y: f32,
    pub(crate) initial_width: f32,
    pub(crate) initial_height: f32,
}

pub(crate) fn preview_drag_rect(draft: &PreviewDrag) -> (f32, f32, f32, f32) {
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

pub(crate) fn preview_image_metrics(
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

pub(crate) fn preview_image_origin(window: &Window, asset: &Asset) -> (f32, f32) {
    let viewport = window.viewport_size();
    let (_, preview_width, preview_height) =
        preview_image_metrics(asset, viewport.width.as_f32(), viewport.height.as_f32());
    let overlay_extra_height = 76.0;
    (
        (viewport.width.as_f32() - preview_width) / 2.0,
        (viewport.height.as_f32() - preview_height - overlay_extra_height) / 2.0,
    )
}

pub(crate) fn preview_scaled_image_origin(window: &Window, asset: &Asset, zoom: f32) -> (f32, f32) {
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
