use crate::*;

impl Aerie {
    pub(crate) fn import_with(&mut self, directories: bool, cx: &mut Context<Self>) {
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

    pub(crate) fn import_paths(&mut self, paths: Vec<PathBuf>, cx: &mut Context<Self>) {
        let Some(root) = self.library.as_ref().map(|library| library.root.clone()) else {
            self.status = "Library is not available".into();
            cx.notify();
            return;
        };
        if self.import_control.is_some() {
            self.status = "An import is already running".into();
            cx.notify();
            return;
        }
        self.status = format!("Checking {} paths for duplicates…", paths.len());
        cx.notify();
        let check_paths = paths.clone();
        let task = cx.background_spawn(async move {
            let library = Library::open(root)?;
            library.find_import_duplicates(&check_paths)
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            this.update(cx, |app, cx| match result {
                Ok(duplicates) if !duplicates.is_empty() => {
                    app.status = format!(
                        "{} duplicate file(s) already in the library · choose how to import",
                        duplicates.len()
                    );
                    app.pending_import_duplicates = Some((paths, duplicates));
                    cx.notify();
                }
                Ok(_) => app.start_import_paths(
                    paths,
                    aerie::library::DuplicateImportPolicy::KeepBoth,
                    cx,
                ),
                Err(error) => {
                    app.status = format!("Duplicate check failed; importing: {error:#}");
                    app.start_import_paths(
                        paths,
                        aerie::library::DuplicateImportPolicy::KeepBoth,
                        cx,
                    );
                }
            })
            .ok();
        })
        .detach();
    }

    pub(crate) fn resolve_import_duplicates(
        &mut self,
        policy: aerie::library::DuplicateImportPolicy,
        cx: &mut Context<Self>,
    ) {
        let Some((paths, _duplicates)) = self.pending_import_duplicates.take() else {
            return;
        };
        self.start_import_paths(paths, policy, cx);
    }

    pub(crate) fn cancel_import_duplicates(&mut self, cx: &mut Context<Self>) {
        self.pending_import_duplicates = None;
        self.status = "Import cancelled".into();
        cx.notify();
    }

    pub(crate) fn start_import_paths(
        &mut self,
        paths: Vec<PathBuf>,
        policy: aerie::library::DuplicateImportPolicy,
        cx: &mut Context<Self>,
    ) {
        let Some(root) = self.library.as_ref().map(|library| library.root.clone()) else {
            self.status = "Library is not available".into();
            cx.notify();
            return;
        };
        if self.import_control.is_some() {
            self.status = "An import is already running".into();
            cx.notify();
            return;
        }
        let control = Arc::new(ImportControl::default());
        self.import_control = Some(control.clone());
        self.import_errors.clear();
        self.status = format!("Importing {} paths…", paths.len());
        cx.notify();
        let task_control = control.clone();
        let options = aerie::library::ImportOptions {
            preserve_folders: true,
            duplicate_policy: policy,
        };
        let task = cx.background_spawn(async move {
            let mut library = Library::open(root)?;
            library.import_paths_with_options(&paths, Some(task_control), options)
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
                            .import_control
                            .as_ref()
                            .is_some_and(|current| Arc::ptr_eq(current, &progress_control));
                        if !active {
                            return false;
                        }
                        let (completed, total) = progress_control.progress();
                        app.status = if total == 0 {
                            "Preparing import…".to_string()
                        } else if let Some(active) = progress_control.active_summary() {
                            format!("Importing · {completed}/{total} files · {active}")
                        } else {
                            format!("Importing · {completed}/{total} files")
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
        cx.spawn(async move |this, cx| {
            let result = task.await;
            this.update(cx, |app, cx| {
                app.import_control = None;
                match result {
                    Ok(report) => {
                        app.pending_import_resume = if report.cancelled {
                            report.skipped_paths.clone()
                        } else {
                            Vec::new()
                        };
                        app.import_errors = report.errors.iter().take(20).cloned().collect();
                        let reused = if report.reused > 0 {
                            format!(" · {} reused", report.reused)
                        } else {
                            String::new()
                        };
                        app.status = if report.cancelled {
                            format!(
                                "Import cancelled · {} imported · {} skipped",
                                report.imported, report.skipped
                            )
                        } else if report.failed == 0 {
                            format!("Imported {} assets{reused}", report.imported)
                        } else {
                            format!(
                                "Imported {} assets{reused} · {} failed",
                                report.imported, report.failed
                            )
                        };
                        app.reload_assets(cx);
                        if let Some(first) = report.assets.first() {
                            app.selected_asset = Some(first.id.clone());
                        }
                        if !app.pending_urls_after_import.is_empty() && app.import_control.is_none()
                        {
                            let urls = std::mem::take(&mut app.pending_urls_after_import);
                            app.start_url_imports(urls, cx);
                        }
                    }
                    Err(error) => {
                        app.pending_urls_after_import.clear();
                        app.status = format!("Import failed: {error:#}");
                        cx.notify();
                    }
                }
            })
            .ok();
        })
        .detach();
    }

    pub(crate) fn import_error_bar(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.import_errors.is_empty() {
            return None;
        }
        let count = self.import_errors.len();
        let details = self
            .import_errors
            .iter()
            .take(3)
            .map(|error| {
                if error.chars().count() > 180 {
                    format!("{}…", error.chars().take(177).collect::<String>())
                } else {
                    error.clone()
                }
            })
            .collect::<Vec<_>>();
        Some(
            h_flex()
                .mx_5()
                .mb_2()
                .p_3()
                .rounded_lg()
                .bg(rgb(th(0xfff0ed, 0x552c28)))
                .border_1()
                .border_color(rgb(th(0xe5a59d, 0x7a453f)))
                .items_center()
                .justify_between()
                .child(
                    v_flex()
                        .gap_1()
                        .child(
                            div()
                                .text_sm()
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(format!("Import finished with {count} error(s)")),
                        )
                        .children(details.into_iter().map(|detail| {
                            div()
                                .text_xs()
                                .text_color(rgb(th(0x7a453f, 0xf0b7b0)))
                                .child(detail)
                        })),
                )
                .child(
                    Button::new("clear-import-errors")
                        .outline()
                        .xsmall()
                        .label(tr("Dismiss"))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.import_errors.clear();
                            cx.notify();
                        })),
                )
                .into_any_element(),
        )
    }

    pub(crate) fn cancel_import(&mut self, cx: &mut Context<Self>) {
        if let Some(control) = &self.import_control {
            control.cancel();
            self.status = "Cancelling import after the current file…".into();
        } else {
            self.status = "No import is running".into();
        }
        cx.notify();
    }

    pub(crate) fn resume_import(&mut self, cx: &mut Context<Self>) {
        if self.pending_import_resume.is_empty() {
            self.status = "No cancelled import is waiting to resume".into();
            cx.notify();
            return;
        }
        let paths = std::mem::take(&mut self.pending_import_resume);
        self.import_paths(paths, cx);
    }

    pub(crate) fn scan_auto_import(&mut self, cx: &mut Context<Self>) {
        if !self.auto_import_enabled || self.auto_import_running {
            return;
        }
        let Some(library_root) = self.library.as_ref().map(|library| library.root.clone()) else {
            return;
        };
        let directory = auto_import_dir(&library_root);
        if std::fs::create_dir_all(&directory).is_err() {
            return;
        }
        let mut files = std::fs::read_dir(&directory)
            .ok()
            .into_iter()
            .flatten()
            .filter_map(|entry| entry.ok().map(|entry| entry.path()))
            .filter(|path| path.is_file())
            .filter(|path| {
                let name = path
                    .file_name()
                    .map(|name| name.to_string_lossy().to_string())
                    .unwrap_or_default();
                !name.starts_with('.') && !name.contains(".tmp")
            })
            .collect::<Vec<_>>();
        files.sort();
        let mut stable = Vec::new();
        let mut present = HashSet::new();
        for path in files {
            present.insert(path.clone());
            let Ok(metadata) = std::fs::metadata(&path) else {
                continue;
            };
            let modified = metadata
                .modified()
                .ok()
                .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|duration| duration.as_millis() as u64)
                .unwrap_or_default();
            let signature = (metadata.len(), modified);
            let minimum_size = if path.extension().is_some_and(|extension| extension == "svg") {
                1
            } else {
                1000
            };
            if metadata.len() < minimum_size {
                continue;
            }
            if self.auto_import_seen.get(&path) == Some(&signature) {
                stable.push(path);
            } else {
                self.auto_import_seen.insert(path, signature);
            }
        }
        self.auto_import_seen
            .retain(|path, _| present.contains(path));
        if stable.is_empty() {
            return;
        }
        let batch = stable.into_iter().take(8).collect::<Vec<_>>();
        self.auto_import_running = true;
        let log_directory = directory.clone();
        let task = cx.background_spawn(async move {
            let mut library = Library::open(library_root)?;
            let mut imported = 0usize;
            let mut failed = 0usize;
            let mut remove_paths = Vec::new();
            for path in batch {
                match library.import_paths_with_options(
                    std::slice::from_ref(&path),
                    None,
                    aerie::library::ImportOptions {
                        preserve_folders: false,
                        duplicate_policy: aerie::library::DuplicateImportPolicy::ReuseExisting,
                    },
                ) {
                    Ok(report) if report.imported + report.reused > 0 => {
                        imported += report.imported + report.reused;
                        if std::fs::remove_file(&path).is_ok() {
                            remove_paths.push(path);
                        }
                    }
                    Ok(_) => failed += 1,
                    Err(_) => failed += 1,
                }
            }
            anyhow::Ok((imported, failed, remove_paths, log_directory))
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            this.update(cx, |app, cx| {
                app.auto_import_running = false;
                match result {
                    Ok((imported, failed, removed, directory)) if imported > 0 || failed > 0 => {
                        for path in removed {
                            app.auto_import_seen.remove(&path);
                        }
                        app.status = if failed > 0 {
                            format!(
                                "Auto-imported {imported} file(s) · {failed} failed · {}",
                                directory.display()
                            )
                        } else {
                            format!(
                                "Auto-imported {imported} file(s) · drop files in {}",
                                directory.display()
                            )
                        };
                        app.reload_assets(cx);
                    }
                    Ok(_) => {}
                    Err(error) => {
                        app.status = format!("Auto-import failed: {error:#}");
                        cx.notify();
                    }
                }
            })
            .ok();
        })
        .detach();
    }

