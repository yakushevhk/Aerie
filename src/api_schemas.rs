use serde_json::{Value, json};

pub(crate) fn validate_payload_schema(path: &str, body: &Value) -> Result<(), String> {
    let Some(object) = body.as_object() else {
        return Err("JSON body must be an object".into());
    };
    let reject_unknown = |allowed: &[&str]| {
        object
            .keys()
            .find(|key| !allowed.contains(&key.as_str()))
            .map(|key| format!("unsupported field `{key}`"))
    };
    let valid_string = |key: &str, max: usize, required: bool| -> Result<(), String> {
        match object.get(key) {
            None if required => Err(format!("missing `{key}`")),
            None => Ok(()),
            Some(value) => match value.as_str() {
                Some(text) if text.len() <= max && (!required || !text.is_empty()) => Ok(()),
                Some(_) => Err(format!("invalid `{key}` length")),
                None => Err(format!("`{key}` must be a string")),
            },
        }
    };
    let valid_string_array = |key: &str, max_items: usize, max_len: usize| -> Result<(), String> {
        match object.get(key) {
            None => Ok(()),
            Some(value) => {
                let Some(items) = value.as_array() else {
                    return Err(format!("`{key}` must be an array"));
                };
                if items.len() > max_items {
                    return Err(format!("`{key}` has too many entries"));
                }
                if items.iter().any(|item| {
                    item.as_str()
                        .is_none_or(|text| text.is_empty() || text.len() > max_len)
                }) {
                    return Err(format!("`{key}` entries must be bounded strings"));
                }
                Ok(())
            }
        }
    };
    let valid_integer = |key: &str, min: i64, max: i64, required: bool| -> Result<(), String> {
        match object.get(key) {
            None if required => Err(format!("missing `{key}`")),
            None => Ok(()),
            Some(value) => match value.as_i64() {
                Some(number) if (min..=max).contains(&number) => Ok(()),
                Some(_) => Err(format!("`{key}` is outside the supported range")),
                None => Err(format!("`{key}` must be an integer")),
            },
        }
    };
    let valid_number = |key: &str, min: f64, max: f64| -> Result<(), String> {
        match object.get(key) {
            None => Ok(()),
            Some(value) => match value.as_f64() {
                Some(number) if number.is_finite() && number >= min && number <= max => Ok(()),
                Some(_) => Err(format!("`{key}` is outside the supported range")),
                None => Err(format!("`{key}` must be a number")),
            },
        }
    };
    let valid_bool = |key: &str| -> Result<(), String> {
        match object.get(key) {
            None => Ok(()),
            Some(value) if value.is_boolean() => Ok(()),
            Some(_) => Err(format!("`{key}` must be a boolean")),
        }
    };
    let valid_boolish = |key: &str| -> Result<(), String> {
        match object.get(key) {
            None => Ok(()),
            Some(value) if value.is_boolean() => Ok(()),
            Some(value) => match value.as_str() {
                Some(text) if text.len() <= 16 => Ok(()),
                Some(_) => Err(format!("`{key}` string is too long")),
                None => Err(format!("`{key}` must be a boolean or bounded string")),
            },
        }
    };
    let valid_object_array = |key: &str, max_items: usize| -> Result<(), String> {
        match object.get(key) {
            None => Ok(()),
            Some(value) => {
                let Some(items) = value.as_array() else {
                    return Err(format!("`{key}` must be an array"));
                };
                if items.len() > max_items {
                    return Err(format!("`{key}` has too many entries"));
                }
                if items.iter().any(|item| !item.is_object()) {
                    return Err(format!("`{key}` entries must be objects"));
                }
                Ok(())
            }
        }
    };
    let valid_numeric_map = |key: &str| -> Result<(), String> {
        match object.get(key) {
            None => Ok(()),
            Some(value) => {
                let Some(entries) = value.as_object() else {
                    return Err(format!("`{key}` must be an object"));
                };
                if entries.len() > 512 {
                    return Err(format!("`{key}` has too many entries"));
                }
                for (entry_key, value) in entries {
                    if entry_key.len() > 256 {
                        return Err(format!("`{key}` keys are too long"));
                    }
                    let valid = value.is_number()
                        || value
                            .as_str()
                            .is_some_and(|text| text.len() <= 64 && text.parse::<f64>().is_ok());
                    if !valid {
                        return Err(format!("`{key}` values must be numeric"));
                    }
                }
                Ok(())
            }
        }
    };
    let valid_page_sort = || -> Result<(), String> {
        valid_integer("offset", 0, 1_000_000, false)?;
        valid_integer("limit", 1, 1_000, false)?;
        valid_string("orderBy", 64, false)?;
        valid_boolish("sortIncrease")
    };
    match path {
        "/mcp" => {
            if let Some(error) = reject_unknown(&["jsonrpc", "id", "method", "params"]) {
                return Err(error);
            }
            if let Some(jsonrpc) = object.get("jsonrpc") {
                if jsonrpc.as_str() != Some("2.0") {
                    return Err("`jsonrpc` must be `2.0`".into());
                }
            }
            valid_string("method", 128, true)?;
            if object.get("id").is_some_and(|id| {
                !(id.is_null()
                    || id.is_number()
                    || id.as_str().is_some_and(|text| text.len() <= 128))
            }) {
                return Err("`id` must be null, a number or a bounded string".into());
            }
            let Some(params) = object.get("params") else {
                return Ok(());
            };
            let Some(params) = params.as_object() else {
                return Err("`params` must be an object".into());
            };
            if params.len() > 64 {
                return Err("`params` has too many entries".into());
            }
            let method = object.get("method").and_then(Value::as_str).unwrap_or("");
            if method != "tools/call" {
                return Ok(());
            }
            if let Some(key) = params
                .keys()
                .find(|key| !["name", "arguments", "_meta"].contains(&key.as_str()))
            {
                return Err(format!("unsupported MCP params field `{key}`"));
            }
            let Some(name) = params.get("name").and_then(Value::as_str) else {
                return Err("missing MCP tool `name`".into());
            };
            if name.len() > 128 {
                return Err("MCP tool `name` is too long".into());
            }
            let arguments = params
                .get("arguments")
                .cloned()
                .unwrap_or_else(|| json!({}));
            let Some(arguments) = arguments.as_object() else {
                return Err("MCP tool `arguments` must be an object".into());
            };
            let reject_argument = |allowed: &[&str]| {
                arguments
                    .keys()
                    .find(|key| !allowed.contains(&key.as_str()))
                    .map(|key| format!("unsupported MCP argument `{key}`"))
            };
            let string_argument = |key: &str, max: usize, required: bool| -> Result<(), String> {
                match arguments.get(key) {
                    None if required => Err(format!("missing MCP argument `{key}`")),
                    None => Ok(()),
                    Some(value) => match value.as_str() {
                        Some(text) if text.len() <= max && (!required || !text.is_empty()) => {
                            Ok(())
                        }
                        Some(_) => Err(format!("MCP argument `{key}` has invalid length")),
                        None => Err(format!("MCP argument `{key}` must be a string")),
                    },
                }
            };
            let string_array_argument = |key: &str, required: bool| -> Result<(), String> {
                match arguments.get(key) {
                    None if required => Err(format!("missing MCP argument `{key}`")),
                    None => Ok(()),
                    Some(value) => {
                        let Some(items) = value.as_array() else {
                            return Err(format!("MCP argument `{key}` must be an array"));
                        };
                        if items.len() > 512 {
                            return Err(format!("MCP argument `{key}` has too many entries"));
                        }
                        if items.iter().any(|item| {
                            item.as_str()
                                .is_none_or(|text| text.is_empty() || text.len() > 4096)
                        }) {
                            return Err(format!(
                                "MCP argument `{key}` entries must be bounded strings"
                            ));
                        }
                        Ok(())
                    }
                }
            };
            match name {
                "aerie_search_assets" => {
                    if let Some(error) = reject_argument(&["query", "limit"]) {
                        return Err(error);
                    }
                    string_argument("query", 4096, false)?;
                    match arguments.get("limit") {
                        None => Ok::<(), String>(()),
                        Some(value) => match value.as_u64() {
                            Some(limit) if (1..=100).contains(&limit) => Ok(()),
                            Some(_) => {
                                Err("MCP argument `limit` is outside the supported range".into())
                            }
                            None => Err("MCP argument `limit` must be an integer".into()),
                        },
                    }
                }
                "aerie_import_paths" => {
                    if let Some(error) = reject_argument(&["paths"]) {
                        return Err(error);
                    }
                    string_array_argument("paths", true)
                }
                "aerie_update_asset" => {
                    if let Some(error) = reject_argument(&[
                        "id", "rating", "tags", "folders", "notes", "url", "trashed",
                    ]) {
                        return Err(error);
                    }
                    string_argument("id", 128, true)?;
                    string_argument("notes", 128 * 1024, false)?;
                    string_argument("url", 2048, false)?;
                    string_array_argument("tags", false)?;
                    string_array_argument("folders", false)?;
                    match arguments.get("rating") {
                        None => Ok::<(), String>(()),
                        Some(value) => match value.as_u64() {
                            Some(rating) if rating <= 5 => Ok(()),
                            Some(_) => {
                                Err("MCP argument `rating` is outside the supported range".into())
                            }
                            None => Err("MCP argument `rating` must be an integer".into()),
                        },
                    }?;
                    if arguments
                        .get("trashed")
                        .is_some_and(|value| !value.is_boolean())
                    {
                        return Err("MCP argument `trashed` must be a boolean".into());
                    }
                    Ok(())
                }
                "aerie_replace_file" => {
                    if let Some(error) = reject_argument(&["id", "path"]) {
                        return Err(error);
                    }
                    string_argument("id", 128, true)?;
                    string_argument("path", 4096, true)
                }
                "aerie_library_info" => {
                    if let Some(error) = reject_argument(&[]) {
                        return Err(error);
                    }
                    Ok(())
                }
                _ => Ok(()),
            }
        }
        "/api/v2/auth/pair" => {
            if let Some(error) = reject_unknown(&["client", "pairingCode", "pairing_code"]) {
                return Err(error);
            }
            valid_string("client", 80, false)?;
            let has_camel = object.contains_key("pairingCode");
            let has_snake = object.contains_key("pairing_code");
            if !has_camel && !has_snake {
                return Err("missing valid pairing code".into());
            }
            if has_camel {
                valid_string("pairingCode", 64, true)?;
            }
            if has_snake {
                valid_string("pairing_code", 64, true)?;
            }
            Ok(())
        }
        "/api/v2/item/add"
        | "/api/item/add"
        | "/api/item/addFromPath"
        | "/api/item/addFromPaths" => {
            if let Some(error) = reject_unknown(&["path", "paths", "items"]) {
                return Err(error);
            }
            valid_string("path", 4096, false)?;
            valid_string_array("paths", 512, 4096)?;
            if let Some(items) = object.get("items") {
                let Some(items) = items.as_array() else {
                    return Err("`items` must be an array".into());
                };
                if items.len() > 512 {
                    return Err("`items` has too many entries".into());
                }
                for item in items {
                    let Some(item) = item.as_object() else {
                        return Err("`items` entries must be objects".into());
                    };
                    if let Some(key) = item.keys().find(|key| {
                        ![
                            "path",
                            "name",
                            "tags",
                            "folders",
                            "url",
                            "annotation",
                            "notes",
                            "star",
                            "rating",
                        ]
                        .contains(&key.as_str())
                    }) {
                        return Err(format!("unsupported item field `{key}`"));
                    }
                    if item
                        .get("path")
                        .and_then(Value::as_str)
                        .is_none_or(|path| path.is_empty() || path.len() > 4096)
                    {
                        return Err("`items[].path` must be a bounded string".into());
                    }
                }
            }
            Ok(())
        }
        "/api/item/addFromURL" | "/api/item/addFromURLs" => {
            if let Some(error) = reject_unknown(&["url", "urls", "websiteUrl", "name"]) {
                return Err(error);
            }
            valid_string("url", 2048, false)?;
            valid_string("websiteUrl", 2048, false)?;
            valid_string("name", 512, false)?;
            valid_string_array("urls", 64, 2048)
        }
        "/api/item/addFromBase64" | "/api/v2/item/addFromBase64" => {
            if let Some(error) = reject_unknown(&["base64", "name", "url"]) {
                return Err(error);
            }
            valid_string("base64", 48 * 1024 * 1024, true)?;
            valid_string("name", 512, false)?;
            valid_string("url", 2048, false)
        }
        "/api/item/moveToTrash" => {
            if let Some(error) = reject_unknown(&["id", "ids"]) {
                return Err(error);
            }
            valid_string("id", 128, false)?;
            valid_string_array("ids", 1000, 128)
        }
        "/api/v2/plugin/open-path" => {
            if let Some(error) = reject_unknown(&["path"]) {
                return Err(error);
            }
            valid_string("path", 4096, true)
        }
        "/api/item/batchSave" => {
            if let Some(error) = reject_unknown(&["items"]) {
                return Err(error);
            }
            let Some(items) = object.get("items").and_then(Value::as_array) else {
                return Err("`items` must be an array".into());
            };
            if items.len() > 256 {
                return Err("`items` has too many entries".into());
            }
            for item in items {
                let Some(item) = item.as_object() else {
                    return Err("`items` entries must be objects".into());
                };
                if let Some(key) = item.keys().find(|key| {
                    ![
                        "id",
                        "name",
                        "rating",
                        "star",
                        "notes",
                        "annotation",
                        "tags",
                        "folders",
                        "order",
                        "pinned",
                        "attribution",
                        "license",
                    ]
                    .contains(&key.as_str())
                }) {
                    return Err(format!("unsupported item field `{key}`"));
                }
                if item
                    .get("id")
                    .and_then(Value::as_str)
                    .is_none_or(|id| id.is_empty() || id.len() > 128)
                {
                    return Err("`items[].id` must be a bounded string".into());
                }
                for key in ["attribution", "license"] {
                    if item
                        .get(key)
                        .is_some_and(|value| value.as_str().is_none_or(|text| text.len() > 1024))
                    {
                        return Err(format!("`items[].{key}` must be a bounded string"));
                    }
                }
            }
            Ok(())
        }
        "/api/v2/item/get" | "/api/v2/item/query" | "/api/item/query" => {
            if let Some(error) =
                reject_unknown(&["query", "limit", "offset", "orderBy", "sortIncrease"])
            {
                return Err(error);
            }
            valid_string("query", 4096, false)?;
            valid_page_sort()
        }
        "/api/item/addBookmark" => {
            if let Some(error) = reject_unknown(&["url", "name"]) {
                return Err(error);
            }
            valid_string("url", 2048, true)?;
            valid_string("name", 512, false)
        }
        "/api/v2/item/update" | "/api/item/update" => {
            if let Some(error) = reject_unknown(&[
                "id",
                "name",
                "rating",
                "star",
                "notes",
                "annotation",
                "url",
                "trashed",
                "isDeleted",
                "tags",
                "folders",
                "order",
                "pinned",
            ]) {
                return Err(error);
            }
            valid_string("id", 128, true)?;
            valid_string("name", 1024, false)?;
            valid_string("notes", 128 * 1024, false)?;
            valid_string("annotation", 128 * 1024, false)?;
            valid_string("url", 2048, false)?;
            valid_integer("rating", 0, 5, false)?;
            valid_integer("star", 0, 5, false)?;
            valid_bool("trashed")?;
            valid_bool("isDeleted")?;
            valid_string_array("tags", 512, 256)?;
            valid_string_array("folders", 512, 512)?;
            valid_numeric_map("order")?;
            valid_numeric_map("pinned")
        }
        "/api/v2/item/transform" | "/api/item/transform" => {
            if let Some(error) = reject_unknown(&["id", "operation"]) {
                return Err(error);
            }
            valid_string("id", 128, true)?;
            valid_string("operation", 64, true)
        }
        "/api/v2/item/crop" | "/api/item/crop" => {
            if let Some(error) = reject_unknown(&[
                "id",
                "x",
                "y",
                "width",
                "height",
                "aspectWidth",
                "aspectHeight",
            ]) {
                return Err(error);
            }
            valid_string("id", 128, true)?;
            for key in ["x", "y", "width", "height"] {
                valid_integer(key, 0, 100_000, false)?;
            }
            valid_integer("aspectWidth", 1, 1_000, false)?;
            valid_integer("aspectHeight", 1, 1_000, false)
        }
        "/api/item/refreshPalette"
        | "/api/v2/item/refreshPalette"
        | "/api/v2/item/duplicate"
        | "/api/item/duplicate"
        | "/api/v2/item/refreshThumbnail"
        | "/api/item/refreshThumbnail"
        | "/api/v2/item/editState"
        | "/api/v2/item/undoEdit"
        | "/api/item/undoEdit"
        | "/api/v2/item/redoEdit"
        | "/api/item/redoEdit" => {
            if let Some(error) = reject_unknown(&["id"]) {
                return Err(error);
            }
            valid_string("id", 128, true)
        }
        "/api/v2/item/convert" | "/api/item/convert" => {
            if let Some(error) = reject_unknown(&["id", "format", "target"]) {
                return Err(error);
            }
            valid_string("id", 128, true)?;
            valid_string("format", 32, false)?;
            valid_string("target", 32, false)
        }
        "/api/v2/item/replaceFile" | "/api/item/replaceFile" => {
            if let Some(error) = reject_unknown(&["id", "path", "filePath"]) {
                return Err(error);
            }
            valid_string("id", 128, true)?;
            valid_string("path", 4096, false)?;
            valid_string("filePath", 4096, false)?;
            let has_path = object
                .get("path")
                .and_then(Value::as_str)
                .is_some_and(|path| !path.is_empty())
                || object
                    .get("filePath")
                    .and_then(Value::as_str)
                    .is_some_and(|path| !path.is_empty());
            if has_path {
                Ok(())
            } else {
                Err("missing `path` or `filePath`".into())
            }
        }
        "/api/v2/item/setCustomThumbnail" | "/api/item/setCustomThumbnail" => {
            if let Some(error) = reject_unknown(&["id", "path"]) {
                return Err(error);
            }
            valid_string("id", 128, true)?;
            valid_string("path", 4096, true)
        }
        "/api/v2/item/addComment" | "/api/item/addComment" => {
            if let Some(error) = reject_unknown(&[
                "id", "itemId", "text", "content", "x", "y", "width", "height", "duration",
            ]) {
                return Err(error);
            }
            valid_string("id", 128, false)?;
            valid_string("itemId", 128, false)?;
            valid_string("text", 64 * 1024, false)?;
            valid_string("content", 64 * 1024, false)?;
            for key in ["x", "y", "width", "height", "duration"] {
                valid_number(key, -1_000_000.0, 1_000_000.0)?;
            }
            Ok(())
        }
        "/api/v2/item/updateComment"
        | "/api/item/updateComment"
        | "/api/v2/item/removeComment"
        | "/api/item/removeComment" => {
            if let Some(error) = reject_unknown(&["id", "commentId", "text", "content"]) {
                return Err(error);
            }
            valid_string("id", 128, false)?;
            valid_string("commentId", 128, false)?;
            valid_string("text", 64 * 1024, false)?;
            valid_string("content", 64 * 1024, false)
        }
        "/api/v2/folder/get" | "/api/v2/tag/get" => {
            if let Some(error) = reject_unknown(&["limit", "offset", "orderBy", "sortIncrease"]) {
                return Err(error);
            }
            valid_page_sort()
        }
        "/api/folder/unlock" | "/api/v2/folder/unlock" => {
            if let Some(error) = reject_unknown(&["folderId", "id", "password"]) {
                return Err(error);
            }
            valid_string("folderId", 512, false)?;
            valid_string("id", 512, false)?;
            valid_string("password", 1024, false)
        }
        "/api/v2/folder/create" | "/api/folder/create" => {
            if let Some(error) = reject_unknown(&["name", "parent"]) {
                return Err(error);
            }
            valid_string("name", 512, true)?;
            valid_string("parent", 512, false)
        }
        "/api/v2/folder/update" | "/api/folder/update" | "/api/folder/rename" => {
            if let Some(error) = reject_unknown(&[
                "id",
                "name",
                "oldName",
                "newName",
                "rename",
                "tags",
                "password",
                "currentPassword",
                "removePassword",
                "passwordTips",
                "coverId",
                "orderBy",
                "sortIncrease",
            ]) {
                return Err(error);
            }
            for key in [
                "id",
                "name",
                "oldName",
                "newName",
                "rename",
                "passwordTips",
                "coverId",
            ] {
                valid_string(key, 512, false)?;
            }
            valid_string("password", 1024, false)?;
            valid_string("currentPassword", 1024, false)?;
            valid_bool("removePassword")?;
            valid_string("orderBy", 64, false)?;
            valid_bool("sortIncrease")?;
            valid_string_array("tags", 512, 256)
        }
        "/api/v2/tag/update" | "/api/tag/update" => {
            if let Some(error) = reject_unknown(&["name", "oldName", "newName", "starred"]) {
                return Err(error);
            }
            valid_string("name", 256, false)?;
            valid_string("oldName", 256, false)?;
            valid_string("newName", 256, false)?;
            valid_bool("starred")
        }
        "/api/v2/tag/merge" | "/api/tag/merge" => {
            if let Some(error) = reject_unknown(&["source", "from", "target", "to"]) {
                return Err(error);
            }
            for key in ["source", "from", "target", "to"] {
                valid_string(key, 256, false)?;
            }
            Ok(())
        }
        "/api/v2/tagGroup/create"
        | "/api/tagGroup/create"
        | "/api/v2/tagGroup/update"
        | "/api/tagGroup/update" => {
            if let Some(error) = reject_unknown(&["id", "name", "tags", "color"]) {
                return Err(error);
            }
            valid_string("id", 128, false)?;
            valid_string("name", 512, true)?;
            valid_string("color", 64, false)?;
            valid_string_array("tags", 512, 256)
        }
        "/api/v2/tagGroup/remove" | "/api/tagGroup/remove" => {
            if let Some(error) = reject_unknown(&["id"]) {
                return Err(error);
            }
            valid_string("id", 128, true)
        }
        "/api/v2/tagGroup/addTags"
        | "/api/tagGroup/addTags"
        | "/api/v2/tagGroup/removeTags"
        | "/api/tagGroup/removeTags" => {
            if let Some(error) = reject_unknown(&["id", "tags"]) {
                return Err(error);
            }
            valid_string("id", 128, true)?;
            valid_string_array("tags", 512, 256)
        }
        "/api/v2/smartFolder/get" | "/api/smartFolder/get" => {
            if let Some(error) = reject_unknown(&["limit", "offset", "orderBy", "sortIncrease"]) {
                return Err(error);
            }
            valid_page_sort()
        }
        "/api/v2/smartFolder/create"
        | "/api/smartFolder/create"
        | "/api/v2/smartFolder/update"
        | "/api/smartFolder/update" => {
            if let Some(error) = reject_unknown(&[
                "id",
                "name",
                "conditions",
                "rules",
                "matchAny",
                "match_any",
                "parent",
                "orderBy",
                "sortIncrease",
            ]) {
                return Err(error);
            }
            valid_string("id", 128, false)?;
            valid_string("name", 512, false)?;
            valid_string("parent", 512, false)?;
            valid_string("orderBy", 64, false)?;
            valid_bool("matchAny")?;
            valid_bool("match_any")?;
            valid_bool("sortIncrease")?;
            valid_object_array("conditions", 256)?;
            valid_object_array("rules", 512)
        }
        "/api/v2/smartFolder/remove" | "/api/smartFolder/remove" => {
            if let Some(error) = reject_unknown(&["id"]) {
                return Err(error);
            }
            valid_string("id", 128, true)
        }
        "/api/v2/smartFolder/getItems" | "/api/smartFolder/getItems" => {
            if let Some(error) =
                reject_unknown(&["id", "limit", "offset", "orderBy", "sortIncrease"])
            {
                return Err(error);
            }
            valid_string("id", 128, true)?;
            valid_page_sort()
        }
        "/api/v2/aiSearch/searchByText" | "/api/search/text" => {
            if let Some(error) = reject_unknown(&[
                "query",
                "text",
                "limit",
                "offset",
                "orderBy",
                "sortIncrease",
            ]) {
                return Err(error);
            }
            valid_string("query", 4096, false)?;
            valid_string("text", 4096, false)?;
            valid_page_sort()
        }
        "/api/v2/aiSearch/searchByItemId" | "/api/search/id" => {
            if let Some(error) = reject_unknown(&[
                "id",
                "itemId",
                "eagleId",
                "limit",
                "offset",
                "orderBy",
                "sortIncrease",
            ]) {
                return Err(error);
            }
            valid_string("id", 128, false)?;
            valid_string("itemId", 128, false)?;
            valid_string("eagleId", 128, false)?;
            valid_page_sort()
        }
        "/api/v2/aiSearch/searchByBase64" | "/api/search/image" => {
            if let Some(error) =
                reject_unknown(&["base64", "limit", "offset", "orderBy", "sortIncrease"])
            {
                return Err(error);
            }
            valid_string("base64", 48 * 1024 * 1024, false)?;
            valid_page_sort()
        }
        "/api/v2/library/switch" | "/api/library/switch" => {
            if let Some(error) = reject_unknown(&["libraryPath"]) {
                return Err(error);
            }
            valid_string("libraryPath", 4096, true)
        }
        "/api/sync/full" => {
            if let Some(error) = reject_unknown(&[]) {
                return Err(error);
            }
            Ok(())
        }
        _ => Ok(()),
    }
}
