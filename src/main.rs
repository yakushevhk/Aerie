use aerie::model::{Asset, KindFilter, SidebarSelection, SortMode};
use aerie::{api, library::Library};
use chrono::{Duration, Utc};
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::{Disableable as _, Sizable as _, h_flex, v_flex};
use gpui_kit::*;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::PathBuf;

struct Aerie {
    library: Option<Library>,
    assets: Vec<Asset>,
    selection: SidebarSelection,
    selected_asset: Option<String>,
    selected_assets: HashSet<String>,
    sort_mode: SortMode,
    kind_filter: KindFilter,
    minimum_rating: u8,
    card_width: f32,
    query: String,
    selected_color: Option<String>,
    preview_open: bool,
    status: String,
    search_input: Entity<InputState>,
    tag_input: Entity<InputState>,
    folder_input: Entity<InputState>,
    notes_input: Entity<InputState>,
    _subscriptions: Vec<Subscription>,
}

impl Aerie {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let search_input = cx
            .new(|cx| InputState::new(window, cx).placeholder("Search references, tags, formats…"));
        let tag_input = cx.new(|cx| InputState::new(window, cx).placeholder("Add tag"));
        let folder_input = cx.new(|cx| InputState::new(window, cx).placeholder("Add folder"));
        let notes_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("Annotation or note"));

        let search_events = cx.subscribe(&search_input, |this, input, event, cx| {
            if matches!(event, InputEvent::Change) {
                this.query = input.read(cx).value().trim().to_string();
                cx.notify();
            }
        });

        let (library, assets, status) = match Library::open_default() {
            Ok(library) => {
                let assets = library.assets().unwrap_or_default();
                let root = library.root.clone();
                let api_status = api::start(root.clone())
                    .map(|port| format!(" · API :{port}"))
                    .unwrap_or_else(|| " · API unavailable".to_string());
                let root = root.display().to_string();
                (
                    Some(library),
                    assets,
                    format!("Library ready · {root}{api_status}"),
                )
            }
            Err(error) => (None, Vec::new(), format!("Library error: {error:#}")),
        };

        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(std::time::Duration::from_secs(3))
                    .await;
                if this
                    .update(cx, |app, cx| {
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

        Self {
            library,
            assets,
            selection: SidebarSelection::All,
            selected_asset: None,
            selected_assets: HashSet::new(),
            sort_mode: SortMode::Newest,
            kind_filter: KindFilter::All,
            minimum_rating: 0,
            card_width: 176.0,
            query: String::new(),
            selected_color: None,
            preview_open: false,
            status,
            search_input,
            tag_input,
            folder_input,
            notes_input,
            _subscriptions: vec![search_events],
        }
    }

    fn active_assets(&self) -> Vec<Asset> {
        let duplicate_hashes = self.duplicate_hashes();
        let mut assets: Vec<Asset> = self
            .assets
            .iter()
            .filter(|asset| self.matches_sidebar(asset, &duplicate_hashes))
            .filter(|asset| self.kind_filter.matches(asset))
            .filter(|asset| asset.rating >= self.minimum_rating)
            .filter(|asset| self.matches_query(asset))
            .filter(|asset| {
                self.selected_color
                    .as_ref()
                    .is_none_or(|color| asset.palette.iter().any(|candidate| candidate == color))
            })
            .cloned()
            .collect();
        match self.sort_mode {
            SortMode::Newest => assets.sort_by(|a, b| b.imported_at.cmp(&a.imported_at)),
            SortMode::Oldest => assets.sort_by(|a, b| a.imported_at.cmp(&b.imported_at)),
            SortMode::Name => {
                assets.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
            }
            SortMode::Size => assets.sort_by(|a, b| b.size_bytes.cmp(&a.size_bytes)),
            SortMode::Rating => assets.sort_by(|a, b| b.rating.cmp(&a.rating)),
        }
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

    fn matches_sidebar(&self, asset: &Asset, duplicate_hashes: &HashSet<String>) -> bool {
        match &self.selection {
            SidebarSelection::All => !asset.trashed,
            SidebarSelection::Unfiled => !asset.trashed && asset.folders.is_empty(),
            SidebarSelection::Untagged => !asset.trashed && asset.tags.is_empty(),
            SidebarSelection::Trash => asset.trashed,
            SidebarSelection::Recent => {
                !asset.trashed && asset.imported_at > Utc::now() - Duration::days(7)
            }
            SidebarSelection::FiveStars => !asset.trashed && asset.rating == 5,
            SidebarSelection::Duplicates => {
                !asset.trashed && duplicate_hashes.contains(&asset.sha256)
            }
            SidebarSelection::Folder(folder) => {
                !asset.trashed && asset.folders.iter().any(|f| f == folder)
            }
            SidebarSelection::Tag(tag) => !asset.trashed && asset.tags.iter().any(|t| t == tag),
        }
    }

    fn matches_query(&self, asset: &Asset) -> bool {
        let query = self.query.trim().to_lowercase();
        if query.is_empty() {
            return true;
        }
        asset.name.to_lowercase().contains(&query)
            || asset.extension.to_lowercase().contains(&query)
            || asset.notes.to_lowercase().contains(&query)
            || asset
                .tags
                .iter()
                .any(|tag| tag.to_lowercase().contains(&query))
            || asset
                .folders
                .iter()
                .any(|folder| folder.to_lowercase().contains(&query))
    }

    fn selected(&self) -> Option<&Asset> {
        self.selected_asset
            .as_ref()
            .and_then(|id| self.assets.iter().find(|asset| &asset.id == id))
    }

    fn folder_counts(&self) -> Vec<(String, usize)> {
        let mut counts = BTreeMap::new();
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
            if !asset.trashed {
                if let Some(color) = asset.palette.first() {
                    *counts.entry(color.clone()).or_insert(0) += 1;
                }
            }
        }
        let mut colors: Vec<_> = counts.into_iter().collect();
        colors.sort_by_key(|(_, count)| std::cmp::Reverse(*count));
        colors.truncate(14);
        colors
    }

    fn reload_assets(&mut self, cx: &mut Context<Self>) {
        if let Some(library) = &self.library {
            match library.assets() {
                Ok(assets) => {
                    let count_changed = assets.len() != self.assets.len();
                    self.assets = assets;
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

    fn mutate_selected(&mut self, cx: &mut Context<Self>, mutate: impl Fn(&mut Asset)) {
        let ids = self.selected_ids();
        if ids.is_empty() {
            return;
        }
        let mut changed = Vec::new();
        for id in ids {
            if let Some(index) = self.assets.iter().position(|asset| asset.id == id) {
                mutate(&mut self.assets[index]);
                changed.push(self.assets[index].clone());
            }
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

    fn select_asset(
        &mut self,
        id: String,
        additive: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if additive {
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

    fn add_folder(&mut self, cx: &mut Context<Self>) {
        let folder = self.folder_input.read(cx).value().trim().to_string();
        if folder.is_empty() {
            return;
        }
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
    }

    fn save_notes(&mut self, cx: &mut Context<Self>) {
        let notes = self.notes_input.read(cx).value().to_string();
        self.mutate_selected(cx, |asset| asset.notes = notes.clone());
    }

    fn trash_or_restore(&mut self, cx: &mut Context<Self>) {
        let in_trash = self.selection == SidebarSelection::Trash;
        self.mutate_selected(cx, |asset| asset.trashed = !in_trash);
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
                rgb(0xe8eefc)
            } else {
                rgb(0xf7f7f8)
            })
            .hover(|this| {
                this.bg(if selected {
                    rgb(0xe8eefc)
                } else {
                    rgb(0xf0f1f4)
                })
            })
            .text_color(if selected {
                rgb(0x1d4fbe)
            } else {
                rgb(0x3d4149)
            })
            .on_click(cx.listener(move |this, _, window, cx| {
                this.selection = selection.clone();
                this.selected_color = None;
                this.preview_open = false;
                cx.notify();
                let _ = window;
            }))
            .child(div().text_sm().text_ellipsis().child(label))
            .child(
                div()
                    .text_xs()
                    .text_color(rgb(0x8a8f99))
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
        let recent = self
            .assets
            .iter()
            .filter(|asset| !asset.trashed && asset.imported_at > Utc::now() - Duration::days(7))
            .count();
        let five = self
            .assets
            .iter()
            .filter(|asset| !asset.trashed && asset.rating == 5)
            .count();
        let duplicate_hashes = self.duplicate_hashes();
        let duplicates = self
            .assets
            .iter()
            .filter(|asset| !asset.trashed && duplicate_hashes.contains(&asset.sha256))
            .count();
        let folders = self.folder_counts();
        let tags = self.tag_counts();

        v_flex()
            .w(px(252.0))
            .h_full()
            .flex_shrink_0()
            .bg(rgb(0xf7f7f8))
            .border_r_1()
            .border_color(rgb(0xe3e4e8))
            .px_3()
            .py_4()
            .gap_4()
            .child(
                v_flex()
                    .gap(px(2.0))
                    .child(
                        div()
                            .text_xl()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgb(0x191b20))
                            .child("Aerie"),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(rgb(0x828792))
                            .child("Reference library"),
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
                    .child(self.nav_row("nav-trash", "Trash", trash, SidebarSelection::Trash, cx)),
            )
            .child(
                v_flex()
                    .gap(px(2.0))
                    .child(section_label("Smart folders"))
                    .child(self.nav_row(
                        "nav-recent",
                        "Added this week",
                        recent,
                        SidebarSelection::Recent,
                        cx,
                    ))
                    .child(self.nav_row(
                        "nav-five",
                        "Five stars",
                        five,
                        SidebarSelection::FiveStars,
                        cx,
                    ))
                    .child(self.nav_row(
                        "nav-duplicates",
                        "Duplicates",
                        duplicates,
                        SidebarSelection::Duplicates,
                        cx,
                    )),
            )
            .child(
                v_flex()
                    .flex_1()
                    .min_h(px(0.0))
                    .gap(px(6.0))
                    .child(section_label("Folders"))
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
                                    self.nav_row_dynamic(
                                        row_id,
                                        &folder,
                                        count,
                                        SidebarSelection::Folder(folder.clone()),
                                        cx,
                                    )
                                },
                            )),
                    )
                    .child(section_label("Tags"))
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
                                    cx,
                                )
                            })),
                    ),
            )
            .into_any_element()
    }

    fn nav_row_dynamic(
        &self,
        id: SharedString,
        label: &str,
        count: usize,
        selection: SidebarSelection,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let selected = self.selection == selection;
        h_flex()
            .id(id)
            .w_full()
            .h(px(29.0))
            .px_3()
            .rounded_md()
            .items_center()
            .justify_between()
            .cursor_pointer()
            .bg(if selected {
                rgb(0xe8eefc)
            } else {
                rgb(0xf7f7f8)
            })
            .hover(|this| {
                this.bg(if selected {
                    rgb(0xe8eefc)
                } else {
                    rgb(0xf0f1f4)
                })
            })
            .text_color(if selected {
                rgb(0x1d4fbe)
            } else {
                rgb(0x4a4e56)
            })
            .on_click(cx.listener(move |this, _, _, cx| {
                this.selection = selection.clone();
                this.selected_color = None;
                cx.notify();
            }))
            .child(
                div()
                    .min_w_0()
                    .text_sm()
                    .text_ellipsis()
                    .child(label.to_string()),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(rgb(0x8a8f99))
                    .child(count.to_string()),
            )
            .into_any_element()
    }

    fn toolbar(&self, cx: &mut Context<Self>) -> AnyElement {
        let sort_label = match self.sort_mode {
            SortMode::Newest => "Newest",
            SortMode::Oldest => "Oldest",
            SortMode::Name => "Name",
            SortMode::Size => "Size",
            SortMode::Rating => "Rating",
        };
        let color_label = self
            .selected_color
            .clone()
            .unwrap_or_else(|| "Color".into());
        v_flex()
            .w_full()
            .gap_3()
            .px_5()
            .py_4()
            .border_b_1()
            .border_color(rgb(0xe4e5e9))
            .bg(rgb(0xffffff))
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
                                    SortMode::Rating => SortMode::Newest,
                                };
                                cx.notify();
                            })),
                    ),
            )
            .child(
                h_flex()
                    .w_full()
                    .items_center()
                    .gap_2()
                    .child(div().text_xs().text_color(rgb(0x777d89)).child("Palette"))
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
                                    rgb(0x1d4fbe)
                                } else {
                                    rgb(0xffffff)
                                })
                                .cursor_pointer()
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    if this.selected_color.as_ref() == Some(&color) {
                                        this.selected_color = None;
                                    } else {
                                        this.selected_color = Some(color.clone());
                                    }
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
                                cx.notify();
                            })),
                    )
                    .child(Button::new("zoom-in").ghost().xsmall().label("+").on_click(
                        cx.listener(|this, _, _, cx| {
                            this.card_width = (this.card_width + 24.0).min(320.0);
                            cx.notify();
                        }),
                    ))
                    .child(
                        Button::new("clear-color")
                            .ghost()
                            .xsmall()
                            .label(color_label)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.selected_color = None;
                                cx.notify();
                            })),
                    ),
            )
            .into_any_element()
    }

    fn asset_card(&self, asset: Asset, index: usize, cx: &mut Context<Self>) -> AnyElement {
        let selected = self.selected_asset.as_ref() == Some(&asset.id)
            || self.selected_assets.contains(&asset.id);
        let id = asset.id.clone();
        let title = asset.name.clone();
        let meta = format!(
            "{} · {}",
            asset.kind(),
            if asset.width.is_some() && asset.height.is_some() {
                format!("{}×{}", asset.width.unwrap(), asset.height.unwrap())
            } else {
                format_size(asset.size_bytes)
            }
        );
        let card_width = px(self.card_width);
        let art_height = px(self.card_width * 0.727);
        let art = artwork(&asset, card_width, art_height, false);
        v_flex()
            .id(("asset", index))
            .w(card_width)
            .rounded_lg()
            .overflow_hidden()
            .bg(rgb(0xffffff))
            .border_1()
            .border_color(if selected {
                rgb(0x3975f5)
            } else {
                rgb(0xe5e6eb)
            })
            .shadow_sm()
            .cursor_pointer()
            .hover(|this| this.border_color(rgb(0xaeb8c8)).shadow_md())
            .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                let modifiers = event.modifiers();
                this.select_asset(
                    id.clone(),
                    modifiers.control || modifiers.platform,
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
                    .child(
                        div()
                            .text_sm()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(rgb(0x252830))
                            .text_ellipsis()
                            .child(title),
                    )
                    .child(div().text_xs().text_color(rgb(0x858a95)).child(meta))
                    .child(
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
                            })),
                    ),
            )
            .into_any_element()
    }

    fn grid(&self, assets: &[Asset], cx: &mut Context<Self>) -> AnyElement {
        if assets.is_empty() {
            return v_flex()
                .size_full()
                .items_center()
                .justify_center()
                .gap_3()
                .child(div().text_2xl().font_weight(FontWeight::SEMIBOLD).text_color(rgb(0x2b2e35)).child("Build your reference library"))
                .child(div().text_sm().text_color(rgb(0x7c828e)).child("Import images, videos, fonts and design files. Aerie copies them into an open library you control."))
                .child(
                    Button::new("empty-import")
                        .primary()
                        .label("Import files")
                        .on_click(cx.listener(|this, _, _, cx| this.import_with(false, cx))),
                )
                .into_any_element();
        }
        div()
            .id("asset-grid")
            .size_full()
            .overflow_y_scroll()
            .p_5()
            .child(
                div().flex().flex_wrap().gap_4().children(
                    assets
                        .iter()
                        .cloned()
                        .enumerate()
                        .map(|(index, asset)| self.asset_card(asset, index, cx)),
                ),
            )
            .into_any_element()
    }

    fn inspector(&self, cx: &mut Context<Self>) -> AnyElement {
        let panel = v_flex()
            .id("inspector-panel")
            .w(px(322.0))
            .h_full()
            .flex_shrink_0()
            .bg(rgb(0xfbfbfc))
            .border_l_1()
            .border_color(rgb(0xe2e3e8))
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
                        .text_color(rgb(0x878c96))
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

        panel
            .child(preview)
            .child(
                v_flex()
                    .gap(px(3.0))
                    .child(
                        div()
                            .text_lg()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgb(0x20232a))
                            .text_ellipsis()
                            .child(asset.name.clone()),
                    )
                    .child(div().text_xs().text_color(rgb(0x828792)).child(format!(
                        "{} · {} · {}",
                        asset.kind(),
                        asset.extension.to_uppercase(),
                        format_size(asset.size_bytes)
                    ))),
            )
            .child(v_flex().gap_2().child(section_label("Rating")).child(
                h_flex().gap_1().children((1..=5).map(|rating| {
                    let active = asset.rating >= rating;
                    div()
                        .id(("rating", rating as usize))
                        .size(px(28.0))
                        .rounded_md()
                        .flex()
                        .items_center()
                        .justify_center()
                        .bg(if active { rgb(0xffc94d) } else { rgb(0xeceef2) })
                        .text_color(if active { rgb(0x5f4100) } else { rgb(0x777d88) })
                        .text_sm()
                        .cursor_pointer()
                        .child(rating.to_string())
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.mutate_selected(cx, |asset| asset.rating = rating);
                        }))
                })),
            ))
            .child(
                v_flex()
                    .gap_2()
                    .child(section_label("Tags"))
                    .child(wrap_badges(asset.tags.clone(), 0xe8eefc, 0x1d4fbe))
                    .child(Input::new(&self.tag_input).small())
                    .child(
                        Button::new("add-tag")
                            .secondary()
                            .xsmall()
                            .label("Add tag")
                            .on_click(cx.listener(|this, _, _, cx| this.add_tag(cx))),
                    ),
            )
            .child(
                v_flex()
                    .gap_2()
                    .child(section_label("Folders"))
                    .child(wrap_badges(asset.folders.clone(), 0xeaf6ec, 0x27723a))
                    .child(Input::new(&self.folder_input).small())
                    .child(
                        Button::new("add-folder")
                            .secondary()
                            .xsmall()
                            .label("Add folder")
                            .on_click(cx.listener(|this, _, _, cx| this.add_folder(cx))),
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
                    .gap(px(5.0))
                    .child(section_label("Metadata"))
                    .child(meta_row("Dimensions", dimensions))
                    .child(meta_row("Size", format_size(asset.size_bytes)))
                    .child(meta_row("Format", asset.extension.to_uppercase()))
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
                    .child(
                        Button::new("open-file")
                            .outline()
                            .xsmall()
                            .label("Open")
                            .on_click(cx.listener(move |_, _, _, cx| {
                                cx.open_with_system(&asset.managed_path);
                            })),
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
                    .text_color(rgb(0x9297a1))
                    .child(format!("id {id}")),
            )
            .into_any_element()
    }

    fn preview_overlay(&self, cx: &mut Context<Self>) -> Option<impl IntoElement> {
        if !self.preview_open {
            return None;
        }
        let asset = self.selected()?.clone();
        let content = if asset.is_image() {
            div()
                .max_w(px(980.0))
                .max_h(px(680.0))
                .rounded_xl()
                .overflow_hidden()
                .bg(rgb(0x17181c))
                .shadow_lg()
                .child(img(asset.managed_path.clone()).object_fit(ObjectFit::Contain))
                .into_any_element()
        } else {
            v_flex()
                .w(px(520.0))
                .h(px(320.0))
                .rounded_xl()
                .bg(rgb(0xffffff))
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
                        .text_color(rgb(0x777d88))
                        .child("Quick preview for this file type is not implemented yet."),
                )
                .into_any_element()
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
                                .text_color(rgb(0xffffff))
                                .child(asset.name.clone()),
                        ),
                ),
        )
    }
}

