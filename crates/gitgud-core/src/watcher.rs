//! Watches a folder tree and reports its changed paths in debounced batches.
//!
//! On Linux recursive watches aren't delegated to inotify: each directory gets its own watch, skipping ignored ones,
//! so no watch is registered inside `node_modules`, `target`, `.venv`… Directories created later are watched by the
//! flush thread. Other platforms use one recursive watch.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use ignore::WalkBuilder;
use ignore::gitignore::{Gitignore, GitignoreBuilder};
use notify::event::{EventKind, ModifyKind};
use notify::{Event, RecommendedWatcher, RecursiveMode, Watcher};

/// A batch is sent once no new event arrived for this long…
const QUIET: Duration = Duration::from_millis(600);
/// …or at the latest this long after its first event (continuous writes).
const MAX_WAIT: Duration = Duration::from_millis(2000);
const TICK: Duration = Duration::from_millis(100);

#[derive(Clone, Debug, Default)]
pub struct WatchOptions {
    /// Directory names skipped at any depth, or only right below the root when starting with `/` (as in .gitignore).
    pub ignored_dirs: Vec<String>,
    /// Skips what the repository's ignore rules exclude: the root is a worktree.
    pub respect_git_ignore: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WatchEvent {
    /// Paths changed, created or deleted, deduplicated, with `/` separators on every platform (as git reports them).
    Changed(Vec<String>),
    /// A directory created later couldn't be watched; sent once.
    Failed(WatchError),
}

/// Why a watch failed, for the app to tell the user.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WatchError {
    /// The OS limit of watched directories is reached: Linux's `fs.inotify.max_user_watches`, shared by every app of
    /// the user, with its value when known.
    WatchLimit {
        max_user_watches: Option<u64>,
    },
    Other(String),
}

impl From<notify::Error> for WatchError {
    fn from(error: notify::Error) -> Self {
        if is_watch_limit(&error) {
            WatchError::WatchLimit {
                max_user_watches: inotify_max_user_watches(),
            }
        } else {
            WatchError::Other(error.to_string())
        }
    }
}

impl WatchError {
    /// What the user is told when the watch of the worktree at `worktree_path` failed: what GitGud misses, and for
    /// the watch limit how to raise it.
    pub fn user_message(&self, worktree_path: &Path) -> String {
        let folder_name = worktree_path
            .file_name()
            .unwrap_or(worktree_path.as_os_str())
            .to_string_lossy();
        let consequence = "Until then, files changed outside GitGud show when its window regains focus, \
            and git commands run elsewhere after your next action in GitGud.";
        match self {
            WatchError::WatchLimit { max_user_watches } => {
                let current_limit = match max_user_watches {
                    Some(limit) => format!(" (fs.inotify.max_user_watches = {limit})"),
                    None => " (fs.inotify.max_user_watches)".to_string(),
                };
                format!(
                    "Can't watch every folder of {folder_name}: the system limit of watched folders{current_limit}, \
                    shared by all your apps, is reached. {consequence} \
                    To raise it: sudo sysctl fs.inotify.max_user_watches=524288, then restart GitGud \
                    (add fs.inotify.max_user_watches=524288 to a file in /etc/sysctl.d/ to keep it after a reboot)."
                )
            }
            WatchError::Other(message) => {
                format!("Can't watch the files of {folder_name}: {message}. {consequence}")
            }
        }
    }
}

fn is_watch_limit(error: &notify::Error) -> bool {
    matches!(error.kind, notify::ErrorKind::MaxFilesWatch)
}

fn inotify_max_user_watches() -> Option<u64> {
    std::fs::read_to_string("/proc/sys/fs/inotify/max_user_watches")
        .ok()?
        .trim()
        .parse()
        .ok()
}

/// A running watch. Dropping it stops the flush thread and the OS watcher.
pub struct Watch {
    stop: Arc<AtomicBool>,
}

