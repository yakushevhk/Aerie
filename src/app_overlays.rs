use crate::*;
use gpui_base::FocusTrapElement;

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
                .key_context("Modal")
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
                        .track_focus(&self.modal_focus)
                        .key_context("Modal")
                        .on_key_down(cx.listener(Self::modal_escape_key))
                        .role(Role::Dialog)
                        .aria_label(tr("Advanced filters"))
                        .w(px(720.0))
                        .max_w(relative(0.94))
                        .h(px(520.0))
                        .max_h(relative(0.9))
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
                                        .child(
                                            v_flex()
                                                .w_full()
                                                .gap_2()
                                                .p_3()
                                                .rounded_lg()
                                                .bg(rgb(th(0xf6f7f9, 0x2c3038)))
                                                .border_1()
                                                .border_color(rgb(th(0xe4e6eb, 0x3a3e47)))
                                                .child(
                                                    div()
                                                        .text_xs()
                                                        .font_weight(FontWeight::SEMIBOLD)
                                                        .child(tr("Saved filters")),
                                                )
                                                .child(
                                                    h_flex()
                                                        .w_full()
                                                        .gap_2()
                                                        .items_center()
                                                        .child(
                                                            div()
                                                                .flex_1()
                                                                .child(Input::new(&self.saved_filter_name_input).small()),
                                                        )
                                                        .child(
                                                            Button::new("save-current-filter")
                                                                .outline()
                                                                .xsmall()
                                                                .label(tr("Save current filter"))
                                                                .on_click(cx.listener(|this, _, window, cx| {
                                                                    this.save_current_saved_filter(window, cx)
                                                                })),
                                                        ),
                                                )
                                                .children(if self.saved_filters.is_empty() {
                                                    vec![
                                                        div()
                                                            .text_xs()
                                                            .text_color(rgb(th(0x6c737f, 0x9aa1ad)))
                                                            .child(tr("No saved filters yet"))
                                                            .into_any_element(),
                                                    ]
                                                } else {
                                                    self.saved_filters
                                                        .iter()
                                                        .enumerate()
                                                        .map(|(index, filter)| {
                                                            let apply_id = filter.id.clone();
                                                            let delete_id = filter.id.clone();
                                                            h_flex()
                                                                .w_full()
                                                                .items_center()
                                                                .justify_between()
                                                                .gap_2()
                                                                .child(
                                                                    Button::new((
                                                                        "saved-filter-apply",
                                                                        index,
                                                                    ))
                                                                    .ghost()
                                                                    .xsmall()
                                                                    .label(filter.name.clone())
                                                                    .on_click(cx.listener(
                                                                        move |this, _, window, cx| {
                                                                            this.apply_saved_filter(
                                                                                &apply_id,
                                                                                window,
                                                                                cx,
                                                                            )
                                                                        },
                                                                    )),
                                                                )
                                                                .child(
                                                                    Button::new((
                                                                        "saved-filter-delete",
                                                                        index,
                                                                    ))
                                                                    .ghost()
                                                                    .xsmall()
                                                                    .label("×")
                                                                    .on_click(cx.listener(
                                                                        move |this, _, _, cx| {
                                                                            this.delete_saved_filter(
                                                                                &delete_id,
                                                                                cx,
                                                                            )
                                                                        },
                                                                    )),
                                                                )
                                                                .into_any_element()
                                                        })
                                                        .collect::<Vec<_>>()
                                                })
                                                .children(if self.saved_filter_status.is_empty() {
                                                    Vec::new()
                                                } else {
                                                    vec![
                                                        div()
                                                            .text_xs()
                                                            .text_color(rgb(th(0x3866b8, 0x8fb5ff)))
                                                            .child(self.saved_filter_status.clone())
                                                            .into_any_element(),
                                                    ]
                                                }),
                                        )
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
                        )
                        .focus_trap("advanced-filters-trap", &self.modal_focus),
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
                            .role(Role::Button)
                            .aria_label(format!("Recent search: {query}"))
                            .tab_index(0)
                            .focus(|row| row.bg(rgb(th(0xdfe7f5, 0x2b3d59))))
                            .w_full()
                            .h(px(34.0))
                            .px_2()
                            .rounded_md()
                            .items_center()
                            .cursor_pointer()
                            .hover(|row| row.bg(rgb(th(0xf1f4fa, 0x2d3542))))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.apply_quick_history(query_value.clone(), window, cx);
                            }))
                            .on_key_down(cx.listener({
                                let query_value = query.clone();
                                move |this, event: &gpui::KeyDownEvent, window, cx| {
                                    if matches!(event.keystroke.key.as_str(), "enter" | "space") {
                                        this.apply_quick_history(query_value.clone(), window, cx);
                                    }
                                }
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
                .key_context("Modal")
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
                        .track_focus(&self.modal_focus)
                        .key_context("Modal QuickSearch")
                        .on_key_down(cx.listener(|this, event: &gpui::KeyDownEvent, window, cx| {
                            match event.keystroke.key.as_str() {
                                "down" => {
                                    let count = this.quick_search_results().len();
                                    if count > 0 {
                                        this.quick_search_selected =
                                            (this.quick_search_selected + 1) % count;
                                        cx.notify();
                                    }
                                }
                                "up" => {
                                    let count = this.quick_search_results().len();
                                    if count > 0 {
                                        this.quick_search_selected =
                                            (this.quick_search_selected + count - 1) % count;
                                        cx.notify();
                                    }
                                }
                                "escape" => {
                                    this.close_top_modal(window, cx);
                                }
                                _ => {}
                            }
                        }))
                        .role(Role::Dialog)
                        .aria_label(tr("Quick search"))
                        .w(px(560.0))
                        .max_w(relative(0.94))
                        .max_h(px(520.0))
                        .gap_2()
                        .p_3()
                        .rounded_xl()
                        .bg(rgb(th(0xffffff, 0x24262d)))
                        .shadow_lg()
                        .on_click(cx.listener(|_, _, _, cx| cx.stop_propagation()))
                        .child(Input::new(&self.quick_search_input))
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
                                        .role(Role::Button)
                                        .aria_label(format!("Open {} {}", asset.name, asset.kind()))
                                        .tab_index(0)
                                        .focus(|row| row.bg(rgb(th(0xdfe7f5, 0x2b3d59))))
                                        .w_full()
                                        .h(px(42.0))
                                        .px_2()
                                        .rounded_md()
                                        .items_center()
                                        .gap_2()
                                        .bg(if self.quick_search_selected == index {
                                            rgb(th(0xe8eefc, 0x2d466f))
                                        } else {
                                            rgb(th(0xffffff, 0x24262d)).opacity(0.0)
                                        })
                                        .aria_selected(self.quick_search_selected == index)
                                        .cursor_pointer()
                                        .hover(|row| row.bg(rgb(th(0xf1f4fa, 0x2d3542))))
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.select_quick_result(id.clone(), cx)
                                        }))
                                        .on_key_down(cx.listener({
                                            let id = asset.id.clone();
                                            move |this, event: &gpui::KeyDownEvent, _, cx| {
                                                if matches!(
                                                    event.keystroke.key.as_str(),
                                                    "enter" | "space"
                                                ) {
                                                    this.select_quick_result(id.clone(), cx)
                                                }
                                            }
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
                                                        .child(if asset.tags.is_empty() {
                                                            asset.kind().to_string()
                                                        } else {
                                                            format!(
                                                                "{} · {}",
                                                                asset.kind(),
                                                                asset.tags.join(", ")
                                                            )
                                                        }),
                                                ),
                                        )
                                        .into_any_element()
                                })
                                .collect::<Vec<_>>()
                        }),
                )
                .focus_trap("quick-search-trap", &self.modal_focus),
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
        let handle = self.shortcut_input.read(cx).focus_handle(cx);
        window.focus(&handle, cx);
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
        if !reset && !value.is_empty() {
            let overrides = shortcut_overrides();
            if let Some((conflict_action, conflict_key)) =
                crate::shortcuts::shortcut_conflict(spec.action, &value, &overrides)
            {
                let label = SHORTCUT_SPECS
                    .iter()
                    .find(|candidate| candidate.action == conflict_action)
                    .map(|candidate| tr(candidate.label))
                    .unwrap_or_else(|| match conflict_action.as_str() {
                        "QuickSearchPrevious" => tr("Previous quick-search result"),
                        "QuickSearchNext" => tr("Next quick-search result"),
                        _ => tr("Another shortcut"),
                    });
                self.shortcut_status = format!("Conflict: {label} already uses {conflict_key}");
                cx.notify();
                return;
            }
        }
        let path = shortcut_overrides_path();
        let mut object = aerie::library::read_json_with_quarantine::<
            serde_json::Map<String, serde_json::Value>,
        >(&path)
        .unwrap_or_default();
        if reset {
            object.remove(spec.action);
        } else {
            object.insert(
                spec.action.to_string(),
                serde_json::Value::String(value.clone()),
            );
        }
        match aerie::library::write_json_atomic(&path, &object) {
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
        let filter = self
            .shortcut_filter_input
            .read(cx)
            .value()
            .trim()
            .to_lowercase();
        let rows = SHORTCUT_SPECS
            .iter()
            .enumerate()
            .filter(|(_, spec)| {
                filter.is_empty()
                    || spec.label.to_lowercase().contains(&filter)
                    || spec.action.to_lowercase().contains(&filter)
                    || overrides
                        .get(spec.action)
                        .cloned()
                        .unwrap_or_else(|| spec.default.to_string())
                        .to_lowercase()
                        .contains(&filter)
            })
            .map(|(index, spec)| {
                let is_selected = index == self.shortcut_action_index;
                let effective = overrides
                    .get(spec.action)
                    .cloned()
                    .unwrap_or_else(|| spec.default.to_string());
                let row_label = format!("{} {}", tr(spec.label), effective);
                div()
                    .id(("shortcut-row", index))
                    .role(Role::Button)
                    .aria_label(row_label)
                    .aria_selected(is_selected)
                    .tab_index(0)
                    .focus(|row| row.bg(rgb(th(0xdfe7f5, 0x2b3d59))))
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
                    .on_key_down(cx.listener(
                        move |this, event: &gpui::KeyDownEvent, window, cx| {
                            if matches!(event.keystroke.key.as_str(), "enter" | "space") {
                                this.select_shortcut_action(index, window, cx);
                            }
                        },
                    ))
                    .child(div().text_sm().child(tr(spec.label)))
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
                .id("shortcut-backdrop")
                .key_context("Modal")
                .absolute()
                .inset_0()
                .flex()
                .items_center()
                .justify_center()
                .bg(rgb(0x000000).opacity(0.55))
                .on_click(cx.listener(|this, _, window, cx| {
                    this.shortcut_editor_open = false;
                    this.focus_handle.focus(window, cx);
                    cx.notify();
                }))
                .child(
                    v_flex()
                        .id("shortcut-panel")
                        .track_focus(&self.modal_focus)
                        .key_context("Modal")
                        .on_key_down(cx.listener(Self::modal_escape_key))
                        .role(Role::Dialog)
                        .aria_label(tr("Keyboard shortcuts"))
                        .w(px(560.0))
                        .max_w(relative(0.94))
                        .h(px(620.0))
                        .max_h(relative(0.92))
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
                        .child(Input::new(&self.shortcut_filter_input).small())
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
                                        .child(selected.map(|spec| tr(spec.label)).unwrap_or("Shortcut")),
                                )
                                .child(Input::new(&self.shortcut_input).small())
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
                )
                .focus_trap("shortcut-trap", &self.modal_focus),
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
                "sudo apt install libreoffice",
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
                .key_context("Modal")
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
                        .track_focus(&self.modal_focus)
                        .key_context("Modal")
                        .on_key_down(cx.listener(Self::modal_escape_key))
                        .role(Role::Dialog)
                        .aria_label(tr("System dependencies"))
                        .w(px(520.0))
                        .max_w(relative(0.94))
                        .h(px(620.0))
                        .max_h(relative(0.9))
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
                        .child(
                            v_flex()
                                .id("dependencies-scroll")
                                .flex_1()
                                .min_h(px(0.0))
                                .overflow_y_scroll()
                                .gap_3()
                                .children(rows),
                        )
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
                )
                .focus_trap("dependencies-trap", &self.modal_focus),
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
                .id("password-backdrop")
                .key_context("Modal")
                .absolute()
                .inset_0()
                .flex()
                .items_center()
                .justify_center()
                .bg(rgb(0x000000).opacity(0.55))
                .on_click(cx.listener(|this, _, window, cx| {
                    this.password_folder = None;
                    this.password_status.clear();
                    this.focus_handle.focus(window, cx);
                    cx.notify();
                }))
                .child(
                    v_flex()
                        .id("password-panel")
                        .track_focus(&self.modal_focus)
                        .key_context("Modal")
                        .on_key_down(cx.listener(Self::modal_escape_key))
                        .role(Role::Dialog)
                        .aria_label(if protected { "Locked folder" } else { "Protect folder" })
                        .w(px(360.0))
                        .max_w(relative(0.94))
                        .max_h(relative(0.92))
                        .overflow_y_scroll()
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
                        .child(Input::new(&self.password_input).small())
                        .child(Input::new(&self.new_password_input).small())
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
                                    "Uses a salted one-way password hash; this is UI/API access control, not file encryption.".into()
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
                )
                .focus_trap("password-trap", &self.modal_focus),
        )
    }
}