    pub(crate) fn toggle_auto_import(&mut self, cx: &mut Context<Self>) {
        self.auto_import_enabled = !self.auto_import_enabled;
        self.save_preferences();
        self.status = if self.auto_import_enabled {
            if let Some(library) = &self.library {
                let directory = auto_import_dir(&library.root);
                let _ = std::fs::create_dir_all(&directory);
                format!("Auto-import enabled · {}", directory.display())
            } else {
                "Auto-import enabled".into()
            }
        } else {
            "Auto-import disabled".into()
        };
        cx.notify();
    }

    pub(crate) fn import_clipboard_image(
        &mut self,
        image: gpui_kit::Image,
        cx: &mut Context<Self>,
    ) {
        let Some(root) = self.library.as_ref().map(|library| library.root.clone()) else {
            self.status = "Library is not available".into();
            cx.notify();
            return;
        };
        let extension = image.format.extension().to_string();
        let name = format!(
            "clipboard-{}.{}",
            chrono::Utc::now().format("%Y%m%d-%H%M%S"),
            extension
        );
        self.status = "Importing clipboard image…".into();
        cx.notify();
        let task = cx.background_spawn(async move {
            let mut library = Library::open(root)?;
            library.import_bytes(&name, &image.bytes)
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            this.update(cx, |app, cx| match result {
                Ok(asset) => {
                    app.status = format!("Imported clipboard image · {}", asset.name);
                    app.selected_assets.clear();
                    app.selected_asset = Some(asset.id.clone());
                    app.reload_assets(cx);
                }
                Err(error) => {
                    app.status = format!("Clipboard image import failed: {error:#}");
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    pub(crate) fn import_url(&mut self, cx: &mut Context<Self>) {
        let text = self.url_input.read(cx).value().trim().to_string();
        let urls = text
            .split(|character: char| character.is_whitespace() || character == ',')
            .map(str::trim)
            .filter(|value| value.starts_with("http://") || value.starts_with("https://"))
            .map(str::to_string)
            .collect::<Vec<_>>();
        if urls.is_empty() {
            self.status = "Enter at least one http(s) URL".into();
            cx.notify();
            return;
        }
        self.start_url_imports(urls, cx);
    }

    pub(crate) fn start_url_imports(&mut self, urls: Vec<String>, cx: &mut Context<Self>) {
        let Some(root) = self.library.as_ref().map(|library| library.root.clone()) else {
            self.status = "Library is not available".into();
            cx.notify();
            return;
        };
        if urls.is_empty() {
            return;
        }
        if self.import_control.is_some() {
            self.status = "An import is already running".into();
            cx.notify();
            return;
        }
        let control = Arc::new(ImportControl::default());
        control.add_total(urls.len());
        self.import_control = Some(control.clone());
        self.import_errors.clear();
        self.status = format!("Downloading {} URL(s)…", urls.len());
        cx.notify();
        let task_control = control.clone();
        let task = cx.background_spawn(async move {
            let mut library = Library::open(root)?;
            let mut report = aerie::library::ImportReport::default();
            for url in urls {
                if task_control.is_cancelled() {
                    report.cancelled = true;
                    break;
                }
                let path = PathBuf::from(&url);
                task_control.begin_file(&path);
                match library.import_url(&url) {
                    Ok(source) => {
                        report.imported += source.imported;
                        report.reused += source.reused;
                        report.failed += source.failed;
                        report.assets.extend(source.assets);
                        report.errors.extend(source.errors);
                    }
                    Err(error) => {
                        report.failed += 1;
                        report.errors.push(format!("{url}: {error:#}"));
                    }
                }
                task_control.finish_file(&path);
                task_control.complete_one();
            }
            anyhow::Ok(report)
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
                            .import_control
                            .as_ref()
                            .is_some_and(|current| Arc::ptr_eq(current, &progress_control));
                        if !active {
                            return false;
                        }
                        let (completed, total) = progress_control.progress();
                        app.status = if let Some(active) = progress_control.active_summary() {
                            format!("Importing URL · {completed}/{total} · {active}")
                        } else {
                            format!("Importing URL · {completed}/{total}")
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
        cx.spawn(async move |this, cx| {
            let result = task.await;
            this.update(cx, |app, cx| {
                app.import_control = None;
                match result {
                    Ok(report) => {
                        app.import_errors = report.errors.iter().take(20).cloned().collect();
                        app.status = if report.cancelled {
                            format!("URL import cancelled · {} imported", report.imported)
                        } else if report.failed == 0 {
                            format!("Imported {} URL assets", report.imported)
                        } else {
                            format!(
                                "Imported {} URL assets · {} failed",
                                report.imported, report.failed
                            )
                        };
                        app.url_import_open = false;
                        app.reload_assets(cx);
                        if let Some(first) = report.assets.first() {
                            app.selected_assets.clear();
                            app.selected_asset = Some(first.id.clone());
                        }
                    }
                    Err(error) => {
                        app.status = format!("URL import failed: {error:#}");
                        cx.notify();
                    }
                }
            })
            .ok();
        })
        .detach();
    }
}
