use crate::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SelectedExportMode {
    Bundle,
    FilesOnly,
    EaglepackOnly,
    CsvOnly,
    CsvSafeOnly,
}

fn planned_bundle_export_jobs(
    assets: &[Asset],
    destination_directory: &std::path::Path,
) -> Vec<aerie::library::BundleExportJob> {
    use aerie::library::{BundleExportJob, BundleExportJobKind};
    let mut reserved = std::collections::HashSet::new();
    let csv_target = aerie::library::unique_export_path_with_reserved(
        destination_directory,
        "metadata.csv",
        &mut reserved,
    );
    let mut jobs = vec![BundleExportJob {
        kind: BundleExportJobKind::MetadataCsv {
            assets: assets.to_vec(),
            target: csv_target,
        },
        label: "metadata.csv".into(),
    }];
    for asset in assets {
        let target = aerie::library::unique_export_path_with_reserved(
            destination_directory,
            &asset.name,
            &mut reserved,
        );
        jobs.push(BundleExportJob {
            kind: BundleExportJobKind::OriginalFile {
                source: asset.managed_path.clone(),
                target,
            },
            label: asset.name.clone(),
        });
    }
    let pack_target = aerie::library::unique_export_path_with_reserved(
        destination_directory,
        "selection.eaglepack",
        &mut reserved,
    );
    jobs.push(BundleExportJob {
        kind: BundleExportJobKind::Eaglepack {
            assets: assets.to_vec(),
            target: pack_target,
        },
        label: "selection.eaglepack".into(),
    });
    jobs.push(BundleExportJob {
        kind: BundleExportJobKind::EagleLibrary {
            assets: assets.to_vec(),
            target: destination_directory.join("eagle-library"),
        },
        label: "eagle-library".into(),
    });
    jobs
}