impl Aerie {
    pub(crate) fn smart_builder_overlay(&self, cx: &mut Context<Self>) -> Option<impl IntoElement> {
        if !self.smart_builder_open {
            return None;
        }
        Some(
            div()
                .id("smart-builder-backdrop")
                .key_context("Modal")
                .absolute()
                .inset_0()
                .flex()
                .items_center()
                .justify_center()
                .bg(rgb(0x000000).opacity(0.5))
                .on_click(cx.listener(|this, _, window, cx| {
                    this.smart_builder_open = false;
                    this.editing_smart_folder = None;
                    this.focus_handle.focus(window, cx);
                    cx.notify();
                }))
                .child(
                    v_flex()
                        .id("smart-builder-panel")
                        .track_focus(&self.modal_focus)
                        .key_context("Modal")
                        .on_key_down(cx.listener(Self::modal_escape_key))
                        .role(Role::Dialog)
                        .aria_label(tr("Smart folders"))
                        .w(px(640.0))
                        .max_w(relative(0.94))
                        .max_h(relative(0.9))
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
                                .child(div().text_lg().font_weight(FontWeight::SEMIBOLD).child(
                                    if self.editing_smart_folder.is_some() {
                                        tr("Edit smart folder…")
                                    } else {
                                        tr("New smart folder")
                                    },
                                ))
                                .child(
                                    Button::new("close-smart-builder")
                                        .ghost()
                                        .xsmall()
                                        .label(tr("Close"))
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.smart_builder_open = false;
                                            this.editing_smart_folder = None;
                                            cx.notify();
                                        })),
                                ),
                        )
                        .child(
                            v_flex()
                                .id("smart-builder-scroll")
                                .flex_1()
                                .min_h(px(0.0))
                                .overflow_y_scroll()
                                .gap_3()
                                .child(Input::new(&self.smart_name_input))
                                .children(
                                    (0..self.smart_conditions.len())
                                        .map(|index| self.smart_condition_editor(index, cx)),
                                )
                                .child(
                                    Button::new("smart-parent")
                                        .outline()
                                        .xsmall()
                                        .label(if self.smart_parent_index == 0 {
                                            tr("Parent: none").to_string()
                                        } else {
                                            format!(
                                                "{}: {}",
                                                tr("Parent"),
                                                self.smart_folders
                                                    .get(self.smart_parent_index - 1)
                                                    .map(|folder| folder.name.as_str())
                                                    .unwrap_or(tr("missing"))
                                            )
                                        })
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.smart_parent_index = (this.smart_parent_index + 1)
                                                % (this.smart_folders.len() + 1);
                                            cx.notify();
                                        })),
                                )
                                .child(
                                    Button::new("add-smart-condition")
                                        .ghost()
                                        .xsmall()
                                        .label(tr("Add condition group"))
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.add_smart_condition(window, cx)
                                        })),
                                ),
                        )
                        .child(
                            h_flex()
                                .justify_end()
                                .gap_2()
                                .child(
                                    Button::new("cancel-smart-folder")
                                        .outline()
                                        .xsmall()
                                        .label(tr("Cancel"))
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.smart_builder_open = false;
                                            this.editing_smart_folder = None;
                                            cx.notify();
                                        })),
                                )
                                .child(
                                    Button::new("save-smart-folder")
                                        .primary()
                                        .xsmall()
                                        .label(if self.editing_smart_folder.is_some() {
                                            tr("Update smart folder")
                                        } else {
                                            tr("Save smart folder")
                                        })
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.create_smart_folder(cx)
                                        })),
                                ),
                        ),
                )
                .focus_trap("smart-builder-trap", &self.modal_focus),
        )
    }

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
                .key_context("Modal")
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
                        .track_focus(&self.modal_focus)
                        .key_context("Modal")
                        .on_key_down(cx.listener(Self::modal_escape_key))
                        .role(Role::Dialog)
                        .aria_label(tr("Replace file?"))
                        .w(px(400.0))
                        .max_w(relative(0.94))
                        .max_h(relative(0.92))
                        .overflow_y_scroll()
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
                                            this.cancel_file_replacement(cx);
                                        })),
                                ),
                        ),
                )
                .focus_trap("replacement-trap", &self.modal_focus),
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
                .key_context("Modal")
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
                        .track_focus(&self.modal_focus)
                        .key_context("Modal")
                        .on_key_down(cx.listener(Self::modal_escape_key))
                        .role(Role::Dialog)
                        .aria_label(tr("Export in specified format/dimension"))
                        .w(px(430.0))
                        .max_w(relative(0.94))
                        .max_h(relative(0.92))
                        .overflow_y_scroll()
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
                        .child(Input::new(&self.specified_export_size_input).small())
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
                )
                .focus_trap("specified-export-trap", &self.modal_focus),
        )
    }

    pub(crate) fn duplicate_import_overlay(
        &self,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement> {
        let (_, duplicates) = self.pending_import_duplicates.as_ref()?;
        let total = duplicates.len();
        let preview = duplicates
            .iter()
            .take(5)
            .map(|duplicate| {
                let source = duplicate
                    .path
                    .file_name()
                    .and_then(|name| name.to_str())
                    .unwrap_or("file")
                    .to_string();
                format!("{source} → already imported as {}", duplicate.existing_name)
            })
            .collect::<Vec<_>>()
            .join("\n");
        Some(
            div()
                .id("duplicate-import-backdrop")
                .key_context("Modal")
                .absolute()
                .inset_0()
                .flex()
                .items_center()
                .justify_center()
                .bg(rgb(0x000000).opacity(0.55))
                .on_click(cx.listener(|this, _, _, cx| this.cancel_import_duplicates(cx)))
                .child(
                    v_flex()
                        .id("duplicate-import-panel")
                        .track_focus(&self.modal_focus)
                        .key_context("Modal")
                        .on_key_down(cx.listener(Self::modal_escape_key))
                        .role(Role::AlertDialog)
                        .aria_label("Duplicate files found")
                        .w(px(520.0))
                        .max_w(relative(0.94))
                        .max_h(relative(0.92))
                        .overflow_y_scroll()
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
                                .child(format!("Duplicate files found ({total})")),
                        )
                        .child(
                            div()
                                .text_sm()
                                .text_color(rgb(th(0x3d4450, 0xc8ced8)))
                                .child("These files match assets already in the library. Reuse the existing assets or keep both copies."),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(rgb(th(0x626873, 0xa0a7b2)))
                                .child(preview),
                        )
                        .child(
                            h_flex()
                                .justify_end()
                                .gap_2()
                                .child(
                                    Button::new("duplicate-import-cancel")
                                        .outline()
                                        .xsmall()
                                        .label(tr("Cancel"))
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.cancel_import_duplicates(cx)
                                        })),
                                )
                                .child(
                                    Button::new("duplicate-import-keep")
                                        .outline()
                                        .xsmall()
                                        .label(tr("Keep both"))
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.resolve_import_duplicates(
                                                aerie::library::DuplicateImportPolicy::KeepBoth,
                                                cx,
                                            )
                                        })),
                                )
                                .child(
                                    Button::new("duplicate-import-reuse")
                                        .primary()
                                        .xsmall()
                                        .label(tr("Use existing"))
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.resolve_import_duplicates(
                                                aerie::library::DuplicateImportPolicy::ReuseExisting,
                                                cx,
                                            )
                                        })),
                                ),
                        ),
                )
                .focus_trap("duplicate-import-trap", &self.modal_focus),
        )
    }

    pub(crate) fn delete_confirmation_overlay(
        &self,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement> {
        let ids = self.pending_delete_ids.as_ref()?;
        let count = ids.len();
        let names = ids
            .iter()
            .filter_map(|id| {
                self.assets
                    .iter()
                    .find(|asset| &asset.id == id)
                    .map(|asset| asset.name.clone())
            })
            .collect::<Vec<_>>();
        let preview = if names.is_empty() {
            String::new()
        } else {
            let shown = names.iter().take(4).cloned().collect::<Vec<_>>().join(", ");
            if names.len() > 4 {
                format!("{shown} … +{} more", names.len() - 4)
            } else {
                shown
            }
        };
        Some(
            div()
                .id("delete-confirm-backdrop")
                .key_context("Modal")
                .absolute()
                .inset_0()
                .flex()
                .items_center()
                .justify_center()
                .bg(rgb(0x000000).opacity(0.55))
                .on_click(cx.listener(|this, _, _, cx| this.cancel_remove_forever(cx)))
                .child(
                    v_flex()
                        .id("delete-confirm-panel")
                        .track_focus(&self.modal_focus)
                        .key_context("Modal")
                        .on_key_down(cx.listener(Self::modal_escape_key))
                        .role(Role::AlertDialog)
                        .aria_label(tr("Delete permanently?"))
                        .w(px(440.0))
                        .max_w(relative(0.94))
                        .max_h(relative(0.92))
                        .overflow_y_scroll()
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
                                .child(if count == 1 {
                                    tr("Delete permanently?").to_string()
                                } else {
                                    format!("{} ({count})", tr("Delete permanently?"))
                                }),
                        )
                        .child(
                            div()
                                .text_sm()
                                .text_color(rgb(th(0x3d4450, 0xc8ced8)))
                                .child(format!(
                                    "{} {}",
                                    tr("This cannot be undone. Files, thumbnails, metadata, edit history, embeddings and sidecars will be removed:"),
                                    preview
                                )),
                        )
                        .child(
                            h_flex()
                                .justify_end()
                                .gap_2()
                                .child(
                                    Button::new("delete-confirm-cancel")
                                        .outline()
                                        .xsmall()
                                        .label(tr("Cancel"))
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.cancel_remove_forever(cx)
                                        })),
                                )
                                .child(
                                    Button::new("delete-confirm-confirm")
                                        .danger()
                                        .xsmall()
                                        .label(tr("Delete forever"))
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.confirm_remove_forever(cx)
                                        })),
                                ),
                        ),
                )
                .focus_trap("delete-confirm-trap", &self.modal_focus),
        )
    }
}
