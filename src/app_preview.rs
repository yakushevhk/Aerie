use crate::*;

impl Aerie {
    pub(crate) fn clamp_preview_pan(&mut self, viewport_width: f32, viewport_height: f32) {
        let Some(asset) = self.selected() else {
            return;
        };
        let (fit_scale, fit_width, fit_height) =
            preview_image_metrics(asset, viewport_width, viewport_height);
        let zoomed_width = asset.width.unwrap_or(1).max(1) as f32 * fit_scale * self.preview_zoom;
        let zoomed_height = asset.height.unwrap_or(1).max(1) as f32 * fit_scale * self.preview_zoom;
        if zoomed_width <= fit_width {
            self.preview_pan_x = 0.0;
        } else {
            self.preview_pan_x = self.preview_pan_x.clamp(fit_width - zoomed_width, 0.0);
        }
        if zoomed_height <= fit_height {
            self.preview_pan_y = 0.0;
        } else {
            self.preview_pan_y = self.preview_pan_y.clamp(fit_height - zoomed_height, 0.0);
        }
    }

    pub(crate) fn toggle_preview_grayscale(&mut self, cx: &mut Context<Self>) {
        if self.selected().is_none_or(|asset| !asset.is_image()) {
            return;
        }
        self.preview_grayscale = !self.preview_grayscale;
        self.status = if self.preview_grayscale {
            "Grayscale preview enabled".into()
        } else {
            "Grayscale preview disabled".into()
        };
        self.save_preferences();
        cx.notify();
    }

