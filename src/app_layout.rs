use crate::app_library_state::asset_is_in_locked_folder;
use crate::*;
use gpui_base::FocusTrapElement;

const ICON_GRID: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" width="18" height="18" viewBox="0 0 18 18" fill="none" stroke="black" stroke-width="1.4" stroke-linejoin="round"><rect x="2" y="2" width="5.5" height="5.5" rx="1"/><rect x="10.5" y="2" width="5.5" height="5.5" rx="1"/><rect x="2" y="10.5" width="5.5" height="5.5" rx="1"/><rect x="10.5" y="10.5" width="5.5" height="5.5" rx="1"/></svg>"#;
const ICON_FOLDER: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" width="18" height="18" viewBox="0 0 18 18" fill="none" stroke="black" stroke-width="1.4" stroke-linejoin="round"><path d="M2 4.5h5l1.5 2H16v7.5H2z"/></svg>"#;
const ICON_TAG: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" width="18" height="18" viewBox="0 0 18 18" fill="none" stroke="black" stroke-width="1.4" stroke-linejoin="round"><path d="M2.5 3h5.8l7.2 7.2-5.3 5.3L3 8.3z"/><circle cx="6" cy="6.5" r="1"/></svg>"#;
const ICON_RANDOM: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" width="18" height="18" viewBox="0 0 18 18" fill="none" stroke="black" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round"><path d="M2 5h3l8 8h3"/><path d="m13.5 10.5 2.5 2.5-2.5 2.5"/><path d="M2 13h3l2-2"/><path d="m13.5 2.5 2.5 2.5-2.5 2.5"/><path d="M11 7l2-2h3"/></svg>"#;
const ICON_TRASH: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" width="18" height="18" viewBox="0 0 18 18" fill="none" stroke="black" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round"><path d="M3 5h12"/><path d="M7 5V3h4v2"/><path d="M5 5l.7 10h6.6L13 5"/><path d="M8 8v4M10 8v4"/></svg>"#;

const ICON_MENU: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" width="18" height="18" viewBox="0 0 18 18" fill="none" stroke="black" stroke-width="1.5" stroke-linecap="round"><path d="M3 5h12M3 9h12M3 13h12"/></svg>"#;

fn fold_hash(value: &str) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    value.hash(&mut hasher);
    hasher.finish()
}

fn compact_nav_icon(selection: &SidebarSelection) -> &'static [u8] {
    match selection {
        SidebarSelection::All => ICON_GRID,
        SidebarSelection::Unfiled => ICON_FOLDER,
        SidebarSelection::Untagged => ICON_TAG,
        SidebarSelection::Random => ICON_RANDOM,
        SidebarSelection::Trash => ICON_TRASH,
        _ => ICON_GRID,
    }
}

fn localized_catalog_name(name: &str) -> String {
    if interface_language().name() != "RU" {
        return name.to_string();
    }
    match name {
        "Added this week" => "На этой неделе".into(),
        "Five stars" => "Пять звёзд".into(),
        "Duplicates" => "Дубликаты".into(),
        _ => name.to_string(),
    }
}

struct TextTooltip(&'static str);

impl Render for TextTooltip {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .min_w(px(72.0))
            .px_2()
            .py_1()
            .rounded_md()
            .bg(rgb(th(0xffffff, 0x2b2e35)))
            .border_1()
            .border_color(rgb(th(0xdde0e6, 0x454b55)))
            .text_xs()
            .whitespace_nowrap()
            .text_color(rgb(th(0x24272e, 0xe8eaf0)))
            .child(self.0)
    }
}

fn compact_nav_full_label(selection: &SidebarSelection) -> &'static str {
    match selection {
        SidebarSelection::All => tr("All"),
        SidebarSelection::Unfiled => tr("Unfiled"),
        SidebarSelection::Untagged => tr("Untagged"),
        SidebarSelection::Random => tr("Random"),
        SidebarSelection::Trash => tr("Trash"),
        _ => tr("Library"),
    }
}

