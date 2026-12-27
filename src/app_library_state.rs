use crate::*;

pub(crate) fn library_disk_signature(root: &std::path::Path) -> u64 {
    let mut hasher = DefaultHasher::new();
    for path in [
        root.join("library.db"),
        root.join("library.db-wal"),
        root.join("smartfolders.json"),
    ] {
        path.hash(&mut hasher);
        match std::fs::metadata(&path) {
            Ok(metadata) => {
                metadata.len().hash(&mut hasher);
                if let Ok(modified) = metadata.modified()
                    && let Ok(duration) = modified.duration_since(std::time::UNIX_EPOCH)
                {
                    duration.as_nanos().hash(&mut hasher);
                }
            }
            Err(_) => 0_u8.hash(&mut hasher),
        }
    }
    hasher.finish()
}

impl Aerie {
    pub(crate) fn toggle_quick_access_selection(&mut self, cx: &mut Context<Self>) {
        let Some((kind, id)) = (match self.selection.clone() {
            SidebarSelection::Folder(_) => self
                .selected_folder_entry()
                .map(|entry| ("folder".to_string(), entry.id)),
            SidebarSelection::SmartFolder(id) => Some(("smartFolder".to_string(), id)),
            _ => None,
        }) else {
            self.status = "Select a folder or smart folder first".into();
            cx.notify();
            return;
        };
        self.push_catalog_history(&["quick_access"]);
        let Some(library) = self.library.as_mut() else {
            return;
        };
        let mut items = library.quick_access().unwrap_or_default();
        if let Some(index) = items
            .iter()
            .position(|item| item.kind == kind && item.id == id)
        {
            items.remove(index);
            self.status = "Removed from quick access".into();
        } else {
            items.push(QuickAccessItem { kind, id });
            self.status = "Added to quick access".into();
        }
        if let Err(error) = library.save_quick_access(&items) {
            self.status = format!("Quick access failed: {error:#}");
        }
        cx.notify();
    }

