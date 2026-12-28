use serde::Serialize;
use serde_json::Value;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use tauri::State;

use crate::{characters, download, root_clone, shell_extras, AppState};

#[derive(Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct Pack {
    name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    result: Option<PackDetails>,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<String>,
    #[serde(default)]
    diagnostic: Option<fabric_diagnostics::Diagnostic>,
}

#[derive(Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct PackDetails {
    sha256: String,
    size_bytes: u64,
    metadata: Value,
}

fn details(root: &Path, path: &Path, exported: Option<&str>) -> Result<PackDetails, String> {
    let config = match exported {
        Some(id) => characters::role_dir(root, id).and_then(|dir| characters::read_cfg(&dir))?,
        None => characters::pack_metadata(root, path)?,
    };
    let size_bytes = fs::metadata(path).map_err(|e| e.to_string())?.len();
    let sha256 = download::file_sha256(path)?;
    let mut metadata = serde_json::Map::new();
    for key in [
        "name",
        "author",
        "author_url",
        "description",
        "version",
        "series",
        "group",
        "club",
        "language",
        "lang",
        "license",
    ] {
        if let Some(text) = config[key].as_str().filter(|text| text.len() <= 20_000) {
            metadata.insert(key.into(), Value::String(text.into()));
        }
    }
    if !metadata.contains_key("language") && !metadata.contains_key("lang") {
        if let Some(lists) = config["lists"].as_array() {
            let common = lists
                .first()
                .and_then(|list| list["lang"].as_str())
                .map(str::trim)
                .filter(|lang| !lang.is_empty());
            if let Some(lang) = common.filter(|lang| {
                lists.iter().all(|list| {
                    list["lang"]
                        .as_str()
                        .is_some_and(|value| value.trim().eq_ignore_ascii_case(lang))
                })
            }) {
                metadata.insert("language".into(), Value::String(lang.to_lowercase()));
            }
        }
    }
    Ok(PackDetails {
        sha256,
        size_bytes,
        metadata: Value::Object(metadata),
    })
}

fn record(name: String, result: Result<PackDetails, String>) -> Pack {
    match result {
        Ok(result) => Pack {
            name,
            result: Some(result),
            error: None,
            diagnostic: None,
        },
        Err(error) => {
            let diagnostic = crate::diagnostics::from_error(
                fabric_diagnostics::Feature::ImportExport,
                &error,
                false,
            );
            Pack {
                name,
                result: None,
                error: Some(crate::diagnostics::encode(&diagnostic)),
                diagnostic: Some(diagnostic),
            }
        }
    }
}

#[tauri::command]
pub(crate) fn publication_pick_cover_path(window: tauri::WebviewWindow) -> Option<String> {
    characters::pick_cover(Some(&window)).map(|path| path.to_string_lossy().into_owned())
}

#[tauri::command]
pub(crate) async fn publication_read_packs(
    window: tauri::WebviewWindow,
    state: State<'_, Mutex<AppState>>,
) -> Result<Value, crate::diagnostics::CommandError> {
    let result: Result<Value, String> = async {
        let root = root_clone(&state)?;
        let files = characters::pick_pack(Some(&window));
        tauri::async_runtime::spawn_blocking(move || {
            let records: Vec<_> = files
                .iter()
                .map(|file| {
                    let name = file
                        .file_name()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .into_owned();
                    record(name, details(&root, file, None))
                })
                .collect();
            serde_json::to_value(records).map_err(|e| e.to_string())
        })
        .await
        .map_err(|e| e.to_string())?
    }
    .await;
    result.map_err(|error| crate::diagnostics::CommandError::new("publication_read_packs", error))
}

