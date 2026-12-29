use crate::api_schemas::validate_payload_schema;
use crate::library::{Library, read_json_with_quarantine, write_json_atomic};
use crate::model::{Asset, SmartCondition, SmartFolder, SmartRule, sort_assets_by_order_direction};
use crate::neural::{
    active_neural_model_id, neural_cache_ready, neural_download_consent,
    neural_image_embedding_bytes, neural_text_embedding, neural_uses_mock,
};
use crate::plugins::{manifest_declares_thumbnail_hook, policy_for_directory};
use crate::security::{
    ApiRateLimiter, ApiScope, ApiSecurityConfig, load_or_create, save as save_security,
};
use anyhow::Context as _;
use serde_json::{Value, json};
use std::collections::hash_map::DefaultHasher;
use std::collections::{BTreeMap, HashMap};
use std::hash::{Hash, Hasher};
use std::io::{ErrorKind, Read, Write};
use std::net::TcpListener;
use std::path::PathBuf;
use std::str::FromStr;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, RwLock};
use std::sync::{Mutex, OnceLock};
use std::thread;
use std::time::{Duration, Instant};
use tiny_http::{HTTPVersion, Header, Method, Response, StatusCode};

static API_SECURITY_STATE: OnceLock<Arc<RwLock<ApiSecurityConfig>>> = OnceLock::new();
static FOLDER_UNLOCK_SESSIONS: OnceLock<Mutex<HashMap<String, HashMap<String, Instant>>>> =
    OnceLock::new();
const FOLDER_UNLOCK_TTL: Duration = Duration::from_secs(30 * 60);

fn folder_unlock_store() -> &'static Mutex<HashMap<String, HashMap<String, Instant>>> {
    FOLDER_UNLOCK_SESSIONS.get_or_init(|| Mutex::new(HashMap::new()))
}

fn prune_folder_unlock_sessions(store: &mut HashMap<String, HashMap<String, Instant>>) {
    store.retain(|_, folders| {
        folders.retain(|_, unlocked_at| unlocked_at.elapsed() <= FOLDER_UNLOCK_TTL);
        !folders.is_empty()
    });
}

fn mark_folder_unlocked(session: &str, folder: &str) {
    if session.is_empty() {
        return;
    }
    if let Ok(mut store) = folder_unlock_store().lock() {
        prune_folder_unlock_sessions(&mut store);
        store
            .entry(session.to_string())
            .or_default()
            .insert(folder.to_string(), Instant::now());
    }
}

fn session_has_unlocked(session: &str, folder: &str) -> bool {
    if session.is_empty() {
        return false;
    }
    let Ok(mut store) = folder_unlock_store().lock() else {
        return false;
    };
    prune_folder_unlock_sessions(&mut store);
    store
        .get(session)
        .is_some_and(|folders| folders.contains_key(folder))
}

fn clear_folder_unlock_sessions() {
    if let Ok(mut store) = folder_unlock_store().lock() {
        store.clear();
    }
}

fn locked_folder_roots(library: &Library) -> anyhow::Result<Vec<String>> {
    let mut roots = library
        .folder_entries()?
        .into_iter()
        .filter(|entry| entry.password.is_some())
        .map(|entry| entry.name)
        .collect::<Vec<_>>();
    roots.sort();
    roots.dedup();
    Ok(roots)
}

fn folder_is_within(folder: &str, root: &str) -> bool {
    folder == root || folder.starts_with(&format!("{root}/"))
}

fn asset_is_locked_for_session(asset: &Asset, locked_roots: &[String], session: &str) -> bool {
    locked_roots.iter().any(|root| {
        !session_has_unlocked(session, root)
            && asset
                .folders
                .iter()
                .any(|folder| folder_is_within(folder, root))
    })
}

fn filter_locked_assets_for_session(
    library: &Library,
    assets: &mut Vec<Asset>,
    session: &str,
) -> anyhow::Result<()> {
    let roots = locked_folder_roots(library)?;
    if roots.is_empty() {
        return Ok(());
    }
    assets.retain(|asset| !asset_is_locked_for_session(asset, &roots, session));
    Ok(())
}

fn asset_accessible_for_session(
    library: &Library,
    id: &str,
    session: &str,
) -> anyhow::Result<bool> {
    let Some(asset) = library.assets()?.into_iter().find(|asset| asset.id == id) else {
        return Ok(false);
    };
    let roots = locked_folder_roots(library)?;
    Ok(!asset_is_locked_for_session(&asset, &roots, session))
}

fn ensure_asset_accessible_for_session(
    library: &Library,
    id: &str,
    session: &str,
) -> anyhow::Result<()> {
    if asset_accessible_for_session(library, id, session)? {
        Ok(())
    } else {
        anyhow::bail!("asset not found or locked")
    }
}

fn ensure_comment_accessible_for_session(
    library: &Library,
    comment_id: &str,
    session: &str,
) -> anyhow::Result<()> {
    let asset_id = library
        .comment_asset_id(comment_id)?
        .ok_or_else(|| anyhow::anyhow!("comment not found"))?;
    ensure_asset_accessible_for_session(library, &asset_id, session)
}

pub fn set_local_api_enabled(enabled: bool) -> bool {
    let Some(state) = API_SECURITY_STATE.get() else {
        return false;
    };
    let Ok(mut config) = state.write() else {
        return false;
    };
    config.enabled = enabled;
    save_security(&config).is_ok()
}

pub fn pairing_code() -> Option<String> {
    API_SECURITY_STATE
        .get()
        .and_then(|state| state.read().ok().map(|config| config.pairing_code.clone()))
}

pub fn local_api_enabled() -> bool {
    API_SECURITY_STATE
        .get()
        .and_then(|state| state.read().ok().map(|config| config.enabled))
        .unwrap_or(false)
}

pub fn start(root: Arc<RwLock<PathBuf>>) -> Option<u16> {
    let security = Arc::new(RwLock::new(load_or_create()));
    let _ = API_SECURITY_STATE.set(security.clone());
    let rate_limits = Arc::new(Mutex::new(ApiRateLimiter::default()));
    for port in [41595_u16, 41695, 41795] {
        if let Ok(listener) = TcpListener::bind(("127.0.0.1", port)) {
            let security = security.clone();
            let rate_limits = rate_limits.clone();
            thread::spawn(move || serve(listener, root, port, security, rate_limits));
            return Some(port);
        }
    }
    None
}

struct ActiveRequestGuard(Arc<AtomicUsize>);

