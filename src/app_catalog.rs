use crate::*;

impl Aerie {
    fn reject_locked_folder_action(
        &mut self,
        folders: &[&str],
        action: &str,
        cx: &mut Context<Self>,
    ) -> bool {
        if let Some(folder) = folders
            .iter()
            .find(|folder| !folder.trim().is_empty() && self.folder_path_locked(folder))
        {
            self.status = format!("{action} locked folder requires unlocking first · {folder}");
            cx.notify();
            true
        } else {
            false
        }
    }

    pub(crate) fn create_smart_folder(&mut self, cx: &mut Context<Self>) {
        let name = self.smart_name_input.read(cx).value().trim().to_string();
        if name.is_empty() {
            self.status = "Smart folder needs a name".into();
            cx.notify();
            return;
        }
        let fields = smart_rule_fields();
        let mut conditions = Vec::new();
        for condition_builder in &self.smart_conditions {
            let mut rules = Vec::new();
            for row in &condition_builder.rows {
                let value = row.value_input.read(cx).value().trim().to_string();
                let spec = fields[row.field_index.min(fields.len() - 1)];
                let op = spec.operators[row.op_index.min(spec.operators.len() - 1)];
                let requires_value = !matches!(
                    op,
                    "empty" | "not-empty" | "activate" | "deactivate" | "grayscale"
                );
                if value.is_empty() && requires_value {
                    continue;
                }
                rules.push(builder_smart_rule(spec.field, op, &value));
            }
            if !rules.is_empty() {
                conditions.push(SmartCondition {
                    rules,
                    match_mode: if condition_builder.match_any {
                        "OR".into()
                    } else {
                        "AND".into()
                    },
                    boolean: if condition_builder.boolean_true {
                        "TRUE".into()
                    } else {
                        "FALSE".into()
                    },
                });
            }
        }
        if conditions.is_empty() {
            self.status = "Smart folder needs at least one complete rule".into();
            cx.notify();
            return;
        }
        let rules = conditions
            .iter()
            .flat_map(|condition| condition.rules.clone())
            .collect::<Vec<_>>();
        let folder_id = self
            .editing_smart_folder
            .clone()
            .unwrap_or_else(|| uuid::Uuid::new_v4().simple().to_string());
        let parent_id = if self.smart_parent_index == 0 {
            None
        } else {
            self.smart_folders
                .get(self.smart_parent_index - 1)
                .map(|folder| folder.id.clone())
        };
        if let Some(parent) = parent_id.as_deref() {
            let mut cursor = Some(parent.to_string());
            let mut visited = std::collections::HashSet::new();
            while let Some(current) = cursor {
                if current == folder_id || !visited.insert(current.clone()) {
                    self.status = "Smart folder parent would create a cycle".into();
                    cx.notify();
                    return;
                }
                cursor = self
                    .smart_folders
                    .iter()
                    .find(|folder| folder.id == current)
                    .and_then(|folder| folder.parent.clone());
            }
        }
        let folder = SmartFolder {
            id: folder_id,
            name,
            parent: parent_id,
            match_any: conditions
                .first()
                .is_some_and(|condition| condition.match_mode == "OR"),
            rules,
            conditions,
            order_by: self.editing_smart_folder.as_ref().and_then(|id| {
                self.smart_folders
                    .iter()
                    .find(|existing| existing.id == *id)
                    .and_then(|existing| existing.order_by.clone())
            }),
            sort_increase: self.editing_smart_folder.as_ref().and_then(|id| {
                self.smart_folders
                    .iter()
                    .find(|existing| existing.id == *id)
                    .and_then(|existing| existing.sort_increase)
            }),
        };
        self.push_smart_folder_history();
        if let Some(library) = self.library.as_mut() {
            match library.save_smart_folder(&folder) {
                Ok(()) => {
                    self.status = format!("Smart folder saved · {}", folder.name);
                    self.smart_builder_open = false;
                    self.editing_smart_folder = None;
                    self.reload_assets(cx);
                }
                Err(error) => self.status = format!("Smart folder failed: {error:#}"),
            }
        }
        cx.notify()
    }

