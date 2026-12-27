use fastembed::{
    AutoDevicePolicy, EmbeddingModel, ImageEmbedding, ImageEmbeddingModel, ImageInitOptions,
    TextEmbedding, TextInitOptions,
};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

pub const CLIP_MODEL_ID: &str = "fastembed-clip-vit-b32";

enum TextModelState {
    Uninitialized,
    Ready(TextEmbedding),
}

enum ImageModelState {
    Uninitialized,
    Ready(ImageEmbedding),
}

static TEXT_MODEL: OnceLock<Mutex<TextModelState>> = OnceLock::new();
static IMAGE_MODEL: OnceLock<Mutex<ImageModelState>> = OnceLock::new();

fn model_cache_dir() -> PathBuf {
    dirs::data_dir()
        .unwrap_or_else(std::env::temp_dir)
        .join("aerie")
        .join("models")
}

fn initialize_text_model() -> Option<TextEmbedding> {
    let cache = model_cache_dir();
    std::fs::create_dir_all(&cache).ok()?;
    match TextEmbedding::try_new(
        TextInitOptions::new(EmbeddingModel::ClipVitB32)
            .with_cache_dir(cache)
            .with_intra_threads(2)
            .with_auto_device(AutoDevicePolicy::PreferCPU),
    ) {
        Ok(model) => Some(model),
        Err(error) => {
            eprintln!("neural text model initialization failed: {error}");
            None
        }
    }
}

fn initialize_image_model() -> Option<ImageEmbedding> {
    let cache = model_cache_dir();
    std::fs::create_dir_all(&cache).ok()?;
    match ImageEmbedding::try_new(
        ImageInitOptions::new(ImageEmbeddingModel::ClipVitB32)
            .with_cache_dir(cache)
            .with_intra_threads(2)
            .with_auto_device(AutoDevicePolicy::PreferCPU),
    ) {
        Ok(model) => Some(model),
        Err(error) => {
            eprintln!("neural image model initialization failed: {error}");
            None
        }
    }
}

pub fn neural_text_embedding(text: &str) -> Option<Vec<f32>> {
    let mutex = TEXT_MODEL.get_or_init(|| Mutex::new(TextModelState::Uninitialized));
    let mut state = mutex.lock().ok()?;
    if matches!(*state, TextModelState::Uninitialized) {
        *state = match initialize_text_model() {
            Some(model) => TextModelState::Ready(model),
            None => TextModelState::Uninitialized,
        };
    }
    let TextModelState::Ready(model) = &mut *state else {
        return None;
    };
    model.embed(vec![text], Some(1)).ok()?.into_iter().next()
}

pub fn neural_image_embeddings(paths: &[PathBuf]) -> Option<Vec<Vec<f32>>> {
    if paths.is_empty() {
        return Some(Vec::new());
    }
    let mutex = IMAGE_MODEL.get_or_init(|| Mutex::new(ImageModelState::Uninitialized));
    let mut state = mutex.lock().ok()?;
    if matches!(*state, ImageModelState::Uninitialized) {
        *state = match initialize_image_model() {
            Some(model) => ImageModelState::Ready(model),
            None => ImageModelState::Uninitialized,
        };
    }
    let ImageModelState::Ready(model) = &mut *state else {
        return None;
    };
    match model.embed(paths, Some(4)) {
        Ok(embeddings) => Some(embeddings),
        Err(error) => {
            eprintln!("neural image embedding failed: {error}");
            None
        }
    }
}

pub fn neural_image_embedding(path: &Path) -> Option<Vec<f32>> {
    neural_image_embeddings(&[path.to_path_buf()])?
        .into_iter()
        .next()
}

pub fn neural_image_embedding_bytes(bytes: &[u8]) -> Option<Vec<f32>> {
    let mutex = IMAGE_MODEL.get_or_init(|| Mutex::new(ImageModelState::Uninitialized));
    let mut state = mutex.lock().ok()?;
    if matches!(*state, ImageModelState::Uninitialized) {
        *state = match initialize_image_model() {
            Some(model) => ImageModelState::Ready(model),
            None => ImageModelState::Uninitialized,
        };
    }
    let ImageModelState::Ready(model) = &mut *state else {
        return None;
    };
    match model.embed_bytes(&[bytes], Some(1)) {
        Ok(embeddings) => embeddings.into_iter().next(),
        Err(error) => {
            eprintln!("neural image bytes embedding failed: {error}");
            None
        }
    }
}
