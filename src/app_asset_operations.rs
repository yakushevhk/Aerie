use crate::*;

impl Aerie {
    pub(crate) fn set_selected_folder_cover(&mut self, cx: &mut Context<Self>) {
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

    pub(crate) fn toggle_pin_selected(&mut self, cx: &mut Context<Self>) {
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

    pub(crate) fn snapshot_assets(&self, ids: &[String]) -> Vec<Asset> {
        ids.iter()
            .filter_map(|id| self.assets.iter().find(|asset| asset.id == *id).cloned())
            .collect()
    }

    pub(crate) fn push_metadata_history(&mut self, snapshot: Vec<Asset>) {
        if !snapshot.is_empty() {
            self.operation_undo
                .push(OperationHistoryEntry::Metadata(snapshot));
            self.operation_redo.clear();
            self.persist_operation_history();
        }
    }

    pub(crate) fn capture_catalog_snapshot(
        &self,
        table_names: &[&str],
    ) -> CatalogOperationSnapshot {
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

    pub(crate) fn push_catalog_history(&mut self, table_names: &[&str]) {
        let snapshot = self.capture_catalog_snapshot(table_names);
        self.operation_undo
            .push(OperationHistoryEntry::Catalog(snapshot));
        self.operation_redo.clear();
        self.persist_operation_history();
    }

    pub(crate) fn replace_catalog_from_snapshot(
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

    pub(crate) fn push_smart_folder_history(&mut self) {
        self.operation_undo
            .push(OperationHistoryEntry::SmartFolders(
                self.smart_folders.clone(),
            ));
        self.operation_redo.clear();
        self.persist_operation_history();
    }

    pub(crate) fn replace_smart_folders_from_snapshot(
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

    pub(crate) fn mutate_selected(&mut self, cx: &mut Context<Self>, mutate: impl Fn(&mut Asset)) {
        let ids = self.selected_ids();
        self.mutate_assets(ids, cx, mutate);
    }

    pub(crate) fn mutate_assets(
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

    pub(crate) fn assign_dragged_assets_to_folder(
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

    pub(crate) fn assign_dragged_assets_to_tag(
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

    pub(crate) fn open_asset_context_menu(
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

    pub(crate) fn open_catalog_context_menu(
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

    pub(crate) fn sync_inspector_inputs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let notes = self
            .selected()
            .map(|asset| asset.notes.clone())
            .unwrap_or_default();
        self.notes_input
            .update(cx, |input, cx| input.set_value(notes, window, cx));
        let url = self
            .selected()
            .map(|asset| asset.url.clone())
            .unwrap_or_default();
        self.url_edit_input
            .update(cx, |input, cx| input.set_value(url, window, cx));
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

    fn record_recent_tag(&mut self, tag: &str) {
        let tag = tag.trim();
        if tag.is_empty() {
            return;
        }
        self.recent_tags
            .retain(|existing| !existing.eq_ignore_ascii_case(tag));
        self.recent_tags.insert(0, tag.to_string());
        self.recent_tags.truncate(12);
        self.save_preferences();
    }

    pub(crate) fn add_tag(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let tag = self.tag_input.read(cx).value().trim().to_string();
        if tag.is_empty() {
            return;
        }
        self.record_recent_tag(&tag);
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
        self.tag_input
            .update(cx, |input, cx| input.set_value("", window, cx));
        cx.notify();
    }

    pub(crate) fn add_tag_value(&mut self, tag: String, cx: &mut Context<Self>) {
        self.record_recent_tag(&tag);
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

    pub(crate) fn copy_tags(&mut self, cx: &mut Context<Self>) {
        let Some(asset) = self.selected() else {
            return;
        };
        cx.write_to_clipboard(ClipboardItem::new_string(asset.tags.join(", ")));
        self.status = format!("Copied {} tags", asset.tags.len());
        cx.notify();
    }

    pub(crate) fn paste_tags(&mut self, cx: &mut Context<Self>) {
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

    pub(crate) fn clear_tags(&mut self, cx: &mut Context<Self>) {
        self.mutate_selected(cx, |asset| asset.tags.clear());
    }

    pub(crate) fn add_folder(&mut self, cx: &mut Context<Self>) {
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

    pub(crate) fn move_to_folder(&mut self, cx: &mut Context<Self>) {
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

    pub(crate) fn add_folder_value(&mut self, folder: String, cx: &mut Context<Self>) {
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

    pub(crate) fn add_selected_to_last_folder(&mut self, cx: &mut Context<Self>) {
        let Some(folder) = self.last_folder.clone() else {
            self.status = "No recently used folder".into();
            cx.notify();
            return;
        };
        self.add_folder_value(folder, cx);
    }

    pub(crate) fn copy_folders(&mut self, cx: &mut Context<Self>) {
        let Some(asset) = self.selected() else {
            return;
        };
        cx.write_to_clipboard(ClipboardItem::new_string(asset.folders.join(", ")));
        self.status = format!("Copied {} folders", asset.folders.len());
        cx.notify();
    }

    pub(crate) fn paste_folders(&mut self, cx: &mut Context<Self>) {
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

    pub(crate) fn clear_folders(&mut self, cx: &mut Context<Self>) {
        self.mutate_selected(cx, |asset| asset.folders.clear());
    }

    pub(crate) fn remove_selected_from_current_folder(&mut self, cx: &mut Context<Self>) {
        let SidebarSelection::Folder(folder) = self.selection.clone() else {
            self.status = "Select a folder before removing items from it".into();
            cx.notify();
            return;
        };
        let count = self.selected_ids().len();
        self.mutate_selected(cx, |asset| {
            asset.folders.retain(|existing| existing != &folder);
        });
        self.status = format!("Removed {count} assets from {folder}");
        self.reload_assets(cx);
    }

    pub(crate) fn rename_selected(&mut self, cx: &mut Context<Self>) {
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
                let mut name =
                    aerie::library::expand_rename_pattern(pattern.as_str(), asset, index);
                if ids.len() > 1
                    && !pattern.contains("{n}")
                    && !pattern.contains("{index}")
                    && !pattern.contains("%N")
                    && !pattern.contains('%')
                {
                    let path = std::path::Path::new(&name);
                    let stem = path
                        .file_stem()
                        .and_then(|value| value.to_str())
                        .unwrap_or(&name);
                    let extension = path.extension().and_then(|value| value.to_str());
                    name = match extension {
                        Some(extension) => format!("{stem}-{:02}.{extension}", index + 1),
                        None => format!("{name}-{:02}", index + 1),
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

    pub(crate) fn remove_tag(&mut self, tag: String, cx: &mut Context<Self>) {
        self.mutate_selected(cx, |asset| {
            asset.tags.retain(|existing| existing != &tag);
        });
    }

    pub(crate) fn remove_folder(&mut self, folder: String, cx: &mut Context<Self>) {
        self.mutate_selected(cx, |asset| {
            asset.folders.retain(|existing| existing != &folder);
        });
    }

    pub(crate) fn editable_badges(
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
                .text_color(rgb(th(0x626873, 0xaab1bc)))
                .child(tr("None yet"))
                .into_any_element();
        }
        h_flex()
            .flex_wrap()
            .gap_1()
            .children(items.into_iter().enumerate().map(|(index, item)| {
                let value = item.clone();
                let value_click = value.clone();
                div()
                    .id((
                        "editable-badge",
                        if is_tag { index } else { index + 10_000 },
                    ))
                    .role(Role::Button)
                    .aria_label(format!(
                        "Remove {} {item}",
                        if is_tag { "tag" } else { "folder" }
                    ))
                    .tab_index(0)
                    .focus(|badge| badge.border_1().border_color(rgb(0x2f68dd)))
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
                            .text_color(rgb(th(0x9c2f2f, 0xf0aaaa)))
                    })
                    .child(format!("{item} ×"))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if is_tag {
                            this.remove_tag(value_click.clone(), cx);
                        } else {
                            this.remove_folder(value_click.clone(), cx);
                        }
                    }))
                    .on_key_down(cx.listener(move |this, event: &gpui::KeyDownEvent, _, cx| {
                        if matches!(event.keystroke.key.as_str(), "enter" | "space") {
                            if is_tag {
                                this.remove_tag(value.clone(), cx);
                            } else {
                                this.remove_folder(value.clone(), cx);
                            }
                        }
                    }))
            }))
            .into_any_element()
    }

    pub(crate) fn set_thumbnail_background(
        &mut self,
        background: ThumbnailBackground,
        cx: &mut Context<Self>,
    ) {
        self.thumbnail_background = background;
        self.save_preferences();
        self.status = format!("Thumbnail background · {}", tr(background.label()));
        cx.notify();
    }

    pub(crate) fn open_specified_export(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let raster_count = self
            .selected_ids()
            .iter()
            .filter_map(|id| self.assets.iter().find(|asset| &asset.id == id))
            .filter(|asset| asset.is_image())
            .count();
        if raster_count == 0 {
            self.status = "Select at least one raster image to export".into();
        } else {
            self.specified_export_open = true;
            let handle = self.specified_export_size_input.read(cx).focus_handle(cx);
            window.focus(&handle, cx);
            self.status = format!("Custom export · {raster_count} raster images");
        }
        cx.notify();
    }

    pub(crate) fn cancel_specified_export(&mut self, cx: &mut Context<Self>) {
        self.specified_export_open = false;
        cx.notify();
    }

    pub(crate) fn cancel_custom_export(&mut self, cx: &mut Context<Self>) {
        if let Some(control) = &self.export_control {
            control.cancel();
            self.status = tr("Cancelling custom export").into();
        }
        cx.notify();
    }

    pub(crate) fn retry_custom_export(&mut self, cx: &mut Context<Self>) {
        if self.export_control.is_some() {
            self.status = "A custom export is already running".into();
            cx.notify();
            return;
        }
        let Some(pending) = self.pending_custom_export.take() else {
            return;
        };
        self.start_custom_export(pending, cx);
    }

    fn start_custom_export(&mut self, pending: PendingCustomExport, cx: &mut Context<Self>) {
        if self.export_control.is_some() {
            self.status = "A custom export is already running".into();
            cx.notify();
            return;
        }
        if pending.jobs.is_empty() {
            self.pending_custom_export = None;
            self.status = "Custom export has no remaining files".into();
            cx.notify();
            return;
        }
        let control = Arc::new(ExportControl::default());
        control.set_total(pending.jobs.len());
        self.export_control = Some(control.clone());
        self.pending_custom_export = None;
        self.status = format!(
            "Exporting {} images as {}…",
            pending.jobs.len(),
            pending.format.extension()
        );
        cx.notify();

        let task_control = control.clone();
        let completion_control = control.clone();
        let task_pending = pending.clone();
        let task = cx.background_spawn(async move {
            aerie::library::export_raster_jobs_with_options(
                &task_pending.jobs,
                &task_pending.destination,
                task_pending.format,
                task_pending.max_width,
                task_pending.max_height,
                || task_control.is_cancelled(),
                || completion_control.complete_one(),
            )
        });

        let progress_control = control.clone();
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(200))
                    .await;
                let keep_running = this
                    .update(cx, |app, cx| {
                        let active = app
                            .export_control
                            .as_ref()
                            .is_some_and(|current| Arc::ptr_eq(current, &progress_control));
                        if !active {
                            return false;
                        }
                        let (completed, total) = progress_control.progress();
                        app.status = if progress_control.is_cancelled() {
                            format!("{} · {completed}/{total}", tr("Cancelling custom export"))
                        } else {
                            format!("{} · {completed}/{total}", tr("Exporting custom images"))
                        };
                        cx.notify();
                        true
                    })
                    .unwrap_or(false);
                if !keep_running {
                    break;
                }
            }
        })
        .detach();

        let completion_pending = pending;
        cx.spawn(async move |this, cx| {
            let report = task.await;
            this.update(cx, |app, cx| {
                app.export_control = None;
                let mut retry_indices = report.remaining_indices.clone();
                retry_indices.extend(report.failed_indices.iter().copied());
                retry_indices.sort_unstable();
                retry_indices.dedup();
                let retry_jobs = retry_indices
                    .iter()
                    .filter_map(|index| completion_pending.jobs.get(*index).cloned())
                    .collect::<Vec<_>>();
                app.pending_custom_export = if retry_jobs.is_empty() {
                    None
                } else {
                    Some(PendingCustomExport {
                        jobs: retry_jobs,
                        ..completion_pending.clone()
                    })
                };
                app.status = if report.cancelled {
                    format!(
                        "{} · {} {} · {} {}",
                        tr("Custom export cancelled"),
                        report.exported,
                        tr("exported"),
                        app.pending_custom_export
                            .as_ref()
                            .map_or(0, |pending| pending.jobs.len()),
                        tr("remaining")
                    )
                } else if report.errors.is_empty() {
                    format!(
                        "{} · {} · {}",
                        tr("Custom export completed"),
                        report.exported,
                        completion_pending.format.extension()
                    )
                } else {
                    format!(
                        "{} · {} · {} {} · {}",
                        tr("Custom export completed with errors"),
                        report.exported,
                        report.failed,
                        tr("failed"),
                        report.errors.first().cloned().unwrap_or_default()
                    )
                };
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    pub(crate) fn confirm_specified_export(&mut self, cx: &mut Context<Self>) {
        let dimension_spec = self
            .specified_export_size_input
            .read(cx)
            .value()
            .trim()
            .to_string();
        let (max_width, max_height) =
            match aerie::library::parse_export_dimension_spec(&dimension_spec) {
                Ok(dimensions) => dimensions,
                Err(error) => {
                    self.status = format!("Invalid export dimensions: {error:#}");
                    cx.notify();
                    return;
                }
            };
        let assets = self
            .selected_ids()
            .iter()
            .filter_map(|id| self.assets.iter().find(|asset| &asset.id == id))
            .filter(|asset| asset.is_image())
            .cloned()
            .collect::<Vec<_>>();
        if assets.is_empty() {
            self.status = "Select at least one raster image to export".into();
            cx.notify();
            return;
        }
        let format = self.specified_export_format;
        self.specified_export_open = false;
        let harness_destination = if cfg!(debug_assertions) {
            std::env::var("AERIE_TEST_CUSTOM_EXPORT_DIRECTORY").ok()
        } else {
            None
        };
        if let Some(destination) = harness_destination
            && !destination.trim().is_empty()
        {
            let jobs = assets
                .iter()
                .map(|asset| aerie::library::RasterExportJob {
                    source: asset.managed_path.clone(),
                    file_stem: std::path::Path::new(&asset.name)
                        .file_stem()
                        .and_then(|stem| stem.to_str())
                        .unwrap_or("image")
                        .to_string(),
                    label: asset.name.clone(),
                })
                .collect::<Vec<_>>();
            self.start_custom_export(
                PendingCustomExport {
                    jobs,
                    destination: PathBuf::from(destination),
                    format,
                    max_width,
                    max_height,
                },
                cx,
            );
            cx.notify();
            return;
        }
        let receiver = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("Choose custom export folder".into()),
        });
        cx.spawn(async move |this, cx| {
            let result = receiver.await;
            this.update(cx, |app, cx| {
                match result {
                    Ok(Ok(Some(paths))) => {
                        if let Some(destination) = paths.first().cloned() {
                            let jobs = assets
                                .iter()
                                .map(|asset| aerie::library::RasterExportJob {
                                    source: asset.managed_path.clone(),
                                    file_stem: std::path::Path::new(&asset.name)
                                        .file_stem()
                                        .and_then(|stem| stem.to_str())
                                        .unwrap_or("image")
                                        .to_string(),
                                    label: asset.name.clone(),
                                })
                                .collect::<Vec<_>>();
                            app.start_custom_export(
                                PendingCustomExport {
                                    jobs,
                                    destination,
                                    format,
                                    max_width,
                                    max_height,
                                },
                                cx,
                            );
                        }
                    }
                    Ok(Ok(None)) => app.status = "Custom export cancelled".into(),
                    Ok(Err(error)) => app.status = format!("Export picker error: {error:#}"),
                    Err(error) => app.status = format!("Export picker closed: {error:#}"),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    pub(crate) fn load_subtitles_for_selected(&mut self, cx: &mut Context<Self>) {
        let ids = self.selected_ids();
        if ids.len() != 1 {
            self.status = "Select exactly one video to load subtitles".into();
            cx.notify();
            return;
        }
        let Some(asset) = self.assets.iter().find(|asset| asset.id == ids[0]).cloned() else {
            return;
        };
        if !asset.is_video() {
            self.status = "Subtitles can only be loaded for video assets".into();
            cx.notify();
            return;
        }
        let receiver = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(
                format!("Choose an SRT or WebVTT subtitle file for {}", asset.name).into(),
            ),
        });
        self.status = "Waiting for subtitle file selection…".into();
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = receiver.await;
            this.update(cx, |app, cx| {
                match result {
                    Ok(Ok(Some(mut paths))) if !paths.is_empty() => {
                        let path = paths.remove(0);
                        match app.install_subtitle_file(&asset, &path) {
                            Ok(cue_count) => {
                                app.status =
                                    format!("Subtitles loaded · {cue_count} cues · {}", asset.name);
                            }
                            Err(error) => {
                                app.status = format!("Subtitle loading failed: {error:#}");
                            }
                        }
                    }
                    Ok(Ok(_)) => app.status = "Subtitle selection cancelled".into(),
                    Ok(Err(error)) => app.status = format!("Subtitle picker error: {error:#}"),
                    Err(error) => app.status = format!("Subtitle picker closed: {error:#}"),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn install_subtitle_file(
        &mut self,
        asset: &Asset,
        source: &std::path::Path,
    ) -> anyhow::Result<usize> {
        let extension = source
            .extension()
            .and_then(|extension| extension.to_str())
            .unwrap_or_default()
            .to_ascii_lowercase();
        if !matches!(extension.as_str(), "srt" | "vtt") {
            anyhow::bail!("choose an .srt or .vtt subtitle file");
        }
        if !asset
            .id
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || matches!(character, '-' | '_'))
        {
            anyhow::bail!("asset id is not safe for a subtitle sidecar filename");
        }
        let cues = aerie::subtitles::read_subtitle_file(source)?;
        if cues.is_empty() {
            anyhow::bail!("no valid subtitle cues found");
        }
        let Some(objects_directory) = asset.managed_path.parent() else {
            anyhow::bail!("managed video path has no object directory");
        };
        let temporary = objects_directory.join(format!("{}.subtitles.tmp", asset.id));
        let target = objects_directory.join(format!("{}.subtitles.{extension}", asset.id));
        std::fs::copy(source, &temporary)?;
        let rollback_id = uuid::Uuid::new_v4().simple().to_string();
        let mut rollback_paths = Vec::new();
        for extension in ["vtt", "srt"] {
            let existing = objects_directory.join(format!("{}.subtitles.{extension}", asset.id));
            if existing.is_file() {
                let rollback = objects_directory.join(format!(
                    ".{}.{rollback_id}.subtitles-rollback.{extension}",
                    asset.id
                ));
                if let Err(error) = std::fs::rename(&existing, &rollback) {
                    for (restored, rollback) in rollback_paths.iter().rev() {
                        let _ = std::fs::rename(rollback, restored);
                    }
                    let _ = std::fs::remove_file(&temporary);
                    return Err(error.into());
                }
                rollback_paths.push((existing, rollback));
            }
        }
        if let Err(error) = std::fs::rename(&temporary, &target) {
            for (restored, rollback) in rollback_paths.iter().rev() {
                let _ = std::fs::rename(rollback, restored);
            }
            let _ = std::fs::remove_file(&temporary);
            return Err(error.into());
        }
        for (_, rollback) in rollback_paths {
            let _ = std::fs::remove_file(rollback);
        }
        *self.video_subtitle_cache.borrow_mut() = (None, Rc::new(Vec::new()));
        Ok(cues.len())
    }

    pub(crate) fn remove_subtitles_for_selected(&mut self, cx: &mut Context<Self>) {
        let Some(asset) = self.selected().cloned() else {
            return;
        };
        if let Some(objects_directory) = asset.managed_path.parent() {
            aerie::subtitles::remove_subtitle_sidecars(objects_directory, &asset.id);
        }
        *self.video_subtitle_cache.borrow_mut() = (None, Rc::new(Vec::new()));
        self.status = format!("Subtitles removed · {}", asset.name);
        cx.notify();
    }

    pub(crate) fn pick_replacement_file(&mut self, cx: &mut Context<Self>) {
        let ids = self.selected_ids();
        if ids.len() != 1 {
            self.status = "Select exactly one asset to replace its file".into();
            cx.notify();
            return;
        }
        let Some(asset) = self.assets.iter().find(|asset| asset.id == ids[0]).cloned() else {
            return;
        };
        let receiver = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(format!("Choose a replacement file for {}", asset.name).into()),
        });
        self.status = "Waiting for replacement file selection…".into();
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = receiver.await;
            this.update(cx, |app, cx| {
                match result {
                    Ok(Ok(Some(mut paths))) if !paths.is_empty() => {
                        let path = paths.remove(0);
                        app.pending_file_replacement = Some((asset.id.clone(), path));
                        app.status = "Confirm file replacement".into();
                    }
                    Ok(Ok(_)) => app.status = "File replacement cancelled".into(),
                    Ok(Err(error)) => {
                        app.status = format!("Replacement file picker error: {error:#}")
                    }
                    Err(error) => app.status = format!("Replacement file picker closed: {error:#}"),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    pub(crate) fn cancel_file_replacement(&mut self, cx: &mut Context<Self>) {
        self.pending_file_replacement = None;
        self.status = "File replacement cancelled".into();
        cx.notify();
    }

    pub(crate) fn confirm_file_replacement(&mut self, cx: &mut Context<Self>) {
        let Some((id, path)) = self.pending_file_replacement.take() else {
            return;
        };
        let Some(root) = self.library.as_ref().map(|library| library.root.clone()) else {
            self.status = "Library is not available".into();
            cx.notify();
            return;
        };
        self.status = format!("Replacing file · {}", path.display());
        cx.notify();
        let task = cx.background_spawn(async move {
            let mut library = Library::open(root)?;
            library.replace_file(&id, &path)
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            this.update(cx, |app, cx| match result {
                Ok(asset) => {
                    app.status = format!("File replaced · {}", asset.name);
                    app.reload_assets(cx);
                }
                Err(error) => {
                    app.status = format!("File replacement failed: {error:#}");
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    pub(crate) fn save_notes(&mut self, cx: &mut Context<Self>) {
        let notes = self.notes_input.read(cx).value().to_string();
        self.mutate_selected(cx, |asset| asset.notes = notes.clone());
    }

    pub(crate) fn save_selected_url(&mut self, cx: &mut Context<Self>) {
        let value = self.url_edit_input.read(cx).value().trim().to_string();
        if !value.is_empty() {
            let Ok(parsed) = url::Url::parse(&value) else {
                self.status = "Invalid URL · use an http(s) URL".into();
                cx.notify();
                return;
            };
            if !matches!(parsed.scheme(), "http" | "https") {
                self.status = "Only http(s) URLs can be saved".into();
                cx.notify();
                return;
            }
        }
        self.mutate_selected(cx, |asset| asset.url = value.clone());
        self.status = if value.is_empty() {
            "Cleared source URL".into()
        } else {
            format!("Saved source URL · {value}")
        };
        cx.notify();
    }

    pub(crate) fn clear_selected_url(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.url_edit_input.update(cx, |input, cx| {
            input.set_value("", window, cx);
        });
        self.mutate_selected(cx, |asset| asset.url.clear());
        self.status = "Cleared source URL".into();
        cx.notify();
    }

    pub(crate) fn find_similar_selected(&mut self, window: &mut Window, cx: &mut Context<Self>) {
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

    pub(crate) fn combine_selected_images(
        &mut self,
        orientation: aerie::library::CombineOrientation,
        cx: &mut Context<Self>,
    ) {
        let ids = self.selected_ids();
        let sources = ids
            .iter()
            .filter_map(|id| self.assets.iter().find(|asset| asset.id == *id))
            .filter(|asset| asset.is_image() && asset.width.is_some() && asset.height.is_some())
            .cloned()
            .collect::<Vec<_>>();
        if sources.len() < 2 {
            self.status = "Select at least two decoded images to combine".into();
            cx.notify();
            return;
        }
        let inputs = sources
            .iter()
            .map(|asset| asset.managed_path.clone())
            .collect::<Vec<_>>();
        let output = std::env::temp_dir().join(format!(
            "aerie-combined-{}.png",
            uuid::Uuid::new_v4().simple()
        ));
        let result = aerie::library::combine_raster_image_files(&inputs, &output, orientation)
            .and_then(|(width, height)| {
                let library = self
                    .library
                    .as_mut()
                    .ok_or_else(|| anyhow::anyhow!("library is unavailable"))?;
                let mut combined = library.import_single_file(&output)?;
                let mut attributions = sources
                    .iter()
                    .filter_map(|asset| asset.attribution.clone())
                    .collect::<std::collections::BTreeSet<_>>()
                    .into_iter()
                    .collect::<Vec<_>>();
                attributions.sort();
                let mut licenses = sources
                    .iter()
                    .filter_map(|asset| asset.license.clone())
                    .collect::<std::collections::BTreeSet<_>>()
                    .into_iter()
                    .collect::<Vec<_>>();
                licenses.sort();
                combined.attribution = (!attributions.is_empty()).then(|| attributions.join("; "));
                combined.license = (!licenses.is_empty()).then(|| licenses.join("; "));
                combined.notes = format!(
                    "Combined {} images ({}×{}).\nSources:\n{}",
                    sources.len(),
                    width,
                    height,
                    sources
                        .iter()
                        .map(|asset| {
                            let origin = asset
                                .original_path
                                .clone()
                                .filter(|origin| !origin.is_empty())
                                .or_else(|| (!asset.url.is_empty()).then(|| asset.url.clone()))
                                .unwrap_or_else(|| asset.managed_path.display().to_string());
                            format!("- {} · {}", asset.name, origin)
                        })
                        .collect::<Vec<_>>()
                        .join("\n")
                );
                combined.tags = sources
                    .iter()
                    .flat_map(|asset| asset.tags.clone())
                    .collect::<std::collections::BTreeSet<_>>()
                    .into_iter()
                    .collect();
                if let SidebarSelection::Folder(folder) = &self.selection {
                    combined.folders.push(folder.clone());
                }
                library.update_asset(&combined)?;
                Ok(combined)
            });
        let _ = std::fs::remove_file(&output);
        match result {
            Ok(combined) => {
                self.selected_assets.clear();
                self.selected_assets.insert(combined.id.clone());
                self.selected_asset = Some(combined.id.clone());
                self.status = format!("Combined {} images · {}", sources.len(), combined.name);
                self.reload_assets(cx);
            }
            Err(error) => {
                self.status = format!("Combine images failed: {error:#}");
                cx.notify();
            }
        }
    }

    pub(crate) fn copy_selected_files(&mut self, cx: &mut Context<Self>) {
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

    pub(crate) fn copy_selected_paths(&mut self, cx: &mut Context<Self>) {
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

    pub(crate) fn copy_selected_folder_paths(&mut self, cx: &mut Context<Self>) {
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

    pub(crate) fn copy_selected_names(&mut self, cx: &mut Context<Self>) {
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

    pub(crate) fn copy_selected_eagle_links(&mut self, cx: &mut Context<Self>) {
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

    pub(crate) fn copy_selected_base64(&mut self, cx: &mut Context<Self>) {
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

    pub(crate) fn copy_image_path_to_clipboard(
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

    pub(crate) fn copy_selected_image(&mut self, cx: &mut Context<Self>) {
        let Some(asset) = self.selected().cloned() else {
            return;
        };
        self.copy_image_path_to_clipboard(
            &asset.managed_path.clone(),
            &format!("Copied image · {}", asset.name),
            cx,
        );
    }

    pub(crate) fn copy_selected_thumbnail(&mut self, cx: &mut Context<Self>) {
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

    pub(crate) fn refresh_selected_thumbnail(&mut self, cx: &mut Context<Self>) {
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

    pub(crate) fn set_custom_thumbnail_from_clipboard(&mut self, cx: &mut Context<Self>) {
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

    pub(crate) fn set_custom_thumbnail_from_file(&mut self, cx: &mut Context<Self>) {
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

    pub(crate) fn reset_selected_thumbnail(&mut self, cx: &mut Context<Self>) {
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

    pub(crate) fn current_video_frame(
        &mut self,
        cx: &mut Context<Self>,
    ) -> Option<(Asset, PathBuf)> {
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

    pub(crate) fn copy_current_video_frame(&mut self, cx: &mut Context<Self>) {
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

    pub(crate) fn save_current_video_frame(&mut self, cx: &mut Context<Self>) {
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

    pub(crate) fn set_video_frame_thumbnail(&mut self, cx: &mut Context<Self>) {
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

    pub(crate) fn reveal_selected_file(&mut self, cx: &mut Context<Self>) {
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

    pub(crate) fn duplicate_selected(&mut self, cx: &mut Context<Self>) {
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

    pub(crate) fn trash_or_restore(&mut self, cx: &mut Context<Self>) {
        if self.selected().is_none() {
            return;
        }
        self.mutate_selected(cx, |asset| asset.trashed = !asset.trashed);
    }

    pub(crate) fn switch_library(&mut self, cx: &mut Context<Self>) {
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
                                        preferences.layout_mode.unwrap_or(LayoutMode::Waterfall);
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
                                    app.collapsed_folders = preferences
                                        .collapsed_folders
                                        .clone()
                                        .unwrap_or_default()
                                        .into_iter()
                                        .collect();
                                    app.saved_filters =
                                        preferences.saved_filters.clone().unwrap_or_default();
                                    app.recent_tags =
                                        preferences.recent_tags.clone().unwrap_or_default();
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

    pub(crate) fn resolve_duplicates(&mut self, keep_newest: bool, cx: &mut Context<Self>) {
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
                if !asset.trashed && self.duplicate_scan_in_scope(&asset.id) {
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

    pub(crate) fn duplicate_resolution_bar(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.selection != SidebarSelection::Duplicates {
            return None;
        }
        let groups = if self.duplicate_scan_similar {
            self.similar_duplicate_groups().len()
        } else {
            let hashes = self.scan_duplicate_hashes();
            let mut counts = HashMap::new();
            for asset in &self.assets {
                if !asset.trashed
                    && self.duplicate_scan_in_scope(&asset.id)
                    && hashes.contains(&asset.sha256)
                {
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
                .flex_wrap()
                .gap_3()
                .child(
                    v_flex()
                        .gap_1()
                        .child(
                            div()
                                .text_sm()
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(tr("Duplicate scan")),
                        )
                        .child(div().text_xs().text_color(rgb(th(0x66521f, 0xf0d58a))).child(
                            if interface_language().name() == "RU" {
                                format!("{groups} групп дубликатов · выберите, какие копии оставить")
                            } else {
                                format!("{groups} {scan_mode} duplicate groups · choose which copies to keep")
                            },
                        )),
                )
                .child(
                    h_flex()
                        .gap_2()
                        .child(
                            Button::new("toggle-duplicate-scan-mode")
                                .outline()
                                .xsmall()
                                .label(if self.duplicate_scan_similar {
                                    tr("Similar scan")
                                } else {
                                    tr("Exact scan")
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
                                .label(tr("Keep newest"))
                                .on_click(
                                    cx.listener(|this, _, _, cx| this.resolve_duplicates(true, cx)),
                                ),
                        )
                        .child(
                            Button::new("keep-oldest-duplicates")
                                .outline()
                                .xsmall()
                                .label(tr("Keep oldest"))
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

    pub(crate) fn convert_selected_images(&mut self, cx: &mut Context<Self>) {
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

    pub(crate) fn transform_selected_images(
        &mut self,
        operation: &'static str,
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

    pub(crate) fn crop_selected_images_center(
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

    pub(crate) fn record_image_edit(&mut self, ids: Vec<String>) {
        if !ids.is_empty() {
            self.operation_undo
                .push(OperationHistoryEntry::ImageEdit(ids));
            self.operation_redo.clear();
            self.persist_operation_history();
        }
    }

    pub(crate) fn replace_assets_from_snapshot(&mut self, snapshot: &[Asset]) -> Vec<Asset> {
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

    pub(crate) fn undo_selected_image_edit(&mut self, cx: &mut Context<Self>) {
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

    pub(crate) fn redo_selected_image_edit(&mut self, cx: &mut Context<Self>) {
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

    pub(crate) fn toggle_font_activation(&mut self, cx: &mut Context<Self>) {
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

    pub(crate) fn add_comment(&mut self, window: &mut Window, cx: &mut Context<Self>) {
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

    pub(crate) fn edit_comment(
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

    pub(crate) fn remove_comment(&mut self, id: String, cx: &mut Context<Self>) {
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
}
