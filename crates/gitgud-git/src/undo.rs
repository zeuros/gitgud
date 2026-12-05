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
mod tests {
    use super::*;
    use crate::status::test_repo::{TestRepo, configure, git_in, try_git_in};

    // Runs the plans against a real repository: what matters is where git ends up, not the commands picked.
    struct Fixture {
        repo: TestRepo,
    }

    impl Fixture {
        fn new() -> Self {
            Self {
                repo: TestRepo::new(),
            }
        }

        fn git(&self, args: &[&str]) -> String {
            self.repo.run(args)
        }

        fn fails(&self, args: &[&str]) -> bool {
            !try_git_in(&self.repo.path, args, &[]).status.success()
        }

        fn git_with(&self, args: &[&str], extra_env: &[(&str, &str)]) {
            let output = try_git_in(&self.repo.path, args, extra_env);
            assert!(
                output.status.success(),
                "{}",
                String::from_utf8_lossy(&output.stderr)
            );
        }

        fn write(&self, file: &str, content: &str) {
            self.repo.write(file, content);
        }

        fn commit(&self, file: &str) -> String {
            self.repo.commit(file, file, &format!("add {file}"))
        }

        fn commit_with(&self, file: &str, content: &str, message: &str) -> String {
            self.repo.commit(file, content, message)
        }

        fn head(&self) -> String {
            self.repo.head()
        }

        fn branch(&self) -> String {
            self.git(&["rev-parse", "--abbrev-ref", "HEAD"])
        }

        fn status(&self) -> String {
            self.git(&["status", "--porcelain"])
        }

        fn reflog(&self) -> Vec<ReflogEntry> {
            reflog(&self.repo.git()).unwrap()
        }

        /// A git command run by the user through the app.
        fn act(&self, args: &[&str]) -> Result<()> {
            let git = self.repo.git();
            run_journaled(&git, args, || {
                run_git(&git, &strings(args), None, None).map(|_| ())
            })
        }

        fn run(&self, plan: Option<UndoPlan>) -> String {
            let plan = plan.expect("Nothing to do");
            run_plan(&self.repo.git(), &plan).unwrap();
            plan.label
        }

        fn undo(&self) -> String {
            self.run(plan_undo(&self.reflog()))
        }

        fn redo(&self) -> String {
            self.run(plan_redo(&self.reflog()))
        }

        fn undo_label(&self) -> Option<String> {
            plan_undo(&self.reflog()).map(|plan| plan.label)
        }

        fn redo_label(&self) -> Option<String> {
            plan_redo(&self.reflog()).map(|plan| plan.label)
        }
    }

    // commit

    #[test]
    fn undo_of_a_commit_hands_the_changes_back_staged_redo_restores_the_very_same_commit() {
        let f = Fixture::new();
        let a = f.head();
        let b = f.commit("b");

        assert_eq!(f.undo(), "Undo commit: add b");
        assert_eq!(f.head(), a);
        assert_eq!(f.status(), "A  b");

        assert_eq!(f.redo(), "Redo commit: add b");
        assert_eq!(f.head(), b);
        assert_eq!(f.status(), "");
    }

    #[test]
    fn redo_restores_the_commit_even_when_its_changes_were_discarded_meanwhile() {
        let f = Fixture::new();
        let b = f.commit("b");
        f.undo();
        f.git(&["reset", "-q", "--hard"]);

        f.redo();
        assert_eq!(f.head(), b);
        assert_eq!(f.status(), "");
    }

    #[test]
    fn redo_restores_the_commit_even_when_its_changes_were_unstaged_meanwhile() {
        let f = Fixture::new();
        let b = f.commit("b");
        f.undo();
        f.git(&["restore", "--staged", "b"]);

        f.redo();
        assert_eq!(f.head(), b);
        assert_eq!(f.status(), "");
    }

    #[test]
    fn undo_of_an_amend_goes_back_to_the_commit_as_it_was() {
        let f = Fixture::new();
        let b = f.commit("b");
        f.write("b", "amended");
        f.git(&["commit", "-q", "-a", "--amend", "-m", "add b, better"]);
        let amended = f.head();

        assert_eq!(f.undo(), "Undo amend: add b, better");
        assert_eq!(f.head(), b);
        assert_eq!(f.status(), "M  b");

        f.redo();
        assert_eq!(f.head(), amended);
        assert_eq!(f.status(), "");
    }

    #[test]
    fn cannot_undo_the_first_commit_of_a_repository() {
        let f = Fixture::new();
        assert_eq!(plan_undo(&f.reflog()), None);
    }

    // history walking

