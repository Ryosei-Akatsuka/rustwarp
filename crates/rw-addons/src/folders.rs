//! The folder addon stores folder names in sprite, costume and sound names.

use std::collections::HashMap;

use crate::SettingsStore;

const DIVIDER: &str = "//";
const RESERVED: [&str; 5] = ["_mouse_", "_stage_", "_edge_", "_myself_", "_random_"];

#[derive(Debug, PartialEq, Eq)]
pub enum AssetRow<'a> {
    Item {
        index: usize,
        label: &'a str,
    },
    Folder {
        name: &'a str,
        items: Vec<(usize, &'a str)>,
    },
}

pub fn split_name(name: &str) -> (Option<&str>, &str) {
    match name.split_once(DIVIDER) {
        Some((folder, item)) if !folder.is_empty() => (Some(folder), item),
        _ => (None, name),
    }
}

pub fn rename_into_folder(name: &str, folder: Option<&str>) -> Option<String> {
    let (_, item) = split_name(name);
    let folder = folder.filter(|folder| !folder.is_empty());
    Some(match folder {
        Some(folder) if folder.contains(DIVIDER) || folder.ends_with('/') => return None,
        Some(folder) => format!("{folder}{DIVIDER}{item}"),
        None if RESERVED.contains(&item) => format!("{item}2"),
        None if item.is_empty() => String::from("2"),
        None => item.to_owned(),
    })
}

impl SettingsStore {
    /// Supply items in VM order. Ordinals always refer to that original list.
    /// Keep the expanded state per pane and per editing target in the caller.
    pub fn asset_rows<'a>(&self, names: impl IntoIterator<Item = &'a str>) -> Vec<AssetRow<'a>> {
        let mut folders = HashMap::new();
        let mut rows = Vec::new();
        for (index, name) in names.into_iter().enumerate() {
            let (folder, label) = if self.enabled("folders") {
                split_name(name)
            } else {
                (None, name)
            };
            if let Some(folder) = folder {
                if let Some(row) = folders.get(folder).copied() {
                    if let AssetRow::Folder { items, .. } = &mut rows[row] {
                        items.push((index, label));
                    }
                } else {
                    folders.insert(folder, rows.len());
                    rows.push(AssetRow::Folder {
                        name: folder,
                        items: vec![(index, label)],
                    });
                }
            } else {
                rows.push(AssetRow::Item { index, label });
            }
        }
        rows
    }
}
