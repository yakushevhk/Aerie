use fastembed::{
    AutoDevicePolicy, EmbeddingModel, ImageEmbedding, ImageEmbeddingModel, ImageInitOptions,
    TextEmbedding, TextInitOptions,
};
use sha2::Digest as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};

pub const CLIP_MODEL_ID: &str = "fastembed-clip-vit-b32";
pub const MOCK_MODEL_ID: &str = "deterministic-offline-mock-v1";
const MOCK_DIMENSIONS: usize = 512;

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
static CLIP_FAILED: AtomicBool = AtomicBool::new(false);

fn aerie_data_dir() -> PathBuf {
    dirs::data_dir()
        .unwrap_or_else(std::env::temp_dir)
        .join("aerie")
}

fn model_cache_dir() -> PathBuf {
    aerie_data_dir().join("models")
}

fn consent_path() -> PathBuf {
    aerie_data_dir().join("ai-model-consent.json")
}

pub fn neural_download_consent() -> bool {
    std::fs::read_to_string(consent_path())
        .ok()
        .and_then(|text| serde_json::from_str::<serde_json::Value>(&text).ok())
        .and_then(|value| value.get("clipDownloadConsent").and_then(|v| v.as_bool()))
        .unwrap_or(false)
}

pub fn grant_neural_download_consent() -> std::io::Result<()> {
    let path = consent_path();
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let value = serde_json::json!({
        "version": 1,
        "clipDownloadConsent": true,
        "grantedAt": chrono::Utc::now().to_rfc3339(),
        "model": "OpenAI CLIP ViT-B/32 text and vision ONNX models",
        "source": "Qdrant FastEmbed Hugging Face repositories",
        "approximateDownloadBytes": 605_000_000_u64,
        "license": "MIT"
    });
    std::fs::write(path, serde_json::to_vec_pretty(&value)?)
}

fn directory_size(path: &Path) -> u64 {
    let mut total = 0;
    if let Ok(entries) = std::fs::read_dir(path) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                total += directory_size(&path);
            } else if path
                .file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| !name.ends_with(".lock"))
            {
                total += entry.metadata().map(|metadata| metadata.len()).unwrap_or(0);
            }
        }
    }
    total
}

pub fn neural_cache_ready() -> bool {
    let cache = model_cache_dir();
    directory_size(&cache.join("models--Qdrant--clip-ViT-B-32-text")) > 200_000_000
        && directory_size(&cache.join("models--Qdrant--clip-ViT-B-32-vision")) > 300_000_000
}

fn clip_model_use_allowed() -> bool {
    neural_download_consent() || neural_cache_ready()
}

pub fn neural_uses_mock() -> bool {
    !clip_model_use_allowed() || CLIP_FAILED.load(Ordering::Relaxed)
}

pub fn active_neural_model_id() -> &'static str {
    if neural_uses_mock() {
        MOCK_MODEL_ID
    } else {
        CLIP_MODEL_ID
    }
}

fn initialize_text_model() -> Option<TextEmbedding> {
    if !clip_model_use_allowed() {
        return None;
    }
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
            CLIP_FAILED.store(true, Ordering::Relaxed);
            eprintln!("neural text model initialization failed: {error}");
            None
        }
    }
}

fn initialize_image_model() -> Option<ImageEmbedding> {
    if !clip_model_use_allowed() {
        return None;
    }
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
            CLIP_FAILED.store(true, Ordering::Relaxed);
            eprintln!("neural image model initialization failed: {error}");
            None
        }
    }
}

pub fn prewarm_neural_models() -> bool {
    if neural_uses_mock() {
        return false;
    }
    let warmup = model_cache_dir().join("aerie-prewarm.png");
    if !warmup.exists() {
        let _ = image::RgbImage::from_fn(2, 2, |_x, _y| image::Rgb([120, 120, 120])).save(&warmup);
    }
    neural_text_embedding("neural model warmup").is_some()
        && neural_image_embedding(&warmup).is_some()
}

fn normalize(mut embedding: Vec<f32>) -> Vec<f32> {
    let magnitude = embedding
        .iter()
        .map(|value| value * value)
        .sum::<f32>()
        .sqrt();
    if magnitude > 0.0 {
        for value in &mut embedding {
            *value /= magnitude;
        }
    }
    embedding
}

fn add_hashed_feature(embedding: &mut [f32], feature: &str, weight: f32) {
    let digest = sha2::Sha256::digest(feature.as_bytes());
    let index =
        40 + (usize::from(digest[0]) * 256 + usize::from(digest[1])) % (MOCK_DIMENSIONS - 40);
    let sign = if digest[2] & 1 == 0 { 1.0 } else { -1.0 };
    embedding[index] += sign * weight;
}

fn mock_tokens(text: &str) -> Vec<String> {
    text.split(|character: char| !character.is_alphanumeric())
        .map(str::trim)
        .filter(|token| token.len() > 2)
        .map(|token| token.to_lowercase())
        .collect()
}

fn color_bin(red: u8, green: u8, blue: u8) -> Option<usize> {
    let red = f32::from(red) / 255.0;
    let green = f32::from(green) / 255.0;
    let blue = f32::from(blue) / 255.0;
    let maximum = red.max(green).max(blue);
    let minimum = red.min(green).min(blue);
    let delta = maximum - minimum;
    if delta < 0.08 {
        return None;
    }
    let hue = if maximum == red {
        60.0 * (((green - blue) / delta) % 6.0)
    } else if maximum == green {
        60.0 * ((blue - red) / delta + 2.0)
    } else {
        60.0 * ((red - green) / delta + 4.0)
    };
    let hue = hue.rem_euclid(360.0);
    Some((hue / 10.0).floor() as usize % 36)
}