    #[test]
    fn successive_undos_walk_back_in_history_instead_of_toggling_the_last_one() {
        let f = Fixture::new();
        let a = f.head();
        let b = f.commit("b");
        let c = f.commit("c");
        let d = f.commit("d");

        f.undo();
        assert_eq!(f.head(), c);
        assert_eq!(f.undo_label().as_deref(), Some("Undo commit: add c"));
        f.git(&["reset", "-q", "--hard"]); // drops the changes handed back, so they don't pile up
        f.undo();
        assert_eq!(f.head(), b);
        f.git(&["reset", "-q", "--hard"]);
        f.undo();
        assert_eq!(f.head(), a);
        assert_eq!(f.undo_label(), None);

        assert_eq!(f.redo_label().as_deref(), Some("Redo commit: add b"));
        f.redo();
        assert_eq!(f.head(), b);
        f.redo();
        assert_eq!(f.head(), c);
        f.redo();
        assert_eq!(f.head(), d);
        assert_eq!(f.redo_label(), None);
        assert_eq!(f.undo_label().as_deref(), Some("Undo commit: add d"));
    }

    #[test]
    fn a_redo_can_be_undone_and_that_undo_redone() {
        let f = Fixture::new();
        let a = f.head();
        let b = f.commit("b");

        f.undo();
        f.redo();
        assert_eq!(f.undo(), "Undo commit: add b");
        assert_eq!(f.head(), a);
        assert_eq!(f.redo(), "Redo commit: add b");
        assert_eq!(f.head(), b);
        assert_eq!(f.redo_label(), None);
    }

    #[test]
    fn undo_after_undo_and_redo_still_reaches_older_actions() {
        let f = Fixture::new();
        let a = f.head();
        f.commit("b");
        f.commit("c");

        f.undo();
        f.redo();
        f.undo();
        f.git(&["reset", "-q", "--hard"]);
        assert_eq!(f.undo(), "Undo commit: add b");
        assert_eq!(f.head(), a);
    }

    #[test]
    fn a_new_action_after_an_undo_drops_the_redo_and_becomes_the_next_thing_to_undo() {
        let f = Fixture::new();
        let a = f.head();
        f.commit("b");
        f.undo();
        f.git(&["reset", "-q", "--hard"]);
        let c = f.commit("c");

        assert_eq!(f.redo_label(), None);
        assert_eq!(f.undo_label().as_deref(), Some("Undo commit: add c"));
        f.undo();
        assert_eq!(f.head(), a);
        // The undone commit b is not offered again.
        assert_eq!(f.undo_label(), None);
        f.redo();
        assert_eq!(f.head(), c);
    }

    #[test]
    fn ignores_actions_that_leave_head_in_place() {
        let f = Fixture::new();
        let a = f.head();
        f.commit("b");
        f.write("b", "wip");
        f.git(&["stash", "-q"]);
        f.write("c", "c");
        f.git(&["add", "c"]);
        f.git(&["reset", "-q"]);

        assert_eq!(f.undo(), "Undo commit: add b");
        assert_eq!(f.head(), a);
    }

    // checkout

    #[test]
    fn undo_of_a_checkout_goes_back_to_the_previous_branch_redo_returns() {
        let f = Fixture::new();
        f.git(&["branch", "feature"]);
        f.git(&["checkout", "-q", "feature"]);

        assert_eq!(f.undo(), "Undo checkout of feature");
        assert_eq!(f.branch(), "main");
        assert_eq!(f.redo(), "Redo checkout of feature");
        assert_eq!(f.branch(), "feature");
        assert_eq!(f.undo(), "Undo checkout of feature");
        assert_eq!(f.branch(), "main");
    }

    #[test]
    fn handles_branches_created_on_checkout_and_names_with_slashes() {
        let f = Fixture::new();
        f.git(&["checkout", "-q", "-b", "feat/bonfire"]);
        f.undo();
        assert_eq!(f.branch(), "main");
        f.redo();
        assert_eq!(f.branch(), "feat/bonfire");
    }

    #[test]
    fn undo_of_a_detached_checkout_returns_to_the_branch_redo_detaches_again() {
        let f = Fixture::new();
        let a = f.head();
        f.commit("b");
        f.git(&["checkout", "-q", &a]);

        f.undo();
        assert_eq!(f.branch(), "main");
        f.redo();
        assert_eq!(f.branch(), "HEAD");
        assert_eq!(f.head(), a);
    }

    #[test]
    fn undo_from_a_branch_back_to_a_detached_head() {
        let f = Fixture::new();
        let a = f.head();
        f.commit("b");
        f.git(&["checkout", "-q", "--detach", &a]);
        f.git(&["checkout", "-q", "main"]);

        f.undo();
        assert_eq!(f.branch(), "HEAD");
        assert_eq!(f.head(), a);
    }

