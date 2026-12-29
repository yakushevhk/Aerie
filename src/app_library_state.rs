use crate::*;

pub(crate) fn asset_is_in_locked_folder(asset: &Asset, locked_folders: &HashSet<String>) -> bool {
    asset.folders.iter().any(|folder| {
        locked_folders.iter().any(|locked| {
            folder == locked
                || folder
                    .strip_prefix(locked)
                    .is_some_and(|rest| rest.starts_with('/'))
        })
    })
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
                if self.folder_path_locked(&name) {
                    self.status =
                        format!("View order for a locked folder requires unlocking first · {name}");
                    cx.notify();
                    return;
                }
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
                if self.folder_path_locked(&name) {
                    self.status = format!(
                        "Sort direction for a locked folder requires unlocking first · {name}"
                    );
                    cx.notify();
                    return;
                }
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

    pub(crate) fn sanitize_loaded_selection(&mut self) {
        let valid = match &self.selection {
            SidebarSelection::All
            | SidebarSelection::Unfiled
            | SidebarSelection::Untagged
            | SidebarSelection::Recent
            | SidebarSelection::Random
            | SidebarSelection::Trash
            | SidebarSelection::Duplicates
            | SidebarSelection::FiveStars => true,
            SidebarSelection::Folder(name) => self.library.as_ref().is_some_and(|library| {
                library
                    .folder_entries()
                    .unwrap_or_default()
                    .iter()
                    .any(|entry| entry.name == *name)
                    || self
                        .assets
                        .iter()
                        .any(|asset| asset.folders.iter().any(|folder| folder == name))
            }),
            SidebarSelection::Tag(tag) => self.library.as_ref().is_some_and(|library| {
                library
                    .tag_entries()
                    .unwrap_or_default()
                    .iter()
                    .any(|entry| entry.name == *tag)
                    || self
                        .assets
                        .iter()
                        .any(|asset| asset.tags.iter().any(|existing| existing == tag))
            }),
            SidebarSelection::TagGroup(id) => self.library.as_ref().is_some_and(|library| {
                library
                    .tag_groups()
                    .unwrap_or_default()
                    .iter()
                    .any(|group| group.id == *id)
            }),
            SidebarSelection::SmartFolder(id) => {
                self.smart_folders.iter().any(|folder| folder.id == *id)
            }
        };
        if !valid {
            self.selection = SidebarSelection::All;
        }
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
        let duplicate_hashes = self.duplicate_hashes();
        let similar_duplicate_ids = self.similar_duplicate_ids();
        let scan_duplicate_hashes =
            if self.selection == SidebarSelection::Duplicates && !self.duplicate_scan_similar {
                self.scan_duplicate_hashes()
            } else {
                HashSet::new()
            };
        let locked_folders = self.locked_folder_names();
        let search_query = self.query.trim().to_string();
        let search_state = if search_query.is_empty() {
            None
        } else {
            let ai_prefix = search_query.to_ascii_lowercase().starts_with("ai:");
            Some((ai_prefix, self.search_cache_for(&search_query)))
        };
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
        let tag_group_tags: Option<HashSet<String>> = match &self.selection {
            SidebarSelection::TagGroup(id) => self
                .library
                .as_ref()
                .and_then(|library| library.tag_groups().ok())
                .and_then(|groups| groups.into_iter().find(|group| group.id == *id))
                .map(|group| group.tags.into_iter().collect()),
            _ => None,
        };
        let global_search = self.search_all && !self.query.trim().is_empty();
        let mut assets: Vec<Asset> = self
            .assets
            .iter()
            .filter(|asset| !asset_is_in_locked_folder(asset, &locked_folders))
            .filter(|asset| {
                global_search
                    || self.matches_sidebar(
                        asset,
                        &duplicate_hashes,
                        &similar_duplicate_ids,
                        &scan_duplicate_hashes,
                        tag_group_tags.as_ref(),
                    )
            })
            .filter(|asset| self.kind_filter.matches(asset))
            .filter(|asset| {
                self.exact_rating
                    .map_or(asset.rating >= self.minimum_rating, |rating| {
                        asset.rating == rating
                    })
            })
            .filter(|asset| match &search_state {
                None => true,
                Some((true, _)) => self.matches_query(asset),
                Some((false, cache)) => {
                    if cache.error.is_some() {
                        return false;
                    }
                    if cache
                        .candidates
                        .as_ref()
                        .is_some_and(|candidates| !candidates.contains(&asset.id))
                    {
                        return false;
                    }
                    let ai_match = |asset: &Asset, key: &str| self.ai_query_match(asset, key);
                    let similar_match =
                        |asset: &Asset, reference: &str| self.similar_asset_match(asset, reference);
                    aerie::search_query::evaluate_query(
                        &cache.expr,
                        asset,
                        &cache.comments,
                        &ai_match,
                        &similar_match,
                    )
                }
            })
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
            SortMode::Newest => assets.sort_by(|a, b| b.imported_at.cmp(&a.imported_at)),
            SortMode::Oldest => assets.sort_by_key(|a| a.imported_at),
            SortMode::Name => assets.sort_by_key(|a| a.name.to_lowercase()),
            SortMode::Size => assets.sort_by(|a, b| b.size_bytes.cmp(&a.size_bytes)),
            SortMode::Rating => assets.sort_by(|a, b| b.rating.cmp(&a.rating)),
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
                for other_index in index + 1..assets.len() {
                    let (other, other_fingerprint) = &assets[other_index];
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
        for index in 0..assets.len() {
            let root = find(&mut parents, index);
            grouped
                .entry(root)
                .or_default()
                .push(assets[index].0.id.clone());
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
        tag_group_tags: Option<&HashSet<String>>,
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
            SidebarSelection::TagGroup(_) => {
                !asset.trashed
                    && tag_group_tags
                        .is_some_and(|tags| tags.iter().any(|tag| asset.tags.contains(tag)))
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
        self.selected_assets.insert(id.clone());
        self.quick_search_open = false;
        self.pending_quick_selection = Some(id);
        cx.notify();
    }

    pub(crate) fn apply_quick_history(
        &mut self,
        query: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.quick_query = query.clone();
        self.quick_search_selected = 0;
        self.quick_search_input
            .update(cx, |input, cx| input.set_value(query, window, cx));
        if let Some(asset) = self.quick_search_results().first().cloned() {
            self.select_quick_result(asset.id, cx);
        } else {
            cx.notify();
        }
    }

    pub(crate) fn on_quick_search_open(
        &mut self,
        _: &QuickSearchOpen,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.quick_search_open = true;
        self.quick_search_selected = 0;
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
            let expected_root = root.clone();
            cx.spawn(async move |this, cx| {
                let result = task.await;
                this.update(cx, |app, cx| {
                    let current_root = app
                        .library_root
                        .read()
                        .ok()
                        .map(|root| root.clone())
                        .unwrap_or_else(|| app.library.as_ref().map(|library| library.root.clone()).unwrap_or_default());
                    if current_root != expected_root {
                        cx.notify();
                        return;
                    }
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

    pub(crate) fn search_cache_for(&self, query: &str) -> Rc<SearchCache> {
        if let Some((cached_query, cache)) = self.search_cache.borrow().as_ref()
            && cached_query == query
        {
            return cache.clone();
        }
        let (expr, error) = match aerie::search_query::parse_query_checked(query) {
            Ok(expr) => (expr, None),
            Err(error) => (aerie::search_query::SearchExpr::Empty, Some(error)),
        };
        let candidates = if error.is_none() {
            self.library
                .as_ref()
                .and_then(|library| library.search_candidates(&expr).ok())
                .flatten()
        } else {
            Some(HashSet::new())
        };
        let comments = self
            .library
            .as_ref()
            .and_then(|library| library.comment_text_map().ok())
            .unwrap_or_default();
        let cache = Rc::new(SearchCache {
            expr,
            candidates,
            comments,
            error,
        });
        *self.search_cache.borrow_mut() = Some((query.to_string(), cache.clone()));
        cache
    }

    pub(crate) fn search_query_error(&self) -> Option<String> {
        let query = self.query.trim();
        if query.is_empty() {
            return None;
        }
        self.search_cache_for(query).error.clone()
    }

    pub(crate) fn similar_asset_match(&self, asset: &Asset, reference_id: &str) -> bool {
        let Some(reference) = self
            .assets
            .iter()
            .find(|candidate| candidate.id == reference_id)
        else {
            return false;
        };
        self.library
            .as_ref()
            .is_some_and(|library| library.assets_are_similar(reference, asset))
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

    pub(crate) fn current_saved_filter(&self, name: String, id: Option<String>) -> SavedFilter {
        SavedFilter {
            id: id.unwrap_or_else(|| uuid::Uuid::new_v4().simple().to_string()),
            name,
            kind_filter: Some(self.kind_filter),
            minimum_rating: Some(self.minimum_rating),
            exact_rating: self.exact_rating,
            selected_color: self.selected_color.clone(),
            color_accuracy: Some(self.color_accuracy),
            shape_filter: Some(self.shape_filter),
            shape_filter_exclude: Some(self.shape_filter_exclude),
            annotation_filter: Some(self.annotation_filter),
            annotation_filter_exclude: Some(self.annotation_filter_exclude),
            font_filter: Some(self.font_filter),
            advanced_filter_exclude: Some(self.advanced_filter_exclude),
            duration_filter: Some(self.duration_filter.clone()),
            size_filter: Some(self.size_filter.clone()),
            bpm_filter: Some(self.bpm_filter.clone()),
            camera_filter: Some(self.camera_filter.clone()),
            selected_cameras: Some(self.selected_cameras.clone()),
            note_filter: Some(self.note_filter.clone()),
            url_filter: Some(self.url_filter.clone()),
            width_filter: Some(self.width_filter.clone()),
            height_filter: Some(self.height_filter.clone()),
            imported_date_filter: Some(self.imported_date_filter.clone()),
            modified_date_filter: Some(self.modified_date_filter.clone()),
            query: Some(self.query.clone()),
            search_all: Some(self.search_all),
        }
    }

    pub(crate) fn save_current_saved_filter(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let name = self
            .saved_filter_name_input
            .read(cx)
            .value()
            .trim()
            .to_string();
        if name.is_empty() {
            self.saved_filter_status = "Enter a filter name".into();
            cx.notify();
            return;
        }
        if name.chars().count() > 80 {
            self.saved_filter_status = "Filter name must be 80 characters or fewer".into();
            cx.notify();
            return;
        }
        let existing_id = self
            .saved_filters
            .iter()
            .find(|filter| filter.name.eq_ignore_ascii_case(&name))
            .map(|filter| filter.id.clone());
        if let Some(id) = existing_id {
            let filter = self.current_saved_filter(name.clone(), Some(id));
            if let Some(existing) = self
                .saved_filters
                .iter_mut()
                .find(|candidate| candidate.id == filter.id)
            {
                *existing = filter;
            }
        } else {
            if self.saved_filters.len() >= 50 {
                self.saved_filter_status = "Saved filter limit reached (50)".into();
                cx.notify();
                return;
            }
            let filter = self.current_saved_filter(name.clone(), None);
            self.saved_filters.push(filter);
        }
        self.saved_filter_name_input
            .update(cx, |input, cx| input.set_value("", window, cx));
        self.saved_filter_status = format!("Saved filter · {name}");
        self.save_preferences();
        cx.notify();
    }

    pub(crate) fn apply_saved_filter(
        &mut self,
        id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(filter) = self
            .saved_filters
            .iter()
            .find(|candidate| candidate.id == id)
            .cloned()
        else {
            return;
        };
        self.kind_filter = filter.kind_filter.unwrap_or(KindFilter::All);
        self.minimum_rating = filter.minimum_rating.unwrap_or(0);
        self.exact_rating = filter.exact_rating;
        self.selected_color = filter.selected_color.clone();
        self.color_accuracy = filter.color_accuracy.unwrap_or(20.0).clamp(5.0, 40.0);
        self.shape_filter = filter.shape_filter.unwrap_or(ShapeFilter::Any);
        self.shape_filter_exclude = filter.shape_filter_exclude.unwrap_or(false);
        self.annotation_filter = filter.annotation_filter.unwrap_or(AnnotationFilter::Any);
        self.annotation_filter_exclude = filter.annotation_filter_exclude.unwrap_or(false);
        self.font_filter = filter.font_filter.unwrap_or(FontFilter::Any);
        self.advanced_filter_exclude = filter.advanced_filter_exclude.unwrap_or(false);
        self.duration_filter = filter.duration_filter.unwrap_or_default();
        self.size_filter = filter.size_filter.unwrap_or_default();
        self.bpm_filter = filter.bpm_filter.unwrap_or_default();
        self.camera_filter = filter.camera_filter.unwrap_or_default();
        self.selected_cameras = filter.selected_cameras.unwrap_or_default();
        self.note_filter = filter.note_filter.unwrap_or_default();
        self.url_filter = filter.url_filter.unwrap_or_default();
        self.width_filter = filter.width_filter.unwrap_or_default();
        self.height_filter = filter.height_filter.unwrap_or_default();
        self.imported_date_filter = filter.imported_date_filter.unwrap_or_default();
        self.modified_date_filter = filter.modified_date_filter.unwrap_or_default();
        self.query = filter.query.unwrap_or_default();
        self.search_all = filter.search_all.unwrap_or(false);
        for (input, value) in [
            (&self.search_input, self.query.clone()),
            (
                &self.color_filter_input,
                self.selected_color.clone().unwrap_or_default(),
            ),
            (&self.duration_filter_input, self.duration_filter.clone()),
            (&self.size_filter_input, self.size_filter.clone()),
            (&self.bpm_filter_input, self.bpm_filter.clone()),
            (&self.camera_filter_input, self.camera_filter.clone()),
            (&self.note_filter_input, self.note_filter.clone()),
            (&self.url_filter_input, self.url_filter.clone()),
            (&self.width_filter_input, self.width_filter.clone()),
            (&self.height_filter_input, self.height_filter.clone()),
            (
                &self.imported_date_filter_input,
                self.imported_date_filter.clone(),
            ),
            (
                &self.modified_date_filter_input,
                self.modified_date_filter.clone(),
            ),
        ] {
            input.update(cx, |input, cx| input.set_value(value, window, cx));
        }
        self.filter_panel_open = false;
        self.saved_filter_status = format!("Applied saved filter · {}", filter.name);
        self.status = format!("Applied saved filter · {}", filter.name);
        self.save_preferences();
        cx.notify();
    }

    pub(crate) fn delete_saved_filter(&mut self, id: &str, cx: &mut Context<Self>) {
        let before = self.saved_filters.len();
        self.saved_filters.retain(|filter| filter.id != id);
        if self.saved_filters.len() != before {
            self.saved_filter_status = "Saved filter removed".into();
            self.save_preferences();
            cx.notify();
        }
    }

    pub(crate) fn selected(&self) -> Option<&Asset> {
        let asset = self
            .selected_asset
            .as_ref()
            .and_then(|id| self.assets.iter().find(|asset| &asset.id == id))?;
        if asset_is_in_locked_folder(asset, &self.locked_folder_names()) {
            return None;
        }
        match self.selection {
            SidebarSelection::Trash => asset.trashed.then_some(asset),
            _ => (!asset.trashed).then_some(asset),
        }
    }

    pub(crate) fn locked_folder_names(&self) -> HashSet<String> {
        let Some(library) = &self.library else {
            return HashSet::new();
        };
        let signature = database_change_signature(&library.root);
        let mut unlocked = self.unlocked_folders.iter().cloned().collect::<Vec<_>>();
        unlocked.sort();
        let mut key = std::collections::hash_map::DefaultHasher::new();
        use std::hash::{Hash as _, Hasher as _};
        signature.hash(&mut key);
        unlocked.hash(&mut key);
        let key = key.finish();
        if let Some((cached_key, cached)) = self.locked_folder_cache.borrow().as_ref()
            && *cached_key == key
        {
            return cached.clone();
        }
        let entries = library.folder_entries().unwrap_or_default();
        let locked_roots = entries
            .iter()
            .filter(|entry| entry.password.is_some())
            .map(|entry| entry.name.clone())
            .collect::<Vec<_>>();
        let locked = entries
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
            .collect::<HashSet<_>>();
        *self.locked_folder_cache.borrow_mut() = Some((key, locked.clone()));
        locked
    }

    pub(crate) fn folder_is_locked(&self, folder: &str) -> bool {
        self.locked_folder_names().contains(folder)
    }

    pub(crate) fn folder_path_locked(&self, folder: &str) -> bool {
        self.locked_folder_names().iter().any(|locked| {
            folder == locked
                || folder
                    .strip_prefix(locked)
                    .is_some_and(|rest| rest.starts_with('/'))
                || locked
                    .strip_prefix(folder)
                    .is_some_and(|rest| rest.starts_with('/'))
        })
    }

    pub(crate) fn open_password_prompt(
        &mut self,
        folder: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let folder = self
            .library
            .as_ref()
            .and_then(|library| library.folder_entries().ok())
            .and_then(|entries| aerie::folder_security::resolve_lock_root(&entries, &folder))
            .unwrap_or(folder);
        self.password_folder = Some(folder);
        self.password_status.clear();
        let handle = self.password_input.read(cx).focus_handle(cx);
        window.focus(&handle, cx);
        cx.notify();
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
                let mut entry = entry;
                match aerie::folder_security::hash_password(&password) {
                    Ok(hashed) => entry.password = Some(hashed),
                    Err(error) => {
                        self.password_status = format!("Protect failed: {error:#}");
                        cx.notify();
                        return;
                    }
                }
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
            aerie::folder_security::verify_password(stored, &current_password)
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
        let valid = entry
            .password
            .as_deref()
            .is_some_and(|stored| aerie::folder_security::verify_password(stored, &current));
        if !valid {
            self.password_status = "Current password is wrong".into();
            cx.notify();
            return;
        }
        let mut entry = entry;
        match aerie::folder_security::hash_password(&new_password) {
            Ok(hashed) => entry.password = Some(hashed),
            Err(error) => {
                self.password_status = format!("Change failed: {error:#}");
                cx.notify();
                return;
            }
        }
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
        let valid = entry
            .password
            .as_deref()
            .is_some_and(|stored| aerie::folder_security::verify_password(stored, &password));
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
                    self.unlocked_folders.remove(&folder);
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
        let entries = self
            .library
            .as_ref()
            .map(|library| library.folder_entries().unwrap_or_default())
            .unwrap_or_default();
        let locked = self.locked_folder_names();
        self.folder_counts_with(&entries, &locked)
    }

    pub(crate) fn folder_counts_with(
        &self,
        folder_entries: &[aerie::model::FolderEntry],
        locked: &HashSet<String>,
    ) -> Vec<(String, usize)> {
        let mut counts = BTreeMap::new();
        for entry in folder_entries {
            counts.entry(entry.name.clone()).or_insert(0);
        }
        for asset in &self.assets {
            if !asset.trashed && !asset_is_in_locked_folder(asset, locked) {
                for folder in &asset.folders {
                    *counts.entry(folder.clone()).or_insert(0) += 1;
                }
            }
        }
        counts.into_iter().collect()
    }

    pub(crate) fn tag_counts(&self) -> Vec<(String, usize)> {
        let entries = self
            .library
            .as_ref()
            .map(|library| library.tag_entries().unwrap_or_default())
            .unwrap_or_default();
        let locked = self.locked_folder_names();
        self.tag_counts_with(&entries, &locked)
    }

    pub(crate) fn tag_counts_with(
        &self,
        tag_entries: &[aerie::model::TagEntry],
        locked: &HashSet<String>,
    ) -> Vec<(String, usize)> {
        let mut counts = BTreeMap::new();
        let mut locked_tags = std::collections::BTreeSet::new();
        let mut visible_tags = std::collections::BTreeSet::new();
        for asset in self.assets.iter().filter(|asset| !asset.trashed) {
            if asset_is_in_locked_folder(asset, locked) {
                locked_tags.extend(asset.tags.iter().cloned());
            } else {
                visible_tags.extend(asset.tags.iter().cloned());
            }
        }
        let hidden_tags = locked_tags
            .difference(&visible_tags)
            .cloned()
            .collect::<std::collections::BTreeSet<_>>();
        for entry in tag_entries {
            counts.entry(entry.name.clone()).or_insert(0);
        }
        for asset in &self.assets {
            if !asset.trashed && !asset_is_in_locked_folder(asset, locked) {
                for tag in &asset.tags {
                    *counts.entry(tag.clone()).or_insert(0) += 1;
                }
            }
        }
        counts.retain(|tag, _| !hidden_tags.contains(tag));
        let mut entries = counts.into_iter().collect::<Vec<_>>();
        entries.sort_by(|left, right| right.1.cmp(&left.1).then_with(|| left.0.cmp(&right.0)));
        entries
    }

    pub(crate) fn palette_counts(&self) -> Vec<(String, usize)> {
        let mut counts = BTreeMap::new();
        let locked = self.locked_folder_names();
        for asset in &self.assets {
            if !asset.trashed
                && !asset_is_in_locked_folder(asset, &locked)
                && let Some(color) = asset.palette.first()
            {
                *counts.entry(color.clone()).or_insert(0) += 1;
            }
        }
        let mut colors: Vec<_> = counts.into_iter().collect();
        colors.sort_by_key(|(_, count)| std::cmp::Reverse(*count));
        colors.truncate(14);
        colors
    }

    pub(crate) fn apply_loaded_preferences(
        &mut self,
        preferences: &Preferences,
        cx: &mut Context<Self>,
    ) {
        let theme = preferences_interface_theme(preferences);
        set_interface_theme(theme);
        apply_component_theme(theme.is_dark(), cx);
        let language = preferences
            .language
            .as_deref()
            .and_then(language_from_name)
            .unwrap_or_else(system_language);
        set_interface_language(language);
        self.sort_mode = preferences.sort_mode.unwrap_or(SortMode::Newest);
        self.kind_filter = preferences.kind_filter.unwrap_or(KindFilter::All);
        self.minimum_rating = preferences.minimum_rating.unwrap_or(0);
        self.exact_rating = preferences.exact_rating;
        self.card_width = preferences.card_width.unwrap_or(176.0);
        self.layout_mode = preferences.layout_mode.unwrap_or(LayoutMode::Waterfall);
        self.show_sidebar = preferences.show_sidebar.unwrap_or(true);
        self.show_inspector = preferences.show_inspector.unwrap_or(true);
        self.show_card_names = preferences.show_card_names.unwrap_or(true);
        self.show_card_metadata = preferences.show_card_metadata.unwrap_or(true);
        self.include_subfolders = preferences.include_subfolders.unwrap_or(true);
        self.show_card_annotations = preferences.show_card_annotations.unwrap_or(true);
        self.show_preview_navigator = preferences.show_preview_navigator.unwrap_or(true);
        self.thumbnail_background = preferences
            .thumbnail_background
            .unwrap_or(ThumbnailBackground::None);
        self.last_folder = preferences.last_folder.clone();
        self.selection = preferences
            .selection
            .clone()
            .unwrap_or(SidebarSelection::All);
        self.filter_panel_open = preferences.filter_panel_open.unwrap_or(false);
        self.shape_filter = preferences.shape_filter.unwrap_or(ShapeFilter::Any);
        self.shape_filter_exclude = preferences.shape_filter_exclude.unwrap_or(false);
        self.annotation_filter = preferences
            .annotation_filter
            .unwrap_or(AnnotationFilter::Any);
        self.font_filter = preferences.font_filter.unwrap_or(FontFilter::Any);
        self.annotation_filter_exclude = preferences.annotation_filter_exclude.unwrap_or(false);
        self.advanced_filter_exclude = preferences.advanced_filter_exclude.unwrap_or(false);
        self.duration_filter = preferences.duration_filter.clone().unwrap_or_default();
        self.size_filter = preferences.size_filter.clone().unwrap_or_default();
        self.bpm_filter = preferences.bpm_filter.clone().unwrap_or_default();
        self.camera_filter = preferences.camera_filter.clone().unwrap_or_default();
        self.selected_cameras = preferences.selected_cameras.clone().unwrap_or_default();
        self.note_filter = preferences.note_filter.clone().unwrap_or_default();
        self.url_filter = preferences.url_filter.clone().unwrap_or_default();
        self.width_filter = preferences.width_filter.clone().unwrap_or_default();
        self.height_filter = preferences.height_filter.clone().unwrap_or_default();
        self.imported_date_filter = preferences.imported_date_filter.clone().unwrap_or_default();
        self.modified_date_filter = preferences.modified_date_filter.clone().unwrap_or_default();
        self.search_all = preferences.search_all.unwrap_or(false);
        self.playback_volume = preferences.playback_volume.unwrap_or(1.0).clamp(0.0, 1.5);
        self.playback_speed = preferences.playback_speed.unwrap_or(1.0).clamp(0.25, 4.0);
        self.video_loop = preferences.video_loop.unwrap_or(false);
        self.selected_color = preferences.selected_color.clone();
        self.color_accuracy = preferences.color_accuracy.unwrap_or(20.0).clamp(5.0, 40.0);
        self.preview_grayscale = preferences.preview_grayscale.unwrap_or(false);
        self.auto_import_enabled = preferences.auto_import_enabled.unwrap_or(false);
        let local_api_enabled = preferences.local_api_enabled.unwrap_or(false);
        self.local_api_enabled = local_api_enabled;
        let _ = api::set_local_api_enabled(local_api_enabled);
        self.cache_budget_mb = preferences.cache_budget_mb.unwrap_or(1024).clamp(64, 8192);
        self.collapsed_folders = preferences
            .collapsed_folders
            .clone()
            .unwrap_or_default()
            .into_iter()
            .collect();
        self.saved_filters = preferences.saved_filters.clone().unwrap_or_default();
        self.recent_tags = preferences.recent_tags.clone().unwrap_or_default();
        self.pending_preferences_sync = Some(preferences.clone());
        self.waterfall_layout_signature.set(0);
    }

    pub(crate) fn reset_transient_library_state(&mut self) {
        self.stop_playback();
        self.preview_open = false;
        self.slideshow_active = false;
        self.slideshow_elapsed_ms = 0;
        self.selected_asset = None;
        self.selected_assets.clear();
        self.unlocked_folders.clear();
        self.password_folder = None;
        self.password_status.clear();
        self.ai_search_results.clear();
        self.ai_search_pending.clear();
        self.ai_search_generation = self.ai_search_generation.wrapping_add(1);
        self.quick_search_open = false;
        self.quick_query.clear();
        self.asset_context_menu = None;
        self.asset_context_menu_section = None;
        self.catalog_context_menu = None;
        self.preview_grayscale_images.borrow_mut().clear();
        self.preview_grayscale_pending.borrow_mut().clear();
        *self.gif_preview_state.borrow_mut() = GifPreviewState::default();
        self.gif_preview_pending.borrow_mut().clear();
        self.animated_probe_cache.borrow_mut().clear();
        *self.text_preview_cache.borrow_mut() = None;
        *self.similar_duplicate_cache.borrow_mut() = None;
        self.scan_duplicate_hash_cache = aerie::model::DuplicateHashCache::default();
        self.card_annotation_counts.borrow_mut().clear();
        *self.locked_folder_cache.borrow_mut() = None;
        self.video_directory = None;
        self.video_frames.clear();
        self.video_preparing = None;
        self.pending_video_seek = None;
        self.video_decode_generation = self.video_decode_generation.wrapping_add(1);
        *self.video_subtitle_cache.borrow_mut() = (None, Rc::new(Vec::new()));
        *self.pdf_preview_state.borrow_mut() = (None, 1, None);
    }

    pub(crate) fn reload_assets_if_changed(&mut self, cx: &mut Context<Self>) {
        let Some(library) = self.library.as_ref() else {
            return;
        };
        let signature = database_change_signature(&library.root);
        let root_changed = self
            .library_root
            .read()
            .ok()
            .is_some_and(|shared_root| *shared_root != library.root);
        if root_changed || signature != self.library_change_signature {
            self.reload_assets(cx);
        }
    }

    pub(crate) fn reload_assets(&mut self, cx: &mut Context<Self>) {
        let shared_root = self.library_root.read().ok().map(|root| root.clone());
        if let Some(shared_root) = shared_root {
            let needs_switch = self
                .library
                .as_ref()
                .is_none_or(|library| library.root != *shared_root);
            if needs_switch {
                self.reset_transient_library_state();
                match Library::open(shared_root.clone()) {
                    Ok(library) => {
                        self.library_error = None;
                        let preferences = load_preferences(&library.root);
                        self.apply_loaded_preferences(&preferences, cx);
                        let operation_history = load_operation_history(&library.root);
                        self.quick_history = load_quick_history(&library.root);
                        self.operation_undo = operation_history.undo;
                        self.operation_redo = operation_history.redo;
                        self.library = Some(library);
                    }
                    Err(error) => {
                        self.library_error = Some(format!("{error:#}"));
                        self.status = format!("Library open failed: {error:#}");
                        cx.notify();
                        return;
                    }
                }
            }
        }
        if let Some(library) = &self.library {
            match library.assets() {
                Ok(assets) => {
                    let count_changed = assets.len() != self.assets.len();
                    self.assets = assets;
                    self.smart_folders = library.smart_folders().unwrap_or_default();
                    let locked_folders = self.locked_folder_names();
                    let visible_count = self
                        .assets
                        .iter()
                        .filter(|asset| {
                            !asset.trashed && !asset_is_in_locked_folder(asset, &locked_folders)
                        })
                        .count();
                    let existing: HashSet<String> = self
                        .assets
                        .iter()
                        .filter(|asset| !asset_is_in_locked_folder(asset, &locked_folders))
                        .map(|asset| asset.id.clone())
                        .collect();
                    self.selected_assets.retain(|id| existing.contains(id));
                    if self
                        .selected_asset
                        .as_ref()
                        .is_some_and(|id| !existing.contains(id))
                    {
                        self.selected_asset = None;
                        if self.preview_open {
                            self.preview_open = false;
                            self.slideshow_active = false;
                        }
                    }
                    if count_changed {
                        self.status = format!(
                            "{} · {} {}",
                            tr("Library updated"),
                            visible_count,
                            tr("assets")
                        );
                    }
                }
                Err(error) => self.status = format!("Could not reload library: {error:#}"),
            }
        }
        self.sanitize_loaded_selection();
        *self.search_cache.borrow_mut() = None;
        self.library_change_signature = self
            .library
            .as_ref()
            .map(|library| database_change_signature(&library.root))
            .unwrap_or(0);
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
