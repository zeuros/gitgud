//! Reads commits from `git log` and walks the loaded log.

use std::collections::{HashMap, HashSet, VecDeque};

use crate::commit::{Commit, CommitIdentity, parse_unfolded_trailers, short};
use crate::{Git, Result};

/// One commit's fields, separated by NUL: sha, short sha, summary, body, refs, source,
/// author, committer, parents, trailers. Dates must be raw (`--date=raw`).
pub const LOG_FORMAT: &str = "--format=%H%x00%h%x00%s%x00%b%x00%D%x00%S%x00%an <%ae> %ad%x00%cn <%ce> %cd%x00%P%x00%(trailers:unfold,only)";
const LOG_FIELD_COUNT: usize = 10;

/// What `read_commits` appends to a command listing commits.
pub const LOG_FORMAT_ARGS: [&str; 6] = [
    "--date=raw",
    "-z",
    LOG_FORMAT,
    "--no-show-signature",
    "--no-color",
    "--",
];

/// Commits of `revision_range` (or every ref given in `extra_args`) and HEAD, newest first.
pub fn log(
    git: &Git,
    revision_range: Option<&str>,
    max_count: Option<usize>,
    skip: Option<usize>,
    extra_args: &[&str],
) -> Result<Vec<Commit>> {
    let max_count_arg = max_count.map(|count| format!("--max-count={count}"));
    let skip_arg = skip.map(|count| format!("--skip={count}"));
    let mut args = vec!["log"];
    args.extend(revision_range);
    args.extend(max_count_arg.as_deref());
    args.extend(skip_arg.as_deref());
    args.extend(extra_args);
    args.push("HEAD");
    read_commits(git, &args)
}

/// Runs a git command listing commits (`log`, `stash list`…) and parses them.
pub fn read_commits(git: &Git, args: &[&str]) -> Result<Vec<Commit>> {
    let mut all_args = args.to_vec();
    all_args.extend(LOG_FORMAT_ARGS);
    Ok(parse_log(&git.run(&all_args)?))
}

/// Parses `git log -z` in `LOG_FORMAT`, skipping commits whose identity doesn't parse.
pub fn parse_log(output: &str) -> Vec<Commit> {
    let mut fields: Vec<&str> = output.split('\0').collect();
    // -z ends the last record with a NUL; empty fields in between are kept.
    if fields.last() == Some(&"") {
        fields.pop();
    }
    fields
        .chunks_exact(LOG_FIELD_COUNT)
        .filter_map(parse_commit)
        .collect()
}

fn parse_commit(fields: &[&str]) -> Option<Commit> {
    let &[
        sha,
        short_sha,
        summary,
        body,
        branches,
        source,
        author,
        committer,
        parents,
        trailers,
    ] = fields
    else {
        return None;
    };
    // Tag names may hold commas: split refs on ", " and keep the `tag: ` ones.
    let tags = branches
        .split(", ")
        .filter_map(|name| name.strip_prefix("tag: "))
        .map(String::from)
        .collect();
    Some(Commit {
        sha: sha.into(),
        short_sha: short(short_sha).into(),
        summary: summary.into(),
        body: body.into(),
        branches: branches.into(),
        source: source.into(),
        author: CommitIdentity::parse(author)?,
        committer: CommitIdentity::parse(committer)?,
        parent_shas: parents.split_whitespace().map(String::from).collect(),
        // %(trailers:unfold) separates tokens and values with ": ".
        trailers: parse_unfolded_trailers(trailers, ":"),
        tags,
    })
}

fn parents_by_sha(log: &[Commit]) -> HashMap<&str, &[String]> {
    log.iter()
        .map(|commit| (commit.sha.as_str(), commit.parent_shas.as_slice()))
        .collect()
}