    #[test]
    fn checkouts_mix_with_commits() {
        let f = Fixture::new();
        f.git(&["checkout", "-q", "-b", "feature"]);
        let b = f.commit("b");

        f.undo();
        f.git(&["reset", "-q", "--hard"]);
        f.undo();
        assert_eq!(f.branch(), "main");
        f.redo();
        assert_eq!(f.branch(), "feature");
        f.redo();
        assert_eq!(f.head(), b);
    }

    // merge

    fn feature_with(f: &Fixture, file: &str) -> String {
        f.git(&["checkout", "-q", "-b", "feature"]);
        let tip = f.commit(file);
        f.git(&["checkout", "-q", "main"]);
        tip
    }

    #[test]
    fn undo_of_a_fast_forward() {
        let f = Fixture::new();
        let a = f.head();
        let tip = feature_with(&f, "f");
        f.git(&["merge", "-q", "feature"]);

        assert_eq!(f.undo(), "Undo merge feature");
        assert_eq!(f.head(), a);
        assert_eq!(f.status(), "");
        assert_eq!(f.branch(), "main");
        f.redo();
        assert_eq!(f.head(), tip);
    }

    #[test]
    fn undo_of_a_merge_commit() {
        let f = Fixture::new();
        feature_with(&f, "f");
        let b = f.commit("b");
        f.git(&["merge", "-q", "--no-edit", "feature"]);
        let merged = f.head();

        f.undo();
        assert_eq!(f.head(), b);
        assert_eq!(f.status(), "");
        f.redo();
        assert_eq!(f.head(), merged);
        assert_eq!(f.status(), "");
    }

    #[test]
    fn undo_of_a_merge_concluded_after_conflicts() {
        let f = Fixture::new();
        f.git(&["checkout", "-q", "-b", "feature"]);
        f.commit_with("a", "theirs", "theirs");
        f.git(&["checkout", "-q", "main"]);
        let ours = f.commit_with("a", "ours", "ours");
        assert!(f.fails(&["merge", "feature"]));
        f.write("a", "resolved");
        f.git(&["add", "a"]);
        f.git(&["commit", "-q", "--no-edit"]);

        assert!(f.undo().starts_with("Undo merge: "));
        assert_eq!(f.head(), ours);
        assert_eq!(f.status(), "");
    }

    #[test]
    fn undo_of_a_merge_keeps_unrelated_local_changes() {
        let f = Fixture::new();
        let a = f.head();
        feature_with(&f, "f");
        f.git(&["merge", "-q", "feature"]);
        f.write("a", "work in progress");

        f.undo();
        assert_eq!(f.head(), a);
        assert_eq!(f.status(), " M a");
    }

    // cherry-pick and revert

    #[test]
    fn undo_of_a_cherry_pick_removes_the_commit() {
        let f = Fixture::new();
        let a = f.head();
        let picked_sha = feature_with(&f, "f");
        f.git(&["cherry-pick", &picked_sha]);
        let picked = f.head();

        assert_eq!(f.undo(), "Undo cherry-pick: add f");
        assert_eq!(f.head(), a);
        assert_eq!(f.status(), "");
        f.redo();
        assert_eq!(f.head(), picked);
    }

    #[test]
    fn undo_of_a_revert() {
        let f = Fixture::new();
        let b = f.commit("b");
        f.git(&["revert", "--no-edit", &b]);
        let reverted = f.head();

        assert_eq!(f.undo(), "Undo revert: \"add b\"");
        assert_eq!(f.head(), b);
        assert_eq!(f.status(), "");
        f.redo();
        assert_eq!(f.head(), reverted);
    }

    // reset

    #[test]
    fn undo_of_a_hard_reset_brings_the_commits_back() {
        let f = Fixture::new();
        let a = f.head();
        f.commit("b");
        let c = f.commit("c");
        f.git(&["reset", "-q", "--hard", &a]);

        assert_eq!(f.undo(), format!("Undo reset to {a}"));
        assert_eq!(f.head(), c);
        assert_eq!(f.status(), "");
        f.redo();
        assert_eq!(f.head(), a);
        assert_eq!(f.status(), "");
    }

    #[test]
    fn undo_of_a_soft_or_mixed_reset_leaves_a_clean_working_tree() {
        for mode in ["--soft", "--mixed"] {
            let f = Fixture::new();
            f.commit("b");
            f.write("a", "edited");
            f.git(&["add", "a"]);
            let c = f.commit("c"); // edits a file and adds one, both left behind by the reset
            f.git(&["reset", "-q", mode, "HEAD~1"]);

            f.undo();
            assert_eq!(f.head(), c, "{mode}");
            assert_eq!(f.status(), "", "{mode}");
        }
    }

    #[test]
    fn undo_of_a_reset_keeps_unrelated_local_changes() {
        let f = Fixture::new();
        let b = f.commit("b");
        f.commit("c");
        f.write("a", "work in progress");
        f.git(&["reset", "-q", "--keep", &b]);

        f.undo();
        assert_eq!(f.status(), " M a");
    }

