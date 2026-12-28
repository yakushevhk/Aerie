use aerie::model::Asset;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::*;

use crate::theme::th;

pub(crate) fn section_label(text: &'static str) -> impl IntoElement {
    div()
        .text_xs()
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(rgb(th(0x626873, 0xa3a9b4)))
        .child(text)
}

pub(crate) fn meta_row(label: &'static str, value: String) -> impl IntoElement {
    h_flex()
        .justify_between()
        .gap_3()
        .child(
            div()
                .text_xs()
                .text_color(rgb(th(0x626873, 0xa3a9b4)))
                .child(label),
        )
        .child(
            div()
                .text_xs()
                .text_color(rgb(th(0x343842, 0xd8dde5)))
                .text_ellipsis()
                .child(value),
        )
}

pub(crate) fn artwork(
    asset: &Asset,
    width: Pixels,
    height: Pixels,
    large: bool,
    thumbnail_background: crate::ThumbnailBackground,
) -> AnyElement {
    let background: Background = match thumbnail_background {
        crate::ThumbnailBackground::None => rgb(th(0xe8e9ed, 0x33363e)).into(),
        crate::ThumbnailBackground::Light => rgb(0xffffff).into(),
        crate::ThumbnailBackground::Gray => rgb(0x777777).into(),
        crate::ThumbnailBackground::Dark => rgb(0x111111).into(),
        crate::ThumbnailBackground::Grid => checkerboard(rgb(0xc9ccd2), 8.0),
    };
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
        if large && !aerie::library::raster_within_decode_limit(&path) {
            return v_flex()
                .w(width)
                .h(height)
                .rounded_md()
                .overflow_hidden()
                .bg(rgb(th(0x2a1414, 0x3a2222)))
                .items_center()
                .justify_center()
                .p_4()
                .text_center()
                .text_xs()
                .text_color(rgb(th(0x8a2f2f, 0xf0b7b0)))
                .child(format!(
                    "{} · {}×{} exceeds the safe preview limit ({} MP)",
                    asset.extension.to_uppercase(),
                    asset.width.unwrap_or_default(),
                    asset.height.unwrap_or_default(),
                    aerie::library::MAX_IMAGE_PIXELS / 1_000_000
                ))
                .into_any_element();
        }
        return div()
            .w(width)
            .h(height)
            .rounded_md()
            .overflow_hidden()
            .bg(background)
            .child(img(path).object_fit(ObjectFit::Contain).size_full())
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
        .rounded_md()
        .overflow_hidden()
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
                .child(crate::tr(asset.kind())),
        )
        .into_any_element()
}