#[tauri::command]
pub(crate) async fn publication_read_manifest(
    window: tauri::WebviewWindow,
) -> Result<Value, crate::diagnostics::CommandError> {
    let result: Result<Value, String> = async {
        let Some(path) = shell_extras::dialog_on(Some(&window))
            .add_filter("JSON", &["json"])
            .pick_file()
        else {
            return Ok(Value::Null);
        };
        tauri::async_runtime::spawn_blocking(move || {
            use std::io::Read;
            let mut bytes = Vec::new();
            fs::File::open(path)
                .map_err(|e| e.to_string())?
                .take(2_000_001)
                .read_to_end(&mut bytes)
                .map_err(|e| e.to_string())?;
            if bytes.len() > 2_000_000 {
                return Err("Export list is too large.".into());
            }
            let value: Value = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
            let records = if let Some(entries) = value.as_object() {
                entries
                    .iter()
                    .filter_map(|(name, entry)| {
                        let sha256 = entry["sha256"].as_str()?.to_string();
                        let size_bytes = entry["size"]
                            .as_u64()
                            .or_else(|| entry["sizeBytes"].as_u64())
                            .or_else(|| entry["size_bytes"].as_u64())
                            .unwrap_or(0);
                        Some(record(
                            name.clone(),
                            Ok(PackDetails {
                                sha256,
                                size_bytes,
                                metadata: entry.clone(),
                            }),
                        ))
                    })
                    .collect()
            } else {
                serde_json::from_value::<Vec<Pack>>(value).map_err(|e| e.to_string())?
            };
            serde_json::to_value(records).map_err(|e| e.to_string())
        })
        .await
        .map_err(|e| e.to_string())?
    }
    .await;
    result
        .map_err(|error| crate::diagnostics::CommandError::new("publication_read_manifest", error))
}

#[tauri::command]
pub(crate) async fn publication_export_packs(
    window: tauri::WebviewWindow,
    state: State<'_, Mutex<AppState>>,
    ids: Vec<String>,
) -> Result<Value, crate::diagnostics::CommandError> {
    let result: Result<Value, String> = async {
        let root = root_clone(&state)?;
        if ids.is_empty() {
            return Ok(Value::Null);
        }
        let Some(dest) = shell_extras::dialog_on(Some(&window)).pick_folder() else {
            return Ok(Value::Null);
        };
        tauri::async_runtime::spawn_blocking(move || export(&root, &dest, ids))
            .await
            .map_err(|e| e.to_string())?
    }
    .await;
    result.map_err(|error| crate::diagnostics::CommandError::new("publication_export_packs", error))
}

fn export(root: &Path, dest: &Path, ids: Vec<String>) -> Result<Value, String> {
    let output = dest.join(format!("character-packs-{}", crate::role_assets::unique()));
    fs::create_dir(&output).map_err(|e| e.to_string())?;
    let mut records = Vec::new();
    let mut collection_items = Vec::new();
    for id in ids {
        let name = format!("{id}_voice.zip");
        let result = (|| {
            let role_dir = characters::role_dir(root, &id)?;
            let file = output.join(&name);
            let det = characters::export_zip(root, &id, &file)
                .and_then(|_| details(root, &file, Some(&id)));
            if det.is_err() {
                let _ = fs::remove_file(&file);
            } else if let Ok(ref d) = det {
                if let Ok(cfg) = characters::read_cfg(&role_dir) {
                    collection_items.push(build_collection_item(root, &id, &role_dir, &name, &cfg, d));
                }
            }
            det
        })();
        records.push(record(name, result));
    }
    let manifest = write_manifest(output.join("pack-checksums.json"), &records)?;
    let collection_manifest = build_collection_manifest(collection_items);
    let collection_path = output.join("mirafuwa-collection.json");
    let _ = fs::write(
        &collection_path,
        serde_json::to_vec_pretty(&collection_manifest).unwrap_or_default(),
    );
    Ok(serde_json::json!({
        "folder": output,
        "manifest": manifest,
        "collectionManifest": collection_manifest,
        "collectionPath": collection_path,
        "packs": records
    }))
}