    // rebase

    fn diverge(f: &Fixture) -> String {
        f.git(&["checkout", "-q", "-b", "feature"]);
        f.commit("f1");
        let tip = f.commit("f2");
        f.git(&["checkout", "-q", "main"]);
        f.commit("m");
        f.git(&["checkout", "-q", "feature"]);
        tip
    }

    #[test]
    fn undo_of_a_rebase_puts_the_branch_back_as_a_whole() {
        let f = Fixture::new();
        let tip = diverge(&f);
        f.git(&["rebase", "-q", "main"]);
        let rebased = f.head();

        assert_eq!(f.undo(), "Undo rebase");
        assert_eq!(f.head(), tip);
        assert_eq!(f.branch(), "feature");
        assert_eq!(f.status(), "");

        assert_eq!(f.redo(), "Redo rebase");
        assert_eq!(f.head(), rebased);
        assert_eq!(f.branch(), "feature");
    }

    #[test]
    fn undo_steps_over_a_rebase_to_reach_the_action_before_it() {
        let f = Fixture::new();
        diverge(&f);
        f.git(&["rebase", "-q", "main"]);
        f.undo();
        // Next in line is the checkout of feature that preceded the rebase.
        assert_eq!(f.undo(), "Undo checkout of feature");
        assert_eq!(f.branch(), "main");
    }

    #[cfg(unix)]
    #[test]
    fn undo_of_an_interactive_rebase_squash() {
        let f = Fixture::new();
        let b = f.commit("b");
        f.commit("c");
        let d = f.commit("d");
        f.git_with(
            &["rebase", "-q", "-i", &b],
            &[(
                "GIT_SEQUENCE_EDITOR",
                "perl -i -pe 's/^pick/fixup/ if $. == 2'",
            )],
        );
        assert_eq!(f.git(&["rev-list", "--count", &format!("{b}..HEAD")]), "1");

        f.undo();
        assert_eq!(f.head(), d);
        assert_eq!(f.status(), "");
    }

    fn conflicting_rebase(f: &Fixture) {
        f.git(&["checkout", "-q", "-b", "feature"]);
        f.commit_with("a", "theirs", "theirs");
        f.git(&["checkout", "-q", "main"]);
        f.commit_with("a", "ours", "ours");
        assert!(f.fails(&["rebase", "feature"]));
    }

    #[test]
    fn skips_an_aborted_rebase() {
        let f = Fixture::new();
        conflicting_rebase(&f);
        f.git(&["rebase", "--abort"]);

        assert_eq!(f.undo_label().as_deref(), Some("Undo commit: ours"));
    }

    #[test]
    fn offers_nothing_while_a_rebase_is_in_progress() {
        let f = Fixture::new();
        conflicting_rebase(&f);

        assert_eq!(plan_undo(&f.reflog()), None);
        assert_eq!(plan_redo(&f.reflog()), None);
        f.git(&["rebase", "--abort"]);
    }

    // pull

    /// Makes the repo a clone of an upstream that then gets one more commit; returns that commit.
    fn clone_with_upstream_ahead(f: &Fixture) -> String {
        let root = f.repo.root.path();
        let upstream = root.join("upstream");
        git_in(root, &["clone", "-q", "repo", "upstream"]);
        std::fs::remove_dir_all(&f.repo.path).unwrap();
        git_in(root, &["clone", "-q", "upstream", "repo"]);
        configure(&f.repo.path);
        configure(&upstream);
        std::fs::write(upstream.join("u"), "u").unwrap();
        git_in(&upstream, &["add", "u"]);
        git_in(&upstream, &["commit", "-q", "-m", "add u"]);
        git_in(&upstream, &["rev-parse", "HEAD"])
    }

    #[test]
    fn undo_of_a_fast_forward_pull() {
        let f = Fixture::new();
        let upstream_tip = clone_with_upstream_ahead(&f);
        let before = f.head();
        f.git(&["pull", "-q", "--ff-only"]);

        assert_eq!(f.undo(), "Undo pull");
        assert_eq!(f.head(), before);
        assert_eq!(f.status(), "");
        f.redo();
        assert_eq!(f.head(), upstream_tip);
    }

    #[test]
    fn undo_of_a_pull_rebase() {
        let f = Fixture::new();
        clone_with_upstream_ahead(&f);
        let local = f.commit("l");
        f.git(&["pull", "-q", "--rebase"]);
        assert_ne!(f.head(), local);

        f.undo();
        assert_eq!(f.head(), local);
        assert_eq!(f.branch(), "main");
        assert_eq!(f.status(), "");
    }

