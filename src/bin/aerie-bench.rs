use aerie::library::Library;
use image::{ImageBuffer, Rgb};
use std::path::PathBuf;
use std::time::Instant;
use uuid::Uuid;

fn percentile(mut samples: Vec<u128>, percentile: usize) -> u128 {
    samples.sort_unstable();
    if samples.is_empty() {
        return 0;
    }
    let index = (samples.len() - 1) * percentile / 100;
    samples[index]
}

fn main() -> anyhow::Result<()> {
    let count = std::env::args()
        .nth(1)
        .and_then(|value| value.parse::<usize>().ok())
        .unwrap_or(1000);
    if !(1..=50_000).contains(&count) {
        anyhow::bail!("count must be between 1 and 50000");
    }
    let fixture = std::env::temp_dir().join(format!("aerie-bench-fixture-{count}"));
    let generated = fixture.join("generated");
    std::fs::create_dir_all(&generated)?;
    if count > 1000 {
        println!("generating={count}");
    }
    let generate_start = Instant::now();
    let mut paths = Vec::with_capacity(count);
    for index in 0..count {
        let path = generated.join(format!("bench-{index:06}.png"));
        if !path.exists() {
            let image = ImageBuffer::from_fn(32, 32, |x, y| {
                let seed = index as u32;
                Rgb([
                    ((seed + x * 3) % 251) as u8,
                    ((seed / 3 + y * 5) % 241) as u8,
                    ((seed / 7 + x + y) % 239) as u8,
                ])
            });
            image.save(&path)?;
        }
        paths.push(path);
    }
    let generate_ms = generate_start.elapsed().as_millis();

    let root = std::env::temp_dir().join(format!("aerie-bench-library-{}", Uuid::new_v4()));
    std::fs::create_dir_all(&root)?;
    let mut library = Library::open(root.clone())?;
    let import_start = Instant::now();
    let report = library.import_paths(&paths)?;
    let import_ms = import_start.elapsed().as_millis();
    if report.failed != 0 {
        anyhow::bail!("benchmark import failures: {:?}", report.errors);
    }

    let mut all_samples = Vec::new();
    for _ in 0..25 {
        let start = Instant::now();
        let assets = library.assets()?;
        if assets.len() != count {
            anyhow::bail!("unexpected asset count {}", assets.len());
        }
        all_samples.push(start.elapsed().as_micros());
    }
    let import_per_asset_us = if count == 0 {
        0
    } else {
        import_ms.saturating_mul(1000) / count as u128
    };
    let library_size = walk_size(&root)?;
    println!(
        "{{\"count\":{count},\"generateMs\":{generate_ms},\"imported\":{},\"importMs\":{import_ms},\"importPerAssetMicros\":{import_per_asset_us},\"assetQueryCount\":25,\"assetQueryP50Micros\":{},\"assetQueryP95Micros\":{},\"libraryBytes\":{library_size}}}",
        report.imported,
        percentile(all_samples.clone(), 50),
        percentile(all_samples, 95),
    );
    drop(library);
    let _ = std::fs::remove_dir_all(root);
    Ok(())
}

fn walk_size(path: &PathBuf) -> std::io::Result<u64> {
    let mut total = 0;
    if path.is_dir() {
        for entry in std::fs::read_dir(path)? {
            total += walk_size(&entry?.path())?;
        }
    } else {
        total += std::fs::metadata(path)?.len();
    }
    Ok(total)
}
