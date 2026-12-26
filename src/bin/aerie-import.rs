use aerie::library::Library;
use std::path::PathBuf;

fn main() -> anyhow::Result<()> {
    let mut library = Library::open_default()?;
    let paths: Vec<PathBuf> = std::env::args().skip(1).map(PathBuf::from).collect();
    if paths.is_empty() {
        eprintln!("usage: aerie-import <file-or-directory>...");
        eprintln!("       aerie-import <Eagle library.library>");
        std::process::exit(2);
    }
    let mut total_imported = 0;
    let mut total_failed = 0;
    let mut ordinary = Vec::new();
    for path in paths {
        if path.is_dir()
            && path
                .extension()
                .is_some_and(|extension| extension == "library")
        {
            let report = library.import_eagle_library(&path)?;
            total_imported += report.imported;
            total_failed += report.failed;
            for error in report.errors {
                eprintln!("{error}");
            }
        } else {
            ordinary.push(path);
        }
    }
    if !ordinary.is_empty() {
        let report = library.import_paths(&ordinary)?;
        total_imported += report.imported;
        total_failed += report.failed;
        for error in report.errors {
            eprintln!("{error}");
        }
    }
    println!("imported={total_imported} failed={total_failed}");
    Ok(())
}
