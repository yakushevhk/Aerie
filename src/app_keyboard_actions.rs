use crate::*;

impl Aerie {
    pub(crate) fn modal_escape_key(
        &mut self,
        event: &gpui::KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if event.keystroke.key.eq_ignore_ascii_case("escape") {
            self.close_top_modal(window, cx);
        }
    }

    pub(crate) fn on_toggle_filter_panel(
        &mut self,
        _: &ToggleFilterPanel,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.filter_panel_open = !self.filter_panel_open;
        self.save_preferences();
        if self.filter_panel_open {
            self.modal_focus.focus(window, cx);
        }
        cx.notify();
    }

    pub(crate) fn on_reset_filter_panel(
        &mut self,
        _: &ResetFilterPanel,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.clear_advanced_filters(window, cx);
        self.filter_panel_open = false;
        self.kind_filter = KindFilter::All;
        self.save_preferences();
        cx.notify();
    }

    pub(crate) fn on_copy_tags_shortcut(
        &mut self,
        _: &CopyTagsShortcut,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.copy_tags(cx);
    }

    pub(crate) fn on_paste_tags_shortcut(
        &mut self,
        _: &PasteTagsShortcut,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.paste_tags(cx);
    }

    pub(crate) fn on_zoom_in(
        &mut self,
        _: &ZoomInShortcut,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.preview_open && self.selected().is_some_and(|asset| asset.is_image()) {
            self.adjust_preview_zoom(1.25, window, cx);
            return;
        }
        self.card_width = (self.card_width + 24.0).min(320.0);
        self.save_preferences();
        cx.notify();
    }

    pub(crate) fn on_zoom_out(
        &mut self,
        _: &ZoomOutShortcut,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.preview_open && self.selected().is_some_and(|asset| asset.is_image()) {
            self.adjust_preview_zoom(0.8, window, cx);
            return;
        }
        self.card_width = (self.card_width - 24.0).max(112.0);
        self.save_preferences();
        cx.notify();
    }

    pub(crate) fn on_zoom_actual(
        &mut self,
        _: &ZoomActualSize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.preview_open && self.selected().is_some_and(|asset| asset.is_image()) {
            self.set_preview_actual_size(window, cx);
            return;
        }
        self.card_width = 176.0;
        self.save_preferences();
        cx.notify();
    }

    pub(crate) fn on_zoom_fit(
        &mut self,
        _: &ZoomFitShortcut,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.preview_open {
            self.set_preview_zoom(1.0, window, cx, false);
        }
    }

    pub(crate) fn on_toggle_grayscale_preview(
        &mut self,
        _: &ToggleGrayscalePreview,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.preview_open {
            self.toggle_preview_grayscale(cx);
        }
    }

