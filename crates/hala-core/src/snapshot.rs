//! Proves that a folder did not change: path, size, write time and SHA-256 of everything in it.

use std::collections::BTreeMap;
use std::path::Path;

use anyhow::Result;
use serde_json::{Value, json};

use crate::util;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    /// `None` for a folder. Its write time still reveals files that were created and deleted again.
    file: Option<(u64, String)>,
    last_write: u64,
}

pub type Snapshot = BTreeMap<String, Entry>;

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Delta {
    pub added: Vec<String>,
    pub deleted: Vec<String>,
    pub modified: Vec<String>,
}

pub fn take(root: &Path) -> Result<Snapshot> {
    let mut snapshot = Snapshot::new();
    for path in util::walk(root, true)? {
        let file = match path.is_dir() {
            true => None,
            false => Some((path.metadata()?.len(), util::sha256(&path)?)),
        };
        let relative = path.strip_prefix(root)?.to_string_lossy().into_owned();
        snapshot.insert(relative, Entry { file, last_write: util::last_write_ticks(&path)? });
    }
    Ok(snapshot)
}

pub fn compare(before: &Snapshot, after: &Snapshot) -> Delta {
    let missing_from = |a: &Snapshot, b: &Snapshot| a.keys().filter(|path| !b.contains_key(*path)).cloned().collect();
    Delta {
        added: missing_from(after, before),
        deleted: missing_from(before, after),
        modified: before
            .iter()
            .filter(|(path, entry)| after.get(*path).is_some_and(|other| other != *entry))
            .map(|(path, _)| path.clone())
            .collect(),
    }
}

impl Delta {
    pub fn is_empty(&self) -> bool {
        self.added.is_empty() && self.deleted.is_empty() && self.modified.is_empty()
    }
}

/// SHA-256 of one file in the snapshot.
pub fn hash_of<'a>(snapshot: &'a Snapshot, path: &str) -> Option<&'a str> {
    snapshot.get(path)?.file.as_ref().map(|(_, hash)| hash.as_str())
}

pub fn to_json(snapshot: &Snapshot) -> Value {
    snapshot
        .iter()
        .map(|(path, entry)| {
            json!({
                "path": path,
                "size": entry.file.as_ref().map(|(size, _)| size),
                "lastWriteUtc": util::iso(entry.last_write),
                "sha256": entry.file.as_ref().map(|(_, hash)| hash),
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use std::{fs, process};

    use super::*;

    #[test]
    fn finds_every_kind_of_change() {
        let dir = std::env::temp_dir().join(format!("hala-test-snapshot-{}", process::id()));
        fs::create_dir_all(dir.join("sub")).unwrap();
        for name in ["changed", "gone", "same"] {
            fs::write(dir.join("sub").join(name), "a").unwrap();
        }
        let before = take(&dir).unwrap();
        assert!(compare(&before, &take(&dir).unwrap()).is_empty());
        fs::write(dir.join("sub/changed"), "b").unwrap();
        fs::remove_file(dir.join("sub/gone")).unwrap();
        fs::write(dir.join("new"), "a").unwrap();
        let delta = compare(&before, &take(&dir).unwrap());
        fs::remove_dir_all(&dir).unwrap();
        assert_eq!((delta.added, delta.deleted), (vec!["new".into()], vec![r"sub\gone".into()]));
        assert!(delta.modified.contains(&r"sub\changed".to_owned()));
        assert!(!delta.modified.contains(&r"sub\same".to_owned()));
    }
}
