use crate::library::Library;
use crate::model::{Asset, SmartFolder, SmartRule};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::{Arc, RwLock};
use std::thread;
use tiny_http::{Method, Response, Server, StatusCode};

pub fn start(root: Arc<RwLock<PathBuf>>) -> Option<u16> {
    for port in [41595_u16, 41695, 41795] {
        if let Ok(server) = Server::http(("127.0.0.1", port)) {
            thread::spawn(move || serve(server, root));
            return Some(port);
        }
    }
    None
}

fn serve(server: Server, root: Arc<RwLock<PathBuf>>) {
    for mut request in server.incoming_requests() {
        let response = handle(&mut request, &root);
        let _ = request.respond(response);
    }
}

fn handle(
    request: &mut tiny_http::Request,
    shared_root: &Arc<RwLock<PathBuf>>,
) -> Response<std::io::Cursor<Vec<u8>>> {
    let method = request.method().clone();
    let url = request.url().to_string();
    let path = url.split('?').next().unwrap_or("/").to_string();
    let query = parse_query(&url);
    let mut body = String::new();
    let _ = request.as_reader().read_to_string(&mut body);
    let body_json = serde_json::from_str::<Value>(&body).unwrap_or_else(|_| json!({}));

    if method == Method::Post && (path == "/api/v2/library/switch" || path == "/api/library/switch")
    {
        let result = (|| {
            let library_path = string_arg(&query, &body_json, "libraryPath");
            if library_path.is_empty() {
                anyhow::bail!("missing libraryPath");
            }
            let path = PathBuf::from(library_path);
            std::fs::create_dir_all(&path)?;
            let library = Library::open(path.clone())?;
            *shared_root
                .write()
                .map_err(|_| anyhow::anyhow!("library root lock poisoned"))? = path.clone();
            remember_library_path(&path);
            Ok(json!({
                "path": library.root,
                "format": "aerielib",
                "assetCount": library.assets()?.len(),
            }))
        })();
        return match result {
            Ok(value) => json_response(
                StatusCode(200),
                json!({ "status": "success", "data": value }),
            ),
            Err(error) => json_response(
                StatusCode(400),
                json!({ "status": "error", "message": format!("{error:#}") }),
            ),
        };
    }

    let root_path = shared_root
        .read()
        .map(|root| root.clone())
        .unwrap_or_else(|_| Library::default_root());
    let root = &root_path;

    let result = match (method.clone(), path.as_str()) {
        (Method::Get, "/") | (Method::Get, "/api/v2/app/info") => Ok(json!({
            "name": "Aerie",
            "version": env!("CARGO_PKG_VERSION"),
            "api": "v2-compatible subset",
            "platform": std::env::consts::OS,
        })),
        (Method::Get, "/api/v2/library/history") | (Method::Get, "/api/library/history") => {
            Ok(json!(library_history()))
        }
        (Method::Get, "/api/v2/library/info") => with_library(root, |library| {
            let assets = library.assets()?;
            Ok(json!({
                "path": library.root,
                "format": "aerielib",
                "assetCount": assets.len(),
                "trashCount": assets.iter().filter(|asset| asset.trashed).count(),
            }))
        }),
        (Method::Get, "/api/v2/item/get") | (Method::Post, "/api/v2/item/get") => {
            with_library(root, |library| {
                paginate(library.assets()?, &query, &body_json)
            })
        }
        (Method::Post, "/api/v2/item/query") => with_library(root, |library| {
            let needle = string_arg(&query, &body_json, "query").to_lowercase();
            let mut assets = library.assets()?;
            if !needle.is_empty() {
                assets.retain(|asset| {
                    asset.name.to_lowercase().contains(&needle)
                        || asset.notes.to_lowercase().contains(&needle)
                        || asset.extension.to_lowercase().contains(&needle)
                        || asset
                            .tags
                            .iter()
                            .any(|tag| tag.to_lowercase().contains(&needle))
                        || asset
                            .folders
                            .iter()
                            .any(|folder| folder.to_lowercase().contains(&needle))
                });
            }
            paginate(assets, &query, &body_json)
        }),
        (Method::Post, "/api/v2/item/add")
        | (Method::Post, "/api/item/addFromPath")
        | (Method::Post, "/api/item/addFromPaths") => with_library_mut(root, |library| {
            let mut paths = Vec::new();
            if let Some(path) = body_json.get("path").and_then(Value::as_str) {
                paths.push(PathBuf::from(path));
            }
            if let Some(values) = body_json.get("paths").and_then(Value::as_array) {
                paths.extend(values.iter().filter_map(Value::as_str).map(PathBuf::from));
            }
            if let Some(values) = body_json.get("items").and_then(Value::as_array) {
                paths.extend(
                    values
                        .iter()
                        .filter_map(|item| item.get("path").and_then(Value::as_str))
                        .map(PathBuf::from),
                );
            }
            if paths.is_empty() {
                anyhow::bail!("missing path, paths, or items[].path");
            }
            let report = library.import_paths(&paths)?;
            Ok(json!({
                "imported": report.imported,
                "failed": report.failed,
                "ids": report.assets.iter().map(|asset| asset.id.clone()).collect::<Vec<_>>(),
                "errors": report.errors,
            }))
        }),
        (Method::Post, "/api/item/addFromURL") => with_library_mut(root, |library| {
            let url = body_json
                .get("url")
                .and_then(Value::as_str)
                .unwrap_or_default();
            if url.is_empty() {
                anyhow::bail!("missing url");
            }
            let report = library.import_url(url)?;
            Ok(json!({
                "imported": report.imported,
                "failed": report.failed,
                "ids": report.assets.iter().map(|asset| asset.id.clone()).collect::<Vec<_>>(),
                "errors": report.errors,
            }))
        }),
        (Method::Post, "/api/v2/item/update") | (Method::Post, "/api/item/update") => {
            with_library_mut(root, |library| {
                let id = string_arg(&query, &body_json, "id");
                let mut assets = library.assets()?;
                let Some(asset) = assets.iter_mut().find(|asset| asset.id == id) else {
                    anyhow::bail!("asset not found");
                };
                if let Some(name) = body_json.get("name").and_then(Value::as_str) {
                    asset.name = name.to_string();
                }
                if let Some(rating) = body_json
                    .get("rating")
                    .or_else(|| body_json.get("star"))
                    .and_then(Value::as_u64)
                {
                    asset.rating = rating.min(5) as u8;
                }
                if let Some(notes) = body_json
                    .get("notes")
                    .or_else(|| body_json.get("annotation"))
                    .and_then(Value::as_str)
                {
                    asset.notes = notes.to_string();
                }
                if let Some(trashed) = body_json
                    .get("trashed")
                    .or_else(|| body_json.get("isDeleted"))
                    .and_then(Value::as_bool)
                {
                    asset.trashed = trashed;
                }
                if let Some(tags) = body_json.get("tags").and_then(Value::as_array) {
                    asset.tags = tags
                        .iter()
                        .filter_map(Value::as_str)
                        .map(str::to_string)
                        .collect();
                }
                if let Some(folders) = body_json.get("folders").and_then(Value::as_array) {
                    asset.folders = folders
                        .iter()
                        .filter_map(Value::as_str)
                        .map(str::to_string)
                        .collect();
                }
                library.update_asset(asset)?;
                Ok(json!(asset))
            })
        }
        (Method::Get, "/api/v2/item/countAll") => with_library(root, |library| {
            Ok(json!({ "count": library.assets()?.iter().filter(|asset| !asset.trashed).count() }))
        }),
        (Method::Get, "/api/v2/folder/get")
        | (Method::Post, "/api/v2/folder/get")
        | (Method::Get, "/api/folder/list") => with_library(root, |library| {
            paginate(named_counts(library.assets()?, false), &query, &body_json)
        }),
        (Method::Get, "/api/v2/tag/get")
        | (Method::Post, "/api/v2/tag/get")
        | (Method::Get, "/api/tag/list") => with_library(root, |library| {
            paginate(named_counts(library.assets()?, true), &query, &body_json)
        }),
        (Method::Get, "/api/v2/smartFolder/get") | (Method::Post, "/api/v2/smartFolder/get") => {
            with_library(root, |library| {
                paginate(library.smart_folders()?, &query, &body_json)
            })
        }
        (Method::Post, "/api/v2/smartFolder/create") => with_library_mut(root, |library| {
            let name = body_json
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or("Smart folder")
                .to_string();
            let id = body_json
                .get("id")
                .and_then(Value::as_str)
                .map(str::to_string)
                .unwrap_or_else(|| uuid::Uuid::new_v4().simple().to_string());
            let rules = body_json
                .get("rules")
                .and_then(Value::as_array)
                .map(|rules| {
                    rules
                        .iter()
                        .filter_map(|rule| {
                            Some(SmartRule {
                                field: rule
                                    .get("field")
                                    .or_else(|| rule.get("property"))
                                    .and_then(Value::as_str)?
                                    .to_string(),
                                op: rule
                                    .get("op")
                                    .or_else(|| rule.get("method"))
                                    .and_then(Value::as_str)
                                    .unwrap_or("contains")
                                    .to_string(),
                                value: rule
                                    .get("value")
                                    .map(|value| match value {
                                        Value::String(text) => text.clone(),
                                        other => other.to_string(),
                                    })
                                    .unwrap_or_default(),
                            })
                        })
                        .collect::<Vec<_>>()
                })
                .unwrap_or_default();
            if rules.is_empty() {
                anyhow::bail!("smart folder requires at least one rule");
            }
            let folder = SmartFolder {
                id,
                name,
                match_any: body_json
                    .get("matchAny")
                    .or_else(|| body_json.get("match_any"))
                    .and_then(Value::as_bool)
                    .unwrap_or(false),
                rules,
            };
            library.save_smart_folder(&folder)?;
            Ok(json!(folder))
        }),
        (Method::Get, "/api/v2/smartFolder/getItems")
        | (Method::Post, "/api/v2/smartFolder/getItems") => with_library(root, |library| {
            let id = string_arg(&query, &body_json, "id");
            let folder = library
                .smart_folders()?
                .into_iter()
                .find(|folder| folder.id == id)
                .ok_or_else(|| anyhow::anyhow!("smart folder not found"))?;
            let assets = library.assets()?;
            let duplicates = duplicate_hashes(&assets);
            let matching = assets
                .into_iter()
                .filter(|asset| !asset.trashed && folder.matches(asset, &duplicates))
                .collect::<Vec<_>>();
            paginate(matching, &query, &body_json)
        }),
        (Method::Get, "/api/v2/smartFolder/getRules") => Ok(json!({
            "fields": ["name","extension","kind","mime","rating","tag","folder","notes","url","width","height","size","trashed","duplicate","createdWithinDays","modified_within_days"],
            "operators": ["equals","not_equals","contains","not_contains","starts_with","ends_with","gt","gte","lt","lte","empty","not_empty"]
        })),
        (Method::Get, "/api/v2/aiSearch/isInstalled")
        | (Method::Get, "/api/v2/aiSearch/isReady") => Ok(
            json!({ "installed": false, "ready": false, "implementation": "not yet implemented" }),
        ),
        (Method::Get, "/api/v2/item/thumbnail") | (Method::Get, "/api/item/thumbnail") => {
            let id = string_arg(&query, &body_json, "id");
            match read_thumbnail(root, &id) {
                Ok((bytes, content_type)) => {
                    return Response::from_data(bytes).with_header(
                        tiny_http::Header::from_bytes(
                            &b"Content-Type"[..],
                            content_type.as_bytes(),
                        )
                        .unwrap(),
                    );
                }
                Err(error) => Err(error),
            }
        }
        _ => Err(anyhow::anyhow!("unknown endpoint {method} {path}")),
    };

    match result {
        Ok(value) => json_response(
            StatusCode(200),
            json!({ "status": "success", "data": value }),
        ),
        Err(error) => json_response(
            StatusCode(400),
            json!({ "status": "error", "message": format!("{error:#}") }),
        ),
    }
}

