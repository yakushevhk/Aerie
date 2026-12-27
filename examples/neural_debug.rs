use aerie::library::Library;

fn main() -> anyhow::Result<()> {
    let root = std::env::args().nth(1).expect("library root");
    let query = std::env::args().nth(2).expect("query");
    let mut library = Library::open(root.into())?;
    let assets = library.assets()?;
    let scores = library
        .neural_text_search_scores(&assets, &query)
        .expect("neural scores");
    let mut rows = assets
        .iter()
        .filter_map(|asset| {
            scores
                .get(&asset.id)
                .map(|score| (*score, asset.name.clone()))
        })
        .collect::<Vec<_>>();
    rows.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap());
    for (score, name) in rows {
        println!("{score:.4} {name}");
    }
    Ok(())
}
