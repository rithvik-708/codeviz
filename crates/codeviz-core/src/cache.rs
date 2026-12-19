//! Content-addressed JSON cache under `.codeviz/`.
//!
//! Keys are blake3 hashes of everything that determines a stage's output, so a
//! cache hit is always safe to reuse.

use std::path::{Path, PathBuf};

use serde::Serialize;
use serde::de::DeserializeOwned;

use crate::error::CoreError;

#[derive(Debug, Clone)]
pub struct Cache {
    dir: PathBuf,
}

impl Cache {
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Cache { dir: dir.into() }
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// Hash any number of key parts into a cache key.
    pub fn key(parts: &[&str]) -> String {
        let mut h = blake3::Hasher::new();
        for p in parts {
            h.update(p.as_bytes());
            h.update(&[0x1f]);
        }
        h.finalize().to_hex().to_string()
    }

    fn path(&self, namespace: &str, key: &str) -> PathBuf {
        self.dir.join(namespace).join(format!("{key}.json"))
    }

    pub fn get<T: DeserializeOwned>(&self, namespace: &str, key: &str) -> Option<T> {
        let text = std::fs::read_to_string(self.path(namespace, key)).ok()?;
        serde_json::from_str(&text).ok()
    }

    pub fn put<T: Serialize>(
        &self,
        namespace: &str,
        key: &str,
        value: &T,
    ) -> Result<(), CoreError> {
        let path = self.path(namespace, key);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| CoreError::io(parent, e))?;
        }
        let text = serde_json::to_string_pretty(value)?;
        // Write then rename, so a crash never leaves a half-written entry.
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, text).map_err(|e| CoreError::io(&tmp, e))?;
        std::fs::rename(&tmp, &path).map_err(|e| CoreError::io(&path, e))?;
        Ok(())
    }

    /// Remove one entry. A missing entry is not an error.
    pub fn remove(&self, namespace: &str, key: &str) -> Result<(), CoreError> {
        let path = self.path(namespace, key);
        match std::fs::remove_file(&path) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(CoreError::io(&path, e)),
        }
    }

    /// Remove the whole cache directory.
    pub fn clear(&self) -> Result<bool, CoreError> {
        match std::fs::remove_dir_all(&self.dir) {
            Ok(()) => Ok(true),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
            Err(e) => Err(CoreError::io(&self.dir, e)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn put_get_clear() {
        let dir = tempfile::tempdir().unwrap();
        let cache = Cache::new(dir.path().join(".codeviz"));
        let key = Cache::key(&["a", "b"]);
        assert_eq!(cache.get::<Vec<u32>>("facts", &key), None);
        cache.put("facts", &key, &vec![1u32, 2]).unwrap();
        assert_eq!(cache.get::<Vec<u32>>("facts", &key), Some(vec![1, 2]));
        assert!(cache.clear().unwrap());
        assert!(!cache.clear().unwrap());
    }

    #[test]
    fn keys_depend_on_part_boundaries() {
        assert_ne!(Cache::key(&["ab", "c"]), Cache::key(&["a", "bc"]));
    }
}