    #[test]
    fn cannot_undo_the_clone_itself() {
        let f = Fixture::new();
        clone_with_upstream_ahead(&f);
        assert_eq!(plan_undo(&f.reflog()), None);
    }

    // commit drop

    #[cfg(unix)]
    #[test]
    fn undo_of_a_commit_dropped_through_an_interactive_rebase() {
        let f = Fixture::new();
        let a = f.head();
        f.commit("b");
        let c = f.commit("c");
        f.git_with(
            &["rebase", "-q", "-i", "--empty=drop", &a],
            &[("GIT_SEQUENCE_EDITOR", "perl -i -ne 'print if $. != 1'")],
        );
        assert_eq!(f.git(&["log", "--format=%s"]), "add c\nadd a");

        assert_eq!(f.undo(), "Undo rebase");
        assert_eq!(f.head(), c);
        f.redo();
        assert_eq!(f.git(&["log", "--format=%s"]), "add c\nadd a");
    }

    #[test]
    fn undo_of_the_tip_commit_dropped_through_a_hard_reset() {
        let f = Fixture::new();
        let b = f.commit("b");
        f.git(&["reset", "-q", "--hard", "HEAD~1"]);

        f.undo();
        assert_eq!(f.head(), b);
        assert_eq!(f.status(), "");
    }

    // stash

    const DIRTY: &str = " M a\nA  staged\n?? untracked";

    fn stashes(f: &Fixture) -> String {
        f.git(&["stash", "list", "--format=%H %gs"])
    }

    /// A modified file, a staged new one and an untracked one.
    fn dirty(f: &Fixture) {
        f.write("a", "edited");
        f.write("staged", "staged");
        f.git(&["add", "staged"]);
        f.write("untracked", "untracked");
    }

    #[test]
    fn undo_of_a_stash_gives_the_changes_back_as_they_were_redo_stashes_them_again() {
        let f = Fixture::new();
        dirty(&f);
        f.act(&["stash", "-u"]).unwrap();
        let stashed = stashes(&f);
        assert_eq!(f.status(), "");

        assert_eq!(f.undo(), "Undo stash");
        assert_eq!(f.status(), DIRTY);
        assert_eq!(stashes(&f), "");

        assert_eq!(f.redo(), "Redo stash");
        assert_eq!(f.status(), "");
        // The very same stash: the actions to redo next may refer to it.
        assert_eq!(stashes(&f), stashed);

        f.undo();
        assert_eq!(f.status(), DIRTY);
        assert_eq!(stashes(&f), "");
    }

    #[test]
    fn a_stash_with_nothing_to_stash_is_not_an_action() {
        let f = Fixture::new();
        f.commit("b");
        f.act(&["stash", "-u"]).unwrap();
        assert_eq!(f.undo_label().as_deref(), Some("Undo commit: add b"));
    }

    #[test]
    fn undoes_stashes_one_after_the_other() {
        let f = Fixture::new();
        f.commit("b");
        f.write("a", "edited");
        f.act(&["stash"]).unwrap();
        f.write("b", "edited");
        f.act(&["stash"]).unwrap();

        f.undo();
        assert_eq!(f.status(), " M b");
        f.undo();
        assert_eq!(f.status(), " M a\n M b");
        assert_eq!(stashes(&f), "");
    }

    #[test]
    fn undo_of_a_pop_puts_the_stash_back_and_cleans_the_working_tree() {
        let f = Fixture::new();
        dirty(&f);
        f.act(&["stash", "-u"]).unwrap();
        let stashed = stashes(&f);
        f.act(&["stash", "pop"]).unwrap();
        assert_eq!(stashes(&f), "");

        assert!(f.undo().starts_with("Undo pop of stash \"WIP on main: "));
        assert_eq!(f.status(), "");
        assert_eq!(stashes(&f), stashed);

        f.redo();
        assert_eq!(stashes(&f), "");
        assert_eq!(f.status(), DIRTY);
    }

    #[test]
    fn undo_of_a_pop_leaves_alone_the_changes_made_elsewhere_since() {
        let f = Fixture::new();
        f.commit("other");
        f.write("a", "edited");
        f.act(&["stash"]).unwrap();
        f.act(&["stash", "pop"]).unwrap();
        f.write("other", "work in progress");

        f.undo();
        assert_eq!(f.status(), " M other");
    }

    #[test]
    fn undo_of_a_pop_keeps_what_was_staged_elsewhere() {
        let f = Fixture::new();
        f.commit("other");
        f.write("untracked", "untracked");
        f.act(&["stash", "-u"]).unwrap(); // a stash of untracked files only
        f.write("other", "staged");
        f.git(&["add", "other"]);
        f.act(&["stash", "pop"]).unwrap();

        f.undo();
        assert_eq!(f.status(), "M  other");
    }