    pub(crate) fn gif_preview_frame_path(
        &self,
        asset: &Asset,
        cx: &mut Context<Self>,
    ) -> Option<PathBuf> {
        if !matches!(asset.extension.as_str(), "gif" | "webp") {
            return None;
        }
        let probe_key = format!("{}:{}", asset.id, asset.sha256);
        let animated = if let Some(animated) = self.animated_probe_cache.borrow().get(&probe_key) {
            *animated
        } else {
            let animated = probe_animated_image(&asset.managed_path, &asset.extension);
            self.animated_probe_cache
                .borrow_mut()
                .insert(probe_key, animated);
            animated
        };
        if !animated {
            return None;
        }
        let Some(root) = self.library.as_ref().map(|library| library.root.clone()) else {
            return None;
        };
        let directory = root.join("cache").join("gif-frames").join(&asset.id);
        {
            let mut state = self.gif_preview_state.borrow_mut();
            if state.asset_id.as_deref() != Some(asset.id.as_str()) {
                if let Some((frames, delays)) = load_gif_cache(&directory) {
                    *state = GifPreviewState {
                        asset_id: Some(asset.id.clone()),
                        frames,
                        delays,
                        index: 0,
                        elapsed_ms: 0.0,
                        playing: true,
                    };
                } else {
                    *state = GifPreviewState {
                        asset_id: Some(asset.id.clone()),
                        playing: true,
                        ..Default::default()
                    };
                }
            }
            if !state.frames.is_empty() {
                let index = state.index.min(state.frames.len() - 1);
                return state.frames.get(index).cloned();
            }
        }
        if !self
            .gif_preview_pending
            .borrow_mut()
            .insert(asset.id.clone())
        {
            return None;
        }
        let source = asset.managed_path.clone();
        let asset_id = asset.id.clone();
        let extension = asset.extension.clone();
        let root_for_budget = root.clone();
        let budget_bytes = self.cache_budget_mb.saturating_mul(1024 * 1024);
        let task = cx.background_spawn(async move {
            let result = extract_animated_frames(&source, &directory, &extension);
            let _ = aerie::library::enforce_cache_budget(&root_for_budget, budget_bytes);
            result
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            this.update(cx, |app, cx| {
                app.gif_preview_pending.borrow_mut().remove(&asset_id);
                match result {
                    Ok((frames, delays)) => {
                        let mut state = app.gif_preview_state.borrow_mut();
                        if state.asset_id.as_deref() == Some(asset_id.as_str()) {
                            state.frames = frames;
                            state.delays = delays;
                            state.index = 0;
                            state.elapsed_ms = 0.0;
                            state.playing = true;
                        }
                    }
                    Err(error) => app.status = format!("Animation decode failed: {error:#}"),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
        None
    }

    pub(crate) fn preview_source_path(&self, asset: &Asset, cx: &mut Context<Self>) -> PathBuf {
        if let Some(path) = self.gif_preview_frame_path(asset, cx) {
            return path;
        }
        if !self.preview_grayscale {
            return asset.managed_path.clone();
        }
        let fingerprint = if asset.sha256.is_empty() {
            asset.id.clone()
        } else {
            asset.sha256.clone()
        };
        let cache_key = format!("{}:{fingerprint}", asset.id);
        if let Some(path) = self.preview_grayscale_images.borrow().get(&cache_key) {
            return path.clone();
        }
        let Some(root) = self.library.as_ref().map(|library| library.root.clone()) else {
            return asset.managed_path.clone();
        };
        let output = root
            .join("cache")
            .join(format!("grayscale-{}-{fingerprint}.png", asset.id));
        if output.is_file() {
            self.preview_grayscale_images
                .borrow_mut()
                .insert(cache_key.clone(), output.clone());
            return output;
        }
        if !self
            .preview_grayscale_pending
            .borrow_mut()
            .insert(cache_key.clone())
        {
            return asset.managed_path.clone();
        }
        let source = asset.managed_path.clone();
        let root_for_budget = root.clone();
        let budget_bytes = self.cache_budget_mb.saturating_mul(1024 * 1024);
        let task = cx.background_spawn(async move {
            if let Some(parent) = output.parent() {
                std::fs::create_dir_all(parent)?;
            }
            let image = image::open(&source)?;
            image.grayscale().save(&output)?;
            let _ = aerie::library::enforce_cache_budget(&root_for_budget, budget_bytes);
            Ok::<PathBuf, anyhow::Error>(output)
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            this.update(cx, |app, cx| {
                app.preview_grayscale_pending
                    .borrow_mut()
                    .remove(&cache_key);
                match result {
                    Ok(path) => {
                        app.preview_grayscale_images
                            .borrow_mut()
                            .insert(cache_key.clone(), path);
                    }
                    Err(error) => {
                        app.status = format!("Grayscale preview failed: {error:#}");
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
        asset.managed_path.clone()
    }

    pub(crate) fn set_preview_zoom(
        &mut self,
        zoom: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
        keep_position: bool,
    ) {
        if self.selected().is_none_or(|asset| !asset.is_image()) {
            return;
        }
        self.preview_zoom = zoom.clamp(0.05, 32.0);
        if !keep_position || self.preview_zoom <= 1.0 {
            self.preview_pan_x = 0.0;
            self.preview_pan_y = 0.0;
        }
        let viewport = window.viewport_size();
        self.clamp_preview_pan(viewport.width.as_f32(), viewport.height.as_f32());
        cx.notify();
    }

    pub(crate) fn adjust_preview_zoom(
        &mut self,
        factor: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let zoom = self.preview_zoom * factor;
        self.set_preview_zoom(zoom, window, cx, true);
    }

    pub(crate) fn zoom_preview_at_position(
        &mut self,
        factor: f32,
        cursor: gpui::Point<gpui::Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(asset) = self.selected().cloned() else {
            return;
        };
        if !asset.is_image() {
            return;
        }
        let Some(bounds) = *self.preview_image_bounds.borrow() else {
            self.adjust_preview_zoom(factor, window, cx);
            return;
        };
        let viewport = window.viewport_size();
        let (fit_scale, preview_width, preview_height) =
            preview_image_metrics(&asset, viewport.width.as_f32(), viewport.height.as_f32());
        let source_width = asset.width.unwrap_or(1).max(1) as f32;
        let source_height = asset.height.unwrap_or(1).max(1) as f32;
        let old_scale = (fit_scale * self.preview_zoom).max(0.0001);
        let old_center_x = (preview_width - source_width * old_scale).max(0.0) / 2.0;
        let old_center_y = (preview_height - source_height * old_scale).max(0.0) / 2.0;
        let cursor_x = cursor.x.as_f32() - bounds.origin.x.as_f32();
        let cursor_y = cursor.y.as_f32() - bounds.origin.y.as_f32();
        let source_x = (cursor_x - self.preview_pan_x - old_center_x) / old_scale;
        let source_y = (cursor_y - self.preview_pan_y - old_center_y) / old_scale;
        let new_zoom = (self.preview_zoom * factor).clamp(0.05, 32.0);
        self.preview_zoom = new_zoom;
        if new_zoom <= 1.0 {
            self.preview_pan_x = 0.0;
            self.preview_pan_y = 0.0;
        } else {
            let new_scale = (fit_scale * new_zoom).max(0.0001);
            let new_center_x = (preview_width - source_width * new_scale).max(0.0) / 2.0;
            let new_center_y = (preview_height - source_height * new_scale).max(0.0) / 2.0;
            self.preview_pan_x = cursor_x - source_x * new_scale - new_center_x;
            self.preview_pan_y = cursor_y - source_y * new_scale - new_center_y;
        }
        self.clamp_preview_pan(viewport.width.as_f32(), viewport.height.as_f32());
        cx.notify();
    }

    pub(crate) fn set_preview_zoom_percent(
        &mut self,
        percent: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(asset) = self.selected().cloned() else {
            return;
        };
        let viewport = window.viewport_size();
        let (fit_scale, _, _) =
            preview_image_metrics(&asset, viewport.width.as_f32(), viewport.height.as_f32());
        let zoom = (percent / 100.0) / fit_scale.max(0.001);
        self.set_preview_zoom(zoom, window, cx, true);
    }

    pub(crate) fn set_preview_actual_size(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(asset) = self.selected().cloned() else {
            return;
        };
        let viewport = window.viewport_size();
        let (fit_scale, _, _) =
            preview_image_metrics(&asset, viewport.width.as_f32(), viewport.height.as_f32());
        self.set_preview_zoom(1.0 / fit_scale.max(0.001), window, cx, true);
    }

    pub(crate) fn update_preview_drag(
        &mut self,
        position: gpui::Point<gpui::Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some((start_x, start_y, initial_x, initial_y)) = self.preview_pan_drag {
            self.preview_pan_x = initial_x + position.x.as_f32() - start_x;
            self.preview_pan_y = initial_y + position.y.as_f32() - start_y;
            let viewport = window.viewport_size();
            self.clamp_preview_pan(viewport.width.as_f32(), viewport.height.as_f32());
            cx.notify();
            return;
        }
        let (Some(draft), Some(asset)) = (self.preview_drag.clone(), self.selected().cloned())
        else {
            return;
        };
        let viewport = window.viewport_size();
        let (fit_scale, _, _) =
            preview_image_metrics(&asset, viewport.width.as_f32(), viewport.height.as_f32());
        let scale = fit_scale * self.preview_zoom;
        let (origin_x, origin_y) = preview_scaled_image_origin(window, &asset, self.preview_zoom);
        let source_width = asset.width.unwrap_or(1) as f32;
        let source_height = asset.height.unwrap_or(1) as f32;
        let x = ((position.x.as_f32() - origin_x - self.preview_pan_x) / scale)
            .clamp(0.0, source_width);
        let y = ((position.y.as_f32() - origin_y - self.preview_pan_y) / scale)
            .clamp(0.0, source_height);
        self.preview_drag = Some(PreviewDrag {
            current_x: x,
            current_y: y,
            ..draft
        });
        cx.notify();
    }

    pub(crate) fn finish_preview_drag(
        &mut self,
        position: gpui::Point<gpui::Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.update_preview_drag(position, window, cx);
        if self.preview_pan_drag.take().is_some() {
            cx.notify();
            return;
        }
        let (Some(draft), Some(asset)) = (self.preview_drag.take(), self.selected().cloned())
        else {
            return;
        };
        let (x, y, width, height) = preview_drag_rect(&draft);
        let source_width = asset.width.unwrap_or(1) as f32;
        let source_height = asset.height.unwrap_or(1) as f32;
        let x = x.clamp(0.0, (source_width - width).max(0.0));
        let y = y.clamp(0.0, (source_height - height).max(0.0));
        if width < 4.0 || height < 4.0 {
            cx.notify();
            return;
        }
        match draft.mode {
            PreviewDragMode::Annotation => {
                if let Some(library) = self.library.as_mut() {
                    match draft.action.clone() {
                        PreviewDragAction::Create => {
                            let text = self.comment_input.read(cx).value().trim().to_string();
                            let text = if text.is_empty() {
                                "Annotation".to_string()
                            } else {
                                text
                            };
                            match library.add_comment(&asset.id, &text) {
                                Ok(mut comment) => {
                                    comment.x = Some(f64::from(x.round()));
                                    comment.y = Some(f64::from(y.round()));
                                    comment.width = Some(f64::from(width.round()));
                                    comment.height = Some(f64::from(height.round()));
                                    match library.save_comment(&comment) {
                                        Ok(_) => {
                                            self.status = "Rectangle annotation added".into();
                                            self.preview_drag_mode = None;
                                        }
                                        Err(error) => {
                                            self.status = format!("Annotation failed: {error:#}")
                                        }
                                    }
                                }
                                Err(error) => self.status = format!("Annotation failed: {error:#}"),
                            }
                        }
                        PreviewDragAction::Move(comment_id)
                        | PreviewDragAction::Resize(comment_id) => {
                            let result = library
                                .comments(&asset.id)
                                .ok()
                                .and_then(|comments| {
                                    comments
                                        .into_iter()
                                        .find(|comment| comment.id == comment_id)
                                })
                                .map(|mut comment| {
                                    comment.x = Some(f64::from(x.round()));
                                    comment.y = Some(f64::from(y.round()));
                                    comment.width = Some(f64::from(width.round()));
                                    comment.height = Some(f64::from(height.round()));
                                    comment.updated_at = Some(Utc::now());
                                    library.save_comment(&comment)
                                });
                            match result {
                                Some(Ok(_)) => self.status = "Rectangle annotation updated".into(),
                                Some(Err(error)) => {
                                    self.status = format!("Annotation update failed: {error:#}")
                                }
                                None => self.status = "Annotation not found".into(),
                            }
                        }
                    }
                }
            }
            PreviewDragMode::Crop => {
                if let Some(library) = self.library.as_mut() {
                    match library.crop_image(
                        &asset.id,
                        x.round() as u32,
                        y.round() as u32,
                        width.round() as u32,
                        height.round() as u32,
                    ) {
                        Ok(_) => {
                            self.record_image_edit(vec![asset.id.clone()]);
                            self.status = "Image cropped".into();
                            self.preview_drag_mode = None;
                            self.reload_assets(cx);
                        }
                        Err(error) => self.status = format!("Crop failed: {error:#}"),
                    }
                }
            }
        }
        cx.notify();
    }

    pub(crate) fn pdf_preview_source_path(&self, asset: &Asset) -> Option<PathBuf> {
        if asset.extension == "pdf" {
            return Some(asset.managed_path.clone());
        }
        if !aerie::library::is_office_document_extension(&asset.extension) {
            return None;
        }
        let thumbnail = asset.thumbnail_path.as_ref()?;
        aerie::library::office_pdf_for_preview(&asset.managed_path, thumbnail)
    }

    pub(crate) fn pdf_preview_page(
        &self,
        asset: &Asset,
        source: &std::path::Path,
    ) -> (usize, usize) {
        let mut state = self.pdf_preview_state.borrow_mut();
        if state.0.as_deref() != Some(asset.id.as_str()) {
            *state = (Some(asset.id.clone()), 1, None);
        }
        if state.2.is_none() {
            let pages = Command::new("pdfinfo")
                .arg(source)
                .stdin(Stdio::null())
                .stderr(Stdio::null())
                .output()
                .ok()
                .filter(|output| output.status.success())
                .and_then(|output| String::from_utf8(output.stdout).ok())
                .and_then(|text| {
                    text.lines().find_map(|line| {
                        line.strip_prefix("Pages:")?
                            .split_whitespace()
                            .next()?
                            .parse::<usize>()
                            .ok()
                    })
                })
                .unwrap_or(1)
                .clamp(1, 500);
            state.2 = Some(pages);
        }
        let pages = state.2.unwrap_or(1);
        state.1 = state.1.clamp(1, pages);
        (state.1, pages)
    }

    pub(crate) fn pdf_page_image(
        &self,
        asset: &Asset,
        source: &std::path::Path,
        page: usize,
    ) -> Option<PathBuf> {
        let directory = asset
            .thumbnail_path
            .as_ref()
            .and_then(|path| path.parent())
            .map(|path| path.join("pdf-pages").join(&asset.id))?;
        std::fs::create_dir_all(&directory).ok()?;
        let target = directory.join(format!("page-{page:04}.png"));
        if target.exists() {
            return Some(target);
        }
        let temporary = directory.join(format!("render-{page:04}"));
        let _ = std::fs::remove_dir_all(&temporary);
        std::fs::create_dir_all(&temporary).ok()?;
        let prefix = temporary.join("page");
        let status = Command::new("pdftoppm")
            .arg("-f")
            .arg(page.to_string())
            .arg("-l")
            .arg(page.to_string())
            .arg("-scale-to")
            .arg("1600")
            .arg("-png")
            .arg(source)
            .arg(&prefix)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .ok()?;
        if !status.success() {
            let _ = std::fs::remove_dir_all(&temporary);
            return None;
        }
        let mut rendered = std::fs::read_dir(&temporary)
            .ok()?
            .filter_map(|entry| entry.ok().map(|entry| entry.path()))
            .filter(|path| path.extension().is_some_and(|extension| extension == "png"))
            .collect::<Vec<_>>();
        rendered.sort();
        let source = rendered.first()?;
        std::fs::rename(source, &target).ok()?;
        let _ = std::fs::remove_dir_all(&temporary);
        let root = self
            .library
            .as_ref()
            .map(|library| library.root.clone())
            .or_else(|| {
                asset
                    .thumbnail_path
                    .as_ref()
                    .and_then(|path| path.parent())
                    .and_then(|path| path.parent())
                    .map(PathBuf::from)
            });
        if let Some(root) = root {
            let _ = aerie::library::enforce_cache_budget(
                &root,
                self.cache_budget_mb.saturating_mul(1024 * 1024),
            );
        }
        Some(target)
    }

    pub(crate) fn adjust_pdf_page(&mut self, delta: isize, cx: &mut Context<Self>) {
        let Some(asset) = self.selected().cloned() else {
            return;
        };
        let Some(source) = self.pdf_preview_source_path(&asset) else {
            return;
        };
        let (page, pages) = self.pdf_preview_page(&asset, &source);
        let next = (page as isize + delta).clamp(1, pages as isize) as usize;
        self.pdf_preview_state.borrow_mut().1 = next;
        cx.notify();
    }

    pub(crate) fn text_preview_content(&self, asset: &Asset) -> Option<Rc<String>> {
        if !matches!(
            asset.extension.as_str(),
            "txt"
                | "md"
                | "csv"
                | "json"
                | "xml"
                | "html"
                | "css"
                | "js"
                | "ts"
                | "rs"
                | "py"
                | "log"
                | "yaml"
                | "yml"
                | "toml"
                | "url"
                | "mhtml"
        ) {
            return None;
        }
        if let Some((id, text)) = self.text_preview_cache.borrow().as_ref()
            && id == &asset.id
        {
            return Some(text.clone());
        }
        let metadata = std::fs::metadata(&asset.managed_path).ok()?;
        let limit = 256_usize * 1024;
        let mut bytes = if metadata.len() as usize <= limit {
            std::fs::read(&asset.managed_path).ok()?
        } else {
            let mut file = std::fs::File::open(&asset.managed_path).ok()?;
            let mut buffer = vec![0_u8; limit];
            let read = std::io::Read::read(&mut file, &mut buffer).ok()?;
            buffer.truncate(read);
            buffer
        };
        if bytes.iter().take(1024).any(|byte| *byte == 0) {
            return None;
        }
        let truncated = metadata.len() as usize > bytes.len();
        let mut text = String::from_utf8_lossy(&bytes).into_owned();
        if truncated {
            text.push_str(
                "

… preview truncated …",
            );
        }
        bytes.clear();
        let text = Rc::new(text);
        *self.text_preview_cache.borrow_mut() = Some((asset.id.clone(), text.clone()));
        Some(text)
    }

    pub(crate) fn video_subtitle_cues(&self, asset: &Asset) -> Rc<Vec<SubtitleCue>> {
        if !asset.is_video() {
            return Rc::new(Vec::new());
        }
        let Some(objects_directory) = asset.managed_path.parent() else {
            return Rc::new(Vec::new());
        };
        let Some(path) = aerie::subtitles::subtitle_sidecar_path(objects_directory, &asset.id)
        else {
            return Rc::new(Vec::new());
        };
        let fingerprint = std::fs::metadata(&path)
            .ok()
            .map(|metadata| {
                let modified = metadata
                    .modified()
                    .ok()
                    .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
                    .map(|duration| duration.as_nanos())
                    .unwrap_or_default();
                format!("{}:{}:{}", asset.id, metadata.len(), modified)
            })
            .unwrap_or_else(|| format!("{}:missing", asset.id));
        {
            let cache = self.video_subtitle_cache.borrow();
            if cache.0.as_deref() == Some(fingerprint.as_str()) {
                return cache.1.clone();
            }
        }
        let cues = Rc::new(aerie::subtitles::read_subtitle_file(&path).unwrap_or_default());
        *self.video_subtitle_cache.borrow_mut() = (Some(fingerprint), cues.clone());
        cues
    }

    pub(crate) fn preview_overlay(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement> {
        if !self.preview_open {
            return None;
        }
        let asset = self.selected()?.clone();
        let content = if asset.is_image()
            && !aerie::library::raster_within_decode_limit(&asset.managed_path)
        {
            v_flex()
                .w(px(520.0))
                .h(px(300.0))
                .rounded_xl()
                .items_center()
                .justify_center()
                .p_6()
                .text_center()
                .bg(rgb(0x17181c))
                .text_color(rgb(0xf2f5fa))
                .child(format!(
                    "Image exceeds the safe preview limit ({} MP). Original dimensions: {}×{}.",
                    aerie::library::MAX_IMAGE_PIXELS / 1_000_000,
                    asset.width.unwrap_or_default(),
                    asset.height.unwrap_or_default()
                ))
                .into_any_element()
        } else if asset.is_image() {
            let viewport = window.viewport_size();
            let (fit_scale, preview_width, preview_height) =
                preview_image_metrics(&asset, viewport.width.as_f32(), viewport.height.as_f32());
            let scale = fit_scale * self.preview_zoom;
            let source_width = asset.width.unwrap_or(1).max(1) as f32;
            let source_height = asset.height.unwrap_or(1).max(1) as f32;
            let zoomed_width = (source_width * scale).max(1.0);
            let zoomed_height = (source_height * scale).max(1.0);
            let center_x = ((preview_width - zoomed_width) / 2.0).max(0.0);
            let center_y = ((preview_height - zoomed_height) / 2.0).max(0.0);
            let pan_x = self.preview_pan_x;
            let pan_y = self.preview_pan_y;
            let drag_asset = asset.clone();
            let mut annotations = self
                .library
                .as_ref()
                .and_then(|library| library.comments(&asset.id).ok())
                .unwrap_or_default()
                .into_iter()
                .filter_map(|comment| {
                    Some((
                        comment.x?,
                        comment.y?,
                        comment.width?,
                        comment.height?,
                        comment.text,
                        comment.id,
                    ))
                })
                .map(|(x, y, width, height, text, comment_id)| {
                    let label_text = text.clone();
                    let edit_text = text.clone();
                    let annotation_id = comment_id.clone();
                    let edit_asset = drag_asset.clone();
                    div()
                        .id(SharedString::from(format!("preview-comment-{comment_id}")))
                        .absolute()
                        .left(px((x as f32 * scale).max(0.0)))
                        .top(px((y as f32 * scale).max(0.0)))
                        .w(px((width as f32 * scale).max(4.0)))
                        .h(px((height as f32 * scale).max(4.0)))
                        .border_2()
                        .border_color(rgb(0xffc531))
                        .bg(rgb(0xffc531).opacity(0.08))
                        .on_mouse_down(
                            gpui::MouseButton::Left,
                            cx.listener(move |this, event: &gpui::MouseDownEvent, window, cx| {
                                let viewport = window.viewport_size();
                                let (fit_scale, _, _) = preview_image_metrics(
                                    &edit_asset,
                                    viewport.width.as_f32(),
                                    viewport.height.as_f32(),
                                );
                                let scale = fit_scale * this.preview_zoom;
                                let (origin_x, origin_y) = preview_scaled_image_origin(
                                    window,
                                    &edit_asset,
                                    this.preview_zoom,
                                );
                                let source_width = edit_asset.width.unwrap_or(1) as f32;
                                let source_height = edit_asset.height.unwrap_or(1) as f32;
                                let source_x =
                                    ((event.position.x.as_f32() - origin_x - this.preview_pan_x)
                                        / scale)
                                        .clamp(0.0, source_width);
                                let source_y =
                                    ((event.position.y.as_f32() - origin_y - this.preview_pan_y)
                                        / scale)
                                        .clamp(0.0, source_height);
                                let right = x as f32 + width as f32;
                                let bottom = y as f32 + height as f32;
                                let resize_slop = 14.0 / scale.max(0.01);
                                let action = if (source_x - right).abs() <= resize_slop
                                    && (source_y - bottom).abs() <= resize_slop
                                {
                                    PreviewDragAction::Resize(annotation_id.clone())
                                } else {
                                    PreviewDragAction::Move(annotation_id.clone())
                                };
                                this.preview_drag = Some(PreviewDrag {
                                    mode: PreviewDragMode::Annotation,
                                    action,
                                    start_x: source_x,
                                    start_y: source_y,
                                    current_x: source_x,
                                    current_y: source_y,
                                    initial_x: x as f32,
                                    initial_y: y as f32,
                                    initial_width: width as f32,
                                    initial_height: height as f32,
                                });
                                this.edit_comment(
                                    annotation_id.clone(),
                                    edit_text.clone(),
                                    window,
                                    cx,
                                );
                                cx.stop_propagation();
                                cx.notify();
                            }),
                        )
                        .child(
                            div()
                                .absolute()
                                .left_0()
                                .top(px(-22.0))
                                .px_2()
                                .py(px(1.0))
                                .rounded_md()
                                .bg(rgb(0xffc531))
                                .text_xs()
                                .text_color(rgb(0x1c1c1c))
                                .child(label_text),
                        )
                        .into_any_element()
                })
                .collect::<Vec<_>>();
            if let Some(draft) = self.preview_drag.clone() {
                let (x, y, width, height) = preview_drag_rect(&draft);
                let x = x * scale;
                let y = y * scale;
                let width = width * scale;
                let height = height * scale;
                let color = match draft.mode {
                    PreviewDragMode::Annotation => 0xffc531,
                    PreviewDragMode::Crop => 0x3b82f6,
                };
                annotations.push(
                    div()
                        .absolute()
                        .left(px(x.max(0.0)))
                        .top(px(y.max(0.0)))
                        .w(px(width.max(4.0)))
                        .h(px(height.max(4.0)))
                        .border_2()
                        .border_color(rgb(color))
                        .bg(rgb(color).opacity(0.12))
                        .into_any_element(),
                );
            }
            let drag_mode = self.preview_drag_mode;
            let preview_source = self.preview_source_path(&asset, cx);
            let preview_bounds_cell = self.preview_image_bounds.clone();
            div()
                .id("preview-image-surface")
                .relative()
                .w(px(preview_width))
                .h(px(preview_height))
                .rounded_xl()
                .overflow_hidden()
                .bg(rgb(0x17181c))
                .shadow_lg()
                .on_scroll(cx.listener(|this, event: &gpui::ScrollEvent, window, cx| {
                    if !event.modifiers.alt {
                        return;
                    }
                    let lines = match event.delta {
                        gpui::ScrollDelta::Pixels(point) => point.y.as_f32() / 32.0,
                        gpui::ScrollDelta::Lines(point) => point.y,
                    };
                    if lines == 0.0 {
                        return;
                    }
                    let factor = if lines > 0.0 { 1.12 } else { 0.893 };
                    this.zoom_preview_at_position(factor, event.position, window, cx);
                    cx.stop_propagation();
                }))
                .on_mouse_down(
                    gpui::MouseButton::Left,
                    cx.listener(move |this, event: &gpui::MouseDownEvent, window, cx| {
                        let Some(mode) = drag_mode else {
                            if this.preview_zoom > 1.0 {
                                this.preview_pan_drag = Some((
                                    event.position.x.as_f32(),
                                    event.position.y.as_f32(),
                                    this.preview_pan_x,
                                    this.preview_pan_y,
                                ));
                                cx.stop_propagation();
                                cx.notify();
                            }
                            return;
                        };
                        let viewport = window.viewport_size();
                        let (fit_scale, _, _) = preview_image_metrics(
                            &drag_asset,
                            viewport.width.as_f32(),
                            viewport.height.as_f32(),
                        );
                        let scale = fit_scale * this.preview_zoom;
                        let (origin_x, origin_y) =
                            preview_scaled_image_origin(window, &drag_asset, this.preview_zoom);
                        let source_width = drag_asset.width.unwrap_or(1) as f32;
                        let source_height = drag_asset.height.unwrap_or(1) as f32;
                        let x = ((event.position.x.as_f32() - origin_x - this.preview_pan_x)
                            / scale)
                            .clamp(0.0, source_width);
                        let y = ((event.position.y.as_f32() - origin_y - this.preview_pan_y)
                            / scale)
                            .clamp(0.0, source_height);
                        this.preview_drag = Some(PreviewDrag {
                            mode,
                            action: PreviewDragAction::Create,
                            start_x: x,
                            start_y: y,
                            current_x: x,
                            current_y: y,
                            initial_x: x,
                            initial_y: y,
                            initial_width: 0.0,
                            initial_height: 0.0,
                        });
                        cx.stop_propagation();
                        cx.notify();
                    }),
                )
                .child(
                    div()
                        .absolute()
                        .left(px(pan_x + center_x))
                        .top(px(pan_y + center_y))
                        .w(px(zoomed_width))
                        .h(px(zoomed_height))
                        .child(
                            img(preview_source)
                                .w(px(zoomed_width))
                                .h(px(zoomed_height))
                                .object_fit(ObjectFit::Contain),
                        )
                        .children(annotations),
                )
                .child(
                    canvas(
                        move |bounds, _, _| {
                            *preview_bounds_cell.borrow_mut() = Some(bounds);
                        },
                        |_, _, _, _| {},
                    )
                    .absolute()
                    .inset_0(),
                )
                .into_any_element()
        } else if let Some(text) = self.text_preview_content(&asset) {
            let line_count = text.lines().count();
            let viewport = window.viewport_size();
            let preview_width = (viewport.width.as_f32() - 64.0).clamp(320.0, 760.0);
            let preview_height = (viewport.height.as_f32() - 120.0).clamp(260.0, 520.0);
            v_flex()
                .w(px(preview_width))
                .h(px(preview_height))
                .rounded_xl()
                .overflow_hidden()
                .bg(rgb(0x10141b))
                .shadow_lg()
                .child(
                    h_flex()
                        .h(px(42.0))
                        .px_4()
                        .items_center()
                        .justify_between()
                        .bg(rgb(0x171c25))
                        .child(
                            div()
                                .text_sm()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(rgb(0xe8edf5))
                                .child(asset.extension.to_uppercase()),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(rgb(th(0x8792a3, 0xa3a9b4)))
                                .child(format!("{line_count} lines")),
                        ),
                )
                .child(
                    v_flex()
                        .id("preview-text-scroll")
                        .flex_1()
                        .min_h(px(0.0))
                        .overflow_y_scroll()
                        .p_4()
                        .child(
                            div()
                                .font_family("monospace")
                                .text_xs()
                                .line_height(px(18.0))
                                .text_color(rgb(0xd6e0ee))
                                .child(text.as_str().to_string()),
                        ),
                )
                .into_any_element()
        } else if asset.is_video() {
            let playing_here = self.playback_asset.as_deref() == Some(asset.id.as_str());
            let frame = playing_here
                .then(|| self.video_frames.get(self.video_frame_index).cloned())
                .flatten();
            let image_path = frame.or_else(|| asset.thumbnail_path.clone());
            if let Some(path) = image_path {
                let progress = if playing_here && self.video_frames.len() > 1 {
                    asset
                        .duration_seconds
                        .filter(|duration| *duration > 0.0)
                        .map(|duration| {
                            (self.video_position_seconds / duration).clamp(0.0, 1.0) as f32
                        })
                        .unwrap_or(0.0)
                } else {
                    0.0
                };
                let subtitle_text = playing_here
                    .then(|| {
                        let cues = self.video_subtitle_cues(&asset);
                        aerie::subtitles::active_subtitle_text(&cues, self.video_position_seconds)
                            .map(str::to_owned)
                    })
                    .flatten();
                let bounds_cell = self.preview_video_progress_bounds.clone();
                let click_bounds = self.preview_video_progress_bounds.clone();
                div()
                    .relative()
                    .max_w(px(760.0))
                    .max_h(px(520.0))
                    .rounded_xl()
                    .overflow_hidden()
                    .bg(rgb(0x17181c))
                    .shadow_lg()
                    .child(img(path).object_fit(ObjectFit::Contain))
                    .children(subtitle_text.map(|text| {
                        div()
                            .absolute()
                            .left_0()
                            .right_0()
                            .bottom(px(52.0))
                            .flex()
                            .justify_center()
                            .child(
                                div()
                                    .max_w(px(680.0))
                                    .px_3()
                                    .py_1()
                                    .rounded_md()
                                    .bg(rgba(0x000000b8))
                                    .text_color(rgb(0xf2f5fa))
                                    .text_sm()
                                    .text_center()
                                    .child(text.replace('\n', "  ")),
                            )
                            .into_any_element()
                    }))
                    .children((playing_here && self.video_frames.len() > 1).then(|| {
                        div()
                            .absolute()
                            .bottom_0()
                            .left_0()
                            .h(px(4.0))
                            .w(px(760.0 * progress))
                            .bg(rgb(0x3975f5))
                            .into_any_element()
                    }))
                    .child(
                        div()
                            .absolute()
                            .bottom_0()
                            .left_0()
                            .right_0()
                            .h(px(10.0))
                            .cursor_pointer()
                            .on_mouse_down(
                                gpui::MouseButton::Left,
                                cx.listener(move |this, event: &gpui::MouseDownEvent, _, cx| {
                                    let fraction = click_bounds
                                        .borrow()
                                        .map(|bounds| {
                                            (event.position.x.as_f32() - bounds.origin.x.as_f32())
                                                / bounds.size.width.as_f32().max(1.0)
                                        })
                                        .unwrap_or(0.0);
                                    cx.stop_propagation();
                                    this.seek_video_fraction(fraction as f64, cx);
                                }),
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
                            ),
                    )
                    .child(
                        div()
                            .absolute()
                            .bottom_0()
                            .left_0()
                            .right_0()
                            .flex()
                            .justify_center()
                            .pb_3()
                            .child(
                                h_flex()
                                    .id("preview-video-transport")
                                    .gap_1()
                                    .px_2()
                                    .py_1()
                                    .on_click(cx.listener(|_, _, _, cx| cx.stop_propagation()))
                                    .rounded_full()
                                    .bg(rgba(0x17181cd8))
                                    .child(
                                        Button::new("preview-video-back")
                                            .ghost()
                                            .xsmall()
                                            .label(tr("-5s"))
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.seek_video(-5.0, cx)
                                            })),
                                    )
                                    .child(
                                        Button::new("preview-video-toggle")
                                            .secondary()
                                            .xsmall()
                                            .label(if playing_here && self.video_playing {
                                                "Pause"
                                            } else {
                                                "Play"
                                            })
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.toggle_playback(cx)
                                            })),
                                    )
                                    .child(
                                        Button::new("preview-video-forward")
                                            .ghost()
                                            .xsmall()
                                            .label(tr("+5s"))
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.seek_video(5.0, cx)
                                            })),
                                    )
                                    .child(
                                        Button::new("preview-video-loop")
                                            .ghost()
                                            .xsmall()
                                            .label(if self.video_loop { "Loop on" } else { "Loop" })
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.video_loop = !this.video_loop;
                                                this.status = if this.video_loop {
                                                    "Video loop enabled".into()
                                                } else {
                                                    "Video loop disabled".into()
                                                };
                                                this.save_preferences();
                                                cx.notify();
                                            })),
                                    )
                                    .child(
                                        Button::new("preview-video-speed")
                                            .ghost()
                                            .xsmall()
                                            .label(format!("{}×", self.playback_speed))
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.cycle_playback_speed(cx)
                                            })),
                                    )
                                    .child(
                                        Button::new("preview-video-volume-down")
                                            .ghost()
                                            .xsmall()
                                            .label(tr("Vol-"))
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.adjust_audio_volume(-0.1, cx)
                                            })),
                                    )
                                    .child(
                                        Button::new("preview-video-volume-up")
                                            .ghost()
                                            .xsmall()
                                            .label(tr("Vol+"))
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.adjust_audio_volume(0.1, cx)
                                            })),
                                    ),
                            ),
                    )
                    .into_any_element()
            } else {
                div()
                    .w(px(640.0))
                    .h(px(360.0))
                    .rounded_xl()
                    .bg(rgb(0x17181c))
                    .shadow_lg()
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_color(rgb(0xf2f5fa))
                    .child(self.video_unavailable_message())
                    .into_any_element()
            }
        } else if asset.is_audio() {
            let playing_here = self.playback_asset.as_deref() == Some(asset.id.as_str());
            let position = if playing_here {
                self.audio_sink
                    .as_ref()
                    .map(|sink| sink.get_pos().as_secs_f64())
                    .unwrap_or(0.0)
            } else {
                0.0
            };
            let progress = asset
                .duration_seconds
                .filter(|duration| *duration > 0.0)
                .map(|duration| (position / duration).clamp(0.0, 1.0) as f32)
                .unwrap_or(0.0);
            let bounds_cell = self.preview_audio_progress_bounds.clone();
            let click_bounds = self.preview_audio_progress_bounds.clone();
            let mut surface = div()
                .relative()
                .max_w(px(760.0))
                .max_h(px(520.0))
                .rounded_xl()
                .overflow_hidden()
                .bg(rgb(0x17181c))
                .shadow_lg();
            if let Some(thumbnail) = asset.thumbnail_path.clone() {
                surface = surface.child(img(thumbnail).object_fit(ObjectFit::Contain));
            } else {
                surface = surface.child(
                    div()
                        .w(px(640.0))
                        .h(px(280.0))
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_color(rgb(0xf2f5fa))
                        .child(asset.extension.to_uppercase()),
                );
            }
            surface
                .children(playing_here.then(|| {
                    div()
                        .absolute()
                        .bottom_0()
                        .left_0()
                        .h(px(4.0))
                        .w(px(760.0 * progress))
                        .bg(rgb(0x3975f5))
                        .into_any_element()
                }))
                .child(
                    div()
                        .absolute()
                        .bottom_0()
                        .left_0()
                        .right_0()
                        .h(px(10.0))
                        .cursor_pointer()
                        .on_mouse_down(
                            gpui::MouseButton::Left,
                            cx.listener(move |this, event: &gpui::MouseDownEvent, _, cx| {
                                let fraction = click_bounds
                                    .borrow()
                                    .map(|bounds| {
                                        (event.position.x.as_f32() - bounds.origin.x.as_f32())
                                            / bounds.size.width.as_f32().max(1.0)
                                    })
                                    .unwrap_or(0.0);
                                cx.stop_propagation();
                                this.seek_audio_fraction(fraction as f64, cx);
                            }),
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
                        ),
                )
                .child(
                    div()
                        .absolute()
                        .bottom_0()
                        .left_0()
                        .right_0()
                        .flex()
                        .justify_center()
                        .pb_3()
                        .child(
                            h_flex()
                                .id("preview-audio-transport")
                                .gap_1()
                                .px_2()
                                .py_1()
                                .on_click(cx.listener(|_, _, _, cx| cx.stop_propagation()))
                                .rounded_full()
                                .bg(rgba(0x17181cd8))
                                .child(
                                    Button::new("preview-audio-back")
                                        .ghost()
                                        .xsmall()
                                        .label(tr("-5s"))
                                        .on_click(
                                            cx.listener(|this, _, _, cx| this.seek_audio(-5.0, cx)),
                                        ),
                                )
                                .child(
                                    Button::new("preview-audio-toggle")
                                        .secondary()
                                        .xsmall()
                                        .label(
                                            if playing_here
                                                && self
                                                    .audio_sink
                                                    .as_ref()
                                                    .is_some_and(|sink| !sink.is_paused())
                                            {
                                                "Pause"
                                            } else {
                                                "Play"
                                            },
                                        )
                                        .on_click(
                                            cx.listener(|this, _, _, cx| this.toggle_playback(cx)),
                                        ),
                                )
                                .child(
                                    Button::new("preview-audio-forward")
                                        .ghost()
                                        .xsmall()
                                        .label(tr("+5s"))
                                        .on_click(
                                            cx.listener(|this, _, _, cx| this.seek_audio(5.0, cx)),
                                        ),
                                )
                                .child(
                                    Button::new("preview-audio-speed")
                                        .ghost()
                                        .xsmall()
                                        .label(format!("{}×", self.playback_speed))
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.cycle_playback_speed(cx)
                                        })),
                                )
                                .child(
                                    Button::new("preview-audio-volume-down")
                                        .ghost()
                                        .xsmall()
                                        .label(tr("Vol-"))
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.adjust_audio_volume(-0.1, cx)
                                        })),
                                )
                                .child(
                                    Button::new("preview-audio-volume-up")
                                        .ghost()
                                        .xsmall()
                                        .label(tr("Vol+"))
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.adjust_audio_volume(0.1, cx)
                                        })),
                                ),
                        ),
                )
                .into_any_element()
        } else if let Some(pdf_source) = self.pdf_preview_source_path(&asset) {
            let (page, page_count) = self.pdf_preview_page(&asset, &pdf_source);
            let image_path = self
                .pdf_page_image(&asset, &pdf_source, page)
                .or_else(|| asset.thumbnail_path.clone());
            let mut surface = div()
                .relative()
                .max_w(px(760.0))
                .max_h(px(520.0))
                .rounded_xl()
                .overflow_hidden()
                .bg(rgb(0x17181c))
                .shadow_lg();
            if let Some(path) = image_path {
                surface = surface.child(img(path).object_fit(ObjectFit::Contain));
            } else {
                surface = surface.child(
                    div()
                        .w(px(640.0))
                        .h(px(360.0))
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_color(rgb(0xf2f5fa))
                        .child(self.pdf_unavailable_message(&asset)),
                );
            }
            surface
                .child(
                    div()
                        .absolute()
                        .bottom_0()
                        .left_0()
                        .right_0()
                        .flex()
                        .justify_center()
                        .pb_3()
                        .child(
                            h_flex()
                                .id("preview-pdf-transport")
                                .gap_2()
                                .px_2()
                                .py_1()
                                .items_center()
                                .on_click(cx.listener(|_, _, _, cx| cx.stop_propagation()))
                                .rounded_full()
                                .bg(rgba(0x17181cd8))
                                .child(
                                    Button::new("preview-pdf-previous")
                                        .ghost()
                                        .xsmall()
                                        .label(tr("Prev"))
                                        .disabled(page <= 1)
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.adjust_pdf_page(-1, cx)
                                        })),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(rgb(0xf2f5fa))
                                        .child(format!("{page} / {page_count}")),
                                )
                                .child(
                                    Button::new("preview-pdf-next")
                                        .ghost()
                                        .xsmall()
                                        .label(tr("Next"))
                                        .disabled(page >= page_count)
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.adjust_pdf_page(1, cx)
                                        })),
                                ),
                        ),
                )
                .into_any_element()
        } else if aerie::library::is_office_document_extension(&asset.extension)
            && self.pdf_preview_source_path(&asset).is_none()
        {
            v_flex()
                .w(px(560.0))
                .h(px(280.0))
                .rounded_xl()
                .items_center()
                .justify_center()
                .p_5()
                .text_center()
                .bg(rgb(0x17181c))
                .text_color(rgb(0xf2f5fa))
                .text_sm()
                .child(self.pdf_unavailable_message(&asset))
                .into_any_element()
        } else if let Some(thumbnail) = asset.thumbnail_path.clone() {
            div()
                .max_w(px(760.0))
                .max_h(px(520.0))
                .rounded_xl()
                .overflow_hidden()
                .bg(rgb(0x17181c))
                .shadow_lg()
                .child(img(thumbnail).object_fit(ObjectFit::Contain))
                .into_any_element()
        } else {
            v_flex()
                .w(px(520.0))
                .h(px(320.0))
                .rounded_xl()
                .bg(rgb(th(0xffffff, 0x24262d)))
                .items_center()
                .justify_center()
                .gap_3()
                .shadow_lg()
                .child(
                    div()
                        .text_3xl()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(asset.extension.to_uppercase()),
                )
                .child(
                    div()
                        .text_sm()
                        .text_color(rgb(th(0x777d88, 0x9aa1ad)))
                        .child(tr(
                            "Quick preview for this file type is not implemented yet.",
                        )),
                )
                .into_any_element()
        };
        let preview_fit_scale = if asset.is_image() {
            let viewport = window.viewport_size();
            preview_image_metrics(&asset, viewport.width.as_f32(), viewport.height.as_f32()).0
        } else {
            1.0
        };
        let effective_zoom_percent = preview_fit_scale * self.preview_zoom * 100.0;
        let navigator = if self.show_preview_navigator {
            let assets = self.active_assets();
            let selected_index = assets
                .iter()
                .position(|candidate| candidate.id == asset.id)
                .unwrap_or(0);
            let mut start = selected_index.saturating_sub(4);
            let end = (start + 9).min(assets.len());
            start = end.saturating_sub(9);
            let items = (start..end)
                .filter_map(|index| {
                    let item = assets.get(index)?.clone();
                    let click_id = item.id.clone();
                    let selected_item = item.id == asset.id;
                    let image_path = item
                        .thumbnail_path
                        .clone()
                        .or_else(|| item.is_image().then(|| item.managed_path.clone()));
                    let mut tile = div()
                        .id(("preview-navigator-item", index))
                        .size(px(52.0))
                        .rounded_md()
                        .overflow_hidden()
                        .flex()
                        .items_center()
                        .justify_center()
                        .bg(rgb(th(0x252830, 0xd8dce2)))
                        .border_2()
                        .border_color(if selected_item {
                            rgb(0x3975f5)
                        } else {
                            rgba(0x00000000)
                        })
                        .cursor_pointer()
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.selected_assets.clear();
                            this.selected_asset = Some(click_id.clone());
                            this.preview_open = true;
                            this.preview_zoom = 1.0;
                            this.preview_pan_x = 0.0;
                            this.preview_pan_y = 0.0;
                            this.preview_pan_drag = None;
                            this.sync_inspector_inputs(window, cx);
                            cx.stop_propagation();
                            cx.notify();
                        }));
                    if let Some(path) = image_path {
                        tile = tile.child(img(path).object_fit(ObjectFit::Cover).size_full());
                    } else {
                        tile = tile.child(
                            div()
                                .text_xs()
                                .text_color(rgb(0xdde2ea))
                                .child(item.extension.to_uppercase()),
                        );
                    }
                    Some(tile.into_any_element())
                })
                .collect::<Vec<_>>();
            vec![
                h_flex()
                    .id("preview-navigator")
                    .gap_1()
                    .p_1()
                    .rounded_lg()
                    .bg(rgba(0x17181cd8))
                    .children(items)
                    .into_any_element(),
            ]
        } else {
            Vec::new()
        };
        Some(
            div()
                .id("preview-backdrop")
                .absolute()
                .inset_0()
                .flex()
                .items_center()
                .justify_center()
                .bg(rgb(0x000000).opacity(0.72))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.preview_open = false;
                    cx.notify();
                }))
                .on_mouse_move(
                    cx.listener(|this, event: &gpui::MouseMoveEvent, window, cx| {
                        this.update_preview_drag(event.position, window, cx)
                    }),
                )
                .on_mouse_up(
                    gpui::MouseButton::Left,
                    cx.listener(|this, event: &gpui::MouseUpEvent, window, cx| {
                        this.finish_preview_drag(event.position, window, cx)
                    }),
                )
                .on_mouse_up_out(
                    gpui::MouseButton::Left,
                    cx.listener(|this, event: &gpui::MouseUpEvent, window, cx| {
                        this.finish_preview_drag(event.position, window, cx)
                    }),
                )
                .child(
                    Button::new("preview-close")
                        .absolute()
                        .top(px(14.0))
                        .right(px(14.0))
                        .outline()
                        .small()
                        .label(format!("✕ {}", tr("Close")))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.preview_open = false;
                            this.slideshow_active = false;
                            this.preview_drag_mode = None;
                            cx.notify();
                        })),
                )
                .child(
                    v_flex()
                        .id("preview-content")
                        .gap_3()
                        .items_center()
                        .on_click(cx.listener(|_, _, _, cx| cx.stop_propagation()))
                        .child(content)
                        .child(
                            div()
                                .text_sm()
                                .text_color(rgb(0xf2f5fa))
                                .child(asset.name.clone()),
                        )
                        .children(if asset.is_image() {
                            vec![
                                h_flex()
                                    .gap_2()
                                    .items_center()
                                    .child(
                                        Button::new("preview-zoom-out")
                                            .outline()
                                            .xsmall()
                                            .label(tr("-"))
                                            .on_click(cx.listener(|this, _, window, cx| {
                                                this.adjust_preview_zoom(0.8, window, cx)
                                            })),
                                    )
                                    .child(
                                        div()
                                            .id("preview-zoom-percent")
                                            .cursor_pointer()
                                            .text_xs()
                                            .text_color(rgb(0xf2f5fa))
                                            .child(format!("{effective_zoom_percent:.0}%"))
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.preview_zoom_presets_open =
                                                    !this.preview_zoom_presets_open;
                                                cx.notify();
                                            })),
                                    )
                                    .child(
                                        Button::new("preview-zoom-in")
                                            .outline()
                                            .xsmall()
                                            .label(tr("+"))
                                            .on_click(cx.listener(|this, _, window, cx| {
                                                this.adjust_preview_zoom(1.25, window, cx)
                                            })),
                                    )
                                    .child(
                                        Button::new("preview-zoom-actual")
                                            .outline()
                                            .xsmall()
                                            .label(tr("1:1"))
                                            .on_click(cx.listener(|this, _, window, cx| {
                                                this.set_preview_actual_size(window, cx)
                                            })),
                                    )
                                    .child(
                                        Button::new("preview-zoom-fit")
                                            .outline()
                                            .xsmall()
                                            .label(tr("Fit"))
                                            .on_click(cx.listener(|this, _, window, cx| {
                                                this.set_preview_zoom(1.0, window, cx, false)
                                            })),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(rgb(0xaab4c4))
                                            .child(tr("Alt+wheel focus zoom")),
                                    )
                                    .child(
                                        Button::new("preview-toggle-grayscale")
                                            .outline()
                                            .xsmall()
                                            .label(if self.preview_grayscale {
                                                "B&W on"
                                            } else {
                                                "B&W"
                                            })
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.toggle_preview_grayscale(cx)
                                            })),
                                    )
                                    .child(
                                        Button::new("preview-annotate")
                                            .outline()
                                            .xsmall()
                                            .label(
                                                if self.preview_drag_mode
                                                    == Some(PreviewDragMode::Annotation)
                                                {
                                                    "Annotating: drag on image"
                                                } else {
                                                    "Annotate"
                                                },
                                            )
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.preview_drag_mode = if this.preview_drag_mode
                                                    == Some(PreviewDragMode::Annotation)
                                                {
                                                    None
                                                } else {
                                                    Some(PreviewDragMode::Annotation)
                                                };
                                                cx.notify();
                                            })),
                                    )
                                    .child(
                                        Button::new("preview-crop")
                                            .outline()
                                            .xsmall()
                                            .label(
                                                if self.preview_drag_mode
                                                    == Some(PreviewDragMode::Crop)
                                                {
                                                    "Crop: drag on image"
                                                } else {
                                                    "Crop"
                                                },
                                            )
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.preview_drag_mode = if this.preview_drag_mode
                                                    == Some(PreviewDragMode::Crop)
                                                {
                                                    None
                                                } else {
                                                    Some(PreviewDragMode::Crop)
                                                };
                                                cx.notify();
                                            })),
                                    )
                                    .into_any_element(),
                                if self.preview_zoom_presets_open {
                                    h_flex()
                                        .gap_1()
                                        .items_center()
                                        .flex_wrap()
                                        .children(
                                            [
                                                5_usize, 10, 25, 50, 100, 125, 150, 200, 300, 400,
                                                800,
                                            ]
                                            .into_iter()
                                            .map(
                                                |percent| {
                                                    let selected = effective_zoom_percent.round()
                                                        as usize
                                                        == percent;
                                                    let button = if selected {
                                                        Button::new((
                                                            "preview-zoom-preset",
                                                            percent,
                                                        ))
                                                        .primary()
                                                    } else {
                                                        Button::new((
                                                            "preview-zoom-preset",
                                                            percent,
                                                        ))
                                                        .outline()
                                                    };
                                                    button
                                                        .xsmall()
                                                        .label(format!("{percent}%"))
                                                        .on_click(cx.listener(
                                                            move |this, _, window, cx| {
                                                                this.preview_zoom_presets_open =
                                                                    false;
                                                                this.set_preview_zoom_percent(
                                                                    percent as f32,
                                                                    window,
                                                                    cx,
                                                                );
                                                            },
                                                        ))
                                                        .into_any_element()
                                                },
                                            ),
                                        )
                                        .into_any_element()
                                } else {
                                    div().into_any_element()
                                },
                            ]
                        } else {
                            Vec::new()
                        })
                        .children(navigator),
                ),
        )
    }
}
