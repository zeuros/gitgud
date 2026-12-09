//! What to record around a git command that doesn't move HEAD, to revert it later.

use super::*;

pub(super) fn top_stash() -> Vec<String> {
    strings(&["rev-parse", "-q", "--verify", "refs/stash"])
}

pub(super) fn branch_sha(name: &str) -> Vec<String> {
    strings(&["rev-parse", "-q", "--verify", &format!("refs/heads/{name}")])
}

pub(super) fn stash_subject(stash_ref: &str) -> Vec<String> {
    strings(&["log", "-g", "-1", "--format=%gs", stash_ref])
}

pub(super) fn is_name(arg: Option<&&str>) -> bool {
    arg.is_some_and(|arg| !arg.is_empty() && !arg.starts_with('-'))
}

pub(super) fn recorder(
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
pub(super) fn branch_moved(name: &str) -> JournalRecorder {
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

pub(super) fn stash_journal(args: &[&str]) -> Option<JournalRecorder> {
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

pub(super) fn branch_journal(args: &[&str]) -> Option<JournalRecorder> {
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

pub(super) fn tag_journal(args: &[&str]) -> Option<JournalRecorder> {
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
pub(super) fn push_journal(args: &[&str]) -> Option<JournalRecorder> {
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
pub(super) fn fetch_journal(args: &[&str]) -> Option<JournalRecorder> {
    let (remote, refspec) = (args.first(), args.get(1)?);
    if !is_name(remote) || args.get(2).is_some() {
        return None;
    }
    let (_, branch_name) = refspec.split_once(':')?;
    (!branch_name.is_empty() && !branch_name.starts_with("refs/"))
        .then(|| branch_moved(branch_name))
}

pub(super) fn update_ref_journal(args: &[&str]) -> Option<JournalRecorder> {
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
