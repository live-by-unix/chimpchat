//! Filesystem boundary enforcement: canonicalization, workspace
//! containment, symlink-escape prevention, and deny rules.

use crate::errors::{ChimpError, Result};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PathClass {
    /// Inside an allowed root.
    Allowed,
    /// Outside all roots — needs explicit approval.
    Outside,
    /// Matches a deny rule — never allowed.
    Denied,
}

pub struct PathPolicy {
    /// Canonicalized allowed roots (workspace + extras).
    roots: Vec<PathBuf>,
    deny_substrings: Vec<String>,
}

impl PathPolicy {
    pub fn new(workspace: &Path, extra_roots: &[String], deny: &[String]) -> Result<Self> {
        let mut roots = Vec::new();
        for r in
            std::iter::once(workspace.to_path_buf()).chain(extra_roots.iter().map(PathBuf::from))
        {
            let canon = canonicalize_lenient(&r)?;
            if !roots.contains(&canon) {
                roots.push(canon);
            }
        }
        Ok(Self {
            roots,
            deny_substrings: deny.iter().map(|d| d.to_lowercase()).collect(),
        })
    }

    pub fn roots(&self) -> &[PathBuf] {
        &self.roots
    }

    /// Classify a user/agent supplied path. Relative paths resolve
    /// against the first root (the workspace).
    pub fn classify(&self, path: &str) -> Result<(PathBuf, PathClass)> {
        let raw = Path::new(path);
        let joined = if raw.is_absolute() {
            raw.to_path_buf()
        } else {
            self.roots
                .first()
                .cloned()
                .unwrap_or_else(|| PathBuf::from("."))
                .join(raw)
        };
        let canon = canonicalize_lenient(&joined)?;
        let lower = canon.to_string_lossy().to_lowercase();
        for d in &self.deny_substrings {
            if lower.contains(d.as_str()) {
                return Ok((canon, PathClass::Denied));
            }
        }
        let class = if self.roots.iter().any(|r| canon.starts_with(r)) {
            PathClass::Allowed
        } else {
            PathClass::Outside
        };
        Ok((canon, class))
    }

    /// Strict check: path must exist within an allowed root.
    pub fn ensure_allowed(&self, path: &str) -> Result<PathBuf> {
        let (canon, class) = self.classify(path)?;
        match class {
            PathClass::Allowed => Ok(canon),
            PathClass::Denied => Err(ChimpError::PermissionDenied(format!(
                "path '{}' matches a deny rule",
                canon.display()
            ))),
            PathClass::Outside => Err(ChimpError::PermissionDenied(format!(
                "path '{}' is outside the authorized directories",
                canon.display()
            ))),
        }
    }
}

/// Canonicalize a path even when the final component does not exist yet
/// (canonicalizes the deepest existing ancestor, then re-appends).
pub fn canonicalize_lenient(path: &Path) -> Result<PathBuf> {
    if let Ok(c) = path.canonicalize() {
        return Ok(c);
    }
    // Walk up until an existing ancestor is found.
    let mut missing: Vec<std::ffi::OsString> = Vec::new();
    let mut cur = path.to_path_buf();
    loop {
        match cur.canonicalize() {
            Ok(base) => {
                let mut out = base;
                for comp in missing.iter().rev() {
                    out.push(comp);
                }
                return Ok(out);
            }
            Err(_) => match cur.file_name() {
                Some(name) => {
                    missing.push(name.to_os_string());
                    if !cur.pop() {
                        return Err(ChimpError::Fs(format!(
                            "cannot resolve path {}",
                            path.display()
                        )));
                    }
                }
                None => {
                    return Err(ChimpError::Fs(format!(
                        "cannot resolve path {}",
                        path.display()
                    )))
                }
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn blocks_parent_traversal() {
        let tmp = tempfile::tempdir().unwrap();
        let ws = tmp.path().join("ws");
        fs::create_dir_all(&ws).unwrap();
        let policy = PathPolicy::new(&ws, &[], &[]).unwrap();
        assert!(policy.ensure_allowed("../escape.txt").is_err());
        assert!(policy.ensure_allowed("sub/../../escape").is_err());
    }

    #[test]
    fn allows_inside_workspace() {
        let tmp = tempfile::tempdir().unwrap();
        let ws = tmp.path().join("ws");
        fs::create_dir_all(ws.join("a.txt")).unwrap();
        let policy = PathPolicy::new(&ws, &[], &[]).unwrap();
        assert!(policy.ensure_allowed("a.txt").is_ok());
        assert!(policy.ensure_allowed("newdir/file.rs").is_ok());
    }

    #[test]
    fn denies_matching_rules() {
        let tmp = tempfile::tempdir().unwrap();
        let ws = tmp.path().join("ws");
        fs::create_dir_all(ws.join("secrets")).unwrap();
        let policy = PathPolicy::new(&ws, &[], &["secrets".into()]).unwrap();
        assert!(policy.ensure_allowed("secrets/key.txt").is_err());
    }

    #[cfg(unix)]
    #[test]
    fn symlink_escape_blocked() {
        let tmp = tempfile::tempdir().unwrap();
        let ws = tmp.path().join("ws");
        let outside = tmp.path().join("outside");
        fs::create_dir_all(&ws).unwrap();
        fs::create_dir_all(&outside).unwrap();
        std::os::unix::fs::symlink(&outside, ws.join("link")).unwrap();
        let policy = PathPolicy::new(&ws, &[], &[]).unwrap();
        let (canon, class) = policy.classify("link/evil.txt").unwrap();
        assert_eq!(class, PathClass::Outside);
        assert!(canon.starts_with(outside.canonicalize().unwrap()));
    }
}
