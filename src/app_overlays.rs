use crate::*;

impl Aerie {
    pub(crate) fn advanced_filters_overlay(
        &self,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement> {
        if !self.filter_panel_open {
            return None;
        }
        Some(
            div()
                .id("advanced-filters-backdrop")
                .absolute()
                .inset_0()
                .flex()
                .items_center()
                .justify_center()
                .bg(rgb(0x000000).opacity(0.34))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.filter_panel_open = false;
                    this.save_preferences();
                    cx.notify();
                }))
                .child(
                    v_flex()
                        .id("advanced-filters-dialog")
                        .w(px(720.0))
                        .h(px(520.0))
                        .rounded_xl()
                        .bg(rgb(th(0xffffff, 0x24262d)))
                        .border_1()
                        .border_color(rgb(th(0xd9dce3, 0x3d424c)))
                        .shadow_lg()
                        .on_click(cx.listener(|_, _, _, cx| cx.stop_propagation()))
                        .child(
                            h_flex()
                                .w_full()
                                .px_4()
                                .py_3()
                                .border_b_1()
                                .border_color(rgb(th(0xe1e3e8, 0x383d46)))
                                .items_center()
                                .justify_between()
                                .child(
                                    div()
                                        .text_sm()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .child(tr("Advanced filters")),
                                )
                                .child(
                                    Button::new("close-advanced-filters")
                                        .ghost()
                                        .xsmall()
                                        .label(tr("Close"))
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.filter_panel_open = false;
                                            this.save_preferences();
                                            cx.notify();
                                        })),
                                ),
                        )
                        .child(
                            v_flex()
                                .id("advanced-filters-scroll")
                                .flex_1()
                                .min_h(px(0.0))
                                .overflow_y_scroll()
                                .px_4()
                                .py_3()
                                .child(
                                    v_flex()
                                        .w_full()
                                        .gap_2()
                                        .children(self.advanced_filter_controls(cx)),
                                ),
                        )
                        .child(
                            h_flex()
                                .w_full()
                                .px_4()
                                .py_3()
                                .gap_2()
                                .border_t_1()
                                .border_color(rgb(th(0xe1e3e8, 0x383d46)))
                                .justify_end()
                                .child(
                                    Button::new("reset-advanced-filters")
                                        .outline()
                                        .small()
                                        .label(tr("Reset"))
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.clear_advanced_filters(window, cx);
                                        })),
                                )
                                .child(
                                    Button::new("apply-advanced-filters")
                                        .primary()
                                        .small()
                                        .label(tr("Apply"))
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.filter_panel_open = false;
                                            this.save_preferences();
                                            cx.notify();
                                        })),
                                ),
                        ),
                ),
        )
    }

    pub(crate) fn quick_search_overlay(&self, cx: &mut Context<Self>) -> Option<impl IntoElement> {
        if !self.quick_search_open {
            return None;
        }
        let results = self.quick_search_results();
        let empty_state = if self.quick_query.trim().is_empty() && !self.quick_history.is_empty() {
            let mut rows = vec![
                div()
                    .px_2()
                    .pt_2()
                    .text_xs()
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .text_color(rgb(th(0x626873, 0xa3a9b4)))
                    .child(tr("RECENT SEARCHES"))
                    .into_any_element(),
            ];
            rows.extend(
                self.quick_history
                    .iter()
                    .take(6)
                    .enumerate()
                    .map(|(index, query)| {
                        let query_value = query.clone();
                        h_flex()
                            .id(SharedString::from(format!("quick-history-{index}")))
                            .w_full()
                            .h(px(34.0))
                            .px_2()
                            .rounded_md()
                            .items_center()
                            .cursor_pointer()
                            .hover(|row| row.bg(rgb(th(0xf1f4fa, 0x2d3542))))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.quick_query = query_value.clone();
                                this.quick_search_input.update(cx, |input, cx| {
                                    input.set_value(query_value.clone(), window, cx)
                                });
                                cx.notify();
                            }))
                            .child(
                                div()
                                    .flex_1()
                                    .text_sm()
                                    .text_ellipsis()
                                    .child(query.clone()),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(rgb(th(0x9aa1ac, 0xb0b6c1)))
                                    .child(tr("Enter")),
                            )
                            .into_any_element()
                    })
                    .collect::<Vec<_>>(),
            );
            rows
        } else {
            vec![
                div()
                    .px_2()
                    .py_4()
                    .text_sm()
                    .text_color(rgb(th(0x626873, 0xa3a9b4)))
                    .child(if self.quick_query.is_empty() {
                        "Type to search across names, tags, folders, notes and formats"
                    } else {
                        "No matching assets"
                    })
                    .into_any_element(),
            ]
        };
        Some(
            div()
                .id("quick-search-backdrop")
                .absolute()
                .inset_0()
                .flex()
                .justify_center()
                .pt(px(92.0))
                .bg(rgb(0x000000).opacity(0.38))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.quick_search_open = false;
                    cx.notify();
                }))
                .child(
                    v_flex()
                        .id("quick-search-panel")
                        .w(px(560.0))
                        .max_h(px(520.0))
                        .gap_2()
                        .p_3()
                        .rounded_xl()
                        .bg(rgb(th(0xffffff, 0x24262d)))
                        .shadow_lg()
                        .on_click(cx.listener(|_, _, _, cx| cx.stop_propagation()))
                        .child(
                            Input::new(&self.quick_search_input)
                                .id("quick_search_input")
                                .aria_label(tr("Quick search")),
                        )
                        .children(if results.is_empty() {
                            empty_state
                        } else {
                            results
                                .iter()
                                .enumerate()
                                .map(|(index, asset)| {
                                    let id = asset.id.clone();
                                    h_flex()
                                        .id(SharedString::from(format!("quick-result-{index}")))
                                        .w_full()
                                        .h(px(42.0))
                                        .px_2()
                                        .rounded_md()
                                        .items_center()
                                        .gap_2()
                                        .cursor_pointer()
                                        .hover(|row| row.bg(rgb(th(0xf1f4fa, 0x2d3542))))
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.select_quick_result(id.clone(), cx)
                                        }))
                                        .child(
                                            div()
                                                .size(px(28.0))
                                                .rounded_md()
                                                .bg(rgb(th(0xedf0f5, 0x2b2f38)))
                                                .flex()
                                                .items_center()
                                                .justify_center()
                                                .text_xs()
                                                .text_color(rgb(th(0x626975, 0xa0a7b2)))
                                                .child(asset.extension.to_uppercase()),
                                        )
                                        .child(
                                            v_flex()
                                                .flex_1()
                                                .min_w_0()
                                                .child(
                                                    div()
                                                        .text_sm()
                                                        .text_ellipsis()
                                                        .child(asset.name.clone()),
                                                )
                                                .child(
                                                    div()
                                                        .text_xs()
                                                        .text_color(rgb(th(0x626873, 0xa3a9b4)))
                                                        .text_ellipsis()
                                                        .child(format!(
                                                            "{} · {}",
                                                            asset.kind(),
                                                            asset.tags.join(", ")
                                                        )),
                                                ),
                                        )
                                        .into_any_element()
                                })
                                .collect::<Vec<_>>()
                        }),
                ),
        )
    }

    pub(crate) fn effective_shortcut(&self, spec: &ShortcutSpec) -> String {
        shortcut_overrides()
            .get(spec.action)
            .cloned()
            .unwrap_or_else(|| spec.default.to_string())
    }

    pub(crate) fn sync_shortcut_input(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(spec) = SHORTCUT_SPECS.get(self.shortcut_action_index) else {
            return;
        };
        let value = self.effective_shortcut(spec);
        self.shortcut_input
            .update(cx, |input, cx| input.set_value(value, window, cx));
    }

    pub(crate) fn open_shortcut_editor(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.shortcut_editor_open = true;
        self.shortcut_status.clear();
        self.sync_shortcut_input(window, cx);
        cx.notify();
    }

    pub(crate) fn select_shortcut_action(
        &mut self,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.shortcut_action_index = index;
        self.shortcut_status.clear();
        self.sync_shortcut_input(window, cx);
        let handle = self.shortcut_input.read(cx).focus_handle(cx);
        window.focus(&handle, cx);
        cx.notify();
    }

    pub(crate) fn save_selected_shortcut(
        &mut self,
        reset: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(spec) = SHORTCUT_SPECS.get(self.shortcut_action_index) else {
            return;
        };
        let value = self.shortcut_input.read(cx).value().trim().to_string();
        let validation_value: &'static str = Box::leak(value.clone().into_boxed_str());
        if !reset && !value.is_empty() && gpui::Keystroke::parse(validation_value).is_err() {
            self.shortcut_status = "Invalid GPUI keystroke syntax".into();
            cx.notify();
            return;
        }
        let path = shortcut_overrides_path();
        let mut object = std::fs::read_to_string(&path)
            .ok()
            .and_then(|text| serde_json::from_str::<serde_json::Value>(&text).ok())
            .and_then(|value| value.as_object().cloned())
            .unwrap_or_default();
        if reset {
            object.remove(spec.action);
        } else {
            object.insert(
                spec.action.to_string(),
                serde_json::Value::String(value.clone()),
            );
        }
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        match std::fs::write(
            &path,
            serde_json::to_vec_pretty(&object).unwrap_or_default(),
        ) {
            Ok(()) => {
                register_key_bindings(cx);
                self.shortcut_status = if reset {
                    format!("{} reset to {}", spec.label, spec.default)
                } else {
                    format!("{} now uses {value}", spec.label)
                };
                self.sync_shortcut_input(window, cx);
            }
            Err(error) => self.shortcut_status = format!("Shortcut save failed: {error:#}"),
        }
        cx.notify();
    }

    pub(crate) fn shortcut_overlay(
        &self,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement> {
        if !self.shortcut_editor_open {
            return None;
        }
        let overrides = shortcut_overrides();
        let selected = SHORTCUT_SPECS.get(self.shortcut_action_index);
        let rows = SHORTCUT_SPECS
            .iter()
            .enumerate()
            .map(|(index, spec)| {
                let is_selected = index == self.shortcut_action_index;
                let effective = overrides
                    .get(spec.action)
                    .cloned()
                    .unwrap_or_else(|| spec.default.to_string());
                div()
                    .id(("shortcut-row", index))
                    .h(px(34.0))
                    .px_3()
                    .rounded_md()
                    .bg(if is_selected {
                        rgb(th(0xeaf1ff, 0x2d466f))
                    } else {
                        rgb(th(0xffffff, 0x24262d))
                    })
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_3()
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.select_shortcut_action(index, window, cx)
                    }))
                    .child(div().text_sm().child(spec.label))
                    .child(
                        div()
                            .text_xs()
                            .font_weight(if overrides.contains_key(spec.action) {
                                FontWeight::SEMIBOLD
                            } else {
                                FontWeight::NORMAL
                            })
                            .text_color(if overrides.contains_key(spec.action) {
                                rgb(0x3975f5)
                            } else {
                                rgb(th(0x626873, 0xa0a7b2))
                            })
                            .child(effective),
                    )
                    .into_any_element()
            })
            .collect::<Vec<_>>();
        Some(
            div()
                .absolute()
                .inset_0()
                .flex()
                .items_center()
                .justify_center()
                .bg(rgb(0x000000).opacity(0.55))
                .child(
                    v_flex()
                        .id("shortcut-panel")
                        .w(px(560.0))
                        .h(px(620.0))
                        .gap_3()
                        .p_5()
                        .rounded_xl()
                        .bg(rgb(th(0xffffff, 0x24262d)))
                        .shadow_lg()
                        .on_click(cx.listener(|_, _, _, cx| cx.stop_propagation()))
                        .child(
                            h_flex()
                                .items_center()
                                .justify_between()
                                .child(
                                    div()
                                        .text_lg()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .child(tr("Keyboard shortcuts")),
                                )
                                .child(
                                    Button::new("close-shortcuts")
                                        .ghost()
                                        .xsmall()
                                        .label(tr("Close"))
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.shortcut_editor_open = false;
                                            cx.notify();
                                        })),
                                ),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(rgb(th(0x626873, 0xa0a7b2)))
                                .child(tr("Select an action, edit its GPUI keystroke syntax, then save. Changes apply immediately and persist in shortcuts.json.")),
                        )
                        .child(
                            v_flex()
                                .id("shortcut-list")
                                .flex_1()
                                .min_h(px(0.0))
                                .gap_1()
                                .overflow_y_scroll()
                                .children(rows),
                        )
                        .child(
                            v_flex()
                                .gap_2()
                                .pt_2()
                                .border_t_1()
                                .border_color(rgb(th(0xe6e8ec, 0x33363e)))
                                .child(
                                    div()
                                        .text_sm()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .child(selected.map(|spec| spec.label).unwrap_or("Shortcut")),
                                )
                                .child(Input::new(&self.shortcut_input).id("shortcut_input").aria_label(tr("Keyboard shortcut")).small())
                                .child(
                                    h_flex()
                                        .gap_2()
                                        .child(
                                            Button::new("save-shortcut")
                                                .primary()
                                                .xsmall()
                                                .label(tr("Save shortcut"))
                                                .on_click(cx.listener(|this, _, window, cx| {
                                                    this.save_selected_shortcut(false, window, cx)
                                                })),
                                        )
                                        .child(
                                            Button::new("clear-shortcut-input")
                                                .outline()
                                                .xsmall()
                                                .label(tr("Clear input"))
                                                .on_click(cx.listener(|this, _, window, cx| {
                                                    this.shortcut_input.update(cx, |input, cx| {
                                                        input.set_value("", window, cx)
                                                    });
                                                    cx.notify();
                                                })),
                                        )
                                        .child(
                                            Button::new("reset-shortcut")
                                                .outline()
                                                .xsmall()
                                                .label(tr("Reset default"))
                                                .on_click(cx.listener(|this, _, window, cx| {
                                                    this.save_selected_shortcut(true, window, cx)
                                                })),
                                        ),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(rgb(th(0x626873, 0xa0a7b2)))
                                        .child(if self.shortcut_status.is_empty() {
                                            "Examples: ctrl-shift-c, alt-1, shift-enter, space".into()
                                        } else {
                                            self.shortcut_status.clone()
                                        }),
                                ),
                        ),
                ),
        )
    }

    pub(crate) fn dependency_unavailable_message(
        command: &str,
        capability: &str,
        install_command: &str,
    ) -> String {
        if dependency_rows()
            .iter()
            .any(|row| row.install_command == install_command && row.installed)
        {
            format!("{capability} unavailable for this file")
        } else {
            let _ = command;
            format!(
                "{capability} unavailable · install dependency with `{install_command}`; details under Library tools → Dependencies…"
            )
        }
    }

    pub(crate) fn video_unavailable_message(&self) -> String {
        Self::dependency_unavailable_message("ffmpeg", "Video preview", "sudo apt install ffmpeg")
    }

    pub(crate) fn pdf_unavailable_message(&self, asset: &Asset) -> String {
        if aerie::library::is_office_document_extension(&asset.extension) {
            Self::dependency_unavailable_message(
                "soffice",
                "Office layout preview",
                "sudo apt install libreoffice-writer",
            )
        } else {
            Self::dependency_unavailable_message(
                "pdftoppm",
                "PDF preview",
                "sudo apt install poppler-utils",
            )
        }
    }

    pub(crate) fn dependencies_overlay(&self, cx: &mut Context<Self>) -> Option<impl IntoElement> {
        if !self.dependencies_open {
            return None;
        }
        let rows = dependency_rows()
            .into_iter()
            .map(|row| {
                let name = row.name;
                let capability = row.capability;
                let installed = row.installed;
                let install = row.install_command;
                h_flex()
                    .w_full()
                    .items_start()
                    .gap_2()
                    .child(
                        div()
                            .mt(px(5.0))
                            .size(px(8.0))
                            .rounded_full()
                            .bg(rgb(if installed { 0x2fa66a } else { 0xd94b4b })),
                    )
                    .child(
                        v_flex()
                            .min_w_0()
                            .gap(px(2.0))
                            .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).child(
                                format!(
                                    "{} · {}",
                                    name,
                                    if installed { "installed" } else { "missing" }
                                ),
                            ))
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(rgb(th(0x6c737f, 0x9aa1ad)))
                                    .child(capability),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .font_family("monospace")
                                    .text_color(rgb(th(0x49505b, 0xb8c0cc)))
                                    .child(if installed {
                                        format!("{} (already available)", install)
                                    } else {
                                        format!("Install on Ubuntu/Debian: {install}")
                                    }),
                            ),
                    )
                    .into_any_element()
            })
            .collect::<Vec<_>>();
        Some(
            div()
                .id("dependencies-backdrop")
                .absolute()
                .inset_0()
                .flex()
                .items_center()
                .justify_center()
                .bg(rgb(0x000000).opacity(0.5))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.dependencies_open = false;
                    cx.notify();
                }))
                .child(
                    v_flex()
                        .id("dependencies-panel")
                        .w(px(520.0))
                        .gap_3()
                        .p_5()
                        .rounded_xl()
                        .bg(rgb(th(0xffffff, 0x24262d)))
                        .shadow_lg()
                        .on_click(cx.listener(|_, _, _, cx| cx.stop_propagation()))
                        .child(
                            div()
                                .text_lg()
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(tr("System dependencies")),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(rgb(th(0x6c737f, 0x9aa1ad)))
                                .child(tr("Missing dependencies disable only the matching preview or plugin capability; the library remains usable offline.")),
                        )
                        .children(rows)
                        .child(
                            h_flex().justify_end().child(
                                Button::new("close-dependencies")
                                    .primary()
                                    .xsmall()
                                    .label(tr("Close"))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.dependencies_open = false;
                                        cx.notify();
                                    })),
                            ),
                        ),
                ),
        )
    }

    pub(crate) fn password_overlay(&self, cx: &mut Context<Self>) -> Option<impl IntoElement> {
        let folder = self.password_folder.clone()?;
        let entry = self.library.as_ref().and_then(|library| {
            library
                .folder_entries()
                .unwrap_or_default()
                .into_iter()
                .find(|entry| entry.name == folder)
        });
        let protected = entry.as_ref().is_some_and(|entry| entry.password.is_some());
        let hint = entry
            .as_ref()
            .and_then(|entry| entry.password_tips.clone())
            .unwrap_or_else(|| "No hint".into());
        Some(
            div()
                .absolute()
                .inset_0()
                .flex()
                .items_center()
                .justify_center()
                .bg(rgb(0x000000).opacity(0.55))
                .child(
                    v_flex()
                        .id("password-panel")
                        .w(px(360.0))
                        .gap_3()
                        .p_5()
                        .rounded_xl()
                        .bg(rgb(th(0xffffff, 0x24262d)))
                        .shadow_lg()
                        .on_click(cx.listener(|_, _, _, cx| cx.stop_propagation()))
                        .child(
                            div()
                                .text_lg()
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(if protected {
                                    "Locked folder"
                                } else {
                                    "Protect folder"
                                }),
                        )
                        .child(
                            div()
                                .text_sm()
                                .text_color(rgb(th(0x626873, 0xa0a7b2)))
                                .child(folder.clone()),
                        )
                        .child(Input::new(&self.password_input).id("password_input").aria_label(tr("Password")).small())
                        .child(Input::new(&self.new_password_input).id("new_password_input").aria_label(tr("New password")).small())
                        .child(
                            div()
                                .text_xs()
                                .text_color(rgb(th(0x626873, 0xa6adb8)))
                                .child(if protected {
                                    if self.password_status.is_empty() {
                                        format!("Hint: {hint}")
                                    } else {
                                        self.password_status.clone()
                                    }
                                } else if self.password_status.is_empty() {
                                    "Uses Eagle-compatible folder lock metadata; this is access control, not encryption.".into()
                                } else {
                                    self.password_status.clone()
                                }),
                        )
                        .child(
                            h_flex()
                                .gap_2()
                                .child(
                                    Button::new("password-submit")
                                        .primary()
                                        .xsmall()
                                        .label(if protected { "Unlock" } else { "Protect" })
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.unlock_password_folder(cx)
                                        })),
                                )
                                .children(if protected {
                                    vec![
                                        Button::new("password-change")
                                            .outline()
                                            .xsmall()
                                            .label(tr("Change"))
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.change_folder_password(cx)
                                            }))
                                            .into_any_element(),
                                        Button::new("password-reset")
                                            .outline()
                                            .xsmall()
                                            .label(tr("Remove lock"))
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.reset_folder_password(cx)
                                            }))
                                            .into_any_element(),
                                    ]
                                } else {
                                    Vec::new()
                                })
                                .child(
                                    Button::new("password-cancel")
                                        .ghost()
                                        .xsmall()
                                        .label(tr("Cancel"))
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.password_folder = None;
                                            this.password_status.clear();
                                            cx.notify();
                                        })),
                                ),
                        ),
                ),
        )
    }
}