fn add_text_color_features(embedding: &mut [f32], text: &str) {
    let lower = text.to_lowercase();
    for (word, bin) in [
        ("red", 0),
        ("orange", 3),
        ("yellow", 6),
        ("green", 12),
        ("cyan", 18),
        ("blue", 24),
        ("purple", 28),
        ("violet", 28),
        ("pink", 33),
    ] {
        if lower.contains(word) {
            embedding[bin] += 2.5;
        }
    }
    if lower.contains("black") {
        embedding[36] += 2.0;
    }
    if lower.contains("white") {
        embedding[37] += 2.0;
    }
    if lower.contains("gray") || lower.contains("grey") {
        embedding[38] += 2.0;
    }
}

fn mock_text_embedding(text: &str) -> Vec<f32> {
    let mut embedding = vec![0.0; MOCK_DIMENSIONS];
    add_text_color_features(&mut embedding, text);
    for token in mock_tokens(text) {
        add_hashed_feature(&mut embedding, &format!("token:{token}"), 1.0);
    }
    normalize(embedding)
}

fn add_image_features(embedding: &mut [f32], image: image::DynamicImage) {
    let small = image::imageops::resize(
        &image.to_rgb8(),
        32,
        32,
        image::imageops::FilterType::Triangle,
    );
    for pixel in small.pixels() {
        let [red, green, blue] = pixel.0;
        if let Some(bin) = color_bin(red, green, blue) {
            embedding[bin] += 0.08;
        }
        let luminance = (u32::from(red) + u32::from(green) + u32::from(blue)) / 3;
        if luminance < 35 {
            embedding[36] += 0.04;
        } else if luminance > 220 {
            embedding[37] += 0.04;
        } else if red.abs_diff(green) < 5 && green.abs_diff(blue) < 5 {
            embedding[38] += 0.02;
        }
    }
}

fn mock_image_embedding(path: &Path, bytes: Option<&[u8]>) -> Vec<f32> {
    let mut embedding = vec![0.0; MOCK_DIMENSIONS];
    if let Some(stem) = path.file_stem().and_then(|stem| stem.to_str()) {
        for token in mock_tokens(stem) {
            add_hashed_feature(&mut embedding, &format!("token:{token}"), 1.0);
        }
    }
    let decoded = bytes
        .and_then(|bytes| image::load_from_memory(bytes).ok())
        .or_else(|| image::open(path).ok());
    if let Some(decoded) = decoded {
        add_image_features(&mut embedding, decoded);
    } else if let Ok(bytes) = std::fs::read(path) {
        add_hashed_feature(
            &mut embedding,
            &format!("bytes:{:x}", sha2::Sha256::digest(&bytes)),
            0.7,
        );
    }
    normalize(embedding)
}

fn clip_text_embedding(text: &str) -> Option<Vec<f32>> {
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
    let result = model.embed(vec![text], Some(1)).ok()?.into_iter().next();
    if result.is_none() {
        CLIP_FAILED.store(true, Ordering::Relaxed);
    }
    result
}

pub fn neural_text_embedding(text: &str) -> Option<Vec<f32>> {
    if !neural_uses_mock() {
        if let Some(embedding) = clip_text_embedding(text) {
            return Some(embedding);
        }
    }
    Some(mock_text_embedding(text))
}

fn clip_image_embeddings(paths: &[PathBuf]) -> Option<Vec<Vec<f32>>> {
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
            CLIP_FAILED.store(true, Ordering::Relaxed);
            eprintln!("neural image embedding failed: {error}");
            None
        }
    }
}

pub fn neural_image_embeddings(paths: &[PathBuf]) -> Option<Vec<Vec<f32>>> {
    if paths.is_empty() {
        return Some(Vec::new());
    }
    if !neural_uses_mock() {
        if let Some(embeddings) = clip_image_embeddings(paths) {
            return Some(embeddings);
        }
    }
    Some(
        paths
            .iter()
            .map(|path| mock_image_embedding(path, None))
            .collect(),
    )
}

pub fn neural_image_embedding(path: &Path) -> Option<Vec<f32>> {
    neural_image_embeddings(&[path.to_path_buf()])?
        .into_iter()
        .next()
}

fn clip_image_embedding_bytes(bytes: &[u8]) -> Option<Vec<f32>> {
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
            CLIP_FAILED.store(true, Ordering::Relaxed);
            eprintln!("neural image bytes embedding failed: {error}");
            None
        }
    }
}

pub fn neural_image_embedding_bytes(bytes: &[u8]) -> Option<Vec<f32>> {
    if !neural_uses_mock() {
        if let Some(embedding) = clip_image_embedding_bytes(bytes) {
            return Some(embedding);
        }
    }
    let mut embedding = mock_image_embedding(Path::new("embedded-image"), Some(bytes));
    if let Ok(decoded) = image::load_from_memory(bytes) {
        add_image_features(&mut embedding, decoded);
        embedding = normalize(embedding);
    }
    Some(embedding)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deterministic_mock_embeddings_are_stable_and_normalized() {
        let first = mock_text_embedding("red video test pattern");
        let second = mock_text_embedding("red video test pattern");
        assert_eq!(first, second);
        assert_eq!(first.len(), MOCK_DIMENSIONS);
        let magnitude = first.iter().map(|value| value * value).sum::<f32>().sqrt();
        assert!((magnitude - 1.0).abs() < 0.001);
        assert!(first[0] > 0.0);
    }
}
