//! `NbtPathEnumerator` (`NBTModel/NbtPath.cs`).
//!
//! Paths are resolved against the filesystem using a temporary directory node,
//! exactly like `NBTUtil --path`.  `*` matches one level, `**` recurses.

use std::path::Path;

use crate::registry;
use crate::store::{NodeId, NodeKind, NodeStore};
use crate::StoreError;

pub struct NbtPathEnumerator {
    path_root: String,
    path_parts: Vec<String>,
}

impl NbtPathEnumerator {
    pub fn new(path: &str) -> NbtPathEnumerator {
        let (path_root, rest) = split_path_root(path);
        let path_parts: Vec<String> = rest
            .split(['/', '\\'])
            .map(|part| part.to_string())
            .collect();
        let path_root = if path_root.is_empty() {
            std::env::current_dir()
                .map(|path| path.to_string_lossy().into_owned())
                .unwrap_or_default()
        } else {
            path_root
        };
        NbtPathEnumerator {
            path_root,
            path_parts,
        }
    }

    pub fn path_root(&self) -> &str {
        &self.path_root
    }

    pub fn path_parts(&self) -> &[String] {
        &self.path_parts
    }

    /// Enumerates the target nodes. Nodes stay allocated in `store`.
    pub fn enumerate(&self, store: &mut NodeStore) -> Vec<NodeId> {
        self.enumerate_with_errors(store).0
    }

    /// Enumerates targets while retaining read/expansion failures for callers
    /// that need to distinguish a missing path from an invalid NBT file.
    pub fn enumerate_with_errors(&self, store: &mut NodeStore) -> (Vec<NodeId>, Vec<StoreError>) {
        let mut results = Vec::new();
        let mut errors = Vec::new();
        if self
            .path_parts
            .iter()
            .all(|part| part != "*" && part != "**")
        {
            let mut path = std::path::PathBuf::from(&self.path_root);
            for part in &self.path_parts {
                path.push(part);
            }
            if path.is_file() {
                match registry::open_document_result_with_order_mode(
                    &path.to_string_lossy(),
                    store.open_byte_order_mode(),
                ) {
                    Ok(kind) => results.push(store.add_root(kind)),
                    Err(error) => errors.push(error),
                }
                return (results, errors);
            }
        }

        let root = store.add_root(NodeKind::Directory {
            path: Path::new(&self.path_root).to_path_buf(),
        });
        self.enumerate_nodes(store, root, &self.path_parts, &mut results, &mut errors);
        (results, errors)
    }

    fn enumerate_nodes(
        &self,
        store: &mut NodeStore,
        container: NodeId,
        next_levels: &[String],
        results: &mut Vec<NodeId>,
        errors: &mut Vec<StoreError>,
    ) {
        if let Err(error) = store.expand(container) {
            errors.push(error);
            return;
        }
        if next_levels.is_empty() {
            results.push(container);
            return;
        }
        if store.children(container).is_empty() {
            return;
        }

        let part = &next_levels[0];
        let remaining = &next_levels[1..];
        let children = store.children(container).to_vec();

        if part == "*" {
            for child in children {
                self.enumerate_nodes(store, child, remaining, results, errors);
            }
        } else if part == "**" {
            for child in children {
                self.enumerate_nodes(store, child, remaining, results, errors);
                self.enumerate_nodes(store, child, next_levels, results, errors);
            }
        } else {
            for child in children {
                if store.node_path_name(child) == *part {
                    self.enumerate_nodes(store, child, remaining, results, errors);
                }
            }
        }
    }
}

/// `Path.GetPathRoot` for the Windows-flavoured paths the original accepts.
fn split_path_root(path: &str) -> (String, &str) {
    let bytes = path.as_bytes();
    // Drive root: "C:\" or "C:/".
    if bytes.len() >= 3
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && (bytes[2] == b'\\' || bytes[2] == b'/')
    {
        return (path[..3].to_string(), &path[3..]);
    }
    // UNC root: "\\server\share\".
    if path.starts_with("\\\\") {
        let mut separators = 0;
        let mut index = 2;
        while index < bytes.len() {
            if bytes[index] == b'\\' || bytes[index] == b'/' {
                separators += 1;
                if separators == 2 {
                    return (path[..=index].to_string(), &path[index + 1..]);
                }
            }
            index += 1;
        }
        return (path.to_string(), "");
    }
    if let Some(rest) = path.strip_prefix('/') {
        // POSIX absolute path: the root is "/".
        return ("/".to_string(), rest);
    }
    (String::new(), path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drive_paths_split() {
        let enumerator = NbtPathEnumerator::new("E:\\world\\level.dat");
        assert_eq!(enumerator.path_root(), "E:\\");
        assert_eq!(enumerator.path_parts(), ["world", "level.dat"]);
    }

    #[test]
    fn trailing_separator_keeps_empty_part() {
        let enumerator = NbtPathEnumerator::new("E:\\world\\region\\");
        assert_eq!(enumerator.path_parts(), ["world", "region", ""]);
    }

    #[test]
    fn relative_path_uses_current_directory() {
        let enumerator = NbtPathEnumerator::new("foo/bar");
        assert!(!enumerator.path_root().is_empty());
        assert_eq!(enumerator.path_parts(), ["foo", "bar"]);
    }

    #[test]
    fn absolute_directory_path_resolves() {
        let mut base = std::env::temp_dir();
        base.push(format!(
            "nbt-path-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let child = base.join("child");
        std::fs::create_dir_all(&child).unwrap();
        let enumerator = NbtPathEnumerator::new(&child.to_string_lossy());
        let mut store = NodeStore::new();
        let targets = enumerator.enumerate(&mut store);
        assert_eq!(targets.len(), 1, "absolute path should resolve");
        assert!(store.node_display(targets[0]).contains("child"));
        let _ = std::fs::remove_dir_all(base);
    }
}