fn with_library<T>(
    root: &PathBuf,
    f: impl FnOnce(&Library) -> anyhow::Result<T>,
) -> anyhow::Result<T> {
    let library = Library::open(root.clone())?;
    f(&library)
}

fn with_library_mut<T>(
    root: &PathBuf,
    f: impl FnOnce(&mut Library) -> anyhow::Result<T>,
) -> anyhow::Result<T> {
    let mut library = Library::open(root.clone())?;
    f(&mut library)
}

fn paginate<T: serde::Serialize>(
    items: Vec<T>,
    query: &BTreeMap<String, String>,
    body: &Value,
) -> anyhow::Result<Value> {
    let total = items.len();
    let offset = integer_arg(query, body, "offset", 0).max(0) as usize;
    let limit = integer_arg(query, body, "limit", 50).clamp(1, 1000) as usize;
    let data: Vec<T> = items.into_iter().skip(offset).take(limit).collect();
    Ok(json!({ "data": data, "total": total, "offset": offset, "limit": limit }))
}

fn named_counts(assets: Vec<Asset>, tags: bool) -> Vec<Value> {
    let mut counts = BTreeMap::new();
    for asset in assets.into_iter().filter(|asset| !asset.trashed) {
        let values = if tags { asset.tags } else { asset.folders };
        for value in values {
            *counts.entry(value).or_insert(0usize) += 1;
        }
    }
    counts
        .into_iter()
        .map(|(name, count)| json!({ "name": name, "count": count }))
        .collect()
}