    pub(crate) fn move_selected_folder(&mut self, direction: i32, cx: &mut Context<Self>) {
        let SidebarSelection::Folder(folder) = self.selection.clone() else {
            return;
        };
        if self.reject_locked_folder_action(&[&folder], "Reorder", cx) {
            return;
        }
        self.push_catalog_history(&["folder_entries", "quick_access"]);
        if let Some(library) = self.library.as_mut() {
            match library.move_folder(&folder, direction) {
                Ok(()) => {
                    self.status = format!("Folder reordered · {folder}");
                    self.reload_assets(cx);
                }
                Err(error) => self.status = format!("Folder reorder failed: {error:#}"),
            }
        }
        cx.notify();
    }

    pub(crate) fn rename_selected_folder(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let SidebarSelection::Folder(old_name) = self.selection.clone() else {
            return;
        };
        let new_name = self.new_folder_input.read(cx).value().trim().to_string();
        if new_name.is_empty() {
            self.status = "Type the new folder name first".into();
            cx.notify();
            return;
        }
        let resolved_new = if new_name.contains('/') {
            new_name.clone()
        } else if let Some((parent, _)) = old_name.rsplit_once('/') {
            format!("{parent}/{new_name}")
        } else {
            new_name.clone()
        };
        if self.reject_locked_folder_action(&[&old_name, &resolved_new], "Rename", cx) {
            return;
        }
        self.push_catalog_history(&["folder_entries", "quick_access"]);
        if let Some(library) = self.library.as_mut() {
            match library.rename_folder(&old_name, &new_name) {
                Ok(()) => {
                    let resolved = if new_name.contains('/') {
                        new_name.clone()
                    } else if let Some((parent, _)) = old_name.rsplit_once('/') {
                        format!("{parent}/{new_name}")
                    } else {
                        new_name.clone()
                    };
                    self.selection = SidebarSelection::Folder(resolved.clone());
                    self.status = format!("Folder renamed · {resolved}");
                    self.new_folder_input
                        .update(cx, |input, cx| input.set_value("", window, cx));
                    self.save_preferences();
                    self.reload_assets(cx);
                }
                Err(error) => self.status = format!("Folder rename failed: {error:#}"),
            }
        }
        cx.notify();
    }

    pub(crate) fn move_selected_folder_into_input(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let SidebarSelection::Folder(folder) = self.selection.clone() else {
            return;
        };
        let parent = self.new_folder_input.read(cx).value().trim().to_string();
        let destination = if parent.is_empty() {
            folder.rsplit('/').next().unwrap_or(&folder).to_string()
        } else {
            format!("{parent}/{}", folder.rsplit('/').next().unwrap_or(&folder))
        };
        if self.reject_locked_folder_action(&[&folder, &parent, &destination], "Move", cx) {
            return;
        }
        self.push_catalog_history(&["folder_entries", "quick_access"]);
        if let Some(library) = self.library.as_mut() {
            match library.move_folder_under(&folder, &parent) {
                Ok(new_name) => {
                    self.selection = SidebarSelection::Folder(new_name.clone());
                    self.status = format!("Folder moved · {folder} → {new_name}");
                    self.new_folder_input
                        .update(cx, |input, cx| input.set_value("", window, cx));
                    self.reload_assets(cx);
                    self.save_preferences();
                }
                Err(error) => self.status = format!("Folder move failed: {error:#}"),
            }
        }
        cx.notify();
    }

    pub(crate) fn merge_selected_folder(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let SidebarSelection::Folder(source) = self.selection.clone() else {
            return;
        };
        let target = self.new_folder_input.read(cx).value().trim().to_string();
        if target.is_empty() {
            self.status = "Type the merge target folder first".into();
            cx.notify();
            return;
        }
        if self.reject_locked_folder_action(&[&source, &target], "Merge", cx) {
            return;
        }
        self.push_catalog_history(&["folder_entries", "quick_access"]);
        if let Some(library) = self.library.as_mut() {
            match library.merge_folders(&source, &target) {
                Ok(()) => {
                    self.selection = SidebarSelection::Folder(target.clone());
                    self.status = format!("Folder merged · {source} → {target}");
                    self.new_folder_input
                        .update(cx, |input, cx| input.set_value("", window, cx));
                    self.save_preferences();
                    self.reload_assets(cx);
                }
                Err(error) => self.status = format!("Folder merge failed: {error:#}"),
            }
        }
        cx.notify();
    }