    pub(crate) fn on_playback_step_forward(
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

    pub(crate) fn on_playback_step_backward(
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

    pub(crate) fn on_playback_volume_up(
        &mut self,
        _: &PlaybackVolumeUp,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.adjust_audio_volume(0.1, cx);
    }

    pub(crate) fn on_playback_volume_down(
        &mut self,
        _: &PlaybackVolumeDown,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.adjust_audio_volume(-0.1, cx);
    }

    pub(crate) fn on_playback_speed_up(
        &mut self,
        _: &PlaybackSpeedUp,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.adjust_playback_speed(0.25, cx);
    }

    pub(crate) fn on_playback_speed_down(
        &mut self,
        _: &PlaybackSpeedDown,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.adjust_playback_speed(-0.25, cx);
    }

    pub(crate) fn on_previous_video_frame(
        &mut self,
        _: &PreviousVideoFrame,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.step_video_frames(-1, cx);
    }

    pub(crate) fn on_next_video_frame(
        &mut self,
        _: &NextVideoFrame,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.step_video_frames(1, cx);
    }

    pub(crate) fn on_previous_ten_video_frames(
        &mut self,
        _: &PreviousTenVideoFrames,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.step_video_frames(-10, cx);
    }

    pub(crate) fn on_next_ten_video_frames(
        &mut self,
        _: &NextTenVideoFrames,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.step_video_frames(10, cx);
    }

    pub(crate) fn on_save_current_video_frame(
        &mut self,
        _: &SaveCurrentVideoFrame,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.save_current_video_frame(cx);
    }

    pub(crate) fn on_copy_current_video_frame(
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

    pub(crate) fn on_copy_path_shortcut(
        &mut self,
        _: &CopyPathShortcut,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.copy_selected_paths(cx);
    }

    pub(crate) fn on_copy_folder_path_shortcut(
        &mut self,
        _: &CopyFolderPathShortcut,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.copy_selected_folder_paths(cx);
    }

    pub(crate) fn on_copy_name_shortcut(
        &mut self,
        _: &CopyNameShortcut,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.copy_selected_names(cx);
    }

    pub(crate) fn on_copy_eagle_link_shortcut(
        &mut self,
        _: &CopyEagleLinkShortcut,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.copy_selected_eagle_links(cx);
    }

    pub(crate) fn on_copy_base64_shortcut(
        &mut self,
        _: &CopyBase64Shortcut,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.copy_selected_base64(cx);
    }

    pub(crate) fn on_copy_thumbnail_shortcut(
        &mut self,
        _: &CopyThumbnailShortcut,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.copy_selected_thumbnail(cx);
    }

    pub(crate) fn on_refresh_thumbnail_shortcut(
        &mut self,
        _: &RefreshThumbnailShortcut,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.refresh_selected_thumbnail(cx);
    }

    pub(crate) fn on_clipboard_thumbnail_shortcut(
        &mut self,
        _: &ClipboardThumbnailShortcut,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.set_custom_thumbnail_from_clipboard(cx);
    }

    pub(crate) fn on_file_thumbnail_shortcut(
        &mut self,
        _: &FileThumbnailShortcut,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.set_custom_thumbnail_from_file(cx);
    }

    pub(crate) fn on_reset_thumbnail_shortcut(
        &mut self,
        _: &ResetThumbnailShortcut,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.reset_selected_thumbnail(cx);
    }

    pub(crate) fn on_rotate_image_shortcut(
        &mut self,
        _: &RotateImageShortcut,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.transform_selected_images("rotate90", cx);
    }

    pub(crate) fn on_flip_image_shortcut(
        &mut self,
        _: &FlipImageShortcut,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.transform_selected_images("flip-horizontal", cx);
    }

    pub(crate) fn on_export_selection_shortcut(
        &mut self,
        _: &ExportSelectionShortcut,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.export_selected(cx);
    }

    pub(crate) fn on_open_selected(
        &mut self,
        _: &OpenSelectedAsset,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(asset) = self.selected().cloned() {
            cx.open_with_system(&asset.managed_path);
            self.status = format!("Opened externally · {}", asset.name);
            cx.notify();
        }
    }

    pub(crate) fn on_open_asset_link(
        &mut self,
        _: &OpenAssetLink,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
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

    pub(crate) fn on_reveal_selected_file(
        &mut self,
        _: &RevealSelectedFile,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.reveal_selected_file(cx);
    }

    pub(crate) fn on_toggle_folder_lock(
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
            self.open_password_prompt(folder.clone(), window, cx);
            self.status = format!("Unlock folder · {folder}");
        } else {
            let entries = self
                .library
                .as_ref()
                .map(|library| library.folder_entries().unwrap_or_default())
                .unwrap_or_default();
            let protected_root = aerie::folder_security::resolve_lock_root(&entries, &folder)
                .filter(|root| {
                    entries
                        .iter()
                        .any(|entry| entry.name == *root && entry.password.is_some())
                });
            if let Some(root) = protected_root {
                let unlocked = self
                    .unlocked_folders
                    .iter()
                    .filter(|unlocked| {
                        *unlocked == &root
                            || root.starts_with(&format!("{unlocked}/"))
                            || unlocked.starts_with(&format!("{root}/"))
                    })
                    .cloned()
                    .collect::<Vec<_>>();
                for unlocked in unlocked {
                    self.unlocked_folders.remove(&unlocked);
                }
                self.status = format!("Folder locked · {root}");
                self.reload_assets(cx);
            } else {
                self.open_password_prompt(folder.clone(), window, cx);
                self.status = format!("Protect folder · {folder}");
            }
        }
        cx.notify();
    }

    pub(crate) fn on_undo_image_edit(
        &mut self,
        _: &UndoImageEdit,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.undo_selected_image_edit(cx);
    }

    pub(crate) fn on_redo_image_edit(
        &mut self,
        _: &RedoImageEdit,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.redo_selected_image_edit(cx);
    }

    pub(crate) fn on_toggle_sidebar_panel(
        &mut self,
        _: &ToggleSidebarPanel,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.show_sidebar = !self.show_sidebar;
        self.save_preferences();
        cx.notify();
    }

    pub(crate) fn on_toggle_inspector_panel(
        &mut self,
        _: &ToggleInspectorPanel,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.show_inspector = !self.show_inspector;
        self.save_preferences();
        cx.notify();
    }

    pub(crate) fn on_toggle_all_panels(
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

    pub(crate) fn on_toggle_card_names(
        &mut self,
        _: &ToggleCardNames,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.show_card_names = !self.show_card_names;
        self.save_preferences();
        cx.notify();
    }

    pub(crate) fn on_toggle_card_metadata(
        &mut self,
        _: &ToggleCardMetadata,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.show_card_metadata = !self.show_card_metadata;
        self.save_preferences();
        cx.notify();
    }

    pub(crate) fn on_open_preferences(
        &mut self,
        _: &OpenPreferences,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_shortcut_editor(window, cx);
    }

    pub(crate) fn on_toggle_subfolder_items(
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

    pub(crate) fn on_toggle_card_annotations(
        &mut self,
        _: &ToggleCardAnnotations,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.show_card_annotations = !self.show_card_annotations;
        self.save_preferences();
        cx.notify();
    }

    pub(crate) fn on_toggle_preview_navigator(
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

    pub(crate) fn on_add_to_last_folder(
        &mut self,
        _: &AddToLastFolder,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.add_selected_to_last_folder(cx);
    }

    pub(crate) fn on_duplicate_asset(
        &mut self,
        _: &DuplicateAsset,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.duplicate_selected(cx);
    }

    pub(crate) fn on_paste_import(
        &mut self,
        _: &PasteImport,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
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
            if !urls.is_empty() {
                self.pending_urls_after_import = urls;
            }
            self.import_paths(paths, cx);
        } else if let Some(image) = images.into_iter().next() {
            self.import_clipboard_image(image, cx);
        } else if !urls.is_empty() {
            self.start_url_imports(urls, cx);
        } else {
            self.status = "Clipboard has no files or URLs".into();
            cx.notify();
        }
    }

    pub(crate) fn on_toggle_preview(
        &mut self,
        _: &TogglePreview,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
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

    pub(crate) fn on_toggle_slideshow(
        &mut self,
        _: &ToggleSlideshow,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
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

    pub(crate) fn close_top_modal(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.pending_import_duplicates.take().is_some() {
            self.focus_handle.focus(window, cx);
            cx.notify();
            return true;
        }
        if self.pending_delete_ids.take().is_some() {
            self.focus_handle.focus(window, cx);
            cx.notify();
            return true;
        }
        if self.pending_file_replacement.take().is_some() {
            self.focus_handle.focus(window, cx);
            cx.notify();
            return true;
        }
        if self.specified_export_open {
            self.cancel_specified_export(cx);
            self.focus_handle.focus(window, cx);
            return true;
        }
        if self.password_folder.take().is_some() {
            self.password_status.clear();
            self.focus_handle.focus(window, cx);
            cx.notify();
            return true;
        }
        if self.dependencies_open {
            self.dependencies_open = false;
            self.focus_handle.focus(window, cx);
            cx.notify();
            return true;
        }
        if self.shortcut_editor_open {
            self.shortcut_editor_open = false;
            self.focus_handle.focus(window, cx);
            cx.notify();
            return true;
        }
        if self.smart_builder_open {
            self.smart_builder_open = false;
            self.editing_smart_folder = None;
            self.focus_handle.focus(window, cx);
            cx.notify();
            return true;
        }
        if self.quick_search_open {
            self.quick_search_open = false;
            self.focus_handle.focus(window, cx);
            cx.notify();
            return true;
        }
        if self.toolbar_overflow_open {
            self.toolbar_overflow_open = false;
            cx.notify();
            return true;
        }
        if self.asset_context_menu.take().is_some() {
            self.asset_context_menu_section = None;
            self.focus_handle.focus(window, cx);
            cx.notify();
            return true;
        }
        if self.catalog_context_menu.take().is_some() {
            self.focus_handle.focus(window, cx);
            cx.notify();
            return true;
        }
        if self.compact_navigation_open {
            self.compact_navigation_open = false;
            self.focus_handle.focus(window, cx);
            cx.notify();
            return true;
        }
        if self.filter_panel_open {
            self.filter_panel_open = false;
            self.save_preferences();
            self.focus_handle.focus(window, cx);
            cx.notify();
            return true;
        }
        false
    }

    pub(crate) fn on_close_preview(
        &mut self,
        _: &ClosePreview,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.close_top_modal(window, cx) {
            return;
        }
        let narrow_inspector = f32::from(window.viewport_size().width) < 960.0;
        if self.preview_open {
            self.preview_open = false;
            self.slideshow_active = false;
        } else if self.compact_navigation_open {
            self.compact_navigation_open = false;
            self.focus_handle.focus(window, cx);
        } else if narrow_inspector && self.show_inspector && self.selected().is_some() {
            self.show_inspector = false;
            self.save_preferences();
        } else {
            self.selected_assets.clear();
            self.selected_asset = None;
        }
        cx.notify();
    }

    pub(crate) fn on_trash_selection(
        &mut self,
        _: &TrashSelection,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.trash_or_restore(cx);
    }

    pub(crate) fn on_select_all(
        &mut self,
        _: &SelectAllAssets,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let _ = window;
        let ids = self
            .active_assets()
            .into_iter()
            .map(|asset| asset.id)
            .collect::<Vec<_>>();
        self.selected_asset = ids.first().cloned();
        self.selected_assets = ids.into_iter().collect();
        cx.notify();
    }

    pub(crate) fn on_quick_search_next(
        &mut self,
        _: &QuickSearchNext,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.quick_search_open {
            return;
        }
        let count = self.quick_search_results().len();
        if count > 0 {
            self.quick_search_selected = (self.quick_search_selected + 1) % count;
            cx.notify();
        }
    }

    pub(crate) fn on_quick_search_previous(
        &mut self,
        _: &QuickSearchPrevious,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.quick_search_open {
            return;
        }
        let count = self.quick_search_results().len();
        if count > 0 {
            self.quick_search_selected = (self.quick_search_selected + count - 1) % count;
            cx.notify();
        }
    }

    pub(crate) fn on_focus_search(
        &mut self,
        _: &FocusSearch,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.search_all = false;
        self.save_preferences();
        let handle = self.search_input.read(cx).focus_handle(cx);
        window.focus(&handle, cx);
        cx.notify();
    }

    pub(crate) fn on_focus_search_all(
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

    pub(crate) fn on_rename_selection(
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

    pub(crate) fn on_switch_library_shortcut(
        &mut self,
        _: &SwitchLibraryShortcut,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.switch_library(cx);
    }

    pub(crate) fn focus_filter_input(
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

    pub(crate) fn on_focus_color_filter(
        &mut self,
        _: &FocusColorFilter,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let input = self.color_filter_input.clone();
        self.focus_filter_input(input, "Color", window, cx);
    }

    pub(crate) fn on_focus_date_filter(
        &mut self,
        _: &FocusDateFilter,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let input = self.imported_date_filter_input.clone();
        self.focus_filter_input(input, "Date", window, cx);
    }

    pub(crate) fn on_focus_duration_filter(
        &mut self,
        _: &FocusDurationFilter,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let input = self.duration_filter_input.clone();
        self.focus_filter_input(input, "Duration", window, cx);
    }

    pub(crate) fn on_focus_size_filter(
        &mut self,
        _: &FocusSizeFilter,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let input = self.size_filter_input.clone();
        self.focus_filter_input(input, "Size", window, cx);
    }

    pub(crate) fn on_focus_bpm_filter(
        &mut self,
        _: &FocusBpmFilter,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let input = self.bpm_filter_input.clone();
        self.focus_filter_input(input, "BPM", window, cx);
    }

    pub(crate) fn on_focus_camera_filter(
        &mut self,
        _: &FocusCameraFilter,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let input = self.camera_filter_input.clone();
        self.focus_filter_input(input, "Camera", window, cx);
    }

    pub(crate) fn on_focus_note_filter(
        &mut self,
        _: &FocusNoteFilter,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let input = self.note_filter_input.clone();
        self.focus_filter_input(input, "Note", window, cx);
    }

    pub(crate) fn on_focus_url_filter(
        &mut self,
        _: &FocusUrlFilter,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let input = self.url_filter_input.clone();
        self.focus_filter_input(input, "URL", window, cx);
    }

    pub(crate) fn on_focus_width_filter(
        &mut self,
        _: &FocusWidthFilter,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let input = self.width_filter_input.clone();
        self.focus_filter_input(input, "Width", window, cx);
    }

    pub(crate) fn on_focus_height_filter(
        &mut self,
        _: &FocusHeightFilter,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let input = self.height_filter_input.clone();
        self.focus_filter_input(input, "Height", window, cx);
    }
}