impl Drop for Watch {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

#[derive(Default)]
struct Pending {
    paths: Vec<String>,
    seen: HashSet<String>,
    first: Option<Instant>,
    last: Option<Instant>,
    /// Directories created or moved in since the last tick, still to be watched (Linux).
    new_dirs: Vec<PathBuf>,
}

/// The ignore rules of a worktree, read when the watch starts: its .gitignore files (the deepest first), then the
/// repository's info/exclude and the global excludes file.
struct GitIgnoreRules {
    /// Each matcher with its directory, relative to the worktree.
    matchers: Vec<(PathBuf, Gitignore)>,
}

impl GitIgnoreRules {
    /// `dirs`: the worktree's directories, whose .gitignore files are read.
    fn read(worktree: &Path, dirs: &[PathBuf]) -> Self {
        let mut matchers: Vec<(PathBuf, Gitignore)> = std::iter::once(worktree)
            .chain(dirs.iter().map(PathBuf::as_path))
            .filter_map(|dir| {
                let relative_dir = dir.strip_prefix(worktree).ok()?.to_path_buf();
                Some((relative_dir, Gitignore::new(dir.join(".gitignore")).0))
            })
            .chain(
                common_dir(worktree)
                    .map(|dir| (PathBuf::new(), Gitignore::new(dir.join("info/exclude")).0)),
            )
            .chain(std::iter::once((
                PathBuf::new(),
                GitignoreBuilder::new(worktree).build_global().0,
            )))
            .filter(|(_, matcher)| !matcher.is_empty())
            .collect();
        // Stable: at the worktree's root, .gitignore comes before info/exclude and the global file.
        matchers.sort_by_key(|(dir, _)| std::cmp::Reverse(dir.components().count()));
        GitIgnoreRules { matchers }
    }

    /// `relative`: a path relative to the worktree. The first rule matching it or a parent decides, a `!pattern` keeping it.
    fn is_ignored(&self, relative: &Path, is_dir: bool) -> bool {
        self.matchers
            .iter()
            .filter_map(|(dir, matcher)| {
                Some(matcher.matched_path_or_any_parents(relative.strip_prefix(dir).ok()?, is_dir))
            })
            .find(|matched| !matched.is_none())
            .is_some_and(|matched| matched.is_ignore())
    }
}

/// The common dir of the repository `worktree` belongs to: its `.git` dir, or for a linked worktree (a `.git` file
/// holding `gitdir: <main>/.git/worktrees/<name>`) the dir its `commondir` file names.
fn common_dir(worktree: &Path) -> Option<PathBuf> {
    let dot_git = worktree.join(".git");
    if dot_git.is_dir() {
        return Some(dot_git);
    }
    let git_dir = worktree.join(
        std::fs::read_to_string(&dot_git)
            .ok()?
            .trim()
            .strip_prefix("gitdir: ")?,
    );
    let common_dir = std::fs::read_to_string(git_dir.join("commondir")).ok()?;
    Some(git_dir.join(common_dir.trim()))
}

/// A watched root, and the ignore rules of the worktree it is when the watch respects them.
struct Root {
    path: PathBuf,
    git_ignore_rules: Option<Arc<GitIgnoreRules>>,
}

/// Whether `path` is in an ignored dir below the watched root it belongs to (a root may itself be in one: a git dir,
/// a repository under /tmp), or excluded by the root's ignore rules.
fn is_ignored(path: &Path, is_dir: bool, roots: &[Root], ignored_dirs: &[String]) -> bool {
    let (relative, git_ignore_rules) = roots
        .iter()
        .find_map(|root| {
            Some((
                path.strip_prefix(&root.path).ok()?,
                root.git_ignore_rules.as_deref(),
            ))
        })
        .unwrap_or((path, None));
    let in_ignored_dir = relative.components().enumerate().any(|(depth, component)| {
        is_ignored_dir(
            &component.as_os_str().to_string_lossy(),
            depth == 0,
            ignored_dirs,
        )
    });
    in_ignored_dir || git_ignore_rules.is_some_and(|rules| rules.is_ignored(relative, is_dir))
}

/// Whether a dir named `name` is skipped: an `ignored_dirs` entry matches at any depth, or only right below the
/// watched root when it starts with `/`.
fn is_ignored_dir(name: &str, below_root: bool, ignored_dirs: &[String]) -> bool {
    ignored_dirs
        .iter()
        .any(|ignored| match ignored.strip_prefix('/') {
            Some(anchored) => below_root && name == anchored,
            None => name == ignored,
        })
}

/// The directories below `dir` (the watched root when `is_root`), never descending into ignored dirs (`ignored_dirs`,
/// and with `git_ignore` what the repository's ignore rules exclude) or symlinks. A directory that can't be read is skipped.
fn tree_dirs(dir: &Path, is_root: bool, ignored_dirs: &[String], git_ignore: bool) -> Vec<PathBuf> {
    let ignored_dirs = ignored_dirs.to_vec();
    WalkBuilder::new(dir)
        .standard_filters(false)
        .git_ignore(git_ignore)
        .git_exclude(git_ignore)
        .git_global(git_ignore)
        .parents(git_ignore)
        .filter_entry(move |entry| {
            let name = entry.file_name().to_string_lossy();
            // DirEntry::file_type doesn't follow symlinks.
            let is_dir = entry
                .file_type()
                .is_some_and(|file_type| file_type.is_dir());
            is_dir && !is_ignored_dir(&name, is_root && entry.depth() == 1, &ignored_dirs)
        })
        .build()
        .flatten()
        .filter(|entry| entry.depth() > 0)
        .map(|entry| entry.into_path())
        .collect()
}

fn lock(watcher: &Mutex<RecommendedWatcher>) -> MutexGuard<'_, RecommendedWatcher> {
    watcher.lock().unwrap_or_else(|poison| poison.into_inner())
}

