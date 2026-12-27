use anyhow::{Context as _, Result, bail};
use serde_json::{Value, json};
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
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PluginThumbnailResult {
    pub width: Option<u32>,
    pub height: Option<u32>,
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

pub fn thumbnail_hook_for_extension(extension: &str) -> Option<ThumbnailHook> {
    thumbnail_hook_in_root(&plugins_root(), extension)
}

fn thumbnail_hook_in_root(root: &Path, extension: &str) -> Option<ThumbnailHook> {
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
    let path = directory.join(relative_path);
    path.is_file().then_some(path)
}

pub fn preview_page_for_extension(extension: &str, mode: &str) -> Option<PreviewPageHook> {
    preview_page_in_root(&plugins_root(), extension, mode)
}

fn preview_page_in_root(root: &Path, extension: &str, mode: &str) -> Option<PreviewPageHook> {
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
    let mut child = Command::new(node)
        .arg("-e")
        .arg(runner)
        .arg(&hook.script)
        .arg(source)
        .arg(destination)
        .arg(item.to_string())
        .current_dir(&hook.plugin_directory)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .context("start Node.js plugin thumbnail hook")?;
    let Some(status) = child
        .wait_timeout(Duration::from_secs(15))
        .context("wait for plugin thumbnail hook")?
    else {
        let _ = child.kill();
        let _ = child.wait();
        bail!("plugin thumbnail hook timed out");
    };
    let output = child
        .wait_with_output()
        .context("read plugin thumbnail hook output")?;
    if !status.success() {
        bail!(
            "plugin thumbnail hook failed: {}",
            String::from_utf8_lossy(&output.stderr)
                .lines()
                .next()
                .unwrap_or("unknown error")
        );
    }
    if !destination.is_file() {
        bail!("plugin thumbnail hook did not create a thumbnail");
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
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

    #[test]
    fn discovers_comma_separated_preview_thumbnail_hooks() {
        let root =
            std::env::temp_dir().join(format!("aerie-plugin-hook-test-{}", std::process::id()));
        let plugin = root.join("preview-test");
        std::fs::create_dir_all(plugin.join("thumbnail")).unwrap();
        std::fs::write(
            plugin.join("manifest.json"),
            r#"{"preview":{"foo, bar":{"thumbnail":{"path":"thumbnail/test.js","size":400}}}}"#,
        )
        .unwrap();
        std::fs::write(
            plugin.join("thumbnail").join("test.js"),
            "module.exports = async () => {}",
        )
        .unwrap();
        let hook = thumbnail_hook_in_root(&root, "bar").unwrap();
        assert_eq!(hook.size, Some(400));
        assert!(hook.script.ends_with("test.js"));
        assert!(thumbnail_hook_in_root(&root, "baz").is_none());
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
        let hook = preview_page_in_root(&root, "bar", "viewer").unwrap();
        assert_eq!(hook.plugin_id, "preview-id");
        assert_eq!(hook.path, "viewer/test.html");
        assert!(preview_page_in_root(&root, "bar", "inspector").is_none());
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
        assert!(thumbnail_hook_in_root(&root, "foo").is_none());
        let _ = std::fs::remove_dir_all(root);
    }
}
