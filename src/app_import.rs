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
        let control = Arc::new(ImportControl::default());
        self.import_control = Some(control.clone());
        self.import_errors.clear();
        self.status = format!("Importing {} paths…", paths.len());
        cx.notify();
        let task_control = control.clone();
        let task = cx.background_spawn(async move {
            let mut library = Library::open(root)?;
            library.import_paths_with_control(&paths, Some(task_control))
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
                        app.status = if report.cancelled {
                            format!(
                                "Import cancelled · {} imported · {} skipped",
                                report.imported, report.skipped
                            )
                        } else if report.failed == 0 {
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
        let Some(library) = self.library.as_mut() else {
            return;
        };
        let directory = auto_import_dir(&library.root);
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
        let mut imported = 0;
        let mut failed = 0;
        for path in stable.into_iter().take(8) {
            match library.import_paths(std::slice::from_ref(&path)) {
                Ok(report) if report.imported > 0 => {
                    imported += report.imported;
                    let _ = std::fs::remove_file(&path);
                    self.auto_import_seen.remove(&path);
                }
                Ok(report) => {
                    failed += report.failed.max(1);
                }
                Err(_) => failed += 1,
            }
        }
        if imported > 0 || failed > 0 {
            self.reload_assets(cx);
            self.status = if failed > 0 {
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
            cx.notify();
        }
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
        let url = self.url_input.read(cx).value().trim().to_string();
        if url.is_empty() {
            return;
        }
        self.start_url_import(url, cx);
    }

    pub(crate) fn start_url_import(&mut self, url: String, cx: &mut Context<Self>) {
        let Some(root) = self.library.as_ref().map(|library| library.root.clone()) else {
            self.status = "Library is not available".into();
            cx.notify();
            return;
        };
        self.status = "Downloading URL…".into();
        cx.notify();
        let task = cx.background_spawn(async move {
            let mut library = Library::open(root)?;
            library.import_url(&url)
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            this.update(cx, |app, cx| match result {
                Ok(report) => {
                    app.status = if report.failed == 0 {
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
            })
            .ok();
        })
        .detach();
    }
}
