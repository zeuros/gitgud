//! Patches staging, unstaging or discarding some changed lines, applied with `git apply`.
//!
//! Patches have no context lines (`--unidiff-zero`): the diff editor builds them from the lines picked.

use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::Path;
use std::time::{Duration, SystemTime};

use crate::{Git, Result};

/// What applying a patch does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PatchAction {
    /// Adds the working tree's lines to the index.
    Stage,
    /// Takes the index's lines back to HEAD's.
    Unstage,
    /// Takes the working tree's lines back to the index's.
    Discard,
}

/// Folder of the git dir the patches are written to before `git apply` reads them.
const PATCHES_DIR: &str = "gitgud-patches";

/// Patch files older than this are deleted when writing a new one: `git apply` has read them.
const PATCH_FILE_LIFETIME: Duration = Duration::from_secs(60);

/// `git apply` arguments applying the patch file at `patch_file`.
pub fn apply_args(patch_file: &str, action: PatchAction) -> Vec<String> {
    let action_args: &[&str] = match action {
        PatchAction::Stage => &["--cached"],
        PatchAction::Unstage => &["--cached", "-R"],
        PatchAction::Discard => &["-R"],
    };
    ["apply"]
        .iter()
        .chain(action_args)
        .chain(&["--unidiff-zero", "--allow-overlap", patch_file])
        .map(|arg| arg.to_string())
        .collect()
}

/// Writes `patch` to a file in the git dir, deleting the stale ones, and returns the `git apply`
/// arguments applying it.
pub fn write_patch(git: &Git, patch: &str, action: PatchAction) -> Result<Vec<String>> {
    let patches_dir = git.git_path(PATCHES_DIR)?;
    std::fs::create_dir_all(&patches_dir)?;
    delete_stale_patches(&patches_dir);

    let mut hasher = DefaultHasher::new();
    patch.hash(&mut hasher);
    let patch_file = patches_dir.join(format!("{:016x}.patch", hasher.finish()));
    std::fs::write(&patch_file, patch)?;
    Ok(apply_args(&patch_file.to_string_lossy(), action))
}

fn delete_stale_patches(patches_dir: &Path) {
    let Ok(entries) = std::fs::read_dir(patches_dir) else {
        return;
    };
    let now = SystemTime::now();
    for entry in entries.flatten() {
        let is_stale = entry
            .metadata()
            .and_then(|metadata| metadata.modified())
            .is_ok_and(|modified| {
                now.duration_since(modified)
                    .is_ok_and(|age| age > PATCH_FILE_LIFETIME)
            });
        if is_stale {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

/// Applies `patch` with `git apply`, through a file in the git dir.
pub fn apply_patch(git: &Git, patch: &str, action: PatchAction) -> Result<()> {
    let args = write_patch(git, patch, action)?;
    let arg_refs: Vec<&str> = args.iter().map(String::as_str).collect();
    git.run(&arg_refs)?;
    Ok(())
}

#[cfg(test)]
mod tests;