    pub(crate) fn delete_selected_folder(&mut self, cx: &mut Context<Self>) {
        let SidebarSelection::Folder(folder) = self.selection.clone() else {
            return;
        };
        if self.reject_locked_folder_action(&[&folder], "Delete", cx) {
            return;
        }
        self.push_catalog_history(&["folder_entries", "quick_access"]);
        if let Some(library) = self.library.as_mut() {
            match library.delete_folder(&folder) {
                Ok(()) => {
                    self.selection = SidebarSelection::All;
                    self.status = format!("Folder removed · {folder}");
                    self.save_preferences();
                    self.reload_assets(cx);
                }
                Err(error) => self.status = format!("Folder delete failed: {error:#}"),
            }
        }
        cx.notify();
    }

    pub(crate) fn delete_selected_smart_folder(&mut self, cx: &mut Context<Self>) {
        let SidebarSelection::SmartFolder(id) = self.selection.clone() else {
            return;
        };
        self.push_smart_folder_history();
        if let Some(library) = self.library.as_mut() {
            match library.remove_smart_folder(&id) {
                Ok(()) => {
                    self.selection = SidebarSelection::All;
                    self.status = "Smart folder removed".into();
                    self.save_preferences();
                    self.reload_assets(cx);
                }
                Err(error) => self.status = format!("Smart folder delete failed: {error:#}"),
            }
        }
        cx.notify();
    }

    pub(crate) fn create_folder_entry(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let name = self.new_folder_input.read(cx).value().trim().to_string();
        if name.is_empty() {
            return;
        }
        if let Some((folder_name, tag_text)) = name.split_once("::") {
            let folder_name = folder_name.trim().trim_matches('/');
            if folder_name.is_empty()
                || self.reject_locked_folder_action(&[folder_name], "Edit", cx)
            {
                if folder_name.is_empty() {
                    self.status = "Folder name is empty".into();
                    cx.notify();
                }
                return;
            }
            self.push_catalog_history(&["folder_entries", "quick_access"]);
            if let Some(library) = self.library.as_mut() {
                let folder_name = folder_name.trim().trim_matches('/').to_string();
                let mut entry = library
                    .folder_entries()
                    .unwrap_or_default()
                    .into_iter()
                    .find(|entry| entry.name == folder_name)
                    .unwrap_or_else(|| aerie::model::FolderEntry {
                        id: uuid::Uuid::new_v4().simple().to_string(),
                        name: folder_name.clone(),
                        parent: folder_name
                            .rsplit_once('/')
                            .map(|(parent, _)| parent.to_string()),
                        tags: Vec::new(),
                        password: None,
                        password_tips: None,
                        cover_id: None,
                        order_by: None,
                        sort_increase: None,
                    });
                entry.tags = tag_text
                    .split(',')
                    .map(str::trim)
                    .filter(|tag| !tag.is_empty())
                    .map(str::to_string)
                    .collect();
                match library.save_folder_entry(&entry) {
                    Ok(()) => {
                        self.status = format!(
                            "Folder auto-tags saved · {} · {}",
                            entry.name,
                            entry.tags.join(", ")
                        );
                        self.new_folder_input
                            .update(cx, |input, cx| input.set_value("", window, cx));
                        self.folder_creator_open = false;
                        self.reload_assets(cx);
                    }
                    Err(error) => self.status = format!("Folder auto-tags failed: {error:#}"),
                }
            }
            cx.notify();
            return;
        }
        if let Some((old_name, new_name)) = name.split_once("->") {
            if self.reject_locked_folder_action(&[old_name.trim(), new_name.trim()], "Rename", cx) {
                return;
            }
            self.push_catalog_history(&["folder_entries", "quick_access"]);
            if let Some(library) = self.library.as_mut() {
                match library.rename_folder(old_name.trim(), new_name.trim()) {
                    Ok(()) => {
                        self.status = format!("Folder renamed · {}", new_name.trim());
                        self.new_folder_input
                            .update(cx, |input, cx| input.set_value("", window, cx));
                        self.folder_creator_open = false;
                        self.reload_assets(cx);
                    }
                    Err(error) => self.status = format!("Folder rename failed: {error:#}"),
                }
            }
            cx.notify();
            return;
        }
        self.push_catalog_history(&["folder_entries", "quick_access"]);
        if let Some(library) = self.library.as_mut() {
            match library.create_folder(&name, None) {
                Ok(entry) => {
                    self.status = format!("Folder created · {}", entry.name);
                    self.new_folder_input
                        .update(cx, |input, cx| input.set_value("", window, cx));
                    self.folder_creator_open = false;
                }
                Err(error) => self.status = format!("Folder create failed: {error:#}"),
            }
        }
        cx.notify();
    }