impl Aerie {
    pub(crate) fn replacement_overlay(&self, cx: &mut Context<Self>) -> Option<impl IntoElement> {
        let (asset_id, path) = self.pending_file_replacement.clone()?;
        let asset_name = self
            .assets
            .iter()
            .find(|asset| asset.id == asset_id)
            .map(|asset| asset.name.clone())
            .unwrap_or_else(|| asset_id.clone());
        let replacement_name = path
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("replacement file")
            .to_string();
        Some(
            div()
                .id("replacement-backdrop")
                .absolute()
                .inset_0()
                .flex()
                .items_center()
                .justify_center()
                .bg(rgb(0x000000).opacity(0.55))
                .on_click(cx.listener(|this, _, _, cx| this.cancel_file_replacement(cx)))
                .child(
                    v_flex()
                        .id("replacement-panel")
                        .w(px(400.0))
                        .gap_3()
                        .p_5()
                        .rounded_xl()
                        .bg(rgb(th(0xffffff, 0x24262d)))
                        .shadow_lg()
                        .on_click(cx.listener(|_, _, _, cx| cx.stop_propagation()))
                        .child(
                            div()
                                .text_lg()
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(tr("Replace file?")),
                        )
                        .child(
                            div()
                                .text_sm()
                                .text_color(rgb(th(0x626873, 0xa0a7b2)))
                                .child(format!(
                                    "{} · {} → {}",
                                    tr("This will overwrite the current file content"),
                                    asset_name,
                                    replacement_name
                                )),
                        )
                        .child(
                            h_flex()
                                .gap_2()
                                .child(
                                    Button::new("replacement-confirm")
                                        .primary()
                                        .xsmall()
                                        .label(tr("Replace file"))
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.confirm_file_replacement(cx)
                                        })),
                                )
                                .child(
                                    Button::new("replacement-cancel")
                                        .ghost()
                                        .xsmall()
                                        .label(tr("Cancel"))
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.cancel_file_replacement(cx)
                                        })),
                                ),
                        ),
                ),
        )
    }
}

