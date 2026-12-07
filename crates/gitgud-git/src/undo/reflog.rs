//! Reading the HEAD reflog into actions, and their labels.

use super::*;

/// Reads the reflog of HEAD, newest entry first.
pub fn reflog(git: &Git) -> Result<Vec<ReflogEntry>> {
    let depth = REFLOG_DEPTH.to_string();
    let format = format!("--format={REFLOG_FORMAT}");
    Ok(parse_reflog(&git.run(&["reflog", "-n", &depth, &format])?))
}

/// Parses `git reflog --format=REFLOG_FORMAT`, newest entry first.
pub fn parse_reflog(output: &str) -> Vec<ReflogEntry> {
    output
        .lines()
        .filter(|line| !line.is_empty())
        .map(|line| {
            let (sha, subject) = line.split_once('\t').unwrap_or((line, ""));
            ReflogEntry {
                sha: sha.to_string(),
                subject: subject.to_string(),
            }
        })
        .collect()
}

/// Reflog subject of a journaled action, or of its undo / redo.
pub fn journal_subject(payload: &JournalPayload, marker: Option<Marker>) -> String {
    let json = serde_json::to_string(payload).expect("journal payloads serialize");
    match marker {
        Some(marker) => format!("gitgud {}: {JOURNAL}{json}", marker.word()),
        None => format!("gitgud {JOURNAL}{json}"),
    }
}

pub(super) fn parse_journal(subject: &str) -> Option<JournalPayload> {
    serde_json::from_str(subject.strip_prefix(JOURNAL)?).ok()
}

pub(super) fn kind_of(subject: &str) -> UndoKind {
    if subject.starts_with(JOURNAL) {
        return match parse_journal(subject) {
            Some(_) => UndoKind::Journal,
            None => UndoKind::Other,
        };
    }
    if CHECKOUT.is_match(subject) {
        UndoKind::Checkout
    } else if subject.starts_with("commit (merge):") || subject.starts_with("merge ") {
        UndoKind::Merge
    } else if subject.starts_with("commit") {
        UndoKind::Commit
    } else if subject.starts_with("reset:") {
        UndoKind::Reset
    } else if subject.starts_with("pull") {
        UndoKind::Pull
    } else if subject.starts_with("cherry-pick") {
        UndoKind::CherryPick
    } else if subject.starts_with("revert") {
        UndoKind::Revert
    } else if REBASE_END.is_match(subject) {
        UndoKind::Rebase
    } else {
        UndoKind::Other
    }
}

// `git reset` appends ": moving to <rev>" or ": updating HEAD" to GIT_REFLOG_ACTION, `git checkout` uses it as is.
pub(super) fn original_subject(subject: &str) -> String {
    if !MARKER.is_match(subject) {
        return match subject.strip_prefix("gitgud did: ") {
            Some(json) => format!("{JOURNAL}{json}"),
            None => subject.to_string(),
        };
    }
    let original = MARKER.replace(subject, "");
    if CHECKOUT.is_match(&original) || original.starts_with(JOURNAL) {
        original.into_owned()
    } else {
        RESET_SUFFIX.replace(&original, "").into_owned()
    }
}

/// Groups reflog entries into user-level actions (a whole rebase is one), dropping those that left HEAD in place.
pub fn to_actions(reflog: &[ReflogEntry]) -> Vec<ReflogAction> {
    let mut actions = Vec::new();
    let mut index = 0;

    while index < reflog.len() {
        let ReflogEntry { sha, subject } = &reflog[index];
        let marker = MARKER.captures(subject).map(|captures| match &captures[1] {
            "undo" => Marker::Undo,
            _ => Marker::Redo,
        });
        let mut last = index;

        if marker.is_none() && REBASE_STEP.is_match(subject) {
            let start = REBASE_END
                .is_match(subject)
                .then(|| {
                    (index + 1..reflog.len())
                        .find(|&later| REBASE_START.is_match(&reflog[later].subject))
                })
                .flatten();
            let Some(start) = start else {
                actions.push(ReflogAction {
                    kind: UndoKind::RebaseInProgress,
                    marker: None,
                    subject: subject.clone(),
                    sha: sha.clone(),
                    previous_sha: None,
                });
                index += 1;
                continue;
            };
            last = start;
        }

        let original = original_subject(subject);
        let action = ReflogAction {
            kind: kind_of(&original),
            marker,
            subject: original,
            sha: sha.clone(),
            previous_sha: reflog.get(last + 1).map(|entry| entry.sha.clone()),
        };
        index = last + 1;

        // e.g. `git stash` and unstaging log "reset: moving to HEAD", an aborted rebase ends where it started.
        let left_head_in_place = action.previous_sha.as_deref() == Some(sha.as_str());
        if marker.is_none()
            && action.kind != UndoKind::Checkout
            && action.kind != UndoKind::Journal
            && left_head_in_place
        {
            continue;
        }
        actions.push(action);
    }

    actions
}

pub(super) fn describe_journal(payload: &JournalPayload) -> String {
    match payload {
        JournalPayload::Stash { .. } => "stash".into(),
        JournalPayload::StashPop { message, .. } => format!("pop of stash \"{message}\""),
        JournalPayload::StashApply { .. } => "stash apply".into(),
        JournalPayload::StashDrop { message, .. } => format!("drop of stash \"{message}\""),
        JournalPayload::BranchCreate { name, .. } => format!("creation of branch {name}"),
        JournalPayload::BranchDelete { name, .. } => format!("deletion of branch {name}"),
        JournalPayload::BranchRename { from, to } => format!("rename of {from} to {to}"),
        JournalPayload::BranchMove { name, .. } => format!("move of branch {name}"),
        JournalPayload::TagDelete { name, .. } => format!("deletion of tag {name}"),
        JournalPayload::RemoteDelete {
            remote, refname, ..
        } => match refname.strip_prefix("refs/tags/") {
            Some(tag_name) => format!("deletion of tag {tag_name} on {remote}"),
            None => format!(
                "deletion of {remote}/{}",
                refname.strip_prefix("refs/heads/").unwrap_or(refname)
            ),
        },
    }
}

pub(super) fn describe(action: &ReflogAction) -> String {
    let subject = action.subject.as_str();
    let body = match subject.split_once(':') {
        Some((_, body)) => body.trim_start(),
        None => subject,
    };
    match action.kind {
        UndoKind::Journal => parse_journal(subject)
            .map(|payload| describe_journal(&payload))
            .unwrap_or_default(),
        UndoKind::Checkout => format!("checkout of {}", &CHECKOUT.captures(subject).unwrap()[2]),
        UndoKind::Commit if subject.starts_with("commit (amend)") => format!("amend: {body}"),
        UndoKind::Commit => format!("commit: {body}"),
        UndoKind::Merge if subject.starts_with("commit (merge)") => format!("merge: {body}"),
        UndoKind::Merge => subject.split(':').next().unwrap_or(subject).to_string(),
        UndoKind::CherryPick => format!("cherry-pick: {body}"),
        UndoKind::Revert => format!("revert: {}", body.strip_prefix("Revert ").unwrap_or(body)),
        UndoKind::Reset => format!(
            "reset to {}",
            body.strip_prefix("moving to ").unwrap_or(body)
        ),
        UndoKind::Pull => "pull".into(),
        UndoKind::Rebase => "rebase".into(),
        UndoKind::RebaseInProgress | UndoKind::Other => "last action".into(),
    }
}
