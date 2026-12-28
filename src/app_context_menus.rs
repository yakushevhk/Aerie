use crate::*;

impl Aerie {
    pub(crate) fn catalog_context_menu_overlay(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let (target, x, y) = self.catalog_context_menu.clone()?;
        let item = |key: &'static str,
                    label: &'static str,
                    action: std::rc::Rc<dyn Fn(&mut Self, &mut Window, &mut Context<Self>)>,
                    cx: &mut Context<Self>| {
            let action_click = action.clone();
            let action_key = action;
            div()
                .id(key)
                .role(Role::MenuItem)
                .aria_label(tr(label))
                .tab_index(0)
                .focus(|row| row.bg(rgb(th(0xdfe7f5, 0x2b3d59))))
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
                .child(tr(label))
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.catalog_context_menu = None;
                    action_click(this, window, cx);
                    cx.notify();
                }))
                .on_key_down(
                    cx.listener(move |this, event: &gpui::KeyDownEvent, window, cx| {
                        if matches!(event.keystroke.key.as_str(), "enter" | "space") {
                            this.catalog_context_menu = None;
                            action_key(this, window, cx);
                            cx.notify();
                        }
                    }),
                )
                .into_any_element()
        };
        let mut items = Vec::new();
        match &target {
            SidebarSelection::Folder(folder) => {
                let password_folder = folder.clone();
                items.push(item(
                    "catalog-folder-password",
                    "Protect / unlock…",
                    Rc::new(move |this, window, cx| {
                        this.open_password_prompt(password_folder.clone(), window, cx);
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
        let viewport_width = window.viewport_size().width.as_f32();
        let viewport_height = window.viewport_size().height.as_f32();
        let menu_width = 224.0_f32.min((viewport_width - 16.0).max(160.0));
        let menu_height = (items.len() as f32 * 31.0 + 8.0)
            .min((viewport_height - 16.0).max(120.0))
            .max(40.0);
        let left = x.min((viewport_width - menu_width - 8.0).max(8.0));
        let top = y.min((viewport_height - menu_height - 8.0).max(8.0));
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
                        .role(Role::Menu)
                        .aria_label("Folder actions")
                        .key_context("Modal")
                        .absolute()
                        .left(px(left))
                        .top(px(top))
                        .w(px(menu_width))
                        .h(px(menu_height))
                        .overflow_y_scroll()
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

    pub(crate) fn asset_context_menu_overlay(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let (id, x, y) = self.asset_context_menu.clone()?;
        let asset = self.assets.iter().find(|asset| asset.id == id)?.clone();
        let in_trash = asset.trashed;
        let item = |key: &'static str,
                    label: &'static str,
                    action: std::rc::Rc<dyn Fn(&mut Self, &mut Window, &mut Context<Self>)>,
                    cx: &mut Context<Self>| {
            let action_click = action.clone();
            let action_key = action;
            div()
                .id(key)
                .role(Role::MenuItem)
                .aria_label(tr(label))
                .tab_index(0)
                .focus(|row| row.bg(rgb(th(0xdfe7f5, 0x2b3d59))))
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
                .child(tr(label))
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.asset_context_menu = None;
                    this.asset_context_menu_section = None;
                    action_click(this, window, cx);
                    cx.notify();
                }))
                .on_key_down(
                    cx.listener(move |this, event: &gpui::KeyDownEvent, window, cx| {
                        if matches!(event.keystroke.key.as_str(), "enter" | "space") {
                            this.asset_context_menu = None;
                            this.asset_context_menu_section = None;
                            action_key(this, window, cx);
                            cx.notify();
                        }
                    }),
                )
                .into_any_element()
        };
        let section =
            |key: &'static str, label: &'static str, active: bool, cx: &mut Context<Self>| {
                div()
                    .id(key)
                    .role(Role::Button)
                    .aria_label(tr(label))
                    .aria_expanded(active)
                    .tab_index(0)
                    .focus(|row| row.bg(rgb(th(0xdfe7f5, 0x2b3d59))))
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
                    .child(div().flex_1().child(tr(label)))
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
                    .on_key_down(cx.listener(move |this, event: &gpui::KeyDownEvent, _, cx| {
                        if matches!(event.keystroke.key.as_str(), "enter" | "space") {
                            this.asset_context_menu_section = if active { None } else { Some(key) };
                            cx.notify();
                        }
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
                    "context-add-last-folder",
                    "· Add to last used folder",
                    Rc::new(|this, _, cx| this.add_selected_to_last_folder(cx)),
                    cx,
                ),
                item(
                    "context-remove-from-folder",
                    "· Remove from this folder",
                    Rc::new(|this, _, cx| this.remove_selected_from_current_folder(cx)),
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
                    "context-reanalyze-colors",
                    "· Re-analyze colors",
                    Rc::new(|this, _, cx| this.refresh_selected_thumbnail(cx)),
                    cx,
                ),
                item(
                    "context-thumbnail-bg-none",
                    "· Background: none",
                    Rc::new(|this, _, cx| {
                        this.set_thumbnail_background(ThumbnailBackground::None, cx)
                    }),
                    cx,
                ),
                item(
                    "context-thumbnail-bg-light",
                    "· Background: white",
                    Rc::new(|this, _, cx| {
                        this.set_thumbnail_background(ThumbnailBackground::Light, cx)
                    }),
                    cx,
                ),
                item(
                    "context-thumbnail-bg-gray",
                    "· Background: gray",
                    Rc::new(|this, _, cx| {
                        this.set_thumbnail_background(ThumbnailBackground::Gray, cx)
                    }),
                    cx,
                ),
                item(
                    "context-thumbnail-bg-dark",
                    "· Background: black",
                    Rc::new(|this, _, cx| {
                        this.set_thumbnail_background(ThumbnailBackground::Dark, cx)
                    }),
                    cx,
                ),
                item(
                    "context-thumbnail-bg-grid",
                    "· Background: grid",
                    Rc::new(|this, _, cx| {
                        this.set_thumbnail_background(ThumbnailBackground::Grid, cx)
                    }),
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
                item(
                    "context-combine-vertical",
                    "· Combine images vertically",
                    Rc::new(|this, _, cx| {
                        this.combine_selected_images(
                            aerie::library::CombineOrientation::Vertical,
                            cx,
                        )
                    }),
                    cx,
                ),
                item(
                    "context-combine-horizontal",
                    "· Combine images horizontally",
                    Rc::new(|this, _, cx| {
                        this.combine_selected_images(
                            aerie::library::CombineOrientation::Horizontal,
                            cx,
                        )
                    }),
                    cx,
                ),
            ]
        });
        let open_asset = asset.clone();
        let subtitles_loaded = asset
            .managed_path
            .parent()
            .and_then(|objects| aerie::subtitles::subtitle_sidecar_path(objects, &asset.id))
            .is_some();
        let viewport_width = window.viewport_size().width.as_f32();
        let viewport_height = window.viewport_size().height.as_f32();
        let menu_width = 280.0_f32.min((viewport_width - 16.0).max(180.0));
        let menu_height = 470.0_f32.min((viewport_height - 16.0).max(160.0));
        let left = x.min((viewport_width - menu_width - 8.0).max(8.0));
        let top = y.min((viewport_height - menu_height - 8.0).max(8.0));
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
                        .role(Role::Menu)
                        .aria_label("Asset actions")
                        .key_context("Modal")
                        .absolute()
                        .left(px(left))
                        .top(px(top))
                        .w(px(menu_width))
                        .h(px(menu_height))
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
                        .child(item(
                            "context-replace-file",
                            "Replace with file…",
                            Rc::new(|this, _, cx| this.pick_replacement_file(cx)),
                            cx,
                        ))
                        .children(asset.is_video().then(|| {
                            item(
                                "context-load-subtitles",
                                "Load subtitles…",
                                Rc::new(|this, _, cx| this.load_subtitles_for_selected(cx)),
                                cx,
                            )
                        }))
                        .children((asset.is_video() && subtitles_loaded).then(|| {
                            item(
                                "context-remove-subtitles",
                                "Remove subtitles",
                                Rc::new(|this, _, cx| this.remove_subtitles_for_selected(cx)),
                                cx,
                            )
                        }))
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
                            tr("Tags"),
                            selected_section == Some("context-section-tags"),
                            cx,
                        ))
                        .children(
                            tag_items
                                .map(|items| v_flex().pl_4().children(items).into_any_element()),
                        )
                        .child(section(
                            "context-section-folders",
                            tr("Folders"),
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
                            "context-export-files",
                            "Export to Computer",
                            Rc::new(|this, _, cx| this.export_selected_files(cx)),
                            cx,
                        ))
                        .child(item(
                            "context-export-eaglepack",
                            "Export as .eaglepack",
                            Rc::new(|this, _, cx| this.export_selected_eaglepack(cx)),
                            cx,
                        ))
                        .child(item(
                            "context-export-format",
                            "Export in Specified Format/Dimension …",
                            Rc::new(|this, window, cx| this.open_specified_export(window, cx)),
                            cx,
                        ))
                        .child(item(
                            "context-export-csv",
                            "Export to CSV",
                            Rc::new(|this, _, cx| this.export_selected_csv(cx)),
                            cx,
                        ))
                        .child(item(
                            "context-export-csv-safe",
                            "Export spreadsheet-safe CSV",
                            Rc::new(|this, _, cx| this.export_selected_csv_spreadsheet_safe(cx)),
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
}