impl Aerie {
    pub(crate) fn specified_export_overlay(
        &self,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement> {
        if !self.specified_export_open {
            return None;
        }
        let raster_count = self
            .selected_ids()
            .iter()
            .filter_map(|id| self.assets.iter().find(|asset| &asset.id == id))
            .filter(|asset| asset.is_image())
            .count();
        let format_button = |key: &'static str,
                             label: &'static str,
                             format: aerie::library::ExportImageFormat,
                             cx: &mut Context<Self>| {
            let button = Button::new(key).xsmall().label(label).on_click(cx.listener(
                move |this, _, _, cx| {
                    this.specified_export_format = format;
                    cx.notify();
                },
            ));
            if self.specified_export_format == format {
                button.primary()
            } else {
                button.outline()
            }
        };
        Some(
            div()
                .id("specified-export-backdrop")
                .absolute()
                .inset_0()
                .flex()
                .items_center()
                .justify_center()
                .bg(rgb(0x000000).opacity(0.55))
                .on_click(cx.listener(|this, _, _, cx| this.cancel_specified_export(cx)))
                .child(
                    v_flex()
                        .id("specified-export-panel")
                        .w(px(430.0))
                        .gap_3()
                        .p_5()
                        .rounded_xl()
                        .bg(rgb(th(0xffffff, 0x24262d)))
                        .shadow_lg()
                        .on_click(cx.listener(|_, _, _, cx| cx.stop_propagation()))
                        .child(
                            div()
                                .text_lg()
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(tr("Export in specified format/dimension")),
                        )
                        .child(
                            div()
                                .text_sm()
                                .text_color(rgb(th(0x626873, 0xa0a7b2)))
                                .child(format!(
                                    "{} · {}: {raster_count}",
                                    tr("Raster images are resized proportionally when dimensions are set"),
                                    tr("Selected raster images")
                                )),
                        )
                        .child(
                            h_flex()
                                .gap_2()
                                .child(format_button(
                                    "specified-export-jpeg",
                                    "JPEG",
                                    aerie::library::ExportImageFormat::Jpeg,
                                    cx,
                                ))
                                .child(format_button(
                                    "specified-export-png",
                                    "PNG",
                                    aerie::library::ExportImageFormat::Png,
                                    cx,
                                ))
                                .child(format_button(
                                    "specified-export-webp",
                                    "WebP",
                                    aerie::library::ExportImageFormat::WebP,
                                    cx,
                                )),
                        )
                        .child(Input::new(&self.specified_export_size_input).id("specified_export_size_input").aria_label(tr("Export size")).small())
                        .child(
                            div()
                                .text_xs()
                                .text_color(rgb(th(0x828892, 0x7f8691)))
                                .child(tr("Empty keeps original dimensions; one value limits width; width x height fits inside both")),
                        )
                        .child(
                            h_flex()
                                .gap_2()
                                .child(
                                    Button::new("specified-export-confirm")
                                        .primary()
                                        .xsmall()
                                        .label(tr("Export"))
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.confirm_specified_export(cx)
                                        })),
                                )
                                .child(
                                    Button::new("specified-export-cancel")
                                        .ghost()
                                        .xsmall()
                                        .label(tr("Cancel"))
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.cancel_specified_export(cx)
                                        })),
                                ),
                        ),
                ),
        )
    }
}