impl Drop for ActiveRequestGuard {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

const MAX_ACTIVE_REQUESTS: usize = 24;
const MAX_HEADER_BYTES: usize = 16 * 1024;
const MAX_HEADER_COUNT: usize = 128;
const MAX_TARGET_BYTES: usize = 4096;
const MAX_HTTP_BODY_BYTES: usize = 32 * 1024 * 1024 + 1024 * 1024;
const REQUEST_IO_DEADLINE: Duration = Duration::from_secs(10);
const SOCKET_IO_TIMEOUT: Duration = Duration::from_secs(2);

struct ParsedHttpRequest {
    method: Method,
    url: String,
    version: HTTPVersion,
    headers: Vec<Header>,
    body: Vec<u8>,
}

#[derive(Debug)]
struct HttpRequestFailure {
    status: u16,
    message: &'static str,
}

impl HttpRequestFailure {
    fn new(status: u16, message: &'static str) -> Self {
        Self { status, message }
    }
}

enum HttpReadOutcome {
    Request(ParsedHttpRequest),
    Closed,
}

fn timeout_failure() -> HttpRequestFailure {
    HttpRequestFailure::new(408, "request timed out")
}

fn io_error(error: std::io::Error) -> HttpRequestFailure {
    if matches!(
        error.kind(),
        ErrorKind::WouldBlock | ErrorKind::TimedOut | ErrorKind::Interrupted
    ) {
        timeout_failure()
    } else {
        HttpRequestFailure::new(400, "request could not be read")
    }
}

fn check_deadline(started: Instant) -> Result<(), HttpRequestFailure> {
    if started.elapsed() > REQUEST_IO_DEADLINE {
        Err(timeout_failure())
    } else {
        Ok(())
    }
}

fn read_header_block<R: Read>(
    reader: &mut R,
    started: Instant,
) -> Result<Vec<u8>, HttpRequestFailure> {
    let mut bytes = Vec::with_capacity(1024);
    let mut byte = [0_u8; 1];
    loop {
        check_deadline(started)?;
        if bytes.len() >= MAX_HEADER_BYTES {
            return Err(HttpRequestFailure::new(
                431,
                "request headers are too large",
            ));
        }
        let count = reader.read(&mut byte).map_err(io_error)?;
        if count == 0 {
            if bytes.is_empty() {
                return Ok(bytes);
            }
            return Err(HttpRequestFailure::new(400, "incomplete request headers"));
        }
        bytes.push(byte[0]);
        if bytes.ends_with(b"\r\n\r\n") {
            return Ok(bytes);
        }
    }
}

fn read_exact_body<R: Read>(
    reader: &mut R,
    length: usize,
    started: Instant,
) -> Result<Vec<u8>, HttpRequestFailure> {
    if length > MAX_HTTP_BODY_BYTES {
        return Err(HttpRequestFailure::new(413, "request body is too large"));
    }
    let mut body = Vec::with_capacity(length.min(1024 * 1024));
    let mut chunk = [0_u8; 16 * 1024];
    while body.len() < length {
        check_deadline(started)?;
        let wanted = (length - body.len()).min(chunk.len());
        let count = reader.read(&mut chunk[..wanted]).map_err(io_error)?;
        if count == 0 {
            return Err(HttpRequestFailure::new(400, "incomplete request body"));
        }
        body.extend_from_slice(&chunk[..count]);
    }
    Ok(body)
}

fn parse_http_request_head(
    head: &[u8],
) -> Result<(Method, String, HTTPVersion, Vec<Header>), HttpRequestFailure> {
    let text = std::str::from_utf8(head)
        .map_err(|_| HttpRequestFailure::new(400, "request head must be valid ASCII/UTF-8"))?;
    let text = text
        .strip_suffix("\r\n\r\n")
        .ok_or(HttpRequestFailure::new(400, "malformed request terminator"))?;
    let mut lines = text.split("\r\n");
    let request_line = lines
        .next()
        .ok_or(HttpRequestFailure::new(400, "missing request line"))?;
    let mut parts = request_line.split(' ');
    let method_text = parts.next().unwrap_or_default();
    let target = parts.next().unwrap_or_default();
    let version_text = parts.next().unwrap_or_default();
    if parts.next().is_some()
        || target.is_empty()
        || target.len() > MAX_TARGET_BYTES
        || !target.starts_with('/')
    {
        return Err(HttpRequestFailure::new(400, "malformed request line"));
    }
    let method = Method::from_str(method_text)
        .map_err(|_| HttpRequestFailure::new(400, "unsupported or malformed method"))?;
    let version = match version_text {
        "HTTP/1.1" => HTTPVersion(1, 1),
        "HTTP/1.0" => HTTPVersion(1, 0),
        _ => return Err(HttpRequestFailure::new(505, "unsupported HTTP version")),
    };
    let mut headers = Vec::new();
    for line in lines {
        if line.is_empty() {
            continue;
        }
        if headers.len() >= MAX_HEADER_COUNT {
            return Err(HttpRequestFailure::new(431, "too many request headers"));
        }
        let (name, value) = line
            .split_once(':')
            .ok_or(HttpRequestFailure::new(400, "malformed request header"))?;
        if name.is_empty() || name.bytes().any(|byte| byte <= 32 || byte >= 127) {
            return Err(HttpRequestFailure::new(
                400,
                "malformed request header name",
            ));
        }
        let header = Header::from_bytes(name.as_bytes(), value.trim().as_bytes())
            .map_err(|_| HttpRequestFailure::new(400, "malformed request header value"))?;
        headers.push(header);
    }
    for unique in [
        "Host",
        "Content-Length",
        "Transfer-Encoding",
        "Authorization",
        "X-Aerie-Token",
    ] {
        if headers
            .iter()
            .filter(|header| header.field.equiv(unique))
            .count()
            > 1
        {
            return Err(HttpRequestFailure::new(
                400,
                "duplicate sensitive request header",
            ));
        }
    }
    Ok((method, target.to_string(), version, headers))
}

fn read_http_request(
    stream: &mut std::net::TcpStream,
) -> Result<HttpReadOutcome, HttpRequestFailure> {
    let started = Instant::now();
    let mut reader = stream
        .try_clone()
        .map_err(|_| HttpRequestFailure::new(400, "request connection could not be cloned"))?;
    let head = read_header_block(&mut reader, started)?;
    if head.is_empty() {
        return Ok(HttpReadOutcome::Closed);
    }
    let (method, url, version, headers) = parse_http_request_head(&head)?;
    fn header_value(headers: &[Header], name: &'static str) -> Option<String> {
        headers
            .iter()
            .find(|header| header.field.equiv(name))
            .map(|header| header.value.as_str().to_string())
    }
    if let Some(encoding) = header_value(&headers, "Content-Encoding") {
        if !encoding.eq_ignore_ascii_case("identity") {
            return Err(HttpRequestFailure::new(
                415,
                "compressed request bodies are not supported",
            ));
        }
    }
    if headers
        .iter()
        .any(|header| header.field.equiv("Transfer-Encoding"))
    {
        return Err(HttpRequestFailure::new(
            501,
            "chunked request bodies are not supported by the local API",
        ));
    }
    if let Some(expect) = header_value(&headers, "Expect") {
        if !expect.eq_ignore_ascii_case("100-continue") {
            return Err(HttpRequestFailure::new(
                417,
                "unsupported request expectation",
            ));
        }
        stream
            .write_all(b"HTTP/1.1 100 Continue\r\n\r\n")
            .map_err(io_error)?;
    }
    let content_length = header_value(&headers, "Content-Length")
        .map(|value| {
            value
                .parse::<usize>()
                .map_err(|_| HttpRequestFailure::new(400, "invalid content length"))
        })
        .transpose()?
        .unwrap_or(0);
    let body = read_exact_body(&mut reader, content_length, started)?;
    check_deadline(started)?;
    Ok(HttpReadOutcome::Request(ParsedHttpRequest {
        method,
        url,
        version,
        headers,
        body,
    }))
}

fn write_response(
    stream: &mut std::net::TcpStream,
    response: Response<std::io::Cursor<Vec<u8>>>,
    version: HTTPVersion,
    request_headers: &[Header],
    head_only: bool,
) {
    let _ = response.raw_print(&mut *stream, version, request_headers, head_only, None);
    let _ = stream.flush();
}

fn write_simple_error(stream: &mut std::net::TcpStream, status: u16, message: &str) {
    write_response(
        stream,
        security_error(status, message),
        HTTPVersion(1, 1),
        &[],
        false,
    );
}

fn serve(
    listener: TcpListener,
    root: Arc<RwLock<PathBuf>>,
    port: u16,
    security: Arc<RwLock<ApiSecurityConfig>>,
    rate_limits: Arc<Mutex<ApiRateLimiter>>,
) {
    let active_requests = Arc::new(AtomicUsize::new(0));
    for stream in listener.incoming() {
        let mut stream = match stream {
            Ok(stream) => stream,
            Err(_) => continue,
        };
        let active = active_requests.fetch_add(1, Ordering::SeqCst) + 1;
        if active > MAX_ACTIVE_REQUESTS {
            active_requests.fetch_sub(1, Ordering::SeqCst);
            write_simple_error(
                &mut stream,
                429,
                "local API request queue is full; retry after current work finishes",
            );
            continue;
        }
        let root = root.clone();
        let security = security.clone();
        let rate_limits = rate_limits.clone();
        let active_requests = active_requests.clone();
        thread::spawn(move || {
            let _active_guard = ActiveRequestGuard(active_requests);
            let _ = stream.set_read_timeout(Some(SOCKET_IO_TIMEOUT));
            let _ = stream.set_write_timeout(Some(SOCKET_IO_TIMEOUT));
            let _ = stream.set_nodelay(true);
            let parsed = match read_http_request(&mut stream) {
                Ok(HttpReadOutcome::Request(request)) => request,
                Ok(HttpReadOutcome::Closed) => return,
                Err(error) => {
                    write_simple_error(&mut stream, error.status, error.message);
                    return;
                }
            };
            let browser_origin = parsed
                .headers
                .iter()
                .find(|header| header.field.equiv("Origin"))
                .map(|header| header.value.as_str().to_string())
                .filter(|origin| allowed_browser_origin(origin, port));
            let head_only = parsed.method == Method::Head;
            let version = HTTPVersion(parsed.version.0, parsed.version.1);
            let request_headers = parsed.headers.clone();
            let mut response = handle(parsed, &root, port, &security, &rate_limits);
            if let Some(origin) = browser_origin {
                if let Ok(header) =
                    Header::from_bytes(&b"Access-Control-Allow-Origin"[..], origin.as_bytes())
                {
                    response.add_header(header);
                }
                if let Ok(header) = Header::from_bytes(
                    &b"Access-Control-Allow-Headers"[..],
                    &b"authorization,content-type"[..],
                ) {
                    response.add_header(header);
                }
                if let Ok(header) = Header::from_bytes(
                    &b"Access-Control-Allow-Methods"[..],
                    &b"GET,POST,OPTIONS"[..],
                ) {
                    response.add_header(header);
                }
                if let Ok(header) = Header::from_bytes(&b"Vary"[..], &b"Origin"[..]) {
                    response.add_header(header);
                }
            }
            write_response(&mut stream, response, version, &request_headers, head_only);
        });
    }
}

fn is_extension_origin(origin: &str) -> bool {
    origin.starts_with("chrome-extension://") || origin.starts_with("moz-extension://")
}

fn valid_plugin_host_label(label: &str) -> bool {
    !label.is_empty()
        && label.len() <= 63
        && label
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
        && label
            .bytes()
            .next()
            .is_some_and(|byte| byte.is_ascii_alphanumeric())
        && label
            .bytes()
            .last()
            .is_some_and(|byte| byte.is_ascii_alphanumeric())
}

fn plugin_subdomain_label(host: &str, port: u16) -> Option<String> {
    let suffix = format!(".localhost:{port}");
    let label = host.strip_suffix(&suffix)?;
    valid_plugin_host_label(label).then(|| label.to_string())
}

fn localhost_subdomain_origin(origin: &str, port: u16) -> bool {
    origin
        .strip_prefix("http://")
        .and_then(|host| plugin_subdomain_label(host, port))
        .is_some()
}

fn allowed_browser_origin(origin: &str, port: u16) -> bool {
    is_extension_origin(origin)
        || origin == format!("http://127.0.0.1:{port}")
        || origin == format!("http://localhost:{port}")
        || localhost_subdomain_origin(origin, port)
}

fn valid_host_header(host: &str, port: u16) -> bool {
    host == format!("127.0.0.1:{port}")
        || host == format!("localhost:{port}")
        || plugin_subdomain_label(host, port).is_some()
}

fn plugin_host_label(directory_name: &str) -> String {
    use sha2::Digest as _;
    let mut slug = directory_name
        .bytes()
        .map(|byte| {
            if byte.is_ascii_alphanumeric() {
                byte.to_ascii_lowercase() as char
            } else {
                '-'
            }
        })
        .collect::<String>()
        .split('-')
        .filter(|part| !part.is_empty())
        .take(3)
        .collect::<Vec<_>>()
        .join("-");
    if slug.is_empty() {
        slug = "plugin".into();
    }
    slug.truncate(24);
    let digest = sha2::Sha256::digest(directory_name.as_bytes());
    format!("p{}-{}", slug.trim_matches('-'), hex::encode(&digest[..4]))
}

fn enabled_plugin_host_label(label: &str) -> bool {
    std::fs::read_dir(plugins_root())
        .ok()
        .into_iter()
        .flat_map(|entries| entries.filter_map(std::result::Result::ok))
        .any(|entry| {
            let directory = entry.path();
            directory.is_dir()
                && plugin_host_label(&entry.file_name().to_string_lossy()) == label
                && policy_for_directory(&directory).enabled
        })
}

fn plugin_session_token(security: &Arc<RwLock<ApiSecurityConfig>>, label: &str) -> Option<String> {
    if let Some(token) = security
        .read()
        .ok()
        .and_then(|config| config.plugin_tokens.get(label).cloned())
    {
        return Some(token);
    }
    let mut config = security.write().ok()?;
    let was_present = config.plugin_tokens.contains_key(label);
    let token = config.plugin_token(label);
    if !was_present && save_security(&config).is_err() {
        config.plugin_tokens.remove(label);
        return None;
    }
    Some(token)
}

fn authorize_folder_update(
    entries: &[crate::model::FolderEntry],
    target_name: &str,
    body: &Value,
    scope: ApiScope,
    session: &str,
) -> anyhow::Result<()> {
    let password_requested = body.get("password").is_some();
    let remove_requested = body
        .get("removePassword")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let tips_requested = body.get("passwordTips").is_some();
    let security_change = password_requested || remove_requested || tips_requested;
    let metadata_change = [
        "newName",
        "rename",
        "tags",
        "coverId",
        "orderBy",
        "sortIncrease",
    ]
    .iter()
    .any(|key| body.get(*key).is_some());
    let lock_root = crate::folder_security::resolve_lock_root(entries, target_name);
    if security_change {
        if scope < ApiScope::Admin {
            anyhow::bail!("folder password changes require a master admin token");
        }
        if password_requested && remove_requested {
            anyhow::bail!("password and removePassword cannot be combined");
        }
        if let Some(password) = body.get("password") {
            if password.as_str().is_none_or(|value| value.is_empty()) {
                anyhow::bail!(
                    "empty password cannot clear a folder lock; use removePassword with currentPassword"
                );
            }
        }
        if let Some(lock_root) = lock_root.as_deref() {
            let current_password = body
                .get("currentPassword")
                .and_then(Value::as_str)
                .unwrap_or_default();
            if current_password.is_empty() {
                anyhow::bail!(
                    "currentPassword is required to change or remove an existing folder lock"
                );
            }
            let expected = entries
                .iter()
                .find(|entry| entry.name == lock_root)
                .and_then(|entry| entry.password.as_deref())
                .ok_or_else(|| anyhow::anyhow!("folder lock is unavailable"))?;
            if !crate::folder_security::verify_password(expected, current_password) {
                anyhow::bail!("current password is incorrect");
            }
        } else if remove_requested {
            anyhow::bail!("folder is not locked");
        }
    }
    if metadata_change
        && let Some(lock_root) = lock_root.as_deref()
        && !session_has_unlocked(session, lock_root)
    {
        anyhow::bail!("locked folder must be unlocked before it can be modified");
    }
    Ok(())
}

fn security_error(status: u16, message: &str) -> Response<std::io::Cursor<Vec<u8>>> {
    json_response(
        StatusCode(status),
        json!({ "status": "error", "message": message }),
    )
}

fn required_scope(method: &Method, path: &str) -> ApiScope {
    if *method == Method::Get {
        return ApiScope::Read;
    }
    if path == "/mcp" {
        return ApiScope::Read;
    }
    let admin_posts = [
        "/api/v2/item/add",
        "/api/item/add",
        "/api/item/addFromPath",
        "/api/item/addFromPaths",
        "/api/item/moveToTrash",
        "/api/v2/plugin/open-path",
        "/api/v2/item/replaceFile",
        "/api/item/replaceFile",
        "/api/v2/item/setCustomThumbnail",
        "/api/item/setCustomThumbnail",
        "/api/v2/library/switch",
        "/api/library/switch",
        "/api/folder/unlock",
        "/api/v2/folder/unlock",
    ];
    if admin_posts.contains(&path) {
        return ApiScope::Admin;
    }
    let read_only_posts = [
        "/api/v2/item/get",
        "/api/v2/item/query",
        "/api/item/query",
        "/api/v2/folder/get",
        "/api/v2/tag/get",
        "/api/v2/smartFolder/get",
        "/api/smartFolder/get",
        "/api/v2/smartFolder/getItems",
        "/api/smartFolder/getItems",
        "/api/v2/smartFolder/getRules",
        "/api/smartFolder/getRules",
        "/api/v2/library/icon",
        "/api/library/icon",
        "/api/v2/item/editState",
        "/api/v2/aiSearch/searchByText",
        "/api/search/text",
        "/api/v2/aiSearch/searchByItemId",
        "/api/search/id",
        "/api/v2/aiSearch/searchByBase64",
        "/api/search/image",
    ];
    if read_only_posts.contains(&path) {
        ApiScope::Read
    } else {
        ApiScope::Mutate
    }
}

fn mcp_tool_required_scope(body: &Value) -> Option<ApiScope> {
    if body.get("method").and_then(Value::as_str) != Some("tools/call") {
        return None;
    }
    let name = body
        .get("params")
        .and_then(|params| params.get("name"))
        .and_then(Value::as_str)?;
    match name {
        // Local filesystem import/replace stays restricted to the admin/master
        // token even when called through the MCP compatibility endpoint.
        "aerie_import_paths" | "aerie_replace_file" => Some(ApiScope::Admin),
        "aerie_update_asset" => Some(ApiScope::Mutate),
        _ => None,
    }
}

#[cfg(test)]
fn mcp_mutation_tool(body: &Value) -> bool {
    mcp_tool_required_scope(body).is_some_and(|scope| scope >= ApiScope::Mutate)
}

fn handle(
    request: ParsedHttpRequest,
    shared_root: &Arc<RwLock<PathBuf>>,
    port: u16,
    security: &Arc<RwLock<ApiSecurityConfig>>,
    rate_limits: &Arc<Mutex<ApiRateLimiter>>,
) -> Response<std::io::Cursor<Vec<u8>>> {
    let method = request.method.clone();
    let url = request.url;
    let headers = request.headers;
    let path = url.split('?').next().unwrap_or("/").to_string();
    let query = parse_query(&url);
    let host = headers
        .iter()
        .find(|header| header.field.equiv("Host"))
        .map(|header| header.value.as_str().to_string())
        .unwrap_or_default();
    if !valid_host_header(&host, port) {
        return security_error(403, "unsupported local API host");
    }
    let origin = headers
        .iter()
        .find(|header| header.field.equiv("Origin"))
        .map(|header| header.value.as_str().to_string());
    if origin
        .as_deref()
        .is_some_and(|origin| !allowed_browser_origin(origin, port))
    {
        return security_error(403, "browser origin is not allowed");
    }
    let plugin_static_path = path == "/plugin-host.js"
        || path == "/plugins"
        || path == "/plugins/"
        || path.starts_with("/plugins/");
    let localhost_host = host == format!("localhost:{port}");
    let plugin_host = plugin_subdomain_label(&host, port);
    let plugin_index_path = path == "/plugins" || path == "/plugins/";
    if localhost_host && !plugin_static_path && path != "/api/health" {
        return security_error(403, "API requests must use the 127.0.0.1 origin");
    }
    if plugin_host.is_some() && !plugin_static_path {
        return security_error(403, "plugin origins only serve static plugin pages");
    }
    if host == format!("127.0.0.1:{port}") && plugin_static_path {
        return security_error(403, "plugin pages are isolated on localhost plugin origins");
    }
    if localhost_host && path.starts_with("/plugins/") && !plugin_index_path {
        return security_error(403, "plugin pages require their isolated subdomain origin");
    }
    if method == Method::Options {
        return json_response(StatusCode(204), json!({}));
    }
    let content_type = headers
        .iter()
        .find(|header| header.field.equiv("Content-Type"))
        .map(|header| header.value.as_str().to_string())
        .unwrap_or_default();
    let content_length = headers
        .iter()
        .find(|header| header.field.equiv("Content-Length"))
        .and_then(|header| header.value.as_str().parse::<u64>().ok())
        .unwrap_or(0);
    let max_body_bytes = if content_type.starts_with("multipart/form-data")
        || path.contains("addFromBase64")
        || path.contains("batchSave")
    {
        32 * 1024 * 1024_u64
    } else {
        2 * 1024 * 1024_u64
    };
    if content_length > max_body_bytes {
        return security_error(413, "request body is too large");
    }
    let body_bytes = request.body;
    if body_bytes.len() as u64 > max_body_bytes {
        return security_error(413, "request body is too large");
    }
    let is_json_body = content_type
        .split(';')
        .next()
        .unwrap_or_default()
        .trim()
        .eq_ignore_ascii_case("application/json");
    let is_multipart_body = content_type
        .split(';')
        .next()
        .unwrap_or_default()
        .trim()
        .eq_ignore_ascii_case("multipart/form-data");
    if method == Method::Post && !body_bytes.is_empty() && !is_json_body && !is_multipart_body {
        return security_error(415, "unsupported request content type");
    }
    let multipart_image = extract_multipart_image(&body_bytes, &content_type);
    let body = String::from_utf8_lossy(&body_bytes).to_string();
    let body_json = if body.trim().is_empty() {
        json!({})
    } else if is_json_body {
        match serde_json::from_str::<Value>(&body) {
            Ok(value) if value.is_object() => value,
            Ok(_) => return security_error(400, "JSON body must be an object"),
            Err(_) => return security_error(400, "invalid JSON request body"),
        }
    } else {
        json!({})
    };

    if method == Method::Post
        && let Err(error) = validate_payload_schema(&path, &body_json)
    {
        return security_error(400, &format!("invalid request payload: {error}"));
    }

    if method == Method::Get && path == "/api/status" {
        return json_response(
            StatusCode(200),
            json!({
                "status": {
                    "pythonServer": { "healthy": true },
                    "apiServer": { "healthy": true, "hasErrors": false },
                    "sync": { "status": "ready" }
                }
            }),
        );
    }
    if method == Method::Get && path == "/api/health" {
        return json_response(StatusCode(200), json!({ "success": true }));
    }

    if method == Method::Get && path == "/api/v2/playground" {
        let html = r#"<!doctype html>
<html><head><meta charset="utf-8"><title>Aerie API Playground</title>
<style>body{font-family:system-ui,sans-serif;margin:32px;background:#f6f7f9;color:#20242b}main{max-width:920px;margin:auto;background:white;border:1px solid #e1e4ea;border-radius:14px;padding:24px;box-shadow:0 8px 30px #1d24330f}input,select,textarea,button{font:inherit}input,select,textarea{width:100%;box-sizing:border-box;border:1px solid #d5dae3;border-radius:8px;padding:9px;margin:5px 0 12px}button{background:#3975f5;color:white;border:0;border-radius:8px;padding:9px 16px}pre{background:#17191f;color:#d7e2ff;padding:16px;border-radius:10px;overflow:auto;min-height:160px}.grid{display:grid;grid-template-columns:150px 1fr;gap:12px}</style></head>
<body><main><h1>Aerie API Playground</h1><p>Exercise the local Eagle-inspired HTTP API against the running library.</p><div class="grid"><div><label>Method</label><select id="method"><option>GET</option><option>POST</option></select></div><div><label>Path</label><input id="path" value="/api/v2/app/info"></div></div><label>JSON body</label><textarea id="body" rows="7">{}</textarea><button onclick="send()">Send request</button><h2>Response</h2><pre id="output">Ready.</pre><h2>Common routes</h2><pre>/api/v2/app/info
/api/v2/library/info
/api/v2/item/get?limit=20
/api/v2/item/query
/api/v2/folder/get
/api/v2/tag/get
/api/v2/smartFolder/get
/api/health</pre></main><script>
async function send(){const out=document.getElementById('output');out.textContent='Loading…';try{const method=document.getElementById('method').value;const init={method,headers:{'content-type':'application/json'}};if(method==='POST')init.body=document.getElementById('body').value;const response=await fetch(document.getElementById('path').value,init);const text=await response.text();try{out.textContent=JSON.stringify(JSON.parse(text),null,2)}catch{out.textContent=text}}catch(error){out.textContent=String(error)}}
</script></body></html>"#;
        return Response::from_data(html.as_bytes().to_vec()).with_header(
            tiny_http::Header::from_bytes(&b"Content-Type"[..], &b"text/html; charset=utf-8"[..])
                .unwrap(),
        );
    }

    if method == Method::Post && path == "/api/v2/auth/pair" {
        let Some(extension_origin) = origin
            .as_deref()
            .filter(|origin| is_extension_origin(origin))
        else {
            return security_error(403, "extension pairing requires a browser-extension origin");
        };
        let client = body_json
            .get("client")
            .and_then(Value::as_str)
            .unwrap_or("browser-extension");
        if client.len() > 80 || client.trim().is_empty() {
            return security_error(400, "invalid pairing client");
        }
        let pairing_code = body_json
            .get("pairingCode")
            .or_else(|| body_json.get("pairing_code"))
            .and_then(Value::as_str)
            .unwrap_or_default();
        let result = security.write().map_err(|_| true).and_then(|mut config| {
            if !config.pairing_code_matches(pairing_code) {
                return Err(false);
            }
            let token = config.pair_extension(extension_origin);
            let _ = save_security(&config);
            Ok(token)
        });
        return match result {
            Ok(token) => json_response(
                StatusCode(200),
                json!({
                    "status": "success",
                    "data": {
                        "token": token,
                        "scopes": ["read", "mutate"],
                        "tokenType": "extension",
                        "apiVersion": 2
                    }
                }),
            ),
            Err(false) => security_error(
                403,
                "extension pairing requires the current desktop pairing code",
            ),
            Err(true) => security_error(500, "security state is unavailable"),
        };
    }

    let public_static = method == Method::Get
        && (path == "/plugin-host.js"
            || path == "/plugins"
            || path == "/plugins/"
            || path.starts_with("/plugins/"));
    let mut granted_scope = None;
    let mut caller_session = String::new();
    if !public_static {
        let required = required_scope(&method, &path);
        let authorization = headers
            .iter()
            .find(|header| header.field.equiv("Authorization"))
            .map(|header| header.value.as_str().to_string())
            .unwrap_or_default();
        let bearer = authorization
            .split_once(char::is_whitespace)
            .filter(|(scheme, _)| scheme.eq_ignore_ascii_case("bearer"))
            .map(|(_, token)| token.trim().to_string());
        let direct = headers
            .iter()
            .find(|header| header.field.equiv("X-Aerie-Token"))
            .map(|header| header.value.as_str().to_string());
        let supplied = bearer.or(direct).unwrap_or_default();
        if supplied.is_empty() {
            return security_error(401, "local API bearer token is required");
        }
        let Ok(config) = security.read() else {
            return security_error(500, "security state is unavailable");
        };
        if !config.enabled {
            return security_error(403, "local API is disabled in security.json");
        }
        let paired_plugin = config
            .plugin_tokens
            .iter()
            .find(|(_, paired)| crate::security::token_matches(paired, &supplied));
        let paired_extension = config
            .extension_tokens
            .iter()
            .find(|(_, paired)| crate::security::token_matches(paired, &supplied));
        let granted = if let Some((label, _)) = paired_plugin {
            let expected_origin = format!("http://{label}.localhost:{port}");
            if origin
                .as_deref()
                .is_some_and(|origin| origin != expected_origin)
            {
                None
            } else {
                Some(ApiScope::Read)
            }
        } else if let Some((paired_origin, _)) = paired_extension {
            if origin
                .as_deref()
                .is_some_and(|origin| is_extension_origin(origin) && origin != paired_origin)
            {
                None
            } else {
                Some(ApiScope::Mutate)
            }
        } else {
            config.master_scope(&supplied).map(|scope| {
                if origin.as_deref().is_some_and(|origin| {
                    !is_extension_origin(origin) && allowed_browser_origin(origin, port)
                }) {
                    ApiScope::Read
                } else {
                    scope
                }
            })
        };
        let Some(granted) = granted else {
            return security_error(403, "local API token is invalid for this origin");
        };
        granted_scope = Some(granted);
        if granted < required {
            return security_error(403, "local API token does not authorize this operation");
        }
        let limit = if required >= ApiScope::Mutate {
            120
        } else {
            240
        };
        use sha2::Digest as _;
        let digest = sha2::Sha256::digest(supplied.as_bytes());
        caller_session = hex::encode(digest);
        let key = format!(
            "{}:{:x}",
            origin.as_deref().unwrap_or("local"),
            u64::from_be_bytes(digest[..8].try_into().unwrap_or_default())
        );
        let allowed = rate_limits
            .lock()
            .map(|mut limiter| limiter.allow(&key, limit))
            .unwrap_or(false);
        if !allowed {
            return security_error(429, "local API rate limit exceeded");
        }
    }

    let caller_scope = granted_scope.unwrap_or(ApiScope::Read);
    if method == Method::Post && path == "/mcp" {
        if mcp_tool_required_scope(&body_json)
            .is_some_and(|required| granted_scope.unwrap_or(ApiScope::Read) < required)
        {
            return security_error(403, "local API token does not authorize this MCP tool");
        }
        let root_path = shared_root
            .read()
            .map(|root| root.clone())
            .unwrap_or_else(|_| Library::default_root());
        return json_response(
            StatusCode(200),
            handle_mcp(&root_path, &body_json, &caller_session),
        );
    }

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
            clear_folder_unlock_sessions();
            let mut assets = library.assets()?;
            filter_locked_assets_for_session(&library, &mut assets, &caller_session)?;
            Ok(json!({
                "path": library.root,
                "format": "aerielib",
                "assetCount": assets.len(),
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

    if method == Method::Get && path == "/plugin-host.js" {
        if headers
            .iter()
            .find(|header| header.field.equiv("Sec-Fetch-Site"))
            .is_some_and(|header| header.value.as_str().eq_ignore_ascii_case("cross-site"))
        {
            return security_error(403, "plugin host scripts cannot be embedded cross-site");
        }
        let token = plugin_host
            .as_deref()
            .filter(|label| enabled_plugin_host_label(label))
            .and_then(|label| plugin_session_token(security, label))
            .unwrap_or_default();
        let script = plugin_host_javascript()
            .replace("__AERIE_READ_TOKEN__", &token)
            .replace("__AERIE_API_ORIGIN__", &format!("http://127.0.0.1:{port}"));
        let mut response = text_response(script, "application/javascript; charset=utf-8");
        for (name, value) in [
            ("Cross-Origin-Resource-Policy", "same-origin"),
            ("X-Content-Type-Options", "nosniff"),
            ("Cache-Control", "no-store"),
        ] {
            if let Ok(header) = Header::from_bytes(name.as_bytes(), value.as_bytes()) {
                response.add_header(header);
            }
        }
        return response;
    }
    if method == Method::Get && path == "/api/v2/plugins" {
        return json_response(
            StatusCode(200),
            json!({ "status": "success", "data": scan_plugins() }),
        );
    }
    if method == Method::Get && (path == "/plugins" || path == "/plugins/") {
        return with_plugin_index_security_headers(
            text_response(plugin_index_html(port), "text/html; charset=utf-8"),
            port,
        );
    }
    if method == Method::Get && path.starts_with("/plugins/") {
        if let Some(response) = serve_plugin_file(&path, port, plugin_host.as_deref()) {
            return response;
        }
        return text_response("Plugin file not found".into(), "text/plain; charset=utf-8")
            .with_status_code(StatusCode(404));
    }

    let root_path = shared_root
        .read()
        .map(|root| root.clone())
        .unwrap_or_else(|_| Library::default_root());
    let root = &root_path;

    if method == Method::Get
        && (path == "/api/v2/item/file" || path == "/api/item/file" || path == "/item")
    {
        let result = with_library(root, |library| {
            let id = string_arg(&query, &body_json, "id");
            let locked_roots = locked_folder_roots(library)?;
            let asset = library
                .assets()?
                .into_iter()
                .find(|asset| asset.id == id)
                .ok_or_else(|| anyhow::anyhow!("asset not found"))?;
            if asset_is_locked_for_session(&asset, &locked_roots, &caller_session) {
                anyhow::bail!("asset not found or locked");
            }
            let objects_root = library.root.join("objects").canonicalize()?;
            let file = asset.managed_path.canonicalize()?;
            if !file.starts_with(&objects_root) {
                anyhow::bail!("asset file is outside the managed object store");
            }
            let bytes = std::fs::read(&file)?;
            Ok((asset, bytes))
        });
        return match result {
            Ok((asset, bytes)) => {
                let content_type = if asset.mime.is_empty() {
                    mime_guess::from_path(&asset.managed_path)
                        .first_or_octet_stream()
                        .essence_str()
                        .to_string()
                } else {
                    asset.mime
                };
                Response::from_data(bytes).with_header(
                    tiny_http::Header::from_bytes(&b"Content-Type"[..], content_type.as_bytes())
                        .unwrap(),
                )
            }
            Err(error) => json_response(
                StatusCode(404),
                json!({ "status": "error", "message": format!("{error:#}") }),
            ),
        };
    }

    let result = match (method.clone(), path.as_str()) {
        (Method::Get, "/")
        | (Method::Get, "/api/v2/app/info")
        | (Method::Get, "/api/application/info") => Ok(json!({
            "name": "Aerie",
            "version": env!("CARGO_PKG_VERSION"),
            "api": "v2-compatible subset",
            "platform": std::env::consts::OS,
        })),
        (Method::Get, "/api/v2/library/history") | (Method::Get, "/api/library/history") => {
            Ok(json!(library_history()))
        }
        (Method::Get, "/api/v2/library/info") | (Method::Get, "/api/library/info") => {
            with_library(root, |library| {
                let mut assets = library.assets()?;
                filter_locked_assets_for_session(library, &mut assets, &caller_session)?;
                Ok(json!({
                    "path": library.root,
                    "format": "aerielib",
                    "assetCount": assets.len(),
                    "trashCount": assets.iter().filter(|asset| asset.trashed).count(),
                }))
            })
        }
        (Method::Get, "/api/v2/library/icon")
        | (Method::Post, "/api/v2/library/icon")
        | (Method::Get, "/api/library/icon")
        | (Method::Post, "/api/library/icon") => {
            let library_path = string_arg(&query, &body_json, "libraryPath");
            let path = match allowed_library_icon_path(root, &library_path) {
                Ok(path) => path,
                Err(error) => {
                    return json_response(
                        StatusCode(400),
                        json!({ "status": "error", "message": format!("{error:#}") }),
                    );
                }
            };
            match std::fs::read(&path) {
                Ok(bytes) => {
                    return Response::from_data(bytes).with_header(
                        tiny_http::Header::from_bytes(&b"Content-Type"[..], &b"image/png"[..])
                            .unwrap(),
                    );
                }
                Err(error) => Err(anyhow::anyhow!("library icon unavailable: {error}")),
            }
        }
        (Method::Get, "/api/v2/item/get")
        | (Method::Get, "/api/item/get")
        | (Method::Post, "/api/v2/item/get")
        | (Method::Get, "/api/item/list")
        | (Method::Get, "/api/item/info") => with_library(root, |library| {
            let mut assets = library.assets()?;
            filter_locked_assets_for_session(library, &mut assets, &caller_session)?;
            sort_assets_by_request(&mut assets, &query, &body_json, None, true);
            paginate(assets, &query, &body_json)
        }),
        (Method::Post, "/api/v2/item/query") | (Method::Post, "/api/item/query") => {
            with_library(root, |library| {
                let needle = string_arg(&query, &body_json, "query");
                let mut assets = library.assets()?;
                filter_locked_assets_for_session(library, &mut assets, &caller_session)?;
                if !needle.trim().is_empty() {
                    let expr = crate::search_query::parse_query(&needle);
                    let candidates = library.search_candidates(&expr)?;
                    let comments = library.comment_text_map()?;
                    let all_assets = assets.clone();
                    assets.retain(|asset| {
                        if candidates
                            .as_ref()
                            .is_some_and(|candidates| !candidates.contains(&asset.id))
                        {
                            return false;
                        }
                        crate::search_query::evaluate_query(
                            &expr,
                            asset,
                            &comments,
                            &|_, _| false,
                            &|asset, reference_id| {
                                all_assets
                                    .iter()
                                    .find(|candidate| candidate.id == reference_id)
                                    .is_some_and(|reference| {
                                        library.assets_are_similar(reference, asset)
                                    })
                            },
                        )
                    });
                }
                sort_assets_by_request(&mut assets, &query, &body_json, None, true);
                paginate(assets, &query, &body_json)
            })
        }
        (Method::Post, "/api/v2/item/add")
        | (Method::Post, "/api/item/add")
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
        (Method::Post, "/api/item/addFromURL") | (Method::Post, "/api/item/addFromURLs") => {
            with_library_mut(root, |library| {
                let mut urls = Vec::new();
                if let Some(url) = body_json.get("url").and_then(Value::as_str) {
                    urls.push(url.to_string());
                }
                if let Some(values) = body_json.get("urls").and_then(Value::as_array) {
                    urls.extend(values.iter().filter_map(Value::as_str).map(str::to_string));
                }
                if urls.is_empty() {
                    anyhow::bail!("missing url or urls");
                }
                let requested_name = body_json
                    .get("name")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|name| !name.is_empty())
                    .map(str::to_string);
                let mut imported = 0;
                let mut failed = 0;
                let mut ids = Vec::new();
                let mut errors = Vec::new();
                for url in urls {
                    match library.import_url(&url) {
                        Ok(report) => {
                            imported += report.imported;
                            failed += report.failed;
                            if let Some(name) = &requested_name {
                                for asset in report.assets.clone() {
                                    let mut renamed = asset;
                                    renamed.name = name.clone();
                                    if library.update_asset(&renamed).is_err() {
                                        failed += 1;
                                    }
                                }
                            }
                            ids.extend(report.assets.iter().map(|asset| asset.id.clone()));
                            errors.extend(report.errors);
                        }
                        Err(error) => {
                            failed += 1;
                            errors.push(format!("{url}: {error:#}"));
                        }
                    }
                }
                Ok(json!({ "imported": imported, "failed": failed, "ids": ids, "errors": errors }))
            })
        }
        (Method::Post, "/api/item/addFromBase64")
        | (Method::Post, "/api/v2/item/addFromBase64") => with_library_mut(root, |library| {
            use base64::Engine as _;
            let encoded = string_arg(&query, &body_json, "base64");
            let encoded = encoded
                .split_once(',')
                .map(|(_, data)| data.to_string())
                .unwrap_or(encoded);
            if encoded.trim().is_empty() {
                anyhow::bail!("missing base64 data");
            }
            let bytes = base64::engine::general_purpose::STANDARD
                .decode(encoded.trim())
                .map_err(|error| anyhow::anyhow!("invalid base64 data: {error}"))?;
            let name = string_arg(&query, &body_json, "name");
            let name = if name.is_empty() {
                "capture.png".into()
            } else {
                name
            };
            let mut asset = library.import_bytes(&name, &bytes)?;
            let source_url = string_arg(&query, &body_json, "url");
            if !source_url.is_empty() {
                asset.url = source_url;
            }
            asset.name = name;
            library.update_asset(&asset)?;
            Ok(json!(asset))
        }),
        (Method::Post, "/api/item/moveToTrash") => with_library_mut(root, |library| {
            let ids = body_json
                .get("ids")
                .and_then(Value::as_array)
                .map(|ids| {
                    ids.iter()
                        .filter_map(Value::as_str)
                        .map(str::to_string)
                        .collect::<Vec<_>>()
                })
                .filter(|ids| !ids.is_empty())
                .unwrap_or_else(|| vec![string_arg(&query, &body_json, "id")]);
            let mut assets = library.assets()?;
            let mut moved = 0;
            for id in ids.iter().filter(|id| !id.is_empty()) {
                if !asset_accessible_for_session(library, id, &caller_session)? {
                    continue;
                }
                let Some(asset) = assets.iter_mut().find(|asset| asset.id == *id) else {
                    continue;
                };
                asset.trashed = true;
                library.update_asset(asset)?;
                moved += 1;
            }
            if moved == 0 {
                anyhow::bail!("asset not found");
            }
            Ok(json!({ "movedToTrash": true, "count": moved }))
        }),
        (Method::Post, "/api/item/batchSave") => with_library_mut(root, |library| {
            let Some(items) = body_json.get("items").and_then(Value::as_array) else {
                anyhow::bail!("missing items");
            };
            let mut assets = library.assets()?;
            let mut updated = 0;
            for item in items {
                let Some(id) = item.get("id").and_then(Value::as_str) else {
                    continue;
                };
                if !asset_accessible_for_session(library, id, &caller_session)? {
                    continue;
                }
                let Some(asset) = assets.iter_mut().find(|asset| asset.id == id) else {
                    continue;
                };
                if let Some(name) = item.get("name").and_then(Value::as_str) {
                    asset.name = name.to_string();
                }
                if let Some(rating) = item
                    .get("rating")
                    .or_else(|| item.get("star"))
                    .and_then(Value::as_u64)
                {
                    asset.rating = rating.min(5) as u8;
                }
                if let Some(notes) = item
                    .get("notes")
                    .or_else(|| item.get("annotation"))
                    .and_then(Value::as_str)
                {
                    asset.notes = notes.to_string();
                }
                if let Some(attribution) = item.get("attribution").and_then(Value::as_str) {
                    asset.attribution =
                        (!attribution.trim().is_empty()).then(|| attribution.to_string());
                }
                if let Some(license) = item.get("license").and_then(Value::as_str) {
                    asset.license = (!license.trim().is_empty()).then(|| license.to_string());
                }
                if let Some(tags) = item.get("tags").and_then(Value::as_array) {
                    asset.tags = tags
                        .iter()
                        .filter_map(Value::as_str)
                        .map(str::to_string)
                        .collect();
                }
                if let Some(folders) = item.get("folders").and_then(Value::as_array) {
                    asset.folders = folders
                        .iter()
                        .filter_map(Value::as_str)
                        .map(str::to_string)
                        .collect();
                }
                apply_ordering_metadata(asset, item);
                library.update_asset(asset)?;
                updated += 1;
            }
            Ok(json!({ "updated": updated }))
        }),
        (Method::Post, "/api/item/addBookmark") => with_library_mut(root, |library| {
            let url = string_arg(&query, &body_json, "url");
            if url.is_empty() {
                anyhow::bail!("missing url");
            }
            let title = string_arg(&query, &body_json, "name");
            let title = if title.is_empty() { url.clone() } else { title };
            let html = format!(
                "<!doctype html><meta charset=\"utf-8\"><meta http-equiv=\"refresh\" content=\"0;url={}\"><title>{}</title><a href=\"{}\">{}</a>",
                html_escape(&url),
                html_escape(&title),
                html_escape(&url),
                html_escape(&title)
            );
            let safe_title = title
                .chars()
                .map(|c| {
                    if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                        c
                    } else {
                        '-'
                    }
                })
                .collect::<String>();
            let asset = library.import_bytes(&format!("{safe_title}.html"), html.as_bytes())?;
            let mut asset = asset;
            asset.url = url;
            asset.name = format!("{title}.html");
            library.update_asset(&asset)?;
            Ok(json!(asset))
        }),
        (Method::Post, "/api/v2/item/update") | (Method::Post, "/api/item/update") => {
            with_library_mut(root, |library| {
                let id = string_arg(&query, &body_json, "id");
                ensure_asset_accessible_for_session(library, &id, &caller_session)?;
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
                if let Some(url) = body_json.get("url").and_then(Value::as_str) {
                    asset.url = url.to_string();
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
                apply_ordering_metadata(asset, &body_json);
                library.update_asset(asset)?;
                Ok(json!(asset))
            })
        }
        (Method::Post, "/api/v2/plugin/open-path") => (|| {
            let value = string_arg(&query, &body_json, "path");
            if value.is_empty() {
                Err(anyhow::anyhow!("missing path"))
            } else {
                let path = PathBuf::from(value);
                let canonical = path
                    .canonicalize()
                    .map_err(|error| anyhow::anyhow!("path unavailable: {error}"))?;
                let library_root = root.canonicalize().unwrap_or_else(|_| root.clone());
                let plugin_root = plugins_root()
                    .canonicalize()
                    .unwrap_or_else(|_| plugins_root());
                if !canonical.starts_with(&library_root) && !canonical.starts_with(&plugin_root) {
                    Err(anyhow::anyhow!(
                        "only library and plugin files can be opened through the plugin host"
                    ))
                } else {
                    open_path_with_system(&canonical)?;
                    Ok(json!({ "opened": true }))
                }
            }
        })(),
        (Method::Post, "/api/v2/item/transform") | (Method::Post, "/api/item/transform") => {
            with_library_mut(root, |library| {
                let id = string_arg(&query, &body_json, "id");
                let operation = string_arg(&query, &body_json, "operation");
                if id.is_empty() || operation.is_empty() {
                    anyhow::bail!("missing asset id or transform operation");
                }
                ensure_asset_accessible_for_session(library, &id, &caller_session)?;
                Ok(json!(library.transform_image(&id, &operation)?))
            })
        }
        (Method::Post, "/api/v2/item/crop") | (Method::Post, "/api/item/crop") => {
            with_library_mut(root, |library| {
                let id = string_arg(&query, &body_json, "id");
                if id.is_empty() {
                    anyhow::bail!("missing asset id");
                }
                ensure_asset_accessible_for_session(library, &id, &caller_session)?;
                if body_json.get("aspectWidth").is_some() || body_json.get("aspectHeight").is_some()
                {
                    let aspect_width = body_json
                        .get("aspectWidth")
                        .and_then(Value::as_u64)
                        .unwrap_or(1) as u32;
                    let aspect_height = body_json
                        .get("aspectHeight")
                        .and_then(Value::as_u64)
                        .unwrap_or(1) as u32;
                    return Ok(json!(library.crop_image_center(
                        &id,
                        aspect_width,
                        aspect_height
                    )?));
                }
                let number = |key: &str| {
                    body_json
                        .get(key)
                        .and_then(Value::as_u64)
                        .unwrap_or_default() as u32
                };
                Ok(json!(library.crop_image(
                    &id,
                    number("x"),
                    number("y"),
                    number("width"),
                    number("height")
                )?))
            })
        }
        (Method::Post, "/api/item/refreshPalette")
        | (Method::Post, "/api/v2/item/refreshPalette") => with_library_mut(root, |library| {
            let id = string_arg(&query, &body_json, "id");
            if id.is_empty() {
                anyhow::bail!("missing asset id");
            }
            ensure_asset_accessible_for_session(library, &id, &caller_session)?;
            Ok(json!(library.refresh_thumbnail(&id)?))
        }),
        (Method::Post, "/api/v2/item/duplicate") | (Method::Post, "/api/item/duplicate") => {
            with_library_mut(root, |library| {
                let id = string_arg(&query, &body_json, "id");
                ensure_asset_accessible_for_session(library, &id, &caller_session)?;
                let duplicate = library.duplicate_asset(&id)?;
                Ok(json!({ "duplicated": true, "id": duplicate.id, "item": duplicate }))
            })
        }
        (Method::Post, "/api/v2/item/replaceFile") | (Method::Post, "/api/item/replaceFile") => {
            with_library_mut(root, |library| {
                let id = string_arg(&query, &body_json, "id");
                let mut path = string_arg(&query, &body_json, "path");
                if path.is_empty() {
                    path = string_arg(&query, &body_json, "filePath");
                }
                if id.is_empty() || path.is_empty() {
                    anyhow::bail!("missing id or replacement path");
                }
                ensure_asset_accessible_for_session(library, &id, &caller_session)?;
                let asset = library.replace_file(&id, &std::path::PathBuf::from(path))?;
                Ok(json!(asset))
            })
        }
        (Method::Post, "/api/v2/item/refreshThumbnail")
        | (Method::Post, "/api/item/refreshThumbnail") => with_library_mut(root, |library| {
            let id = string_arg(&query, &body_json, "id");
            if id.is_empty() {
                anyhow::bail!("missing asset id");
            }
            ensure_asset_accessible_for_session(library, &id, &caller_session)?;
            Ok(json!(library.refresh_thumbnail(&id)?))
        }),
        (Method::Post, "/api/v2/item/convert") | (Method::Post, "/api/item/convert") => {
            with_library_mut(root, |library| {
                let id = string_arg(&query, &body_json, "id");
                if id.is_empty() {
                    anyhow::bail!("missing asset id");
                }
                ensure_asset_accessible_for_session(library, &id, &caller_session)?;
                let target = string_arg(&query, &body_json, "format");
                let target = if target.is_empty() {
                    string_arg(&query, &body_json, "target")
                } else {
                    target
                };
                let target = if target.is_empty() {
                    "webp".into()
                } else {
                    target
                };
                Ok(json!(library.convert_image(&id, &target)?))
            })
        }
        (Method::Get, "/api/v2/item/editState") | (Method::Post, "/api/v2/item/editState") => {
            with_library(root, |library| {
                let id = string_arg(&query, &body_json, "id");
                if id.is_empty() {
                    anyhow::bail!("missing asset id");
                }
                ensure_asset_accessible_for_session(library, &id, &caller_session)?;
                let (undo, redo) = library.image_edit_history_state(&id)?;
                Ok(json!({ "undo": undo, "redo": redo }))
            })
        }
        (Method::Post, "/api/v2/item/undoEdit") | (Method::Post, "/api/item/undoEdit") => {
            with_library_mut(root, |library| {
                let id = string_arg(&query, &body_json, "id");
                if id.is_empty() {
                    anyhow::bail!("missing asset id");
                }
                ensure_asset_accessible_for_session(library, &id, &caller_session)?;
                Ok(json!(library.undo_image_edit(&id)?))
            })
        }
        (Method::Post, "/api/v2/item/redoEdit") | (Method::Post, "/api/item/redoEdit") => {
            with_library_mut(root, |library| {
                let id = string_arg(&query, &body_json, "id");
                if id.is_empty() {
                    anyhow::bail!("missing asset id");
                }
                ensure_asset_accessible_for_session(library, &id, &caller_session)?;
                Ok(json!(library.redo_image_edit(&id)?))
            })
        }
        (Method::Post, "/api/v2/item/setCustomThumbnail")
        | (Method::Post, "/api/item/setCustomThumbnail") => with_library_mut(root, |library| {
            let id = string_arg(&query, &body_json, "id");
            let path = string_arg(&query, &body_json, "path");
            if id.is_empty() || path.is_empty() {
                anyhow::bail!("missing asset id or thumbnail path");
            }
            ensure_asset_accessible_for_session(library, &id, &caller_session)?;
            Ok(json!(library.set_custom_thumbnail_inside_library(
                &id,
                &PathBuf::from(path)
            )?))
        }),
        (Method::Get, "/api/v2/item/countAll") | (Method::Get, "/api/item/countAll") => {
            with_library(root, |library| {
                let mut assets = library.assets()?;
                filter_locked_assets_for_session(library, &mut assets, &caller_session)?;
                Ok(json!({ "count": assets.iter().filter(|asset| !asset.trashed).count() }))
            })
        }
        (Method::Get, "/api/v2/item/getComments") | (Method::Get, "/api/item/getComments") => {
            with_library(root, |library| {
                let id = string_arg(&query, &body_json, "id");
                let item_id = string_arg(&query, &body_json, "itemId");
                let asset_id = if id.is_empty() { item_id } else { id };
                if asset_id.is_empty() {
                    anyhow::bail!("missing id or itemId");
                }
                ensure_asset_accessible_for_session(library, &asset_id, &caller_session)?;
                Ok(json!(library.comments(&asset_id)?))
            })
        }
        (Method::Post, "/api/v2/item/addComment") | (Method::Post, "/api/item/addComment") => {
            with_library_mut(root, |library| {
                let id = string_arg(&query, &body_json, "id");
                let item_id = string_arg(&query, &body_json, "itemId");
                let asset_id = if id.is_empty() { item_id } else { id };
                let text = body_json
                    .get("text")
                    .or_else(|| body_json.get("content"))
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                if asset_id.is_empty() || text.trim().is_empty() {
                    anyhow::bail!("missing item id or comment text");
                }
                ensure_asset_accessible_for_session(library, &asset_id, &caller_session)?;
                let mut comment = library.add_comment(&asset_id, text)?;
                comment.x = body_json.get("x").and_then(Value::as_f64);
                comment.y = body_json.get("y").and_then(Value::as_f64);
                comment.width = body_json.get("width").and_then(Value::as_f64);
                comment.height = body_json.get("height").and_then(Value::as_f64);
                comment.duration = body_json.get("duration").and_then(Value::as_f64);
                library.save_comment(&comment)?;
                Ok(json!(comment))
            })
        }
        (Method::Post, "/api/v2/item/updateComment")
        | (Method::Post, "/api/item/updateComment") => with_library_mut(root, |library| {
            let id = string_arg(&query, &body_json, "id");
            let comment_id = string_arg(&query, &body_json, "commentId");
            let comment_id = if id.is_empty() { comment_id } else { id };
            let text = body_json
                .get("text")
                .or_else(|| body_json.get("content"))
                .and_then(Value::as_str)
                .unwrap_or_default();
            if comment_id.is_empty() {
                anyhow::bail!("missing comment id");
            }
            ensure_comment_accessible_for_session(library, &comment_id, &caller_session)?;
            library.update_comment(&comment_id, text)?;
            Ok(json!({ "updated": true }))
        }),
        (Method::Post, "/api/v2/item/removeComment")
        | (Method::Post, "/api/item/removeComment") => with_library_mut(root, |library| {
            let id = string_arg(&query, &body_json, "id");
            let comment_id = string_arg(&query, &body_json, "commentId");
            let comment_id = if id.is_empty() { comment_id } else { id };
            if comment_id.is_empty() {
                anyhow::bail!("missing comment id");
            }
            ensure_comment_accessible_for_session(library, &comment_id, &caller_session)?;
            library.remove_comment(&comment_id)?;
            Ok(json!({ "removed": true }))
        }),
        (Method::Get, "/api/v2/folder/get")
        | (Method::Get, "/api/folder/get")
        | (Method::Post, "/api/v2/folder/get")
        | (Method::Get, "/api/folder/list") => with_library(root, |library| {
            paginate(folder_values(library, &caller_session)?, &query, &body_json)
        }),
        (Method::Get, "/api/v2/tag/get")
        | (Method::Get, "/api/tag/get")
        | (Method::Post, "/api/v2/tag/get")
        | (Method::Get, "/api/tag/list")
        | (Method::Get, "/api/tag/all") => with_library(root, |library| {
            paginate(tag_values(library, &caller_session)?, &query, &body_json)
        }),
        (Method::Get, "/api/folder/listRecent") | (Method::Get, "/api/v2/folder/listRecent") => {
            with_library(root, |library| {
                let mut folders = folder_values(library, &caller_session)?;
                folders.sort_by_key(|folder| {
                    std::cmp::Reverse(
                        folder
                            .get("lastUsed")
                            .and_then(Value::as_str)
                            .unwrap_or_default()
                            .to_string(),
                    )
                });
                folders.truncate(16);
                paginate(folders, &query, &body_json)
            })
        }
        (Method::Post, "/api/folder/unlock") | (Method::Post, "/api/v2/folder/unlock") => {
            with_library(root, |library| {
                let folder_id = string_arg(&query, &body_json, "folderId");
                let folder_id = if folder_id.is_empty() {
                    string_arg(&query, &body_json, "id")
                } else {
                    folder_id
                };
                let password = string_arg(&query, &body_json, "password");
                let entries = library.folder_entries()?;
                let entry = entries
                    .iter()
                    .find(|entry| entry.id == folder_id || entry.name == folder_id)
                    .ok_or_else(|| anyhow::anyhow!("folder does not exist"))?;
                // Unlocking a child entry unlocks the nearest locked ancestor folder.
                let lock_root = crate::folder_security::resolve_lock_root(&entries, &entry.name);
                let Some(lock_root) = lock_root else {
                    return Ok(json!({ "unlocked": true, "passwordRequired": false }));
                };
                let expected = entries
                    .iter()
                    .find(|candidate| candidate.name == lock_root)
                    .and_then(|candidate| candidate.password.as_deref())
                    .ok_or_else(|| anyhow::anyhow!("folder lock is unavailable"))?;
                if crate::folder_security::verify_password(expected, &password) {
                    mark_folder_unlocked(&caller_session, &lock_root);
                    Ok(json!({
                        "unlocked": true,
                        "passwordRequired": true,
                        "folder": lock_root,
                        "expiresInSeconds": FOLDER_UNLOCK_TTL.as_secs(),
                    }))
                } else {
                    anyhow::bail!("password is incorrect")
                }
            })
        }
        (Method::Post, "/api/v2/folder/create") | (Method::Post, "/api/folder/create") => {
            with_library_mut(root, |library| {
                let name = string_arg(&query, &body_json, "name");
                let parent = string_arg(&query, &body_json, "parent");
                let parent = if parent.is_empty() {
                    None
                } else {
                    Some(parent.as_str())
                };
                Ok(json!(library.create_folder(&name, parent)?))
            })
        }
        (Method::Post, "/api/v2/folder/update")
        | (Method::Post, "/api/folder/update")
        | (Method::Post, "/api/folder/rename") => with_library_mut(root, |library| {
            let mut old_name = string_arg(&query, &body_json, "name");
            if old_name.is_empty() {
                old_name = string_arg(&query, &body_json, "oldName");
            }
            let folder_id = string_arg(&query, &body_json, "id");
            let entries_before = library.folder_entries()?;
            if old_name.is_empty() && !folder_id.is_empty() {
                old_name = entries_before
                    .iter()
                    .find(|entry| entry.id == folder_id || entry.name == folder_id)
                    .ok_or_else(|| anyhow::anyhow!("folder not found"))?
                    .name
                    .clone();
            }
            let new_name = string_arg(&query, &body_json, "newName");
            let new_name = if new_name.is_empty() {
                string_arg(&query, &body_json, "rename")
            } else {
                new_name
            };
            // Authorize every protected-credential and locked-folder edit before
            // mutating rename/tags/cover/password fields.
            authorize_folder_update(
                &entries_before,
                &old_name,
                &body_json,
                caller_scope,
                &caller_session,
            )?;
            let remove_password = body_json
                .get("removePassword")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            if !new_name.is_empty() && new_name != old_name {
                library.rename_folder(&old_name, &new_name)?;
            }
            if let Some(tags) = body_json.get("tags").and_then(Value::as_array) {
                let folder_name = if new_name.is_empty() {
                    old_name.clone()
                } else {
                    new_name.clone()
                };
                let mut entry = library
                    .folder_entries()?
                    .into_iter()
                    .find(|entry| entry.name == folder_name)
                    .unwrap_or(crate::model::FolderEntry {
                        id: uuid::Uuid::new_v4().simple().to_string(),
                        name: folder_name,
                        parent: None,
                        tags: Vec::new(),
                        password: None,
                        password_tips: None,
                        cover_id: None,
                        order_by: None,
                        sort_increase: None,
                    });
                entry.tags = tags
                    .iter()
                    .filter_map(Value::as_str)
                    .map(str::to_string)
                    .collect();
                library.save_folder_entry(&entry)?;
            }
            if body_json.get("password").is_some()
                || remove_password
                || body_json.get("passwordTips").is_some()
                || body_json.get("coverId").is_some()
                || body_json.get("orderBy").is_some()
                || body_json.get("sortIncrease").is_some()
            {
                let folder_name = if new_name.is_empty() {
                    old_name.clone()
                } else {
                    new_name.clone()
                };
                let mut entry = library
                    .folder_entries()?
                    .into_iter()
                    .find(|entry| entry.name == folder_name)
                    .unwrap_or(crate::model::FolderEntry {
                        id: uuid::Uuid::new_v4().simple().to_string(),
                        name: folder_name,
                        parent: None,
                        tags: Vec::new(),
                        password: None,
                        password_tips: None,
                        cover_id: None,
                        order_by: None,
                        sort_increase: None,
                    });
                if remove_password {
                    entry.password = None;
                    entry.password_tips = None;
                } else {
                    if let Some(password) = body_json.get("password") {
                        entry.password =
                            match password.as_str().filter(|password| !password.is_empty()) {
                                Some(password) => {
                                    Some(crate::folder_security::hash_password(password)?)
                                }
                                None => None,
                            };
                    }
                    if let Some(tips) = body_json.get("passwordTips") {
                        entry.password_tips = tips
                            .as_str()
                            .filter(|tips| !tips.is_empty())
                            .map(str::to_string);
                    }
                }
                if let Some(cover) = body_json.get("coverId") {
                    entry.cover_id = cover
                        .as_str()
                        .filter(|cover| !cover.is_empty())
                        .map(str::to_string);
                }
                if let Some(order) = body_json.get("orderBy") {
                    entry.order_by = order
                        .as_str()
                        .filter(|order| !order.is_empty())
                        .map(str::to_string);
                }
                if let Some(increase) = body_json.get("sortIncrease").and_then(Value::as_bool) {
                    entry.sort_increase = Some(increase);
                }
                library.save_folder_entry(&entry)?;
            }
            clear_folder_unlock_sessions();
            Ok(json!({ "updated": true }))
        }),
        (Method::Get, "/api/v2/tag/getRecentTags")
        | (Method::Get, "/api/tag/getRecentTags")
        | (Method::Get, "/api/tag/listRecent") => with_library(root, |library| {
            let mut tags = tag_values(library, &caller_session)?;
            tags.sort_by_key(|tag| {
                std::cmp::Reverse(
                    tag.get("lastUsed")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_string(),
                )
            });
            tags.truncate(50);
            paginate(tags, &query, &body_json)
        }),
        (Method::Get, "/api/v2/tag/getStarredTags") | (Method::Get, "/api/tag/getStarredTags") => {
            with_library(root, |library| {
                let tags = tag_values(library, &caller_session)?
                    .into_iter()
                    .filter(|tag| tag.get("starred").and_then(Value::as_bool).unwrap_or(false))
                    .collect::<Vec<_>>();
                paginate(tags, &query, &body_json)
            })
        }
        (Method::Post, "/api/v2/tag/update") | (Method::Post, "/api/tag/update") => {
            with_library_mut(root, |library| {
                let old_name = string_arg(&query, &body_json, "name");
                let old_name = if old_name.is_empty() {
                    string_arg(&query, &body_json, "oldName")
                } else {
                    old_name
                };
                let new_name = string_arg(&query, &body_json, "newName");
                let starred = body_json.get("starred").and_then(Value::as_bool);
                if !new_name.is_empty() && new_name != old_name {
                    library.rename_tag(&old_name, &new_name)?;
                }
                if let Some(starred) = starred {
                    let name = if new_name.is_empty() {
                        old_name
                    } else {
                        new_name
                    };
                    library.upsert_tag(&name, starred)?;
                }
                Ok(json!({ "updated": true }))
            })
        }
        (Method::Post, "/api/v2/tag/merge") | (Method::Post, "/api/tag/merge") => {
            with_library_mut(root, |library| {
                let source = string_arg(&query, &body_json, "source");
                let source = if source.is_empty() {
                    string_arg(&query, &body_json, "from")
                } else {
                    source
                };
                let target = string_arg(&query, &body_json, "target");
                let target = if target.is_empty() {
                    string_arg(&query, &body_json, "to")
                } else {
                    target
                };
                library.merge_tags(&source, &target)?;
                Ok(json!({ "merged": true }))
            })
        }
        (Method::Get, "/api/v2/tagGroup/get")
        | (Method::Get, "/api/tagGroup/get")
        | (Method::Get, "/api/tag/groups") => with_library(root, |library| {
            let hidden_tags = hidden_locked_tag_names(library, &caller_session)?;
            let groups = library
                .tag_groups()?
                .into_iter()
                .map(|mut group| {
                    group.tags.retain(|tag| !hidden_tags.contains(tag));
                    group
                })
                .collect::<Vec<_>>();
            paginate(groups, &query, &body_json)
        }),
        (Method::Post, "/api/v2/tagGroup/create")
        | (Method::Post, "/api/tagGroup/create")
        | (Method::Post, "/api/v2/tagGroup/update")
        | (Method::Post, "/api/tagGroup/update") => with_library_mut(root, |library| {
            let group = crate::model::TagGroup {
                id: string_arg(&query, &body_json, "id"),
                name: string_arg(&query, &body_json, "name"),
                tags: body_json
                    .get("tags")
                    .and_then(Value::as_array)
                    .map(|tags| {
                        tags.iter()
                            .filter_map(Value::as_str)
                            .map(str::to_string)
                            .collect()
                    })
                    .unwrap_or_default(),
                color: {
                    let color = string_arg(&query, &body_json, "color");
                    (!color.is_empty()).then_some(color)
                },
            };
            let group = crate::model::TagGroup {
                id: if group.id.is_empty() {
                    uuid::Uuid::new_v4().simple().to_string()
                } else {
                    group.id
                },
                ..group
            };
            if group.name.is_empty() {
                anyhow::bail!("missing tag group name");
            }
            library.save_tag_group(&group)?;
            Ok(json!(group))
        }),
        (Method::Post, "/api/v2/tagGroup/remove") | (Method::Post, "/api/tagGroup/remove") => {
            with_library_mut(root, |library| {
                let id = string_arg(&query, &body_json, "id");
                if id.is_empty() {
                    anyhow::bail!("missing tag group id");
                }
                library.remove_tag_group(&id)?;
                Ok(json!({ "removed": true }))
            })
        }
        (Method::Post, "/api/v2/tagGroup/addTags")
        | (Method::Post, "/api/tagGroup/addTags")
        | (Method::Post, "/api/v2/tagGroup/removeTags")
        | (Method::Post, "/api/tagGroup/removeTags") => with_library_mut(root, |library| {
            let id = string_arg(&query, &body_json, "id");
            let mut groups = library.tag_groups()?;
            let Some(group) = groups.iter_mut().find(|group| group.id == id) else {
                anyhow::bail!("tag group not found");
            };
            let tags = body_json
                .get("tags")
                .and_then(Value::as_array)
                .map(|tags| {
                    tags.iter()
                        .filter_map(Value::as_str)
                        .map(str::to_string)
                        .collect::<Vec<_>>()
                })
                .unwrap_or_default();
            if path.ends_with("/tagGroup/addTags") {
                group.tags.extend(tags);
                group.tags.sort();
                group.tags.dedup();
            } else {
                group.tags.retain(|tag| !tags.contains(tag));
            }
            library.save_tag_group(group)?;
            Ok(json!(group))
        }),
        (Method::Get, "/api/v2/smartFolder/get")
        | (Method::Post, "/api/v2/smartFolder/get")
        | (Method::Get, "/api/smartFolder/get")
        | (Method::Post, "/api/smartFolder/get") => with_library(root, |library| {
            paginate(library.smart_folders()?, &query, &body_json)
        }),
        (Method::Post, "/api/v2/smartFolder/create")
        | (Method::Post, "/api/smartFolder/create")
        | (Method::Post, "/api/v2/smartFolder/update")
        | (Method::Post, "/api/smartFolder/update") => with_library_mut(root, |library| {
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
            let mut conditions = body_json
                .get("conditions")
                .and_then(Value::as_array)
                .map(|conditions| {
                    conditions
                        .iter()
                        .filter_map(crate::library::convert_eagle_condition)
                        .collect::<Vec<SmartCondition>>()
                })
                .unwrap_or_default();
            let parse_rule = |rule: &Value| {
                if rule.get("property").is_some() {
                    return crate::library::convert_eagle_rule(rule);
                }
                Some(SmartRule {
                    field: rule.get("field").and_then(Value::as_str)?.to_string(),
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
            };
            let mut rules = body_json
                .get("rules")
                .and_then(Value::as_array)
                .map(|rules| rules.iter().filter_map(parse_rule).collect::<Vec<_>>())
                .unwrap_or_default();
            if rules.is_empty() && !conditions.is_empty() {
                rules = conditions
                    .iter()
                    .flat_map(|condition| condition.rules.clone())
                    .collect();
            }
            if conditions.is_empty() && !rules.is_empty() {
                conditions = vec![SmartCondition {
                    rules: rules.clone(),
                    match_mode: if body_json
                        .get("matchAny")
                        .or_else(|| body_json.get("match_any"))
                        .and_then(Value::as_bool)
                        .unwrap_or(false)
                    {
                        "OR".into()
                    } else {
                        "AND".into()
                    },
                    boolean: "TRUE".into(),
                }];
            }
            if rules.is_empty() {
                anyhow::bail!("smart folder requires at least one rule");
            }
            let folder = SmartFolder {
                id: id.clone(),
                name,
                match_any: body_json
                    .get("matchAny")
                    .or_else(|| body_json.get("match_any"))
                    .and_then(Value::as_bool)
                    .unwrap_or(false),
                rules,
                parent: body_json
                    .get("parent")
                    .and_then(Value::as_str)
                    .map(str::to_string),
                conditions,
                order_by: body_json
                    .get("orderBy")
                    .and_then(Value::as_str)
                    .filter(|order| !order.is_empty())
                    .map(str::to_string)
                    .or_else(|| {
                        library
                            .smart_folders()
                            .ok()?
                            .into_iter()
                            .find(|existing| existing.id == id)
                            .and_then(|existing| existing.order_by)
                    }),
                sort_increase: body_json
                    .get("sortIncrease")
                    .and_then(Value::as_bool)
                    .or_else(|| {
                        library
                            .smart_folders()
                            .ok()?
                            .into_iter()
                            .find(|existing| existing.id == id)
                            .and_then(|existing| existing.sort_increase)
                    }),
            };
            library.save_smart_folder(&folder)?;
            Ok(json!(folder))
        }),
        (Method::Post, "/api/v2/smartFolder/remove")
        | (Method::Post, "/api/smartFolder/remove") => with_library_mut(root, |library| {
            let id = string_arg(&query, &body_json, "id");
            if id.is_empty() {
                anyhow::bail!("missing smart folder id");
            }
            library.remove_smart_folder(&id)?;
            Ok(json!({ "removed": true }))
        }),
        (Method::Get, "/api/v2/smartFolder/getItems")
        | (Method::Post, "/api/v2/smartFolder/getItems")
        | (Method::Get, "/api/smartFolder/getItems")
        | (Method::Post, "/api/smartFolder/getItems") => with_library(root, |library| {
            let id = string_arg(&query, &body_json, "id");
            let smart_folders = library.smart_folders()?;
            let folder = smart_folders
                .iter()
                .find(|folder| folder.id == id)
                .ok_or_else(|| anyhow::anyhow!("smart folder not found"))?;
            let mut assets = library.assets()?;
            filter_locked_assets_for_session(library, &mut assets, &caller_session)?;
            let duplicates = duplicate_hashes(&assets);
            let mut matching = assets
                .into_iter()
                .filter(|asset| {
                    !asset.trashed && folder.matches_in_catalog(asset, &duplicates, &smart_folders)
                })
                .collect::<Vec<_>>();
            sort_assets_by_request(
                &mut matching,
                &query,
                &body_json,
                folder.order_by.as_deref(),
                folder.sort_increase.unwrap_or(true),
            );
            paginate(matching, &query, &body_json)
        }),
        (Method::Get, "/api/v2/smartFolder/getRules")
        | (Method::Post, "/api/v2/smartFolder/getRules")
        | (Method::Get, "/api/smartFolder/getRules")
        | (Method::Post, "/api/smartFolder/getRules") => Ok(json!({
            "fields": ["name","extension","kind","mime","rating","tag","folder","notes","url","width","height","size","duration","color","shape","type","createTime","mtime","btime","timestamp","fontActivated","trashed","duplicate","createdWithinDays","modified_within_days"],
            "operators": ["equals","not_equals","contains","not_contains","starts_with","ends_with","regex","gt","gte","lt","lte","between","empty","not_empty","on","before","after","within","intersection","union","identity","similar","accuracy","grayscale"]
        })),
        (Method::Get, "/api/v2/aiSearch/isInstalled") => Ok(json!({
            "installed": true,
            "implementation": active_neural_model_id(),
            "offlineMock": neural_uses_mock(),
            "cacheReady": neural_cache_ready(),
            "downloadConsent": neural_download_consent(),
        })),
        (Method::Get, "/api/v2/aiSearch/isReady") => Ok(json!({
            "ready": true,
            "implementation": active_neural_model_id(),
            "offlineMock": neural_uses_mock(),
            "cacheReady": neural_cache_ready(),
            "downloadConsent": neural_download_consent(),
        })),
        (Method::Get, "/api/v2/aiSearch/isStarting")
        | (Method::Get, "/api/v2/aiSearch/isSyncing") => {
            Ok(json!({ "starting": false, "syncing": false }))
        }
        (Method::Get, "/api/v2/aiSearch/getSyncStatus") => Ok(json!({
            "state": "ready",
            "indexed": true,
            "implementation": active_neural_model_id(),
            "offlineMock": neural_uses_mock(),
            "cacheReady": neural_cache_ready(),
            "downloadConsent": neural_download_consent()
        })),
        (Method::Get, "/api/v2/aiSearch/checkServiceHealth") => Ok(json!({ "healthy": true })),
        (Method::Post, "/api/v2/aiSearch/searchByText") | (Method::Post, "/api/search/text") => {
            with_library_mut(root, |library| {
                let needle = string_arg(&query, &body_json, "query");
                let needle = if needle.is_empty() {
                    string_arg(&query, &body_json, "text")
                } else {
                    needle
                };
                let query_embedding = text_embedding(&needle);
                let neural_query = neural_text_embedding(&needle);
                let mut all_assets = library.assets()?;
                filter_locked_assets_for_session(library, &mut all_assets, &caller_session)?;
                let assets = all_assets
                    .into_iter()
                    .filter(|asset| !asset.trashed)
                    .collect::<Vec<_>>();
                library.ensure_neural_embeddings(&assets);
                let neural_embeddings = library.neural_embedding_map();
                let neural_search_active = neural_query.is_some();
                let mut ranked = assets
                    .into_iter()
                    .map(|asset| {
                        let semantic = cosine_similarity(
                            &query_embedding,
                            &text_embedding(&asset_embedding_text(&asset)),
                        );
                        let neural = neural_query
                            .as_ref()
                            .and_then(|query| {
                                neural_embeddings
                                    .get(&asset.id)
                                    .map(|embedding| cosine_similarity(query, embedding) * 1.3)
                            })
                            .unwrap_or(0.0);
                        let lexical = if asset_matches_text(&asset, &needle) {
                            0.35
                        } else {
                            0.0
                        };
                        let color = color_query_score(&needle, &asset.palette);
                        let base = if neural > 0.0 { neural } else { semantic };
                        (base + lexical + color, asset)
                    })
                    .filter(|(score, _)| *score > if neural_search_active { 0.2 } else { 0.08 })
                    .collect::<Vec<_>>();
                ranked.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));
                paginate(
                    ranked
                        .into_iter()
                        .map(|(score, asset)| {
                            let mut value =
                                serde_json::to_value(asset).unwrap_or_else(|_| json!({}));
                            value["aiScore"] = json!(score);
                            value
                        })
                        .collect(),
                    &query,
                    &body_json,
                )
            })
        }
        (Method::Post, "/api/v2/aiSearch/searchByItemId") | (Method::Post, "/api/search/id") => {
            with_library_mut(root, |library| {
                let id = string_arg(&query, &body_json, "id");
                let id = if id.is_empty() {
                    string_arg(&query, &body_json, "itemId")
                } else {
                    id
                };
                let id = if id.is_empty() {
                    string_arg(&query, &body_json, "eagleId")
                } else {
                    id
                };
                let mut assets = library.assets()?;
                filter_locked_assets_for_session(library, &mut assets, &caller_session)?;
                let Some(reference) = assets.iter().find(|asset| asset.id == id) else {
                    anyhow::bail!("reference asset not found or locked");
                };
                let reference = reference.clone();
                library.ensure_neural_embeddings(&assets);
                let neural_embeddings = library.neural_embedding_map();
                let mut ranked = assets
                    .into_iter()
                    .filter(|asset| !asset.trashed && asset.id != reference.id)
                    .map(|asset| {
                        let text_distance = 1.0
                            - cosine_similarity(
                                &text_embedding(&asset_embedding_text(&reference)),
                                &text_embedding(&asset_embedding_text(&asset)),
                            );
                        let visual_distance = match (
                            library.visual_embedding_for_asset(&reference),
                            library.visual_embedding_for_asset(&asset),
                        ) {
                            (Some(reference), Some(asset)) => {
                                (1.0 - cosine_similarity(&reference, &asset)) * 120.0
                            }
                            _ => palette_distance(&reference.palette, &asset.palette) * 0.45,
                        };
                        let neural_distance = match (
                            neural_embeddings.get(&reference.id),
                            neural_embeddings.get(&asset.id),
                        ) {
                            (Some(reference), Some(asset)) => {
                                Some((1.0 - cosine_similarity(reference, asset)) * 110.0)
                            }
                            _ => None,
                        };
                        let distance = neural_distance.unwrap_or(visual_distance)
                            + text_distance
                                * if neural_distance.is_some() {
                                    20.0
                                } else {
                                    45.0
                                }
                            + if asset.kind() == reference.kind() {
                                0.0
                            } else {
                                55.0
                            };
                        (distance, asset)
                    })
                    .collect::<Vec<_>>();
                ranked.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
                paginate(
                    ranked.into_iter().map(|(_, asset)| asset).collect(),
                    &query,
                    &body_json,
                )
            })
        }
        (Method::Post, "/api/v2/aiSearch/searchByBase64") | (Method::Post, "/api/search/image") => {
            with_library_mut(root, |library| {
                use base64::Engine as _;
                let bytes = if let Some(bytes) = multipart_image.clone() {
                    bytes
                } else {
                    let encoded = string_arg(&query, &body_json, "base64");
                    let encoded = encoded
                        .split_once(',')
                        .map(|(_, data)| data.to_string())
                        .unwrap_or(encoded);
                    base64::engine::general_purpose::STANDARD
                        .decode(encoded.trim())
                        .map_err(|error| anyhow::anyhow!("invalid base64 image: {error}"))?
                };
                let image = image::load_from_memory(&bytes)?;
                let query_embedding = visual_embedding(&image);
                let neural_query = neural_image_embedding_bytes(&bytes);
                let palette = crate::library::palette_from_image(&image);
                let mut assets = library.assets()?;
                filter_locked_assets_for_session(library, &mut assets, &caller_session)?;
                library.ensure_neural_embeddings(&assets);
                let neural_embeddings = library.neural_embedding_map();
                let mut ranked = assets
                    .into_iter()
                    .filter(|asset| !asset.trashed)
                    .map(|asset| {
                        let fallback_distance = library
                            .visual_embedding_for_asset(&asset)
                            .map(|embedding| {
                                (1.0 - cosine_similarity(&query_embedding, &embedding)) * 160.0
                            })
                            .unwrap_or(120.0);
                        let neural_distance = neural_query
                            .as_ref()
                            .and_then(|query| {
                                neural_embeddings.get(&asset.id).map(|embedding| {
                                    (1.0 - cosine_similarity(query, embedding)) * 130.0
                                })
                            })
                            .unwrap_or(fallback_distance);
                        (
                            neural_distance + palette_distance(&palette, &asset.palette) * 0.25,
                            asset,
                        )
                    })
                    .collect::<Vec<_>>();
                ranked.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
                paginate(
                    ranked.into_iter().map(|(_, asset)| asset).collect(),
                    &query,
                    &body_json,
                )
            })
        }
        (Method::Post, "/api/sync/full") => with_library_mut(root, |library| {
            let mut assets = library.assets()?;
            filter_locked_assets_for_session(library, &mut assets, &caller_session)?;
            let embedded = library.ensure_visual_embeddings(&assets);
            let neural_embedded = library.ensure_neural_embeddings(&assets);
            let asset_count = assets.len();
            library.ensure_perceptual_hashes(&assets);
            Ok(json!({
                "triggered": true,
                "state": "ready",
                "assetCount": asset_count,
                "embedded": embedded,
                "neuralEmbedded": neural_embedded,
            }))
        }),
        (Method::Get, "/api/preferences/collect/on")
        | (Method::Get, "/api/preferences/collect/off") => Ok(json!({
            "updated": true,
            "collect": path.ends_with("/on"),
        })),
        (Method::Get, "/api/v2/item/thumbnail") | (Method::Get, "/api/item/thumbnail") => {
            let id = string_arg(&query, &body_json, "id");
            match read_thumbnail(root, &id, &caller_session) {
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

fn handle_mcp(root: &PathBuf, request: &Value, session: &str) -> Value {
    let id = request.get("id").cloned().unwrap_or(Value::Null);
    let method = request.get("method").and_then(Value::as_str).unwrap_or("");
    if method.starts_with("notifications/") {
        return Value::Null;
    }
    let result = match method {
        "initialize" => Ok(json!({
            "protocolVersion": request
                .get("params")
                .and_then(|params| params.get("protocolVersion"))
                .and_then(Value::as_str)
                .unwrap_or("2024-11-05"),
            "capabilities": { "tools": { "listChanged": false } },
            "serverInfo": {
                "name": "aerie",
                "version": env!("CARGO_PKG_VERSION"),
            }
        })),
        "tools/list" => Ok(json!({
            "tools": [
                {
                    "name": "aerie_search_assets",
                    "description": "Search assets in the active Aerie library by text, tags, folders, notes, URL or format.",
                    "inputSchema": {
                        "type": "object",
                        "properties": {
                            "query": { "type": "string" },
                            "limit": { "type": "integer", "default": 20, "minimum": 1, "maximum": 100 }
                        }
                    }
                },
                {
                    "name": "aerie_import_paths",
                    "description": "Import files, folders, Eagle libraries, Aerie libraries or Eaglepack archives into the active library.",
                    "inputSchema": {
                        "type": "object",
                        "properties": {
                            "paths": { "type": "array", "items": { "type": "string" } }
                        },
                        "required": ["paths"]
                    }
                },
                {
                    "name": "aerie_update_asset",
                    "description": "Update rating, tags, folders, notes, URL or trash state for an asset.",
                    "inputSchema": {
                        "type": "object",
                        "properties": {
                            "id": { "type": "string" },
                            "rating": { "type": "integer", "minimum": 0, "maximum": 5 },
                            "tags": { "type": "array", "items": { "type": "string" } },
                            "folders": { "type": "array", "items": { "type": "string" } },
                            "notes": { "type": "string" },
                            "url": { "type": "string" },
                            "trashed": { "type": "boolean" }
                        },
                        "required": ["id"]
                    }
                },
                {
                    "name": "aerie_replace_file",
                    "description": "Replace an asset's managed file contents with a user-approved local file and refresh metadata/thumbnail.",
                    "inputSchema": {
                        "type": "object",
                        "properties": {
                            "id": { "type": "string" },
                            "path": { "type": "string" }
                        },
                        "required": ["id", "path"]
                    }
                },
                {
                    "name": "aerie_library_info",
                    "description": "Return active library path, format and asset count.",
                    "inputSchema": { "type": "object", "properties": {} }
                }
            ]
        })),
        "tools/call" => {
            let params = request.get("params").cloned().unwrap_or_else(|| json!({}));
            let name = params.get("name").and_then(Value::as_str).unwrap_or("");
            let arguments = params
                .get("arguments")
                .cloned()
                .unwrap_or_else(|| json!({}));
            call_mcp_tool(root, name, &arguments, session).map(|structured| {
                json!({
                    "content": [{
                        "type": "text",
                        "text": serde_json::to_string_pretty(&structured).unwrap_or_default(),
                    }],
                    "structuredContent": structured,
                })
            })
        }
        _ => Err(anyhow::anyhow!("unsupported MCP method")),
    };
    match result {
        Ok(result) => json!({ "jsonrpc": "2.0", "id": id, "result": result }),
        Err(error) => json!({
            "jsonrpc": "2.0",
            "id": id,
            "error": { "code": -32601, "message": format!("{error:#}") }
        }),
    }
}

fn call_mcp_tool(
    root: &PathBuf,
    name: &str,
    arguments: &Value,
    session: &str,
) -> anyhow::Result<Value> {
    match name {
        "aerie_search_assets" => with_library(root, |library| {
            let query = arguments
                .get("query")
                .and_then(Value::as_str)
                .unwrap_or_default();
            let limit = arguments
                .get("limit")
                .and_then(Value::as_u64)
                .unwrap_or(20)
                .clamp(1, 100) as usize;
            let mut all_assets = library.assets()?;
            filter_locked_assets_for_session(library, &mut all_assets, session)?;
            let assets = all_assets
                .into_iter()
                .filter(|asset| !asset.trashed && asset_matches_text(asset, query))
                .take(limit)
                .collect::<Vec<_>>();
            Ok(json!({ "assets": assets, "count": assets.len() }))
        }),
        "aerie_import_paths" => with_library_mut(root, |library| {
            let paths = arguments
                .get("paths")
                .and_then(Value::as_array)
                .ok_or_else(|| anyhow::anyhow!("paths is required"))?
                .iter()
                .filter_map(Value::as_str)
                .map(PathBuf::from)
                .collect::<Vec<_>>();
            let report = library.import_paths(&paths)?;
            Ok(serde_json::to_value(report)?)
        }),
        "aerie_update_asset" => with_library_mut(root, |library| {
            let id = arguments
                .get("id")
                .and_then(Value::as_str)
                .ok_or_else(|| anyhow::anyhow!("id is required"))?;
            ensure_asset_accessible_for_session(library, id, session)?;
            let mut asset = library
                .assets()?
                .into_iter()
                .find(|asset| asset.id == id)
                .ok_or_else(|| anyhow::anyhow!("asset not found"))?;
            if let Some(rating) = arguments.get("rating").and_then(Value::as_u64) {
                asset.rating = rating.min(5) as u8;
            }
            if let Some(tags) = arguments.get("tags").and_then(Value::as_array) {
                asset.tags = tags
                    .iter()
                    .filter_map(Value::as_str)
                    .map(str::to_string)
                    .collect();
            }
            if let Some(folders) = arguments.get("folders").and_then(Value::as_array) {
                asset.folders = folders
                    .iter()
                    .filter_map(Value::as_str)
                    .map(str::to_string)
                    .collect();
            }
            if let Some(notes) = arguments.get("notes").and_then(Value::as_str) {
                asset.notes = notes.to_string();
            }
            if let Some(url) = arguments.get("url").and_then(Value::as_str) {
                asset.url = url.to_string();
            }
            if let Some(trashed) = arguments.get("trashed").and_then(Value::as_bool) {
                asset.trashed = trashed;
            }
            library.update_asset(&asset)?;
            Ok(serde_json::to_value(asset)?)
        }),
        "aerie_replace_file" => with_library_mut(root, |library| {
            let id = arguments
                .get("id")
                .and_then(Value::as_str)
                .ok_or_else(|| anyhow::anyhow!("id is required"))?;
            let path = arguments
                .get("path")
                .and_then(Value::as_str)
                .ok_or_else(|| anyhow::anyhow!("path is required"))?;
            ensure_asset_accessible_for_session(library, id, session)?;
            let asset = library.replace_file(id, &PathBuf::from(path))?;
            Ok(serde_json::to_value(asset)?)
        }),
        "aerie_library_info" => with_library(root, |library| {
            let mut assets = library.assets()?;
            filter_locked_assets_for_session(library, &mut assets, session)?;
            Ok(json!({
                "path": library.root,
                "format": "aerielib",
                "assetCount": assets.len(),
            }))
        }),
        _ => Err(anyhow::anyhow!("unknown MCP tool")),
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

fn apply_ordering_metadata(asset: &mut Asset, body: &Value) {
    if let Some(order) = body.get("order").and_then(Value::as_object) {
        asset.order = order
            .iter()
            .filter_map(|(folder_id, value)| {
                value
                    .as_f64()
                    .or_else(|| value.as_str().and_then(|text| text.parse::<f64>().ok()))
                    .map(|order| (folder_id.clone(), order))
            })
            .collect();
    }
    if let Some(pinned) = body.get("pinned").and_then(Value::as_object) {
        asset.pinned = pinned
            .iter()
            .filter_map(|(folder_id, value)| {
                value
                    .as_i64()
                    .or_else(|| value.as_str().and_then(|text| text.parse::<i64>().ok()))
                    .map(|pinned| (folder_id.clone(), pinned))
            })
            .collect();
    }
}

fn sort_assets_by_request(
    assets: &mut [Asset],
    query: &BTreeMap<String, String>,
    body: &Value,
    fallback: Option<&str>,
    fallback_increase: bool,
) {
    let order_by = string_arg(query, body, "orderBy");
    let order_by = if order_by.is_empty() {
        fallback.unwrap_or_default().to_string()
    } else {
        order_by
    };
    let increase = string_arg(query, body, "sortIncrease");
    let increase = if increase.is_empty() {
        fallback_increase
    } else {
        matches!(increase.as_str(), "true" | "1" | "yes")
    };
    if !order_by.is_empty() {
        sort_assets_by_order_direction(assets, &order_by, 0, increase);
    }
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

fn asset_matches_text(asset: &Asset, query: &str) -> bool {
    let query = query.trim().to_lowercase();
    if query.is_empty() {
        return true;
    }
    query.split_whitespace().all(|token| {
        asset.name.to_lowercase().contains(token)
            || asset.notes.to_lowercase().contains(token)
            || asset.url.to_lowercase().contains(token)
            || asset.extension.to_lowercase().contains(token)
            || asset.kind().to_lowercase().contains(token)
            || asset
                .tags
                .iter()
                .any(|tag| tag.to_lowercase().contains(token))
            || asset
                .folders
                .iter()
                .any(|folder| folder.to_lowercase().contains(token))
    })
}

fn tokenize_embedding_text(text: &str) -> Vec<String> {
    let mut tokens = text
        .split(|character: char| !character.is_alphanumeric())
        .filter(|token| token.len() > 1)
        .map(|token| token.to_lowercase())
        .collect::<Vec<_>>();
    let mut expanded = Vec::new();
    for token in &tokens {
        let synonyms: &[&str] = match token.as_str() {
            "image" | "picture" | "photo" | "photograph" => &["image", "picture", "photo"],
            "video" | "movie" | "clip" => &["video", "movie", "clip"],
            "audio" | "sound" | "music" | "song" => &["audio", "sound", "music"],
            "font" | "typeface" | "lettering" => &["font", "typeface"],
            "document" | "doc" | "file" => &["document", "file"],
            "color" | "colour" => &["color", "colour"],
            "red" | "crimson" | "scarlet" => &["red"],
            "blue" | "azure" | "navy" => &["blue"],
            "green" | "emerald" | "lime" => &["green"],
            "yellow" | "gold" | "amber" => &["yellow"],
            "purple" | "violet" | "magenta" => &["purple"],
            "orange" | "coral" => &["orange"],
            "black" | "dark" => &["black", "dark"],
            "white" | "light" => &["white", "light"],
            "screenshot" | "screen" | "capture" => &["screenshot", "capture"],
            "reference" | "inspiration" | "moodboard" => &["reference", "inspiration"],
            _ => &[],
        };
        expanded.extend(synonyms.iter().map(|token| token.to_string()));
    }
    tokens.extend(expanded);
    tokens
}

fn text_embedding(text: &str) -> Vec<f32> {
    const DIMENSIONS: usize = 128;
    let mut embedding = vec![0.0_f32; DIMENSIONS];
    for token in tokenize_embedding_text(text) {
        let mut hasher = DefaultHasher::new();
        token.hash(&mut hasher);
        let hash = hasher.finish();
        let index = (hash as usize) % DIMENSIONS;
        let sign = if hash & 0x8000 == 0 { 1.0 } else { -1.0 };
        embedding[index] += sign;
        if token.len() > 4 {
            let singular = token.trim_end_matches('s');
            let mut hasher = DefaultHasher::new();
            singular.hash(&mut hasher);
            let hash = hasher.finish();
            embedding[(hash as usize) % DIMENSIONS] += 0.45;
        }
    }
    normalize_embedding(embedding)
}

fn color_query_score(query: &str, palette: &[String]) -> f32 {
    let tokens = tokenize_embedding_text(query);
    let mut best = 0.0_f32;
    for token in tokens {
        let target = match token.as_str() {
            "red" => Some((0.0, 30.0, true)),
            "orange" => Some((30.0, 55.0, false)),
            "yellow" => Some((55.0, 85.0, false)),
            "green" => Some((85.0, 170.0, false)),
            "blue" => Some((170.0, 260.0, false)),
            "purple" => Some((260.0, 330.0, false)),
            _ => None,
        };
        let Some((minimum, maximum, wraps)) = target else {
            if matches!(token.as_str(), "black" | "white" | "dark" | "light") {
                for color in palette {
                    if let Some((red, green, blue)) = parse_hex_rgb(color) {
                        let brightness = (red + green + blue) / 3.0;
                        let score = match token.as_str() {
                            "black" | "dark" if brightness < 80.0 => 0.22,
                            "white" | "light" if brightness > 190.0 => 0.22,
                            _ => 0.0,
                        };
                        best = best.max(score);
                    }
                }
            }
            continue;
        };
        for color in palette {
            let Some((red, green, blue)) = parse_hex_rgb(color) else {
                continue;
            };
            let max = red.max(green).max(blue);
            let min = red.min(green).min(blue);
            let chroma = max - min;
            if chroma < 24.0 {
                continue;
            }
            let hue = if max == red {
                60.0 * (((green - blue) / chroma) % 6.0)
            } else if max == green {
                60.0 * ((blue - red) / chroma + 2.0)
            } else {
                60.0 * ((red - green) / chroma + 4.0)
            };
            let hue = if hue < 0.0 { hue + 360.0 } else { hue };
            let matches = if wraps {
                hue <= maximum || hue >= 330.0
            } else {
                hue >= minimum && hue < maximum
            };
            if matches {
                best = best.max(0.24);
            }
        }
    }
    best
}

fn parse_hex_rgb(value: &str) -> Option<(f32, f32, f32)> {
    let value = value.trim().strip_prefix('#').unwrap_or(value.trim());
    let bytes = value.as_bytes();
    if bytes.len() < 6 || !bytes[..6].iter().all(u8::is_ascii_hexdigit) {
        return None;
    }
    let channel = |offset: usize| {
        let text = std::str::from_utf8(&bytes[offset..offset + 2]).ok()?;
        u8::from_str_radix(text, 16).ok().map(|value| value as f32)
    };
    Some((channel(0)?, channel(2)?, channel(4)?))
}

fn asset_embedding_text(asset: &Asset) -> String {
    format!(
        "{} {} {} {} {} {} {} {}",
        asset.name,
        asset.notes,
        asset.url,
        asset.extension,
        asset.kind(),
        asset.camera.clone().unwrap_or_default(),
        asset.tags.join(" "),
        asset.folders.join(" ")
    )
}

fn normalize_embedding(mut embedding: Vec<f32>) -> Vec<f32> {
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

fn cosine_similarity(left: &[f32], right: &[f32]) -> f32 {
    left.iter()
        .zip(right.iter())
        .map(|(left, right)| left * right)
        .sum()
}

fn visual_embedding(image: &image::DynamicImage) -> Vec<f32> {
    let small = image::DynamicImage::ImageRgba8(image::imageops::resize(
        image,
        4,
        4,
        image::imageops::FilterType::Triangle,
    ))
    .to_rgb8();
    let mut embedding = Vec::with_capacity(64);
    let mut brightness_values = Vec::new();
    let mut red_green = 0.0;
    let mut blue_yellow = 0.0;
    for pixel in small.pixels() {
        let [red, green, blue] = pixel.0;
        embedding.push(red as f32 / 255.0);
        embedding.push(green as f32 / 255.0);
        embedding.push(blue as f32 / 255.0);
        brightness_values.push((red as f32 + green as f32 + blue as f32) / (3.0 * 255.0));
        red_green += (red as f32 - green as f32) / 255.0;
        blue_yellow += (blue as f32 - (red as f32 + green as f32) / 2.0) / 255.0;
    }
    let mean = brightness_values.iter().sum::<f32>() / brightness_values.len() as f32;
    let contrast = (brightness_values
        .iter()
        .map(|value| (value - mean).powi(2))
        .sum::<f32>()
        / brightness_values.len() as f32)
        .sqrt();
    embedding.push(mean);
    embedding.push(contrast);
    embedding.push(red_green / 16.0);
    embedding.push(blue_yellow / 16.0);
    embedding.push(image.width() as f32 / image.height().max(1) as f32 / 4.0);
    while embedding.len() < 64 {
        embedding.push(0.0);
    }
    normalize_embedding(embedding)
}

fn palette_distance(a: &[String], b: &[String]) -> f32 {
    if a.is_empty() || b.is_empty() {
        return 300.0;
    }
    let mut total = 0.0;
    let mut compared = 0;
    for color_a in a.iter().take(3) {
        let best = b
            .iter()
            .take(5)
            .map(|color_b| hex_distance(color_a, color_b))
            .fold(f32::INFINITY, f32::min);
        total += best;
        compared += 1;
    }
    if compared == 0 {
        300.0
    } else {
        total / compared as f32
    }
}

fn hex_distance(a: &str, b: &str) -> f32 {
    match (parse_hex_rgb(a), parse_hex_rgb(b)) {
        (Some((ar, ag, ab)), Some((br, bg, bb))) => {
            ((ar - br).powi(2) + (ag - bg).powi(2) + (ab - bb).powi(2)).sqrt()
        }
        _ => 300.0,
    }
}

fn folder_values(library: &Library, session: &str) -> anyhow::Result<Vec<Value>> {
    let mut assets = library.assets()?;
    filter_locked_assets_for_session(library, &mut assets, session)?;
    let locked_roots = locked_folder_roots(library)?;
    let mut counts = BTreeMap::new();
    let mut latest = BTreeMap::<String, chrono::DateTime<chrono::Utc>>::new();
    for asset in assets.into_iter().filter(|asset| !asset.trashed) {
        for folder in asset.folders {
            *counts.entry(folder.clone()).or_insert(0usize) += 1;
            let imported = asset.imported_at;
            let parts = folder.split('/').collect::<Vec<_>>();
            for depth in 1..=parts.len() {
                let ancestor = parts[..depth].join("/");
                latest
                    .entry(ancestor)
                    .and_modify(|current| {
                        if imported > *current {
                            *current = imported;
                        }
                    })
                    .or_insert(imported);
            }
        }
    }
    Ok(library
        .folder_entries()?
        .into_iter()
        .map(|entry| {
            let count = counts
                .iter()
                .filter(|(name, _)| {
                    *name == &entry.name || name.starts_with(&format!("{}/", entry.name))
                })
                .map(|(_, count)| *count)
                .sum::<usize>();
            json!({
                "id": entry.id,
                "name": entry.name,
                "parent": entry.parent,
                "tags": entry.tags,
                // Never expose plaintext passwords or verifier hashes over the API.
                "passwordTips": entry.password_tips,
                "coverId": entry.cover_id,
                "orderBy": entry.order_by,
                "sortIncrease": entry.sort_increase,
                "isLocked": locked_roots
                    .iter()
                    .any(|root| folder_is_within(&entry.name, root)),
                "count": count,
                "lastUsed": latest.get(&entry.name).map(|time| time.to_rfc3339()),
            })
        })
        .collect())
}

fn tag_values(library: &Library, session: &str) -> anyhow::Result<Vec<Value>> {
    let all_assets = library.assets()?;
    let locked_roots = locked_folder_roots(library)?;
    let mut hidden_tags = std::collections::BTreeSet::new();
    for asset in all_assets.iter().filter(|asset| {
        !asset.trashed && asset_is_locked_for_session(asset, &locked_roots, session)
    }) {
        hidden_tags.extend(asset.tags.iter().cloned());
    }
    let visible_assets = all_assets
        .into_iter()
        .filter(|asset| {
            !asset.trashed && !asset_is_locked_for_session(asset, &locked_roots, session)
        })
        .collect::<Vec<_>>();
    let mut counts = BTreeMap::new();
    let mut latest = BTreeMap::<String, chrono::DateTime<chrono::Utc>>::new();
    for asset in visible_assets {
        for tag in asset.tags {
            *counts.entry(tag.clone()).or_insert(0usize) += 1;
            let imported = asset.imported_at;
            latest
                .entry(tag)
                .and_modify(|current| {
                    if imported > *current {
                        *current = imported;
                    }
                })
                .or_insert(imported);
        }
    }
    Ok(library
        .tag_entries()?
        .into_iter()
        .filter(|entry| !(hidden_tags.contains(&entry.name) && !counts.contains_key(&entry.name)))
        .map(|entry| {
            json!({
                "name": entry.name,
                "count": counts.get(&entry.name).copied().unwrap_or(0),
                "starred": entry.starred,
                "lastUsed": latest.get(&entry.name).map(|time| time.to_rfc3339()),
            })
        })
        .collect())
}

fn read_thumbnail(root: &PathBuf, id: &str, session: &str) -> anyhow::Result<(Vec<u8>, String)> {
    let library = Library::open(root.clone())?;
    let locked_roots = locked_folder_roots(&library)?;
    let asset = library
        .assets()?
        .into_iter()
        .find(|asset| asset.id == id)
        .ok_or_else(|| anyhow::anyhow!("asset not found"))?;
    if asset_is_locked_for_session(&asset, &locked_roots, session) {
        anyhow::bail!("asset not found or locked");
    }
    let custom_thumbnail = asset.thumbnail_path.is_some();
    let path = asset.thumbnail_path.clone().unwrap_or(asset.managed_path);
    let canonical_root = std::fs::canonicalize(&library.root)?;
    let canonical_path = std::fs::canonicalize(&path)
        .with_context(|| format!("thumbnail unavailable: {}", path.display()))?;
    if !canonical_path.starts_with(&canonical_root) {
        anyhow::bail!("thumbnail path escapes the library root");
    }
    let bytes = std::fs::read(&canonical_path)?;
    let content_type = if custom_thumbnail {
        // Managed thumbnails must be real images and are served with the
        // detected image MIME type rather than an arbitrary file extension.
        image::guess_format(&bytes)
            .map(|format| format.to_mime_type().to_string())
            .map_err(|_| anyhow::anyhow!("thumbnail is not a supported image"))?
    } else {
        mime_guess::from_path(&canonical_path)
            .first_or_octet_stream()
            .essence_str()
            .to_string()
    };
    Ok((bytes, content_type))
}

fn library_history_path() -> PathBuf {
    dirs::data_local_dir()
        .unwrap_or_else(|| dirs::home_dir().unwrap_or_else(|| PathBuf::from(".")))
        .join("aerie")
        .join("library-history.json")
}

fn library_history() -> Vec<String> {
    read_json_with_quarantine::<Vec<String>>(&library_history_path()).unwrap_or_default()
}

fn remember_library_path(path: &std::path::Path) {
    let mut history = library_history();
    let value = path.display().to_string();
    history.retain(|entry| entry != &value);
    history.insert(0, value);
    history.truncate(12);
    let _ = write_json_atomic(&library_history_path(), &history);
}

fn allowed_library_icon_path(root: &std::path::Path, requested: &str) -> anyhow::Result<PathBuf> {
    if requested.trim().is_empty() {
        return Ok(root.join("icon.png"));
    }
    let requested_path = PathBuf::from(requested);
    let canonical = requested_path.canonicalize().with_context(|| {
        format!(
            "library icon path is unavailable: {}",
            requested_path.display()
        )
    })?;
    let active = root.canonicalize().unwrap_or_else(|_| root.to_path_buf());
    let recorded = library_history().into_iter().any(|entry| {
        PathBuf::from(entry)
            .canonicalize()
            .is_ok_and(|candidate| candidate == canonical)
    });
    if canonical != active && !recorded {
        anyhow::bail!("library icon is limited to the active or recorded libraries");
    }
    Ok(canonical.join("icon.png"))
}

fn hidden_locked_tag_names(
    library: &Library,
    session: &str,
) -> anyhow::Result<std::collections::BTreeSet<String>> {
    let assets = library.assets()?;
    let locked_roots = locked_folder_roots(library)?;
    if locked_roots.is_empty() {
        return Ok(std::collections::BTreeSet::new());
    }
    let mut locked_tags = std::collections::BTreeSet::new();
    let mut visible_tags = std::collections::BTreeSet::new();
    for asset in assets.iter().filter(|asset| !asset.trashed) {
        if asset_is_locked_for_session(asset, &locked_roots, session) {
            locked_tags.extend(asset.tags.iter().cloned());
        } else {
            visible_tags.extend(asset.tags.iter().cloned());
        }
    }
    Ok(locked_tags
        .difference(&visible_tags)
        .cloned()
        .collect::<std::collections::BTreeSet<_>>())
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

fn extract_multipart_image(body: &[u8], content_type: &str) -> Option<Vec<u8>> {
    let boundary = content_type
        .split(';')
        .find_map(|part| part.trim().strip_prefix("boundary="))?
        .trim_matches('"');
    let delimiter = format!("--{boundary}").into_bytes();
    let mut positions = Vec::new();
    for index in 0..body.len().saturating_sub(delimiter.len()) + 1 {
        if body[index..].starts_with(&delimiter) {
            positions.push(index);
        }
    }
    for window in positions.windows(2) {
        let start = window[0] + delimiter.len();
        let end = window[1];
        if start >= end {
            continue;
        }
        let part = &body[start..end];
        let Some(header_end) = find_subslice(part, b"\r\n\r\n") else {
            continue;
        };
        let headers = String::from_utf8_lossy(&part[..header_end]).to_lowercase();
        if !headers.contains("filename=") && !headers.contains("content-type: image/") {
            continue;
        }
        let mut data = &part[header_end + 4..];
        while data.ends_with(b"\r\n") {
            data = &data[..data.len() - 2];
        }
        return Some(data.to_vec());
    }
    None
}

fn find_subslice(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack
        .windows(needle.len())
        .position(|window| window == needle)
}

fn plugins_root() -> PathBuf {
    crate::plugins::plugins_root()
}

fn scan_plugins() -> Vec<Value> {
    let mut plugins = Vec::new();
    let Ok(entries) = std::fs::read_dir(plugins_root()) else {
        return plugins;
    };
    for entry in entries.filter_map(std::result::Result::ok) {
        let directory = entry.path();
        if !directory.is_dir() {
            continue;
        }
        let manifest_path = directory.join("manifest.json");
        let Ok(manifest_text) = std::fs::read_to_string(&manifest_path) else {
            continue;
        };
        let Ok(manifest) = serde_json::from_str::<Value>(&manifest_text) else {
            continue;
        };
        let directory_name = entry.file_name().to_string_lossy().to_string();
        let launch = plugin_launch_path(&manifest);
        let id = manifest
            .get("id")
            .and_then(Value::as_str)
            .unwrap_or(&directory_name)
            .to_string();
        let policy = policy_for_directory(&directory);
        plugins.push(json!({
            "id": id,
            "directory": directory_name,
            "name": manifest.get("name").and_then(Value::as_str).unwrap_or(&directory_name),
            "version": manifest.get("version").and_then(Value::as_str).unwrap_or(""),
            "logo": manifest.get("logo").and_then(Value::as_str).unwrap_or(""),
            "launch": launch,
            "path": directory,
            "enabled": policy.enabled,
            "capabilities": {
                "thumbnailHook": policy.thumbnail_hook && manifest_declares_thumbnail_hook(&manifest),
                "readItems": policy.enabled
            },
            "manifest": manifest,
        }));
    }
    plugins.sort_by(|left, right| {
        left.get("name")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .cmp(
                right
                    .get("name")
                    .and_then(Value::as_str)
                    .unwrap_or_default(),
            )
    });
    plugins
}

fn plugin_launch_path(manifest: &Value) -> Option<String> {
    if let Some(url) = manifest
        .get("main")
        .and_then(|main| main.get("url"))
        .and_then(Value::as_str)
    {
        return Some(url.trim_start_matches('/').to_string());
    }
    let preview = manifest.get("preview")?;
    for mode in ["viewer", "inspector"] {
        let mut candidates = Vec::new();
        collect_plugin_preview_paths(preview, mode, &mut candidates);
        if let Some(path) = candidates.into_iter().next() {
            return Some(path);
        }
    }
    None
}

fn collect_plugin_preview_paths(value: &Value, mode: &str, output: &mut Vec<String>) {
    match value {
        Value::Object(map) => {
            if let Some(path) = value
                .get(mode)
                .and_then(|entry| entry.get("path"))
                .and_then(Value::as_str)
            {
                output.push(path.trim_start_matches('/').to_string());
            }
            for child in map.values() {
                collect_plugin_preview_paths(child, mode, output);
            }
        }
        Value::Array(values) => {
            for child in values {
                collect_plugin_preview_paths(child, mode, output);
            }
        }
        _ => {}
    }
}

fn percent_encode(value: &str) -> String {
    let mut output = String::new();
    for byte in value.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            output.push(byte as char);
        } else {
            output.push_str(&format!("%{byte:02X}"));
        }
    }
    output
}

pub fn isolated_plugin_url(id_or_directory: &str, path: &str, port: u16) -> Option<String> {
    let directory = plugin_directory(id_or_directory)?;
    let directory_name = directory
        .file_name()
        .map(|name| name.to_string_lossy().to_string())?;
    let host = plugin_host_label(&directory_name);
    let directory_part = percent_encode(&directory_name);
    let path_part = path
        .split('/')
        .filter(|part| !part.is_empty())
        .map(percent_encode)
        .collect::<Vec<_>>()
        .join("/");
    Some(format!(
        "http://{host}.localhost:{port}/plugins/{directory_part}/{path_part}"
    ))
}

fn plugin_index_html(port: u16) -> String {
    let plugins = scan_plugins();
    let mut cards = String::new();
    for plugin in &plugins {
        let directory = plugin
            .get("directory")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let encoded = percent_encode(directory);
        let plugin_origin = format!("http://{}.localhost:{port}", plugin_host_label(directory));
        let name = html_escape(
            plugin
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or("Plugin"),
        );
        let version = html_escape(plugin.get("version").and_then(Value::as_str).unwrap_or(""));
        let launch = plugin.get("launch").and_then(Value::as_str).unwrap_or("");
        let logo = plugin.get("logo").and_then(Value::as_str).unwrap_or("");
        let logo_html = if logo.is_empty() {
            "<div class=\"logo empty\">A</div>".to_string()
        } else {
            format!(
                "<img class=\"logo\" src=\"{}/plugins/{}/{}\" alt=\"\">",
                plugin_origin,
                encoded,
                html_escape(logo.trim_start_matches('/'))
            )
        };
        let enabled = plugin
            .get("enabled")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let action = if !enabled {
            "<span class=\"disabled\">Disabled — enable explicitly in plugin-security.json</span>"
                .to_string()
        } else if launch.is_empty() {
            "<span class=\"disabled\">No launchable page</span>".to_string()
        } else {
            format!(
                "<a href=\"{}/plugins/{}/{}\">Open plugin</a>",
                plugin_origin,
                encoded,
                html_escape(launch)
            )
        };
        cards.push_str(&format!(
            "<article>{logo_html}<div><h2>{name}</h2><p>v{version}</p>{action}</div></article>"
        ));
    }
    if plugins.is_empty() {
        cards = "<p class=\"empty\">No plugins installed yet.</p>".into();
    }
    let root = html_escape(&plugins_root().display().to_string());
    format!(
        r#"<!doctype html><html><head><meta charset="utf-8"><title>Aerie plugins</title><style>
body{{margin:0;background:#f4f6f9;color:#20242b;font-family:system-ui,sans-serif}}main{{max-width:920px;margin:0 auto;padding:36px}}h1{{margin:0 0 8px;font-size:28px}}p{{color:#68707c}}article{{display:flex;gap:16px;align-items:center;background:white;border:1px solid #e1e5eb;border-radius:16px;padding:16px;margin:14px 0;box-shadow:0 8px 24px #1c27330a}}article div{{min-width:0}}h2{{margin:0 0 4px;font-size:17px}}article p{{margin:0 0 10px;font-size:13px}}.logo{{width:48px;height:48px;border-radius:12px;object-fit:cover}}.empty.logo{{display:flex;align-items:center;justify-content:center;background:#3975f5;color:white;font-weight:700}}a{{color:#3975f5;font-weight:600;text-decoration:none}}.disabled{{color:#9aa1ab;font-size:13px}}code{{background:#e9edf3;border-radius:6px;padding:2px 5px}}</style></head>
<body><main><h1>Plugins</h1><p>Install Eagle-style web plugins by copying their directories into <code>{root}</code>. Aerie serves explicitly enabled plugins on separate per-plugin localhost subdomain origins with scoped read-only item access. Thumbnail hooks are disabled unless both the manifest declares <code>thumbnail-hook</code> and plugin-security.json opts in; Linux hooks run in a networkless bubblewrap sandbox when bubblewrap is installed.</p>{cards}</main></body></html>"#
    )
}

fn plugin_directory(id_or_directory: &str) -> Option<PathBuf> {
    for entry in std::fs::read_dir(plugins_root())
        .ok()?
        .filter_map(std::result::Result::ok)
    {
        let directory = entry.path();
        if !directory.is_dir() {
            continue;
        }
        if entry.file_name().to_string_lossy() == id_or_directory {
            return Some(directory);
        }
        if let Ok(manifest_text) = std::fs::read_to_string(directory.join("manifest.json")) {
            if let Ok(manifest) = serde_json::from_str::<Value>(&manifest_text) {
                if manifest.get("id").and_then(Value::as_str) == Some(id_or_directory) {
                    return Some(directory);
                }
            }
        }
    }
    None
}

fn safe_plugin_relative_path(parts: &[String]) -> Option<PathBuf> {
    let mut path = PathBuf::new();
    for part in parts {
        if part.is_empty() || part == "." || part == ".." || part.contains('\\') {
            return None;
        }
        path.push(part);
    }
    Some(path)
}

fn with_plugin_index_security_headers(
    mut response: Response<std::io::Cursor<Vec<u8>>>,
    port: u16,
) -> Response<std::io::Cursor<Vec<u8>>> {
    let csp = format!(
        "default-src 'none'; img-src 'self' data: http://*.localhost:{port}; style-src 'unsafe-inline'; object-src 'none'; base-uri 'none'; frame-ancestors 'none'"
    );
    for (name, value) in [
        ("Content-Security-Policy", csp.as_str()),
        ("X-Content-Type-Options", "nosniff"),
        ("Referrer-Policy", "no-referrer"),
    ] {
        if let Ok(header) = tiny_http::Header::from_bytes(name.as_bytes(), value.as_bytes()) {
            response.add_header(header);
        }
    }
    response
}

fn with_plugin_security_headers(
    mut response: Response<std::io::Cursor<Vec<u8>>>,
    port: u16,
) -> Response<std::io::Cursor<Vec<u8>>> {
    let csp = format!(
        "default-src 'self'; script-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data: blob:; font-src 'self' data:; connect-src 'self' http://127.0.0.1:{port}; media-src 'self' data: blob:; object-src 'none'; base-uri 'none'; frame-ancestors 'none'"
    );
    for (name, value) in [
        ("Content-Security-Policy", csp.as_str()),
        ("X-Content-Type-Options", "nosniff"),
        ("Referrer-Policy", "no-referrer"),
    ] {
        if let Ok(header) = tiny_http::Header::from_bytes(name.as_bytes(), value.as_bytes()) {
            response.add_header(header);
        }
    }
    response
}

fn serve_plugin_file(
    path: &str,
    port: u16,
    expected_host_label: Option<&str>,
) -> Option<Response<std::io::Cursor<Vec<u8>>>> {
    let raw = path.strip_prefix("/plugins/")?;
    let segments = raw
        .split('/')
        .filter(|segment| !segment.is_empty())
        .map(percent_decode)
        .collect::<Vec<_>>();
    let id = segments.first()?;
    let directory = plugin_directory(id)?;
    let directory_name = directory
        .file_name()
        .map(|name| name.to_string_lossy().to_string())?;
    if expected_host_label != Some(plugin_host_label(&directory_name).as_str()) {
        return None;
    }
    if !policy_for_directory(&directory).enabled {
        return None;
    }
    let manifest = serde_json::from_str::<Value>(
        &std::fs::read_to_string(directory.join("manifest.json")).ok()?,
    )
    .ok()?;
    let mut file_parts = segments[1..].to_vec();
    if file_parts.is_empty() {
        let launch = plugin_launch_path(&manifest).unwrap_or_else(|| "index.html".into());
        file_parts = launch.split('/').map(str::to_string).collect();
    }
    if file_parts.last().is_some_and(|part| part.is_empty()) {
        file_parts.push("index.html".into());
    }
    let relative = safe_plugin_relative_path(&file_parts)?;
    let file_path = directory.join(relative);
    let canonical_directory = directory.canonicalize().ok()?;
    let canonical_file = file_path.canonicalize().ok()?;
    if !canonical_file.starts_with(&canonical_directory) {
        return None;
    }
    let bytes = std::fs::read(&canonical_file).ok()?;
    let file_path = canonical_file;
    let content_type = mime_guess::from_path(&file_path)
        .first_or_octet_stream()
        .essence_str()
        .to_string();
    if file_path
        .extension()
        .is_some_and(|extension| extension == "html")
    {
        if let Ok(mut html) = String::from_utf8(bytes.clone()) {
            let injection = r#"<script src="/plugin-host.js"></script>"#;
            if !html.contains("/plugin-host.js") {
                inject_after_html_head_open_tag(&mut html, injection);
            }
            return Some(with_plugin_security_headers(
                text_response(html, "text/html; charset=utf-8"),
                port,
            ));
        }
    }
    Some(with_plugin_security_headers(
        Response::from_data(bytes).with_header(
            tiny_http::Header::from_bytes(&b"Content-Type"[..], content_type.as_bytes()).ok()?,
        ),
        port,
    ))
}

fn open_path_with_system(path: &std::path::Path) -> anyhow::Result<()> {
    #[cfg(target_os = "macos")]
    let mut command = std::process::Command::new("open");
    #[cfg(target_os = "windows")]
    let mut command = {
        let mut command = std::process::Command::new("cmd");
        command.args(["/C", "start", ""]);
        command
    };
    #[cfg(all(unix, not(target_os = "macos")))]
    let mut command = std::process::Command::new("xdg-open");
    command.arg(path);
    let status = command.status()?;
    if status.success() {
        Ok(())
    } else {
        anyhow::bail!("system open command failed")
    }
}

fn text_response(text: String, content_type: &str) -> Response<std::io::Cursor<Vec<u8>>> {
    Response::from_data(text.into_bytes()).with_header(
        tiny_http::Header::from_bytes(&b"Content-Type"[..], content_type.as_bytes()).unwrap(),
    )
}

fn plugin_host_javascript() -> String {
    r##"(() => {
const callbacks = { create: [], run: [], show: [], hide: [], exit: [], theme: [], library: [] };
const query = new URLSearchParams(location.search);
const selectedIds = (query.get('selected') || query.get('itemId') || '').split(',').filter(Boolean);
let pluginKey = '';
try { pluginKey = decodeURIComponent(location.pathname.split('/')[2] || ''); } catch {}
const aerieReadToken = '__AERIE_READ_TOKEN__';
const aerieApiOrigin = '__AERIE_API_ORIGIN__';
function aerieApiUrl(path) { return path.startsWith('http') ? path : `${aerieApiOrigin}${path}`; }
async function request(path, options = {}) {
  const init = { method: options.method || 'GET', headers: { 'content-type': 'application/json', authorization: `Bearer ${aerieReadToken}` } };
  if (options.body !== undefined) init.body = JSON.stringify(options.body);
  const response = await fetch(aerieApiUrl(path), init);
  const payload = await response.json().catch(() => ({}));
  if (!response.ok || payload.status === 'error') throw new Error(payload.message || response.statusText);
  return payload.data;
}
async function folderEntries() {
  const payload = await request('/api/v2/folder/get?limit=1000');
  return payload.data || [];
}
async function folderIds(names) {
  const folders = await folderEntries();
  return (names || []).map(name => (folders.find(folder => folder.name === name || folder.id === name) || {}).id || name);
}
async function folderNames(ids) {
  const folders = await folderEntries();
  return (ids || []).map(id => (folders.find(folder => folder.id === id || folder.name === id) || {}).name || id);
}
function splitName(raw) {
  const extension = raw.extension || '';
  const suffix = extension ? `.${extension}` : '';
  return extension && raw.name && raw.name.toLowerCase().endsWith(suffix.toLowerCase()) ? raw.name.slice(0, -suffix.length) : raw.name;
}
class PluginItem {
  constructor(raw, folderIdList) {
    this.id = raw.id;
    this.name = splitName(raw);
    this.ext = raw.extension;
    this.width = raw.width;
    this.height = raw.height;
    this.url = raw.url || '';
    this.isDeleted = !!raw.trashed;
    this.annotation = raw.notes || '';
    this.tags = raw.tags || [];
    this.folders = folderIdList || raw.folders || [];
    this.palettes = raw.palette || [];
    this.size = raw.size_bytes || 0;
    this.star = raw.rating || 0;
    this.importedAt = Date.parse(raw.imported_at || '') || 0;
    this.modifiedAt = Date.parse(raw.modified_at || '') || 0;
    this.comments = [];
    this.filePath = raw.managed_path || '';
    this.fileURL = this.filePath ? `file://${this.filePath}` : '';
    this.thumbnailPath = raw.thumbnail_path || this.filePath;
    this.thumbnailURL = this.thumbnailPath ? `file://${this.thumbnailPath}` : '';
    this.httpFileURL = aerieApiUrl(`/api/v2/item/file?id=${encodeURIComponent(this.id)}`);
    this.aiScore = raw.aiScore;
  }
  async save() {
    const folders = await folderNames(this.folders);
    const hasExtension = this.ext && this.name.toLowerCase().endsWith(`.${this.ext}`.toLowerCase());
    await request('/api/v2/item/update', { method: 'POST', body: {
      id: this.id,
      name: hasExtension || !this.ext ? this.name : `${this.name}.${this.ext}`,
      annotation: this.annotation,
      url: this.url,
      tags: this.tags,
      folders,
      star: this.star,
      isDeleted: this.isDeleted,
    }});
    return true;
  }
  async moveToTrash() { this.isDeleted = true; return this.save(); }
  async refreshThumbnail() { return request('/api/v2/item/refreshThumbnail', { method: 'POST', body: { id: this.id } }); }
  async replaceFile(path) { return request('/api/v2/item/replaceFile', { method: 'POST', body: { id: this.id, path } }); }
  async open() { if (this.filePath) return eagle.shell.openPath(this.filePath); }
  async blob() { const response = await fetch(this.httpFileURL, { headers: { authorization: `Bearer ${aerieReadToken}` } }); if (!response.ok) throw new Error(response.statusText); return response.blob(); }
  async thumbnailBlob() { const response = await fetch(aerieApiUrl(`/api/v2/item/thumbnail?id=${encodeURIComponent(this.id)}`), { headers: { authorization: `Bearer ${aerieReadToken}` } }); if (!response.ok) throw new Error(response.statusText); return response.blob(); }
  async thumbnailObjectURL() { return URL.createObjectURL(await this.thumbnailBlob()); }
  async arrayBuffer() { return (await this.blob()).arrayBuffer(); }
  async text() { return (await this.blob()).text(); }
  async select() { return eagle.item.select([this.id]); }
}
async function convertItems(items) {
  const names = [...new Set(items.flatMap(item => item.folders || []))];
  const ids = await folderIds(names);
  const mapping = Object.fromEntries(names.map((name, index) => [name, ids[index]]));
  return items.map(item => new PluginItem(item, (item.folders || []).map(name => mapping[name] || name)));
}
async function applyItemOptions(id, options = {}) {
  if (!id) return;
  const body = { id };
  if (options.name) body.name = options.name;
  if (options.annotation) body.annotation = options.annotation;
  if (options.website) body.url = options.website;
  if (options.tags) body.tags = options.tags;
  if (options.folders) body.folders = await folderNames(options.folders);
  if (Object.keys(body).length > 1) await request('/api/v2/item/update', { method: 'POST', body });
}
async function aiSearchResults(path, body) {
  const payload = await request(path, { method: 'POST', body });
  const items = await convertItems(payload.data || []);
  return { results: items.map((item, index) => ({ item, score: item.aiScore ?? 1 / (index + 1) })) };
}
const eagle = {
  manifest: {},
  plugin: { path: pluginKey },
  app: {
    theme: query.get('theme') || 'LIGHT', locale: query.get('locale') || navigator.language,
    version: '0.1.0', build: 'aerie', platform: 'linux', arch: 'x64', env: {},
    isWindows: false, isMac: false, runningUnderARM64Translation: false,
    pid: 0, execPath: 'aerie', resourcesPath: '',
    isDarkColors: () => matchMedia('(prefers-color-scheme: dark)').matches,
    getPath: async name => ({
      home: '/', userData: '/.local/share/aerie', temp: '/tmp', downloads: '/Downloads', desktop: '/Desktop'
    }[name] || '/'),
    getFileIcon: async () => null,
    createThumbnailFromPath: async path => ({ path }),
    show: async () => true,
  },
  library: {
    path: '',
    info: async () => request('/api/v2/library/info'),
    history: async () => request('/api/v2/library/history'),
    switch: async libraryPath => request('/api/v2/library/switch', { method: 'POST', body: { libraryPath } }),
    async icon(libraryPath) {
      const url = aerieApiUrl(`/api/v2/library/icon?libraryPath=${encodeURIComponent(libraryPath || '')}`);
      const response = await fetch(url, { headers: { authorization: `Bearer ${aerieReadToken}` } });
      if (!response.ok) throw new Error(response.statusText || `Aerie returned ${response.status}`);
      return response.blob();
    },
  },
  os: {
    tmpdir: () => '/tmp', homedir: () => '/', hostname: () => 'aerie',
    type: () => 'Linux', release: () => '', version: () => '', arch: () => 'x64', platform: () => 'linux',
  },
  item: {
    async get(options = {}) {
      let payload;
      if (options.query) payload = await request('/api/v2/item/query', { method: 'POST', body: { query: options.query, limit: options.limit || 1000 } });
      else payload = await request(`/api/v2/item/get?limit=${options.limit || 1000}`);
      let items = payload.data || [];
      if (options.id) items = items.filter(item => item.id === options.id);
      if (options.ids) items = items.filter(item => options.ids.includes(item.id));
      if (options.isSelected) items = items.filter(item => selectedIds.includes(item.id));
      return convertItems(items);
    },
    async query(options = {}) { return this.get({ ...options, query: options.query || '' }); },
    async getAll() { return this.get(); },
    async getById(id) { return (await this.get({ id }))[0]; },
    async getByIds(ids) { return this.get({ ids }); },
    async getSelected() { return this.get({ isSelected: true }); },
    async count(options = {}) { return (await this.get(options)).length; },
    async countSelected() { return (await this.getSelected()).length; },
    async countAll() { return this.count(); },
    async addFromPath(path, options = {}) {
      const result = await request('/api/v2/item/add', { method: 'POST', body: { path } });
      const id = (result.ids || [])[0];
      await applyItemOptions(id, options);
      return id;
    },
    async addFromURL(url, options = {}) {
      const result = await request('/api/item/addFromURL', { method: 'POST', body: { url } });
      const id = (result.ids || [])[0] || result.id;
      await applyItemOptions(id, options);
      return id;
    },
    async addBookmark(bookmarkURL, options = {}) {
      const result = await request('/api/item/addBookmark', { method: 'POST', body: { url: bookmarkURL, name: options.name || bookmarkURL } });
      const id = (result.ids || [])[0] || result.id;
      await applyItemOptions(id, options);
      return id;
    },
    async addFromBase64(base64, options = {}) {
      const result = await request('/api/item/addFromBase64', { method: 'POST', body: { base64, name: options.name || 'clipboard.png' } });
      const id = (result.ids || [])[0] || result.id;
      await applyItemOptions(id, options);
      return id;
    },
    async open(itemId) { const item = await this.getById(itemId); if (item) return item.open(); },
    async select() { console.warn('Aerie host cannot yet change desktop selection'); return false; },
  },
  folder: {
    async get() { return folderEntries(); },
    async getAll() { return folderEntries(); },
    async getById(id) { return (await folderEntries()).find(folder => folder.id === id || folder.name === id); },
    async listRecent() { const payload = await request('/api/v2/folder/listRecent?limit=100'); return payload.data || []; },
    async create(params = {}) { return request('/api/v2/folder/create', { method: 'POST', body: params }); },
    async update(id, params = {}) { return request('/api/v2/folder/update', { method: 'POST', body: { id, ...params } }); },
    async rename(id, name) { return this.update(id, { newName: name }); },
    async unlock(id, password) { return request('/api/v2/folder/unlock', { method: 'POST', body: { id, password } }); },
  },
  smartFolder: {
    async get() { const payload = await request('/api/v2/smartFolder/get?limit=1000'); return payload.data || []; },
    async getRules(id) { return request(`/api/v2/smartFolder/getRules?id=${encodeURIComponent(id || '')}`); },
    async getItems(id) { const payload = await request('/api/v2/smartFolder/getItems', { method: 'POST', body: { id } }); return convertItems(payload.data || []); },
    async create(params = {}) { return request('/api/v2/smartFolder/create', { method: 'POST', body: params }); },
    async update(id, params = {}) { return request('/api/v2/smartFolder/update', { method: 'POST', body: { id, ...params } }); },
    async remove(id) { return request('/api/v2/smartFolder/remove', { method: 'POST', body: { id } }); },
  },
  tag: {
    async get() { const payload = await request('/api/v2/tag/get?limit=1000'); return payload.data || []; },
    async getRecent() { const payload = await request('/api/v2/tag/getRecentTags?limit=100'); return payload.data || []; },
    async getStarred() { const payload = await request('/api/v2/tag/getStarredTags?limit=100'); return payload.data || []; },
    async update(name, params = {}) { return request('/api/v2/tag/update', { method: 'POST', body: { name, ...params } }); },
    async merge(source, target) { return request('/api/v2/tag/merge', { method: 'POST', body: { source, target } }); },
  },
  tagGroup: {
    async get() { const payload = await request('/api/v2/tagGroup/get?limit=1000'); return payload.data || []; },
    async create(params = {}) { return request('/api/v2/tagGroup/create', { method: 'POST', body: params }); },
    async update(id, params = {}) { return request('/api/v2/tagGroup/update', { method: 'POST', body: { id, ...params } }); },
    async remove(id) { return request('/api/v2/tagGroup/remove', { method: 'POST', body: { id } }); },
    async addTags(id, tags) { return request('/api/v2/tagGroup/addTags', { method: 'POST', body: { id, tags } }); },
    async removeTags(id, tags) { return request('/api/v2/tagGroup/removeTags', { method: 'POST', body: { id, tags } }); },
  },
  notification: {
    async show(params = {}) {
      if (!('Notification' in window)) return false;
      if (Notification.permission === 'default') await Notification.requestPermission();
      if (Notification.permission === 'granted') new Notification(params.title || 'Aerie plugin', { body: params.body || '' });
      return true;
    }
  },
  clipboard: {
    clear: async () => navigator.clipboard.writeText(''),
    has: async format => format === 'text/plain' && !!(await navigator.clipboard.readText().catch(() => '')),
    readText: () => navigator.clipboard.readText(),
    writeText: text => navigator.clipboard.writeText(text),
    readHTML: async () => '', writeHTML: async () => false,
    readImage: async () => null, writeImage: async () => false,
    readBuffer: async () => new ArrayBuffer(0), writeBuffer: async () => false,
    availableFormats: async () => ['text/plain'],
    copyFiles: async () => false,
  },
  preferences: { show: async () => true },
  drag: { startDrag: async paths => Array.isArray(paths) },
  toast: { show: async params => eagle.notification.show(params) },
  window: {
    show: async () => true, showInactive: async () => true, hide: async () => true,
    focus: async () => { window.focus(); return true; }, minimize: async () => false,
    maximize: async () => false, unmaximize: async () => false, restore: async () => false,
    isMaximized: async () => false, isMinimized: async () => false,
    setFullScreen: async value => value ? document.documentElement.requestFullscreen?.() : document.exitFullscreen?.(),
    isFullScreen: async () => !!document.fullscreenElement,
    setAspectRatio: async () => true, setBackgroundColor: async color => { document.body.style.background = color; return true; },
    center: async () => true, setSize: async () => true, getSize: async () => [innerWidth, innerHeight],
    setBounds: async () => true, getBounds: async () => ({ x: 0, y: 0, width: innerWidth, height: innerHeight }),
    setResizable: async () => true, isResizable: async () => true,
    setAlwaysOnTop: async () => true, isAlwaysOnTop: async () => false,
    setPosition: async () => true, getPosition: async () => [screenX, screenY],
    setOpacity: async opacity => { document.documentElement.style.opacity = opacity; return true; }, getOpacity: async () => 1,
    flashFrame: async () => true, setIgnoreMouseEvents: async ignore => { document.body.style.pointerEvents = ignore ? 'none' : ''; return true; },
    openDevTools: async () => false, capturePage: async () => null, setReferer: async () => true,
  },
  screen: {
    getCursorScreenPoint: async () => ({ x: 0, y: 0 }),
    getPrimaryDisplay: async () => ({ size: { width: screen.width, height: screen.height }, scaleFactor: devicePixelRatio }),
    getAllDisplays: async () => [await eagle.screen.getPrimaryDisplay()],
    getDisplayNearestPoint: async () => eagle.screen.getPrimaryDisplay(),
  },
  shell: {
    openExternal: url => { window.open(url, '_blank', 'noopener'); return true; },
    openPath: async path => { await request('/api/v2/plugin/open-path', { method: 'POST', body: { path } }); return true; },
    showItemInFolder: path => eagle.shell.openPath(path),
  },
  dialog: {
    showOpenDialog: async () => ({ canceled: true, filePaths: [] }),
    showSaveDialog: async () => ({ canceled: true, filePath: '' }),
    showMessageBox: async options => { alert(options.message || options.title || ''); return { response: 0 }; },
    showErrorBox: async (title, content) => alert(`${title}\n${content || ''}`),
  },
  log: {
    debug: value => console.debug(value), info: value => console.info(value),
    warn: value => console.warn(value), error: value => console.error(value),
  },
  guid: () => (Date.now().toString(36) + Math.random().toString(36).slice(2, 7)).toUpperCase(),
  onPluginCreate: callback => callbacks.create.push(callback),
  onPluginRun: callback => callbacks.run.push(callback),
  onPluginShow: callback => callbacks.show.push(callback),
  onPluginHide: callback => callbacks.hide.push(callback),
  onPluginBeforeExit: callback => callbacks.exit.push(callback),
  onThemeChanged: callback => callbacks.theme.push(callback),
  onLibraryChanged: callback => callbacks.library.push(callback),
  extraModule: {
    ffmpeg: {
      install: async () => true,
      isInstalled: async () => true,
      getPaths: async () => ({ ffmpeg: 'ffmpeg', ffprobe: 'ffprobe' }),
    },
    aiSearch: {
      isInstalled: async () => (await request('/api/v2/aiSearch/isInstalled').catch(() => ({ installed: true }))).installed !== false,
      isReady: async () => (await request('/api/v2/aiSearch/isReady').catch(() => ({ ready: true }))).ready !== false,
      isStarting: async () => !!(await request('/api/v2/aiSearch/isStarting').catch(() => ({}))).starting,
      isSyncing: async () => !!(await request('/api/v2/aiSearch/isSyncing').catch(() => ({}))).syncing,
      open: async () => request('/api/sync/full', { method: 'POST', body: {} }),
      checkServiceHealth: async () => request('/api/v2/aiSearch/checkServiceHealth'),
      getSyncStatus: async () => request('/api/v2/aiSearch/getSyncStatus'),
      searchByText: async (queryText, options = {}) => aiSearchResults('/api/v2/aiSearch/searchByText', { query: queryText, limit: options.limit || 100 }),
      searchByBase64: async (base64, options = {}) => aiSearchResults('/api/v2/aiSearch/searchByBase64', { base64, limit: options.limit || 100 }),
      searchByItemId: async (itemId, options = {}) => aiSearchResults('/api/v2/aiSearch/searchByItemId', { itemId, limit: options.limit || 100 }),
    },
  },
};
window.eagle = eagle;
const aerieObjectUrls = new Map();
async function authorizeApiImage(image) {
  const source = image.getAttribute('src') || '';
  if (!source.startsWith('/api/')) return;
  const key = source;
  if (aerieObjectUrls.has(key)) {
    image.src = aerieObjectUrls.get(key);
    return;
  }
  if (image.dataset.aerieAuthorizing === key) return;
  image.dataset.aerieAuthorizing = key;
  try {
    const response = await fetch(aerieApiUrl(source), { headers: { authorization: `Bearer ${aerieReadToken}` } });
    if (!response.ok) throw new Error(response.statusText);
    const objectUrl = URL.createObjectURL(await response.blob());
    aerieObjectUrls.set(key, objectUrl);
    if ((image.getAttribute('src') || '') === source) image.src = objectUrl;
  } catch (error) {
    console.warn('Aerie plugin media authorization failed', error);
  } finally {
    delete image.dataset.aerieAuthorizing;
  }
}
function authorizeApiImages(root = document) {
  if (root instanceof HTMLImageElement) authorizeApiImage(root);
  if (root.querySelectorAll) root.querySelectorAll('img[src^="/api/"]').forEach(authorizeApiImage);
}
new MutationObserver(mutations => {
  for (const mutation of mutations) {
    if (mutation.type === 'attributes') authorizeApiImage(mutation.target);
    mutation.addedNodes.forEach(authorizeApiImages);
  }
}).observe(document.documentElement, { childList: true, subtree: true, attributes: true, attributeFilter: ['src'] });
if (document.readyState === 'loading') document.addEventListener('DOMContentLoaded', () => authorizeApiImages());
else authorizeApiImages();
async function initialize() {
  try {
    const plugins = await request('/api/v2/plugins');
    const plugin = (plugins || []).find(entry => entry.directory === pluginKey || entry.id === pluginKey) || {};
    eagle.manifest = plugin.manifest || {};
    eagle.plugin = plugin;
    const info = await eagle.library.info().catch(() => null);
    if (info) eagle.library.path = info.path || '';
    for (const callback of callbacks.create) await callback(eagle.plugin);
    for (const callback of callbacks.run) await callback(eagle.plugin);
    for (const callback of callbacks.show) await callback(eagle.plugin);
  } catch (error) { console.error('Aerie plugin host initialization failed', error); }
}
if (document.readyState === 'loading') document.addEventListener('DOMContentLoaded', initialize);
else initialize();
window.addEventListener('beforeunload', () => { callbacks.hide.forEach(callback => callback(eagle.plugin)); callbacks.exit.forEach(callback => callback(eagle.plugin)); });
})();
"##
    .to_string()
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
    let mut output = Vec::with_capacity(value.len());
    let bytes = value.as_bytes();
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%'
            && index + 2 < bytes.len()
            && let (Some(high), Some(low)) = (
                (bytes[index + 1] as char).to_digit(16),
                (bytes[index + 2] as char).to_digit(16),
            )
        {
            output.push(((high << 4) | low) as u8);
            index += 3;
            continue;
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

fn inject_after_html_head_open_tag(html: &mut String, injection: &str) {
    let bytes = html.as_bytes();
    let find_ascii = |needle: &[u8], start: usize| {
        bytes
            .get(start..)
            .and_then(|slice| {
                slice
                    .windows(needle.len())
                    .position(|window| window.eq_ignore_ascii_case(needle))
            })
            .map(|offset| start + offset)
    };
    if let Some(start) = find_ascii(b"<head", 0) {
        if let Some(offset) = find_ascii(b">", start) {
            html.insert_str(offset + 1, injection);
        } else {
            html.insert_str(0, injection);
        }
    } else {
        html.insert_str(0, injection);
    }
}

fn html_escape(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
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
        .with_header(
            tiny_http::Header::from_bytes(
                &b"Access-Control-Allow-Headers"[..],
                &b"content-type"[..],
            )
            .unwrap(),
        )
        .with_header(
            tiny_http::Header::from_bytes(
                &b"Access-Control-Allow-Methods"[..],
                &b"GET,POST,OPTIONS"[..],
            )
            .unwrap(),
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn malformed_percent_encoding_and_unicode_html_are_safe() {
        assert_eq!(percent_decode("%E2%82%AC"), "€");
        let _ = percent_decode("%привет");
        let _ = percent_decode("%");
        assert_eq!(parse_hex_rgb("#a€bc"), None);
        assert_eq!(parse_hex_rgb("#12ab9f"), Some((18.0, 171.0, 159.0)));
        let mut html = "<html><head data-x=\"привет\"><title>ok</title></head></html>".to_string();
        inject_after_html_head_open_tag(&mut html, "<script src=\"/plugin-host.js\"></script>");
        assert!(html.contains("<head data-x=\"привет\"><script src=\"/plugin-host.js\"></script>"));
        let mut unicode_prefix = "<html><head>İİİ<title>x</title></head></html>".to_string();
        inject_after_html_head_open_tag(&mut unicode_prefix, "<meta>");
        assert!(unicode_prefix.starts_with("<html><head><meta>"));
    }

    #[test]
    fn library_icon_path_is_limited_to_active_library_and_locks_hide_tag_groups() {
        let root =
            std::env::temp_dir().join(format!("aerie-api-visibility-{}", uuid::Uuid::new_v4()));
        let outside =
            std::env::temp_dir().join(format!("aerie-api-outside-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&root).unwrap();
        std::fs::create_dir_all(&outside).unwrap();
        let library = Library::open(root.clone()).unwrap();
        assert_eq!(
            allowed_library_icon_path(&root, "").unwrap(),
            root.join("icon.png")
        );
        assert!(allowed_library_icon_path(&root, outside.to_string_lossy().as_ref()).is_err());
        let mut png = Vec::new();
        image::DynamicImage::ImageRgb8(image::RgbImage::from_pixel(4, 4, image::Rgb([10, 20, 30])))
            .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
            .unwrap();
        let mut library = library;
        let first = library.import_bytes("visible.png", &png).unwrap();
        let second = library.import_bytes("secret.png", &png).unwrap();
        let mut first = first;
        first.tags = vec!["Visible".into(), "Shared".into()];
        first.folders = vec!["Public".into()];
        library.update_asset(&first).unwrap();
        let mut second = second;
        second.tags = vec!["Secret".into(), "Shared".into()];
        second.folders = vec!["Protected".into()];
        library.update_asset(&second).unwrap();
        library
            .save_folder_entry(&crate::model::FolderEntry {
                id: "protected".into(),
                name: "Protected".into(),
                parent: None,
                tags: Vec::new(),
                password: Some(crate::folder_security::hash_password("synthetic-lock").unwrap()),
                password_tips: None,
                cover_id: None,
                order_by: None,
                sort_increase: None,
            })
            .unwrap();
        library
            .save_tag_group(&crate::model::TagGroup {
                id: "group".into(),
                name: "Synthetic".into(),
                tags: vec!["Secret".into(), "Visible".into(), "Shared".into()],
                color: None,
            })
            .unwrap();
        let hidden = hidden_locked_tag_names(&library, "").unwrap();
        assert!(hidden.contains("Secret"));
        assert!(!hidden.contains("Visible"));
        assert!(!hidden.contains("Shared"));
        let session = format!("api-tag-session-{}", uuid::Uuid::new_v4());
        mark_folder_unlocked(&session, "Protected");
        assert!(
            hidden_locked_tag_names(&library, &session)
                .unwrap()
                .is_empty()
        );
        if let Ok(mut store) = folder_unlock_store().lock() {
            store.remove(&session);
        }
        drop(library);
        let _ = std::fs::remove_dir_all(root);
        let _ = std::fs::remove_dir_all(outside);
    }

    #[test]
    fn plugin_launch_prefers_main_then_preview_pages() {
        let main = json!({ "main": { "url": "/index.html" } });
        assert_eq!(plugin_launch_path(&main).as_deref(), Some("index.html"));
        let viewer = json!({
            "preview": {
                "icns": { "viewer": { "path": "viewer/icns.html" } }
            }
        });
        assert_eq!(
            plugin_launch_path(&viewer).as_deref(),
            Some("viewer/icns.html")
        );
    }

    #[test]
    fn plugin_paths_reject_traversal() {
        assert!(safe_plugin_relative_path(&["index.html".into()]).is_some());
        assert!(safe_plugin_relative_path(&["..".into(), "secret".into()]).is_none());
        assert!(safe_plugin_relative_path(&["nested\\secret".into()]).is_none());
    }

    #[test]
    fn plugin_host_labels_are_dns_safe_stable_and_distinct() {
        let library = plugin_host_label("library-summary");
        assert!(valid_plugin_host_label(&library));
        assert_eq!(library, plugin_host_label("library-summary"));
        assert_ne!(library, plugin_host_label("text-preview"));
        assert_eq!(
            plugin_subdomain_label(&format!("{library}.localhost:41595"), 41595).as_deref(),
            Some(library.as_str())
        );
        assert!(plugin_subdomain_label("evil.example:41595", 41595).is_none());
        assert!(plugin_subdomain_label("a..localhost:41595", 41595).is_none());
    }

    #[test]
    fn strict_http_head_parser_accepts_origin_form_and_rejects_smuggling() {
        let (method, target, version, headers) = parse_http_request_head(
            b"POST /api/v2/item/get?limit=1 HTTP/1.1\r\nHost: 127.0.0.1:41595\r\nContent-Type: application/json\r\nContent-Length: 2\r\n\r\n",
        )
        .expect("valid request head");
        assert_eq!(method, Method::Post);
        assert_eq!(target, "/api/v2/item/get?limit=1");
        assert_eq!(version, HTTPVersion(1, 1));
        assert_eq!(headers.len(), 3);

        assert!(
            parse_http_request_head(
                b"GET http://127.0.0.1:41595/api/health HTTP/1.1\r\nHost: 127.0.0.1:41595\r\n\r\n",
            )
            .is_err()
        );
        assert!(
            parse_http_request_head(
                b"GET /api/health HTTP/1.1\r\nHost: 127.0.0.1:41595\r\nHost: localhost:41595\r\n\r\n",
            )
            .is_err()
        );
        assert!(
            parse_http_request_head(b"GET /api/health HTTP/2.0\r\nHost: 127.0.0.1:41595\r\n\r\n")
                .is_err()
        );
    }

    #[test]
    fn mcp_payload_schema_and_mutation_scope_are_bounded() {
        assert!(
            validate_payload_schema(
                "/mcp",
                &json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": { "protocolVersion": "2024-11-05" } }),
            )
            .is_ok()
        );
        assert!(
            validate_payload_schema(
                "/mcp",
                &json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": { "name": "aerie_search_assets", "arguments": { "query": "red", "limit": 20 } } }),
            )
            .is_ok()
        );
        assert!(
            validate_payload_schema(
                "/mcp",
                &json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": { "name": "aerie_search_assets", "arguments": { "limit": 101 } } }),
            )
            .is_err()
        );
        assert!(
            validate_payload_schema(
                "/mcp",
                &json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": { "name": "aerie_update_asset", "arguments": { "id": "asset", "shell": true } } }),
            )
            .is_err()
        );
        assert!(mcp_mutation_tool(&json!({
            "method": "tools/call",
            "params": { "name": "aerie_update_asset", "arguments": { "id": "asset" } }
        })));
        assert!(mcp_mutation_tool(&json!({
            "method": "tools/call",
            "params": { "name": "aerie_replace_file", "arguments": { "id": "asset", "path": "/tmp/a.png" } }
        })));
        assert!(
            validate_payload_schema(
                "/mcp",
                &json!({ "jsonrpc": "2.0", "id": 3, "method": "tools/call", "params": { "name": "aerie_replace_file", "arguments": { "id": "asset", "path": "/tmp/a.png" } } }),
            )
            .is_ok()
        );
        assert!(
            validate_payload_schema(
                "/mcp",
                &json!({ "jsonrpc": "2.0", "id": 3, "method": "tools/call", "params": { "name": "aerie_replace_file", "arguments": { "id": "asset" } } }),
            )
            .is_err()
        );
        assert!(!mcp_mutation_tool(&json!({
            "method": "tools/call",
            "params": { "name": "aerie_search_assets", "arguments": { "query": "red" } }
        })));
        assert_eq!(required_scope(&Method::Post, "/mcp"), ApiScope::Read);
        assert_eq!(
            required_scope(&Method::Post, "/api/v2/library/switch"),
            ApiScope::Admin
        );
        assert_eq!(
            required_scope(&Method::Post, "/api/v2/item/setCustomThumbnail"),
            ApiScope::Admin
        );
        assert_eq!(
            mcp_tool_required_scope(&json!({
                "method": "tools/call",
                "params": { "name": "aerie_import_paths", "arguments": { "paths": ["/tmp/a.png"] } }
            })),
            Some(ApiScope::Admin)
        );
        assert_eq!(
            mcp_tool_required_scope(&json!({
                "method": "tools/call",
                "params": { "name": "aerie_replace_file", "arguments": { "id": "asset", "path": "/tmp/a.png" } }
            })),
            Some(ApiScope::Admin)
        );
        assert_eq!(
            mcp_tool_required_scope(&json!({
                "method": "tools/call",
                "params": { "name": "aerie_update_asset", "arguments": { "id": "asset" } }
            })),
            Some(ApiScope::Mutate)
        );
        assert_eq!(
            mcp_tool_required_scope(&json!({
                "method": "tools/call",
                "params": { "name": "aerie_search_assets", "arguments": { "query": "red" } }
            })),
            None
        );
    }

    #[test]
    fn catalog_media_and_ai_payload_schemas_are_bounded() {
        assert!(
            validate_payload_schema(
                "/api/v2/item/crop",
                &json!({ "id": "asset", "x": 0, "y": 0, "width": 100, "height": 100 }),
            )
            .is_ok()
        );
        assert!(
            validate_payload_schema(
                "/api/v2/item/crop",
                &json!({ "id": "asset", "width": "100" }),
            )
            .is_err()
        );
        assert!(
            validate_payload_schema(
                "/api/v2/item/update",
                &json!({ "id": "asset", "notes": "", "order": { "folder": 2.5 } }),
            )
            .is_ok()
        );
        assert!(
            validate_payload_schema(
                "/api/v2/item/update",
                &json!({ "id": "asset", "order": { "folder": true } }),
            )
            .is_err()
        );
        assert!(
            validate_payload_schema(
                "/api/v2/smartFolder/create",
                &json!({ "name": "Images", "rules": [{ "field": "extension", "op": "equals", "value": "png" }] }),
            )
            .is_ok()
        );
        assert!(
            validate_payload_schema(
                "/api/v2/smartFolder/create",
                &json!({ "name": "Images", "rules": ["extension=png"] }),
            )
            .is_err()
        );
        assert!(
            validate_payload_schema(
                "/api/v2/aiSearch/searchByText",
                &json!({ "query": "red cube", "limit": 20 }),
            )
            .is_ok()
        );
        assert!(validate_payload_schema("/api/sync/full", &json!({ "x": 1 })).is_err());
        assert!(validate_payload_schema("/api/sync/full", &json!({})).is_ok());
    }

    #[test]
    fn sensitive_payload_schemas_reject_unknown_and_wrong_types() {
        assert!(
            validate_payload_schema(
                "/api/item/moveToTrash",
                &json!({ "ids": ["asset"], "shell": true }),
            )
            .is_err()
        );
        assert!(validate_payload_schema("/api/item/moveToTrash", &json!({ "ids": [1] })).is_err());
        assert!(
            validate_payload_schema("/api/item/moveToTrash", &json!({ "ids": ["asset"] })).is_ok()
        );
        assert!(
            validate_payload_schema(
                "/api/v2/item/replaceFile",
                &json!({ "id": "asset", "path": "/tmp/replacement.png" }),
            )
            .is_ok()
        );
        assert!(
            validate_payload_schema("/api/v2/item/replaceFile", &json!({ "id": "asset" }),)
                .is_err()
        );
        assert!(
            validate_payload_schema(
                "/api/v2/item/replaceFile",
                &json!({ "id": "asset", "path": "/tmp/replacement.png", "shell": true }),
            )
            .is_err()
        );
        assert_eq!(
            required_scope(&Method::Post, "/api/v2/item/replaceFile"),
            ApiScope::Admin
        );
        assert!(
            validate_payload_schema(
                "/api/v2/item/add",
                &json!({ "items": [{ "path": "/tmp/a.png", "command": "x" }] }),
            )
            .is_err()
        );
        assert!(
            validate_payload_schema(
                "/api/v2/item/add",
                &json!({ "items": [{ "path": "/tmp/a.png" }] }),
            )
            .is_ok()
        );
        assert!(
            validate_payload_schema(
                "/api/item/batchSave",
                &json!({ "items": [{ "id": "asset", "attribution": "Example Author", "license": "CC0-1.0" }] }),
            )
            .is_ok()
        );
        assert!(
            validate_payload_schema(
                "/api/item/batchSave",
                &json!({ "items": [{ "id": "asset", "license": 7 }] }),
            )
            .is_err()
        );
    }

    #[test]
    fn folder_lock_sessions_are_scoped_and_folder_scope_handles_children() {
        let session = format!("unit-session-{}", uuid::Uuid::new_v4());
        mark_folder_unlocked(&session, "Protected/Inner");
        assert!(session_has_unlocked(&session, "Protected/Inner"));
        assert!(!session_has_unlocked("other-session", "Protected/Inner"));
        assert!(folder_is_within("Protected/Inner", "Protected/Inner"));
        assert!(folder_is_within("Protected/Inner/Deep", "Protected/Inner"));
        assert!(!folder_is_within("Protected", "Protected/Inner"));
        assert!(!folder_is_within("ProtectedOther", "Protected"));
        if let Ok(mut store) = folder_unlock_store().lock() {
            store.remove(&session);
        }
    }

    #[test]
    fn folder_password_changes_require_admin_current_password_and_explicit_remove() {
        use crate::model::FolderEntry;
        let hash = crate::folder_security::hash_password("synthetic-current").unwrap();
        let entries = vec![
            FolderEntry {
                id: "protected-id".into(),
                name: "Protected".into(),
                parent: None,
                tags: Vec::new(),
                password: Some(hash.clone()),
                password_tips: Some("hint".into()),
                cover_id: None,
                order_by: None,
                sort_increase: None,
            },
            FolderEntry {
                id: "inner-id".into(),
                name: "Protected/Inner".into(),
                parent: Some("Protected".into()),
                tags: Vec::new(),
                password: None,
                password_tips: None,
                cover_id: None,
                order_by: None,
                sort_increase: None,
            },
            FolderEntry {
                id: "open-id".into(),
                name: "Open".into(),
                parent: None,
                tags: Vec::new(),
                password: None,
                password_tips: None,
                cover_id: None,
                order_by: None,
                sort_increase: None,
            },
        ];
        let session = format!("unit-session-{}", uuid::Uuid::new_v4());
        // Extension/Mutate token cannot clear, change, set, or unlock a locked folder.
        assert!(
            authorize_folder_update(
                &entries,
                "Protected",
                &json!({"password": ""}),
                ApiScope::Mutate,
                &session
            )
            .is_err()
        );
        assert!(
            authorize_folder_update(
                &entries,
                "Protected",
                &json!({"removePassword": true, "currentPassword": "synthetic-current"}),
                ApiScope::Mutate,
                &session
            )
            .is_err()
        );
        assert!(
            authorize_folder_update(
                &entries,
                "Protected",
                &json!({"password": "new-pass", "currentPassword": "synthetic-current"}),
                ApiScope::Mutate,
                &session
            )
            .is_err()
        );
        assert!(
            authorize_folder_update(
                &entries,
                "Open",
                &json!({"password": "new-pass"}),
                ApiScope::Mutate,
                &session
            )
            .is_err()
        );
        assert_eq!(
            required_scope(&Method::Post, "/api/v2/folder/unlock"),
            ApiScope::Admin
        );
        assert_eq!(
            required_scope(&Method::Post, "/api/v2/library/icon"),
            ApiScope::Read
        );
        assert_eq!(
            required_scope(&Method::Post, "/api/v2/smartFolder/getRules"),
            ApiScope::Read
        );
        assert_eq!(
            required_scope(&Method::Post, "/api/folder/unlock"),
            ApiScope::Admin
        );
        // Admin/Master still needs explicit current password and cannot use empty password as clear.
        assert!(
            authorize_folder_update(
                &entries,
                "Protected",
                &json!({"password": ""}),
                ApiScope::Admin,
                &session
            )
            .is_err()
        );
        assert!(
            authorize_folder_update(
                &entries,
                "Protected",
                &json!({"removePassword": true}),
                ApiScope::Admin,
                &session
            )
            .is_err()
        );
        assert!(
            authorize_folder_update(
                &entries,
                "Protected",
                &json!({"removePassword": true, "currentPassword": "wrong"}),
                ApiScope::Admin,
                &session
            )
            .is_err()
        );
        assert!(
            authorize_folder_update(
                &entries,
                "Protected",
                &json!({"password": "new-pass", "currentPassword": "wrong"}),
                ApiScope::Admin,
                &session
            )
            .is_err()
        );
        assert!(authorize_folder_update(&entries, "Protected", &json!({"removePassword": true, "password": "new-pass", "currentPassword": "synthetic-current"}), ApiScope::Admin, &session).is_err());
        // Correct admin + current password allows explicit remove/change.
        assert!(
            authorize_folder_update(
                &entries,
                "Protected",
                &json!({"removePassword": true, "currentPassword": "synthetic-current"}),
                ApiScope::Admin,
                &session
            )
            .is_ok()
        );
        assert!(
            authorize_folder_update(
                &entries,
                "Protected",
                &json!({"password": "new-pass", "currentPassword": "synthetic-current"}),
                ApiScope::Admin,
                &session
            )
            .is_ok()
        );
        // Admin can protect an unprotected folder; changing a nested child requires ancestor secret.
        assert!(
            authorize_folder_update(
                &entries,
                "Open",
                &json!({"password": "new-pass"}),
                ApiScope::Admin,
                &session
            )
            .is_ok()
        );
        assert!(
            authorize_folder_update(
                &entries,
                "Protected/Inner",
                &json!({"removePassword": true, "currentPassword": "wrong"}),
                ApiScope::Admin,
                &session
            )
            .is_err()
        );
        // Locked metadata changes require Admin/session unlock and are denied to extension/Mutate.
        assert!(
            authorize_folder_update(
                &entries,
                "Protected/Inner",
                &json!({"newName": "Protected/Renamed"}),
                ApiScope::Mutate,
                &session
            )
            .is_err()
        );
        assert!(
            authorize_folder_update(
                &entries,
                "Protected/Inner",
                &json!({"tags": ["x"]}),
                ApiScope::Mutate,
                &session
            )
            .is_err()
        );
        assert!(
            authorize_folder_update(
                &entries,
                "Protected/Inner",
                &json!({"newName": "Protected/Renamed"}),
                ApiScope::Admin,
                &session
            )
            .is_err()
        );
        mark_folder_unlocked(&session, "Protected");
        assert!(
            authorize_folder_update(
                &entries,
                "Protected/Inner",
                &json!({"newName": "Protected/Renamed"}),
                ApiScope::Admin,
                &session
            )
            .is_ok()
        );
        assert!(
            authorize_folder_update(
                &entries,
                "Open",
                &json!({"newName": "Open2"}),
                ApiScope::Mutate,
                &session
            )
            .is_ok()
        );
        if let Ok(mut store) = folder_unlock_store().lock() {
            store.remove(&session);
        }
    }

    #[test]
    fn plugin_host_contract_uses_get_for_rules_and_blob_fetch_for_icon() {
        let js = plugin_host_javascript();
        assert!(js.contains(
            "request(`/api/v2/smartFolder/getRules?id=${encodeURIComponent(id || '')}`)"
        ));
        assert!(!js.contains("request('/api/v2/smartFolder/getRules', { method: 'POST'"));
        assert!(js.contains("async icon(libraryPath)"));
        assert!(
            js.contains(
                "/api/v2/library/icon?libraryPath=${encodeURIComponent(libraryPath || '')}"
            )
        );
        assert!(js.contains("return response.blob();"));
        assert!(!js.contains("request('/api/v2/library/icon', { method: 'POST'"));
    }
}
