use crate::*;

impl Aerie {
    pub(crate) fn spawn_video_decoder(
        &mut self,
        source: &std::path::Path,
        directory: &std::path::Path,
        fps: f64,
        offset: f64,
    ) -> anyhow::Result<()> {
        if let Some(mut child) = self.playback_process.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
        let _ = std::fs::remove_dir_all(directory);
        std::fs::create_dir_all(directory)?;
        let mut command = Command::new("ffmpeg");
        command.args(["-y", "-v", "error"]);
        if offset > 0.05 {
            command.arg("-ss").arg(format!("{offset:.3}"));
        }
        command
            .arg("-i")
            .arg(source)
            .args([
                "-vf",
                &format!("fps={fps:.3},scale=854:-2"),
                "-frames:v",
                "1200",
            ])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        self.video_decode_generation += 1;
        let generation = self.video_decode_generation;
        command.arg(directory.join(format!("stream-{generation:04}-frame-%04d.jpg")));
        self.playback_process = Some(command.spawn()?);
        self.video_stream_offset = offset;
        self.video_decoder_complete = false;
        self.video_frames.clear();
        self.video_frame_index = 0;
        Ok(())
    }

    pub(crate) fn restart_video_stream_if_needed(&mut self, position: f64) {
        if self.video_decoder_complete {
            return;
        }
        let Some(asset_id) = self.playback_asset.clone() else {
            return;
        };
        let Some(asset) = self
            .assets
            .iter()
            .find(|asset| asset.id == asset_id)
            .cloned()
        else {
            return;
        };
        let Some(directory) = self.video_directory.clone() else {
            return;
        };
        if let Err(error) = self.spawn_video_decoder(
            &asset.managed_path,
            &directory,
            self.video_fps,
            position.max(0.0),
        ) {
            self.status = format!("Video seek failed: {error:#}");
        }
    }