impl Aerie {
    pub(crate) fn nav_row(
        &self,
        id: &'static str,
        label: impl Into<SharedString>,
        count: usize,
        selection: SidebarSelection,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let selected = self.selection == selection;
        let label = label.into();
        let click_selection = selection.clone();
        let key_selection = selection.clone();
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
                rgb(th(0xe9eaee, 0x2d3038))
            } else {
                rgb(th(0xf7f7f8, 0x202329))
            })
            .hover(|this| {
                this.bg(if selected {
                    rgb(th(0xe9eaee, 0x2d3038))
                } else {
                    rgb(th(0xf0f1f4, 0x2b2e35))
                })
            })
            .text_color(if selected {
                rgb(th(0x20242c, 0xeef1f5))
            } else {
                rgb(th(0x3d4149, 0xc9ced7))
            })
            .role(Role::Button)
            .aria_label(format!("{label} · {count}"))
            .aria_selected(selected)
            .focus(|row| row.bg(rgb(th(0xdfe7f5, 0x2b3d59))))
            .tab_index(0)
            .on_click(cx.listener(move |this, _, window, cx| {
                this.selection = click_selection.clone();
                this.selected_color = None;
                this.preview_open = false;
                if this.compact_navigation_open {
                    this.compact_navigation_open = false;
                    this.focus_handle.focus(window, cx);
                }
                this.save_preferences();
                cx.notify();
            }))
            .on_key_down(
                cx.listener(move |this, event: &gpui::KeyDownEvent, window, cx| {
                    if !matches!(event.keystroke.key.as_str(), "enter" | "space") {
                        return;
                    }
                    this.selection = key_selection.clone();
                    this.selected_color = None;
                    this.preview_open = false;
                    if this.compact_navigation_open {
                        this.compact_navigation_open = false;
                        this.focus_handle.focus(window, cx);
                    }
                    this.save_preferences();
                    cx.notify();
                }),
            )
            .child(div().text_sm().text_ellipsis().child(label))
            .child(
                div()
                    .text_xs()
                    .text_color(rgb(th(0x626873, 0xa6adb8)))
                    .child(count.to_string()),
            )
            .into_any_element()
    }

    pub(crate) fn compact_nav_row(
        &self,
        id: &'static str,
        label: &'static str,
        count: usize,
        selection: SidebarSelection,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let selected = self.selection == selection;
        let icon = compact_nav_icon(&selection);
        let click_selection = selection.clone();
        let tooltip_selection = selection.clone();
        let key_selection = selection.clone();
        v_flex()
            .id(id)
            .w_full()
            .h(px(48.0))
            .rounded_md()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .bg(if selected {
                rgb(th(0xe9eaee, 0x2d3038))
            } else {
                rgb(th(0xf7f7f8, 0x202329))
            })
            .hover(|row| {
                row.bg(if selected {
                    rgb(th(0xe9eaee, 0x2d3038))
                } else {
                    rgb(th(0xf0f1f4, 0x2b2e35))
                })
            })
            .text_color(if selected {
                rgb(th(0x20242c, 0xeef1f5))
            } else {
                rgb(th(0x3d4149, 0xc9ced7))
            })
            .role(Role::Button)
            .aria_label(format!("{label} · {count}"))
            .aria_selected(selected)
            .focus(|row| row.bg(rgb(th(0xdfe7f5, 0x2b3d59))))
            .tab_index(0)
            .on_click(cx.listener(move |this, _, _, cx| {
                this.selection = click_selection.clone();
                this.selected_color = None;
                this.preview_open = false;
                this.save_preferences();
                cx.notify();
            }))
            .on_key_down(cx.listener(move |this, event: &gpui::KeyDownEvent, _, cx| {
                if !matches!(event.keystroke.key.as_str(), "enter" | "space") {
                    return;
                }
                this.selection = key_selection.clone();
                this.selected_color = None;
                this.preview_open = false;
                this.save_preferences();
                cx.notify();
            }))
            .tooltip(move |_, cx| {
                cx.new(|_| TextTooltip(compact_nav_full_label(&tooltip_selection)))
                    .into()
            })
            .child(svg().data(icon).size(px(16.0)).text_color(if selected {
                rgb(th(0x252932, 0xf0f3f7))
            } else {
                rgb(th(0x565c66, 0xc8ced7))
            }))
            .child(div().text_size(px(12.0)).child(label))
            .child(
                div()
                    .text_color(rgb(th(0x626873, 0xa7afbb)))
                    .text_size(px(12.0))
                    .child(count.to_string()),
            )
            .into_any_element()
    }

    pub(crate) fn compact_sidebar(&self, cx: &mut Context<Self>) -> AnyElement {
        let locked_folders = self.locked_folder_names();
        let visible_assets = self
            .assets
            .iter()
            .filter(|asset| !asset_is_in_locked_folder(asset, &locked_folders));
        let total = visible_assets
            .clone()
            .filter(|asset| !asset.trashed)
            .count();
        let unfiled = visible_assets
            .clone()
            .filter(|asset| !asset.trashed && asset.folders.is_empty())
            .count();
        let untagged = visible_assets
            .clone()
            .filter(|asset| !asset.trashed && asset.tags.is_empty())
            .count();
        let trash = visible_assets.filter(|asset| asset.trashed).count();
        let russian = interface_language().name() == "RU";
        let labels = if russian {
            ("Все", "Б/п", "Б/т", "Слч", "Кор")
        } else {
            ("All", "Unf", "Unt", "Rnd", "Tr")
        };
        v_flex()
            .w(px(60.0))
            .h_full()
            .flex_shrink_0()
            .bg(rgb(th(0xf7f7f8, 0x202329)))
            .border_r_1()
            .border_color(rgb(th(0xe3e4e8, 0x343842)))
            .px_1()
            .py_2()
            .gap_1()
            .child(
                div()
                    .size(px(34.0))
                    .rounded_lg()
                    .bg(rgb(0x2f68dd))
                    .text_color(rgb(0xffffff))
                    .font_weight(FontWeight::BOLD)
                    .flex()
                    .items_center()
                    .justify_center()
                    .child("A"),
            )
            .child(
                v_flex()
                    .id("compact-open-navigation")
                    .w_full()
                    .h(px(38.0))
                    .rounded_md()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .text_color(rgb(th(0x565c66, 0xc8ced7)))
                    .hover(|row| row.bg(rgb(th(0xf0f1f4, 0x2b2e35))))
                    .role(Role::Button)
                    .aria_label(tr("Library navigation"))
                    .focus(|row| row.bg(rgb(th(0xdfe7f5, 0x2b3d59))))
                    .tab_index(0)
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.compact_navigation_open = true;
                        cx.on_next_frame(window, |this: &mut Self, window, cx| {
                            this.compact_navigation_focus.focus(window, cx);
                        });
                        cx.notify();
                    }))
                    .on_key_down(cx.listener(|this, event: &gpui::KeyDownEvent, window, cx| {
                        if matches!(event.keystroke.key.as_str(), "enter" | "space") {
                            this.compact_navigation_open = true;
                            cx.on_next_frame(window, |this: &mut Self, window, cx| {
                                this.compact_navigation_focus.focus(window, cx);
                            });
                            cx.notify();
                        }
                    }))
                    .child(svg().data(ICON_MENU).size(px(16.0)))
                    .child(div().text_size(px(12.0)).child(tr("Menu"))),
            )
            .child(self.compact_nav_row(
                "compact-nav-all",
                labels.0,
                total,
                SidebarSelection::All,
                cx,
            ))
            .child(self.compact_nav_row(
                "compact-nav-unfiled",
                labels.1,
                unfiled,
                SidebarSelection::Unfiled,
                cx,
            ))
            .child(self.compact_nav_row(
                "compact-nav-untagged",
                labels.2,
                untagged,
                SidebarSelection::Untagged,
                cx,
            ))
            .child(self.compact_nav_row(
                "compact-nav-random",
                labels.3,
                total,
                SidebarSelection::Random,
                cx,
            ))
            .child(self.compact_nav_row(
                "compact-nav-trash",
                labels.4,
                trash,
                SidebarSelection::Trash,
                cx,
            ))
            .into_any_element()
    }

    pub(crate) fn sidebar(&self, cx: &mut Context<Self>) -> AnyElement {
        self.sidebar_impl(false, cx)
    }

    pub(crate) fn overlay_sidebar(&self, cx: &mut Context<Self>) -> AnyElement {
        self.sidebar_impl(true, cx)
    }

    fn sidebar_impl(&self, overlay: bool, cx: &mut Context<Self>) -> AnyElement {
        let locked_folders = self.locked_folder_names();
        let visible_assets = self
            .assets
            .iter()
            .filter(|asset| !asset_is_in_locked_folder(asset, &locked_folders))
            .collect::<Vec<_>>();
        let total = visible_assets.iter().filter(|asset| !asset.trashed).count();
        let unfiled = visible_assets
            .iter()
            .filter(|asset| !asset.trashed && asset.folders.is_empty())
            .count();
        let untagged = visible_assets
            .iter()
            .filter(|asset| !asset.trashed && asset.tags.is_empty())
            .count();
        let trash = visible_assets.iter().filter(|asset| asset.trashed).count();
        let duplicate_hashes = self.duplicate_hashes();
        let smart_rows: Vec<_> = self
            .smart_folders
            .iter()
            .map(|folder| {
                let count = visible_assets
                    .iter()
                    .filter(|asset| {
                        !asset.trashed
                            && folder.matches_in_catalog(
                                asset,
                                &duplicate_hashes,
                                &self.smart_folders,
                            )
                    })
                    .count();
                (
                    folder.id.clone(),
                    localized_catalog_name(&folder.name),
                    count,
                )
            })
            .collect();
        let folder_entries = self
            .library
            .as_ref()
            .and_then(|library| library.folder_entries().ok())
            .unwrap_or_default();
        let tag_entries = self
            .library
            .as_ref()
            .and_then(|library| library.tag_entries().ok())
            .unwrap_or_default();
        let folders = self.folder_counts_with(&folder_entries, &locked_folders);
        let folder_tree = folders.clone();
        let tags = self.tag_counts_with(&tag_entries, &locked_folders);
        let starred_tags: HashSet<String> = tag_entries
            .iter()
            .filter(|entry| entry.starred)
            .map(|entry| entry.name.clone())
            .collect();
        let tag_groups = self
            .library
            .as_ref()
            .and_then(|library| library.tag_groups().ok())
            .unwrap_or_default();
        let quick_rows: Vec<(String, usize, SidebarSelection, Option<PathBuf>)> = self
            .library
            .as_ref()
            .and_then(|library| library.quick_access().ok())
            .unwrap_or_default()
            .into_iter()
            .filter_map(|item| {
                match item.kind.as_str() {
                    "folder" => {
                        folder_entries
                            .iter()
                            .find(|entry| entry.id == item.id)
                            .map(|entry| {
                                let count = folders
                                    .iter()
                                    .find(|(folder, _)| folder == &entry.name)
                                    .map(|(_, count)| *count)
                                    .unwrap_or(0);
                                (
                                    entry.name.clone(),
                                    count,
                                    SidebarSelection::Folder(entry.name.clone()),
                                    self.folder_cover_path_with(
                                        &entry.name,
                                        &folder_entries,
                                        &locked_folders,
                                    ),
                                )
                            })
                    }
                    "smartFolder" => smart_rows.iter().find(|(id, _, _)| id == &item.id).map(
                        |(_, name, count)| {
                            (
                                name.clone(),
                                *count,
                                SidebarSelection::SmartFolder(item.id.clone()),
                                None,
                            )
                        },
                    ),
                    _ => None,
                }
                .map(|row| (row.0, row.1, row.2, row.3))
            })
            .collect();
        let library_icon = self
            .library
            .as_ref()
            .map(|library| library.root.join("icon.png"))
            .filter(|path| path.exists());

        v_flex()
            .id("sidebar-scroll")
            .w(px(240.0))
            .when(!overlay, |this| {
                this.h_full().min_h(px(0.0)).overflow_y_scroll()
            })
            .flex_shrink_0()
            .bg(rgb(th(0xf7f7f8, 0x202329)))
            .border_r_1()
            .border_color(rgb(th(0xe3e4e8, 0x343842)))
            .px_3()
            .py_3()
            .gap_3()
            .child(
                h_flex()
                    .items_center()
                    .gap_3()
                    .children(library_icon.map(|path| {
                        div()
                            .size(px(30.0))
                            .rounded_lg()
                            .overflow_hidden()
                            .bg(rgb(th(0xe8eaf0, 0x2e323a)))
                            .child(img(path).object_fit(ObjectFit::Cover).size_full())
                            .into_any_element()
                    }))
                    .child(
                        v_flex()
                            .gap(px(2.0))
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(rgb(th(0x191b20, 0xe8eaf0)))
                                    .child(tr("Aerie")),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(rgb(th(0x626873, 0x9aa1ad)))
                                    .child(tr("Reference library")),
                            ),
                    ),
            )
            .child(
                v_flex()
                    .gap(px(2.0))
                    .child(section_label(tr("Library")))
                    .child(self.nav_row("nav-all", tr("All"), total, SidebarSelection::All, cx))
                    .child(self.nav_row(
                        "nav-unfiled",
                        tr("Unfiled"),
                        unfiled,
                        SidebarSelection::Unfiled,
                        cx,
                    ))
                    .child(self.nav_row(
                        "nav-untagged",
                        tr("Untagged"),
                        untagged,
                        SidebarSelection::Untagged,
                        cx,
                    ))
                    .child(self.nav_row(
                        "nav-random",
                        tr("Random"),
                        total,
                        SidebarSelection::Random,
                        cx,
                    ))
                    .child(self.nav_row(
                        "nav-trash",
                        tr("Trash"),
                        trash,
                        SidebarSelection::Trash,
                        cx,
                    ))
                    .child(
                        Button::new("toggle-library-actions")
                            .ghost()
                            .xsmall()
                            .label(if self.library_actions_open {
                                format!("{} ▾", tr("Library tools"))
                            } else {
                                format!("{} ▸", tr("Library tools"))
                            })
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.library_actions_open = !this.library_actions_open;
                                cx.notify();
                            })),
                    )
                    .when(self.library_actions_open, |parent| {
                        parent
                            .child(
                                Button::new("switch-library")
                                    .ghost()
                                    .xsmall()
                                    .label(tr("Open library…"))
                                    .on_click(
                                        cx.listener(|this, _, _, cx| this.switch_library(cx)),
                                    ),
                            )
                            .child(
                                Button::new("backup-library")
                                    .ghost()
                                    .xsmall()
                                    .label(tr("Backup library…"))
                                    .on_click(
                                        cx.listener(|this, _, _, cx| this.backup_library(cx)),
                                    ),
                            )
                            .child(
                                Button::new("restore-library")
                                    .ghost()
                                    .xsmall()
                                    .label(if self.pending_restore.is_some() {
                                        tr("Confirm destructive restore")
                                    } else {
                                        tr("Restore backup…")
                                    })
                                    .on_click(
                                        cx.listener(|this, _, _, cx| this.restore_library(cx)),
                                    ),
                            )
                            .child(
                                Button::new("scan-duplicates-all")
                                    .ghost()
                                    .xsmall()
                                    .label(tr("Find duplicates: all"))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.open_duplicate_scan(DuplicateScanScope::All, cx)
                                    })),
                            )
                            .child(
                                Button::new("scan-duplicates-current")
                                    .ghost()
                                    .xsmall()
                                    .label(tr("Find duplicates: current list"))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.open_duplicate_scan(
                                            DuplicateScanScope::CurrentList,
                                            cx,
                                        )
                                    })),
                            )
                            .child(
                                Button::new("scan-duplicates-selected")
                                    .ghost()
                                    .xsmall()
                                    .label(tr("Find duplicates: selected"))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.open_duplicate_scan(DuplicateScanScope::Selected, cx)
                                    })),
                            )
                            .child(
                                Button::new("set-library-icon")
                                    .ghost()
                                    .xsmall()
                                    .label(tr("Set library icon…"))
                                    .on_click(
                                        cx.listener(|this, _, _, cx| this.set_library_icon(cx)),
                                    ),
                            )
                            .child(
                                Button::new("toggle-auto-import")
                                    .ghost()
                                    .xsmall()
                                    .label(if self.auto_import_enabled {
                                        tr("Auto-import: On")
                                    } else {
                                        tr("Auto-import: Off")
                                    })
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.toggle_auto_import(cx);
                                    })),
                            )
                            .child(
                                Button::new("open-auto-import")
                                    .ghost()
                                    .xsmall()
                                    .label(tr("Auto-import folder…"))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        if let Some(library) = this.library.as_ref() {
                                            let directory = auto_import_dir(&library.root);
                                            let _ = std::fs::create_dir_all(&directory);
                                            cx.open_with_system(&directory);
                                            this.status = format!(
                                                "Drop files into auto-import folder · {}",
                                                directory.display()
                                            );
                                            cx.notify();
                                        }
                                    })),
                            )
                            .child(
                                Button::new("edit-shortcuts")
                                    .ghost()
                                    .xsmall()
                                    .label(tr("Keyboard shortcuts…"))
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.open_shortcut_editor(window, cx)
                                    })),
                            )
                            .child(
                                Button::new("toggle-local-api")
                                    .ghost()
                                    .xsmall()
                                    .label(if self.local_api_enabled {
                                        tr("Local API: On")
                                    } else {
                                        tr("Local API: Off")
                                    })
                                    .on_click(
                                        cx.listener(|this, _, _, cx| this.toggle_local_api(cx)),
                                    ),
                            )
                            .child(
                                Button::new("cycle-cache-budget")
                                    .ghost()
                                    .xsmall()
                                    .label(format!(
                                        "{}: {} MiB",
                                        tr("Cache budget"),
                                        self.cache_budget_mb
                                    ))
                                    .on_click(
                                        cx.listener(|this, _, _, cx| this.cycle_cache_budget(cx)),
                                    ),
                            )
                            .child(
                                Button::new("cycle-interface-language")
                                    .ghost()
                                    .xsmall()
                                    .label(format!(
                                        "{}: {}",
                                        tr("Language"),
                                        interface_language().name()
                                    ))
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        set_interface_language(interface_language().next());
                                        this.refresh_localized_placeholders(window, cx);
                                        this.save_preferences();
                                        cx.notify();
                                    })),
                            )
                            .child(
                                Button::new("enable-ai-model-download")
                                    .ghost()
                                    .xsmall()
                                    .label(if aerie::neural::neural_cache_ready() {
                                        tr("AI model: Cached")
                                    } else if aerie::neural::neural_download_consent() {
                                        tr("AI model: Download enabled")
                                    } else {
                                        tr("Enable AI model download…")
                                    })
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.enable_ai_model_download(cx)
                                    })),
                            )
                            .child(
                                Button::new("copy-api-pairing-code")
                                    .ghost()
                                    .xsmall()
                                    .label(tr("Copy API pairing code"))
                                    .on_click(
                                        cx.listener(|this, _, _, cx| {
                                            this.copy_api_pairing_code(cx)
                                        }),
                                    ),
                            )
                            .child(
                                Button::new("open-dependencies")
                                    .ghost()
                                    .xsmall()
                                    .label(tr("Dependencies…"))
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.library_actions_open = false;
                                        this.dependencies_open = true;
                                        this.modal_focus.focus(window, cx);
                                        cx.notify();
                                    })),
                            )
                            .child(
                                Button::new("open-plugins")
                                    .ghost()
                                    .xsmall()
                                    .label(tr("Plugins…"))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        if let Some(port) = this.api_port {
                                            cx.open_url(&format!(
                                                "http://localhost:{port}/plugins/"
                                            ));
                                        } else {
                                            this.status =
                                                "Plugin host unavailable · API is not running"
                                                    .into();
                                        }
                                    })),
                            )
                    })
                    .children(
                        if matches!(
                            self.selection,
                            SidebarSelection::Folder(_) | SidebarSelection::SmartFolder(_)
                        ) {
                            vec![
                                Button::new("toggle-quick-access")
                                    .ghost()
                                    .xsmall()
                                    .label(tr("Toggle quick access"))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.toggle_quick_access_selection(cx)
                                    }))
                                    .into_any_element(),
                            ]
                        } else {
                            Vec::new()
                        },
                    ),
            )
            .children(if quick_rows.is_empty() {
                Vec::new()
            } else {
                vec![
                    v_flex()
                        .gap(px(2.0))
                        .child(section_label(tr("Quick access")))
                        .children(quick_rows.into_iter().enumerate().map(
                            |(index, (label, count, selection, cover))| {
                                self.nav_row_dynamic(
                                    SharedString::from(format!("quick-row-{index}")),
                                    &label,
                                    count,
                                    selection,
                                    0,
                                    cover,
                                    None,
                                    cx,
                                )
                            },
                        ))
                        .into_any_element(),
                ]
            })
            .child(
                v_flex()
                    .gap(px(2.0))
                    .child(section_label(tr("Smart folders")))
                    .children(smart_rows.into_iter().enumerate().map(
                        |(index, (id, name, count))| {
                            self.nav_row_dynamic(
                                SharedString::from(format!("smart-row-{index}")),
                                &name,
                                count,
                                SidebarSelection::SmartFolder(id),
                                0,
                                None,
                                None,
                                cx,
                            )
                        },
                    ))
                    .child(
                        Button::new("new-smart-folder")
                            .outline()
                            .xsmall()
                            .label(if self.smart_builder_open {
                                tr("Close builder")
                            } else {
                                tr("New smart folder")
                            })
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.smart_builder_open = !this.smart_builder_open;
                                if this.smart_builder_open {
                                    this.modal_focus.focus(window, cx);
                                }
                                cx.notify();
                            })),
                    )
                    .children(
                        if matches!(self.selection, SidebarSelection::SmartFolder(_)) {
                            vec![
                                Button::new("edit-smart-folder")
                                    .ghost()
                                    .xsmall()
                                    .label(tr("Edit selected smart folder"))
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.edit_selected_smart_folder(window, cx)
                                    }))
                                    .into_any_element(),
                                Button::new("delete-smart-folder")
                                    .danger()
                                    .xsmall()
                                    .label(tr("Delete smart folder"))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.delete_selected_smart_folder(cx)
                                    }))
                                    .into_any_element(),
                            ]
                        } else {
                            Vec::new()
                        },
                    ),
            )
            .child(
                v_flex()
                    .gap(px(6.0))
                    .child(
                        h_flex()
                            .items_center()
                            .justify_between()
                            .child(section_label(tr("Folders")))
                            .child(
                                Button::new("toggle-folder-creator")
                                    .ghost()
                                    .xsmall()
                                    .label("+")
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.folder_creator_open = !this.folder_creator_open;
                                        cx.notify();
                                    })),
                            ),
                    )
                    .children(if self.folder_creator_open {
                        vec![
                            h_flex()
                                .gap_1()
                                .child(Input::new(&self.new_folder_input).small())
                                .child(
                                    Button::new("create-folder-entry")
                                        .outline()
                                        .xsmall()
                                        .label(tr("Add"))
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.create_folder_entry(window, cx)
                                        })),
                                )
                                .into_any_element(),
                        ]
                    } else {
                        Vec::new()
                    })
                    .children(if let SidebarSelection::Folder(folder) = &self.selection {
                        vec![
                            Button::new("protect-folder")
                                .ghost()
                                .xsmall()
                                .label(tr("Protect / unlock selected folder"))
                                .on_click(cx.listener({
                                    let folder = folder.clone();
                                    move |this, _, window, cx| {
                                        this.open_password_prompt(folder.clone(), window, cx);
                                    }
                                }))
                                .into_any_element(),
                            Button::new("move-folder-up")
                                .ghost()
                                .xsmall()
                                .label(tr("Move up"))
                                .on_click(
                                    cx.listener(|this, _, _, cx| this.move_selected_folder(-1, cx)),
                                )
                                .into_any_element(),
                            Button::new("move-folder-down")
                                .ghost()
                                .xsmall()
                                .label(tr("Move down"))
                                .on_click(
                                    cx.listener(|this, _, _, cx| this.move_selected_folder(1, cx)),
                                )
                                .into_any_element(),
                            Button::new("rename-selected-folder")
                                .ghost()
                                .xsmall()
                                .label(tr("Rename from input"))
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.rename_selected_folder(window, cx)
                                }))
                                .into_any_element(),
                            Button::new("move-folder-into-input")
                                .ghost()
                                .xsmall()
                                .label(tr("Move into input"))
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.move_selected_folder_into_input(window, cx)
                                }))
                                .into_any_element(),
                            Button::new("merge-selected-folder")
                                .ghost()
                                .xsmall()
                                .label(tr("Merge into input"))
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.merge_selected_folder(window, cx)
                                }))
                                .into_any_element(),
                            Button::new("delete-selected-folder")
                                .danger()
                                .xsmall()
                                .label(tr("Delete folder"))
                                .on_click(
                                    cx.listener(|this, _, _, cx| this.delete_selected_folder(cx)),
                                )
                                .into_any_element(),
                        ]
                    } else {
                        Vec::new()
                    })
                    .child(
                        v_flex().id("folder-list").gap(px(2.0)).children(
                            folders
                                .into_iter()
                                .enumerate()
                                .filter(|(_, (folder, _))| {
                                    !self.collapsed_folders.iter().any(|collapsed| {
                                        folder.starts_with(&format!("{collapsed}/"))
                                    })
                                })
                                .map(|(index, (folder, count))| {
                                    let row_id = SharedString::from(format!("folder-row-{index}"));
                                    let depth = folder.matches('/').count();
                                    let base_label = folder.rsplit('/').next().unwrap_or(&folder);
                                    let label = if locked_folders.contains(&folder) {
                                        format!("{base_label} [locked]")
                                    } else {
                                        base_label.to_string()
                                    };
                                    let has_children = folder_tree.iter().any(|(candidate, _)| {
                                        candidate.starts_with(&format!("{folder}/"))
                                    });
                                    let collapsed = self.collapsed_folders.contains(&folder);
                                    let row = self.nav_row_dynamic(
                                        row_id,
                                        &label,
                                        count,
                                        SidebarSelection::Folder(folder.clone()),
                                        depth,
                                        self.folder_cover_path_with(
                                            &folder,
                                            &folder_entries,
                                            &locked_folders,
                                        ),
                                        None,
                                        cx,
                                    );
                                    if !has_children {
                                        return row;
                                    }
                                    let toggle_folder = folder.clone();
                                    let toggle_collapsed = collapsed;
                                    h_flex()
                                        .w_full()
                                        .items_center()
                                        .gap_0()
                                        .child(
                                            Button::new(SharedString::from(format!(
                                                "folder-collapse-{}",
                                                fold_hash(&folder)
                                            )))
                                            .ghost()
                                            .xsmall()
                                            .label(if collapsed { ">" } else { "v" })
                                            .accessibility_label(if collapsed {
                                                format!("Expand folder {base_label}")
                                            } else {
                                                format!("Collapse folder {base_label}")
                                            })
                                            .aria_expanded(!collapsed)
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                if toggle_collapsed {
                                                    this.collapsed_folders.remove(&toggle_folder);
                                                } else {
                                                    this.collapsed_folders
                                                        .insert(toggle_folder.clone());
                                                }
                                                this.save_preferences();
                                                cx.notify();
                                            })),
                                        )
                                        .child(div().flex_1().min_w_0().child(row))
                                        .into_any_element()
                                }),
                        ),
                    )
                    .child(
                        h_flex()
                            .items_center()
                            .justify_between()
                            .child(section_label(tr("Tags")))
                            .child(
                                Button::new("toggle-tag-creator")
                                    .ghost()
                                    .xsmall()
                                    .label("+")
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.tag_creator_open = !this.tag_creator_open;
                                        cx.notify();
                                    })),
                            ),
                    )
                    .children(if self.tag_creator_open {
                        vec![
                            h_flex()
                                .gap_1()
                                .child(Input::new(&self.new_tag_input).small())
                                .child(
                                    Button::new("create-tag-entry")
                                        .outline()
                                        .xsmall()
                                        .label(tr("Add"))
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.create_tag_entry(window, cx)
                                        })),
                                )
                                .into_any_element(),
                        ]
                    } else {
                        Vec::new()
                    })
                    .child(
                        h_flex()
                            .gap_1()
                            .child(
                                Button::new("toggle-tag-groups")
                                    .ghost()
                                    .xsmall()
                                    .label(if self.tag_groups_open {
                                        tr("Hide groups")
                                    } else {
                                        tr("Tag groups")
                                    })
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.tag_groups_open = !this.tag_groups_open;
                                        cx.notify();
                                    })),
                            )
                            .children(if matches!(self.selection, SidebarSelection::TagGroup(_)) {
                                vec![
                                    Button::new("move-tag-group-up")
                                        .ghost()
                                        .xsmall()
                                        .label(tr("Up"))
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.move_selected_tag_group(-1, cx)
                                        }))
                                        .into_any_element(),
                                    Button::new("move-tag-group-down")
                                        .ghost()
                                        .xsmall()
                                        .label(tr("Down"))
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.move_selected_tag_group(1, cx)
                                        }))
                                        .into_any_element(),
                                    Button::new("remove-tag-group")
                                        .ghost()
                                        .xsmall()
                                        .label(tr("Remove group"))
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.remove_selected_tag_group(cx)
                                        }))
                                        .into_any_element(),
                                ]
                            } else {
                                Vec::new()
                            })
                            .children(if matches!(self.selection, SidebarSelection::Tag(_)) {
                                vec![
                                    Button::new("move-tag-up")
                                        .ghost()
                                        .xsmall()
                                        .label(tr("Up"))
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.move_selected_tag(-1, cx)
                                        }))
                                        .into_any_element(),
                                    Button::new("move-tag-down")
                                        .ghost()
                                        .xsmall()
                                        .label(tr("Down"))
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.move_selected_tag(1, cx)
                                        }))
                                        .into_any_element(),
                                    Button::new("rename-selected-tag")
                                        .ghost()
                                        .xsmall()
                                        .label(tr("Rename"))
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.rename_selected_tag(window, cx)
                                        }))
                                        .into_any_element(),
                                    Button::new("merge-selected-tag")
                                        .ghost()
                                        .xsmall()
                                        .label(tr("Merge into input"))
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.merge_selected_tag(window, cx)
                                        }))
                                        .into_any_element(),
                                    Button::new("toggle-tag-star")
                                        .ghost()
                                        .xsmall()
                                        .label(tr("Star / unstar"))
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.toggle_selected_tag_star(cx)
                                        }))
                                        .into_any_element(),
                                    Button::new("delete-selected-tag")
                                        .danger()
                                        .xsmall()
                                        .label(tr("Delete tag"))
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.delete_selected_tag(cx)
                                        }))
                                        .into_any_element(),
                                ]
                            } else {
                                Vec::new()
                            }),
                    )
                    .children(if self.tag_groups_open {
                        vec![
                            v_flex()
                                .gap(px(2.0))
                                .child(Input::new(&self.tag_group_input).small())
                                .child(
                                    Button::new("create-tag-group")
                                        .outline()
                                        .xsmall()
                                        .label(tr("Save tag group"))
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.create_tag_group(window, cx)
                                        })),
                                )
                                .children(tag_groups.iter().enumerate().map(|(index, group)| {
                                    self.nav_row_dynamic(
                                        SharedString::from(format!("tag-group-row-{index}")),
                                        &group.name,
                                        self.assets
                                            .iter()
                                            .filter(|asset| {
                                                !asset.trashed
                                                    && !asset_is_in_locked_folder(
                                                        asset,
                                                        &locked_folders,
                                                    )
                                                    && group
                                                        .tags
                                                        .iter()
                                                        .any(|tag| asset.tags.contains(tag))
                                            })
                                            .count(),
                                        SidebarSelection::TagGroup(group.id.clone()),
                                        0,
                                        None,
                                        tag_color_value(group.color.as_deref()),
                                        cx,
                                    )
                                }))
                                .into_any_element(),
                        ]
                    } else {
                        Vec::new()
                    })
                    .child(v_flex().id("tag-list").gap(px(2.0)).children(
                        tags.into_iter().enumerate().map(|(index, (tag, count))| {
                            let row_id = SharedString::from(format!("tag-row-{index}"));
                            self.nav_row_dynamic(
                                row_id,
                                &tag,
                                count,
                                SidebarSelection::Tag(tag.clone()),
                                0,
                                None,
                                starred_tags.contains(&tag).then_some(0xe8bd42),
                                cx,
                            )
                        }),
                    )),
            )
            .into_any_element()
    }

    pub(crate) fn folder_cover_path_with(
        &self,
        folder_name: &str,
        folder_entries: &[aerie::model::FolderEntry],
        locked_folders: &HashSet<String>,
    ) -> Option<PathBuf> {
        if locked_folders.contains(folder_name) {
            return None;
        }
        let entry = folder_entries
            .iter()
            .find(|entry| entry.name == folder_name);
        if let Some(asset) = entry
            .and_then(|entry| entry.cover_id.as_ref())
            .and_then(|cover_id| self.assets.iter().find(|asset| asset.id == *cover_id))
            .filter(|asset| !asset_is_in_locked_folder(asset, locked_folders))
        {
            return asset
                .thumbnail_path
                .clone()
                .or_else(|| asset.is_image().then(|| asset.managed_path.clone()));
        }
        self.assets
            .iter()
            .find(|asset| {
                !asset.trashed
                    && !asset_is_in_locked_folder(asset, locked_folders)
                    && asset.folders.iter().any(|folder| {
                        folder == folder_name || folder.starts_with(&format!("{folder_name}/"))
                    })
            })
            .and_then(|asset| {
                asset
                    .thumbnail_path
                    .clone()
                    .or_else(|| asset.is_image().then(|| asset.managed_path.clone()))
            })
    }

    pub(crate) fn nav_row_dynamic(
        &self,
        id: SharedString,
        label: &str,
        count: usize,
        selection: SidebarSelection,
        depth: usize,
        cover: Option<PathBuf>,
        accent_color: Option<u32>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let selected = self.selection == selection;
        let click_selection = selection.clone();
        let context_selection = selection.clone();
        let key_selection = selection.clone();
        let row = h_flex()
            .id(id)
            .w_full()
            .h(px(29.0))
            .pl(px(12.0 + depth.min(6) as f32 * 14.0))
            .pr_3()
            .rounded_md()
            .items_center()
            .justify_between()
            .cursor_pointer()
            .bg(if selected {
                rgb(th(0xe9eaee, 0x2d3038))
            } else {
                rgb(th(0xf7f7f8, 0x202329))
            })
            .hover(|this| {
                this.bg(if selected {
                    rgb(th(0xe9eaee, 0x2d3038))
                } else {
                    rgb(th(0xf0f1f4, 0x2b2e35))
                })
            })
            .text_color(if selected {
                rgb(th(0x20242c, 0xeef1f5))
            } else {
                rgb(th(0x4a4e56, 0xc9ced7))
            })
            .focus(|row| row.bg(rgb(th(0xdfe7f5, 0x2b3d59))))
            .tab_index(0)
            .on_click(cx.listener(move |this, _, window, cx| {
                if let SidebarSelection::Folder(folder) = &click_selection
                    && this.folder_is_locked(folder)
                {
                    this.open_password_prompt(folder.clone(), window, cx);
                }
                this.selection = click_selection.clone();
                this.selected_color = None;
                if this.compact_navigation_open {
                    this.compact_navigation_open = false;
                    this.focus_handle.focus(window, cx);
                }
                this.save_preferences();
                cx.notify();
            }))
            .on_key_down(
                cx.listener(move |this, event: &gpui::KeyDownEvent, window, cx| {
                    if !matches!(event.keystroke.key.as_str(), "enter" | "space") {
                        return;
                    }
                    if let SidebarSelection::Folder(folder) = &key_selection
                        && this.folder_is_locked(folder)
                    {
                        this.open_password_prompt(folder.clone(), window, cx);
                    }
                    this.selection = key_selection.clone();
                    this.selected_color = None;
                    if this.compact_navigation_open {
                        this.compact_navigation_open = false;
                        this.focus_handle.focus(window, cx);
                    }
                    this.save_preferences();
                    cx.notify();
                }),
            )
            .on_mouse_down(
                gpui::MouseButton::Right,
                cx.listener(move |this, event: &gpui::MouseDownEvent, _, cx| {
                    this.open_catalog_context_menu(context_selection.clone(), event.position, cx);
                }),
            )
            .child(
                h_flex()
                    .min_w_0()
                    .items_center()
                    .gap_2()
                    .children(accent_color.map(|color| {
                        div()
                            .size(px(8.0))
                            .rounded_full()
                            .bg(rgb(color))
                            .into_any_element()
                    }))
                    .children(cover.map(|path| {
                        div()
                            .size(px(18.0))
                            .rounded_sm()
                            .overflow_hidden()
                            .bg(rgb(th(0xe6e7eb, 0x343842)))
                            .child(img(path).object_fit(ObjectFit::Cover).size_full())
                            .into_any_element()
                    }))
                    .child(
                        div()
                            .min_w_0()
                            .text_sm()
                            .text_ellipsis()
                            .child(label.to_string()),
                    ),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(rgb(th(0x626873, 0xa6adb8)))
                    .child(count.to_string()),
            );
        match selection {
            SidebarSelection::Folder(folder) => row
                .on_drop(cx.listener(move |this, drag: &AssetDrag, _, cx| {
                    this.assign_dragged_assets_to_folder(
                        drag.asset_ids.clone(),
                        folder.clone(),
                        cx,
                    );
                }))
                .into_any_element(),
            SidebarSelection::Tag(tag) => row
                .on_drop(cx.listener(move |this, drag: &AssetDrag, _, cx| {
                    this.assign_dragged_assets_to_tag(drag.asset_ids.clone(), tag.clone(), cx);
                }))
                .into_any_element(),
            _ => row.into_any_element(),
        }
    }

    fn palette_buttons(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut items = vec![{
            let selected = self.selected_color.as_deref() == Some("gray");
            div()
                .id("toolbar-palette-grayscale")
                .role(Role::Button)
                .aria_label(tr("Filter grayscale"))
                .tab_index(0)
                .focus(|dot| dot.border_color(rgb(0x2f68dd)))
                .size(px(16.0))
                .rounded_full()
                .bg(rgb(0x9e9e9e))
                .border_2()
                .border_color(if selected {
                    rgb(th(0x1d4fbe, 0x9fc0ff))
                } else {
                    rgb(th(0xd7dbe3, 0x5c6470))
                })
                .cursor_pointer()
                .on_click(cx.listener(|this, _, window, cx| {
                    let next = (this.selected_color.as_deref() != Some("gray"))
                        .then(|| "gray".to_string());
                    this.selected_color = next.clone();
                    this.color_filter_input.update(cx, |input, cx| {
                        input.set_value(next.unwrap_or_default(), window, cx)
                    });
                    this.save_preferences();
                    cx.notify();
                }))
                .on_key_down(cx.listener(|this, event: &gpui::KeyDownEvent, window, cx| {
                    if matches!(event.keystroke.key.as_str(), "enter" | "space") {
                        let next = (this.selected_color.as_deref() != Some("gray"))
                            .then(|| "gray".to_string());
                        this.selected_color = next.clone();
                        this.color_filter_input.update(cx, |input, cx| {
                            input.set_value(next.unwrap_or_default(), window, cx)
                        });
                        this.save_preferences();
                        cx.notify();
                    }
                }))
                .into_any_element()
        }];
        items.extend(
            self.palette_counts()
                .into_iter()
                .enumerate()
                .map(|(index, (color, _))| {
                    let selected = self.selected_color.as_ref() == Some(&color);
                    let parsed = parse_hex(&color).unwrap_or(0x999999);
                    let color_click = color.clone();
                    div()
                        .id(("toolbar-palette", index))
                        .role(Role::Button)
                        .aria_label(format!("Filter color {color}"))
                        .tab_index(0)
                        .focus(|dot| dot.border_color(rgb(0x2f68dd)))
                        .size(px(16.0))
                        .rounded_full()
                        .bg(rgb(parsed))
                        .border_2()
                        .border_color(if selected {
                            rgb(th(0x1d4fbe, 0x9fc0ff))
                        } else {
                            rgb(th(0xd7dbe3, 0x5c6470))
                        })
                        .cursor_pointer()
                        .on_click(cx.listener(move |this, _, window, cx| {
                            let next = if this.selected_color.as_ref() == Some(&color_click) {
                                None
                            } else {
                                Some(color_click.clone())
                            };
                            this.selected_color = next.clone();
                            this.color_filter_input.update(cx, |input, cx| {
                                input.set_value(next.unwrap_or_default(), window, cx)
                            });
                            this.save_preferences();
                            cx.notify();
                        }))
                        .on_key_down(cx.listener(
                            move |this, event: &gpui::KeyDownEvent, window, cx| {
                                if matches!(event.keystroke.key.as_str(), "enter" | "space") {
                                    let next = if this.selected_color.as_ref() == Some(&color) {
                                        None
                                    } else {
                                        Some(color.clone())
                                    };
                                    this.selected_color = next.clone();
                                    this.color_filter_input.update(cx, |input, cx| {
                                        input.set_value(next.unwrap_or_default(), window, cx)
                                    });
                                    this.save_preferences();
                                    cx.notify();
                                }
                            },
                        ))
                        .into_any_element()
                }),
        );
        vec![
            h_flex()
                .items_center()
                .gap_1()
                .children(items)
                .into_any_element(),
        ]
    }

    pub(crate) fn toolbar(&self, compact: bool, cx: &mut Context<Self>) -> AnyElement {
        let sort_label = match self.sort_mode {
            SortMode::Newest => "Newest",
            SortMode::Oldest => "Oldest",
            SortMode::Name => "Name",
            SortMode::Size => "Size",
            SortMode::Rating => "Rating",
            SortMode::Duration => "Duration",
        };
        let selection_order = self.selected_order_by();
        let selection_sort_increase = self.selected_sort_increase();
        let has_custom_order_target = matches!(
            self.selection,
            SidebarSelection::Folder(_) | SidebarSelection::SmartFolder(_)
        );
        let russian = interface_language().name() == "RU";
        let import_label = if compact {
            if russian { "+Файлы" } else { "+Files" }
        } else {
            tr("Import files")
        };
        let mut operation_controls = Vec::new();
        if let Some(control) = &self.import_control {
            let (completed, total) = control.progress();
            operation_controls.push(
                Button::new("cancel-import")
                    .danger()
                    .xsmall()
                    .label(if total == 0 {
                        tr("Cancel import").to_string()
                    } else {
                        format!("{} · {completed}/{total}", tr("Cancel import"))
                    })
                    .on_click(cx.listener(|this, _, _, cx| this.cancel_import(cx)))
                    .into_any_element(),
            );
        }
        if self.backup_control.is_some() {
            operation_controls.push(
                Button::new("cancel-backup")
                    .danger()
                    .xsmall()
                    .label(tr("Cancel backup"))
                    .on_click(cx.listener(|this, _, _, cx| this.cancel_backup(cx)))
                    .into_any_element(),
            );
        }
        if let Some(control) = &self.export_control {
            let (completed, total) = control.progress();
            let cancelling = control.is_cancelled();
            operation_controls.push(
                Button::new("cancel-custom-export")
                    .danger()
                    .xsmall()
                    .label(if cancelling {
                        tr("Cancelling").to_string()
                    } else if total == 0 {
                        tr(if compact { "Cancel" } else { "Cancel export" }).to_string()
                    } else {
                        format!(
                            "{} · {completed}/{total}",
                            tr(if compact { "Cancel" } else { "Cancel export" })
                        )
                    })
                    .disabled(cancelling)
                    .on_click(cx.listener(|this, _, _, cx| this.cancel_custom_export(cx)))
                    .into_any_element(),
            );
        }
        if let Some(control) = &self.archive_export_control {
            let (completed, total) = control.progress();
            let cancelling = control.is_cancelled();
            operation_controls.push(
                Button::new("cancel-archive-export")
                    .danger()
                    .xsmall()
                    .label(if cancelling {
                        tr("Cancelling").to_string()
                    } else if total == 0 {
                        tr(if compact { "Cancel" } else { "Cancel export" }).to_string()
                    } else {
                        format!(
                            "{} · {completed}/{total}",
                            tr(if compact { "Cancel" } else { "Cancel export" })
                        )
                    })
                    .disabled(cancelling)
                    .on_click(cx.listener(|this, _, _, cx| this.cancel_archive_export(cx)))
                    .into_any_element(),
            );
        }
        if self.archive_export_control.is_none() && self.pending_archive_export.is_some() {
            operation_controls.push(
                Button::new("retry-archive-export")
                    .outline()
                    .xsmall()
                    .label(tr(if compact { "Retry" } else { "Retry export" }))
                    .on_click(cx.listener(|this, _, _, cx| this.retry_archive_export(cx)))
                    .into_any_element(),
            );
        }
        if let Some(control) = &self.bundle_export_control {
            let (completed, total) = control.progress();
            let cancelling = control.is_cancelled();
            operation_controls.push(
                Button::new("cancel-bundle-export")
                    .danger()
                    .xsmall()
                    .label(if cancelling {
                        tr("Cancelling").to_string()
                    } else if total == 0 {
                        tr(if compact { "Cancel" } else { "Cancel export" }).to_string()
                    } else {
                        format!(
                            "{} · {completed}/{total}",
                            tr(if compact { "Cancel" } else { "Cancel export" })
                        )
                    })
                    .disabled(cancelling)
                    .on_click(cx.listener(|this, _, _, cx| this.cancel_bundle_export(cx)))
                    .into_any_element(),
            );
        }
        if self.bundle_export_control.is_none() && self.pending_bundle_export.is_some() {
            operation_controls.push(
                Button::new("retry-bundle-export")
                    .outline()
                    .xsmall()
                    .label(tr(if compact { "Retry" } else { "Retry export" }))
                    .on_click(cx.listener(|this, _, _, cx| this.retry_bundle_export(cx)))
                    .into_any_element(),
            );
        }
        if self.export_control.is_none() && self.pending_custom_export.is_some() {
            operation_controls.push(
                Button::new("retry-custom-export")
                    .outline()
                    .xsmall()
                    .label(tr(if compact { "Retry" } else { "Retry export" }))
                    .on_click(cx.listener(|this, _, _, cx| this.retry_custom_export(cx)))
                    .into_any_element(),
            );
        }
        if self.import_control.is_none() && !self.pending_import_resume.is_empty() {
            operation_controls.push(
                Button::new("resume-import")
                    .outline()
                    .xsmall()
                    .label(format!(
                        "{} · {}",
                        tr("Resume import"),
                        self.pending_import_resume.len()
                    ))
                    .on_click(cx.listener(|this, _, _, cx| this.resume_import(cx)))
                    .into_any_element(),
            );
        }

        let mut overflow_controls = vec![
            Button::new("toggle-search-scope")
                .ghost()
                .xsmall()
                .label(if self.search_all {
                    tr("All").to_string()
                } else {
                    tr("Current").to_string()
                })
                .on_click(cx.listener(|this, _, _, cx| {
                    this.search_all = !this.search_all;
                    this.save_preferences();
                    this.status = if this.search_all {
                        tr("Search scope: whole library").into()
                    } else {
                        tr("Search scope: current view").into()
                    };
                    cx.notify();
                }))
                .into_any_element(),
            Button::new("toggle-url-import")
                .ghost()
                .xsmall()
                .label(tr("URL"))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.url_import_open = !this.url_import_open;
                    cx.notify();
                }))
                .into_any_element(),
            Button::new("import-folder")
                .ghost()
                .xsmall()
                .label(if compact {
                    if russian { "+Папка" } else { "+Folder" }
                } else {
                    tr("Import folder")
                })
                .on_click(cx.listener(|this, _, _, cx| this.import_with(true, cx)))
                .into_any_element(),
            Button::new("cycle-interface-theme")
                .ghost()
                .xsmall()
                .label(tr(interface_theme().name()))
                .on_click(cx.listener(|this, _, _, cx| {
                    let theme = interface_theme().next();
                    set_interface_theme(theme);
                    apply_component_theme(theme.is_dark(), cx);
                    this.save_preferences();
                    cx.notify();
                }))
                .into_any_element(),
        ];
        if has_custom_order_target {
            overflow_controls.push(
                Button::new("cycle-selection-order")
                    .ghost()
                    .xsmall()
                    .label(format!(
                        "{} · {}",
                        tr("Order"),
                        selection_order
                            .as_deref()
                            .map_or_else(|| tr("Default").to_string(), str::to_string)
                    ))
                    .on_click(cx.listener(|this, _, _, cx| this.cycle_selection_order(cx)))
                    .into_any_element(),
            );
            overflow_controls.push(
                Button::new("toggle-selection-sort-direction")
                    .ghost()
                    .xsmall()
                    .label(if selection_sort_increase {
                        tr("Increase")
                    } else {
                        tr("Decrease")
                    })
                    .on_click(
                        cx.listener(|this, _, _, cx| this.toggle_selection_sort_direction(cx)),
                    )
                    .into_any_element(),
            );
        }
        overflow_controls.extend(self.palette_buttons(cx));
        overflow_controls.extend([
            Button::new("cycle-kind")
                .ghost()
                .xsmall()
                .label(tr(self.kind_filter.label()))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.kind_filter = this.kind_filter.next();
                    this.save_preferences();
                    cx.notify();
                }))
                .into_any_element(),
            Button::new("cycle-rating")
                .ghost()
                .xsmall()
                .label(format!("{}+", self.minimum_rating))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.minimum_rating = match this.minimum_rating {
                        0 => 1,
                        1 => 3,
                        3 => 5,
                        _ => 0,
                    };
                    this.save_preferences();
                    cx.notify();
                }))
                .into_any_element(),
            Button::new("clear-color")
                .ghost()
                .xsmall()
                .label(tr("Color"))
                .on_click(cx.listener(|this, _, window, cx| {
                    this.selected_color = None;
                    this.color_filter_input
                        .update(cx, |input, cx| input.set_value("", window, cx));
                    this.save_preferences();
                    cx.notify();
                }))
                .into_any_element(),
        ]);

        v_flex()
            .w_full()
            .gap_1()
            .px_4()
            .py_2()
            .border_b_1()
            .border_color(rgb(th(0xe4e5e9, 0x343842)))
            .bg(rgb(th(0xfbfbfc, 0x23252b)))
            .child(
                h_flex()
                    .w_full()
                    .h(px(36.0))
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .w(px(if compact { 170.0 } else { 300.0 }))
                            .min_w(px(140.0))
                            .child(Input::new(&self.search_input).cleanable(true)),
                    )
                    .children(operation_controls)
                    .child(
                        Button::new("toggle-ai-search")
                            .ghost()
                            .xsmall()
                            .label(if !self.ai_search_pending.is_empty() {
                                tr("AI…")
                            } else if self.query.to_lowercase().starts_with("ai:") {
                                tr("AI on")
                            } else {
                                tr("AI")
                            })
                            .on_click(cx.listener(|this, _, window, cx| {
                                let next = if this.query.to_lowercase().starts_with("ai:") {
                                    this.query.get(3..).unwrap_or_default().trim().to_string()
                                } else if this.query.trim().is_empty() {
                                    "ai:".to_string()
                                } else {
                                    format!("ai: {}", this.query.trim())
                                };
                                this.query = next.clone();
                                this.search_input
                                    .update(cx, |input, cx| input.set_value(next, window, cx));
                                this.spawn_ai_search_tasks(cx);
                                cx.notify();
                            })),
                    )
                    .child(
                        Button::new("cycle-sort")
                            .ghost()
                            .xsmall()
                            .label(if compact {
                                tr(sort_label).to_string()
                            } else {
                                format!("{} · {}", tr("Sort"), tr(sort_label))
                            })
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.sort_mode = match this.sort_mode {
                                    SortMode::Newest => SortMode::Oldest,
                                    SortMode::Oldest => SortMode::Name,
                                    SortMode::Name => SortMode::Size,
                                    SortMode::Size => SortMode::Rating,
                                    SortMode::Rating => SortMode::Duration,
                                    SortMode::Duration => SortMode::Newest,
                                };
                                this.save_preferences();
                                cx.notify();
                            })),
                    )
                    .child(
                        Button::new("cycle-layout")
                            .ghost()
                            .xsmall()
                            .label(if compact {
                                tr(self.layout_mode.label()).to_string()
                            } else {
                                format!("{} · {}", tr("Layout"), tr(self.layout_mode.label()))
                            })
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.layout_mode = this.layout_mode.next();
                                this.save_preferences();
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
                                this.save_preferences();
                                cx.notify();
                            })),
                    )
                    .child(Button::new("zoom-in").ghost().xsmall().label("+").on_click(
                        cx.listener(|this, _, _, cx| {
                            this.card_width = (this.card_width + 24.0).min(320.0);
                            this.save_preferences();
                            cx.notify();
                        }),
                    ))
                    .child(
                        Button::new("toggle-filter-panel")
                            .ghost()
                            .xsmall()
                            .label(tr("Filters"))
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.filter_panel_open = !this.filter_panel_open;
                                if this.filter_panel_open {
                                    this.modal_focus.focus(window, cx);
                                }
                                this.save_preferences();
                                cx.notify();
                            })),
                    )
                    .child(
                        div()
                            .id("import-files")
                            .role(Role::Button)
                            .aria_label(tr("Import files"))
                            .tab_index(0)
                            .focus(|button| button.border_1().border_color(rgb(0xbfd3ff)))
                            .h(px(28.0))
                            .px_3()
                            .rounded_md()
                            .flex()
                            .items_center()
                            .justify_center()
                            .bg(rgb(0x2f68dd))
                            .text_color(rgb(0xffffff))
                            .text_xs()
                            .font_weight(FontWeight::MEDIUM)
                            .cursor_pointer()
                            .hover(|button| button.bg(rgb(0x2860cc)))
                            .on_click(cx.listener(|this, _, _, cx| this.import_with(false, cx)))
                            .on_key_down(cx.listener(|this, event: &gpui::KeyDownEvent, _, cx| {
                                if matches!(event.keystroke.key.as_str(), "enter" | "space") {
                                    this.import_with(false, cx);
                                }
                            }))
                            .child(import_label),
                    )
                    .child(
                        Button::new("toggle-toolbar-overflow")
                            .ghost()
                            .xsmall()
                            .label("⋯")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.toolbar_overflow_open = !this.toolbar_overflow_open;
                                cx.notify();
                            })),
                    ),
            )
            .children(if self.url_import_open {
                vec![
                    h_flex()
                        .w_full()
                        .items_center()
                        .gap_2()
                        .child(div().flex_1().child(Input::new(&self.url_input).small()))
                        .child(
                            Button::new("import-url")
                                .secondary()
                                .xsmall()
                                .label(tr("Add URL"))
                                .on_click(cx.listener(|this, _, _, cx| this.import_url(cx))),
                        )
                        .into_any_element(),
                ]
            } else {
                Vec::new()
            })
            .children(if self.toolbar_overflow_open {
                vec![
                    h_flex()
                        .id("toolbar-overflow-scroll")
                        .w_full()
                        .items_center()
                        .gap_1()
                        .overflow_x_scroll()
                        .children(overflow_controls)
                        .into_any_element(),
                ]
            } else {
                Vec::new()
            })
            .children(self.search_error_banner())
            .children(self.active_filter_pills_row(cx))
            .into_any_element()
    }

    pub(crate) fn clear_advanced_filters(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.shape_filter = ShapeFilter::Any;
        self.shape_filter_exclude = false;
        self.annotation_filter = AnnotationFilter::Any;
        self.annotation_filter_exclude = false;
        self.font_filter = FontFilter::Any;
        self.advanced_filter_exclude = false;
        self.exact_rating = None;
        self.minimum_rating = 0;
        self.selected_color = None;
        self.duration_filter.clear();
        self.size_filter.clear();
        self.bpm_filter.clear();
        self.camera_filter.clear();
        self.selected_cameras.clear();
        self.note_filter.clear();
        self.url_filter.clear();
        self.width_filter.clear();
        self.height_filter.clear();
        self.imported_date_filter.clear();
        self.modified_date_filter.clear();
        for input in [
            &self.color_filter_input,
            &self.duration_filter_input,
            &self.size_filter_input,
            &self.bpm_filter_input,
            &self.camera_filter_input,
            &self.note_filter_input,
            &self.url_filter_input,
            &self.width_filter_input,
            &self.height_filter_input,
            &self.imported_date_filter_input,
            &self.modified_date_filter_input,
        ] {
            input.update(cx, |input, cx| input.set_value("", window, cx));
        }
        self.saved_filter_status.clear();
        if self.status.starts_with("Applied saved filter") {
            self.status = "Filters cleared".into();
        }
        self.save_preferences();
        cx.notify();
    }

    pub(crate) fn advanced_filter_controls(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let locked_folders = self.locked_folder_names();
        let mut camera_counts: BTreeMap<String, usize> = BTreeMap::new();
        for camera in self
            .assets
            .iter()
            .filter(|asset| !asset.trashed && !asset_is_in_locked_folder(asset, &locked_folders))
            .filter_map(|asset| asset.camera.as_deref())
        {
            let camera = camera.trim();
            if !camera.is_empty() {
                *camera_counts.entry(camera.to_string()).or_default() += 1;
            }
        }
        vec![
            h_flex()
                .w_full()
                .items_center()
                .gap_2()
                .flex_wrap()
                .child(
                    div()
                        .w(px(110.0))
                        .child(Input::new(&self.color_filter_input).small()),
                )
                .child(
                    Button::new("cycle-color-accuracy")
                        .outline()
                        .xsmall()
                        .label(format!("±{}", self.color_accuracy.round() as u32))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.color_accuracy = match this.color_accuracy.round() as u32 {
                                5 => 10.0,
                                10 => 20.0,
                                20 => 30.0,
                                30 => 40.0,
                                _ => 5.0,
                            };
                            this.save_preferences();
                            cx.notify();
                        })),
                )
                .child(
                    Button::new("cycle-exact-rating")
                        .outline()
                        .xsmall()
                        .label(
                            self.exact_rating
                                .map(|rating| format!("{} ={rating}", tr("Rating")))
                                .unwrap_or_else(|| tr("Exact rating").into()),
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.exact_rating = match this.exact_rating {
                                None => Some(0),
                                Some(0) => Some(1),
                                Some(1) => Some(2),
                                Some(2) => Some(3),
                                Some(3) => Some(4),
                                Some(4) => Some(5),
                                _ => None,
                            };
                            this.save_preferences();
                            cx.notify();
                        })),
                )
                .child(
                    Button::new("cycle-shape-filter")
                        .outline()
                        .xsmall()
                        .label(tr(self.shape_filter.label()))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.shape_filter = this.shape_filter.next();
                            this.save_preferences();
                            cx.notify();
                        })),
                )
                .child(
                    Button::new("cycle-annotation-filter")
                        .outline()
                        .xsmall()
                        .label(tr(self.annotation_filter.label()))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.annotation_filter = this.annotation_filter.next();
                            this.save_preferences();
                            cx.notify();
                        })),
                )
                .child(
                    Button::new("cycle-font-filter")
                        .outline()
                        .xsmall()
                        .label(tr(self.font_filter.label()))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.font_filter = this.font_filter.next();
                            this.save_preferences();
                            cx.notify();
                        })),
                )
                .child(
                    Button::new("toggle-camera-picker")
                        .outline()
                        .xsmall()
                        .label(if self.selected_cameras.is_empty() {
                            format!("{} · {}", tr("Cameras"), camera_counts.len())
                        } else {
                            format!("{} · {}", tr("Cameras"), self.selected_cameras.len())
                        })
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.camera_picker_open = !this.camera_picker_open;
                            cx.notify();
                        })),
                )
                .child(
                    Button::new("toggle-shape-filter-mode")
                        .outline()
                        .xsmall()
                        .label(if self.shape_filter_exclude {
                            tr("Shape: exclude")
                        } else {
                            tr("Shape: include")
                        })
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.shape_filter_exclude = !this.shape_filter_exclude;
                            this.save_preferences();
                            cx.notify();
                        })),
                )
                .child(
                    Button::new("toggle-annotation-filter-mode")
                        .outline()
                        .xsmall()
                        .label(if self.annotation_filter_exclude {
                            tr("Notes: exclude")
                        } else {
                            tr("Notes: include")
                        })
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.annotation_filter_exclude = !this.annotation_filter_exclude;
                            this.save_preferences();
                            cx.notify();
                        })),
                )
                .child(
                    Button::new("toggle-advanced-filter-mode")
                        .outline()
                        .xsmall()
                        .label(if self.advanced_filter_exclude {
                            tr("Exclude matches")
                        } else {
                            tr("Include matches")
                        })
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.advanced_filter_exclude = !this.advanced_filter_exclude;
                            this.save_preferences();
                            cx.notify();
                        })),
                )
                .child(
                    div()
                        .w(px(290.0))
                        .child(Input::new(&self.duration_filter_input).small()),
                )
                .child(
                    div()
                        .w(px(300.0))
                        .child(Input::new(&self.size_filter_input).small()),
                )
                .child(
                    div()
                        .w(px(250.0))
                        .child(Input::new(&self.bpm_filter_input).small()),
                )
                .child(
                    div()
                        .w(px(300.0))
                        .child(Input::new(&self.camera_filter_input).small()),
                )
                .child(
                    div()
                        .w(px(320.0))
                        .child(Input::new(&self.note_filter_input).small()),
                )
                .child(
                    div()
                        .w(px(320.0))
                        .child(Input::new(&self.url_filter_input).small()),
                )
                .child(
                    div()
                        .w(px(310.0))
                        .child(Input::new(&self.width_filter_input).small()),
                )
                .child(
                    div()
                        .w(px(310.0))
                        .child(Input::new(&self.height_filter_input).small()),
                )
                .child(
                    div()
                        .w(px(320.0))
                        .child(Input::new(&self.imported_date_filter_input).small()),
                )
                .child(
                    div()
                        .w(px(340.0))
                        .child(Input::new(&self.modified_date_filter_input).small()),
                )
                .child(
                    Button::new("clear-advanced-filters")
                        .ghost()
                        .xsmall()
                        .label(tr("Clear filters"))
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.clear_advanced_filters(window, cx);
                        })),
                )
                .into_any_element(),
            if self.camera_picker_open {
                h_flex()
                    .w_full()
                    .items_center()
                    .gap_1()
                    .flex_wrap()
                    .children(
                        camera_counts
                            .iter()
                            .enumerate()
                            .map(|(index, (camera, count))| {
                                let selected =
                                    self.selected_cameras.iter().any(|value| value == camera);
                                let camera_value = camera.clone();
                                let button = if selected {
                                    Button::new(("camera-filter-option", index)).primary()
                                } else {
                                    Button::new(("camera-filter-option", index)).outline()
                                };
                                button
                                    .xsmall()
                                    .label(format!("{camera} · {count}"))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        if let Some(position) = this
                                            .selected_cameras
                                            .iter()
                                            .position(|value| value == &camera_value)
                                        {
                                            this.selected_cameras.remove(position);
                                        } else {
                                            this.selected_cameras.push(camera_value.clone());
                                        }
                                        this.save_preferences();
                                        cx.notify();
                                    }))
                                    .into_any_element()
                            }),
                    )
                    .into_any_element()
            } else {
                div().into_any_element()
            },
        ]
    }

    pub(crate) fn search_error_banner(&self) -> Option<AnyElement> {
        let error = self.search_query_error()?;
        Some(
            div()
                .id("search-query-error")
                .role(Role::Alert)
                .aria_label(format!("{}: {error}", tr("Invalid search query")))
                .w_full()
                .px_4()
                .py_1()
                .text_xs()
                .text_color(rgb(th(0x9c2f2f, 0xf0aaaa)))
                .child(format!("{}: {error}", tr("Invalid search query")))
                .into_any_element(),
        )
    }

    pub(crate) fn refresh_localized_placeholders(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let placeholders: [(&Entity<InputState>, &'static str); 20] = [
            (
                &self.search_input,
                tr("Search references, tags, formats, ai:query…"),
            ),
            (&self.quick_search_input, tr("Quick search all assets…")),
            (&self.tag_input, tr("Add tag")),
            (&self.folder_input, tr("Add folder")),
            (&self.notes_input, tr("Annotation or note")),
            (&self.url_edit_input, tr("Source URL")),
            (&self.smart_name_input, tr("Smart folder name")),
            (
                &self.url_input,
                tr("Paste one or more URLs (whitespace separated)"),
            ),
            (&self.rename_input, tr("New name · use {n} for numbering")),
            (
                &self.new_folder_input,
                tr("Folder, old -> new, or folder :: auto-tags"),
            ),
            (&self.new_tag_input, tr("Tag or old -> new")),
            (&self.tag_group_input, tr("Group :: tag1, tag2 :: purple")),
            (&self.comment_input, tr("Add a comment")),
            (
                &self.duration_filter_input,
                tr("Duration sec · >10 or 10-120"),
            ),
            (&self.size_filter_input, tr("File size · >10MB or 1-50MB")),
            (&self.bpm_filter_input, tr("BPM · exact, >120 or 90-140")),
            (&self.camera_filter_input, tr("Camera make or model")),
            (
                &self.note_filter_input,
                tr("Notes/comments contain · ! excludes"),
            ),
            (
                &self.url_filter_input,
                tr("Source URL contains · ! excludes"),
            ),
            (&self.shortcut_filter_input, tr("Search shortcut actions")),
        ];
        for (input, placeholder) in placeholders {
            input.update(cx, |input, cx| {
                input.set_placeholder(placeholder, window, cx)
            });
        }
        self.color_filter_input
            .update(cx, |input, cx| input.set_placeholder("#RRGGBB", window, cx));
        self.width_filter_input.update(cx, |input, cx| {
            input.set_placeholder(tr("Width px · >=1920, 800-2000 or !>=1920"), window, cx)
        });
        self.height_filter_input.update(cx, |input, cx| {
            input.set_placeholder(tr("Height px · >=1080, 600-2000 or !>=1080"), window, cx)
        });
        self.imported_date_filter_input.update(cx, |input, cx| {
            input.set_placeholder(tr("Imported · 7d or after:2024-01-01"), window, cx)
        });
        self.modified_date_filter_input.update(cx, |input, cx| {
            input.set_placeholder(tr("Modified · 7d or 2024-01-01..2024-12-31"), window, cx)
        });
        self.shortcut_input.update(cx, |input, cx| {
            input.set_placeholder("ctrl-shift-c, alt-1, space…", window, cx)
        });
        self.saved_filter_name_input.update(cx, |input, cx| {
            input.set_placeholder(tr("Filter name"), window, cx)
        });
    }

    pub(crate) fn active_filter_pills_row(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let mut pills: Vec<AnyElement> = Vec::new();
        macro_rules! pill {
            ($id:expr, $label:expr, $this:ident, $window:ident, $cx_inner:ident, $body:block) => {
                pills.push(
                    Button::new($id)
                        .outline()
                        .xsmall()
                        .label(format!("{} ×", $label))
                        .on_click(cx.listener(move |$this, _, $window, $cx_inner| {
                            let _ = &$window;
                            $body
                        }))
                        .into_any_element(),
                );
            };
        }
        if let Some(color) = &self.selected_color {
            let label = format!("{} · {color}", tr("Color"));
            pill!("pill-color", label, this, window, cx, {
                this.selected_color = None;
                this.color_filter_input
                    .update(cx, |input, cx| input.set_value("", window, cx));
                this.save_preferences();
                cx.notify();
            });
        }
        if self.minimum_rating > 0 {
            let label = format!("{} {}+", tr("Rating"), self.minimum_rating);
            pill!("pill-rating", label, this, window, cx, {
                this.minimum_rating = 0;
                this.save_preferences();
                cx.notify();
            });
        }
        if let Some(rating) = self.exact_rating {
            let label = format!("{} ={rating}", tr("Rating"));
            pill!("pill-exact-rating", label, this, window, cx, {
                this.exact_rating = None;
                this.save_preferences();
                cx.notify();
            });
        }
        if self.shape_filter != ShapeFilter::Any {
            let label = tr(self.shape_filter.label());
            pill!("pill-shape", label, this, window, cx, {
                this.shape_filter = ShapeFilter::Any;
                this.save_preferences();
                cx.notify();
            });
        }
        if self.annotation_filter != AnnotationFilter::Any {
            let label = tr(self.annotation_filter.label());
            pill!("pill-annotations", label, this, window, cx, {
                this.annotation_filter = AnnotationFilter::Any;
                this.save_preferences();
                cx.notify();
            });
        }
        if self.font_filter != FontFilter::Any {
            let label = tr(self.font_filter.label());
            pill!("pill-fonts", label, this, window, cx, {
                this.font_filter = FontFilter::Any;
                this.save_preferences();
                cx.notify();
            });
        }
        if !self.selected_cameras.is_empty() {
            let label = format!("{} · {}", tr("Cameras"), self.selected_cameras.len());
            pill!("pill-cameras", label, this, window, cx, {
                this.selected_cameras.clear();
                this.save_preferences();
                cx.notify();
            });
        }
        if !self.duration_filter.is_empty() {
            let label = format!("{} · {}", tr("Duration"), self.duration_filter);
            pill!("pill-duration", label, this, window, cx, {
                this.duration_filter.clear();
                this.duration_filter_input
                    .update(cx, |input, cx| input.set_value("", window, cx));
                this.save_preferences();
                cx.notify();
            });
        }
        if !self.size_filter.is_empty() {
            let label = format!("{} · {}", tr("File size"), self.size_filter);
            pill!("pill-size", label, this, window, cx, {
                this.size_filter.clear();
                this.size_filter_input
                    .update(cx, |input, cx| input.set_value("", window, cx));
                this.save_preferences();
                cx.notify();
            });
        }
        if !self.bpm_filter.is_empty() {
            let label = format!("BPM · {}", self.bpm_filter);
            pill!("pill-bpm", label, this, window, cx, {
                this.bpm_filter.clear();
                this.bpm_filter_input
                    .update(cx, |input, cx| input.set_value("", window, cx));
                this.save_preferences();
                cx.notify();
            });
        }
        if !self.camera_filter.is_empty() {
            let label = format!("{} · {}", tr("Camera"), self.camera_filter);
            pill!("pill-camera", label, this, window, cx, {
                this.camera_filter.clear();
                this.camera_filter_input
                    .update(cx, |input, cx| input.set_value("", window, cx));
                this.save_preferences();
                cx.notify();
            });
        }
        if !self.note_filter.is_empty() {
            let label = format!("{} · {}", tr("Notes"), self.note_filter);
            pill!("pill-notes", label, this, window, cx, {
                this.note_filter.clear();
                this.note_filter_input
                    .update(cx, |input, cx| input.set_value("", window, cx));
                this.save_preferences();
                cx.notify();
            });
        }
        if !self.url_filter.is_empty() {
            let label = format!("URL · {}", self.url_filter);
            pill!("pill-url", label, this, window, cx, {
                this.url_filter.clear();
                this.url_filter_input
                    .update(cx, |input, cx| input.set_value("", window, cx));
                this.save_preferences();
                cx.notify();
            });
        }
        if !self.width_filter.is_empty() {
            let label = format!("{} · {}", tr("Width"), self.width_filter);
            pill!("pill-width", label, this, window, cx, {
                this.width_filter.clear();
                this.width_filter_input
                    .update(cx, |input, cx| input.set_value("", window, cx));
                this.save_preferences();
                cx.notify();
            });
        }
        if !self.height_filter.is_empty() {
            let label = format!("{} · {}", tr("Height"), self.height_filter);
            pill!("pill-height", label, this, window, cx, {
                this.height_filter.clear();
                this.height_filter_input
                    .update(cx, |input, cx| input.set_value("", window, cx));
                this.save_preferences();
                cx.notify();
            });
        }
        if !self.imported_date_filter.is_empty() {
            let label = format!("{} · {}", tr("Imported"), self.imported_date_filter);
            pill!("pill-imported", label, this, window, cx, {
                this.imported_date_filter.clear();
                this.imported_date_filter_input
                    .update(cx, |input, cx| input.set_value("", window, cx));
                this.save_preferences();
                cx.notify();
            });
        }
        if !self.modified_date_filter.is_empty() {
            let label = format!("{} · {}", tr("Modified"), self.modified_date_filter);
            pill!("pill-modified", label, this, window, cx, {
                this.modified_date_filter.clear();
                this.modified_date_filter_input
                    .update(cx, |input, cx| input.set_value("", window, cx));
                this.save_preferences();
                cx.notify();
            });
        }
        if pills.is_empty() {
            return None;
        }
        Some(
            h_flex()
                .w_full()
                .items_center()
                .gap_1()
                .flex_wrap()
                .child(
                    div()
                        .text_xs()
                        .text_color(rgb(th(0x68707c, 0xaab1bd)))
                        .child(tr("Active filters")),
                )
                .children(pills)
                .into_any_element(),
        )
    }

    pub(crate) fn card_details_height(&self) -> f32 {
        match (self.show_card_names, self.show_card_metadata) {
            (true, true) => 58.0,
            (true, false) => 40.0,
            (false, true) => 36.0,
            (false, false) => 8.0,
        }
    }

    pub(crate) fn asset_card(
        &self,
        asset: Asset,
        index: usize,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let art_height = if self.layout_mode == LayoutMode::Waterfall {
            let ratio = match (asset.width, asset.height) {
                (Some(width), Some(height)) if width > 0 => height as f32 / width as f32,
                _ => 0.727,
            };
            px((self.card_width * ratio).clamp(104.0, 320.0))
        } else {
            px(self.card_width * 0.727)
        };
        self.asset_card_layout(asset, index, px(self.card_width), art_height, None, cx)
    }

    pub(crate) fn asset_card_layout(
        &self,
        asset: Asset,
        index: usize,
        card_width: Pixels,
        art_height: Pixels,
        flex_ratio: Option<f32>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let selected = self.selected_asset.as_ref() == Some(&asset.id)
            || self.selected_assets.contains(&asset.id);
        let id = asset.id.clone();
        let asset_id_for_key = id.clone();
        let drop_target_id = asset.id.clone();
        let title = asset.name.clone();
        let mut drag_ids = self.selected_ids();
        if !drag_ids.iter().any(|id| id == &asset.id) {
            drag_ids.clear();
            drag_ids.push(asset.id.clone());
        }
        let drag_label = if drag_ids.len() > 1 {
            format!("{} assets", drag_ids.len())
        } else {
            title.clone()
        };
        let drag = AssetDrag::new(drag_ids, index, drag_label);
        let detail = if let Some(duration) = asset.duration_seconds {
            let mut detail = format_duration(duration);
            if let Some(bpm) = asset.bpm {
                detail.push_str(&format!(" · {bpm:.0} BPM"));
            }
            detail
        } else if asset.width.is_some() && asset.height.is_some() {
            format!("{}×{}", asset.width.unwrap(), asset.height.unwrap())
        } else {
            format_size(asset.size_bytes)
        };
        let pinned_in_folder = self
            .selected_folder_entry()
            .is_some_and(|entry| asset.pinned.contains_key(&entry.id));
        let mut meta = format!("{}{}", if pinned_in_folder { "PIN · " } else { "" }, detail);
        if self.show_card_annotations
            && let Some((count, rectangles)) = self.card_annotation_counts.borrow().get(&asset.id)
            && *count > 0
        {
            meta.push_str(&format!(" · {count} annotations/{rectangles} rects"));
        }
        let art = artwork(
            &asset,
            card_width,
            art_height,
            false,
            self.thumbnail_background,
        );
        let card = v_flex()
            .id(("asset", index))
            .role(Role::Button)
            .aria_label(format!("{} {meta}", title))
            .aria_selected(selected)
            .tab_index(0)
            .focus(|card| card.border_color(rgb(0x2f68dd)))
            .rounded_lg()
            .overflow_hidden()
            .p_1()
            .bg(if selected {
                rgb(th(0xe8eefc, 0x22324d))
            } else {
                rgb(th(0xffffff, 0x24262d)).opacity(0.0)
            })
            .border_2()
            .border_color(if selected {
                rgb(0x2f68dd)
            } else {
                rgb(th(0xe5e6eb, 0x343842)).opacity(0.0)
            })
            .cursor_pointer()
            .hover(move |this| {
                this.border_color(if selected {
                    rgb(0x2f68dd)
                } else {
                    rgb(th(0xdde1e8, 0x4a505c))
                })
            })
            .on_drag(drag, |info, position, _, cx| {
                cx.new(|_| info.clone().position(position))
            })
            .on_drop(cx.listener(move |this, drag: &AssetDrag, _, cx| {
                this.reorder_manual_assets(
                    drag.asset_ids.clone(),
                    drag.source_index,
                    drop_target_id.clone(),
                    cx,
                );
            }))
            .on_mouse_down(
                gpui::MouseButton::Right,
                cx.listener({
                    let id = id.clone();
                    move |this, event: &gpui::MouseDownEvent, window, cx| {
                        this.open_asset_context_menu(id.clone(), event.position, window, cx);
                    }
                }),
            )
            .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                let modifiers = event.modifiers();
                this.select_asset(
                    id.clone(),
                    modifiers.control || modifiers.platform,
                    modifiers.shift,
                    window,
                    cx,
                );
                if event.click_count() >= 2 {
                    this.preview_open = true;
                    cx.notify();
                }
            }))
            .on_key_down(cx.listener({
                let id = asset_id_for_key.clone();
                move |this, event: &gpui::KeyDownEvent, window, cx| {
                    if matches!(event.keystroke.key.as_str(), "enter" | "space") {
                        this.select_asset(id.clone(), false, false, window, cx);
                        if event.keystroke.key == "space" {
                            this.preview_open = true;
                            cx.notify();
                        }
                    }
                }
            }))
            .child(art)
            .child(
                v_flex()
                    .gap(px(2.0))
                    .px_1()
                    .pt_2()
                    .pb_1()
                    .children(self.show_card_names.then(|| {
                        div()
                            .h(px(20.0))
                            .min_w_0()
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_sm()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(rgb(th(0x252830, 0xe8ebef)))
                            .text_ellipsis()
                            .child(title)
                            .into_any_element()
                    }))
                    .children(self.show_card_metadata.then(|| {
                        div()
                            .h(px(16.0))
                            .min_w_0()
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_xs()
                            .text_color(rgb(th(0x626873, 0xa3a9b4)))
                            .text_ellipsis()
                            .child(meta)
                            .into_any_element()
                    }))
                    .into_any_element(),
            );
        let card = if let Some(ratio) = flex_ratio {
            card.flex_grow(ratio).flex_basis(card_width)
        } else {
            card.w(card_width)
        };
        card.into_any_element()
    }

    pub(crate) fn grid(
        &self,
        assets: &[Asset],
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if assets.is_empty() {
            if let Some(error) = &self.library_error {
                return v_flex()
                    .size_full()
                    .items_center()
                    .justify_center()
                    .gap_3()
                    .p_6()
                    .child(
                        div()
                            .text_2xl()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgb(th(0x9c2f2f, 0xf0aaaa)))
                            .child(tr("Library could not be opened")),
                    )
                    .child(
                        div()
                            .max_w(px(640.0))
                            .text_sm()
                            .text_color(rgb(th(0x3d4450, 0xc8ced8)))
                            .child(error.clone()),
                    )
                    .child(
                        div()
                            .max_w(px(640.0))
                            .text_xs()
                            .text_color(rgb(th(0x626873, 0xa0a7b2)))
                            .child("Your library was not changed. Repair or restore library.db, or open another library."),
                    )
                    .child(
                        h_flex()
                            .gap_2()
                            .child(
                                Button::new("retry-open-library")
                                    .primary()
                                    .label(tr("Retry"))
                                    .on_click(cx.listener(|this, _, _, cx| this.reload_assets(cx))),
                            )
                            .child(
                                Button::new("open-other-library")
                                    .outline()
                                    .label(tr("Open library…"))
                                    .on_click(cx.listener(|this, _, _, cx| this.switch_library(cx))),
                            ),
                    )
                    .into_any_element();
            }
            let library_empty = !self.assets.iter().any(|asset| !asset.trashed);
            if library_empty {
                return v_flex()
                    .size_full()
                    .items_center()
                    .justify_center()
                    .gap_3()
                    .child(div().text_2xl().font_weight(FontWeight::SEMIBOLD).text_color(rgb(th(0x2b2e35, 0xe8eaf0))).child(tr("Build your reference library")))
                    .child(div().text_sm().text_color(rgb(th(0x7c828e, 0xa0a7b2))).child(tr("Import images, videos, fonts and design files. Aerie copies them into an open library you control.")))
                    .child(
                        Button::new("empty-import")
                            .primary()
                            .label(tr("Import files"))
                            .on_click(cx.listener(|this, _,_, cx| this.import_with(false, cx))),
                    )
                    .into_any_element();
            }
            return v_flex()
                .size_full()
                .items_center()
                .justify_center()
                .gap_3()
                .child(
                    div()
                        .text_2xl()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(th(0x2b2e35, 0xe8eaf0)))
                        .child(tr("Nothing found")),
                )
                .child(
                    div()
                        .text_sm()
                        .text_color(rgb(th(0x7c828e, 0xa0a7b2)))
                        .child(tr("Try changing the search, filters or current view.")),
                )
                .child(
                    h_flex()
                        .items_center()
                        .gap_2()
                        .child(
                            Button::new("empty-clear-search-filters")
                                .outline()
                                .label(tr("Clear search and filters"))
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.search_input
                                        .update(cx, |input, cx| input.set_value("", window, cx));
                                    this.query.clear();
                                    this.ai_search_generation += 1;
                                    this.kind_filter = KindFilter::All;
                                    this.clear_advanced_filters(window, cx);
                                })),
                        )
                        .child(
                            Button::new("empty-show-all")
                                .ghost()
                                .label(tr("Show all assets"))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.selection = SidebarSelection::All;
                                    this.compact_navigation_open = false;
                                    this.save_preferences();
                                    cx.notify();
                                })),
                        ),
                )
                .into_any_element();
        }

        let viewport_width = window.viewport_size().width.as_f32();
        let compact_chrome = viewport_width < 1360.0;
        let sidebar_width = if self.show_sidebar {
            if viewport_width < 960.0 { 60.0 } else { 240.0 }
        } else {
            0.0
        };
        let inline_inspector_width =
            if self.show_inspector && self.selected().is_some() && viewport_width >= 960.0 {
                if compact_chrome { 272.0 } else { 288.0 }
            } else {
                0.0
            };
        let panel_width = sidebar_width + inline_inspector_width;
        let available_width = (viewport_width - panel_width).max(220.0);
        match self.layout_mode {
            LayoutMode::Grid => {
                let column_count = ((available_width - 32.0) / (self.card_width + 12.0))
                    .floor()
                    .max(1.0) as usize;
                let row_height = self.card_width * 0.727 + self.card_details_height();
                let grid_assets = assets.to_vec();
                let row_count = grid_assets.len().div_ceil(column_count);
                div()
                    .size_full()
                    .p_4()
                    .child(
                        uniform_list(
                            "asset-grid-rows",
                            row_count,
                            cx.processor(move |this, range: std::ops::Range<usize>, _, cx| {
                                range
                                    .map(|row_index| {
                                        let start = row_index * column_count;
                                        let end =
                                            ((row_index + 1) * column_count).min(grid_assets.len());
                                        h_flex()
                                            .id(("asset-grid-row", row_index))
                                            .h(px(row_height))
                                            .gap_3()
                                            .children((start..end).filter_map(|index| {
                                                grid_assets
                                                    .get(index)
                                                    .cloned()
                                                    .map(|asset| this.asset_card(asset, index, cx))
                                            }))
                                            .into_any_element()
                                    })
                                    .collect::<Vec<_>>()
                            }),
                        )
                        .size_full(),
                    )
                    .into_any_element()
            }
            LayoutMode::Waterfall => {
                let column_count =
                    (((available_width - 32.0) / (self.card_width + 12.0)).floor() as usize).max(2);
                let band_height = 720.0_f32;
                let gap = 12.0_f32;
                let mut column_heights = vec![0.0_f32; column_count];
                let mut positioned = Vec::with_capacity(assets.len());
                for (index, asset) in assets.iter().cloned().enumerate() {
                    let ratio = match (asset.width, asset.height) {
                        (Some(width), Some(height)) if width > 0 => height as f32 / width as f32,
                        _ => 0.727,
                    };
                    let art_height = (self.card_width * ratio).clamp(104.0, 320.0);
                    let estimated = art_height + self.card_details_height();
                    let column = column_heights
                        .iter()
                        .enumerate()
                        .min_by(|(_, a), (_, b)| a.total_cmp(b))
                        .map(|(index, _)| index)
                        .unwrap_or(0);
                    let top = column_heights[column];
                    column_heights[column] += estimated + gap;
                    positioned.push((index, asset, column, top, estimated));
                }
                let content_height = column_heights.iter().copied().fold(0.0, f32::max);
                let row_count = ((content_height / band_height).ceil() as usize).max(1);
                let mut rows: Vec<Vec<(usize, Asset, usize, f32, f32)>> =
                    vec![Vec::new(); row_count];
                for item in positioned {
                    let band = ((item.3 / band_height).floor() as usize).min(row_count - 1);
                    rows[band].push(item);
                }
                let mut hasher = DefaultHasher::new();
                assets.len().hash(&mut hasher);
                self.card_width.to_bits().hash(&mut hasher);
                column_count.hash(&mut hasher);
                for asset in assets.iter() {
                    asset.id.hash(&mut hasher);
                    asset.width.hash(&mut hasher);
                    asset.height.hash(&mut hasher);
                }
                let signature = hasher.finish();
                if self.waterfall_layout_signature.get() != signature {
                    self.waterfall_list_state.reset(row_count);
                    self.waterfall_layout_signature.set(signature);
                }
                let state = self.waterfall_list_state.clone();
                div()
                    .size_full()
                    .p_4()
                    .child(
                        gpui::list(
                            state,
                            cx.processor(move |this, row_index, _, cx| {
                                rows.get(row_index)
                                    .map(|row: &Vec<(usize, Asset, usize, f32, f32)>| {
                                        div()
                                            .relative()
                                            .w_full()
                                            .h(px(band_height))
                                            .children(row.iter().cloned().map(
                                                |(index, asset, column, top, _)| {
                                                    div()
                                                        .absolute()
                                                        .left(px(
                                                            column as f32 * (this.card_width + gap)
                                                        ))
                                                        .top(px(
                                                            top - row_index as f32 * band_height
                                                        ))
                                                        .child(this.asset_card(asset, index, cx))
                                                        .into_any_element()
                                                },
                                            ))
                                            .into_any_element()
                                    })
                                    .unwrap_or_else(|| div().into_any_element())
                            }),
                        )
                        .size_full(),
                    )
                    .into_any_element()
            }
            LayoutMode::Justified => {
                let target_art_height = (self.card_width * 0.68).clamp(96.0, 176.0);
                let mut rows: Vec<Vec<(usize, Asset, f32)>> = vec![Vec::new()];
                let mut row_ratio = 0.0_f32;
                for (index, asset) in assets.iter().cloned().enumerate() {
                    let ratio = match (asset.width, asset.height) {
                        (Some(width), Some(height)) if width > 0 && height > 0 => {
                            (width as f32 / height as f32).clamp(0.45, 3.2)
                        }
                        _ => 1.375,
                    };
                    if row_ratio * target_art_height > available_width - 52.0
                        && !rows.last().is_none_or(|row| row.is_empty())
                    {
                        rows.push(Vec::new());
                        row_ratio = 0.0;
                    }
                    row_ratio += ratio;
                    rows.last_mut().unwrap().push((index, asset, ratio));
                }
                rows.retain(|row| !row.is_empty());
                let row_height = target_art_height + self.card_details_height();
                let row_count = rows.len();
                div()
                    .size_full()
                    .p_5()
                    .child(
                        uniform_list(
                            "asset-justified-rows",
                            row_count,
                            cx.processor(move |this, range: std::ops::Range<usize>, _, cx| {
                                range
                                    .filter_map(|row_index| {
                                        rows.get(row_index).map(|row| {
                                            let total_ratio: f32 =
                                                row.iter().map(|(_, _, ratio)| ratio).sum();
                                            let row_width = (available_width - 32.0).max(240.0);
                                            let gap_width =
                                                16.0 * row.len().saturating_sub(1) as f32;
                                            h_flex()
                                                .id(("asset-justified-row", row_index))
                                                .h(px(row_height))
                                                .w_full()
                                                .gap_3()
                                                .children(row.iter().cloned().map(
                                                    |(index, asset, ratio)| {
                                                        this.asset_card_layout(
                                                            asset,
                                                            index,
                                                            px(((row_width - gap_width) * ratio
                                                                / total_ratio)
                                                                .max(32.0)),
                                                            px(target_art_height),
                                                            None,
                                                            cx,
                                                        )
                                                    },
                                                ))
                                                .into_any_element()
                                        })
                                    })
                                    .collect::<Vec<_>>()
                            }),
                        )
                        .size_full(),
                    )
                    .into_any_element()
            }
            LayoutMode::List => {
                let list_assets = assets.to_vec();
                div()
                    .size_full()
                    .p_2()
                    .child(
                        uniform_list(
                            "asset-list-rows",
                            list_assets.len(),
                            cx.processor(move |this, range: std::ops::Range<usize>, _, cx| {
                                range
                                    .filter_map(|index| {
                                        list_assets
                                            .get(index)
                                            .cloned()
                                            .map(|asset| this.asset_list_row(asset, index, cx))
                                    })
                                    .collect::<Vec<_>>()
                            }),
                        )
                        .size_full(),
                    )
                    .into_any_element()
            }
        }
    }

    pub(crate) fn asset_list_row(
        &self,
        asset: Asset,
        index: usize,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let id = asset.id.clone();
        let selected = self.selected_asset.as_ref() == Some(&asset.id)
            || self.selected_assets.contains(&asset.id);
        let title = asset.name.clone();
        let mut drag_ids = self.selected_ids();
        if !drag_ids.iter().any(|id| id == &asset.id) {
            drag_ids.clear();
            drag_ids.push(asset.id.clone());
        }
        let drag = AssetDrag::new(drag_ids, index, title.clone());
        let drop_target_id = asset.id.clone();
        let dimensions = match (asset.width, asset.height) {
            (Some(width), Some(height)) => format!("{width}×{height}"),
            _ => "—".into(),
        };
        h_flex()
            .id(("asset-list", index))
            .role(Role::Button)
            .aria_label(format!("{} {}", title, dimensions))
            .aria_selected(selected)
            .tab_index(0)
            .focus(|row| row.border_color(rgb(0x2f68dd)))
            .w_full()
            .h(px(64.0))
            .px_2()
            .rounded_lg()
            .items_center()
            .gap_3()
            .bg(rgb(th(0xffffff, 0x24262d)))
            .border_1()
            .border_color(if selected {
                rgb(0x2f68dd)
            } else {
                rgb(th(0xe5e6eb, 0x343842))
            })
            .cursor_pointer()
            .hover(|this| this.border_color(rgb(0xaeb8c8)).shadow_sm())
            .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                let modifiers = event.modifiers();
                this.select_asset(
                    id.clone(),
                    modifiers.control || modifiers.platform,
                    modifiers.shift,
                    window,
                    cx,
                );
                if event.click_count() >= 2 {
                    this.preview_open = true;
                    cx.notify();
                }
            }))
            .on_key_down(cx.listener({
                let key_id = asset.id.clone();
                move |this, event: &gpui::KeyDownEvent, window, cx| {
                    if matches!(event.keystroke.key.as_str(), "enter" | "space") {
                        this.select_asset(key_id.clone(), false, false, window, cx);
                        if event.keystroke.key == "space" {
                            this.preview_open = true;
                            cx.notify();
                        }
                    }
                }
            }))
            .on_drag(drag, |info, position, _, cx| {
                cx.new(|_| info.clone().position(position))
            })
            .on_drop(cx.listener(move |this, drag: &AssetDrag, _, cx| {
                this.reorder_manual_assets(
                    drag.asset_ids.clone(),
                    drag.source_index,
                    drop_target_id.clone(),
                    cx,
                );
            }))
            .on_mouse_down(
                gpui::MouseButton::Right,
                cx.listener({
                    let id = asset.id.clone();
                    move |this, event: &gpui::MouseDownEvent, window, cx| {
                        this.open_asset_context_menu(id.clone(), event.position, window, cx);
                    }
                }),
            )
            .child(artwork(
                &asset,
                px(48.0),
                px(48.0),
                false,
                self.thumbnail_background,
            ))
            .child(
                v_flex()
                    .w(px(270.0))
                    .gap(px(2.0))
                    .child(
                        div()
                            .text_sm()
                            .font_weight(FontWeight::MEDIUM)
                            .text_ellipsis()
                            .child(asset.name.clone()),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(rgb(th(0x626873, 0xa3a9b4)))
                            .child(format!("{} · {}", tr(asset.kind()), dimensions)),
                    ),
            )
            .child(
                div()
                    .flex_1()
                    .text_xs()
                    .text_color(rgb(th(0x6f7480, 0x969da8)))
                    .text_ellipsis()
                    .child(if asset.tags.is_empty() {
                        "No tags".into()
                    } else {
                        asset.tags.join(", ")
                    }),
            )
            .child(
                div()
                    .w(px(74.0))
                    .text_xs()
                    .text_color(rgb(th(0x626873, 0xa3a9b4)))
                    .child(format_size(asset.size_bytes)),
            )
            .child(
                div()
                    .w(px(44.0))
                    .text_xs()
                    .text_color(rgb(th(0x626873, 0xa3a9b4)))
                    .child(format!("{}★", asset.rating)),
            )
            .into_any_element()
    }

    pub(crate) fn inspector(&self, compact_chrome: bool, cx: &mut Context<Self>) -> AnyElement {
        let panel_width = if compact_chrome { 272.0 } else { 288.0 };
        let content_width = panel_width - 34.0;
        let panel = v_flex()
            .id("inspector-panel")
            .w(px(panel_width))
            .h_full()
            .flex_shrink_0()
            .bg(rgb(th(0xfbfbfc, 0x24262d)))
            .border_l_1()
            .border_color(rgb(th(0xe2e3e8, 0x3a3e47)))
            .p_4()
            .gap_4()
            .overflow_y_scroll()
            .children(if compact_chrome {
                vec![
                    h_flex()
                        .w_full()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .text_sm()
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(tr("Inspector")),
                        )
                        .child(
                            Button::new("close-inspector-drawer")
                                .ghost()
                                .xsmall()
                                .label(tr("Close"))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.show_inspector = false;
                                    this.save_preferences();
                                    cx.notify();
                                })),
                        )
                        .into_any_element(),
                ]
            } else {
                Vec::new()
            });

        let Some(asset) = self.selected().cloned() else {
            return panel
                .items_center()
                .justify_center()
                .child(
                    div()
                        .text_sm()
                        .text_color(rgb(th(0x626873, 0xa3a9b4)))
                        .text_center()
                        .child(tr(
                            "Select an asset to inspect metadata, tags, folders, notes and rating.",
                        )),
                )
                .into_any_element();
        };

        let preview = artwork(
            &asset,
            px(content_width),
            px(190.0),
            false,
            self.thumbnail_background,
        );
        let dimensions = match (asset.width, asset.height) {
            (Some(width), Some(height)) => format!("{width}×{height}"),
            _ => "—".into(),
        };
        let id = asset.id.clone();
        let in_trash = asset.trashed;
        let selection_count = self.selected_ids().len();
        let comments = self
            .library
            .as_ref()
            .and_then(|library| library.comments(&asset.id).ok())
            .unwrap_or_default();
        let tag_query = self.tag_input.read(cx).value().trim().to_lowercase();
        let tag_suggestions = if tag_query.is_empty() {
            self.recent_tags
                .iter()
                .filter(|tag| !asset.tags.iter().any(|existing| existing == *tag))
                .take(8)
                .cloned()
                .collect::<Vec<_>>()
        } else {
            self.tag_counts()
                .into_iter()
                .filter(|(tag, _)| {
                    tag.to_lowercase().contains(&tag_query)
                        && !asset.tags.iter().any(|existing| existing == tag)
                })
                .take(8)
                .map(|(tag, _)| tag)
                .collect::<Vec<_>>()
        };
        let folder_query = self.folder_input.read(cx).value().trim().to_lowercase();
        let folder_suggestions = if folder_query.is_empty() {
            Vec::new()
        } else {
            let locked_folders = self.locked_folder_names();
            self.folder_counts()
                .into_iter()
                .filter(|(folder, _)| {
                    !locked_folders.iter().any(|locked| {
                        folder == locked
                            || folder
                                .strip_prefix(locked)
                                .is_some_and(|rest| rest.starts_with('/'))
                    }) && folder.to_lowercase().contains(&folder_query)
                        && !asset.folders.iter().any(|existing| existing == folder)
                })
                .take(4)
                .map(|(folder, _)| folder)
                .collect::<Vec<_>>()
        };
        let open_asset = asset.clone();
        let playable = asset.is_audio() || asset.is_video();
        let plugin_page = aerie::plugins::preview_page_for_extension(&asset.extension, "viewer")
            .or_else(|| aerie::plugins::preview_page_for_extension(&asset.extension, "inspector"));
        let font_active = asset.is_font()
            && dirs::home_dir().is_some_and(|home| {
                home.join(".local/share/fonts/aerie")
                    .join(format!("{}.{}", asset.id, asset.extension))
                    .exists()
            });
        let pin_label = self.selected_folder_entry().map(|entry| {
            let ids = self.selected_ids();
            if !ids.is_empty()
                && ids.iter().all(|id| {
                    self.assets
                        .iter()
                        .find(|asset| asset.id == *id)
                        .is_some_and(|asset| asset.pinned.contains_key(&entry.id))
                })
            {
                "Unpin"
            } else {
                "Pin"
            }
        });
        let (asset_can_undo_edit, asset_can_redo_edit) = if asset.is_image() {
            self.library
                .as_ref()
                .and_then(|library| library.image_edit_history_state(&asset.id).ok())
                .unwrap_or((false, false))
        } else {
            (false, false)
        };
        let can_undo_edit = asset_can_undo_edit || !self.operation_undo.is_empty();
        let can_redo_edit = asset_can_redo_edit || !self.operation_redo.is_empty();

        panel
            .child(
                div()
                    .w(px(content_width))
                    .h(px(190.0))
                    .flex_shrink_0()
                    .rounded_md()
                    .overflow_hidden()
                    .bg(rgb(th(0xe8e9ed, 0x33363e)))
                    .child(preview),
            )
            .child(
                v_flex()
                    .gap(px(3.0))
                    .child(
                        div()
                            .text_lg()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgb(th(0x20232a, 0xe8eaf0)))
                            .text_ellipsis()
                            .child(asset.name.clone()),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(rgb(th(0x626873, 0x9aa1ad)))
                            .child(format!(
                                "{} · {} · {}{}",
                                tr(asset.kind()),
                                asset.extension.to_uppercase(),
                                format_size(asset.size_bytes),
                                if selection_count > 1 {
                                    if interface_language().name() == "RU" {
                                        format!(" · выбрано: {selection_count}")
                                    } else {
                                        format!(" · {selection_count} selected")
                                    }
                                } else {
                                    String::new()
                                }
                            )),
                    ),
            )
            .child(h_flex().h(px(18.0)).items_center().gap_2().children(
                asset.palette.iter().take(6).filter_map(|color| {
                    parse_hex(color).map(|parsed| {
                        div()
                            .size(px(16.0))
                            .rounded_full()
                            .bg(rgb(parsed))
                            .border_1()
                            .border_color(rgb(th(0xd8dbe1, 0x4a505a)))
                            .into_any_element()
                    })
                }),
            ))
            .child(
                v_flex()
                    .gap_2()
                    .child(section_label(tr("Rename")))
                    .child(Input::new(&self.rename_input).small())
                    .child(
                        Button::new("rename-assets")
                            .secondary()
                            .xsmall()
                            .label(tr("Apply rename"))
                            .on_click(cx.listener(|this, _, _, cx| this.rename_selected(cx))),
                    ),
            )
            .child(v_flex().gap_2().child(section_label(tr("Rating"))).child(
                h_flex().gap_1().children((1..=5).map(|rating| {
                    let active = asset.rating >= rating;
                    div()
                        .id(("rating", rating as usize))
                        .role(Role::Button)
                        .aria_label(format!("Set rating {rating} of 5"))
                        .aria_selected(active)
                        .tab_index(0)
                        .focus(|dot| dot.border_color(rgb(0x2f68dd)))
                        .size(px(22.0))
                        .rounded_full()
                        .border_1()
                        .border_color(if active {
                            rgb(0xe2a917)
                        } else {
                            rgb(th(0xd8dbe1, 0x454b58))
                        })
                        .bg(if active {
                            rgb(0xffc94d)
                        } else {
                            rgb(th(0xf6f7f9, 0x24272e))
                        })
                        .cursor_pointer()
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.mutate_selected(cx, |asset| {
                                asset.rating = if asset.rating == rating { 0 } else { rating };
                            });
                        }))
                        .on_key_down(cx.listener(move |this, event: &gpui::KeyDownEvent, _, cx| {
                            if matches!(event.keystroke.key.as_str(), "enter" | "space") {
                                this.mutate_selected(cx, |asset| {
                                    asset.rating = if asset.rating == rating { 0 } else { rating };
                                });
                            }
                        }))
                })),
            ))
            .child(
                v_flex()
                    .gap_2()
                    .child(section_label(tr("Tags")))
                    .child(self.editable_badges(asset.tags.clone(), true, 0xe8eefc, 0x1d4fbe, cx))
                    .child(Input::new(&self.tag_input).small())
                    .children(
                        (tag_query.is_empty() && !tag_suggestions.is_empty()).then(|| {
                            div()
                                .text_xs()
                                .text_color(rgb(th(0x626873, 0xa3a9b4)))
                                .child(tr("Recent tags"))
                                .into_any_element()
                        }),
                    )
                    .child(
                        h_flex()
                            .gap_1()
                            .flex_wrap()
                            .children(tag_suggestions.into_iter().map(|tag| {
                                let value = tag.clone();
                                let value_click = value.clone();
                                div()
                                    .id(SharedString::from(format!("tag-suggestion-{tag}")))
                                    .role(Role::Button)
                                    .aria_label(format!("Add tag {tag}"))
                                    .tab_index(0)
                                    .focus(|chip| chip.bg(rgb(th(0xdfe8fa, 0x2d466f))))
                                    .px_2()
                                    .h(px(22.0))
                                    .rounded_full()
                                    .flex()
                                    .items_center()
                                    .bg(rgb(th(0xeef2fb, 0x2d3749)))
                                    .text_xs()
                                    .text_color(rgb(th(0x3866b8, 0x8fb5ff)))
                                    .cursor_pointer()
                                    .hover(|row| row.bg(rgb(th(0xdfe8fa, 0x2d466f))))
                                    .child(tag)
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.add_tag_value(value_click.clone(), cx)
                                    }))
                                    .on_key_down(cx.listener(
                                        move |this, event: &gpui::KeyDownEvent, _, cx| {
                                            if matches!(
                                                event.keystroke.key.as_str(),
                                                "enter" | "space"
                                            ) {
                                                this.add_tag_value(value.clone(), cx);
                                            }
                                        },
                                    ))
                                    .into_any_element()
                            })),
                    )
                    .child(
                        h_flex()
                            .gap_1()
                            .flex_wrap()
                            .child(
                                Button::new("add-tag")
                                    .secondary()
                                    .xsmall()
                                    .label(tr("Add"))
                                    .on_click(
                                        cx.listener(|this, _, window, cx| this.add_tag(window, cx)),
                                    ),
                            )
                            .child(
                                Button::new("copy-tags")
                                    .ghost()
                                    .xsmall()
                                    .label(tr("Copy"))
                                    .on_click(cx.listener(|this, _, _, cx| this.copy_tags(cx))),
                            )
                            .child(
                                Button::new("paste-tags")
                                    .ghost()
                                    .xsmall()
                                    .label(tr("Paste"))
                                    .on_click(cx.listener(|this, _, _, cx| this.paste_tags(cx))),
                            )
                            .child(
                                Button::new("clear-tags")
                                    .ghost()
                                    .xsmall()
                                    .label(tr("Clear"))
                                    .on_click(cx.listener(|this, _, _, cx| this.clear_tags(cx))),
                            ),
                    ),
            )
            .child(
                v_flex()
                    .gap_2()
                    .child(section_label(tr("Folders")))
                    .child(self.editable_badges(
                        asset.folders.clone(),
                        false,
                        0xeaf6ec,
                        0x27723a,
                        cx,
                    ))
                    .child(Input::new(&self.folder_input).small())
                    .child(h_flex().gap_1().flex_wrap().children(
                        folder_suggestions.into_iter().map(|folder| {
                            let value = folder.clone();
                            let value_key = folder.clone();
                            div()
                                .id(SharedString::from(format!("folder-suggestion-{folder}")))
                                .role(Role::Button)
                                .aria_label(format!("Add folder {folder}"))
                                .tab_index(0)
                                .focus(|chip| chip.bg(rgb(th(0xdff0e5, 0x214733))))
                                .px_2()
                                .h(px(22.0))
                                .rounded_full()
                                .flex()
                                .items_center()
                                .bg(rgb(th(0xecf6ef, 0x1d3a2b)))
                                .text_xs()
                                .text_color(rgb(th(0x317346, 0x9fdfba)))
                                .cursor_pointer()
                                .hover(|row| row.bg(rgb(th(0xdff0e5, 0x214733))))
                                .child(folder)
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.add_folder_value(value.clone(), cx)
                                }))
                                .on_key_down(cx.listener(
                                    move |this, event: &gpui::KeyDownEvent, _, cx| {
                                        if matches!(event.keystroke.key.as_str(), "enter" | "space")
                                        {
                                            this.add_folder_value(value_key.clone(), cx);
                                        }
                                    },
                                ))
                                .into_any_element()
                        }),
                    ))
                    .child(
                        h_flex()
                            .gap_1()
                            .flex_wrap()
                            .child(
                                Button::new("add-folder")
                                    .secondary()
                                    .xsmall()
                                    .label(tr("Add"))
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.add_folder(window, cx)
                                    })),
                            )
                            .child(
                                Button::new("move-folder")
                                    .outline()
                                    .xsmall()
                                    .label(tr("Move"))
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.move_to_folder(window, cx)
                                    })),
                            )
                            .child(
                                Button::new("copy-folders")
                                    .ghost()
                                    .xsmall()
                                    .label(tr("Copy"))
                                    .on_click(cx.listener(|this, _, _, cx| this.copy_folders(cx))),
                            )
                            .child(
                                Button::new("paste-folders")
                                    .ghost()
                                    .xsmall()
                                    .label(tr("Paste"))
                                    .on_click(cx.listener(|this, _, _, cx| this.paste_folders(cx))),
                            )
                            .child(
                                Button::new("clear-folders")
                                    .ghost()
                                    .xsmall()
                                    .label(tr("Clear"))
                                    .on_click(cx.listener(|this, _, _, cx| this.clear_folders(cx))),
                            )
                            .children(if matches!(self.selection, SidebarSelection::Folder(_)) {
                                vec![
                                    Button::new("set-folder-cover")
                                        .ghost()
                                        .xsmall()
                                        .label(tr("Set cover"))
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.set_selected_folder_cover(cx)
                                        }))
                                        .into_any_element(),
                                ]
                            } else {
                                Vec::new()
                            })
                            .children(pin_label.map(|label| {
                                Button::new("toggle-pin")
                                    .ghost()
                                    .xsmall()
                                    .label(label)
                                    .on_click(
                                        cx.listener(|this, _, _, cx| this.toggle_pin_selected(cx)),
                                    )
                                    .into_any_element()
                            })),
                    ),
            )
            .child(
                v_flex()
                    .gap_2()
                    .child(section_label(tr("Source URL")))
                    .child(Input::new(&self.url_edit_input).small())
                    .child(
                        h_flex()
                            .gap_1()
                            .flex_wrap()
                            .child(
                                Button::new("save-source-url")
                                    .secondary()
                                    .xsmall()
                                    .label(tr("Save URL"))
                                    .on_click(
                                        cx.listener(|this, _, _, cx| this.save_selected_url(cx)),
                                    ),
                            )
                            .child(
                                Button::new("clear-source-url")
                                    .ghost()
                                    .xsmall()
                                    .label(tr("Clear"))
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.clear_selected_url(window, cx)
                                    })),
                            )
                            .child(
                                Button::new("open-source-url")
                                    .ghost()
                                    .xsmall()
                                    .label(tr("Open"))
                                    .disabled(asset.url.trim().is_empty())
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        if let Some(asset) = this.selected().cloned() {
                                            if let Some(url) = asset_bookmark_url(&asset) {
                                                cx.open_url(&url);
                                                this.status =
                                                    format!("Opened source link · {}", asset.name);
                                                cx.notify();
                                            }
                                        }
                                    })),
                            ),
                    ),
            )
            .child(
                v_flex()
                    .gap_2()
                    .child(section_label(tr("Annotation")))
                    .child(Input::new(&self.notes_input).small())
                    .child(
                        Button::new("save-note")
                            .secondary()
                            .xsmall()
                            .label(tr("Save note"))
                            .on_click(cx.listener(|this, _, _, cx| this.save_notes(cx))),
                    ),
            )
            .child(
                v_flex()
                    .gap_2()
                    .child(section_label(tr("Comments")))
                    .children(if comments.is_empty() {
                        vec![
                            div()
                                .text_xs()
                                .text_color(rgb(th(0x626873, 0xa6adb8)))
                                .child(tr("No comments yet"))
                                .into_any_element(),
                        ]
                    } else {
                        comments
                            .iter()
                            .map(|comment| {
                                let comment_duration = comment.duration;
                                v_flex()
                                    .gap(px(2.0))
                                    .p_2()
                                    .rounded_md()
                                    .bg(rgb(th(0xf3f4f7, 0x292c33)))
                                    .child(div().text_sm().child(comment.text.clone()))
                                    .child(
                                        h_flex()
                                            .items_center()
                                            .justify_between()
                                            .child(
                                                div()
                                                    .id(SharedString::from(format!(
                                                        "comment-time-{}",
                                                        comment.id
                                                    )))
                                                    .text_xs()
                                                    .text_color(rgb(th(0x878d98, 0xa3a9b4)))
                                                    .cursor_pointer()
                                                    .hover(|row| {
                                                        row.text_color(rgb(th(0x3866b8, 0x8fb5ff)))
                                                    })
                                                    .child(format!(
                                                        "{}{}",
                                                        comment
                                                            .duration
                                                            .map(|duration| format!(
                                                                "{} · ",
                                                                format_duration(duration)
                                                            ))
                                                            .unwrap_or_default(),
                                                        comment.created_at.format("%Y/%m/%d %H:%M")
                                                    ))
                                                    .on_click(cx.listener(
                                                        move |this, _, _, cx| {
                                                            if let Some(duration) = comment_duration
                                                            {
                                                                this.seek_playback_position(
                                                                    duration, cx,
                                                                );
                                                            }
                                                        },
                                                    )),
                                            )
                                            .child(
                                                h_flex()
                                                    .gap_1()
                                                    .child(
                                                        Button::new(SharedString::from(format!(
                                                            "edit-comment-{}",
                                                            comment.id
                                                        )))
                                                        .ghost()
                                                        .xsmall()
                                                        .label(tr("Edit"))
                                                        .on_click(cx.listener({
                                                            let id = comment.id.clone();
                                                            let text = comment.text.clone();
                                                            move |this, _, window, cx| {
                                                                this.edit_comment(
                                                                    id.clone(),
                                                                    text.clone(),
                                                                    window,
                                                                    cx,
                                                                )
                                                            }
                                                        })),
                                                    )
                                                    .child(
                                                        Button::new(SharedString::from(format!(
                                                            "remove-comment-{}",
                                                            comment.id
                                                        )))
                                                        .ghost()
                                                        .xsmall()
                                                        .label(tr("Delete"))
                                                        .on_click(cx.listener({
                                                            let id = comment.id.clone();
                                                            move |this, _, _, cx| {
                                                                this.remove_comment(id.clone(), cx)
                                                            }
                                                        })),
                                                    ),
                                            ),
                                    )
                                    .into_any_element()
                            })
                            .collect::<Vec<_>>()
                    })
                    .child(Input::new(&self.comment_input).small())
                    .child(
                        Button::new("add-comment")
                            .secondary()
                            .xsmall()
                            .label(if self.editing_comment.is_some() {
                                tr("Update comment")
                            } else {
                                tr("Add comment")
                            })
                            .on_click(
                                cx.listener(|this, _, window, cx| this.add_comment(window, cx)),
                            ),
                    ),
            )
            .child(
                v_flex()
                    .gap(px(5.0))
                    .child(section_label(tr("Metadata")))
                    .child(meta_row(tr("Dimensions"), dimensions))
                    .child(meta_row("Size", format_size(asset.size_bytes)))
                    .children(asset.duration_seconds.map(|duration| {
                        meta_row(tr("Duration"), format_duration(duration)).into_any_element()
                    }))
                    .children(
                        asset
                            .bpm
                            .map(|bpm| meta_row("BPM", format!("{bpm:.0}")).into_any_element()),
                    )
                    .children(
                        asset
                            .camera
                            .clone()
                            .map(|camera| meta_row(tr("Camera"), camera).into_any_element()),
                    )
                    .children(
                        asset
                            .iso
                            .map(|iso| meta_row("ISO", format!("{iso:.0}")).into_any_element()),
                    )
                    .children(asset.aperture.map(|aperture| {
                        meta_row(tr("Aperture"), format!("f/{aperture:.1}")).into_any_element()
                    }))
                    .children(asset.focal_length.map(|focal| {
                        meta_row(tr("Focal length"), format!("{focal:.1} mm")).into_any_element()
                    }))
                    .children(asset.shutter_speed.map(|shutter| {
                        meta_row(tr("Shutter"), format!("1/{shutter:.0} s")).into_any_element()
                    }))
                    .children(asset.captured_at.map(|captured| {
                        meta_row(
                            tr("Captured"),
                            captured.format("%Y/%m/%d %H:%M").to_string(),
                        )
                        .into_any_element()
                    }))
                    .child(meta_row(tr("Format"), asset.extension.to_uppercase()))
                    .children(
                        asset.attribution.as_ref().map(|value| {
                            meta_row(tr("Attribution"), value.clone()).into_any_element()
                        }),
                    )
                    .children(
                        asset
                            .license
                            .as_ref()
                            .map(|value| meta_row(tr("License"), value.clone()).into_any_element()),
                    )
                    .child(meta_row(
                        tr("Imported"),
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
                    .flex_wrap()
                    .child(
                        Button::new("export-file")
                            .outline()
                            .xsmall()
                            .label(tr("Export"))
                            .on_click(cx.listener(|this, _, _, cx| this.export_selected(cx))),
                    )
                    .child(
                        Button::new("open-file")
                            .outline()
                            .xsmall()
                            .label(tr("Open"))
                            .on_click(cx.listener(move |_, _, _, cx| {
                                open_asset_externally(&open_asset, cx);
                            })),
                    )
                    .children(plugin_page.clone().into_iter().map(|hook| {
                        let api_port = self.api_port;
                        let asset_id = asset.id.clone();
                        Button::new("plugin-preview-page")
                            .outline()
                            .xsmall()
                            .label(tr("Plugin view"))
                            .on_click(cx.listener(move |_, _, _, cx| {
                                let Some(port) = api_port else {
                                    return;
                                };
                                if let Some(url) =
                                    api::isolated_plugin_url(&hook.directory_name, &hook.path, port)
                                {
                                    cx.open_url(&format!("{url}?itemId={asset_id}"));
                                }
                            }))
                    }))
                    .children(if playable {
                        vec![
                            Button::new("play-file")
                                .outline()
                                .xsmall()
                                .label(
                                    if self.playback_asset.as_deref() == Some(asset.id.as_str()) {
                                        if asset.is_video() {
                                            if self.video_playing {
                                                "Pause"
                                            } else {
                                                "Resume"
                                            }
                                        } else if self
                                            .audio_sink
                                            .as_ref()
                                            .is_some_and(|sink| sink.is_paused())
                                        {
                                            "Resume"
                                        } else {
                                            "Pause"
                                        }
                                    } else if self.video_preparing.as_deref()
                                        == Some(asset.id.as_str())
                                    {
                                        "Preparing"
                                    } else {
                                        "Play"
                                    },
                                )
                                .on_click(cx.listener(|this, _, _, cx| this.toggle_playback(cx)))
                                .into_any_element(),
                        ]
                    } else {
                        Vec::new()
                    })
                    .children(
                        if asset.is_audio()
                            && self.playback_asset.as_deref() == Some(asset.id.as_str())
                        {
                            let position = self
                                .audio_sink
                                .as_ref()
                                .map(|sink| sink.get_pos().as_secs_f64())
                                .unwrap_or(0.0);
                            let volume = self
                                .audio_sink
                                .as_ref()
                                .map(|sink| sink.volume())
                                .unwrap_or(1.0);
                            let progress = asset
                                .duration_seconds
                                .filter(|duration| *duration > 0.0)
                                .map(|duration| (position / duration).clamp(0.0, 1.0))
                                .unwrap_or(0.0);
                            vec![
                                {
                                    let bounds_cell = self.audio_progress_bounds.clone();
                                    let click_bounds = self.audio_progress_bounds.clone();
                                    div()
                                        .relative()
                                        .w(px(140.0))
                                        .h(px(7.0))
                                        .rounded_full()
                                        .bg(rgb(th(0xe2e5eb, 0x3a3e47)))
                                        .cursor_pointer()
                                        .on_mouse_down(
                                            gpui::MouseButton::Left,
                                            cx.listener(
                                                move |this, event: &gpui::MouseDownEvent, _, cx| {
                                                    let fraction = click_bounds
                                                        .borrow()
                                                        .map(|bounds| {
                                                            (event.position.x.as_f32()
                                                                - bounds.origin.x.as_f32())
                                                                / bounds
                                                                    .size
                                                                    .width
                                                                    .as_f32()
                                                                    .max(1.0)
                                                        })
                                                        .unwrap_or(0.0);
                                                    this.seek_audio_fraction(fraction as f64, cx);
                                                },
                                            ),
                                        )
                                        .child(
                                            div()
                                                .w(px((140.0 * progress as f32).max(2.0)))
                                                .h_full()
                                                .rounded_full()
                                                .bg(rgb(0x2f68dd)),
                                        )
                                        .child(
                                            canvas(
                                                move |bounds, _, _| {
                                                    *bounds_cell.borrow_mut() = Some(bounds);
                                                },
                                                |_, _, _, _| {},
                                            )
                                            .absolute()
                                            .inset_0(),
                                        )
                                        .into_any_element()
                                },
                                Button::new("seek-back")
                                    .ghost()
                                    .xsmall()
                                    .label(tr("-10s"))
                                    .on_click(
                                        cx.listener(|this, _, _, cx| this.seek_audio(-10.0, cx)),
                                    )
                                    .into_any_element(),
                                Button::new("seek-forward")
                                    .ghost()
                                    .xsmall()
                                    .label(tr("+10s"))
                                    .on_click(
                                        cx.listener(|this, _, _, cx| this.seek_audio(10.0, cx)),
                                    )
                                    .into_any_element(),
                                Button::new("volume-down")
                                    .ghost()
                                    .xsmall()
                                    .label(tr("Vol-"))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.adjust_audio_volume(-0.1, cx)
                                    }))
                                    .into_any_element(),
                                Button::new("volume-up")
                                    .ghost()
                                    .xsmall()
                                    .label(tr("Vol+"))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.adjust_audio_volume(0.1, cx)
                                    }))
                                    .into_any_element(),
                                div()
                                    .text_xs()
                                    .text_color(rgb(th(0x626873, 0x9aa1ad)))
                                    .child(format!(
                                        "{} / {} · vol {:.0}%",
                                        format_duration(position),
                                        asset
                                            .duration_seconds
                                            .map(format_duration)
                                            .unwrap_or_else(|| "--:--".into()),
                                        volume * 100.0
                                    ))
                                    .into_any_element(),
                            ]
                        } else {
                            Vec::new()
                        },
                    )
                    .children(
                        if asset.is_video()
                            && self.playback_asset.as_deref() == Some(asset.id.as_str())
                            && self.video_frames.len() > 1
                        {
                            let position = self.video_position_seconds;
                            vec![
                                {
                                    let progress = asset
                                        .duration_seconds
                                        .filter(|duration| *duration > 0.0)
                                        .map(|duration| {
                                            (position / duration).clamp(0.0, 1.0) as f32
                                        })
                                        .unwrap_or(0.0);
                                    let bounds_cell = self.video_progress_bounds.clone();
                                    let click_bounds = self.video_progress_bounds.clone();
                                    div()
                                        .relative()
                                        .w(px(140.0))
                                        .h(px(7.0))
                                        .rounded_full()
                                        .bg(rgb(th(0xe2e5eb, 0x3a3e47)))
                                        .cursor_pointer()
                                        .on_mouse_down(
                                            gpui::MouseButton::Left,
                                            cx.listener(
                                                move |this, event: &gpui::MouseDownEvent, _, cx| {
                                                    let fraction = click_bounds
                                                        .borrow()
                                                        .map(|bounds| {
                                                            (event.position.x.as_f32()
                                                                - bounds.origin.x.as_f32())
                                                                / bounds
                                                                    .size
                                                                    .width
                                                                    .as_f32()
                                                                    .max(1.0)
                                                        })
                                                        .unwrap_or(0.0);
                                                    this.seek_video_fraction(fraction as f64, cx);
                                                },
                                            ),
                                        )
                                        .child(
                                            div()
                                                .w(px((140.0 * progress).max(2.0)))
                                                .h_full()
                                                .rounded_full()
                                                .bg(rgb(0x2f68dd)),
                                        )
                                        .child(
                                            canvas(
                                                move |bounds, _, _| {
                                                    *bounds_cell.borrow_mut() = Some(bounds);
                                                },
                                                |_, _, _, _| {},
                                            )
                                            .absolute()
                                            .inset_0(),
                                        )
                                        .into_any_element()
                                },
                                Button::new("video-seek-back")
                                    .ghost()
                                    .xsmall()
                                    .label(tr("-5s"))
                                    .on_click(
                                        cx.listener(|this, _, _, cx| this.seek_video(-5.0, cx)),
                                    )
                                    .into_any_element(),
                                Button::new("video-seek-forward")
                                    .ghost()
                                    .xsmall()
                                    .label(tr("+5s"))
                                    .on_click(
                                        cx.listener(|this, _, _, cx| this.seek_video(5.0, cx)),
                                    )
                                    .into_any_element(),
                                div()
                                    .text_xs()
                                    .text_color(rgb(th(0x626873, 0x9aa1ad)))
                                    .child(format!(
                                        "{} / {} · frame {}/{}",
                                        format_duration(position),
                                        asset
                                            .duration_seconds
                                            .map(format_duration)
                                            .unwrap_or_else(|| "--:--".into()),
                                        self.video_frame_index + 1,
                                        self.video_frames.len()
                                    ))
                                    .into_any_element(),
                            ]
                        } else {
                            Vec::new()
                        },
                    )
                    .children(if asset.is_image() {
                        vec![
                            Button::new("convert-webp")
                                .outline()
                                .xsmall()
                                .label(tr("WebP"))
                                .on_click(
                                    cx.listener(|this, _, _, cx| this.convert_selected_images(cx)),
                                )
                                .into_any_element(),
                            Button::new("rotate-left")
                                .ghost()
                                .xsmall()
                                .label(tr("Rotate left"))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.transform_selected_images("rotate270", cx)
                                }))
                                .into_any_element(),
                            Button::new("rotate-right")
                                .ghost()
                                .xsmall()
                                .label(tr("Rotate right"))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.transform_selected_images("rotate90", cx)
                                }))
                                .into_any_element(),
                            Button::new("flip-horizontal")
                                .ghost()
                                .xsmall()
                                .label(tr("Flip H"))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.transform_selected_images("flip-horizontal", cx)
                                }))
                                .into_any_element(),
                            Button::new("crop-square")
                                .ghost()
                                .xsmall()
                                .label(tr("Crop 1:1"))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.crop_selected_images_center(1, 1, cx)
                                }))
                                .into_any_element(),
                            Button::new("crop-wide")
                                .ghost()
                                .xsmall()
                                .label(tr("Crop 16:9"))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.crop_selected_images_center(16, 9, cx)
                                }))
                                .into_any_element(),
                            Button::new("undo-image-edit")
                                .ghost()
                                .xsmall()
                                .label(tr("Undo edit"))
                                .disabled(!can_undo_edit)
                                .on_click(
                                    cx.listener(|this, _, _, cx| this.undo_selected_image_edit(cx)),
                                )
                                .into_any_element(),
                            Button::new("redo-image-edit")
                                .ghost()
                                .xsmall()
                                .label(tr("Redo edit"))
                                .disabled(!can_redo_edit)
                                .on_click(
                                    cx.listener(|this, _, _, cx| this.redo_selected_image_edit(cx)),
                                )
                                .into_any_element(),
                        ]
                    } else {
                        Vec::new()
                    })
                    .children(if asset.is_font() {
                        vec![
                            Button::new("activate-font")
                                .outline()
                                .xsmall()
                                .label(if font_active {
                                    "Deactivate font"
                                } else {
                                    "Activate font"
                                })
                                .on_click(
                                    cx.listener(|this, _, _, cx| this.toggle_font_activation(cx)),
                                )
                                .into_any_element(),
                        ]
                    } else {
                        Vec::new()
                    })
                    .child(
                        h_flex()
                            .gap_1()
                            .child(
                                Button::new("copy-files")
                                    .ghost()
                                    .xsmall()
                                    .label(tr("Copy file"))
                                    .on_click(
                                        cx.listener(|this, _, _, cx| this.copy_selected_files(cx)),
                                    ),
                            )
                            .child(
                                Button::new("copy-paths")
                                    .ghost()
                                    .xsmall()
                                    .label(tr("Copy path"))
                                    .on_click(
                                        cx.listener(|this, _, _, cx| this.copy_selected_paths(cx)),
                                    ),
                            )
                            .child(
                                Button::new("copy-image")
                                    .ghost()
                                    .xsmall()
                                    .label(tr("Copy image"))
                                    .on_click(
                                        cx.listener(|this, _, _, cx| this.copy_selected_image(cx)),
                                    ),
                            )
                            .child(
                                Button::new("find-similar")
                                    .outline()
                                    .xsmall()
                                    .label(tr("Similar"))
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.find_similar_selected(window, cx)
                                    })),
                            ),
                    )
                    .child(
                        h_flex()
                            .gap_1()
                            .child(
                                Button::new("refresh-thumbnail")
                                    .ghost()
                                    .xsmall()
                                    .label(tr("Refresh thumb"))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.refresh_selected_thumbnail(cx)
                                    })),
                            )
                            .child(
                                Button::new("custom-thumbnail-clipboard")
                                    .ghost()
                                    .xsmall()
                                    .label(tr("Clipboard thumb"))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.set_custom_thumbnail_from_clipboard(cx)
                                    })),
                            )
                            .child(
                                Button::new("custom-thumbnail-video-frame")
                                    .ghost()
                                    .xsmall()
                                    .label(tr("Frame thumb"))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.set_video_frame_thumbnail(cx)
                                    })),
                            ),
                    )
                    .child(
                        Button::new("duplicate-file")
                            .outline()
                            .xsmall()
                            .label(tr("Duplicate"))
                            .on_click(cx.listener(|this, _, _, cx| this.duplicate_selected(cx))),
                    )
                    .child(
                        Button::new("trash-file")
                            .danger()
                            .xsmall()
                            .label(if in_trash {
                                tr("Restore")
                            } else {
                                tr("Move to trash")
                            })
                            .on_click(cx.listener(|this, _, _, cx| this.trash_or_restore(cx))),
                    )
                    .child(
                        Button::new("delete-file")
                            .danger()
                            .xsmall()
                            .label(tr("Delete"))
                            .disabled(!in_trash || !asset.trashed)
                            .on_click(
                                cx.listener(|this, _, _, cx| this.request_remove_forever(cx)),
                            ),
                    ),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(rgb(th(0x626873, 0xa6adb8)))
                    .child(format!("id {id}")),
            )
            .into_any_element()
    }
    pub(crate) fn compact_navigation_overlay(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.compact_navigation_open {
            return None;
        }
        Some(
            div()
                .id("compact-navigation-backdrop")
                .absolute()
                .inset_0()
                .flex()
                .bg(rgb(0x000000).opacity(0.24))
                .on_click(cx.listener(|this, _, window, cx| {
                    this.compact_navigation_open = false;
                    this.focus_handle.focus(window, cx);
                    cx.notify();
                }))
                .child(
                    v_flex()
                        .id("compact-navigation-panel")
                        .track_focus(&self.compact_navigation_focus)
                        .key_context("Modal")
                        .role(Role::Dialog)
                        .aria_label(tr("Library navigation"))
                        .on_key_down(cx.listener(|this, event: &gpui::KeyDownEvent, window, cx| {
                            if event.keystroke.key == "escape" {
                                this.compact_navigation_open = false;
                                this.focus_handle.focus(window, cx);
                                cx.notify();
                            }
                        }))
                        .w(px(264.0))
                        .h_full()
                        .bg(rgb(th(0xf7f7f8, 0x202329)))
                        .border_r_1()
                        .border_color(rgb(th(0xe3e4e8, 0x343842)))
                        .shadow_lg()
                        .on_click(cx.listener(|_, _, _, cx| cx.stop_propagation()))
                        .child(
                            h_flex()
                                .h(px(32.0))
                                .px_3()
                                .items_center()
                                .justify_between()
                                .border_b_1()
                                .border_color(rgb(th(0xe3e4e8, 0x343842)))
                                .child(
                                    div()
                                        .text_xs()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .child(tr("Library navigation")),
                                )
                                .child(
                                    Button::new("close-compact-navigation")
                                        .ghost()
                                        .xsmall()
                                        .label(tr("Close"))
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.compact_navigation_open = false;
                                            this.focus_handle.focus(window, cx);
                                            cx.notify();
                                        })),
                                ),
                        )
                        .child(
                            div()
                                .id("compact-navigation-scroll")
                                .flex_1()
                                .min_h(px(0.0))
                                .overflow_y_scroll()
                                .child(self.overlay_sidebar(cx)),
                        )
                        .focus_trap("compact-navigation-trap", &self.compact_navigation_focus),
                )
                .into_any_element(),
        )
    }

    pub(crate) fn inspector_drawer_overlay(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.show_inspector || self.selected().is_none() {
            return None;
        }
        Some(
            div()
                .id("inspector-drawer-backdrop")
                .absolute()
                .inset_0()
                .flex()
                .justify_end()
                .bg(rgb(0x000000).opacity(0.24))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.show_inspector = false;
                    this.save_preferences();
                    cx.notify();
                }))
                .child(
                    div()
                        .id("inspector-drawer-panel")
                        .w(px(300.0))
                        .h_full()
                        .flex()
                        .justify_end()
                        .shadow_lg()
                        .on_click(cx.listener(|_, _, _, cx| cx.stop_propagation()))
                        .child(self.inspector(true, cx)),
                )
                .into_any_element(),
        )
    }
}