    #[test]
    fn undo_of_an_apply_cleans_the_working_tree_and_keeps_the_stash() {
        let f = Fixture::new();
        f.write("a", "edited");
        f.write("untracked", "untracked");
        f.act(&["stash", "-u"]).unwrap();
        let stashed = stashes(&f);
        f.act(&["stash", "apply", "stash@{0}"]).unwrap();

        assert_eq!(f.undo(), "Undo stash apply");
        assert_eq!(f.status(), "");
        assert_eq!(stashes(&f), stashed);

        f.redo();
        assert_eq!(f.status(), " M a\n?? untracked");
        assert_eq!(stashes(&f), stashed);
    }

    #[test]
    fn undo_of_a_drop_brings_the_stash_back_even_from_the_middle_of_the_list() {
        let f = Fixture::new();
        f.write("a", "first");
        f.act(&["stash"]).unwrap();
        let first = f.git(&["rev-parse", "stash@{0}"]);
        f.write("a", "second");
        f.act(&["stash"]).unwrap();
        f.act(&["stash", "drop", "stash@{1}"]).unwrap();
        assert!(!stashes(&f).contains(&first));

        assert!(f.undo().starts_with("Undo drop of stash \"WIP on main: "));
        assert!(stashes(&f).contains(&format!("{first} WIP on main")));
        assert_eq!(stashes(&f).lines().count(), 2);

        f.redo();
        assert!(!stashes(&f).contains(&first));
        assert_eq!(stashes(&f).lines().count(), 1);
    }

    #[test]
    fn stashes_interleave_with_commits_in_the_order_things_happened() {
        let f = Fixture::new();
        let a = f.head();
        f.write("a", "edited");
        f.act(&["stash"]).unwrap();
        let b = f.commit("b");
        f.act(&["stash", "pop"]).unwrap();

        assert!(f.undo().starts_with("Undo pop"));
        assert_eq!(f.undo(), "Undo commit: add b");
        f.git(&["reset", "-q", "--hard"]);
        assert_eq!(f.head(), a);
        assert_eq!(f.undo(), "Undo stash");
        assert_eq!(f.status(), " M a");

        f.redo();
        f.redo();
        assert_eq!(f.head(), b);
        f.redo();
        assert_eq!(f.status(), " M a");
        assert_eq!(f.redo_label(), None);
    }

    // branches

    fn branches(f: &Fixture) -> String {
        f.git(&[
            "for-each-ref",
            "--format=%(refname:short) %(objectname)",
            "refs/heads",
        ])
    }

    #[test]
    fn undo_of_a_branch_creation() {
        let f = Fixture::new();
        let before = branches(&f);
        f.act(&["branch", "feature", &f.head()]).unwrap();
        let after = branches(&f);

        assert_eq!(f.undo(), "Undo creation of branch feature");
        assert_eq!(branches(&f), before);
        f.redo();
        assert_eq!(branches(&f), after);
    }

    #[test]
    fn undo_of_a_branch_deletion_restores_it_where_it_was_upstream_included() {
        let f = Fixture::new();
        let a = f.head();
        f.commit("b");
        f.git(&["branch", "feature", &a]);
        f.git(&["branch", "--set-upstream-to=main", "feature"]);
        let before = branches(&f);
        f.act(&["branch", "-D", "feature"]).unwrap();
        assert!(!branches(&f).contains("feature"));

        assert_eq!(f.undo(), "Undo deletion of branch feature");
        assert_eq!(branches(&f), before);
        assert_eq!(
            f.git(&["rev-parse", "--abbrev-ref", "feature@{upstream}"]),
            "main"
        );

        f.redo();
        assert!(!branches(&f).contains("feature"));
    }

    #[test]
    fn undo_of_a_branch_rename_of_the_current_branch_too() {
        let f = Fixture::new();
        f.git(&["branch", "feature"]);
        f.act(&["branch", "-m", "feature", "feat/renamed"]).unwrap();
        f.act(&["branch", "-m", "main", "trunk"]).unwrap();
        assert_eq!(f.branch(), "trunk");

        assert_eq!(f.undo(), "Undo rename of main to trunk");
        assert_eq!(f.branch(), "main");
        assert_eq!(f.undo(), "Undo rename of feature to feat/renamed");
        assert!(branches(&f).contains("feature "));

        f.redo();
        f.redo();
        assert_eq!(f.branch(), "trunk");
        assert!(branches(&f).contains("feat/renamed "));
    }

    #[test]
    fn undo_of_a_branch_moved_without_being_checked_out() {
        let f = Fixture::new();
        let a = f.head();
        f.git(&["branch", "feature"]);
        let b = f.commit("b");
        f.act(&["update-ref", "refs/heads/feature", &b]).unwrap();

        assert_eq!(f.undo(), "Undo move of branch feature");
        assert_eq!(f.git(&["rev-parse", "feature"]), a);
        assert_eq!(f.head(), b);
        f.redo();
        assert_eq!(f.git(&["rev-parse", "feature"]), b);
    }