    pub(crate) fn create_tag_group(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.tag_group_input.read(cx).value().trim().to_string();
        let mut parts = text.split("::");
        let Some(name) = parts.next() else {
            self.status = "Use Group :: tag1, tag2 :: color".into();
            cx.notify();
            return;
        };
        let Some(tag_text) = parts.next() else {
            self.status = "Use Group :: tag1, tag2 :: color".into();
            cx.notify();
            return;
        };
        let color = parts
            .next()
            .map(str::trim)
            .filter(|color| !color.is_empty());
        let name = name.trim();
        if name.is_empty() {
            return;
        }
        let tags = tag_text
            .split(',')
            .map(str::trim)
            .filter(|tag| !tag.is_empty())
            .map(str::to_string)
            .collect::<Vec<_>>();
        self.push_catalog_history(&["tag_entries", "tag_groups"]);
        let Some(library) = self.library.as_mut() else {
            return;
        };
        let mut groups = library.tag_groups().unwrap_or_default();
        let group = if let Some(existing) = groups.iter_mut().find(|group| group.name == name) {
            existing.tags = tags;
            if let Some(color) = color {
                existing.color = Some(color.to_string());
            }
            existing.clone()
        } else {
            TagGroup {
                id: uuid::Uuid::new_v4().simple().to_string(),
                name: name.to_string(),
                tags,
                color: color.map(str::to_string),
            }
        };
        match library.save_tag_group(&group) {
            Ok(_) => {
                self.status = format!("Tag group saved · {name}");
                self.tag_group_input
                    .update(cx, |input, cx| input.set_value("", window, cx));
                self.tag_groups_open = true;
            }
            Err(error) => self.status = format!("Tag group failed: {error:#}"),
        }
        cx.notify();
    }

    pub(crate) fn rename_selected_tag(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let SidebarSelection::Tag(old_name) = self.selection.clone() else {
            return;
        };
        let new_name = self.new_tag_input.read(cx).value().trim().to_string();
        if new_name.is_empty() {
            self.status = "Type the new tag name first".into();
            cx.notify();
            return;
        }
        self.push_catalog_history(&["tag_entries", "tag_groups"]);
        if let Some(library) = self.library.as_mut() {
            match library.rename_tag(&old_name, &new_name) {
                Ok(()) => {
                    self.selection = SidebarSelection::Tag(new_name.clone());
                    self.status = format!("Tag renamed · {new_name}");
                    self.new_tag_input
                        .update(cx, |input, cx| input.set_value("", window, cx));
                    self.save_preferences();
                    self.reload_assets(cx);
                }
                Err(error) => self.status = format!("Tag rename failed: {error:#}"),
            }
        }
        cx.notify();
    }

    pub(crate) fn merge_selected_tag(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let SidebarSelection::Tag(source) = self.selection.clone() else {
            return;
        };
        let target = self.new_tag_input.read(cx).value().trim().to_string();
        if target.is_empty() {
            self.status = "Type the merge target tag first".into();
            cx.notify();
            return;
        }
        self.push_catalog_history(&["tag_entries", "tag_groups"]);
        if let Some(library) = self.library.as_mut() {
            match library.merge_tags(&source, &target) {
                Ok(()) => {
                    self.selection = SidebarSelection::Tag(target.clone());
                    self.status = format!("Tag merged · {source} → {target}");
                    self.new_tag_input
                        .update(cx, |input, cx| input.set_value("", window, cx));
                    self.save_preferences();
                    self.reload_assets(cx);
                }
                Err(error) => self.status = format!("Tag merge failed: {error:#}"),
            }
        }
        cx.notify();
    }

