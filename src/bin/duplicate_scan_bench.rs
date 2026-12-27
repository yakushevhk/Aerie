use aerie::model::{Asset, DuplicateHashCache, exact_duplicate_hashes};
use chrono::{TimeZone, Utc};
use std::collections::HashSet;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::hint::black_box;
use std::path::PathBuf;
use std::time::Instant;

fn asset(index: usize) -> Asset {
    let duplicate_group = index % 512;
    Asset {
        id: format!("asset-{index:06}"),
        name: format!("synthetic-{index:06}"),
        managed_path: PathBuf::from(format!("objects/{index:06}.jpg")),
        thumbnail_path: Some(PathBuf::from(format!("thumbs/{index:06}.jpg"))),
        original_path: None,
        url: String::new(),
        attribution: None,
        license: None,
        extension: "jpg".into(),
        mime: "image/jpeg".into(),
        size_bytes: 1000 + index as u64,
        duration_seconds: None,
        camera: None,
        iso: None,
        aperture: None,
        focal_length: None,
        shutter_speed: None,
        captured_at: None,
        bpm: None,
        width: Some(800 + (index % 7) as u32),
        height: Some(600 + (index % 5) as u32),
        rating: 0,
        notes: String::new(),
        tags: Vec::new(),
        folders: Vec::new(),
        order: Default::default(),
        pinned: Default::default(),
        palette: Vec::new(),
        palette_ratios: Vec::new(),
        sha256: format!("sha-{duplicate_group:04}"),
        imported_at: Utc.with_ymd_and_hms(2026, 1, 1, 0, 0, 0).unwrap(),
        modified_at: None,
        trashed: false,
    }
}

fn signature(assets: &[Asset]) -> u64 {
    let mut hasher = DefaultHasher::new();
    for asset in assets.iter().filter(|asset| !asset.trashed) {
        asset.id.hash(&mut hasher);
        asset.sha256.hash(&mut hasher);
        asset.width.hash(&mut hasher);
        asset.height.hash(&mut hasher);
    }
    hasher.finish()
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let count = args
        .iter()
        .position(|arg| arg == "--assets")
        .and_then(|index| args.get(index + 1))
        .and_then(|value| value.parse::<usize>().ok())
        .unwrap_or(10_000);
    let passes = args
        .iter()
        .position(|arg| arg == "--passes")
        .and_then(|index| args.get(index + 1))
        .and_then(|value| value.parse::<usize>().ok())
        .unwrap_or(3);
    let assets: Vec<Asset> = (0..count).map(asset).collect();
    let expected: HashSet<_> = exact_duplicate_hashes(assets.iter());

    let started = Instant::now();
    let mut before_matches = 0usize;
    for _ in 0..passes {
        for asset in &assets {
            let hashes = exact_duplicate_hashes(assets.iter());
            assert_eq!(hashes, expected);
            before_matches += usize::from(hashes.contains(&asset.sha256));
        }
    }
    let before = started.elapsed();
    black_box(before_matches);

    let cache = DuplicateHashCache::default();
    let started = Instant::now();
    let mut after_matches = 0usize;
    for _ in 0..passes {
        let scan_signature = signature(&assets);
        let hashes = cache.hashes(scan_signature, || exact_duplicate_hashes(assets.iter()));
        assert_eq!(hashes, expected);
        for asset in &assets {
            after_matches += usize::from(hashes.contains(&asset.sha256));
        }
    }
    let after = started.elapsed();
    assert_eq!(before_matches, after_matches);
    black_box(after_matches);

    println!(
        "assets={count} passes={passes} duplicate_hashes={}",
        expected.len()
    );
    println!(
        "before_recompute_per_asset_ms={:.3}",
        before.as_secs_f64() * 1000.0
    );
    println!("after_cached_scan_ms={:.3}", after.as_secs_f64() * 1000.0);
    println!(
        "speedup={:.1}x",
        before.as_secs_f64() / after.as_secs_f64().max(0.000001)
    );
    println!("correctness=PASS matched_rows={before_matches}");
    println!("scope=algorithmic duplicate-scan render-path harness; not native input-to-paint");
}