fn build_collection_item(
    root: &Path,
    role_id: &str,
    role_dir: &Path,
    file_name: &str,
    cfg: &Value,
    details: &PackDetails,
) -> Value {
    let title = cfg
        .get("name")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(role_id)
        .to_string();
    let detected_version = crate::community_embed::detect_character_version(root, role_dir, cfg);
    let mut item = serde_json::Map::new();
    item.insert("key".into(), Value::String(file_name.to_string()));
    item.insert("title".into(), Value::String(title.clone()));
    item.insert("name".into(), Value::String(title));
    item.insert("kind".into(), Value::String("model".into()));
    item.insert("path".into(), Value::String(file_name.to_string()));
    if let Some(names) = crate::community_embed::extract_names_map(cfg) {
        item.insert("names".into(), Value::Object(names));
    }
    let aliases = crate::community_embed::extract_aliases(cfg);
    if !aliases.is_empty() {
        item.insert("aliases".into(), serde_json::json!(aliases));
    }
    if let Some(series) = cfg.get("series").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()) {
        item.insert("series".into(), Value::String(series.to_string()));
    }
    if let Some(sub) = cfg
        .get("subseries")
        .or_else(|| cfg.get("group"))
        .or_else(|| cfg.get("club"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        item.insert("group".into(), Value::String(sub.to_string()));
        item.insert("subseries".into(), Value::String(sub.to_string()));
    }
    if let Some(ver) = cfg
        .get("mirafuwa_work_version")
        .or_else(|| cfg.get("version"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        item.insert("version".into(), Value::String(ver.to_string()));
    }
    if let Some(desc) = cfg
        .get("description")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        item.insert("summary".into(), Value::String(desc.chars().take(300).collect()));
    }
    let mut tags = vec!["GPT-SoVITS".to_string()];
    if let Some(ref v) = detected_version {
        tags.push(v.clone());
        item.insert(
            "basedOn".into(),
            serde_json::json!([{ "title": "GPT-SoVITS", "version": v }]),
        );
    } else {
        item.insert("basedOn".into(), serde_json::json!([{ "title": "GPT-SoVITS" }]));
    }
    item.insert(
        "appliesTo".into(),
        serde_json::json!([{ "title": "GPT-SoVITS Fabric" }]),
    );
    item.insert("tags".into(), serde_json::json!(tags));
    item.insert("sha256".into(), Value::String(details.sha256.clone()));
    item.insert("sizeBytes".into(), serde_json::json!(details.size_bytes));
    Value::Object(item)
}

fn build_collection_manifest(items: Vec<Value>) -> Value {
    let mut collection = serde_json::Map::new();
    collection.insert("kind".into(), Value::String("model".into()));
    collection.insert(
        "appliesTo".into(),
        serde_json::json!([{ "title": "GPT-SoVITS Fabric" }]),
    );
    // Lift uniform series to collection defaults when every item shares the same series.
    let first_series = items
        .first()
        .and_then(|it| it.get("series"))
        .and_then(Value::as_str);
    if let Some(s) = first_series.filter(|s| {
        items
            .iter()
            .all(|it| it.get("series").and_then(Value::as_str) == Some(*s))
    }) {
        collection.insert("series".into(), Value::String(s.to_string()));
    }
    serde_json::json!({
        "schemaVersion": 1,
        "collection": Value::Object(collection),
        "items": items,
    })
}

#[tauri::command]
pub(crate) fn publication_save_collection_manifest(
    window: tauri::WebviewWindow,
    manifest: Value,
) -> Result<Option<String>, crate::diagnostics::CommandError> {
    let result: Result<Option<String>, String> = (|| {
        let Some(path) = shell_extras::dialog_on(Some(&window))
            .set_file_name("mirafuwa-collection.json")
            .add_filter("JSON", &["json"])
            .save_file()
        else {
            return Ok(None);
        };
        let data = serde_json::to_vec_pretty(&manifest).map_err(|e| e.to_string())?;
        fs::write(&path, data).map_err(|e| e.to_string())?;
        Ok(Some(path.to_string_lossy().into_owned()))
    })();
    result.map_err(|error| {
        crate::diagnostics::CommandError::new("publication_save_collection_manifest", error)
    })
}

fn write_manifest(path: PathBuf, packs: &[Pack]) -> Result<PathBuf, String> {
    let rows: Vec<_> = packs.iter().filter(|pack| pack.result.is_some()).collect();
    let data = serde_json::to_vec_pretty(&rows).map_err(|e| e.to_string())?;
    fs::write(&path, data).map_err(|e| e.to_string())?;
    Ok(path)
}