    pub(crate) fn delete_selected_tag(&mut self, cx: &mut Context<Self>) {
        let SidebarSelection::Tag(tag) = self.selection.clone() else {
            return;
        };
        self.push_catalog_history(&["tag_entries", "tag_groups"]);
        if let Some(library) = self.library.as_mut() {
            match library.delete_tag(&tag) {
                Ok(()) => {
                    self.selection = SidebarSelection::All;
                    self.status = format!("Tag removed · {tag}");
                    self.save_preferences();
                    self.reload_assets(cx);
                }
                Err(error) => self.status = format!("Tag delete failed: {error:#}"),
            }
        }
        cx.notify();
    }

    pub(crate) fn move_selected_tag(&mut self, direction: i32, cx: &mut Context<Self>) {
        let SidebarSelection::Tag(tag) = self.selection.clone() else {
            return;
        };
        self.push_catalog_history(&["tag_entries", "tag_groups"]);
        if let Some(library) = self.library.as_mut() {
            match library.move_tag(&tag, direction) {
                Ok(()) => self.status = "Tag order updated".into(),
                Err(error) => self.status = format!("Tag reorder failed: {error:#}"),
            }
        }
        cx.notify();
    }

    pub(crate) fn move_selected_tag_group(&mut self, direction: i32, cx: &mut Context<Self>) {
        let SidebarSelection::TagGroup(id) = self.selection.clone() else {
            return;
        };
        self.push_catalog_history(&["tag_entries", "tag_groups"]);
        if let Some(library) = self.library.as_mut() {
            match library.move_tag_group(&id, direction) {
                Ok(()) => self.status = "Tag group order updated".into(),
                Err(error) => self.status = format!("Tag group reorder failed: {error:#}"),
            }
        }
        cx.notify();
    }

    pub(crate) fn remove_selected_tag_group(&mut self, cx: &mut Context<Self>) {
        let SidebarSelection::TagGroup(id) = &self.selection else {
            return;
        };
        let id = id.clone();
        self.push_catalog_history(&["tag_entries", "tag_groups"]);
        if let Some(library) = self.library.as_mut() {
            match library.remove_tag_group(&id) {
                Ok(_) => {
                    self.selection = SidebarSelection::All;
                    self.status = "Tag group removed".into();
                    self.save_preferences();
                }
                Err(error) => self.status = format!("Remove tag group failed: {error:#}"),
            }
        }
        cx.notify();
    }

    pub(crate) fn toggle_selected_tag_star(&mut self, cx: &mut Context<Self>) {
        let SidebarSelection::Tag(tag) = self.selection.clone() else {
            return;
        };
        self.push_catalog_history(&["tag_entries", "tag_groups"]);
        let Some(library) = self.library.as_mut() else {
            return;
        };
        let starred = library
            .tag_entries()
            .unwrap_or_default()
            .into_iter()
            .find(|entry| entry.name == tag)
            .is_some_and(|entry| entry.starred);
        match library.upsert_tag(&tag, !starred) {
            Ok(_) => {
                self.status = format!(
                    "Tag {} · {tag}",
                    if starred { "unstarred" } else { "starred" }
                );
            }
            Err(error) => self.status = format!("Tag star failed: {error:#}"),
        }
        cx.notify();
    }

    pub(crate) fn create_tag_entry(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let name = self.new_tag_input.read(cx).value().trim().to_string();
        if name.is_empty() {
            return;
        }
        if let Some((old_name, new_name)) = name.split_once("->") {
            self.push_catalog_history(&["tag_entries", "tag_groups"]);
            if let Some(library) = self.library.as_mut() {
                match library.rename_tag(old_name.trim(), new_name.trim()) {
                    Ok(()) => {
                        self.status = format!("Tag renamed · {}", new_name.trim());
                        self.new_tag_input
                            .update(cx, |input, cx| input.set_value("", window, cx));
                        self.tag_creator_open = false;
                        self.reload_assets(cx);
                    }
                    Err(error) => self.status = format!("Tag rename failed: {error:#}"),
                }
            }
            cx.notify();
            return;
        }
        self.push_catalog_history(&["tag_entries", "tag_groups"]);
        if let Some(library) = self.library.as_mut() {
            match library.upsert_tag(&name, false) {
                Ok(entry) => {
                    self.status = format!("Tag created · {}", entry.name);
                    self.new_tag_input
                        .update(cx, |input, cx| input.set_value("", window, cx));
                    self.tag_creator_open = false;
                }
                Err(error) => self.status = format!("Tag create failed: {error:#}"),
            }
        }
        cx.notify();
    }

