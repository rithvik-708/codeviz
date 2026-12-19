//! Small shared helpers.

use std::collections::BTreeSet;

/// Lowercase ASCII slug: letters and digits kept, everything else collapsed to `-`.
pub fn slug(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut dash = false;
    for c in s.chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c.to_ascii_lowercase());
            dash = false;
        } else if !dash && !out.is_empty() {
            out.push('-');
            dash = true;
        }
    }
    while out.ends_with('-') {
        out.pop();
    }
    if out.is_empty() { "x".to_string() } else { out }
}

/// Hands out unique ids: `base`, then `base-2`, `base-3`, ...
#[derive(Debug, Default)]
pub struct IdAllocator {
    used: BTreeSet<String>,
}

impl IdAllocator {
    pub fn reserve(&mut self, id: &str) {
        self.used.insert(id.to_string());
    }

    pub fn alloc(&mut self, base: &str) -> String {
        if self.used.insert(base.to_string()) {
            return base.to_string();
        }
        let mut n = 2;
        loop {
            let cand = format!("{base}-{n}");
            if self.used.insert(cand.clone()) {
                return cand;
            }
            n += 1;
        }
    }
}

/// Insert into a sorted, deduplicated vec.
pub fn push_unique<T: Ord + Clone>(v: &mut Vec<T>, item: T) {
    if let Err(i) = v.binary_search(&item) {
        v.insert(i, item);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slugs() {
        assert_eq!(slug("Orders API"), "orders-api");
        assert_eq!(slug("@acme/web"), "acme-web");
        assert_eq!(slug("--"), "x");
    }

    #[test]
    fn ids_are_unique() {
        let mut a = IdAllocator::default();
        assert_eq!(a.alloc("svc-api"), "svc-api");
        assert_eq!(a.alloc("svc-api"), "svc-api-2");
        assert_eq!(a.alloc("svc-api"), "svc-api-3");
    }
}
