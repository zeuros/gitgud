//! Git LFS pointer files, and the objects they name in the local LFS store.

use std::path::PathBuf;

use crate::{Git, Result};

/// A pointer file's content: the object it stands for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LfsPointer {
    /// The object's sha256, in hex.
    pub oid: String,
    pub size: u64,
}

/// Like git-lfs, a pointer file is smaller than this.
pub const MAX_POINTER_BYTES: u64 = 1024;
const VERSION_LINE: &str = "version https://git-lfs.github.com/spec/v1";

/// The pointer a file's bytes hold, if they are one.
pub fn parse_pointer(bytes: &[u8]) -> Option<LfsPointer> {
    if bytes.len() as u64 >= MAX_POINTER_BYTES {
        return None;
    }
    let text = std::str::from_utf8(bytes).ok()?;
    let mut lines = text.lines();
    if lines.next()? != VERSION_LINE {
        return None;
    }
    let (mut oid, mut size) = (None, None);
    for line in lines {
        if let Some(hex) = line.strip_prefix("oid sha256:") {
            oid = Some(hex);
        } else if let Some(bytes) = line.strip_prefix("size ") {
            size = bytes.parse().ok();
        }
    }
    let oid =
        oid.filter(|hex| hex.len() == 64 && hex.bytes().all(|byte| byte.is_ascii_hexdigit()))?;
    Some(LfsPointer {
        oid: oid.to_ascii_lowercase(),
        size: size?,
    })
}

/// Where git-lfs keeps the object: `<common dir>/lfs/objects/ab/cd/abcd…`.
pub fn object_path(git: &Git, pointer: &LfsPointer) -> Result<PathBuf> {
    let oid = &pointer.oid;
    Ok(git
        .git_dirs()?
        .common_dir
        .join("lfs/objects")
        .join(&oid[0..2])
        .join(&oid[2..4])
        .join(oid))
}

/// The object's bytes, or `None` when it wasn't downloaded.
pub fn read_object(git: &Git, pointer: &LfsPointer) -> Result<Option<Vec<u8>>> {
    match std::fs::read(object_path(git, pointer)?) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error.into()),
    }
}

#[cfg(test)]
mod tests;