    pub(crate) fn edit_selected_smart_folder(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let SidebarSelection::SmartFolder(id) = &self.selection else {
            return;
        };
        let Some(folder) = self
            .smart_folders
            .iter()
            .find(|folder| folder.id == *id)
            .cloned()
        else {
            return;
        };
        self.smart_name_input.update(cx, |input, cx| {
            input.set_value(folder.name.clone(), window, cx)
        });
        self.smart_parent_index = folder
            .parent
            .as_ref()
            .and_then(|parent| {
                self.smart_folders
                    .iter()
                    .position(|candidate| candidate.id == *parent)
            })
            .map(|index| index + 1)
            .unwrap_or(0);
        let fields = smart_rule_fields();
        let source_conditions = if folder.conditions.is_empty() {
            vec![SmartCondition {
                rules: folder.rules.clone(),
                match_mode: if folder.match_any { "OR" } else { "AND" }.into(),
                boolean: "TRUE".into(),
            }]
        } else {
            folder.conditions.clone()
        };
        self.smart_conditions = source_conditions
            .into_iter()
            .map(|condition| {
                let rows = condition
                    .rules
                    .iter()
                    .map(|rule| {
                        let builder_field = match rule.field.as_str() {
                            "notes" => "annotation",
                            "size" => "fileSize",
                            other => other,
                        };
                        let field_index = fields
                            .iter()
                            .position(|spec| spec.field == builder_field)
                            .unwrap_or(0);
                        let mut row = smart_rule_builder_row(window, cx, field_index);
                        let operators = fields[field_index].operators;
                        row.op_index = operators
                            .iter()
                            .position(|operator| *operator == rule.op)
                            .unwrap_or(0);
                        row.value_input.update(cx, |input, cx| {
                            input.set_value(rule.value.clone(), window, cx)
                        });
                        row
                    })
                    .collect::<Vec<_>>();
                SmartConditionBuilder {
                    rows: if rows.is_empty() {
                        vec![smart_rule_builder_row(window, cx, 0)]
                    } else {
                        rows
                    },
                    match_any: condition.match_mode == "OR",
                    boolean_true: condition.boolean != "FALSE",
                }
            })
            .collect();
        if self.smart_conditions.is_empty() {
            self.smart_conditions.push(SmartConditionBuilder {
                rows: vec![smart_rule_builder_row(window, cx, 0)],
                match_any: false,
                boolean_true: true,
            });
        }
        self.editing_smart_folder = Some(id.clone());
        self.smart_builder_open = true;
        self.status = format!("Editing smart folder · {}", folder.name);
        cx.notify();
    }

    pub(crate) fn add_smart_condition(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.smart_conditions.push(SmartConditionBuilder {
            rows: vec![smart_rule_builder_row(window, cx, 0)],
            match_any: false,
            boolean_true: true,
        });
        cx.notify();
    }

    pub(crate) fn add_smart_rule_row(
        &mut self,
        condition_index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(condition) = self.smart_conditions.get_mut(condition_index) {
            condition.rows.push(smart_rule_builder_row(window, cx, 0));
        }
        cx.notify();
    }