impl Render for Aerie {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let assets = self.active_assets();
        let count = assets.len();
        let sidebar = self.sidebar(cx);
        let toolbar = self.toolbar(cx);
        let grid = self.grid(&assets, cx);
        let inspector = self.inspector(cx);

        div()
            .relative()
            .size_full()
            .bg(rgb(0xf1f2f4))
            .text_color(rgb(0x22252b))
            .child(
                h_flex().size_full().child(sidebar).child(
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
                                                    .text_color(rgb(0x777d89))
                                                    .child(format!("{count} assets")),
                                            )
                                            .child(
                                                div()
                                                    .text_xs()
                                                    .text_color(rgb(0x777d89))
                                                    .child(self.status.clone()),
                                            ),
                                    )
                                    .child(div().flex_1().min_h(px(0.0)).child(grid)),
                            )
                            .child(inspector),
                    ),
                ),
            )
            .children(self.preview_overlay(cx))
    }
}

fn main() {
    gpui_kit::application()
        .with_assets(gpui_kit::assets::Assets)
        .run(|cx| {
            gpui_kit::init(cx);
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

fn section_label(text: &'static str) -> impl IntoElement {
    div()
        .text_xs()
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(rgb(0x858a94))
        .child(text)
}

fn meta_row(label: &'static str, value: String) -> impl IntoElement {
    h_flex()
        .justify_between()
        .gap_3()
        .child(div().text_xs().text_color(rgb(0x878c96)).child(label))
        .child(
            div()
                .text_xs()
                .text_color(rgb(0x343842))
                .text_ellipsis()
                .child(value),
        )
}

fn wrap_badges(items: Vec<String>, bg: u32, fg: u32) -> impl IntoElement {
    if items.is_empty() {
        return div()
            .text_xs()
            .text_color(rgb(0x969aa3))
            .child("None yet")
            .into_any_element();
    }
    h_flex()
        .flex_wrap()
        .gap_1()
        .children(items.into_iter().map(|item| {
            div()
                .px_2()
                .h(px(22.0))
                .rounded_full()
                .flex()
                .items_center()
                .bg(rgb(bg))
                .text_color(rgb(fg))
                .text_xs()
                .child(item)
        }))
        .into_any_element()
}

fn artwork(asset: &Asset, width: Pixels, height: Pixels, large: bool) -> AnyElement {
    let image_path = if large {
        if asset.is_image() {
            Some(asset.managed_path.clone())
        } else {
            asset.thumbnail_path.clone()
        }
    } else {
        asset.thumbnail_path.clone()
    };
    if asset.is_image() {
        if let Some(path) = image_path {
            return div()
                .w(width)
                .h(height)
                .bg(rgb(0xe8e9ed))
                .child(img(path).object_fit(ObjectFit::Cover).size_full())
                .into_any_element();
        }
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
        .bg(rgb(0xecedf1))
        .items_center()
        .justify_center()
        .gap_2()
        .child(
            div()
                .px_3()
                .py_1()
                .rounded_md()
                .bg(rgb(accent))
                .text_color(rgb(0xffffff))
                .text_xs()
                .font_weight(FontWeight::SEMIBOLD)
                .child(asset.extension.to_uppercase()),
        )
        .child(
            div()
                .text_xs()
                .text_color(rgb(0x777d88))
                .child(asset.kind()),
        )
        .into_any_element()
}

fn parse_hex(color: &str) -> Option<u32> {
    let hex = color.trim_start_matches('#');
    if hex.len() == 6 {
        u32::from_str_radix(hex, 16).ok()
    } else {
        None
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
