use crate::*;

impl Aerie {
    pub(crate) fn on_layout_grid(
        &mut self,
        _: &LayoutGridMode,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.layout_mode = LayoutMode::Grid;
        self.save_preferences();
        cx.notify();
    }

    pub(crate) fn on_layout_justified(
        &mut self,
        _: &LayoutJustifiedMode,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.layout_mode = LayoutMode::Justified;
        self.save_preferences();
        cx.notify();
    }

    pub(crate) fn on_layout_waterfall(
        &mut self,
        _: &LayoutWaterfallMode,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.layout_mode = LayoutMode::Waterfall;
        self.save_preferences();
        cx.notify();
    }

    pub(crate) fn on_layout_list(
        &mut self,
        _: &LayoutListMode,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.layout_mode = LayoutMode::List;
        self.save_preferences();
        cx.notify();
    }

    pub(crate) fn on_view_all(&mut self, _: &ViewAllMode, _: &mut Window, cx: &mut Context<Self>) {
        self.selection = SidebarSelection::All;
        self.save_preferences();
        cx.notify();
    }

    pub(crate) fn on_view_unfiled(
        &mut self,
        _: &ViewUnfiledMode,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.selection = SidebarSelection::Unfiled;
        self.save_preferences();
        cx.notify();
    }

    pub(crate) fn on_view_untagged(
        &mut self,
        _: &ViewUntaggedMode,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.selection = SidebarSelection::Untagged;
        self.save_preferences();
        cx.notify();
    }

    pub(crate) fn on_view_recent(
        &mut self,
        _: &ViewRecentMode,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.selection = SidebarSelection::Recent;
        self.save_preferences();
        cx.notify();
    }

    pub(crate) fn on_view_random(
        &mut self,
        _: &ViewRandomMode,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.selection = SidebarSelection::Random;
        self.random_seed = self
            .random_seed
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1);
        cx.notify();
    }

    pub(crate) fn on_view_trash(
        &mut self,
        _: &ViewTrashMode,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.selection = SidebarSelection::Trash;
        self.save_preferences();
        cx.notify();
    }

    pub(crate) fn select_asset_at_offset(&mut self, delta: isize, wrap: bool) {
        let assets = self.active_assets();
        if assets.is_empty() {
            return;
        }
        let current = self
            .selected_asset
            .as_ref()
            .and_then(|id| assets.iter().position(|asset| &asset.id == id));
        let next = match current {
            Some(index) if wrap => {
                (index as isize + delta).rem_euclid(assets.len() as isize) as usize
            }
            Some(index) => (index as isize + delta).clamp(0, assets.len() as isize - 1) as usize,
            None => 0,
        };
        let id = assets[next].id.clone();
        self.selected_assets.clear();
        self.selected_asset = Some(id);
        self.preview_zoom = 1.0;
        self.preview_pan_x = 0.0;
        self.preview_pan_y = 0.0;
        self.preview_pan_drag = None;
    }

    pub(crate) fn navigate_assets(
        &mut self,
        delta: isize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.select_asset_at_offset(delta, false);
        self.sync_inspector_inputs(window, cx);
        cx.notify();
    }

    pub(crate) fn on_next_asset(
        &mut self,
        _: &NextAsset,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.preview_open
            && self.selected().is_some_and(|asset| {
                self.pdf_preview_source_path(asset).is_some_and(|source| {
                    let (page, pages) = self.pdf_preview_page(asset, &source);
                    page < pages
                })
            })
        {
            self.adjust_pdf_page(1, cx);
            return;
        }
        self.navigate_assets(1, window, cx);
    }

    pub(crate) fn on_previous_asset(
        &mut self,
        _: &PreviousAsset,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.preview_open
            && self.selected().is_some_and(|asset| {
                self.pdf_preview_source_path(asset).is_some_and(|source| {
                    let (page, _) = self.pdf_preview_page(asset, &source);
                    page > 1
                })
            })
        {
            self.adjust_pdf_page(-1, cx);
            return;
        }
        self.navigate_assets(-1, window, cx);
    }

    pub(crate) fn selected_ids(&self) -> Vec<String> {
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

    pub(crate) fn select_asset(
        &mut self,
        id: String,
        additive: bool,
        range: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if range {
            if let Some(anchor) = self.selected_asset.clone() {
                let ordered = self.active_assets();
                if let (Some(start), Some(end)) = (
                    ordered.iter().position(|asset| asset.id == anchor),
                    ordered.iter().position(|asset| asset.id == id),
                ) {
                    let (start, end) = if start <= end {
                        (start, end)
                    } else {
                        (end, start)
                    };
                    self.selected_assets = ordered[start..=end]
                        .iter()
                        .map(|asset| asset.id.clone())
                        .collect();
                }
            }
            self.selected_asset = Some(id);
        } else if additive {
            if self.selected_assets.is_empty() {
                if let Some(anchor) = self.selected_asset.clone() {
                    self.selected_assets.insert(anchor);
                }
            }
            if self.selected_assets.remove(&id) {
                self.selected_asset = self.selected_assets.iter().next().cloned();
            } else {
                self.selected_assets.insert(id.clone());
                self.selected_asset = Some(id);
            }
        } else {
            self.selected_assets.clear();
            self.selected_asset = Some(id);
        }
        self.preview_open = false;
        self.show_inspector = true;
        self.sync_inspector_inputs(window, cx);
        cx.notify();
    }
}