    #[test]
    fn undo_of_a_fast_forward_of_a_branch_that_is_not_checked_out() {
        let f = Fixture::new();
        let a = f.head();
        f.git(&["branch", "feature"]);
        let b = f.commit("b");
        f.act(&["fetch", ".", "main:feature"]).unwrap();
        assert_eq!(f.git(&["rev-parse", "feature"]), b);

        assert_eq!(f.undo(), "Undo move of branch feature");
        assert_eq!(f.git(&["rev-parse", "feature"]), a);
        f.redo();
        assert_eq!(f.git(&["rev-parse", "feature"]), b);
    }

    // tags

    #[test]
    fn undo_of_a_tag_deletion() {
        let f = Fixture::new();
        f.git(&["tag", "v1"]);
        f.act(&["tag", "-d", "v1"]).unwrap();
        assert_eq!(f.git(&["tag"]), "");

        assert_eq!(f.undo(), "Undo deletion of tag v1");
        assert_eq!(f.git(&["rev-parse", "v1"]), f.head());
        f.redo();
        assert_eq!(f.git(&["tag"]), "");
    }

    #[test]
    fn undo_of_an_annotated_tag_deletion_keeps_its_message() {
        let f = Fixture::new();
        f.git(&["tag", "-a", "v1", "-m", "first release"]);
        let tag_object = f.git(&["rev-parse", "v1"]);
        f.act(&["tag", "-d", "v1"]).unwrap();

        f.undo();
        assert_eq!(f.git(&["rev-parse", "v1"]), tag_object);
        assert_eq!(
            f.git(&["tag", "-l", "--format=%(contents:subject)", "v1"]),
            "first release"
        );
    }

    // remote

    fn with_origin() -> Fixture {
        let f = Fixture::new();
        let root = f.repo.root.path();
        git_in(root, &["init", "-q", "--bare", "origin.git"]);
        let origin_path = root.join("origin.git");
        f.git(&["remote", "add", "origin", origin_path.to_str().unwrap()]);
        f.git(&["push", "-q", "origin", "main"]);
        f
    }

    fn remote_refs(f: &Fixture) -> String {
        f.git(&["ls-remote", "origin"])
    }

    #[test]
    fn undo_of_a_remote_branch_deletion_pushes_it_back_where_it_was() {
        let f = with_origin();
        let tip = feature_with(&f, "f");
        f.git(&["push", "-q", "origin", "feature"]);
        let before = remote_refs(&f);
        f.act(&["push", "origin", "--delete", "feature"]).unwrap();
        assert!(!remote_refs(&f).contains("feature"));

        assert_eq!(f.undo(), "Undo deletion of origin/feature");
        assert_eq!(remote_refs(&f), before);
        assert_eq!(f.git(&["rev-parse", "origin/feature"]), tip);

        assert_eq!(f.redo(), "Redo deletion of origin/feature");
        assert!(!remote_refs(&f).contains("feature"));
    }

    #[test]
    fn undo_of_a_remote_branch_deletion_works_once_the_local_branch_is_gone_too() {
        let f = with_origin();
        feature_with(&f, "f");
        f.git(&["push", "-q", "origin", "feature"]);
        let before = remote_refs(&f);
        f.act(&["push", "origin", "--delete", "feature"]).unwrap();
        f.act(&["branch", "-D", "feature"]).unwrap();

        f.undo();
        f.undo();
        assert_eq!(remote_refs(&f), before);
    }

    #[test]
    fn undo_of_the_deletion_of_a_remote_tag() {
        let tags: [&[&str]; 2] = [&["tag", "v1"], &["tag", "-a", "v1", "-m", "first release"]];
        for tag in tags {
            let f = with_origin();
            f.git(tag);
            f.git(&["push", "-q", "origin", "v1"]);
            let before = remote_refs(&f);
            f.act(&["push", "origin", "--delete", "v1"]).unwrap();
            assert!(!remote_refs(&f).contains("v1"));

            assert_eq!(f.undo(), "Undo deletion of tag v1 on origin");
            assert_eq!(remote_refs(&f), before);

            f.redo();
            assert!(!remote_refs(&f).contains("v1"));
        }
    }

    #[test]
    fn does_not_journal_a_deletion_the_remote_refused() {
        let f = with_origin();
        assert!(f.act(&["push", "origin", "--delete", "nope"]).is_err());
        assert_eq!(f.undo_label(), None);
    }

    // journal

    #[test]
    fn journals_on_a_detached_head() {
        let f = Fixture::new();
        f.git(&["checkout", "-q", "--detach"]);
        f.act(&["branch", "feature"]).unwrap();

        assert_eq!(f.undo(), "Undo creation of branch feature");
        assert_eq!(f.git(&["branch", "--list", "feature"]), "");
    }

