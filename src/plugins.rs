use anyhow::{Context as _, Result, bail};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::io::Read as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;
use wait_timeout::ChildExt as _;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ThumbnailHook {
    pub plugin_directory: PathBuf,
    pub script: PathBuf,
    pub size: Option<u32>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreviewPageHook {
    pub plugin_id: String,
    pub plugin_name: String,
    pub path: String,
    pub directory_name: String,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PluginThumbnailResult {
    pub width: Option<u32>,
    pub height: Option<u32>,
}

const MAX_PLUGIN_THUMBNAIL_BYTES: u64 = 32 * 1024 * 1024;

struct HookStagingDirectory(PathBuf);

impl HookStagingDirectory {
    fn create() -> std::io::Result<Self> {
        let path = std::env::temp_dir().join(format!(
            "aerie-plugin-hook-{}-{}",
            std::process::id(),
            uuid::Uuid::new_v4()
        ));
        std::fs::create_dir_all(&path)?;
        Ok(Self(path))
    }
}

impl Drop for HookStagingDirectory {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn resolve_executable(program: &std::ffi::OsStr) -> Option<PathBuf> {
    let program_path = Path::new(program);
    if program_path.components().count() > 1 {
        return program_path.canonicalize().ok();
    }
    std::env::var_os("PATH").and_then(|path| {
        std::env::split_paths(&path)
            .map(|directory| directory.join(program))
            .find(|candidate| candidate.is_file())
            .and_then(|candidate| candidate.canonicalize().ok())
    })
}

pub fn plugins_root() -> PathBuf {
    if let Some(path) = std::env::var_os("AERIE_PLUGIN_ROOT") {
        return PathBuf::from(path);
    }
    dirs::data_dir()
        .unwrap_or_else(std::env::temp_dir)
        .join("aerie")
        .join("plugins")
}

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct PluginPolicy {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub thumbnail_hook: bool,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct PluginSettings {
    #[serde(default)]
    pub plugins: std::collections::BTreeMap<String, PluginPolicy>,
}

pub fn plugin_settings_path() -> PathBuf {
    dirs::data_dir()
        .unwrap_or_else(std::env::temp_dir)
        .join("aerie")
        .join("plugin-security.json")
}

pub fn load_plugin_settings() -> PluginSettings {
    let mut settings = std::fs::read_to_string(plugin_settings_path())
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default();
    if migrate_legacy_policy_identities(&mut settings) {
        let _ = save_plugin_settings(&settings);
    }
    settings
}

fn migrate_legacy_policy_identities(settings: &mut PluginSettings) -> bool {
    migrate_legacy_policy_identities_in_root(settings, &plugins_root())
}

fn migrate_legacy_policy_identities_in_root(settings: &mut PluginSettings, root: &Path) -> bool {
    let mut migrated = false;
    let Ok(entries) = std::fs::read_dir(root) else {
        return false;
    };
    let mut legacy_identities = Vec::new();
    for directory in entries
        .filter_map(std::result::Result::ok)
        .map(|entry| entry.path())
        .filter(|directory| directory.is_dir())
    {
        let Some(directory_name) = directory
            .file_name()
            .map(|name| name.to_string_lossy().to_string())
        else {
            continue;
        };
        let manifest_identity = plugin_identity(&directory);
        if manifest_identity == directory_name {
            continue;
        }
        if let Some(policy) = settings.plugins.get(&manifest_identity).copied() {
            if let std::collections::btree_map::Entry::Vacant(e) =
                settings.plugins.entry(directory_name)
            {
                e.insert(policy);
                migrated = true;
            }
            legacy_identities.push(manifest_identity);
        }
    }
    for identity in legacy_identities {
        migrated |= settings.plugins.remove(&identity).is_some();
    }
    migrated
}

pub fn save_plugin_settings(settings: &PluginSettings) -> std::io::Result<()> {
    let path = plugin_settings_path();
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let temporary = path.with_extension("json.tmp");
    std::fs::write(&temporary, serde_json::to_vec_pretty(settings)?)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        std::fs::set_permissions(&temporary, std::fs::Permissions::from_mode(0o600))?;
    }
    std::fs::rename(temporary, path)
}

pub fn plugin_identity(directory: &Path) -> String {
    let directory_name = directory
        .file_name()
        .map(|name| name.to_string_lossy().to_string())
        .unwrap_or_else(|| "plugin".into());
    std::fs::read_to_string(directory.join("manifest.json"))
        .ok()
        .and_then(|text| serde_json::from_str::<Value>(&text).ok())
        .and_then(|manifest| {
            manifest
                .get("id")
                .and_then(Value::as_str)
                .map(str::to_string)
        })
        .unwrap_or(directory_name)
}

pub fn policy_for_plugin_id(plugin_id: &str) -> PluginPolicy {
    load_plugin_settings()
        .plugins
        .get(plugin_id)
        .copied()
        .unwrap_or_default()
}

pub fn policy_for_directory(directory: &Path) -> PluginPolicy {
    let directory_name = directory
        .file_name()
        .map(|name| name.to_string_lossy().to_string())
        .unwrap_or_else(|| "plugin".into());
    policy_for_plugin_id(&directory_name)
}

pub fn set_plugin_policy(plugin_id: &str, policy: PluginPolicy) -> std::io::Result<()> {
    let mut settings = load_plugin_settings();
    settings.plugins.insert(plugin_id.to_string(), policy);
    save_plugin_settings(&settings)
}

pub fn manifest_declares_thumbnail_hook(manifest: &Value) -> bool {
    manifest
        .get("aerie")
        .and_then(|aerie| aerie.get("capabilities"))
        .or_else(|| manifest.get("capabilities"))
        .and_then(Value::as_array)
        .is_some_and(|capabilities| {
            capabilities.iter().any(|capability| {
                capability.as_str().is_some_and(|capability| {
                    capability == "thumbnail-hook" || capability == "thumbnailHook"
                })
            })
        })
}

pub fn thumbnail_hook_for_extension(extension: &str) -> Option<ThumbnailHook> {
    thumbnail_hook_in_root(&plugins_root(), extension)
}

fn thumbnail_hook_in_root(root: &Path, extension: &str) -> Option<ThumbnailHook> {
    thumbnail_hook_in_root_with_policy(root, extension, policy_for_directory)
}

fn thumbnail_hook_in_root_with_policy(
    root: &Path,
    extension: &str,
    policy: impl Fn(&Path) -> PluginPolicy,
) -> Option<ThumbnailHook> {
    let extension = extension.to_ascii_lowercase();
    for entry in std::fs::read_dir(root)
        .ok()?
        .filter_map(std::result::Result::ok)
    {
        let directory = entry.path();
        if !directory.is_dir() {
            continue;
        }
        let manifest_path = directory.join("manifest.json");
        let Ok(manifest_text) = std::fs::read_to_string(manifest_path) else {
            continue;
        };
        let Ok(manifest) = serde_json::from_str::<Value>(&manifest_text) else {
            continue;
        };
        let plugin_policy = policy(&directory);
        if !plugin_policy.enabled
            || !plugin_policy.thumbnail_hook
            || !manifest_declares_thumbnail_hook(&manifest)
        {
            continue;
        }
        let Some(preview) = manifest.get("preview").and_then(Value::as_object) else {
            continue;
        };
        for (extensions, config) in preview {
            let matches_extension = extensions
                .split(',')
                .map(|part| part.trim().trim_start_matches('.').to_ascii_lowercase())
                .any(|part| part == extension);
            if !matches_extension {
                continue;
            }
            let Some(thumbnail) = config.get("thumbnail").and_then(Value::as_object) else {
                continue;
            };
            let Some(relative) = thumbnail.get("path").and_then(Value::as_str) else {
                continue;
            };
            let Some(script) = safe_plugin_file(&directory, relative) else {
                continue;
            };
            if script.is_file() {
                return Some(ThumbnailHook {
                    plugin_directory: directory,
                    script,
                    size: thumbnail
                        .get("size")
                        .and_then(Value::as_u64)
                        .and_then(|size| u32::try_from(size).ok()),
                });
            }
        }
    }
    None
}

fn safe_plugin_file(directory: &Path, relative: &str) -> Option<PathBuf> {
    let relative_path = Path::new(relative);
    if relative_path.is_absolute()
        || relative_path
            .components()
            .any(|component| !matches!(component, std::path::Component::Normal(_)))
    {
        return None;
    }
    let canonical_directory = directory.canonicalize().ok()?;
    let canonical_file = directory.join(relative_path).canonicalize().ok()?;
    (canonical_file.starts_with(&canonical_directory) && canonical_file.is_file())
        .then_some(canonical_file)
}

pub fn preview_page_for_extension(extension: &str, mode: &str) -> Option<PreviewPageHook> {
    preview_page_in_root(&plugins_root(), extension, mode)
}

fn preview_page_in_root(root: &Path, extension: &str, mode: &str) -> Option<PreviewPageHook> {
    preview_page_in_root_with_policy(root, extension, mode, policy_for_directory)
}

fn preview_page_in_root_with_policy(
    root: &Path,
    extension: &str,
    mode: &str,
    policy: impl Fn(&Path) -> PluginPolicy,
) -> Option<PreviewPageHook> {
    let extension = extension.to_ascii_lowercase();
    for entry in std::fs::read_dir(root)
        .ok()?
        .filter_map(std::result::Result::ok)
    {
        let directory = entry.path();
        if !directory.is_dir() {
            continue;
        }
        let manifest_path = directory.join("manifest.json");
        let Ok(manifest_text) = std::fs::read_to_string(manifest_path) else {
            continue;
        };
        let Ok(manifest) = serde_json::from_str::<Value>(&manifest_text) else {
            continue;
        };
        if !policy(&directory).enabled {
            continue;
        }
        let Some(preview) = manifest.get("preview").and_then(Value::as_object) else {
            continue;
        };
        for (extensions, config) in preview {
            let matches_extension = extensions
                .split(',')
                .map(|part| part.trim().trim_start_matches('.').to_ascii_lowercase())
                .any(|part| part == extension);
            if !matches_extension {
                continue;
            }
            let Some(relative) = config
                .get(mode)
                .and_then(|page| page.get("path"))
                .and_then(Value::as_str)
            else {
                continue;
            };
            if safe_plugin_file(&directory, relative).is_none() {
                continue;
            }
            let directory_name = directory
                .file_name()
                .map(|name| name.to_string_lossy().to_string())
                .unwrap_or_else(|| "plugin".into());
            return Some(PreviewPageHook {
                plugin_id: manifest
                    .get("id")
                    .and_then(Value::as_str)
                    .unwrap_or(&directory_name)
                    .to_string(),
                plugin_name: manifest
                    .get("name")
                    .and_then(Value::as_str)
                    .unwrap_or(&directory_name)
                    .to_string(),
                path: relative.trim_start_matches('/').to_string(),
                directory_name,
            });
        }
    }
    None
}

pub fn plugin_preview_thumbnail(
    source: &Path,
    destination: &Path,
    extension: &str,
    item_name: &str,
) -> Result<PluginThumbnailResult> {
    let hook = thumbnail_hook_for_extension(extension)
        .ok_or_else(|| anyhow::anyhow!("no plugin thumbnail hook registered"))?;
    run_thumbnail_hook(&hook, source, destination, extension, item_name)
}

fn run_thumbnail_hook(
    hook: &ThumbnailHook,
    source: &Path,
    destination: &Path,
    extension: &str,
    item_name: &str,
) -> Result<PluginThumbnailResult> {
    run_thumbnail_hook_with_timeout(hook, source, destination, extension, item_name, 15_000)
}

fn regular_file_bytes_in_tree(root: &Path) -> u64 {
    walkdir::WalkDir::new(root)
        .follow_links(false)
        .into_iter()
        .filter_map(std::result::Result::ok)
        .filter(|entry| entry.file_type().is_file())
        .filter_map(|entry| entry.metadata().ok())
        .map(|metadata| metadata.len())
        .sum()
}

fn expected_thumbnail_format(path: &Path) -> Option<image::ImageFormat> {
    match path
        .extension()
        .and_then(|extension| extension.to_str())
        .map(|extension| extension.to_ascii_lowercase())
        .as_deref()
    {
        Some("jpg" | "jpeg") => Some(image::ImageFormat::Jpeg),
        Some("png") => Some(image::ImageFormat::Png),
        Some("webp") => Some(image::ImageFormat::WebP),
        Some("gif") => Some(image::ImageFormat::Gif),
        Some("bmp") => Some(image::ImageFormat::Bmp),
        Some("ico") => Some(image::ImageFormat::Ico),
        _ => None,
    }
}

fn validate_plugin_thumbnail_output(path: &Path) -> Result<()> {
    const MAX_DIMENSION: u32 = 8_192;
    const MAX_PIXELS: u64 = 16_777_216;
    let bytes = std::fs::read(path)?;
    if bytes.is_empty() || bytes.len() as u64 > MAX_PLUGIN_THUMBNAIL_BYTES {
        bail!("plugin thumbnail hook output has invalid size");
    }
    let actual_format = image::guess_format(&bytes)
        .map_err(|_| anyhow::anyhow!("plugin thumbnail hook output is not a recognized image"))?;
    let (width, height) = image::ImageReader::new(std::io::Cursor::new(bytes.as_slice()))
        .with_guessed_format()?
        .into_dimensions()?;
    if width == 0
        || height == 0
        || width > MAX_DIMENSION
        || height > MAX_DIMENSION
        || u64::from(width) * u64::from(height) > MAX_PIXELS
    {
        bail!("plugin thumbnail hook output dimensions are outside safe bounds");
    }
    let expected_format = expected_thumbnail_format(path)
        .ok_or_else(|| anyhow::anyhow!("plugin thumbnail destination extension is unsupported"))?;
    if actual_format != expected_format {
        image::load_from_memory(&bytes)?.save(path)?;
    }
    Ok(())
}

fn expose_system_runtime_path(command: &mut Command, path: &str, target: &str) {
    let Ok(metadata) = std::fs::symlink_metadata(path) else {
        return;
    };
    if metadata.file_type().is_symlink() {
        command.arg("--symlink").arg(target).arg(path);
    } else if metadata.is_dir() {
        command.arg("--ro-bind").arg(path).arg(path);
    }
}

fn run_thumbnail_hook_with_timeout(
    hook: &ThumbnailHook,
    source: &Path,
    destination: &Path,
    extension: &str,
    item_name: &str,
    timeout_ms: u64,
) -> Result<PluginThumbnailResult> {
    let node = std::env::var_os("AERIE_NODE").unwrap_or_else(|| "node".into());
    let item = json!({
        "name": item_name,
        "ext": extension,
        "width": 0,
        "height": 0,
    });
    let runner = r#"
const [hookPath, src, dest, itemJson] = process.argv.slice(1);
const item = JSON.parse(itemJson);
(async () => {
  const loaded = require(hookPath);
  const hook = typeof loaded === 'function' ? loaded : loaded.default;
  if (typeof hook !== 'function') throw new Error('thumbnail hook does not export a function');
  const result = await hook({ src, dest, item });
  process.stdout.write(JSON.stringify(result || item));
})().catch(error => {
  console.error(error && error.stack ? error.stack : String(error));
  process.exit(1);
});
"#;
    let explicit_unsafe_unsandboxed =
        std::env::var("AERIE_ALLOW_UNSANDBOXED_PLUGIN_HOOKS").is_ok_and(|value| value == "1");
    let bubblewrap_available = Command::new("bwrap")
        .arg("--version")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|status| status.success());
    let sandboxed = !explicit_unsafe_unsandboxed;
    if sandboxed && !bubblewrap_available {
        bail!(
            "plugin thumbnail sandbox requires bubblewrap; install bubblewrap or set AERIE_ALLOW_UNSANDBOXED_PLUGIN_HOOKS=1 to explicitly permit unsafe supervised execution"
        );
    }

    let canonical_plugin = hook.plugin_directory.canonicalize()?;
    let canonical_script = hook.script.canonicalize()?;
    let script_relative = canonical_script
        .strip_prefix(&canonical_plugin)
        .context("plugin thumbnail hook escaped its plugin directory")?
        .to_path_buf();
    let canonical_source = source
        .canonicalize()
        .context("plugin thumbnail source is unavailable")?;
    if !canonical_source.is_file() {
        bail!("plugin thumbnail source is not a regular file");
    }

    let staging = sandboxed.then(HookStagingDirectory::create).transpose()?;
    let output_name = destination
        .file_name()
        .ok_or_else(|| anyhow::anyhow!("plugin thumbnail destination has no file name"))?
        .to_os_string();
    let input_name = canonical_source
        .file_name()
        .ok_or_else(|| anyhow::anyhow!("plugin thumbnail source has no file name"))?
        .to_os_string();
    let execution_destination = if let Some(staging) = staging.as_ref() {
        staging.0.join("output").join(&output_name)
    } else {
        destination.to_path_buf()
    };
    if let Some(parent) = execution_destination.parent() {
        std::fs::create_dir_all(parent)?;
    }

    let mut command = if sandboxed {
        let staging = staging.as_ref().expect("sandbox staging exists");
        let canonical_node = resolve_executable(&node).ok_or_else(|| {
            anyhow::anyhow!("Node.js executable is unavailable for plugin sandbox")
        })?;
        let sandbox_script = Path::new("/tmp/plugin").join(&script_relative);
        let sandbox_source = Path::new("/tmp/input").join(&input_name);
        let sandbox_destination = Path::new("/tmp/output").join(&output_name);
        let mut command = Command::new("bwrap");
        command
            .env_clear()
            .arg("--unshare-all")
            .arg("--die-with-parent")
            .arg("--new-session");
        command.arg("--ro-bind").arg("/usr").arg("/usr");
        expose_system_runtime_path(&mut command, "/bin", "usr/bin");
        expose_system_runtime_path(&mut command, "/lib", "usr/lib");
        expose_system_runtime_path(&mut command, "/lib64", "usr/lib64");
        command
            .arg("--tmpfs")
            .arg("/home")
            .arg("--tmpfs")
            .arg("/run")
            .arg("--tmpfs")
            .arg("/tmp")
            .arg("--tmpfs")
            .arg("/proc")
            .arg("--tmpfs")
            .arg("/sys")
            .arg("--dev")
            .arg("/dev")
            .arg("--ro-bind")
            .arg(&canonical_node)
            .arg("/tmp/node")
            .arg("--ro-bind")
            .arg(&canonical_plugin)
            .arg("/tmp/plugin")
            .arg("--dir")
            .arg("/tmp/input")
            .arg("--ro-bind")
            .arg(&canonical_source)
            .arg(&sandbox_source)
            .arg("--bind")
            .arg(staging.0.join("output"))
            .arg("/tmp/output")
            .arg("--chdir")
            .arg("/tmp/plugin")
            .arg("--setenv")
            .arg("PATH")
            .arg("/tmp")
            .arg("--setenv")
            .arg("HOME")
            .arg("/tmp/plugin")
            .arg("--setenv")
            .arg("NO_COLOR")
            .arg("1")
            .arg("/tmp/node")
            .arg("-e")
            .arg(runner)
            .arg(sandbox_script)
            .arg(sandbox_source)
            .arg(sandbox_destination)
            .arg(item.to_string());
        command
    } else {
        let mut command = Command::new(&node);
        command
            .arg("-e")
            .arg(runner)
            .arg(&hook.script)
            .arg(source)
            .arg(&execution_destination)
            .arg(item.to_string())
            .current_dir(&hook.plugin_directory)
            .env_clear()
            .env("PATH", "/usr/local/bin:/usr/bin:/bin")
            .env("HOME", &hook.plugin_directory)
            .env("NO_COLOR", "1");
        command
    };
    command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(unix)]
    unsafe {
        use std::os::unix::process::CommandExt as _;
        // SAFETY: the child only invokes the async-signal-safe setpgid/setrlimit syscalls before exec;
        // it does not touch memory shared with the parent.
        command.pre_exec(|| {
            if libc::setpgid(0, 0) != 0 {
                return Err(std::io::Error::last_os_error());
            }
            let limits = [
                (libc::RLIMIT_FSIZE, MAX_PLUGIN_THUMBNAIL_BYTES),
                (libc::RLIMIT_CPU, 20),
                (libc::RLIMIT_NOFILE, 128),
                (libc::RLIMIT_CORE, 0),
            ];
            for (resource, value) in limits {
                let limit = libc::rlimit {
                    rlim_cur: value,
                    rlim_max: value,
                };
                if libc::setrlimit(resource, &limit) != 0 {
                    return Err(std::io::Error::last_os_error());
                }
            }
            Ok(())
        });
    }
    let mut child = command
        .spawn()
        .context("start Node.js plugin thumbnail hook")?;
    const MAX_OUTPUT_BYTES: u64 = 64 * 1024;
    let stdout_reader = child.stdout.take().map(|mut pipe| {
        std::thread::spawn(move || {
            let mut bytes = Vec::new();
            let _ = pipe
                .by_ref()
                .take(MAX_OUTPUT_BYTES + 1)
                .read_to_end(&mut bytes);
            bytes.truncate(MAX_OUTPUT_BYTES as usize);
            bytes
        })
    });
    let stderr_reader = child.stderr.take().map(|mut pipe| {
        std::thread::spawn(move || {
            let mut bytes = Vec::new();
            let _ = pipe
                .by_ref()
                .take(MAX_OUTPUT_BYTES + 1)
                .read_to_end(&mut bytes);
            bytes.truncate(MAX_OUTPUT_BYTES as usize);
            bytes
        })
    });
    let status = match child
        .wait_timeout(Duration::from_millis(timeout_ms))
        .context("wait for plugin thumbnail hook")?
    {
        Some(status) => status,
        None => {
            #[cfg(unix)]
            unsafe {
                // SAFETY: the negative PID targets only the process group created for this child.
                libc::kill(-(child.id() as i32), libc::SIGKILL);
            }
            let _ = child.kill();
            let _ = child.wait();
            let _ = stdout_reader.map(std::thread::JoinHandle::join);
            let _ = stderr_reader.map(std::thread::JoinHandle::join);
            bail!("plugin thumbnail hook timed out");
        }
    };
    let stdout = stdout_reader
        .map(std::thread::JoinHandle::join)
        .transpose()
        .unwrap_or_default()
        .unwrap_or_default();
    let stderr = stderr_reader
        .map(std::thread::JoinHandle::join)
        .transpose()
        .unwrap_or_default()
        .unwrap_or_default();
    if !status.success() {
        bail!(
            "plugin thumbnail hook failed: {}",
            String::from_utf8_lossy(&stderr)
                .lines()
                .next()
                .unwrap_or("unknown error")
        );
    }
    if !execution_destination.is_file() {
        bail!("plugin thumbnail hook did not create a thumbnail");
    }
    validate_plugin_thumbnail_output(&execution_destination)?;
    if sandboxed {
        let metadata = std::fs::symlink_metadata(&execution_destination)?;
        if !metadata.file_type().is_file() {
            bail!("plugin thumbnail hook output is not a regular file");
        }
        if metadata.len() > MAX_PLUGIN_THUMBNAIL_BYTES
            || execution_destination.parent().is_some_and(|output| {
                regular_file_bytes_in_tree(output) > MAX_PLUGIN_THUMBNAIL_BYTES
            })
        {
            bail!("plugin thumbnail hook output is too large");
        }
        let temporary_destination = destination.with_file_name(format!(
            ".{}.tmp",
            destination
                .file_name()
                .map(|name| name.to_string_lossy().to_string())
                .unwrap_or_else(|| "thumbnail".into())
        ));
        let copy_result = std::fs::copy(&execution_destination, &temporary_destination)
            .and_then(|_| std::fs::rename(&temporary_destination, destination));
        if copy_result.is_err() {
            let _ = std::fs::remove_file(&temporary_destination);
        }
        copy_result?;
    }
    let stdout = String::from_utf8_lossy(&stdout);
    let result = stdout
        .lines()
        .rev()
        .find_map(|line| serde_json::from_str::<Value>(line).ok());
    Ok(PluginThumbnailResult {
        width: result
            .as_ref()
            .and_then(|value| value.get("width"))
            .and_then(Value::as_u64)
            .and_then(|width| u32::try_from(width).ok()),
        height: result
            .as_ref()
            .and_then(|value| value.get("height"))
            .and_then(Value::as_u64)
            .and_then(|height| u32::try_from(height).ok()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn permissive_policy(_: &Path) -> PluginPolicy {
        PluginPolicy {
            enabled: true,
            thumbnail_hook: true,
        }
    }

    fn denied_policy(_: &Path) -> PluginPolicy {
        PluginPolicy::default()
    }

    #[test]
    fn discovers_comma_separated_preview_thumbnail_hooks() {
        let root =
            std::env::temp_dir().join(format!("aerie-plugin-hook-test-{}", std::process::id()));
        let plugin = root.join("preview-test");
        std::fs::create_dir_all(plugin.join("thumbnail")).unwrap();
        std::fs::write(
            plugin.join("manifest.json"),
            r#"{"aerie":{"capabilities":["thumbnail-hook"]},"preview":{"foo, bar":{"thumbnail":{"path":"thumbnail/test.js","size":400}}}}"#,
        )
        .unwrap();
        std::fs::write(
            plugin.join("thumbnail").join("test.js"),
            "module.exports = async () => {}",
        )
        .unwrap();
        let hook = thumbnail_hook_in_root_with_policy(&root, "bar", permissive_policy).unwrap();
        assert_eq!(hook.size, Some(400));
        assert!(hook.script.ends_with("test.js"));
        assert!(thumbnail_hook_in_root_with_policy(&root, "baz", permissive_policy).is_none());
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn discovers_preview_page_hooks() {
        let root =
            std::env::temp_dir().join(format!("aerie-plugin-page-test-{}", std::process::id()));
        let plugin = root.join("preview-test");
        std::fs::create_dir_all(plugin.join("viewer")).unwrap();
        std::fs::write(
            plugin.join("manifest.json"),
            r#"{"id":"preview-id","name":"Preview Test","preview":{"foo,bar":{"viewer":{"path":"viewer/test.html"}}}}"#,
        )
        .unwrap();
        std::fs::write(plugin.join("viewer").join("test.html"), "<html></html>").unwrap();
        let hook =
            preview_page_in_root_with_policy(&root, "bar", "viewer", permissive_policy).unwrap();
        assert_eq!(hook.plugin_id, "preview-id");
        assert_eq!(hook.path, "viewer/test.html");
        assert!(
            preview_page_in_root_with_policy(&root, "bar", "inspector", permissive_policy)
                .is_none()
        );
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn rejects_thumbnail_hook_path_traversal() {
        let root = std::env::temp_dir().join(format!(
            "aerie-plugin-hook-traversal-test-{}",
            std::process::id()
        ));
        let plugin = root.join("preview-test");
        std::fs::create_dir_all(&plugin).unwrap();
        std::fs::write(
            plugin.join("manifest.json"),
            r#"{"preview":{"foo":{"thumbnail":{"path":"../outside.js"}}}}"#,
        )
        .unwrap();
        assert!(thumbnail_hook_in_root_with_policy(&root, "foo", permissive_policy).is_none());
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn denies_hooks_without_explicit_policy_or_declared_capability() {
        let root =
            std::env::temp_dir().join(format!("aerie-plugin-denied-test-{}", std::process::id()));
        let plugin = root.join("preview-test");
        std::fs::create_dir_all(plugin.join("thumbnail")).unwrap();
        std::fs::write(
            plugin.join("manifest.json"),
            r#"{"aerie":{"capabilities":["thumbnail-hook"]},"preview":{"foo":{"thumbnail":{"path":"thumbnail/test.js"}}}}"#,
        )
        .unwrap();
        std::fs::write(
            plugin.join("thumbnail").join("test.js"),
            "module.exports = async () => {}",
        )
        .unwrap();
        assert!(thumbnail_hook_in_root_with_policy(&root, "foo", denied_policy).is_none());
        std::fs::write(
            plugin.join("manifest.json"),
            r#"{"preview":{"foo":{"thumbnail":{"path":"thumbnail/test.js"}}}}"#,
        )
        .unwrap();
        assert!(thumbnail_hook_in_root_with_policy(&root, "foo", permissive_policy).is_none());
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn rejects_thumbnail_hook_symlink_escape_after_canonicalization() {
        let root =
            std::env::temp_dir().join(format!("aerie-plugin-link-test-{}", std::process::id()));
        let plugin = root.join("preview-test");
        let outside = root.join("outside.js");
        std::fs::create_dir_all(&plugin).unwrap();
        std::fs::write(&outside, "module.exports = async () => {}").unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(&outside, plugin.join("linked.js")).unwrap();
        std::fs::write(
            plugin.join("manifest.json"),
            r#"{"aerie":{"capabilities":["thumbnail-hook"]},"preview":{"foo":{"thumbnail":{"path":"linked.js"}}}}"#,
        )
        .unwrap();
        #[cfg(unix)]
        assert!(thumbnail_hook_in_root_with_policy(&root, "foo", permissive_policy).is_none());
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn migrates_legacy_manifest_policy_ids_to_directory_keys() {
        let root = std::env::temp_dir().join(format!(
            "aerie-plugin-policy-migration-test-{}",
            std::process::id()
        ));
        for directory in ["alpha", "beta"] {
            std::fs::create_dir_all(root.join(directory)).unwrap();
            std::fs::write(
                root.join(directory).join("manifest.json"),
                r#"{"id":"shared-manifest-id"}"#,
            )
            .unwrap();
        }
        let mut settings = PluginSettings::default();
        settings.plugins.insert(
            "shared-manifest-id".into(),
            PluginPolicy {
                enabled: true,
                thumbnail_hook: true,
            },
        );
        settings
            .plugins
            .insert("alpha".into(), PluginPolicy::default());
        assert!(migrate_legacy_policy_identities_in_root(
            &mut settings,
            &root
        ));
        assert!(!settings.plugins.contains_key("shared-manifest-id"));
        assert_eq!(
            settings.plugins.get("alpha"),
            Some(&PluginPolicy::default())
        );
        assert_eq!(
            settings.plugins.get("beta"),
            Some(&PluginPolicy {
                enabled: true,
                thumbnail_hook: true,
            })
        );
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn sandboxed_thumbnail_hook_writes_bounded_output_without_home_access() {
        if Command::new("bwrap")
            .arg("--version")
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_err()
        {
            return;
        }
        let root = std::env::temp_dir().join(format!(
            "aerie-plugin-sandbox-success-test-{}",
            std::process::id()
        ));
        std::fs::create_dir_all(&root).unwrap();
        let script = root.join("hook.js");
        std::fs::write(
            &script,
            r#"module.exports = async ({ dest }) => {
  const fs = require('fs');
  if (fs.existsSync('/home') && fs.readdirSync('/home').length !== 0) throw new Error('home is visible');
  if (fs.existsSync('/etc/passwd')) throw new Error('system filesystem is visible');
  await new Promise((resolve, reject) => {
    const socket = require('net').connect(80, '1.1.1.1');
    socket.once('connect', () => reject(new Error('network is available')));
    socket.once('error', () => resolve());
    setTimeout(() => reject(new Error('network probe did not fail')), 1000).unref();
  });
  const png = 'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg==';
  fs.writeFileSync(dest, Buffer.from(png, 'base64'));
  return { width: 7, height: 5 };
};"#,
        )
        .unwrap();
        let source = root.join("input.xtest");
        std::fs::write(&source, b"fixture").unwrap();
        let destination = root.join("out.png");
        let hook = ThumbnailHook {
            plugin_directory: root.clone(),
            script,
            size: None,
        };
        let result = run_thumbnail_hook_with_timeout(
            &hook,
            &source,
            &destination,
            "xtest",
            "input.xtest",
            5_000,
        )
        .unwrap();
        assert_eq!(
            result,
            PluginThumbnailResult {
                width: Some(7),
                height: Some(5)
            }
        );
        assert_eq!(
            std::fs::read(&destination).unwrap()[..8],
            [137, 80, 78, 71, 13, 10, 26, 10]
        );
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn sandboxed_thumbnail_hook_rejects_excess_total_output() {
        if Command::new("bwrap")
            .arg("--version")
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_err()
        {
            return;
        }
        let root = std::env::temp_dir().join(format!(
            "aerie-plugin-sandbox-quota-test-{}",
            std::process::id()
        ));
        std::fs::create_dir_all(&root).unwrap();
        let script = root.join("hook.js");
        std::fs::write(
            &script,
            r#"module.exports = async ({ dest }) => {
  const fs = require('fs');
  const png = 'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg==';
  fs.writeFileSync(dest, Buffer.from(png, 'base64'));
  const extra = `${dest}.extra`;
  fs.writeFileSync(extra, '');
  fs.truncateSync(extra, 32 * 1024 * 1024);
  return { width: 1, height: 1 };
};"#,
        )
        .unwrap();
        let source = root.join("input.xtest");
        std::fs::write(&source, b"fixture").unwrap();
        let destination = root.join("out.png");
        let hook = ThumbnailHook {
            plugin_directory: root.clone(),
            script,
            size: None,
        };
        let error = run_thumbnail_hook_with_timeout(
            &hook,
            &source,
            &destination,
            "xtest",
            "input.xtest",
            5_000,
        )
        .unwrap_err();
        assert!(error.to_string().contains("output is too large"));
        assert!(!destination.exists());
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn sandboxed_thumbnail_hook_enforces_open_file_limits() {
        if Command::new("bwrap")
            .arg("--version")
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_err()
        {
            return;
        }
        let root = std::env::temp_dir().join(format!(
            "aerie-plugin-sandbox-nofile-test-{}",
            std::process::id()
        ));
        std::fs::create_dir_all(&root).unwrap();
        let script = root.join("hook.js");
        std::fs::write(
            &script,
            r#"module.exports = async ({ dest }) => {
  const fs = require('fs');
  const handles = [];
  for (let index = 0; index < 180; index += 1) {
    handles.push(fs.openSync(`${dest}.${index}`, 'w'));
  }
  fs.writeFileSync(dest, 'should not reach this point');
  return { width: 1, height: 1 };
};"#,
        )
        .unwrap();
        let source = root.join("input.xtest");
        std::fs::write(&source, b"fixture").unwrap();
        let destination = root.join("out.png");
        let hook = ThumbnailHook {
            plugin_directory: root.clone(),
            script,
            size: None,
        };
        let error = run_thumbnail_hook_with_timeout(
            &hook,
            &source,
            &destination,
            "xtest",
            "input.xtest",
            15_000,
        )
        .unwrap_err();
        assert!(
            format!("{error:#}").contains("EMFILE"),
            "unexpected error: {error:#}"
        );
        assert!(!destination.exists());
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn sandboxed_thumbnail_hook_normalizes_mismatched_image_output() {
        if Command::new("bwrap")
            .arg("--version")
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_err()
        {
            return;
        }
        let root = std::env::temp_dir().join(format!(
            "aerie-plugin-sandbox-normalize-test-{}",
            std::process::id()
        ));
        std::fs::create_dir_all(&root).unwrap();
        let script = root.join("hook.js");
        std::fs::write(
            &script,
            r#"module.exports = async ({ dest }) => {
  const fs = require('fs');
  const png = 'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg==';
  fs.writeFileSync(dest, Buffer.from(png, 'base64'));
  return { width: 1, height: 1 };
};"#,
        )
        .unwrap();
        let source = root.join("input.xtest");
        std::fs::write(&source, b"fixture").unwrap();
        let destination = root.join("out.jpg");
        let hook = ThumbnailHook {
            plugin_directory: root.clone(),
            script,
            size: None,
        };
        run_thumbnail_hook_with_timeout(
            &hook,
            &source,
            &destination,
            "xtest",
            "input.xtest",
            5_000,
        )
        .unwrap();
        let bytes = std::fs::read(&destination).unwrap();
        assert_eq!(
            image::guess_format(&bytes).unwrap(),
            image::ImageFormat::Jpeg
        );
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn sandboxed_thumbnail_hook_rejects_non_image_output() {
        if Command::new("bwrap")
            .arg("--version")
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_err()
        {
            return;
        }
        let root = std::env::temp_dir().join(format!(
            "aerie-plugin-sandbox-non-image-test-{}",
            std::process::id()
        ));
        std::fs::create_dir_all(&root).unwrap();
        let script = root.join("hook.js");
        std::fs::write(
            &script,
            r#"module.exports = async ({ dest }) => {
  require('fs').writeFileSync(dest, '<html><script>alert(1)</script></html>');
  return { width: 1, height: 1 };
};"#,
        )
        .unwrap();
        let source = root.join("input.xtest");
        std::fs::write(&source, b"fixture").unwrap();
        let destination = root.join("out.jpg");
        let hook = ThumbnailHook {
            plugin_directory: root.clone(),
            script,
            size: None,
        };
        let error = run_thumbnail_hook_with_timeout(
            &hook,
            &source,
            &destination,
            "xtest",
            "input.xtest",
            5_000,
        )
        .unwrap_err();
        assert!(error.to_string().contains("not a recognized image"));
        assert!(!destination.exists());
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn thumbnail_hook_timeout_kills_process_and_bounds_output() {
        let root =
            std::env::temp_dir().join(format!("aerie-plugin-timeout-test-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let script = root.join("hook.js");
        std::fs::write(
            &script,
            "module.exports = async () => { setInterval(() => {}, 1000); await new Promise(() => {}); };",
        )
        .unwrap();
        let hook = ThumbnailHook {
            plugin_directory: root.clone(),
            script,
            size: None,
        };
        let destination = root.join("out.png");
        let source = root.join("missing.xtest");
        std::fs::write(&source, b"fixture").unwrap();
        let error = run_thumbnail_hook_with_timeout(
            &hook,
            &source,
            &destination,
            "xtest",
            "missing.xtest",
            150,
        )
        .unwrap_err();
        assert!(
            format!("{error:#}").contains("timed out"),
            "unexpected error: {error:#}"
        );
        let _ = std::fs::remove_dir_all(root);
    }
}
