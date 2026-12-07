//! Session titles and the search through transcripts.

use super::*;

/// Claude's title of each session, by session id; read again when its transcript changes.
#[derive(Clone, Debug, Default)]
pub struct SessionTitles {
    pub titles_by_session_id: HashMap<String, String>,
    /// The transcripts' modification time when their title was read.
    read_mtimes_by_path: HashMap<PathBuf, u64>,
}

impl SessionTitles {
    /// Reads the titles of the sessions whose transcript changed since last read.
    pub fn refresh(&mut self, claude: &ClaudeConfig, sessions: &[LlmSession]) {
        let changed: Vec<(String, PathBuf, u64)> = sessions
            .iter()
            .filter_map(|session| {
                let path = claude.transcript_path(session)?;
                let session_id = session.session_id.clone()?;
                let mtime_ms = session
                    .ended_at_ms
                    .or_else(|| modified_ms(&path))
                    .unwrap_or(0);
                (self.read_mtimes_by_path.get(&path) != Some(&mtime_ms))
                    .then_some((session_id, path, mtime_ms))
            })
            .collect();
        if changed.is_empty() {
            return;
        }

        let paths: Vec<PathBuf> = changed.iter().map(|(_, path, _)| path.clone()).collect();
        let titles = transcript::titles(&paths);
        for ((session_id, path, mtime_ms), title) in changed.into_iter().zip(titles) {
            self.read_mtimes_by_path.insert(path, mtime_ms);
            if let Some(title) = title {
                self.titles_by_session_id.insert(session_id, title);
            }
        }
    }

    /// Claude's title of the session, if it has one yet.
    pub fn title_of(&self, session: &LlmSession) -> Option<&str> {
        self.titles_by_session_id
            .get(session.session_id.as_ref()?)
            .map(String::as_str)
    }
}

/// A transcript holding the words searched, as a session of a worktree.
#[derive(Clone, Debug, PartialEq)]
pub struct SessionMatch {
    pub session: LlmSession,
    pub worktree_path: String,
    pub found: TranscriptMatch,
}

/// The Claude sessions of the worktrees whose prompts or answers hold `query`, the most recent first, each sent to
/// `on_match` as found (see `transcript::search`). Returns the number sent.
pub fn search_sessions(
    claude: &ClaudeConfig,
    worktree_paths: &[&str],
    running: &[LlmSession],
    query: &str,
    keep_going: &(dyn Fn() -> bool + Sync),
    on_match: &(dyn Fn(SessionMatch) -> bool + Sync),
) -> usize {
    let worktree_path_of_dir: HashMap<PathBuf, &str> = worktree_paths
        .iter()
        .map(|worktree_path| (claude.project_dir(worktree_path), *worktree_path))
        .collect();
    let dirs: Vec<PathBuf> = worktree_path_of_dir.keys().cloned().collect();
    transcript::search(&dirs, query, keep_going, &|found| {
        let worktree_path = found
            .path
            .parent()
            .and_then(|dir| worktree_path_of_dir.get(dir))
            .copied()
            .unwrap_or_default();
        let session_id = found
            .path
            .file_stem()
            .map(|stem| stem.to_string_lossy().into_owned())
            .unwrap_or_default();
        let session = running
            .iter()
            .find(|session| session.session_id.as_deref() == Some(session_id.as_str()))
            .cloned()
            .unwrap_or_else(|| LlmSession {
                tool: "claude".into(),
                cwd: worktree_path.to_string(),
                session_id: Some(session_id),
                ended_at_ms: Some(found.modified_ms),
                ..LlmSession::default()
            });
        on_match(SessionMatch {
            session,
            worktree_path: worktree_path.to_string(),
            found,
        })
    })
}