    /// A git that doesn't know `reflog write`.
    #[cfg(unix)]
    fn old_git(f: &Fixture) -> Git {
        use std::os::unix::fs::PermissionsExt;
        let script = f.repo.root.path().join("old-git");
        std::fs::write(
            &script,
            "#!/bin/sh\nif [ \"$1\" = reflog ]; then echo 'unknown subcommand' >&2; exit 1; fi\nexec git \"$@\"\n",
        )
        .unwrap();
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
        Git {
            cwd: f.repo.path.clone(),
            bin: script.to_string_lossy().into_owned(),
        }
    }

    #[cfg(unix)]
    #[test]
    fn journals_with_a_git_too_old_for_reflog_write() {
        let f = Fixture::new();
        let old = old_git(&f);
        f.git(&["tag", "v1"]);
        run_journaled(&old, &["tag", "-d", "v1"], || old.run(&["tag", "-d", "v1"])).unwrap();

        let plan = plan_undo(&f.reflog()).unwrap();
        assert_eq!(plan.label, "Undo deletion of tag v1");
        run_plan(&old, &plan).unwrap();
        assert_eq!(f.git(&["tag"]), "v1");
        assert_eq!(f.redo_label().as_deref(), Some("Redo deletion of tag v1"));
    }

    #[test]
    fn leaves_alone_commands_the_reflog_already_tells_about_and_read_only_ones() {
        let commands: [&[&str]; 8] = [
            &["commit", "-m", "x"],
            &["checkout", "main"],
            &["branch"],
            &["branch", "-d", "-r", "origin/x"],
            &["stash", "list"],
            &["tag", "v1"],
            &["fetch", "--prune"],
            &["push", "origin", "a:b"],
        ];
        for args in commands {
            assert!(journal_for(args).is_none(), "{}", args.join(" "));
        }
    }

    // reflog parsing

    #[test]
    fn keeps_tabs_of_the_subject() {
        assert_eq!(
            parse_reflog("abc\tcommit: a\tb\ndef\tcommit (initial): x\n"),
            vec![
                ReflogEntry {
                    sha: "abc".into(),
                    subject: "commit: a\tb".into()
                },
                ReflogEntry {
                    sha: "def".into(),
                    subject: "commit (initial): x".into()
                },
            ]
        );
    }

    #[test]
    fn reads_back_the_action_behind_our_own_entries() {
        let entry = |sha: &str, subject: &str| ReflogEntry {
            sha: sha.into(),
            subject: subject.into(),
        };
        let actions = to_actions(&[
            entry("b", "gitgud redo: checkout: moving from main to feature"),
            entry("a", "gitgud undo: checkout: moving from main to feature"),
            entry("b", "gitgud redo: commit: tidy: updating HEAD"),
            entry("a", "gitgud undo: commit: tidy: moving to a"),
            entry("b", "commit: tidy"),
            entry("a", "commit (initial): start"),
        ]);
        let summary: Vec<_> = actions
            .iter()
            .map(|action| {
                (
                    action.kind,
                    action.marker,
                    action.subject.as_str(),
                    action.previous_sha.as_deref(),
                )
            })
            .collect();
        assert_eq!(
            summary,
            [
                (
                    UndoKind::Checkout,
                    Some(Marker::Redo),
                    "checkout: moving from main to feature",
                    Some("a")
                ),
                (
                    UndoKind::Checkout,
                    Some(Marker::Undo),
                    "checkout: moving from main to feature",
                    Some("b")
                ),
                (
                    UndoKind::Commit,
                    Some(Marker::Redo),
                    "commit: tidy",
                    Some("a")
                ),
                (
                    UndoKind::Commit,
                    Some(Marker::Undo),
                    "commit: tidy",
                    Some("b")
                ),
                (UndoKind::Commit, None, "commit: tidy", Some("a")),
                (UndoKind::Commit, None, "commit (initial): start", None),
            ]
        );
    }

    #[test]
    fn journal_subjects_keep_the_2x_json() {
        let payload = JournalPayload::RemoteDelete {
            remote: "origin".into(),
            refname: "refs/tags/v1".into(),
            sha: "abc".into(),
        };
        assert_eq!(
            journal_subject(&payload, Some(Marker::Undo)),
            r#"gitgud undo: did: {"t":"remote-delete","remote":"origin","ref":"refs/tags/v1","sha":"abc"}"#
        );
        assert_eq!(
            parse_journal(r#"did: {"t":"stash","sha":"abc","msg":"WIP on main"}"#),
            Some(JournalPayload::Stash {
                sha: "abc".into(),
                message: "WIP on main".into()
            })
        );
    }
}