    pub(crate) fn toggle_playback(&mut self, cx: &mut Context<Self>) {
        let Some(asset) = self.selected().cloned() else {
            return;
        };
        if asset.is_audio() {
            if self.playback_asset.as_deref() != Some(asset.id.as_str()) {
                self.stop_playback();
            }
            if let Some(sink) = &self.audio_sink {
                if sink.is_paused() {
                    sink.play();
                    self.status = format!("Playing · {}", asset.name);
                } else {
                    sink.pause();
                    self.status = format!("Paused · {}", asset.name);
                }
                cx.notify();
                return;
            }
            let result = (|| -> anyhow::Result<(rodio::OutputStream, rodio::Sink)> {
                let stream = rodio::OutputStreamBuilder::open_default_stream()?;
                let sink = rodio::Sink::connect_new(stream.mixer());
                sink.set_volume(self.playback_volume);
                sink.set_speed(self.playback_speed);
                let file = std::fs::File::open(&asset.managed_path)?;
                sink.append(rodio::Decoder::try_from(file)?);
                sink.play();
                Ok((stream, sink))
            })();
            match result {
                Ok((stream, sink)) => {
                    self.audio_stream = Some(stream);
                    self.audio_sink = Some(sink);
                    self.playback_asset = Some(asset.id.clone());
                    self.status = format!("Playing embedded audio · {}", asset.name);
                }
                Err(error) => self.status = format!("Audio playback failed: {error:#}"),
            }
            cx.notify();
            return;
        }
        if !asset.is_video() {
            return;
        }
        #[cfg(test)]
        crate::semantic_tests::semantic_progress("playback-phase enter-video-toggle");
        if self.playback_asset.as_deref() == Some(asset.id.as_str())
            && !self.video_frames.is_empty()
        {
            self.video_playing = !self.video_playing;
            if self.video_playing {
                if self.video_frame_index + 1 >= self.video_frames.len()
                    && self
                        .selected()
                        .and_then(|asset| asset.duration_seconds)
                        .is_some_and(|duration| self.video_position_seconds >= duration - 0.1)
                {
                    self.video_frame_index = 0;
                    self.video_position_seconds = 0.0;
                    if let Some(sink) = &self.audio_sink {
                        let _ = sink.try_seek(std::time::Duration::ZERO);
                    }
                    if !self.video_decoder_complete {
                        self.restart_video_stream_if_needed(0.0);
                    }
                } else if !self.video_decoder_complete && self.playback_process.is_none() {
                    let position = self.video_position_seconds;
                    self.restart_video_stream_if_needed(position);
                }
            } else if let Some(mut child) = self.playback_process.take() {
                let _ = child.kill();
                let _ = child.wait();
            }
            if let Some(sink) = &self.audio_sink {
                if self.video_playing {
                    sink.play();
                } else {
                    sink.pause();
                }
            }
            self.status = if self.video_playing {
                format!("Playing embedded video · {}", asset.name)
            } else {
                format!("Paused · {}", asset.name)
            };
            cx.notify();
            return;
        }
        if self.video_preparing.as_deref() == Some(asset.id.as_str()) {
            self.status = format!("Preparing video · {}", asset.name);
            cx.notify();
            return;
        }
        #[cfg(test)]
        crate::semantic_tests::semantic_progress("playback-phase before-stop");
        self.stop_playback();
        #[cfg(test)]
        crate::semantic_tests::semantic_progress("playback-phase after-stop");
        let Some(root) = self.library.as_ref().map(|library| library.root.clone()) else {
            return;
        };
        let source = asset.managed_path.clone();
        let asset_id = asset.id.clone();
        let asset_name = asset.name.clone();
        let duration = asset.duration_seconds.unwrap_or(0.0);
        let fps = if duration > 100.0 {
            1200.0 / duration
        } else {
            12.0
        };
        let directory = root
            .join("thumbnails")
            .join("video-stream-v3")
            .join(&asset_id);
        #[cfg(test)]
        crate::semantic_tests::semantic_progress("playback-phase before-scan");
        let cached_frames = scan_video_frames(&directory);
        #[cfg(test)]
        crate::semantic_tests::semantic_progress("playback-phase after-scan");
        let cached_complete = directory.join("complete").is_file() && !cached_frames.is_empty();
        self.video_directory = Some(directory.clone());
        self.video_fps = fps;
        self.video_stream_offset = 0.0;
        self.video_decoder_complete = cached_complete;
        self.video_frames = cached_frames;
        self.video_frame_index = 0;
        self.video_position_seconds = 0.0;
        self.video_playing = true;
        if cached_complete {
            self.video_preparing = None;
        } else {
            self.video_preparing = Some(asset_id.clone());
            #[cfg(test)]
            crate::semantic_tests::semantic_progress("playback-phase before-spawn-video-decoder");
            if let Err(error) = self.spawn_video_decoder(&source, &directory, fps, 0.0) {
                self.status = format!("Video playback failed: {error:#}");
                self.video_preparing = None;
                cx.notify();
                return;
            }
        }
        #[cfg(test)]
        crate::semantic_tests::semantic_progress("playback-phase after-spawn-video-decoder");
        #[cfg(test)]
        crate::semantic_tests::semantic_progress("playback-phase before-open-audio-stream");
        if let Ok(stream) = rodio::OutputStreamBuilder::open_default_stream() {
            #[cfg(test)]
            crate::semantic_tests::semantic_progress("playback-phase audio-stream-ok");
            if let Ok(file) = std::fs::File::open(&source) {
                #[cfg(test)]
                crate::semantic_tests::semantic_progress("playback-phase audio-file-ok");
                match rodio::Decoder::try_from(file) {
                    Ok(decoder) => {
                        #[cfg(test)]
                        crate::semantic_tests::semantic_progress("playback-phase audio-decoder-ok");
                        let sink = rodio::Sink::connect_new(stream.mixer());
                        sink.set_volume(self.playback_volume);
                        sink.set_speed(self.playback_speed);
                        sink.append(decoder);
                        sink.play();
                        self.audio_sink = Some(sink);
                        self.audio_stream = Some(stream);
                    }
                    Err(_error) => {
                        #[cfg(test)]
                        crate::semantic_tests::semantic_progress(
                            "playback-phase audio-decoder-err",
                        );
                    }
                }
            }
        }
        #[cfg(test)]
        crate::semantic_tests::semantic_progress("playback-phase after-audio-chain");
        self.playback_asset = Some(asset_id);
        self.status = if cached_complete {
            format!("Playing embedded video · {asset_name}")
        } else {
            format!("Streaming embedded video · {asset_name}")
        };
        cx.notify();
    }