impl Aerie {
    pub(crate) fn set_library_icon(&mut self, cx: &mut Context<Self>) {
        let Some(root) = self.library.as_ref().map(|library| library.root.clone()) else {
            return;
        };
        let receiver = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Choose a library icon image".into()),
        });
        cx.spawn(async move |this, cx| {
            let result = receiver.await;
            this.update(cx, |app, cx| {
                match result {
                    Ok(Ok(Some(paths))) => {
                        if let Some(path) = paths.first() {
                            let outcome = image::open(path).and_then(|image| {
                                image.thumbnail(512, 512).save(root.join("icon.png"))
                            });
                            app.status = match outcome {
                                Ok(()) => "Library icon updated".into(),
                                Err(error) => format!("Library icon failed: {error:#}"),
                            };
                        }
                    }
                    Ok(Ok(None)) => app.status = "Library icon selection cancelled".into(),
                    Ok(Err(error)) => app.status = format!("File picker error: {error:#}"),
                    Err(error) => app.status = format!("File picker channel closed: {error:#}"),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    pub(crate) fn cycle_cache_budget(&mut self, cx: &mut Context<Self>) {
        self.cache_budget_mb = match self.cache_budget_mb {
            0..=256 => 1024,
            257..=1024 => 4096,
            _ => 256,
        };
        self.save_preferences();
        if let Some(library) = self.library.as_ref() {
            let reclaimed = aerie::library::enforce_cache_budget(
                &library.root,
                self.cache_budget_mb.saturating_mul(1024 * 1024),
            );
            self.status = format!(
                "Generated cache budget · {} MiB · reclaimed {} MiB",
                self.cache_budget_mb,
                reclaimed / (1024 * 1024)
            );
        }
        cx.notify();
    }

    pub(crate) fn enable_ai_model_download(&mut self, cx: &mut Context<Self>) {
        if aerie::neural::neural_cache_ready() {
            self.status = "Local CLIP model cache is already available · no download needed".into();
            cx.notify();
            return;
        }
        match aerie::neural::grant_neural_download_consent() {
            Ok(()) => {
                self.status = "AI model download consented · downloading local OpenAI CLIP ViT-B/32 text+vision ONNX models (~580 MB, MIT license, Qdrant FastEmbed Hugging Face source)…".into();
                let task =
                    cx.background_spawn(async move { aerie::neural::prewarm_neural_models() });
                cx.spawn(async move |this, cx| {
                    let ready = task.await;
                    this.update(cx, |app, cx| {
                        app.status = if ready {
                            "Local CLIP models ready · neural AI search runs offline".into()
                        } else {
                            "CLIP download failed or incomplete · deterministic offline mock remains active".into()
                        };
                        cx.notify();
                    }).ok();
                }).detach();
            }
            Err(error) => self.status = format!("AI consent could not be saved: {error:#}"),
        }
        cx.notify();
    }

    pub(crate) fn copy_api_pairing_code(&mut self, cx: &mut Context<Self>) {
        if let Some(code) = api::pairing_code() {
            cx.write_to_clipboard(gpui::ClipboardItem::new_string(code));
            self.status =
                "API pairing code copied · paste it in the Aerie browser extension".into();
        } else {
            self.status = "API pairing code is unavailable until the local API starts".into();
        }
        cx.notify();
    }

    pub(crate) fn toggle_local_api(&mut self, cx: &mut Context<Self>) {
        let enabled = !self.local_api_enabled;
        if api::set_local_api_enabled(enabled) {
            self.local_api_enabled = enabled;
            self.save_preferences();
            self.status = if enabled {
                "Local API enabled · extension and plugin access use installation-bound tokens"
                    .into()
            } else {
                "Local API disabled · only minimal health and isolated plugin shell remain".into()
            };
        } else {
            self.status = "Local API security state is unavailable".into();
        }
        cx.notify();
    }

    pub(crate) fn backup_library(&mut self, cx: &mut Context<Self>) {
        let Some(root) = self.library.as_ref().map(|library| library.root.clone()) else {
            self.status = "Library is not available".into();
            cx.notify();
            return;
        };
        let receiver = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("Choose backup destination".into()),
        });
        cx.spawn(async move |this, cx| {
            let result = receiver.await;
            this.update(cx, |app, cx| {
                match result {
                    Ok(Ok(Some(paths))) => {
                        if let Some(parent) = paths.first().cloned() {
                            app.status = "Backing up library…".into();
                            cx.notify();
                            let control = Arc::new(aerie::library::ImportControl::default());
                            app.backup_control = Some(control.clone());
                            let task = cx.background_spawn(async move {
                                let name = root
                                    .file_name()
                                    .and_then(|name| name.to_str())
                                    .unwrap_or("library.aerielib");
                                let stamp = chrono::Utc::now().format("%Y%m%d-%H%M%S");
                                let target = parent.join(format!(
                                    "{}-{stamp}",
                                    name.trim_end_matches(".aerielib")
                                ));
                                let library = Library::open(root.clone())?;
                                library.backup_to_with_control(&target, Some(control))?;
                                anyhow::Ok(target)
                            });
                            cx.spawn(async move |this, cx| {
                                let result = task.await;
                                this.update(cx, |app, cx| {
                                    app.backup_control = None;
                                    app.status = match result {
                                        Ok(target) => {
                                            format!("Library backup created · {}", target.display())
                                        }
                                        Err(error) => format!("Backup failed: {error:#}"),
                                    };
                                    cx.notify();
                                })
                                .ok();
                            })
                            .detach();
                        }
                    }
                    Ok(Ok(None)) => app.status = "Backup cancelled".into(),
                    Ok(Err(error)) => app.status = format!("Backup picker error: {error:#}"),
                    Err(error) => app.status = format!("Backup picker closed: {error:#}"),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    pub(crate) fn cancel_backup(&mut self, cx: &mut Context<Self>) {
        if let Some(control) = &self.backup_control {
            control.cancel();
            self.status = "Cancelling backup…".into();
            cx.notify();
        }
    }

    pub(crate) fn restore_library(&mut self, cx: &mut Context<Self>) {
        let operation_active = self.import_control.is_some()
            || self.backup_control.is_some()
            || self.export_control.is_some()
            || self.archive_export_control.is_some()
            || self.bundle_export_control.is_some()
            || self.auto_import_running;
        if operation_active {
            self.status =
                "Wait for active import, backup, export, or auto-import work before restoring"
                    .into();
            cx.notify();
            return;
        }
        if let Some(backup) = self.pending_restore.take() {
            let Some(root) = self.library.as_ref().map(|library| library.root.clone()) else {
                self.status = "Library is not available".into();
                cx.notify();
                return;
            };
            self.library = None;
            self.status = format!(
                "Restoring backup {} · current library will be replaced",
                backup.display()
            );
            cx.notify();
            let task = cx.background_spawn(async move { Library::restore_backup(&backup, &root) });
            cx.spawn(async move |this, cx| {
                let result = task.await;
                this.update(cx, |app, cx| {
                    let status = match result {
                        Ok(()) => "Library restored from verified backup".into(),
                        Err(error) => format!("Restore failed: {error:#}"),
                    };
                    app.reload_assets(cx);
                    app.status = status;
                    cx.notify();
                })
                .ok();
            })
            .detach();
            return;
        }
        if self.library.is_none() {
            self.status = "Library is not available".into();
            cx.notify();
            return;
        }
        let receiver = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("Choose a verified Aerie backup".into()),
        });
        cx.spawn(async move |this, cx| {
            let result = receiver.await;
            this.update(cx, |app, cx| {
                match result {
                    Ok(Ok(Some(paths))) => {
                        if let Some(path) = paths.first().cloned() {
                            app.pending_restore = Some(path.clone());
                            app.status = format!(
                                "Destructive restore armed · click Confirm restore to replace this library with {}",
                                path.display()
                            );
                        }
                    }
                    Ok(Ok(None)) => app.status = "Restore cancelled".into(),
                    Ok(Err(error)) => app.status = format!("Restore picker error: {error:#}"),
                    Err(error) => app.status = format!("Restore picker closed: {error:#}"),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    pub(crate) fn cancel_bundle_export(&mut self, cx: &mut Context<Self>) {
        if let Some(control) = &self.bundle_export_control {
            control.cancel();
            self.status = tr("Cancelling bundle export").into();
        }
        cx.notify();
    }

    pub(crate) fn retry_bundle_export(&mut self, cx: &mut Context<Self>) {
        if self.bundle_export_control.is_some() {
            self.status = tr("A bundle export is already running").into();
            cx.notify();
            return;
        }
        let Some(pending) = self.pending_bundle_export.take() else {
            return;
        };
        self.start_bundle_export(pending, cx);
    }

    fn start_bundle_export(&mut self, pending: PendingBundleExport, cx: &mut Context<Self>) {
        if self.bundle_export_control.is_some() {
            self.status = tr("A bundle export is already running").into();
            cx.notify();
            return;
        }
        if pending.jobs.is_empty() || pending.asset_count == 0 {
            self.pending_bundle_export = None;
            self.status = tr("Bundle export has no selected assets").into();
            cx.notify();
            return;
        }
        let control = Arc::new(ImportControl::default());
        self.bundle_export_control = Some(control.clone());
        self.pending_bundle_export = None;
        self.status = format!(
            "{} · {} · {}",
            tr("Exporting bundle"),
            pending.asset_count,
            pending.jobs.len()
        );
        cx.notify();

        let task_control = control.clone();
        let task_pending = pending.clone();
        let task = cx.background_spawn(async move {
            aerie::library::Library::open_read_only(task_pending.library_root).map(|library| {
                library.export_bundle_jobs_with_control(&task_pending.jobs, Some(task_control))
            })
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
                            .bundle_export_control
                            .as_ref()
                            .is_some_and(|current| Arc::ptr_eq(current, &progress_control));
                        if !active {
                            return false;
                        }
                        let (completed, total) = progress_control.progress();
                        app.status = if progress_control.is_cancelled() {
                            format!("{} · {completed}/{total}", tr("Cancelling bundle export"))
                        } else {
                            format!("{} · {completed}/{total}", tr("Exporting bundle"))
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

        let completion_pending = pending;
        cx.spawn(async move |this, cx| {
            let outcome = task.await;
            this.update(cx, |app, cx| {
                app.bundle_export_control = None;
                match outcome {
                    Ok(report) => {
                        let retry_indices = report.retry_indices();
                        if report.cancelled {
                            let mut retry = completion_pending.clone();
                            retry.jobs = retry_indices
                                .iter()
                                .filter_map(|index| completion_pending.jobs.get(*index).cloned())
                                .collect();
                            app.pending_bundle_export = (!retry.jobs.is_empty()).then_some(retry);
                            app.status = format!(
                                "{} · {} · {}",
                                tr("Bundle export cancelled"),
                                report.exported,
                                tr("Retry export")
                            );
                        } else if report.failed > 0 {
                            let mut retry = completion_pending.clone();
                            retry.jobs = retry_indices
                                .iter()
                                .filter_map(|index| completion_pending.jobs.get(*index).cloned())
                                .collect();
                            app.pending_bundle_export = (!retry.jobs.is_empty()).then_some(retry);
                            app.status = format!(
                                "{} · {}/{} · {}",
                                tr("Bundle export completed with errors"),
                                report.exported,
                                report.exported + report.failed,
                                report.errors.first().cloned().unwrap_or_default()
                            );
                        } else {
                            app.pending_bundle_export = None;
                            app.status = format!(
                                "{} · {} · {}",
                                tr("Bundle export completed"),
                                completion_pending.asset_count,
                                report.exported
                            );
                        }
                    }
                    Err(error) => {
                        app.pending_bundle_export = Some(completion_pending.clone());
                        app.status = if control.is_cancelled() {
                            format!("{} · {}", tr("Bundle export cancelled"), tr("Retry export"))
                        } else {
                            format!("{} · {}", tr("Bundle export failed"), format!("{error:#}"))
                        };
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    pub(crate) fn cancel_archive_export(&mut self, cx: &mut Context<Self>) {
        if let Some(control) = &self.archive_export_control {
            control.cancel();
            self.status = tr("Cancelling Eaglepack export").into();
        }
        cx.notify();
    }

    pub(crate) fn retry_archive_export(&mut self, cx: &mut Context<Self>) {
        if self.archive_export_control.is_some() {
            self.status = "An Eaglepack export is already running".into();
            cx.notify();
            return;
        }
        let Some(pending) = self.pending_archive_export.take() else {
            return;
        };
        self.start_archive_export(pending, cx);
    }

    fn start_archive_export(&mut self, pending: PendingArchiveExport, cx: &mut Context<Self>) {
        if self.archive_export_control.is_some() {
            self.status = "An Eaglepack export is already running".into();
            cx.notify();
            return;
        }
        if pending.assets.is_empty() {
            self.pending_archive_export = None;
            self.status = "Eaglepack export has no selected assets".into();
            cx.notify();
            return;
        }
        let control = Arc::new(ImportControl::default());
        let pack_path = aerie::library::unique_export_path(
            &pending.destination_directory,
            "selection.eaglepack",
        );
        let pack_name = pack_path
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("selection.eaglepack")
            .to_string();
        self.archive_export_control = Some(control.clone());
        self.pending_archive_export = None;
        self.status = format!(
            "{} · {} · {}",
            tr("Exporting Eaglepack"),
            pending.assets.len(),
            pack_name
        );
        cx.notify();

        let task_control = control.clone();
        let task_pending = pending.clone();
        let task_pack_path = pack_path.clone();
        let task = cx.background_spawn(async move {
            let library = aerie::library::Library::open_read_only(task_pending.library_root)?;
            library.export_eaglepack_with_control(
                &task_pending.assets,
                &task_pack_path,
                Some(task_control),
            )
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
                            .archive_export_control
                            .as_ref()
                            .is_some_and(|current| Arc::ptr_eq(current, &progress_control));
                        if !active {
                            return false;
                        }
                        let (completed, total) = progress_control.progress();
                        app.status = if progress_control.is_cancelled() {
                            format!(
                                "{} · {completed}/{total}",
                                tr("Cancelling Eaglepack export")
                            )
                        } else {
                            format!("{} · {completed}/{total}", tr("Exporting Eaglepack"))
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

        let completion_pending = pending;
        cx.spawn(async move |this, cx| {
            let outcome = task.await;
            this.update(cx, |app, cx| {
                app.archive_export_control = None;
                let cancelled = control.is_cancelled();
                match outcome {
                    Ok(()) => {
                        app.pending_archive_export = None;
                        app.status = format!(
                            "{} · {} · {}",
                            tr("Eaglepack export completed"),
                            completion_pending.assets.len(),
                            pack_name
                        );
                    }
                    Err(error) => {
                        app.pending_archive_export = Some(completion_pending.clone());
                        app.status = if cancelled {
                            format!(
                                "{} · {}",
                                tr("Eaglepack export cancelled"),
                                tr("Retry export")
                            )
                        } else {
                            format!(
                                "{} · {}",
                                tr("Eaglepack export failed"),
                                format!("{error:#}")
                            )
                        };
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    pub(crate) fn export_selected(&mut self, cx: &mut Context<Self>) {
        self.export_selected_with_mode(cx, SelectedExportMode::Bundle);
    }

    pub(crate) fn export_selected_files(&mut self, cx: &mut Context<Self>) {
        self.export_selected_with_mode(cx, SelectedExportMode::FilesOnly);
    }

    pub(crate) fn export_selected_eaglepack(&mut self, cx: &mut Context<Self>) {
        self.export_selected_with_mode(cx, SelectedExportMode::EaglepackOnly);
    }

    pub(crate) fn export_selected_csv(&mut self, cx: &mut Context<Self>) {
        self.export_selected_with_mode(cx, SelectedExportMode::CsvOnly);
    }

    pub(crate) fn export_selected_csv_spreadsheet_safe(&mut self, cx: &mut Context<Self>) {
        self.export_selected_with_mode(cx, SelectedExportMode::CsvSafeOnly);
    }

    fn export_selected_with_mode(&mut self, cx: &mut Context<Self>, mode: SelectedExportMode) {
        let assets: Vec<Asset> = self
            .selected_ids()
            .into_iter()
            .filter_map(|id| self.assets.iter().find(|asset| asset.id == id).cloned())
            .collect();
        if assets.is_empty() {
            return;
        }
        let bundle_harness_destination = if cfg!(debug_assertions) {
            std::env::var("AERIE_TEST_BUNDLE_EXPORT_DIRECTORY").ok()
        } else {
            None
        };
        if matches!(mode, SelectedExportMode::Bundle)
            && let Some(destination) = bundle_harness_destination
            && !destination.trim().is_empty()
        {
            let Some(library_root) = self.library.as_ref().map(|library| library.root.clone())
            else {
                self.status = "No library is open for bundle export".into();
                cx.notify();
                return;
            };
            let destination_directory = PathBuf::from(destination);
            let jobs = planned_bundle_export_jobs(&assets, &destination_directory);
            self.start_bundle_export(
                PendingBundleExport {
                    jobs,
                    library_root,
                    asset_count: assets.len(),
                },
                cx,
            );
            return;
        }
        let harness_destination = if cfg!(debug_assertions) {
            std::env::var("AERIE_TEST_ARCHIVE_EXPORT_DIRECTORY").ok()
        } else {
            None
        };
        if matches!(mode, SelectedExportMode::EaglepackOnly)
            && let Some(destination) = harness_destination
            && !destination.trim().is_empty()
        {
            let Some(library_root) = self.library.as_ref().map(|library| library.root.clone())
            else {
                self.status = "No library is open for Eaglepack export".into();
                cx.notify();
                return;
            };
            self.start_archive_export(
                PendingArchiveExport {
                    assets,
                    destination_directory: PathBuf::from(destination),
                    library_root,
                },
                cx,
            );
            return;
        }
        let receiver = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some(
                match mode {
                    SelectedExportMode::Bundle => "Choose export folder",
                    SelectedExportMode::FilesOnly => "Choose file export folder",
                    SelectedExportMode::EaglepackOnly => "Choose Eaglepack export folder",
                    SelectedExportMode::CsvOnly => "Choose CSV export folder",
                    SelectedExportMode::CsvSafeOnly => "Choose spreadsheet-safe CSV export folder",
                }
                .into(),
            ),
        });
        cx.spawn(async move |this, cx| {
            let result = receiver.await;
            this.update(cx, |app, cx| {
                match result {
                    Ok(Ok(Some(paths))) => {
                        if let Some(destination) = paths.first() {
                            if matches!(mode, SelectedExportMode::Bundle) {
                                let Some(library_root) =
                                    app.library.as_ref().map(|library| library.root.clone())
                                else {
                                    app.status = "No library is open for bundle export".into();
                                    cx.notify();
                                    return;
                                };
                                let jobs = planned_bundle_export_jobs(&assets, destination);
                                app.start_bundle_export(
                                    PendingBundleExport {
                                        jobs,
                                        library_root,
                                        asset_count: assets.len(),
                                    },
                                    cx,
                                );
                                return;
                            }

                            if matches!(mode, SelectedExportMode::EaglepackOnly) {
                                let Some(library_root) =
                                    app.library.as_ref().map(|library| library.root.clone())
                                else {
                                    app.status = "No library is open for Eaglepack export".into();
                                    cx.notify();
                                    return;
                                };
                                app.start_archive_export(
                                    PendingArchiveExport {
                                        assets: assets.clone(),
                                        destination_directory: destination.clone(),
                                        library_root,
                                    },
                                    cx,
                                );
                                return;
                            }

                            if matches!(
                                mode,
                                SelectedExportMode::CsvOnly | SelectedExportMode::CsvSafeOnly
                            ) {
                                let csv_path = unique_export_path(
                                    destination,
                                    &format!(
                                        "aerie-export-{}.csv",
                                        Utc::now().format("%Y%m%d-%H%M%S")
                                    ),
                                );
                                let metadata_written = std::fs::write(
                                    &csv_path,
                                    if mode == SelectedExportMode::CsvSafeOnly {
                                        aerie::library::asset_metadata_csv_spreadsheet_safe(&assets)
                                    } else {
                                        aerie::library::asset_metadata_csv(&assets)
                                    },
                                )
                                .is_ok();
                                app.status = if metadata_written {
                                    format!(
                                        "Exported {} assets to CSV · {}",
                                        assets.len(),
                                        csv_path
                                            .file_name()
                                            .and_then(|name| name.to_str())
                                            .unwrap_or("metadata.csv")
                                    )
                                } else {
                                    "CSV export failed".into()
                                };
                                cx.notify();
                                return;
                            }

                            let mut exported = 0;
                            let mut failed = 0;
                            if matches!(mode, SelectedExportMode::FilesOnly) {
                                for asset in &assets {
                                    let target = unique_export_path(destination, &asset.name);
                                    match aerie::library::copy_file_no_overwrite(
                                        &asset.managed_path,
                                        &target,
                                    ) {
                                        Ok(_) => exported += 1,
                                        Err(_) => failed += 1,
                                    }
                                }
                            }
                            app.status = if failed == 0 {
                                format!("Exported {exported} assets")
                            } else {
                                format!("Exported {exported} assets · {failed} failed")
                            };
                        }
                    }
                    Ok(Ok(None)) => app.status = "Export cancelled".into(),
                    Ok(Err(error)) => app.status = format!("Export picker error: {error:#}"),
                    Err(error) => app.status = format!("Export picker closed: {error:#}"),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    pub(crate) fn request_remove_forever(&mut self, cx: &mut Context<Self>) {
        if self.selection != SidebarSelection::Trash {
            return;
        }
        let ids = self
            .selected_ids()
            .into_iter()
            .filter(|id| {
                self.assets
                    .iter()
                    .any(|asset| &asset.id == id && asset.trashed)
            })
            .collect::<Vec<_>>();
        if ids.is_empty() {
            return;
        }
        self.pending_delete_ids = Some(ids);
        cx.notify();
    }

    pub(crate) fn cancel_remove_forever(&mut self, cx: &mut Context<Self>) {
        self.pending_delete_ids = None;
        cx.notify();
    }

    pub(crate) fn confirm_remove_forever(&mut self, cx: &mut Context<Self>) {
        let Some(ids) = self.pending_delete_ids.take() else {
            return;
        };
        if let Some(library) = self.library.as_mut() {
            let mut deleted = 0;
            let mut failed = 0;
            let mut first_error = None;
            for id in &ids {
                if let Some(asset) = self
                    .assets
                    .iter()
                    .find(|asset| &asset.id == id && asset.trashed)
                    .cloned()
                {
                    match library.remove_forever(&asset) {
                        Ok(()) => deleted += 1,
                        Err(error) => {
                            failed += 1;
                            if first_error.is_none() {
                                first_error = Some(format!("{error:#}"));
                            }
                        }
                    }
                }
            }
            self.status = if failed == 0 {
                format!("Deleted · {deleted} assets")
            } else if let Some(error) = first_error {
                format!("Deleted {deleted} assets · {failed} failed · {error}")
            } else {
                format!("Deleted {deleted} assets · {failed} failed")
            };
            self.selected_asset = None;
            self.selected_assets.clear();
            self.reload_assets(cx);
        }
        cx.notify();
    }
}