    pub(crate) fn cycle_selection_order(&mut self, cx: &mut Context<Self>) {
        const ORDERS: [&str; 7] = [
            "IMPORT",
            "NAME",
            "FILESIZE",
            "RESOLUTION",
            "RATING",
            "RANDOM",
            "MANUAL",
        ];
        let current = self.selected_order_by();
        let next = match current.as_deref() {
            None => Some(ORDERS[0].to_string()),
            Some("MANUAL") => None,
            Some(current) => ORDERS
                .iter()
                .position(|order| *order == current)
                .map(|index| ORDERS[(index + 1) % ORDERS.len()].to_string())
                .or(Some(ORDERS[0].to_string())),
        };
        match self.selection.clone() {
            SidebarSelection::Folder(name) => {
                self.push_catalog_history(&["folder_entries", "quick_access"]);
                let Some(library) = self.library.as_mut() else {
                    return;
                };
                let mut entry = library
                    .folder_entries()
                    .unwrap_or_default()
                    .into_iter()
                    .find(|entry| entry.name == name)
                    .unwrap_or(aerie::model::FolderEntry {
                        id: uuid::Uuid::new_v4().simple().to_string(),
                        name: name.clone(),
                        parent: name.rsplit_once('/').map(|(parent, _)| parent.to_string()),
                        tags: Vec::new(),
                        password: None,
                        password_tips: None,
                        cover_id: None,
                        order_by: None,
                        sort_increase: None,
                    });
                entry.order_by = next.clone();
                if let Err(error) = library.save_folder_entry(&entry) {
                    self.status = format!("Folder order failed: {error:#}");
                }
            }
            SidebarSelection::SmartFolder(id) => {
                self.push_smart_folder_history();
                let Some(folder) = self.smart_folders.iter_mut().find(|folder| folder.id == id)
                else {
                    return;
                };
                folder.order_by = next.clone();
                let folder = folder.clone();
                if let Some(library) = self.library.as_mut()
                    && let Err(error) = library.save_smart_folder(&folder)
                {
                    self.status = format!("Smart folder order failed: {error:#}");
                }
            }
            _ => return,
        }
        if next.as_deref() == Some("RANDOM") {
            self.random_seed = self
                .random_seed
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1);
        }
        self.status = format!(
            "View order · {}",
            next.as_deref().unwrap_or("library default")
        );
        cx.notify();
    }

    pub(crate) fn selected_order_by(&self) -> Option<String> {
        match &self.selection {
            SidebarSelection::Folder(name) => self
                .library
                .as_ref()?
                .folder_entries()
                .ok()?
                .into_iter()
                .find(|entry| entry.name == *name)
                .and_then(|entry| entry.order_by),
            SidebarSelection::SmartFolder(id) => self
                .smart_folders
                .iter()
                .find(|folder| folder.id == *id)
                .and_then(|folder| folder.order_by.clone()),
            _ => None,
        }
    }

    pub(crate) fn selected_sort_increase(&self) -> bool {
        match &self.selection {
            SidebarSelection::Folder(name) => self
                .library
                .as_ref()
                .and_then(|library| library.folder_entries().ok())
                .and_then(|entries| entries.into_iter().find(|entry| entry.name == *name))
                .and_then(|entry| entry.sort_increase)
                .unwrap_or(true),
            SidebarSelection::SmartFolder(id) => self
                .smart_folders
                .iter()
                .find(|folder| folder.id == *id)
                .and_then(|folder| folder.sort_increase)
                .unwrap_or(true),
            _ => true,
        }
    }

    pub(crate) fn toggle_selection_sort_direction(&mut self, cx: &mut Context<Self>) {
        let next = !self.selected_sort_increase();
        match self.selection.clone() {
            SidebarSelection::Folder(name) => {
                self.push_catalog_history(&["folder_entries", "quick_access"]);
                let Some(library) = self.library.as_mut() else {
                    return;
                };
                let mut entry = library
                    .folder_entries()
                    .unwrap_or_default()
                    .into_iter()
                    .find(|entry| entry.name == name)
                    .unwrap_or(aerie::model::FolderEntry {
                        id: uuid::Uuid::new_v4().simple().to_string(),
                        name: name.clone(),
                        parent: name.rsplit_once('/').map(|(parent, _)| parent.to_string()),
                        tags: Vec::new(),
                        password: None,
                        password_tips: None,
                        cover_id: None,
                        order_by: None,
                        sort_increase: None,
                    });
                entry.sort_increase = Some(next);
                if entry.order_by.is_none() {
                    entry.order_by = Some("IMPORT".into());
                }
                if let Err(error) = library.save_folder_entry(&entry) {
                    self.status = format!("Sort direction failed: {error:#}");
                }
            }
            SidebarSelection::SmartFolder(id) => {
                self.push_smart_folder_history();
                let Some(folder) = self.smart_folders.iter_mut().find(|folder| folder.id == id)
                else {
                    return;
                };
                folder.sort_increase = Some(next);
                if folder.order_by.is_none() {
                    folder.order_by = Some("IMPORT".into());
                }
                let folder = folder.clone();
                if let Some(library) = self.library.as_mut()
                    && let Err(error) = library.save_smart_folder(&folder)
                {
                    self.status = format!("Sort direction failed: {error:#}");
                }
            }
            _ => return,
        }
        self.status = format!(
            "Sort direction · {}",
            if next { "increasing" } else { "decreasing" }
        );
        cx.notify();
    }

    pub(crate) fn selected_folder_entry(&self) -> Option<aerie::model::FolderEntry> {
        let SidebarSelection::Folder(name) = &self.selection else {
            return None;
        };
        self.library
            .as_ref()?
            .folder_entries()
            .ok()?
            .into_iter()
            .find(|entry| entry.name == *name)
    }

    pub(crate) fn active_assets(&self) -> Vec<Asset> {
        self.active_assets_rc().as_ref().clone()
    }

    pub(crate) fn active_assets_rc(&self) -> Rc<Vec<Asset>> {
        let cacheable = self.font_filter == FontFilter::Any
            && self.selection != SidebarSelection::Recent
            && self.imported_date_filter.is_empty()
            && self.modified_date_filter.is_empty();
        if !cacheable {
            return Rc::new(self.compute_active_assets());
        }
        let key = self.active_assets_cache_key();
        if let Some((cached_key, assets)) = &*self.active_assets_cache.borrow()
            && *cached_key == key
        {
            return assets.clone();
        }
        let assets = Rc::new(self.compute_active_assets());
        *self.active_assets_cache.borrow_mut() = Some((key, assets.clone()));
        assets
    }

    fn active_assets_cache_key(&self) -> u64 {
        let mut hasher = DefaultHasher::new();
        self.assets_revision.hash(&mut hasher);
        self.library
            .as_ref()
            .map(|library| library_disk_signature(&library.root))
            .hash(&mut hasher);
        format!("{:?}", self.selection).hash(&mut hasher);
        format!("{:?}", self.sort_mode).hash(&mut hasher);
        format!("{:?}", self.kind_filter).hash(&mut hasher);
        format!("{:?}", self.shape_filter).hash(&mut hasher);
        format!("{:?}", self.annotation_filter).hash(&mut hasher);
        format!("{:?}", self.font_filter).hash(&mut hasher);
        format!("{:?}", self.duplicate_scan_scope).hash(&mut hasher);
        format!("{:?}", self.smart_folders).hash(&mut hasher);
        self.duplicate_scan_similar.hash(&mut hasher);
        let mut duplicate_scope_ids = self.duplicate_scope_ids.iter().collect::<Vec<_>>();
        duplicate_scope_ids.sort();
        duplicate_scope_ids.hash(&mut hasher);
        self.include_subfolders.hash(&mut hasher);
        self.search_all.hash(&mut hasher);
        self.query.hash(&mut hasher);
        self.minimum_rating.hash(&mut hasher);
        self.exact_rating.hash(&mut hasher);
        self.selected_color.hash(&mut hasher);
        self.color_accuracy.to_bits().hash(&mut hasher);
        self.shape_filter_exclude.hash(&mut hasher);
        self.annotation_filter_exclude.hash(&mut hasher);
        self.advanced_filter_exclude.hash(&mut hasher);
        self.duration_filter.hash(&mut hasher);
        self.size_filter.hash(&mut hasher);
        self.bpm_filter.hash(&mut hasher);
        self.camera_filter.hash(&mut hasher);
        self.selected_cameras.hash(&mut hasher);
        self.note_filter.hash(&mut hasher);
        self.url_filter.hash(&mut hasher);
        self.width_filter.hash(&mut hasher);
        self.height_filter.hash(&mut hasher);
        self.random_seed.hash(&mut hasher);
        let mut unlocked_folders = self.unlocked_folders.iter().collect::<Vec<_>>();
        unlocked_folders.sort();
        unlocked_folders.hash(&mut hasher);
        for (key, scores) in &self.ai_search_results {
            key.hash(&mut hasher);
            for (asset_id, score) in scores {
                asset_id.hash(&mut hasher);
                score.to_bits().hash(&mut hasher);
            }
        }
        hasher.finish()
    }

    fn compute_active_assets(&self) -> Vec<Asset> {
        let duplicates_selected = self.selection == SidebarSelection::Duplicates;
        let duplicate_hashes = if duplicates_selected {
            self.duplicate_hashes()
        } else {
            HashSet::new()
        };
        let similar_duplicate_ids = if duplicates_selected {
            self.similar_duplicate_ids()
        } else {
            HashSet::new()
        };
        let scan_duplicate_hashes = if duplicates_selected && !self.duplicate_scan_similar {
            self.scan_duplicate_hashes()
        } else {
            HashSet::new()
        };
        let locked_folders = self.locked_folder_names();
        let annotations = self
            .library
            .as_ref()
            .and_then(|library| library.annotation_asset_ids().ok())
            .unwrap_or_default();
        let advanced_filter_active = self.shape_filter != ShapeFilter::Any
            || self.annotation_filter != AnnotationFilter::Any
            || self.font_filter != FontFilter::Any
            || !self.selected_cameras.is_empty()
            || [
                &self.duration_filter,
                &self.bpm_filter,
                &self.size_filter,
                &self.camera_filter,
                &self.note_filter,
                &self.url_filter,
                &self.width_filter,
                &self.height_filter,
                &self.imported_date_filter,
                &self.modified_date_filter,
            ]
            .iter()
            .any(|value| !value.is_empty());
        let matches_advanced_filters = |asset: &Asset| {
            let matches_filter =
                |active: bool, matches: bool| !active || matches != self.advanced_filter_exclude;
            let (count, rectangles) = annotations.get(&asset.id).copied().unwrap_or((0, 0));
            (self.shape_filter == ShapeFilter::Any
                || self.shape_filter.matches(asset) != self.shape_filter_exclude)
                && (self.annotation_filter == AnnotationFilter::Any
                    || match self.annotation_filter {
                        AnnotationFilter::Any => true,
                        AnnotationFilter::Has => count > 0,
                        AnnotationFilter::None => count == 0,
                        AnnotationFilter::Rectangles => rectangles > 0,
                    } != self.annotation_filter_exclude)
                && (self.font_filter == FontFilter::Any || self.font_filter.matches(asset))
                && matches_filter(
                    !self.duration_filter.is_empty(),
                    numeric_query_match(asset.duration_seconds, &self.duration_filter),
                )
                && matches_filter(
                    !self.bpm_filter.is_empty(),
                    numeric_query_match(asset.bpm, &self.bpm_filter),
                )
                && matches_filter(
                    !self.size_filter.is_empty(),
                    scaled_size_query_match(asset.size_bytes as f64, &self.size_filter),
                )
                && matches_filter(!self.camera_filter.is_empty(), {
                    let query = self.camera_filter.trim().to_lowercase();
                    let (negated, query) = query
                        .strip_prefix('!')
                        .map_or((false, query.as_str()), |query| (true, query));
                    asset
                        .camera
                        .as_deref()
                        .unwrap_or_default()
                        .to_lowercase()
                        .contains(query)
                        != negated
                })
                && matches_filter(!self.selected_cameras.is_empty(), {
                    asset.camera.as_deref().is_some_and(|camera| {
                        self.selected_cameras
                            .iter()
                            .any(|selected| selected == camera.trim())
                    })
                })
                && matches_filter(!self.note_filter.is_empty(), {
                    let query = self.note_filter.trim().to_lowercase();
                    let (negated, query) = query
                        .strip_prefix('!')
                        .map_or((false, query.as_str()), |query| (true, query));
                    asset.notes.to_lowercase().contains(query) != negated
                })
                && matches_filter(!self.url_filter.is_empty(), {
                    let query = self.url_filter.trim().to_lowercase();
                    let (negated, query) = query
                        .strip_prefix('!')
                        .map_or((false, query.as_str()), |query| (true, query));
                    asset.url.to_lowercase().contains(query) != negated
                })
                && matches_filter(
                    !self.width_filter.is_empty(),
                    asset.width.is_some_and(|width| {
                        numeric_query_match(Some(width as f64), &self.width_filter)
                    }),
                )
                && matches_filter(
                    !self.height_filter.is_empty(),
                    asset.height.is_some_and(|height| {
                        numeric_query_match(Some(height as f64), &self.height_filter)
                    }),
                )
                && matches_filter(
                    !self.imported_date_filter.is_empty(),
                    date_query_match(asset.imported_at, &self.imported_date_filter),
                )
                && matches_filter(
                    !self.modified_date_filter.is_empty(),
                    asset.modified_at.is_some_and(|modified| {
                        date_query_match(modified, &self.modified_date_filter)
                    }),
                )
        };
        let global_search = self.search_all && !self.query.trim().is_empty();
        let mut assets: Vec<Asset> = self
            .assets
            .iter()
            .filter(|asset| {
                !asset.folders.iter().any(|folder| {
                    locked_folders
                        .iter()
                        .any(|locked| folder == locked || folder.starts_with(&format!("{locked}/")))
                })
            })
            .filter(|asset| {
                global_search
                    || self.matches_sidebar(
                        asset,
                        &duplicate_hashes,
                        &similar_duplicate_ids,
                        &scan_duplicate_hashes,
                    )
            })
            .filter(|asset| self.kind_filter.matches(asset))
            .filter(|asset| {
                self.exact_rating
                    .map_or(asset.rating >= self.minimum_rating, |rating| {
                        asset.rating == rating
                    })
            })
            .filter(|asset| self.matches_query(asset))
            .filter(|asset| {
                self.selected_color.as_ref().is_none_or(|color| {
                    palette_color_similarity_match_with_accuracy(
                        asset,
                        color,
                        f64::from(self.color_accuracy),
                    )
                })
            })
            .filter(|asset| !advanced_filter_active || matches_advanced_filters(asset))
            .cloned()
            .collect();
        match self.sort_mode {
            SortMode::Newest => assets.sort_by_key(|asset| std::cmp::Reverse(asset.imported_at)),
            SortMode::Oldest => assets.sort_by_key(|a| a.imported_at),
            SortMode::Name => assets.sort_by_key(|a| a.name.to_lowercase()),
            SortMode::Size => assets.sort_by_key(|asset| std::cmp::Reverse(asset.size_bytes)),
            SortMode::Rating => assets.sort_by_key(|asset| std::cmp::Reverse(asset.rating)),
            SortMode::Duration => assets.sort_by(|a, b| {
                b.duration_seconds
                    .unwrap_or(0.0)
                    .partial_cmp(&a.duration_seconds.unwrap_or(0.0))
                    .unwrap_or(std::cmp::Ordering::Equal)
            }),
        }
        if let Some(order_by) = self.selected_order_by() {
            if order_by
                .trim_start_matches('-')
                .eq_ignore_ascii_case("manual")
            {
                if let Some(entry) = self.selected_folder_entry() {
                    sort_assets_manual_order_direction(
                        &mut assets,
                        &entry.id,
                        self.selected_sort_increase(),
                    );
                } else {
                    sort_assets_by_order_direction(
                        &mut assets,
                        &order_by,
                        self.random_seed,
                        self.selected_sort_increase(),
                    );
                }
            } else {
                sort_assets_by_order_direction(
                    &mut assets,
                    &order_by,
                    self.random_seed,
                    self.selected_sort_increase(),
                );
            }
        }
        if self.selection == SidebarSelection::Random {
            let seed = self.random_seed;
            assets.sort_by_key(|asset| {
                let mut hasher = DefaultHasher::new();
                seed.hash(&mut hasher);
                asset.id.hash(&mut hasher);
                hasher.finish()
            });
        }
        if let Some(entry) = self.selected_folder_entry()
            && entry.order_by.as_deref() != Some("RANDOM")
        {
            sort_assets_pinned(&mut assets, &entry.id);
        }
        if let Some(key) = self.ai_search_keys().first().cloned()
            && let Some(scores) = self.ai_search_results.get(&key)
        {
            assets.sort_by(|left, right| {
                let right_score = scores.get(&right.id).copied().unwrap_or(0.0);
                let left_score = scores.get(&left.id).copied().unwrap_or(0.0);
                right_score
                    .partial_cmp(&left_score)
                    .unwrap_or(std::cmp::Ordering::Equal)
            });
        }
        *self.card_annotation_counts.borrow_mut() = annotations;
        assets
    }

    pub(crate) fn open_duplicate_scan(
        &mut self,
        scope: DuplicateScanScope,
        cx: &mut Context<Self>,
    ) {
        let scope_ids = match scope {
            DuplicateScanScope::All => HashSet::new(),
            DuplicateScanScope::CurrentList => self
                .active_assets()
                .into_iter()
                .map(|asset| asset.id)
                .collect(),
            DuplicateScanScope::Selected => self.selected_ids().into_iter().collect(),
        };
        if scope == DuplicateScanScope::Selected && scope_ids.len() < 2 {
            self.status = "Select at least two assets to scan selected duplicates".into();
            cx.notify();
            return;
        }
        if scope == DuplicateScanScope::CurrentList && scope_ids.len() < 2 {
            self.status = "Current list needs at least two assets for duplicate scan".into();
            cx.notify();
            return;
        }
        self.duplicate_scan_scope = scope;
        self.duplicate_scope_ids = scope_ids;
        self.selection = SidebarSelection::Duplicates;
        self.preview_open = false;
        if self.duplicate_scan_similar
            && let Some(library) = self.library.as_mut()
        {
            library.ensure_perceptual_hashes(&self.assets);
        }
        let scope_label = match scope {
            DuplicateScanScope::All => "all assets",
            DuplicateScanScope::CurrentList => "current list",
            DuplicateScanScope::Selected => "selected assets",
        };
        self.status = format!("Duplicate scan · {scope_label}");
        self.save_preferences();
        cx.notify();
    }

    pub(crate) fn duplicate_scan_in_scope(&self, asset_id: &str) -> bool {
        match self.duplicate_scan_scope {
            DuplicateScanScope::All => true,
            DuplicateScanScope::CurrentList | DuplicateScanScope::Selected => {
                self.duplicate_scope_ids.contains(asset_id)
            }
        }
    }

    pub(crate) fn duplicate_hashes(&self) -> HashSet<String> {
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

    pub(crate) fn scan_duplicate_hashes(&self) -> HashSet<String> {
        let signature = self.duplicate_cache_signature();
        self.scan_duplicate_hash_cache.hashes(signature, || {
            aerie::model::exact_duplicate_hashes(
                self.assets
                    .iter()
                    .filter(|asset| self.duplicate_scan_in_scope(&asset.id)),
            )
        })
    }

    pub(crate) fn duplicate_cache_signature(&self) -> u64 {
        let mut hasher = DefaultHasher::new();
        self.duplicate_scan_scope.hash(&mut hasher);
        let mut scoped_ids = self.duplicate_scope_ids.iter().collect::<Vec<_>>();
        scoped_ids.sort();
        for id in scoped_ids {
            id.hash(&mut hasher);
        }
        for asset in self.assets.iter().filter(|asset| !asset.trashed) {
            asset.id.hash(&mut hasher);
            asset.sha256.hash(&mut hasher);
            asset.width.hash(&mut hasher);
            asset.height.hash(&mut hasher);
        }
        hasher.finish()
    }

    pub(crate) fn similar_duplicate_groups(&self) -> Vec<Vec<String>> {
        if !self.duplicate_scan_similar {
            return Vec::new();
        }
        let signature = self.duplicate_cache_signature();
        if let Some((cached_signature, groups)) = &*self.similar_duplicate_cache.borrow()
            && *cached_signature == signature
        {
            return groups.clone();
        }
        let Some(library) = self.library.as_ref() else {
            return Vec::new();
        };
        let assets = self
            .assets
            .iter()
            .filter(|asset| !asset.trashed)
            .filter(|asset| self.duplicate_scan_in_scope(&asset.id))
            .filter_map(|asset| {
                library
                    .perceptual_hash_for_asset(asset)
                    .map(|fingerprint| (asset, fingerprint))
            })
            .collect::<Vec<_>>();
        let edges = (0..assets.len())
            .into_par_iter()
            .flat_map_iter(|index| {
                let (asset, fingerprint) = &assets[index];
                let mut matches = Vec::new();
                let Some((width, height)) = asset.width.zip(asset.height) else {
                    return matches;
                };
                if height == 0 {
                    return matches;
                }
                let ratio = width as f64 / height as f64;
                for (other_index, (other, other_fingerprint)) in
                    assets.iter().enumerate().skip(index + 1)
                {
                    let Some((other_width, other_height)) = other.width.zip(other.height) else {
                        continue;
                    };
                    if other_height == 0 {
                        continue;
                    }
                    let other_ratio = other_width as f64 / other_height as f64;
                    if (ratio - other_ratio).abs() > 0.1 {
                        continue;
                    }
                    let Some(distance) =
                        aerie::library::perceptual_hamming_distance(fingerprint, other_fingerprint)
                    else {
                        continue;
                    };
                    if 1.0 - distance as f64 / fingerprint.len() as f64 >= 0.8 {
                        matches.push((index, other_index));
                    }
                }
                matches
            })
            .collect::<Vec<_>>();
        let mut parents = (0..assets.len()).collect::<Vec<_>>();
        fn find(parents: &mut [usize], index: usize) -> usize {
            if parents[index] != index {
                parents[index] = find(parents, parents[index]);
            }
            parents[index]
        }
        for (left, right) in edges {
            let left_root = find(&mut parents, left);
            let right_root = find(&mut parents, right);
            if left_root != right_root {
                parents[right_root] = left_root;
            }
        }
        let mut grouped = BTreeMap::<usize, Vec<String>>::new();
        for (index, (asset, _)) in assets.iter().enumerate() {
            let root = find(&mut parents, index);
            grouped.entry(root).or_default().push(asset.id.clone());
        }
        let groups = grouped
            .into_values()
            .filter(|group| group.len() > 1)
            .collect::<Vec<_>>();
        *self.similar_duplicate_cache.borrow_mut() = Some((signature, groups.clone()));
        groups
    }

    pub(crate) fn similar_duplicate_ids(&self) -> HashSet<String> {
        self.similar_duplicate_groups()
            .into_iter()
            .flatten()
            .collect()
    }

    pub(crate) fn matches_sidebar(
        &self,
        asset: &Asset,
        duplicate_hashes: &HashSet<String>,
        similar_duplicate_ids: &HashSet<String>,
        scan_duplicate_hashes: &HashSet<String>,
    ) -> bool {
        match &self.selection {
            SidebarSelection::All => !asset.trashed,
            SidebarSelection::Unfiled => !asset.trashed && asset.folders.is_empty(),
            SidebarSelection::Untagged => !asset.trashed && asset.tags.is_empty(),
            SidebarSelection::Trash => asset.trashed,
            SidebarSelection::Recent => {
                !asset.trashed && asset.imported_at > Utc::now() - Duration::days(7)
            }
            SidebarSelection::Random => !asset.trashed,
            SidebarSelection::FiveStars => !asset.trashed && asset.rating == 5,
            SidebarSelection::Duplicates => {
                !asset.trashed
                    && self.duplicate_scan_in_scope(&asset.id)
                    && if self.duplicate_scan_similar {
                        similar_duplicate_ids.contains(&asset.id)
                    } else {
                        scan_duplicate_hashes.contains(&asset.sha256)
                    }
            }
            SidebarSelection::Folder(folder) => {
                !asset.trashed
                    && asset.folders.iter().any(|f| {
                        f == folder
                            || (self.include_subfolders && f.starts_with(&format!("{folder}/")))
                    })
            }
            SidebarSelection::Tag(tag) => !asset.trashed && asset.tags.iter().any(|t| t == tag),
            SidebarSelection::TagGroup(id) => {
                !asset.trashed
                    && self
                        .library
                        .as_ref()
                        .and_then(|library| library.tag_groups().ok())
                        .unwrap_or_default()
                        .into_iter()
                        .find(|group| group.id == *id)
                        .is_some_and(|group| group.tags.iter().any(|tag| asset.tags.contains(tag)))
            }
            SidebarSelection::SmartFolder(id) => {
                !asset.trashed
                    && self
                        .smart_folders
                        .iter()
                        .find(|folder| &folder.id == id)
                        .is_some_and(|folder| {
                            folder.matches_in_catalog(asset, duplicate_hashes, &self.smart_folders)
                        })
            }
        }
    }

    pub(crate) fn quick_search_results(&self) -> Vec<Asset> {
        let query = self.quick_query.trim().to_lowercase();
        if query.is_empty() {
            return Vec::new();
        }
        let locked_folders = self.locked_folder_names();
        let mut assets = self
            .assets
            .iter()
            .filter(|asset| !asset.trashed)
            .filter(|asset| {
                !asset.folders.iter().any(|folder| {
                    locked_folders
                        .iter()
                        .any(|locked| folder == locked || folder.starts_with(&format!("{locked}/")))
                })
            })
            .filter(|asset| {
                asset.name.to_lowercase().contains(&query)
                    || asset.notes.to_lowercase().contains(&query)
                    || asset.extension.to_lowercase() == query
                    || asset
                        .tags
                        .iter()
                        .any(|tag| tag.to_lowercase().contains(&query))
                    || asset
                        .folders
                        .iter()
                        .any(|folder| folder.to_lowercase().contains(&query))
            })
            .cloned()
            .collect::<Vec<_>>();
        assets.sort_by_key(|asset| {
            if asset.name.to_lowercase().starts_with(&query) {
                0
            } else if asset.name.to_lowercase().contains(&query) {
                1
            } else {
                2
            }
        });
        assets.truncate(10);
        assets
    }

    pub(crate) fn select_quick_result(&mut self, id: String, cx: &mut Context<Self>) {
        let query = self.quick_query.trim().to_string();
        if !query.is_empty() {
            self.quick_history
                .retain(|entry| !entry.eq_ignore_ascii_case(&query));
            self.quick_history.insert(0, query);
            self.quick_history.truncate(12);
            if let Some(library) = &self.library {
                save_quick_history(&library.root, &self.quick_history);
            }
        }
        self.selection = SidebarSelection::All;
        self.selected_color = None;
        self.selected_asset = Some(id.clone());
        self.selected_assets.clear();
        self.selected_assets.insert(id);
        self.quick_search_open = false;
        cx.notify();
    }

    pub(crate) fn on_quick_search_open(
        &mut self,
        _: &QuickSearchOpen,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.quick_search_open = true;
        let handle = self.quick_search_input.read(cx).focus_handle(cx);
        window.focus(&handle, cx);
        cx.notify();
    }

    pub(crate) fn ai_search_keys(&self) -> Vec<String> {
        let query = self.query.trim().to_lowercase();
        if let Some(value) = query.strip_prefix("ai:") {
            return value
                .trim()
                .is_empty()
                .then(Vec::new)
                .unwrap_or_else(|| vec![value.trim().to_string()]);
        }
        query
            .split_whitespace()
            .filter_map(|token| {
                token
                    .strip_prefix("ai:")
                    .map(str::trim)
                    .filter(|value| !value.is_empty())
                    .map(str::to_string)
            })
            .collect()
    }

    pub(crate) fn spawn_ai_search_tasks(&mut self, cx: &mut Context<Self>) {
        let Some(root) = self.library_root.read().ok().map(|root| root.clone()) else {
            return;
        };
        for key in self.ai_search_keys() {
            if self.ai_search_results.contains_key(&key) || self.ai_search_pending.contains(&key) {
                continue;
            }
            self.ai_search_pending.insert(key.clone());
            self.status = format!("AI search indexing · {key}");
            let task_root = root.clone();
            let task_query = key.clone();
            let task = cx.background_spawn(async move {
                let mut library = Library::open(task_root)?;
                let assets = library.assets()?;
                anyhow::Ok(library.neural_text_search_scores(&assets, &task_query))
            });
            let completed_query = key.clone();
            cx.spawn(async move |this, cx| {
                let result = task.await;
                this.update(cx, |app, cx| {
                    app.ai_search_pending.remove(&completed_query);
                    match result {
                        Ok(Some(scores)) => {
                            let mut ranked = scores.into_iter().collect::<Vec<_>>();
                            ranked.sort_by(|(_, left), (_, right)| {
                                right.partial_cmp(left).unwrap_or(std::cmp::Ordering::Equal)
                            });
                            let maximum = ranked.first().map(|(_, score)| *score).unwrap_or(0.0);
                            let cutoff = (maximum - 0.06).max(0.19);
                            let scores = ranked
                                .into_iter()
                                .filter(|(_, score)| *score >= cutoff)
                                .take(24)
                                .collect::<BTreeMap<_, _>>();
                            let matches = scores.len();
                            app.ai_search_results
                                .insert(completed_query.clone(), scores);
                            app.status =
                                if aerie::neural::neural_uses_mock() {
                                format!("AI search ready · offline deterministic mock · {matches} matches · {completed_query}")
                            } else {
                                format!("AI search ready · local CLIP · {matches} matches · {completed_query}")
                            };
                        }
                        Ok(None) => {
                            app.status = "AI search model unavailable".into();
                        }
                        Err(error) => {
                            app.status = format!("AI search failed: {error:#}");
                        }
                    }
                    cx.notify();
                })
                .ok();
            })
            .detach();
        }
    }

    pub(crate) fn ai_query_match(&self, asset: &Asset, key: &str) -> bool {
        if self.ai_search_pending.contains(key) {
            return true;
        }
        let Some(scores) = self.ai_search_results.get(key) else {
            return true;
        };
        scores.contains_key(&asset.id)
    }

    pub(crate) fn matches_query(&self, asset: &Asset) -> bool {
        let query = self.query.trim().to_lowercase();
        if query.is_empty() {
            return true;
        }
        if let Some(value) = query.strip_prefix("ai:") {
            let value = value.trim();
            return value.is_empty() || self.ai_query_match(asset, value);
        }
        query.split_whitespace().all(|token| {
            if let Some(value) = token.strip_prefix("ai:") {
                return self.ai_query_match(asset, value);
            }
            if let Some(value) = token.strip_prefix("ext:") {
                return asset.extension == value;
            }
            if let Some(value) = token.strip_prefix("tag:") {
                return asset
                    .tags
                    .iter()
                    .any(|tag| tag.to_lowercase().contains(value));
            }
            if let Some(value) = token.strip_prefix("folder:") {
                return asset
                    .folders
                    .iter()
                    .any(|folder| folder.to_lowercase().contains(value));
            }
            if let Some(value) = token.strip_prefix("rating:") {
                return value
                    .parse::<u8>()
                    .is_ok_and(|rating| asset.rating >= rating);
            }
            if let Some(value) = token.strip_prefix("type:") {
                return asset.kind().to_lowercase().replace(' ', "-") == value;
            }
            if let Some(value) = token.strip_prefix("duration:") {
                return numeric_query_match(asset.duration_seconds, value);
            }
            if let Some(value) = token.strip_prefix("bpm:") {
                return numeric_query_match(asset.bpm, value);
            }
            if let Some(value) = token.strip_prefix("width:") {
                return numeric_query_match(asset.width.map(f64::from), value);
            }
            if let Some(value) = token.strip_prefix("height:") {
                return numeric_query_match(asset.height.map(f64::from), value);
            }
            if let Some(value) = token.strip_prefix("size:") {
                return numeric_query_match(Some(asset.size_bytes as f64), value);
            }
            if let Some(value) = token.strip_prefix("iso:") {
                return numeric_query_match(asset.iso, value);
            }
            if let Some(value) = token.strip_prefix("aperture:") {
                return numeric_query_match(asset.aperture, value);
            }
            if let Some(value) = token.strip_prefix("focal:") {
                return numeric_query_match(asset.focal_length, value);
            }
            if let Some(value) = token.strip_prefix("shutter:") {
                return numeric_query_match(asset.shutter_speed, value);
            }
            if let Some(value) = token.strip_prefix("camera:") {
                return asset
                    .camera
                    .as_deref()
                    .unwrap_or_default()
                    .to_lowercase()
                    .contains(value);
            }
            if let Some(value) = token.strip_prefix("shape:") {
                let shape = match (asset.width, asset.height) {
                    (Some(width), Some(height)) if (width as f64) / (height as f64) >= 2.5 => {
                        "panoramic-landscape"
                    }
                    (Some(width), Some(height)) if width > height => "landscape",
                    (Some(width), Some(height)) if (height as f64) / (width as f64) >= 2.5 => {
                        "panoramic-portrait"
                    }
                    (Some(width), Some(height)) if height > width => "portrait",
                    (Some(_), Some(_)) => "square",
                    _ => "",
                };
                if value.contains(':') {
                    return match (asset.width, asset.height) {
                        (Some(width), Some(height)) => {
                            aerie::model::aspect_ratio_query_match(width, height, value)
                        }
                        _ => false,
                    };
                }
                return shape == value;
            }
            if let Some(value) = token.strip_prefix("similar:") {
                let Some(reference) = self.assets.iter().find(|candidate| candidate.id == value)
                else {
                    return false;
                };
                if reference.id == asset.id {
                    return false;
                }
                let visual_similarity = self.library.as_ref().is_some_and(|library| {
                    match (
                        library.visual_embedding_for_asset(reference),
                        library.visual_embedding_for_asset(asset),
                    ) {
                        (Some(left), Some(right)) => {
                            let magnitude_left =
                                left.iter().map(|value| value * value).sum::<f32>().sqrt();
                            let magnitude_right =
                                right.iter().map(|value| value * value).sum::<f32>().sqrt();
                            if magnitude_left == 0.0 || magnitude_right == 0.0 {
                                return false;
                            }
                            left.iter()
                                .zip(right.iter())
                                .map(|(left, right)| left * right)
                                .sum::<f32>()
                                / (magnitude_left * magnitude_right)
                                >= 0.72
                        }
                        _ => false,
                    }
                });
                if visual_similarity {
                    return true;
                }
                return self.library.as_ref().is_some_and(|library| {
                    match (
                        library.perceptual_hash_for_asset(reference),
                        library.perceptual_hash_for_asset(asset),
                    ) {
                        (Some(left), Some(right)) => aerie::library::perceptual_hamming_distance(
                            &left, &right,
                        )
                        .is_some_and(|distance| 1.0 - distance as f64 / left.len() as f64 >= 0.68),
                        _ => false,
                    }
                });
            }
            if let Some(value) = token.strip_prefix("url:") {
                return asset.url.to_lowercase().contains(value);
            }
            asset.name.to_lowercase().contains(token)
                || asset.extension.to_lowercase().contains(token)
                || asset.notes.to_lowercase().contains(token)
                || asset.url.to_lowercase().contains(token)
                || asset
                    .tags
                    .iter()
                    .any(|tag| tag.to_lowercase().contains(token))
                || asset
                    .folders
                    .iter()
                    .any(|folder| folder.to_lowercase().contains(token))
        })
    }

    pub(crate) fn selected(&self) -> Option<&Asset> {
        self.selected_asset
            .as_ref()
            .and_then(|id| self.assets.iter().find(|asset| &asset.id == id))
    }

    pub(crate) fn locked_folder_names(&self) -> HashSet<String> {
        let Some(library) = &self.library else {
            return HashSet::new();
        };
        let entries = library.folder_entries().unwrap_or_default();
        let locked_roots = entries
            .iter()
            .filter(|entry| entry.password.is_some())
            .map(|entry| entry.name.clone())
            .collect::<Vec<_>>();
        entries
            .iter()
            .filter(|entry| {
                locked_roots.iter().any(|locked| {
                    entry.name == *locked || entry.name.starts_with(&format!("{locked}/"))
                })
            })
            .map(|entry| entry.name.clone())
            .filter(|name| {
                !self
                    .unlocked_folders
                    .iter()
                    .any(|unlocked| name == unlocked || name.starts_with(&format!("{unlocked}/")))
            })
            .collect()
    }

    pub(crate) fn folder_is_locked(&self, folder: &str) -> bool {
        self.locked_folder_names().contains(folder)
    }

    pub(crate) fn unlock_password_folder(&mut self, cx: &mut Context<Self>) {
        let Some(folder) = self.password_folder.clone() else {
            return;
        };
        let current_password = self.password_input.read(cx).value();
        let new_password = self.new_password_input.read(cx).value();
        let password = if new_password.trim().is_empty() {
            current_password.clone()
        } else {
            new_password
        };
        let Some(library) = &self.library else {
            return;
        };
        let entry = library
            .folder_entries()
            .unwrap_or_default()
            .into_iter()
            .find(|entry| entry.name == folder);
        let Some(entry) = entry else {
            self.password_status = "Folder not found".into();
            cx.notify();
            return;
        };
        if entry.password.is_none() {
            if password.trim().is_empty() {
                self.password_status = "Enter a password to protect this folder".into();
            } else {
                use base64::Engine as _;
                let encoded = base64::engine::general_purpose::STANDARD.encode(password.as_bytes());
                let mut entry = entry;
                entry.password = Some(encoded);
                self.push_catalog_history(&["folder_entries", "quick_access"]);
                if let Some(library) = self.library.as_mut() {
                    match library.save_folder_entry(&entry) {
                        Ok(_) => {
                            self.unlocked_folders.remove(&folder);
                            self.password_folder = None;
                            self.password_status.clear();
                            self.status = format!("Folder protected · {folder}");
                            self.reload_assets(cx);
                        }
                        Err(error) => self.password_status = format!("Protect failed: {error:#}"),
                    }
                }
            }
        } else if entry.password.as_deref().is_some_and(|stored| {
            use base64::Engine as _;
            base64::engine::general_purpose::STANDARD
                .decode(stored)
                .ok()
                .and_then(|bytes| String::from_utf8(bytes).ok())
                .as_deref()
                == Some(current_password.as_str())
        }) {
            self.unlocked_folders.insert(folder.clone());
            self.password_folder = None;
            self.password_status.clear();
            self.status = format!("Folder unlocked · {folder}");
        } else {
            self.password_status = entry
                .password_tips
                .map(|tips| format!("Wrong password · hint: {tips}"))
                .unwrap_or_else(|| "Wrong password".into());
        }
        cx.notify();
    }

    pub(crate) fn change_folder_password(&mut self, cx: &mut Context<Self>) {
        let Some(folder) = self.password_folder.clone() else {
            return;
        };
        let current = self.password_input.read(cx).value();
        let new_password = self.new_password_input.read(cx).value();
        if new_password.trim().is_empty() {
            self.password_status = "Enter a new password".into();
            cx.notify();
            return;
        }
        let Some(entry) = self.library.as_ref().and_then(|library| {
            library
                .folder_entries()
                .unwrap_or_default()
                .into_iter()
                .find(|entry| entry.name == folder)
        }) else {
            return;
        };
        let valid = entry.password.as_deref().is_some_and(|stored| {
            use base64::Engine as _;
            base64::engine::general_purpose::STANDARD
                .decode(stored)
                .ok()
                .and_then(|bytes| String::from_utf8(bytes).ok())
                .as_deref()
                == Some(current.as_str())
        });
        if !valid {
            self.password_status = "Current password is wrong".into();
            cx.notify();
            return;
        }
        use base64::Engine as _;
        let mut entry = entry;
        entry.password =
            Some(base64::engine::general_purpose::STANDARD.encode(new_password.as_bytes()));
        self.push_catalog_history(&["folder_entries", "quick_access"]);
        if let Some(library) = self.library.as_mut() {
            match library.save_folder_entry(&entry) {
                Ok(_) => {
                    self.unlocked_folders.remove(&folder);
                    self.password_folder = None;
                    self.password_status.clear();
                    self.status = format!("Folder password changed · {folder}");
                    self.reload_assets(cx);
                }
                Err(error) => self.password_status = format!("Change failed: {error:#}"),
            }
        }
        cx.notify();
    }

    pub(crate) fn reset_folder_password(&mut self, cx: &mut Context<Self>) {
        let Some(folder) = self.password_folder.clone() else {
            return;
        };
        let password = self.password_input.read(cx).value();
        let Some(entry) = self.library.as_ref().and_then(|library| {
            library
                .folder_entries()
                .unwrap_or_default()
                .into_iter()
                .find(|entry| entry.name == folder)
        }) else {
            return;
        };
        let valid = entry.password.as_deref().is_some_and(|stored| {
            use base64::Engine as _;
            base64::engine::general_purpose::STANDARD
                .decode(stored)
                .ok()
                .and_then(|bytes| String::from_utf8(bytes).ok())
                .as_deref()
                == Some(password.as_str())
        });
        if !valid {
            self.password_status = "Enter current password to reset protection".into();
            cx.notify();
            return;
        }
        let mut entry = entry;
        entry.password = None;
        entry.password_tips = None;
        self.push_catalog_history(&["folder_entries", "quick_access"]);
        if let Some(library) = self.library.as_mut() {
            match library.save_folder_entry(&entry) {
                Ok(_) => {
                    self.password_folder = None;
                    self.password_status.clear();
                    self.status = format!("Folder password removed · {folder}");
                    self.reload_assets(cx);
                }
                Err(error) => self.password_status = format!("Reset failed: {error:#}"),
            }
        }
        cx.notify();
    }

    pub(crate) fn folder_counts(&self) -> Vec<(String, usize)> {
        let mut counts = BTreeMap::new();
        if let Some(library) = &self.library {
            for entry in library.folder_entries().unwrap_or_default() {
                counts.entry(entry.name).or_insert(0);
            }
        }
        for asset in &self.assets {
            if !asset.trashed {
                for folder in &asset.folders {
                    *counts.entry(folder.clone()).or_insert(0) += 1;
                }
            }
        }
        counts.into_iter().collect()
    }

    pub(crate) fn tag_counts(&self) -> Vec<(String, usize)> {
        let mut counts = BTreeMap::new();
        if let Some(library) = &self.library {
            for entry in library.tag_entries().unwrap_or_default() {
                counts.entry(entry.name).or_insert(0);
            }
        }
        for asset in &self.assets {
            if !asset.trashed {
                for tag in &asset.tags {
                    *counts.entry(tag.clone()).or_insert(0) += 1;
                }
            }
        }
        counts.into_iter().collect()
    }

    pub(crate) fn palette_counts(&self) -> Vec<(String, usize)> {
        if let Some((revision, colors)) = &*self.palette_counts_cache.borrow()
            && *revision == self.assets_revision
        {
            return colors.clone();
        }
        let mut counts = BTreeMap::new();
        for asset in &self.assets {
            if !asset.trashed
                && let Some(color) = asset.palette.first()
            {
                *counts.entry(color.clone()).or_insert(0) += 1;
            }
        }
        let mut colors: Vec<_> = counts.into_iter().collect();
        colors.sort_by_key(|(_, count)| std::cmp::Reverse(*count));
        colors.truncate(14);
        *self.palette_counts_cache.borrow_mut() = Some((self.assets_revision, colors.clone()));
        colors
    }

    pub(crate) fn reload_assets(&mut self, cx: &mut Context<Self>) {
        self.reload_assets_impl(cx, true);
    }

    pub(crate) fn reload_assets_if_changed(&mut self, cx: &mut Context<Self>) {
        self.reload_assets_impl(cx, false);
    }

    fn reload_assets_impl(&mut self, cx: &mut Context<Self>, force: bool) {
        let shared_root = self.library_root.read().ok().map(|root| root.clone());
        if let Some(shared_root) = shared_root {
            let needs_switch = self
                .library
                .as_ref()
                .is_none_or(|library| library.root != *shared_root);
            if needs_switch {
                self.stop_playback();
                match Library::open(shared_root.clone()) {
                    Ok(library) => {
                        let preferences = load_preferences(&library.root);
                        let theme = preferences_interface_theme(&preferences);
                        set_interface_theme(theme);
                        apply_component_theme(theme.is_dark(), cx);
                        self.sort_mode = preferences.sort_mode.unwrap_or(SortMode::Newest);
                        self.kind_filter = preferences.kind_filter.unwrap_or(KindFilter::All);
                        self.minimum_rating = preferences.minimum_rating.unwrap_or(0);
                        self.exact_rating = preferences.exact_rating;
                        self.card_width = preferences.card_width.unwrap_or(176.0);
                        self.layout_mode = preferences.layout_mode.unwrap_or(LayoutMode::Grid);
                        self.show_sidebar = preferences.show_sidebar.unwrap_or(true);
                        self.show_inspector = preferences.show_inspector.unwrap_or(true);
                        self.show_card_names = preferences.show_card_names.unwrap_or(true);
                        self.show_card_metadata = preferences.show_card_metadata.unwrap_or(true);
                        self.include_subfolders = preferences.include_subfolders.unwrap_or(true);
                        self.show_card_annotations =
                            preferences.show_card_annotations.unwrap_or(true);
                        self.selected_color = preferences.selected_color.clone();
                        self.color_accuracy =
                            preferences.color_accuracy.unwrap_or(20.0).clamp(5.0, 40.0);
                        self.selection = preferences
                            .selection
                            .clone()
                            .unwrap_or(SidebarSelection::All);
                        let operation_history = load_operation_history(&library.root);
                        self.quick_history = load_quick_history(&library.root);
                        self.operation_undo = operation_history.undo;
                        self.operation_redo = operation_history.redo;
                        self.library = Some(library);
                        self.selected_asset = None;
                        self.selected_assets.clear();
                    }
                    Err(error) => {
                        self.status = format!("Library open failed: {error:#}");
                        cx.notify();
                        return;
                    }
                }
            }
        }
        if let Some(library) = &self.library {
            let disk_signature = library_disk_signature(&library.root);
            if !force && disk_signature == self.library_disk_signature {
                return;
            }
            match library.assets() {
                Ok(assets) => {
                    let count_changed = assets.len() != self.assets.len();
                    self.assets = assets;
                    self.assets_revision = self.assets_revision.wrapping_add(1);
                    self.active_assets_cache.borrow_mut().take();
                    self.sidebar_stats_cache.borrow_mut().take();
                    self.palette_counts_cache.borrow_mut().take();
                    self.smart_folders = library.smart_folders().unwrap_or_default();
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
                        self.status = format!(
                            "{} · {} {}",
                            tr("Library updated"),
                            self.assets.iter().filter(|asset| !asset.trashed).count(),
                            tr("assets")
                        );
                    }
                }
                Err(error) => self.status = format!("Could not reload library: {error:#}"),
            }
            self.library_disk_signature = disk_signature;
        }
        cx.notify();
    }
    pub(crate) fn reorder_manual_assets(
        &mut self,
        dragged_ids: Vec<String>,
        source_index: usize,
        target_id: String,
        cx: &mut Context<Self>,
    ) {
        if dragged_ids.is_empty()
            || dragged_ids.iter().any(|id| id == &target_id)
            || !matches!(self.selection, SidebarSelection::Folder(_))
        {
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
        let folder_id = entry.id.clone();
        let mut ordered = self.active_assets();
        let mut moving = Vec::new();
        let mut source_positions = Vec::new();
        for id in &dragged_ids {
            if let Some(position) = ordered.iter().position(|asset| asset.id == *id) {
                source_positions.push(position);
                moving.push(ordered[position].clone());
            }
        }
        if moving.is_empty() {
            return;
        }
        moving.sort_by_key(|asset| {
            ordered
                .iter()
                .position(|candidate| candidate.id == asset.id)
                .unwrap_or(usize::MAX)
        });
        let first_source_position = source_positions
            .iter()
            .copied()
            .min()
            .unwrap_or(source_index);
        let original_target_position = ordered
            .iter()
            .position(|asset| asset.id == target_id)
            .unwrap_or(0);
        let moving_ids: HashSet<String> = moving.iter().map(|asset| asset.id.clone()).collect();
        ordered.retain(|asset| !moving_ids.contains(&asset.id));
        let Some(target_position) = ordered.iter().position(|asset| asset.id == target_id) else {
            return;
        };
        let insertion = if first_source_position < original_target_position {
            target_position + 1
        } else {
            target_position
        }
        .min(ordered.len());
        for (offset, asset) in moving.iter().cloned().enumerate() {
            ordered.insert((insertion + offset).min(ordered.len()), asset);
        }

        let order_value = |asset: &Asset| {
            asset.order.get(&folder_id).copied().unwrap_or_else(|| {
                asset
                    .modified_at
                    .unwrap_or(asset.imported_at)
                    .timestamp_millis() as f64
            })
        };
        let previous = insertion
            .checked_sub(1)
            .and_then(|index| ordered.get(index))
            .map(order_value);
        let next = ordered.get(insertion + moving.len()).map(order_value);
        let sort_increase = entry.sort_increase.unwrap_or(true);
        let count = moving.len() as f64;
        let mut new_orders = match (previous, next) {
            (Some(previous), Some(next)) => moving
                .iter()
                .enumerate()
                .map(|(index, _)| previous + (next - previous) * (index + 1) as f64 / (count + 1.0))
                .collect::<Vec<_>>(),
            (Some(previous), None) => moving
                .iter()
                .enumerate()
                .map(|(index, _)| {
                    if sort_increase {
                        previous - (index + 1) as f64
                    } else {
                        previous + (index + 1) as f64
                    }
                })
                .collect(),
            (None, Some(next)) => moving
                .iter()
                .enumerate()
                .map(|(index, _)| {
                    if sort_increase {
                        next + count - index as f64
                    } else {
                        next - count + index as f64
                    }
                })
                .collect(),
            (None, None) => moving
                .iter()
                .enumerate()
                .map(|(index, _)| index as f64)
                .collect(),
        };
        let collided = match (previous, next) {
            (Some(previous), Some(next)) => {
                let lower = previous.min(next);
                let upper = previous.max(next);
                new_orders
                    .iter()
                    .any(|order| !(*order > lower && *order < upper))
            }
            _ => new_orders.iter().any(|order| !order.is_finite()),
        };
        if collided {
            new_orders = moving
                .iter()
                .enumerate()
                .map(|(index, _)| {
                    if sort_increase {
                        (ordered.len() - insertion - index) as f64
                    } else {
                        (insertion + index) as f64
                    }
                })
                .collect();
        }

        if entry.order_by.as_deref() != Some("MANUAL") {
            entry.order_by = Some("MANUAL".into());
        }
        self.push_catalog_history(&["folder_entries", "quick_access"]);
        let Some(library) = self.library.as_mut() else {
            return;
        };
        if let Err(error) = library.save_folder_entry(&entry) {
            self.status = format!("Manual ordering failed: {error:#}");
            cx.notify();
            return;
        }
        let result = if collided {
            ordered.iter().enumerate().try_for_each(|(index, asset)| {
                let mut asset = asset.clone();
                let value = if sort_increase {
                    (ordered.len() - index) as f64
                } else {
                    index as f64
                };
                asset.order.insert(folder_id.clone(), value);
                library.update_asset(&asset)
            })
        } else {
            moving
                .iter()
                .zip(new_orders.iter())
                .try_for_each(|(asset, order)| {
                    let mut asset = asset.clone();
                    asset.order.insert(folder_id.clone(), *order);
                    library.update_asset(&asset)
                })
        };
        match result {
            Ok(()) => {
                self.status = format!("Manual order updated · {} assets", moving.len());
                self.reload_assets(cx);
            }
            Err(error) => self.status = format!("Manual ordering failed: {error:#}"),
        }
        cx.notify();
    }
}