/// Whether `ancestor_sha` is reachable from `descendant_sha` within the loaded log; false for the same SHA.
pub fn is_ancestor(ancestor_sha: &str, descendant_sha: &str, log: &[Commit]) -> bool {
    if ancestor_sha == descendant_sha {
        return false;
    }
    let parents = parents_by_sha(log);
    let mut visited = HashSet::new();
    let mut queue = VecDeque::from([descendant_sha]);
    while let Some(sha) = queue.pop_front() {
        if sha == ancestor_sha {
            return true;
        }
        if visited.insert(sha) {
            queue.extend(
                parents
                    .get(sha)
                    .into_iter()
                    .flat_map(|shas| shas.iter().map(String::as_str)),
            );
        }
    }
    false
}

/// Commits reachable from `sha` but not from `except_sha` within the loaded log, as `git rev-list --count except..sha`.
pub fn count_commits_not_in(sha: &str, except_sha: &str, log: &[Commit]) -> usize {
    let parents = parents_by_sha(log);
    let excluded = reachable_shas(except_sha, &parents);
    reachable_shas(sha, &parents)
        .iter()
        .filter(|sha| !excluded.contains(*sha))
        .count()
}

// Breadth-first walk of the parents from `sha`, within the loaded log.
fn reachable_shas<'a>(sha: &'a str, parents: &HashMap<&'a str, &'a [String]>) -> HashSet<&'a str> {
    let mut visited = HashSet::new();
    let mut queue = VecDeque::from([sha]);
    while let Some(sha) = queue.pop_front() {
        let Some(&parent_shas) = parents.get(sha) else {
            continue;
        };
        if visited.insert(sha) {
            queue.extend(parent_shas.iter().map(String::as_str));
        }
    }
    visited
}

/// `1 commit`, `3 commits`.
pub fn commit_count(count: usize) -> String {
    if count == 1 {
        "1 commit".into()
    } else {
        format!("{count} commits")
    }
}

/// The selection once the log changed, keeping the user's place when selected commits vanish:
/// a dropped commit gives its parent, a deleted branch its start commit, a rewritten commit its
/// new version. Outside the loaded log, the commit now on the same row; with nothing selected, the top row.
pub fn follow_selection(
    selected_shas: &[String],
    previous_log: &[Commit],
    log: &[Commit],
) -> Vec<String> {
    if log.is_empty() {
        return selected_shas.to_vec();
    }
    let shown_shas: HashSet<&str> = log.iter().map(|commit| commit.sha.as_str()).collect();
    if !selected_shas.is_empty()
        && selected_shas
            .iter()
            .all(|sha| shown_shas.contains(sha.as_str()))
    {
        return selected_shas.to_vec();
    }

    let previous_by_sha: HashMap<&str, &Commit> = previous_log
        .iter()
        .map(|commit| (commit.sha.as_str(), commit))
        .collect();
    let new_commits: Vec<&Commit> = log
        .iter()
        .filter(|commit| !previous_by_sha.contains_key(commit.sha.as_str()))
        .collect();
    let mut followed_shas: Vec<String> = Vec::new();
    for sha in selected_shas {
        let followed = if shown_shas.contains(sha.as_str()) {
            Some(sha.as_str())
        } else {
            replacement_of(sha, &previous_by_sha, &shown_shas, &new_commits)
        };
        if let Some(followed) = followed
            && !followed_shas.iter().any(|sha| sha == followed)
        {
            followed_shas.push(followed.to_string());
        }
    }
    if !followed_shas.is_empty() {
        return followed_shas;
    }

    let previous_row = previous_log
        .iter()
        .position(|commit| selected_shas.contains(&commit.sha))
        .unwrap_or(0);
    vec![log[previous_row.min(log.len() - 1)].sha.clone()]
}

// What stands for a vanished commit: its new version, else its nearest ancestor still shown (or that one's new version).
fn replacement_of<'a>(
    sha: &str,
    previous_by_sha: &HashMap<&str, &'a Commit>,
    shown_shas: &HashSet<&str>,
    new_commits: &[&'a Commit],
) -> Option<&'a str> {
    let mut commit = previous_by_sha.get(sha).copied();
    while let Some(current) = commit {
        if shown_shas.contains(current.sha.as_str()) {
            return Some(current.sha.as_str());
        }
        if let Some(rewritten) = rewritten_as(current, new_commits) {
            return Some(rewritten.sha.as_str());
        }
        commit = current
            .parent_shas
            .first()
            .and_then(|parent_sha| previous_by_sha.get(parent_sha.as_str()).copied());
    }
    None
}