/// Adds a non-recursive watch on `dir` and its subdirectories `dirs` (from `tree_dirs`). Fails if `dir` itself can't
/// be watched or the watch limit is hit; a subdirectory that vanished meanwhile is skipped.
#[cfg(target_os = "linux")]
fn watch_tree(
    watcher: &Mutex<RecommendedWatcher>,
    dir: &Path,
    dirs: &[PathBuf],
) -> notify::Result<()> {
    let mut watcher = lock(watcher);
    watcher.watch(dir, RecursiveMode::NonRecursive)?;
    for subdir in dirs {
        if let Err(error) = watcher.watch(subdir, RecursiveMode::NonRecursive)
            && is_watch_limit(&error)
        {
            return Err(error);
        }
    }
    Ok(())
}

/// Watches the tree at `root`, calling `on_event` from a background thread with each batch of changed paths.
pub fn watch(
    root: &Path,
    options: &WatchOptions,
    on_event: impl Fn(WatchEvent) + Send + 'static,
) -> Result<Watch, WatchError> {
    let git_ignore = options.respect_git_ignore;
    let ignored_dirs: Arc<[String]> = options.ignored_dirs.clone().into();
    // Watched one by one on Linux; their .gitignore files read with git_ignore.
    let dirs = if git_ignore || cfg!(target_os = "linux") {
        tree_dirs(root, true, &ignored_dirs, git_ignore)
    } else {
        Vec::new()
    };
    let git_ignore_rules = git_ignore.then(|| Arc::new(GitIgnoreRules::read(root, &dirs)));
    // The canonical root too: FSEvents (macOS) reports resolved paths, /private/tmp/… for a root opened as /tmp/….
    let canonical_root = root
        .canonicalize()
        .ok()
        .filter(|canonical| canonical != root);
    let roots: Arc<[Root]> = std::iter::once(root.to_path_buf())
        .chain(canonical_root)
        .map(|path| Root {
            path,
            git_ignore_rules: git_ignore_rules.clone(),
        })
        .collect();

    let pending = Arc::new(Mutex::new(Pending::default()));
    let stop = Arc::new(AtomicBool::new(false));

    // Runs on notify's event thread: only records, never calls back into the watcher (deadlock).
    let handler = {
        let pending = pending.clone();
        let ignored_dirs = ignored_dirs.clone();
        move |result: notify::Result<Event>| {
            let Ok(event) = result else { return };
            if matches!(event.kind, EventKind::Access(_)) {
                return;
            }
            let adds_dir = cfg!(target_os = "linux")
                && matches!(
                    event.kind,
                    EventKind::Create(_) | EventKind::Modify(ModifyKind::Name(_))
                );

            let mut pending = pending.lock().unwrap_or_else(|poison| poison.into_inner());
            for path in &event.paths {
                // symlink_metadata: a symlink to a directory must not be walked.
                let is_dir = path
                    .symlink_metadata()
                    .is_ok_and(|metadata| metadata.is_dir());
                if is_ignored(path, is_dir, &roots, &ignored_dirs) {
                    continue;
                }
                if adds_dir && is_dir {
                    pending.new_dirs.push(path.clone());
                }
                if let Some(path) = path.to_str() {
                    // On Windows notify joins the watched root and the file name with `\`.
                    let path = if cfg!(windows) {
                        path.replace('\\', "/")
                    } else {
                        path.to_owned()
                    };
                    if pending.seen.insert(path.clone()) {
                        pending.paths.push(path);
                    }
                }
            }
            if !pending.paths.is_empty() {
                let now = Instant::now();
                pending.first.get_or_insert(now);
                pending.last = Some(now);
            }
        }
    };

    let watcher = Arc::new(Mutex::new(notify::recommended_watcher(handler)?));
    #[cfg(target_os = "linux")]
    watch_tree(&watcher, root, &dirs)?;
    #[cfg(not(target_os = "linux"))]
    lock(&watcher).watch(root, RecursiveMode::Recursive)?;

    // Flush thread: watches new directories and sends debounced batches. It owns the watcher, dropped when it stops.
    {
        let stop = stop.clone();
        std::thread::spawn(move || {
            let mut watch_limit_reported = false;
            while !stop.load(Ordering::Relaxed) {
                std::thread::sleep(TICK);

                let (new_dirs, batch) = {
                    let mut pending = pending.lock().unwrap_or_else(|poison| poison.into_inner());
                    let new_dirs = std::mem::take(&mut pending.new_dirs);
                    let now = Instant::now();
                    let due = match (pending.first, pending.last) {
                        (Some(first), Some(last)) => now - last >= QUIET || now - first >= MAX_WAIT,
                        _ => false,
                    };
                    let batch = due.then(|| std::mem::take(&mut *pending).paths);
                    (new_dirs, batch)
                };

                #[cfg(target_os = "linux")]
                for new_dir in &new_dirs {
                    // The dir may already be gone again: only the watch limit is reported, once.
                    let new_dir_subdirs = tree_dirs(new_dir, false, &ignored_dirs, git_ignore);
                    if let Err(error) = watch_tree(&watcher, new_dir, &new_dir_subdirs)
                        && is_watch_limit(&error)
                        && !watch_limit_reported
                    {
                        watch_limit_reported = true;
                        on_event(WatchEvent::Failed(error.into()));
                    }
                }
                #[cfg(not(target_os = "linux"))]
                let _ = (&new_dirs, &watcher, &mut watch_limit_reported);

                if let Some(paths) = batch
                    && !stop.load(Ordering::Relaxed)
                {
                    on_event(WatchEvent::Changed(paths));
                }
            }
        });
    }

    Ok(Watch { stop })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn git_ignore_rules_skip_ignored_dirs_and_files() {
        let worktree = tempfile::tempdir().unwrap();
        let worktree = worktree.path();
        for dir in [".git/info", ".venv/lib", "src/generated", "src/kept"] {
            std::fs::create_dir_all(worktree.join(dir)).unwrap();
        }
        std::fs::write(worktree.join(".gitignore"), ".venv/\n*.log\n").unwrap();
        std::fs::write(worktree.join("src/.gitignore"), "generated/\n!keep.log\n").unwrap();
        std::fs::write(worktree.join(".git/info/exclude"), "local.txt\n").unwrap();

        let dirs = tree_dirs(worktree, true, &[".git".into()], true);
        let rules = GitIgnoreRules::read(worktree, &dirs);
        let relative_dirs: Vec<_> = dirs
            .iter()
            .map(|dir| dir.strip_prefix(worktree).unwrap().to_path_buf())
            .collect();

        assert_eq!(relative_dirs.len(), 2, "{relative_dirs:?}");
        assert!(
            relative_dirs.contains(&PathBuf::from("src"))
                && relative_dirs.contains(&PathBuf::from("src/kept"))
        );
        assert!(rules.is_ignored(Path::new(".venv/lib/site.py"), false));
        assert!(rules.is_ignored(Path::new("src/generated/a.ts"), false));
        assert!(rules.is_ignored(Path::new("build.log"), false));
        assert!(rules.is_ignored(Path::new("local.txt"), false));
        assert!(!rules.is_ignored(Path::new("src/keep.log"), false));
        assert!(!rules.is_ignored(Path::new("src/kept/a.ts"), false));
    }

    #[test]
    fn anchored_ignored_dirs_match_only_below_the_root() {
        let common_dir = tempfile::tempdir().unwrap();
        let common_dir = common_dir.path();
        for dir in ["objects/ab", "refs/heads/hooks", "hooks"] {
            std::fs::create_dir_all(common_dir.join(dir)).unwrap();
        }
        let ignored_dirs = ["/objects".to_string(), "/hooks".to_string()];

        let dirs = tree_dirs(common_dir, true, &ignored_dirs, false);
        let roots = [Root {
            path: common_dir.to_path_buf(),
            git_ignore_rules: None,
        }];

        assert_eq!(dirs.len(), 3, "{dirs:?}");
        assert!(dirs.contains(&common_dir.join("refs/heads/hooks")));
        assert!(is_ignored(
            &common_dir.join("objects/ab/cd"),
            false,
            &roots,
            &ignored_dirs
        ));
        assert!(!is_ignored(
            &common_dir.join("refs/heads/hooks/main"),
            false,
            &roots,
            &ignored_dirs
        ));
        assert!(!is_ignored(
            &common_dir.join("refs/heads/objects"),
            false,
            &roots,
            &ignored_dirs
        ));
    }

    #[test]
    fn the_watch_limit_message_names_the_limit_and_how_to_raise_it() {
        let error = WatchError::WatchLimit {
            max_user_watches: Some(8192),
        };

        let message = error.user_message(Path::new("/home/me/big-repo"));

        assert!(
            message.contains("Can't watch every folder of big-repo"),
            "{message}"
        );
        assert!(
            message.contains("fs.inotify.max_user_watches = 8192"),
            "{message}"
        );
        assert!(
            message.contains("sudo sysctl fs.inotify.max_user_watches=524288"),
            "{message}"
        );
    }

    #[test]
    fn another_failure_gives_its_error() {
        let error = WatchError::Other("No such file or directory".into());

        let message = error.user_message(Path::new("/home/me/repo"));

        assert!(
            message.starts_with(
                "Can't watch the files of repo: No such file or directory. Until then"
            ),
            "{message}"
        );
    }

    #[test]
    fn changes_arrive_in_one_batch() {
        let root = tempfile::tempdir().unwrap();
        std::fs::create_dir(root.path().join("node_modules")).unwrap();
        let options = WatchOptions {
            ignored_dirs: vec!["node_modules".into()],
            respect_git_ignore: false,
        };
        let (sender, receiver) = std::sync::mpsc::channel();
        let _watch = watch(root.path(), &options, move |event| {
            let _ = sender.send(event);
        })
        .unwrap();

        std::fs::write(root.path().join("a.txt"), "a").unwrap();
        std::fs::write(root.path().join("node_modules/b.js"), "b").unwrap();
        std::fs::create_dir(root.path().join("new")).unwrap();
        std::thread::sleep(Duration::from_millis(300));
        std::fs::write(root.path().join("new/c.txt"), "c").unwrap();

        let WatchEvent::Changed(paths) = receiver.recv_timeout(Duration::from_secs(5)).unwrap()
        else {
            panic!("expected a batch");
        };
        let file_names: HashSet<&str> = paths
            .iter()
            .filter_map(|path| path.rsplit('/').next())
            .collect();
        assert!(file_names.contains("a.txt"), "{paths:?}");
        assert!(file_names.contains("c.txt"), "{paths:?}");
        assert!(!file_names.contains("b.js"), "{paths:?}");
    }
}
