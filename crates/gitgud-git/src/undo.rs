//! Undo and redo, derived from the HEAD reflog alone: they survive restarts and follow actions done outside the app.
//!
//! Our own moves are tagged through `GIT_REFLOG_ACTION` ("gitgud undo: <original subject>"), so the reflog reads
//! back as an editor-like history: an undo cancels the action below it, a redo cancels an undo.
//!
//! Actions that don't move HEAD (stashes, branches, tags) leave no trace there, so they are journaled as entries
//! keeping HEAD in place ("gitgud did: <json>"), holding what it takes to revert them.

use std::collections::HashMap;
use std::io::Write;
use std::process::{Command, Stdio};
use std::sync::LazyLock;

use regex::Regex;
use serde::{Deserialize, Serialize};

use crate::git::NOOP_EDITOR;
use crate::{Error, Git, Result};

#[derive(Clone, Debug, PartialEq)]
pub struct ReflogEntry {
    pub sha: String,
    pub subject: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UndoKind {
    Checkout,
    Commit,
    Reset,
    Merge,
    Pull,
    CherryPick,
    Revert,
    Rebase,
    RebaseInProgress,
    Journal,
    Other,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Marker {
    Undo,
    Redo,
}

impl Marker {
    fn word(self) -> &'static str {
        match self {
            Marker::Undo => "undo",
            Marker::Redo => "redo",
        }
    }
}

/// An action that left no trace on HEAD, as journaled in the reflog. Its JSON is the 2.x app's.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "t", rename_all = "kebab-case")]
pub enum JournalPayload {
    Stash {
        sha: String,
        #[serde(rename = "msg")]
        message: String,
    },
    StashPop {
        sha: String,
        #[serde(rename = "msg")]
        message: String,
    },
    StashDrop {
        sha: String,
        #[serde(rename = "msg")]
        message: String,
    },
    StashApply {
        sha: String,
    },
    BranchCreate {
        name: String,
        sha: String,
    },
    BranchDelete {
        name: String,
        sha: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        upstream: Option<String>,
    },
    BranchRename {
        from: String,
        to: String,
    },
    BranchMove {
        name: String,
        from: String,
        to: String,
    },
    TagDelete {
        name: String,
        sha: String,
    },
    /// `refname` is the full name on the remote: refs/heads/… or refs/tags/….
    RemoteDelete {
        remote: String,
        #[serde(rename = "ref")]
        refname: String,
        sha: String,
    },
}

/// A user-level action read from the reflog (a whole rebase is one).
#[derive(Clone, Debug, PartialEq)]
pub struct ReflogAction {
    pub kind: UndoKind,
    pub marker: Option<Marker>,
    /// Reflog subject of the user action this is about (the undone / redone one for our own entries).
    pub subject: String,
    pub sha: String,
    /// HEAD before the action, `None` for the oldest entry of the reflog.
    pub previous_sha: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct UndoStep {
    pub args: Vec<String>,
    /// Git command whose output is fed to `args` on stdin; nothing runs when it outputs nothing.
    pub input_from: Option<Vec<String>>,
    /// Failing is fine.
    pub optional: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct UndoPlan {
    pub label: String,
    pub steps: Vec<UndoStep>,
    /// Run when `steps` fail.
    pub fallback_steps: Option<Vec<UndoStep>>,
    pub marker: Marker,
    /// For steps moving HEAD: the GIT_REFLOG_ACTION making git log them as this undo / redo.
    pub reflog_action: Option<String>,
    /// For a journaled action: what to log once the steps are done.
    pub journal: Option<JournalPayload>,
}

/// What `JournalRecorder` read, by key; a command that failed or printed nothing is missing.
pub type Captured = HashMap<&'static str, String>;

/// What to read before and after a git command to be able to revert it later.
pub struct JournalRecorder {
    pub before: Vec<(&'static str, Vec<String>)>,
    pub after: Vec<(&'static str, Vec<String>)>,
    /// `None` when the command turned out to change nothing worth undoing.
    #[allow(clippy::type_complexity)]
    pub payload: Box<dyn Fn(&Captured, &Captured) -> Option<JournalPayload>>,
}

pub const REFLOG_FORMAT: &str = "%H\t%gs";
/// Enough to walk past long undo / redo chains and rebases of many commits.
pub const REFLOG_DEPTH: usize = 500;

const JOURNAL: &str = "did: ";

fn regex(pattern: &str) -> Regex {
    Regex::new(pattern).expect("valid regex")
}

static MARKER: LazyLock<Regex> = LazyLock::new(|| regex(r"^gitgud (undo|redo): "));
static CHECKOUT: LazyLock<Regex> =
    LazyLock::new(|| regex(r"^checkout: moving from (\S+) to (\S+)$"));
static REBASE_END: LazyLock<Regex> =
    LazyLock::new(|| regex(r"^[^:]*rebase[^:]*\((finish|abort)\):"));
static REBASE_START: LazyLock<Regex> = LazyLock::new(|| regex(r"^[^:]*rebase[^:]*\(start\):"));
static REBASE_STEP: LazyLock<Regex> = LazyLock::new(|| regex(r"^[^:]*rebase[^:]*\(\w+\):"));
static RESET_SUFFIX: LazyLock<Regex> = LazyLock::new(|| regex(r": (moving to \S+|updating HEAD)$"));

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

fn parse_journal(subject: &str) -> Option<JournalPayload> {
    serde_json::from_str(subject.strip_prefix(JOURNAL)?).ok()
}

fn kind_of(subject: &str) -> UndoKind {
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
fn original_subject(subject: &str) -> String {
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

fn describe_journal(payload: &JournalPayload) -> String {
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

fn describe(action: &ReflogAction) -> String {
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

fn strings(args: &[&str]) -> Vec<String> {
    args.iter().map(|arg| arg.to_string()).collect()
}

fn step(args: &[&str]) -> UndoStep {
    UndoStep {
        args: strings(args),
        input_from: None,
        optional: false,
    }
}

// A stash is addressed by position, which moves around: resolved from its sha when the step runs.
fn stash_placeholder(sha: &str) -> String {
    format!("{{stash:{sha}}}")
}

/// Replaces the stash placeholders of a step by `stash@{n}`, given `git stash list --format=%H`.
fn resolve_stash_refs(args: &[String], stash_shas: &[String]) -> Result<Vec<String>> {
    args.iter()
        .map(|arg| {
            let Some(sha) = arg
                .strip_prefix("{stash:")
                .and_then(|rest| rest.strip_suffix('}'))
            else {
                return Ok(arg.clone());
            };
            match stash_shas.iter().position(|stash_sha| stash_sha == sha) {
                Some(index) => Ok(format!("stash@{{{index}}}")),
                None => Err(std::io::Error::other("This stash no longer exists").into()),
            }
        })
        .collect()
}

fn needs_stash_list(steps: &[UndoStep]) -> bool {
    steps
        .iter()
        .any(|step| step.args.iter().any(|arg| arg.starts_with("{stash:")))
}

// Takes out of the working tree what applying a stash put there, and nothing else: git refuses if those changes were edited since.
fn unapply_stash(sha: &str) -> Vec<UndoStep> {
    vec![
        UndoStep {
            input_from: Some(strings(&[
                "stash",
                "show",
                "-p",
                "--binary",
                "--include-untracked",
                sha,
            ])),
            ..step(&["apply", "-R"])
        },
        // What came back staged is still in the index.
        UndoStep {
            input_from: Some(strings(&["diff", "--name-only", &format!("{sha}^1"), sha])),
            ..step(&["reset", "-q", "--pathspec-from-file=-"])
        },
    ]
}

fn store_stash(sha: &str, message: &str) -> UndoStep {
    step(&["stash", "store", "-m", message, sha])
}

/// The steps doing a journaled action again (`forward`) or reverting it.
fn journal_steps(payload: &JournalPayload, forward: bool) -> Vec<UndoStep> {
    let (forward_steps, backward_steps) = match payload {
        // Stashing again would make another stash, which the actions to redo next wouldn't know.
        JournalPayload::Stash { sha, message } => (
            [unapply_stash(sha), vec![store_stash(sha, message)]].concat(),
            vec![step(&["stash", "pop", "--index", &stash_placeholder(sha)])],
        ),
        JournalPayload::StashPop { sha, message } => (
            vec![step(&["stash", "pop", &stash_placeholder(sha)])],
            [unapply_stash(sha), vec![store_stash(sha, message)]].concat(),
        ),
        JournalPayload::StashApply { sha } => {
            (vec![step(&["stash", "apply", sha])], unapply_stash(sha))
        }
        JournalPayload::StashDrop { sha, message } => (
            vec![step(&["stash", "drop", &stash_placeholder(sha)])],
            vec![store_stash(sha, message)],
        ),
        JournalPayload::BranchCreate { name, sha } => (
            vec![step(&["branch", name, sha])],
            vec![step(&["branch", "-D", name])],
        ),
        JournalPayload::BranchDelete {
            name,
            sha,
            upstream,
        } => {
            let mut restore = vec![step(&["branch", name, sha])];
            if let Some(upstream) = upstream {
                restore.push(UndoStep {
                    optional: true,
                    ..step(&["branch", &format!("--set-upstream-to={upstream}"), name])
                });
            }
            (vec![step(&["branch", "-D", name])], restore)
        }
        JournalPayload::BranchRename { from, to } => (
            vec![step(&["branch", "-m", from, to])],
            vec![step(&["branch", "-m", to, from])],
        ),
        // Refuses to move the checked out branch, which would leave the working tree behind.
        JournalPayload::BranchMove { name, from, to } => (
            vec![step(&["branch", "-f", name, to])],
            vec![step(&["branch", "-f", name, from])],
        ),
        JournalPayload::TagDelete { name, sha } => (
            vec![step(&["tag", "-d", name])],
            vec![step(&["update-ref", &format!("refs/tags/{name}"), sha])],
        ),
        // Pushes the commit (or annotated tag) the ref pointed to: it has to still be in this repository.
        JournalPayload::RemoteDelete {
            remote,
            refname,
            sha,
        } => (
            vec![step(&["push", remote, "--delete", refname])],
            vec![step(&["push", remote, &format!("{sha}:{refname}")])],
        ),
    };
    if forward {
        forward_steps
    } else {
        backward_steps
    }
}

// Puts things back as they were before `action`.
fn restore_before(action: &ReflogAction, marker: Marker) -> Option<UndoPlan> {
    let verb = match marker {
        Marker::Undo => "Undo",
        Marker::Redo => "Redo",
    };
    let label = format!("{verb} {}", describe(action));
    let plan = |args: &[&str], fallback_args: Option<&[&str]>| UndoPlan {
        label: label.clone(),
        steps: vec![step(args)],
        fallback_steps: fallback_args.map(|args| vec![step(args)]),
        marker,
        reflog_action: Some(format!("gitgud {}: {}", marker.word(), action.subject)),
        journal: None,
    };

    if action.kind == UndoKind::Journal {
        let payload = parse_journal(&action.subject)?;
        // Our undo went backwards: reverting it is doing the action again.
        let forward = action.marker == Some(Marker::Undo);
        return Some(UndoPlan {
            label,
            steps: journal_steps(&payload, forward),
            fallback_steps: None,
            marker,
            reflog_action: None,
            journal: Some(payload),
        });
    }

    if action.kind == UndoKind::Checkout {
        let captures = CHECKOUT.captures(&action.subject)?;
        // Our undo of a checkout went the other way round.
        let target = if action.marker == Some(Marker::Undo) {
            &captures[2]
        } else {
            &captures[1]
        };
        return Some(plan(&["checkout", target], None));
    }

    let previous_sha = action.previous_sha.as_deref()?;
    if action.kind == UndoKind::RebaseInProgress {
        return None;
    }

    // --keep is --hard minus the data loss: it keeps local changes and refuses to overwrite them.
    let keep = ["reset", "--keep", previous_sha];
    let mixed = ["reset", "--mixed", previous_sha];

    // Undoing a commit hands its changes back staged. Redoing it takes them back wherever they ended up: still
    // there (--keep refuses, the files are already right), or discarded since (--keep restores them).
    Some(match action.kind {
        UndoKind::Commit if action.marker == Some(Marker::Undo) => plan(&keep, Some(&mixed)),
        UndoKind::Commit => plan(&["reset", "--soft", previous_sha], None),
        // The reflog doesn't tell --hard from --soft / --mixed resets. After the latter the files still hold what
        // the commits held, which --keep refuses to overwrite: moving HEAD and the index is then all there is to do.
        UndoKind::Reset => plan(&keep, Some(&mixed)),
        _ => plan(&keep, None),
    })
}

/// What undo reverts: the newest action not already undone.
pub fn plan_undo(reflog: &[ReflogEntry]) -> Option<UndoPlan> {
    let mut undone = 0;
    for action in to_actions(reflog) {
        if action.marker == Some(Marker::Undo) {
            undone += 1;
        } else if undone > 0 {
            undone -= 1;
        } else {
            return restore_before(&action, Marker::Undo);
        }
    }
    None
}

/// What redo reverts: the newest undo not already redone, as long as nothing else happened since.
pub fn plan_redo(reflog: &[ReflogEntry]) -> Option<UndoPlan> {
    let mut redone = 0;
    for action in to_actions(reflog) {
        match action.marker {
            Some(Marker::Redo) => redone += 1,
            None => return None,
            Some(Marker::Undo) if redone > 0 => redone -= 1,
            Some(Marker::Undo) => return restore_before(&action, Marker::Redo),
        }
    }
    None
}

fn top_stash() -> Vec<String> {
    strings(&["rev-parse", "-q", "--verify", "refs/stash"])
}

fn branch_sha(name: &str) -> Vec<String> {
    strings(&["rev-parse", "-q", "--verify", &format!("refs/heads/{name}")])
}

fn stash_subject(stash_ref: &str) -> Vec<String> {
    strings(&["log", "-g", "-1", "--format=%gs", stash_ref])
}

fn is_name(arg: Option<&&str>) -> bool {
    arg.is_some_and(|arg| !arg.is_empty() && !arg.starts_with('-'))
}

fn recorder(
    before: Vec<(&'static str, Vec<String>)>,
    after: Vec<(&'static str, Vec<String>)>,
    payload: impl Fn(&Captured, &Captured) -> Option<JournalPayload> + 'static,
) -> JournalRecorder {
    JournalRecorder {
        before,
        after,
        payload: Box::new(payload),
    }
}

// A branch moved without being checked out. When it is, HEAD moved along and the reflog already tells.
fn branch_moved(name: &str) -> JournalRecorder {
    let name = name.to_string();
    recorder(
        vec![
            ("sha", branch_sha(&name)),
            ("head", strings(&["symbolic-ref", "-q", "--short", "HEAD"])),
        ],
        vec![("sha", branch_sha(&name))],
        move |before, after| {
            let from = before.get("sha");
            let to = after.get("sha")?;
            if from == Some(to) || before.get("head") == Some(&name) {
                return None;
            }
            Some(match from {
                Some(from) => JournalPayload::BranchMove {
                    name: name.clone(),
                    from: from.clone(),
                    to: to.clone(),
                },
                None => JournalPayload::BranchCreate {
                    name: name.clone(),
                    sha: to.clone(),
                },
            })
        },
    )
}

fn stash_journal(args: &[&str]) -> Option<JournalRecorder> {
    let subcommand = args.first().copied();
    let stash_ref = args.get(1).copied().unwrap_or("stash@{0}");
    let target = || {
        vec![
            ("sha", strings(&["rev-parse", "-q", "--verify", stash_ref])),
            ("message", stash_subject(stash_ref)),
        ]
    };
    let message = |captured: &Captured| captured.get("message").cloned().unwrap_or_default();
    match subcommand {
        Some("pop") => Some(recorder(target(), vec![], move |before, _| {
            Some(JournalPayload::StashPop {
                sha: before.get("sha")?.clone(),
                message: message(before),
            })
        })),
        Some("drop") => Some(recorder(target(), vec![], move |before, _| {
            Some(JournalPayload::StashDrop {
                sha: before.get("sha")?.clone(),
                message: message(before),
            })
        })),
        Some("apply") => Some(recorder(target(), vec![], |before, _| {
            Some(JournalPayload::StashApply {
                sha: before.get("sha")?.clone(),
            })
        })),
        Some(subcommand) if subcommand != "push" && !subcommand.starts_with('-') => None,
        _ => Some(recorder(
            vec![("sha", top_stash())],
            vec![
                ("sha", top_stash()),
                ("message", stash_subject("stash@{0}")),
            ],
            // Nothing gets stashed when there are no local changes.
            move |before, after| {
                let sha = after.get("sha")?;
                (before.get("sha") != Some(sha)).then(|| JournalPayload::Stash {
                    sha: sha.clone(),
                    message: message(after),
                })
            },
        )),
    }
}

fn branch_journal(args: &[&str]) -> Option<JournalRecorder> {
    let (first, second, third) = (args.first(), args.get(1), args.get(2));
    if matches!(first, Some(&"-d" | &"-D")) && is_name(second) && third.is_none() {
        let name = second?.to_string();
        return Some(recorder(
            vec![
                ("sha", branch_sha(&name)),
                (
                    "upstream",
                    strings(&[
                        "rev-parse",
                        "-q",
                        "--abbrev-ref",
                        &format!("{name}@{{upstream}}"),
                    ]),
                ),
            ],
            vec![],
            move |before, _| {
                Some(JournalPayload::BranchDelete {
                    name: name.clone(),
                    sha: before.get("sha")?.clone(),
                    upstream: before.get("upstream").cloned(),
                })
            },
        ));
    }
    if first == Some(&"-m") && is_name(second) && is_name(third) {
        let (from, to) = (second?.to_string(), third?.to_string());
        return Some(recorder(vec![], vec![], move |_, _| {
            Some(JournalPayload::BranchRename {
                from: from.clone(),
                to: to.clone(),
            })
        }));
    }
    if is_name(first) && (second.is_none() || is_name(second)) && third.is_none() {
        let name = first?.to_string();
        return Some(recorder(
            vec![],
            vec![("sha", branch_sha(&name))],
            move |_, after| {
                Some(JournalPayload::BranchCreate {
                    name: name.clone(),
                    sha: after.get("sha")?.clone(),
                })
            },
        ));
    }
    None
}

fn tag_journal(args: &[&str]) -> Option<JournalRecorder> {
    if args.first() != Some(&"-d") || !is_name(args.get(1)) || args.get(2).is_some() {
        return None;
    }
    let name = args[1].to_string();
    Some(recorder(
        vec![(
            "sha",
            strings(&["rev-parse", "-q", "--verify", &format!("refs/tags/{name}")]),
        )],
        vec![],
        move |before, _| {
            Some(JournalPayload::TagDelete {
                name: name.clone(),
                sha: before.get("sha")?.clone(),
            })
        },
    ))
}

// `git push <remote> --delete <name>` drops a branch or a tag of the remote, whichever bears that name.
fn push_journal(args: &[&str]) -> Option<JournalRecorder> {
    let &[remote, "--delete", name] = args else {
        return None;
    };
    if !is_name(Some(&remote)) || !is_name(Some(&name)) {
        return None;
    }
    let remote = remote.to_string();
    Some(recorder(
        vec![(
            "refs",
            strings(&[
                "ls-remote",
                &remote,
                &format!("refs/heads/{name}"),
                &format!("refs/tags/{name}"),
            ]),
        )],
        vec![],
        move |before, _| {
            // "<sha>\t<ref>" lines; an annotated tag comes with a peeled "<ref>^{}" one.
            let found: Vec<(&str, &str)> = before
                .get("refs")?
                .lines()
                .filter_map(|line| line.trim().split_once('\t'))
                .filter(|(_, refname)| !refname.is_empty() && !refname.ends_with("^{}"))
                .collect();
            let [(sha, refname)] = found[..] else {
                return None;
            };
            Some(JournalPayload::RemoteDelete {
                remote: remote.clone(),
                refname: refname.to_string(),
                sha: sha.to_string(),
            })
        },
    ))
}

// `git fetch <remote> <src>:<branch>` fast-forwards a branch without checking it out.
fn fetch_journal(args: &[&str]) -> Option<JournalRecorder> {
    let (remote, refspec) = (args.first(), args.get(1)?);
    if !is_name(remote) || args.get(2).is_some() {
        return None;
    }
    let (_, branch_name) = refspec.split_once(':')?;
    (!branch_name.is_empty() && !branch_name.starts_with("refs/"))
        .then(|| branch_moved(branch_name))
}

fn update_ref_journal(args: &[&str]) -> Option<JournalRecorder> {
    let branch_name = args.first()?.strip_prefix("refs/heads/")?;
    (is_name(args.get(1)) && args.get(2).is_none()).then(|| branch_moved(branch_name))
}

/// How to journal a git command the reflog of HEAD won't show, if it is one.
pub fn journal_for(args: &[&str]) -> Option<JournalRecorder> {
    let (command, command_args) = args.split_first()?;
    match *command {
        "stash" => stash_journal(command_args),
        "branch" => branch_journal(command_args),
        "tag" => tag_journal(command_args),
        "push" => push_journal(command_args),
        "fetch" => fetch_journal(command_args),
        "update-ref" => update_ref_journal(command_args),
        _ => None,
    }
}

/// Runs git with an optional GIT_REFLOG_ACTION and stdin, failing when git does.
fn run_git(
    git: &Git,
    args: &[String],
    reflog_action: Option<&str>,
    input: Option<&[u8]>,
) -> Result<Vec<u8>> {
    let mut command = Command::new(&git.bin);
    command
        .args(args)
        .current_dir(&git.cwd)
        .env("GIT_EDITOR", NOOP_EDITOR)
        .stdin(if input.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if let Some(reflog_action) = reflog_action {
        command.env("GIT_REFLOG_ACTION", reflog_action);
    }
    let mut child = command.spawn()?;

    let output = std::thread::scope(|scope| {
        if let (Some(input), Some(mut stdin)) = (input, child.stdin.take()) {
            // Written on its own thread: git may fill stdout before reading all of stdin.
            scope.spawn(move || stdin.write_all(input));
        }
        child.wait_with_output()
    })?;

    if !output.status.success() {
        return Err(Error::Git {
            args: args.to_vec(),
            status: output.status.code(),
            stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
        });
    }
    Ok(output.stdout)
}

/// Its trimmed output, `None` when git fails or prints nothing.
fn try_git(git: &Git, args: &[String]) -> Option<String> {
    let output = run_git(git, args, None, None).ok()?;
    let text = String::from_utf8_lossy(&output).trim().to_string();
    (!text.is_empty()).then_some(text)
}

fn capture(git: &Git, wanted: &[(&'static str, Vec<String>)]) -> Captured {
    wanted
        .iter()
        .filter_map(|(key, args)| Some((*key, try_git(git, args)?)))
        .collect()
}

// Logs an entry on HEAD without moving it. Best effort: the action it tells about is already done.
fn write_marker(git: &Git, subject: &str) {
    let Some(head) = try_git(git, &strings(&["rev-parse", "-q", "--verify", "HEAD"])) else {
        return;
    };
    // `reflog write` came with git 2.51; update-ref logs nothing on a detached HEAD.
    let written = run_git(
        git,
        &strings(&["reflog", "write", "HEAD", &head, &head, subject]),
        None,
        None,
    );
    if written.is_err() {
        let _ = run_git(
            git,
            &strings(&["update-ref", "-m", subject, "HEAD", "HEAD"]),
            None,
            None,
        );
    }
}

/// Runs a git command of the user (`run` runs `args`), journaling it when the reflog of HEAD wouldn't show it.
pub fn run_journaled<T>(git: &Git, args: &[&str], run: impl FnOnce() -> Result<T>) -> Result<T> {
    let Some(recorder) = journal_for(args) else {
        return run();
    };

    let before = capture(git, &recorder.before);
    let result = run()?;
    let after = capture(git, &recorder.after);
    if let Some(payload) = (recorder.payload)(&before, &after) {
        write_marker(git, &journal_subject(&payload, None));
    }
    Ok(result)
}

fn run_steps(git: &Git, steps: &[UndoStep], reflog_action: Option<&str>) -> Result<()> {
    let stash_shas: Vec<String> = if needs_stash_list(steps) {
        let output = run_git(git, &strings(&["stash", "list", "--format=%H"]), None, None)?;
        String::from_utf8_lossy(&output)
            .lines()
            .map(|sha| sha.trim().to_string())
            .collect()
    } else {
        Vec::new()
    };

    for step in steps {
        let ran = (|| {
            let input = match &step.input_from {
                Some(input_from) => Some(run_git(git, input_from, None, None)?),
                None => None,
            };
            if input
                .as_ref()
                .is_some_and(|input| input.trim_ascii().is_empty())
            {
                return Ok(());
            }
            let args = resolve_stash_refs(&step.args, &stash_shas)?;
            run_git(git, &args, reflog_action, input.as_deref()).map(|_| ())
        })();
        if !step.optional {
            ran?;
        }
    }
    Ok(())
}

/// Runs an undo / redo plan, falling back to its fallback steps when its steps fail.
pub fn run_plan(git: &Git, plan: &UndoPlan) -> Result<()> {
    let reflog_action = plan.reflog_action.as_deref();
    if let Err(error) = run_steps(git, &plan.steps, reflog_action) {
        let Some(fallback_steps) = &plan.fallback_steps else {
            return Err(error);
        };
        run_steps(git, fallback_steps, reflog_action)?;
    }
    if let Some(journal) = &plan.journal {
        write_marker(git, &journal_subject(journal, Some(plan.marker)));
    }
    Ok(())
}

#[cfg(test)]
mod tests;