fn read_thumbnail(root: &PathBuf, id: &str) -> anyhow::Result<(Vec<u8>, String)> {
    let library = Library::open(root.clone())?;
    let asset = library
        .assets()?
        .into_iter()
        .find(|asset| asset.id == id)
        .ok_or_else(|| anyhow::anyhow!("asset not found"))?;
    let path = asset.thumbnail_path.clone().unwrap_or(asset.managed_path);
    let bytes = std::fs::read(&path)?;
    let content_type = mime_guess::from_path(path)
        .first_or_octet_stream()
        .essence_str()
        .to_string();
    Ok((bytes, content_type))
}

fn library_history_path() -> PathBuf {
    dirs::data_local_dir()
        .unwrap_or_else(|| dirs::home_dir().unwrap_or_else(|| PathBuf::from(".")))
        .join("aerie")
        .join("library-history.json")
}

fn library_history() -> Vec<String> {
    std::fs::read(library_history_path())
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

fn remember_library_path(path: &std::path::Path) {
    let mut history = library_history();
    let value = path.display().to_string();
    history.retain(|entry| entry != &value);
    history.insert(0, value);
    history.truncate(12);
    if let Some(parent) = library_history_path().parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if let Ok(json) = serde_json::to_vec_pretty(&history) {
        let _ = std::fs::write(library_history_path(), json);
    }
}

fn duplicate_hashes(assets: &[Asset]) -> std::collections::HashSet<String> {
    let mut counts = std::collections::HashMap::new();
    for asset in assets.iter().filter(|asset| !asset.trashed) {
        *counts.entry(asset.sha256.clone()).or_insert(0usize) += 1;
    }
    counts
        .into_iter()
        .filter(|(_, count)| *count > 1)
        .map(|(hash, _)| hash)
        .collect()
}

fn parse_query(url: &str) -> BTreeMap<String, String> {
    let mut result = BTreeMap::new();
    if let Some((_, query)) = url.split_once('?') {
        for pair in query.split('&') {
            if let Some((key, value)) = pair.split_once('=') {
                result.insert(percent_decode(key), percent_decode(value));
            }
        }
    }
    result
}

fn percent_decode(value: &str) -> String {
    let mut output = Vec::new();
    let bytes = value.as_bytes();
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' && index + 2 < bytes.len() {
            if let Ok(hex) = u8::from_str_radix(&value[index + 1..index + 3], 16) {
                output.push(hex);
                index += 3;
                continue;
            }
        }
        output.push(if bytes[index] == b'+' {
            b' '
        } else {
            bytes[index]
        });
        index += 1;
    }
    String::from_utf8_lossy(&output).to_string()
}

fn string_arg(query: &BTreeMap<String, String>, body: &Value, key: &str) -> String {
    body.get(key)
        .and_then(Value::as_str)
        .map(str::to_string)
        .or_else(|| query.get(key).cloned())
        .unwrap_or_default()
}

fn integer_arg(query: &BTreeMap<String, String>, body: &Value, key: &str, default: i64) -> i64 {
    body.get(key)
        .and_then(Value::as_i64)
        .or_else(|| query.get(key).and_then(|value| value.parse().ok()))
        .unwrap_or(default)
}

fn json_response(status: StatusCode, value: Value) -> Response<std::io::Cursor<Vec<u8>>> {
    let bytes = serde_json::to_vec_pretty(&value).unwrap_or_else(|_| b"{}".to_vec());
    Response::from_data(bytes)
        .with_status_code(status)
        .with_header(
            tiny_http::Header::from_bytes(&b"Content-Type"[..], &b"application/json"[..]).unwrap(),
        )
}