// The commit that replaced `commit` after a reword, amend, rebase or squash: git keeps its author and author date.
fn rewritten_as<'a>(commit: &Commit, new_commits: &[&'a Commit]) -> Option<&'a Commit> {
    let candidates: Vec<&'a Commit> = new_commits
        .iter()
        .copied()
        .filter(|new_commit| {
            new_commit.author.email == commit.author.email
                && new_commit.author.date_seconds == commit.author.date_seconds
        })
        .collect();
    candidates
        .iter()
        .find(|candidate| candidate.summary == commit.summary)
        .or(candidates.first())
        .copied()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commit::Trailer;
    use crate::commit::test_repo::TestRepo;

    fn commit(sha: &str, parent_shas: &[&str]) -> Commit {
        Commit {
            sha: sha.into(),
            parent_shas: parent_shas.iter().map(|sha| sha.to_string()).collect(),
            ..Commit::default()
        }
    }

    fn shas(shas: &[&str]) -> Vec<String> {
        shas.iter().map(|sha| sha.to_string()).collect()
    }

    // a ← b ← c ← d (main)
    //      ↖ e ← f (feature)
    fn branched_log() -> Vec<Commit> {
        vec![
            commit("d", &["c"]),
            commit("f", &["e"]),
            commit("c", &["b"]),
            commit("e", &["b"]),
            commit("b", &["a"]),
            commit("a", &[]),
        ]
    }

    #[test]
    fn counts_commits_ahead_of_an_ancestor() {
        assert_eq!(count_commits_not_in("d", "b", &branched_log()), 2);
    }

    #[test]
    fn counts_none_when_sha_is_an_ancestor() {
        assert_eq!(count_commits_not_in("b", "d", &branched_log()), 0);
    }

    #[test]
    fn counts_each_side_of_diverged_branches() {
        assert_eq!(count_commits_not_in("d", "f", &branched_log()), 2);
        assert_eq!(count_commits_not_in("f", "d", &branched_log()), 2);
    }

    #[test]
    fn counts_none_for_the_same_sha() {
        assert_eq!(count_commits_not_in("d", "d", &branched_log()), 0);
    }

    #[test]
    fn finds_ancestors() {
        let log = branched_log();
        assert!(is_ancestor("a", "f", &log));
        assert!(!is_ancestor("c", "f", &log));
        assert!(!is_ancestor("d", "d", &log));
    }

    #[test]
    fn pluralizes_commit_counts() {
        assert_eq!(commit_count(1), "1 commit");
        assert_eq!(commit_count(3), "3 commits");
    }

    // Author date in seconds identifies a commit across rewrites.
    fn entry(sha: &str, author_date_seconds: i64, parent_shas: &[&str], summary: &str) -> Commit {
        Commit {
            summary: summary.into(),
            author: CommitIdentity {
                email: "me@x".into(),
                date_seconds: author_date_seconds,
                ..CommitIdentity::default()
            },
            ..commit(sha, parent_shas)
        }
    }

    fn index_row(parent_sha: &str) -> Commit {
        commit("index", &[parent_sha])
    }

    // a ← b ← c ← d (main), b ← e ← f (feature)
    struct Rows {
        a: Commit,
        b: Commit,
        c: Commit,
        d: Commit,
        e: Commit,
        f: Commit,
    }

    fn rows() -> Rows {
        Rows {
            a: entry("a", 1, &[], "a"),
            b: entry("b", 2, &["a"], "b"),
            c: entry("c", 3, &["b"], "c"),
            d: entry("d", 4, &["c"], "d"),
            e: entry("e", 5, &["b"], "e"),
            f: entry("f", 6, &["e"], "f"),
        }
    }

    fn previous_log() -> Vec<Commit> {
        let Rows { a, b, c, d, e, f } = rows();
        vec![d, f, c, e, b, a]
    }

    #[test]
    fn keeps_a_selection_still_in_the_log() {
        assert_eq!(
            follow_selection(&shas(&["c"]), &previous_log(), &previous_log()),
            shas(&["c"])
        );
    }

    #[test]
    fn selects_the_parent_of_a_dropped_commit() {
        let Rows { a, b, e, f, .. } = rows();
        let log = [entry("d2", 4, &["b"], "d2"), f, e, b, a];
        assert_eq!(
            follow_selection(&shas(&["c"]), &previous_log(), &log),
            shas(&["b"])
        );
    }

    #[test]
    fn selects_the_start_commit_of_a_deleted_branch() {
        let Rows { a, b, c, d, .. } = rows();
        assert_eq!(
            follow_selection(&shas(&["f"]), &previous_log(), &[d, c, b, a]),
            shas(&["b"])
        );
    }

    #[test]
    fn follows_a_reworded_commit() {
        let Rows { a, b, e, f, .. } = rows();
        let log = [
            entry("d2", 4, &["c2"], "d2"),
            entry("c2", 3, &["b"], "reworded"),
            f,
            e,
            b,
            a,
        ];
        assert_eq!(
            follow_selection(&shas(&["c"]), &previous_log(), &log),
            shas(&["c2"])
        );
    }

    #[test]
    fn prefers_the_rewritten_commit_with_the_same_summary() {
        let Rows { a, b, .. } = rows();
        let log = [
            entry("x", 3, &["c2"], "other"),
            entry("c2", 3, &["b"], "c"),
            b,
            a,
        ];
        assert_eq!(
            follow_selection(&shas(&["c"]), &previous_log(), &log),
            shas(&["c2"])
        );
    }

    #[test]
    fn selects_the_squash_result_of_a_commit_squashed_into_its_parent() {
        let Rows { a, b, e, f, .. } = rows();
        let log = [entry("cd", 3, &["b"], "c"), f, e, b, a];
        assert_eq!(
            follow_selection(&shas(&["d"]), &previous_log(), &log),
            shas(&["cd"])
        );
    }

    #[test]
    fn selects_the_commit_on_the_same_row_when_the_walk_leaves_the_loaded_log() {
        let Rows { b, c, d, .. } = rows();
        let previous = [d.clone(), entry("z", 9, &["y"], "z"), c.clone()];
        assert_eq!(
            follow_selection(&shas(&["z"]), &previous, &[d, c, b]),
            shas(&["c"])
        );
    }

    #[test]
    fn clamps_that_row_to_the_end_of_the_log() {
        let Rows { b, c, d, .. } = rows();
        let previous = [d.clone(), c.clone(), b, entry("z", 9, &["y"], "z")];
        assert_eq!(
            follow_selection(&shas(&["z"]), &previous, &[d, c]),
            shas(&["c"])
        );
    }

    #[test]
    fn selects_the_top_row_when_nothing_is_selected() {
        assert_eq!(follow_selection(&[], &[], &previous_log()), shas(&["d"]));
    }

    #[test]
    fn maps_each_commit_of_a_multi_selection_and_removes_duplicates() {
        let Rows { a, b, e, .. } = rows();
        assert_eq!(
            follow_selection(&shas(&["c", "d", "e"]), &previous_log(), &[b, a, e]),
            shas(&["b", "e"])
        );
    }

    #[test]
    fn keeps_the_index_row_while_shown_and_selects_its_parent_once_gone() {
        let with_index: Vec<Commit> = [index_row("d")].into_iter().chain(previous_log()).collect();
        assert_eq!(
            follow_selection(&shas(&["index"]), &with_index, &with_index),
            shas(&["index"])
        );
        assert_eq!(
            follow_selection(&shas(&["index"]), &with_index, &previous_log()),
            shas(&["d"])
        );
    }

    #[test]
    fn leaves_the_selection_alone_while_the_log_is_empty() {
        assert_eq!(
            follow_selection(&shas(&["c"]), &previous_log(), &[]),
            shas(&["c"])
        );
    }

    #[test]
    fn parses_log_records_keeping_empty_fields() {
        let record = |sha: &str, body: &str, refs: &str, parents: &str| {
            [
                sha,
                "abcdef0",
                "Summary",
                body,
                refs,
                "refs/heads/main",
                "Ada <ada@x> 1700000000 +0100",
                "Bob <bob@x> 1700000100 -0200",
                parents,
                "Signed-off-by: Ada <ada@x>\n",
            ]
            .join("\0")
        };
        let output = format!(
            "{}\0{}\0",
            record(
                "bbb",
                "",
                "HEAD -> main, tag: v1,beta, tag: v2, origin/main",
                "aaa"
            ),
            record("aaa", "Body\nlines", "", "")
        );

        let commits = parse_log(&output);

        assert_eq!(commits.len(), 2);
        assert_eq!(commits[0].sha, "bbb");
        assert_eq!(commits[0].short_sha, "abcdef");
        assert_eq!(commits[0].body, "");
        assert_eq!(commits[0].tags, vec!["v1,beta", "v2"]);
        assert_eq!(commits[0].parent_shas, vec!["aaa"]);
        assert_eq!(commits[0].source, "refs/heads/main");
        assert_eq!(commits[0].author.name, "Ada");
        assert_eq!(commits[0].committer.timezone_offset_minutes, -120);
        assert!(!commits[0].authored_by_committer());
        assert_eq!(
            commits[0].trailers,
            vec![Trailer {
                token: "Signed-off-by".into(),
                value: "Ada <ada@x>".into()
            }]
        );
        assert_eq!(commits[1].body, "Body\nlines");
        assert!(commits[1].is_root());
        assert!(commits[1].tags.is_empty());
    }

    #[test]
    fn parses_an_empty_log() {
        assert!(parse_log("").is_empty());
    }

    #[test]
    fn reads_the_log_of_a_repository() {
        let repo = TestRepo::new();
        repo.write("a.txt", "one");
        let first_sha = repo.commit("First", "1700000000 +0100");
        repo.write("a.txt", "two");
        let second_sha = repo.commit("Second\n\nThe body\n\nFixes: #3", "1700000100 +0100");
        repo.run_as_ada(&["tag", "v1"]);

        let commits = log(&repo.git, None, Some(10), None, &[]).unwrap();

        assert_eq!(commits.len(), 2);
        let second = &commits[0];
        assert_eq!(second.sha, second_sha);
        assert_eq!(second.summary, "Second");
        assert_eq!(second.body.trim(), "The body\n\nFixes: #3");
        assert_eq!(second.parent_shas, vec![first_sha.clone()]);
        assert_eq!(second.branches, "HEAD -> main, tag: v1");
        assert_eq!(second.tags, vec!["v1"]);
        assert_eq!(second.author.to_string(), "Ada Lovelace <ada@example.com>");
        assert_eq!(second.author.date_seconds, 1700000100);
        assert_eq!(second.author.timezone_offset_minutes, 60);
        assert_eq!(second.trailers[0].token, "Fixes");
        assert_eq!(commits[1].sha, first_sha);

        let skipped = log(&repo.git, None, Some(10), Some(1), &[]).unwrap();
        assert_eq!(skipped.len(), 1);
        assert_eq!(skipped[0].sha, first_sha);
    }

    #[test]
    fn reads_the_stash_list() {
        let repo = TestRepo::new();
        repo.write("a.txt", "one");
        repo.commit("First", "1700000000 +0000");
        repo.write("a.txt", "changed");
        repo.run_as_ada(&["stash", "push", "-q", "-m", "wip"]);

        let stashes = read_commits(&repo.git, &["stash", "list"]).unwrap();

        assert_eq!(stashes.len(), 1);
        assert!(stashes[0].summary.ends_with("wip"));
        assert_eq!(stashes[0].parent_shas.len(), 2);
    }
}
