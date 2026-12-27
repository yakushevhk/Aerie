use aerie::model::{Asset, SmartFolder};
use std::collections::BTreeMap;

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub(crate) struct CatalogAssetSnapshot {
    pub(crate) id: String,
    pub(crate) tags: Vec<String>,
    pub(crate) folders: Vec<String>,
    pub(crate) order: BTreeMap<String, f64>,
    pub(crate) pinned: BTreeMap<String, i64>,
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub(crate) struct CatalogOperationSnapshot {
    pub(crate) assets: Vec<CatalogAssetSnapshot>,
    pub(crate) tables: BTreeMap<String, aerie::library::CatalogTableSnapshot>,
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub(crate) enum OperationHistoryEntry {
    Metadata(Vec<Asset>),
    ImageEdit(Vec<String>),
    SmartFolders(Vec<SmartFolder>),
    Catalog(CatalogOperationSnapshot),
}

#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub(crate) struct StoredOperationHistory {
    pub(crate) undo: Vec<OperationHistoryEntry>,
    pub(crate) redo: Vec<OperationHistoryEntry>,
}

pub(crate) fn load_operation_history(root: &std::path::Path) -> StoredOperationHistory {
    std::fs::read(root.join("operation-history.json"))
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}