    pub(crate) fn seek_audio(&mut self, seconds: f64, cx: &mut Context<Self>) {
        let Some(sink) = &self.audio_sink else {
            return;
        };
        let current = sink.get_pos().as_secs_f64();
        let target = (current + seconds).max(0.0);
        if let Some(duration) = self
            .selected()
            .and_then(|asset| asset.duration_seconds)
            .filter(|_| self.playback_asset.as_deref() == self.selected_asset.as_deref())
        {
            let _ = sink.try_seek(std::time::Duration::from_secs_f64(target.min(duration)));
        } else {
            let _ = sink.try_seek(std::time::Duration::from_secs_f64(target));
        }
        cx.notify();
    }

    pub(crate) fn seek_playback_position(&mut self, seconds: f64, cx: &mut Context<Self>) {
        let Some(asset) = self.selected().cloned() else {
            return;
        };
        if self.playback_asset.as_deref() != Some(asset.id.as_str()) {
            if asset.is_video() {
                self.pending_video_seek = Some(seconds.max(0.0));
            }
            self.toggle_playback(cx);
        }
        let Some(duration) = asset.duration_seconds.filter(|duration| *duration > 0.0) else {
            return;
        };
        let fraction = (seconds / duration).clamp(0.0, 1.0);
        if asset.is_video() {
            self.seek_video_fraction(fraction, cx);
        } else if asset.is_audio() {
            self.seek_audio_fraction(fraction, cx);
        }
    }

    pub(crate) fn seek_video_fraction(&mut self, fraction: f64, cx: &mut Context<Self>) {
        if self.video_frames.len() < 2 {
            return;
        }
        let Some(duration) = self
            .selected()
            .and_then(|asset| asset.duration_seconds)
            .filter(|duration| *duration > 0.0)
        else {
            return;
        };
        let position = duration * fraction.clamp(0.0, 1.0);
        self.video_position_seconds = position;
        let last = self.video_frames.len() - 1;
        let stream_position = (position - self.video_stream_offset).max(0.0);
        self.video_frame_index = (stream_position * self.video_fps)
            .floor()
            .clamp(0.0, last as f64) as usize;
        if let Some(sink) = &self.audio_sink {
            let _ = sink.try_seek(std::time::Duration::from_secs_f64(position));
        }
        self.restart_video_stream_if_needed(position);
        cx.notify();
    }

    pub(crate) fn seek_video(&mut self, seconds: f64, cx: &mut Context<Self>) {
        if self.video_frames.len() < 2 {
            return;
        }
        let Some(duration) = self
            .selected()
            .and_then(|asset| asset.duration_seconds)
            .filter(|duration| *duration > 0.0)
        else {
            return;
        };
        let current = self
            .audio_sink
            .as_ref()
            .map(|sink| sink.get_pos().as_secs_f64())
            .unwrap_or(self.video_position_seconds);
        let position = (current + seconds).clamp(0.0, duration);
        self.video_position_seconds = position;
        let last = self.video_frames.len() - 1;
        let stream_position = (position - self.video_stream_offset).max(0.0);
        self.video_frame_index = (stream_position * self.video_fps)
            .floor()
            .clamp(0.0, last as f64) as usize;
        if let Some(sink) = &self.audio_sink {
            let _ = sink.try_seek(std::time::Duration::from_secs_f64(position));
        }
        self.restart_video_stream_if_needed(position);
        cx.notify();
    }

    pub(crate) fn seek_audio_fraction(&mut self, fraction: f64, cx: &mut Context<Self>) {
        let Some(sink) = &self.audio_sink else {
            return;
        };
        let Some(duration) = self
            .selected()
            .and_then(|asset| asset.duration_seconds)
            .filter(|_| self.playback_asset.as_deref() == self.selected_asset.as_deref())
        else {
            return;
        };
        let _ = sink.try_seek(std::time::Duration::from_secs_f64(
            duration * fraction.clamp(0.0, 1.0),
        ));
        cx.notify();
    }

