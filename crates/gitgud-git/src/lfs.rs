//! Git LFS: whether a repository needs it set up, its pointer files, and the objects they name in the local LFS
//! store.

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

/// What a repository using LFS lacks for git to download and check out its files.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LfsSetup {
    /// `git lfs` isn't a git command.
    NotInstalled,
    /// git-lfs is installed but its filter isn't in git's config: `git lfs install` adds it.
    FilterMissing,
}

/// What the repository needs before git can check out its LFS files; `None` when it doesn't use LFS or is set up.
pub fn missing_setup(git: &Git) -> Result<Option<LfsSetup>> {
    if !uses_lfs(git)? {
        return Ok(None);
    }
    if git.run(&["lfs", "version"]).is_err() {
        return Ok(Some(LfsSetup::NotInstalled));
    }
    Ok((!has_filter(git)).then_some(LfsSetup::FilterMissing))
}

/// Whether a tracked file has the `filter=lfs` attribute.
pub fn uses_lfs(git: &Git) -> Result<bool> {
    let files = git.run(&["ls-files", "--", ":(attr:filter=lfs)"])?;
    Ok(!files.trim().is_empty())
}

/// Whether git's config has the LFS filter `git lfs install` adds.
pub fn has_filter(git: &Git) -> bool {
    git.run(&["config", "--get", "filter.lfs.process"])
        .is_ok_and(|process| !process.trim().is_empty())
}

#[cfg(test)]
mod tests;