    pub(crate) fn smart_condition_editor(
        &self,
        condition_index: usize,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(condition) = self.smart_conditions.get(condition_index) else {
            return div().into_any_element();
        };
        v_flex()
            .w_full()
            .gap_1()
            .p_2()
            .rounded_md()
            .bg(rgb(th(0xf7f8fb, 0x252830)))
            .border_1()
            .border_color(rgb(th(0xe4e6ec, 0x343842)))
            .child(
                h_flex()
                    .w_full()
                    .items_center()
                    .gap_1()
                    .child(
                        div()
                            .flex_1()
                            .text_xs()
                            .text_color(rgb(th(0x6d7280, 0x969da8)))
                            .child(format!("Condition group {}", condition_index + 1)),
                    )
                    .child(
                        Button::new(SharedString::from(format!(
                            "smart-condition-boolean-{condition_index}"
                        )))
                        .outline()
                        .xsmall()
                        .label(if condition.boolean_true {
                            "TRUE"
                        } else {
                            "FALSE"
                        })
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if let Some(condition) = this.smart_conditions.get_mut(condition_index)
                            {
                                condition.boolean_true = !condition.boolean_true;
                            }
                            cx.notify();
                        })),
                    )
                    .child(
                        Button::new(SharedString::from(format!(
                            "smart-condition-match-{condition_index}"
                        )))
                        .outline()
                        .xsmall()
                        .label(if condition.match_any { "ANY" } else { "ALL" })
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if let Some(condition) = this.smart_conditions.get_mut(condition_index)
                            {
                                condition.match_any = !condition.match_any;
                            }
                            cx.notify();
                        })),
                    )
                    .child(
                        Button::new(SharedString::from(format!(
                            "smart-condition-remove-{condition_index}"
                        )))
                        .ghost()
                        .xsmall()
                        .label(tr("×"))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if this.smart_conditions.len() > 1 {
                                this.smart_conditions.remove(condition_index);
                            }
                            cx.notify();
                        })),
                    ),
            )
            .children(
                (0..condition.rows.len())
                    .map(|row_index| self.smart_rule_row(condition_index, row_index, cx)),
            )
            .child(
                Button::new(SharedString::from(format!(
                    "smart-add-rule-{condition_index}"
                )))
                .ghost()
                .xsmall()
                .label(tr("Add rule"))
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.add_smart_rule_row(condition_index, window, cx)
                })),
            )
            .into_any_element()
    }

    pub(crate) fn smart_rule_row(
        &self,
        condition_index: usize,
        row_index: usize,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(row) = self
            .smart_conditions
            .get(condition_index)
            .and_then(|condition| condition.rows.get(row_index))
        else {
            return div().into_any_element();
        };
        let fields = smart_rule_fields();
        let spec = fields[row.field_index.min(fields.len() - 1)];
        let op = spec.operators[row.op_index.min(spec.operators.len() - 1)];
        h_flex()
            .w_full()
            .items_center()
            .gap_1()
            .child(
                Button::new(SharedString::from(format!(
                    "smart-field-{condition_index}-{row_index}"
                )))
                .outline()
                .xsmall()
                .label(spec.label)
                .on_click(cx.listener(move |this, _, window, cx| {
                    if let Some(row) = this
                        .smart_conditions
                        .get_mut(condition_index)
                        .and_then(|condition| condition.rows.get_mut(row_index))
                    {
                        row.field_index = (row.field_index + 1) % smart_rule_fields().len();
                        row.op_index = 0;
                        let spec = smart_rule_fields()[row.field_index];
                        row.value_input.update(cx, |input, cx| {
                            input.set_placeholder(spec.placeholder, window, cx)
                        });
                    }
                    cx.notify();
                })),
            )
            .child(
                Button::new(SharedString::from(format!(
                    "smart-op-{condition_index}-{row_index}"
                )))
                .outline()
                .xsmall()
                .label(op)
                .on_click(cx.listener(move |this, _, _, cx| {
                    if let Some(row) = this
                        .smart_conditions
                        .get_mut(condition_index)
                        .and_then(|condition| condition.rows.get_mut(row_index))
                    {
                        let spec =
                            smart_rule_fields()[row.field_index.min(smart_rule_fields().len() - 1)];
                        row.op_index = (row.op_index + 1) % spec.operators.len();
                    }
                    cx.notify();
                })),
            )
            .child(div().flex_1().child(Input::new(&row.value_input).small()))
            .child(
                Button::new(SharedString::from(format!(
                    "smart-remove-{condition_index}-{row_index}"
                )))
                .ghost()
                .xsmall()
                .label(tr("×"))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.remove_smart_rule_row(condition_index, row_index, cx)
                })),
            )
            .into_any_element()
    }

    pub(crate) fn remove_smart_rule_row(
        &mut self,
        condition_index: usize,
        row_index: usize,
        cx: &mut Context<Self>,
    ) {
        if let Some(condition) = self.smart_conditions.get_mut(condition_index)
            && condition.rows.len() > 1
            && row_index < condition.rows.len()
        {
            condition.rows.remove(row_index);
        }
        cx.notify();
    }
}