    pub(crate) fn cycle_playback_speed(&mut self, cx: &mut Context<Self>) {
        let speeds = [0.5, 1.0, 1.5, 2.0];
        let index = speeds
            .iter()
            .position(|speed| (*speed - self.playback_speed).abs() < 0.01)
            .unwrap_or(1);
        self.playback_speed = speeds[(index + 1) % speeds.len()];
        if let Some(sink) = &self.audio_sink {
            sink.set_speed(self.playback_speed);
        }
        self.status = format!("Playback speed · {}×", self.playback_speed);
        self.save_preferences();
        cx.notify();
    }

    pub(crate) fn adjust_playback_speed(&mut self, delta: f32, cx: &mut Context<Self>) {
        self.playback_speed = (self.playback_speed + delta).clamp(0.25, 4.0);
        if let Some(sink) = &self.audio_sink {
            sink.set_speed(self.playback_speed);
        }
        self.status = format!("Playback speed · {:.2}×", self.playback_speed);
        self.save_preferences();
        cx.notify();
    }

    pub(crate) fn step_video_frames(&mut self, frames: isize, cx: &mut Context<Self>) {
        let Some(asset) = self.selected().cloned() else {
            return;
        };
        if matches!(asset.extension.as_str(), "gif" | "webp") {
            let mut state = self.gif_preview_state.borrow_mut();
            if state.asset_id.as_deref() != Some(asset.id.as_str()) || state.frames.is_empty() {
                return;
            }
            state.playing = false;
            let last = state.frames.len().saturating_sub(1) as isize;
            let index = (state.index as isize + frames).clamp(0, last) as usize;
            state.index = index;
            state.elapsed_ms = 0.0;
            self.status = format!("Animation frame {} · {}", index + 1, asset.name);
            drop(state);
            cx.notify();
            return;
        }
        if !asset.is_video() || self.playback_asset.as_deref() != Some(asset.id.as_str()) {
            return;
        }
        if self.video_frames.is_empty() {
            return;
        }
        self.video_playing = false;
        if let Some(sink) = &self.audio_sink {
            sink.pause();
        }
        let last = self.video_frames.len().saturating_sub(1) as isize;
        let index = (self.video_frame_index as isize + frames).clamp(0, last) as usize;
        self.video_frame_index = index;
        self.video_position_seconds =
            self.video_stream_offset + index as f64 / self.video_fps.max(1.0);
        if let Some(sink) = &self.audio_sink {
            let _ = sink.try_seek(std::time::Duration::from_secs_f64(
                self.video_position_seconds.max(0.0),
            ));
        }
        self.status = format!("Video frame {} · {}", index + 1, asset.name);
        cx.notify();
    }

    pub(crate) fn adjust_audio_volume(&mut self, delta: f32, cx: &mut Context<Self>) {
        let volume = (self.playback_volume + delta).clamp(0.0, 1.5);
        if let Some(sink) = &self.audio_sink {
            sink.set_volume(volume);
        }
        self.playback_volume = volume;
        self.status = format!("Playback volume · {:.0}%", volume * 100.0);
        self.save_preferences();
        cx.notify();
    }

    pub(crate) fn stop_playback(&mut self) {
        if let Some(mut child) = self.playback_process.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
        if let Some(sink) = self.audio_sink.take() {
            sink.stop();
        }
        self.audio_stream = None;
        self.playback_asset = None;
        self.video_frames.clear();
        self.video_frame_index = 0;
        self.video_position_seconds = 0.0;
        self.video_playing = false;
        self.video_preparing = None;
        self.pending_video_seek = None;
        self.video_directory = None;
        self.video_fps = 12.0;
        self.video_stream_offset = 0.0;
        self.video_decoder_complete = false;
        self.video_decode_generation = 0;
    }

    pub(crate) fn playback_position_seconds(&self, asset: &Asset) -> Option<f64> {
        if self.playback_asset.as_deref() != Some(asset.id.as_str()) {
            return None;
        }
        if asset.is_audio() {
            return self
                .audio_sink
                .as_ref()
                .map(|sink| sink.get_pos().as_secs_f64());
        }
        if asset.is_video() {
            return Some(self.video_position_seconds);
        }
        None
    }
}
