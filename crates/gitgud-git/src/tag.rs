//! Local tags (`git for-each-ref refs/tags`) and a remote's tags (`git ls-remote --tags`).

use std::collections::HashMap;

use crate::{Error, Git, Result};

#[derive(Clone, Debug, PartialEq)]
pub struct Tag {
    pub name: String,
    /// The commit the tag points to, dereferenced for annotated tags.
    pub sha: String,
    pub message: Option<String>,
}

const FORMAT: &str = "--format=%(refname:short)%00%(*objectname)%00%(objectname)%00%(subject)";

pub fn tags(git: &Git) -> Result<Vec<Tag>> {
    let output = git.run(&["for-each-ref", "refs/tags", FORMAT])?;
    parse_tags(&output)
}

/// Parses `for-each-ref` lines in [`FORMAT`].
pub fn parse_tags(output: &str) -> Result<Vec<Tag>> {
    output
        .lines()
        .filter(|line| !line.trim().is_empty())
        .map(|line| {
            let fields: Vec<&str> = line.split('\0').collect();
            let [name, commit_sha, object_sha, message] = fields[..] else {
                return Err(Error::Parse(format!("for-each-ref line: {line:?}")));
            };
            Ok(Tag {
                name: without_tags_prefix(name).to_string(),
                // Only annotated tags have a dereferenced sha.
                sha: if commit_sha.is_empty() {
                    object_sha
                } else {
                    commit_sha
                }
                .to_string(),
                message: (!message.is_empty()).then(|| message.to_string()),
            })
        })
        .collect()
}

/// The tags on `remote_name`; fails without a network or remote.
pub fn remote_tags(git: &Git, remote_name: &str) -> Result<Vec<Tag>> {
    let output = git.run(&["ls-remote", "--tags", remote_name])?;
    Ok(parse_remote_tags(&output))
}

/// Parses `ls-remote --tags` lines: `<sha>\trefs/tags/<name>`, then `<sha>\trefs/tags/<name>^{}` with the commit of an annotated tag.
pub fn parse_remote_tags(output: &str) -> Vec<Tag> {
    let mut tags: Vec<Tag> = Vec::new();
    for (sha, ref_name) in output.lines().filter_map(|line| line.split_once('\t')) {
        let (name, is_peeled) = match ref_name.strip_suffix("^{}") {
            Some(name) => (without_tags_prefix(name), true),
            None => (without_tags_prefix(ref_name), false),
        };
        match tags.iter_mut().find(|tag| tag.name == name) {
            Some(tag) if is_peeled => tag.sha = sha.to_string(),
            Some(_) => {}
            None => tags.push(Tag {
                name: name.to_string(),
                sha: sha.to_string(),
                message: None,
            }),
        }
    }
    tags
}

fn without_tags_prefix(name: &str) -> &str {
    let name = name.strip_prefix("refs/").unwrap_or(name);
    name.strip_prefix("tags/").unwrap_or(name)
}

/// A tag name, with the local tag and the remote one when they exist.
#[derive(Clone, Debug, PartialEq)]
pub struct LocalAndRemoteTag {
    pub name: String,
    pub sha: String,
    pub local: Option<Tag>,
    pub remote: Option<Tag>,
}

/// One entry per tag name, local or remote; the sha is the local tag's when both exist.
pub fn local_and_remote_tags_by_name(
    local_tags: &[Tag],
    remote_tags: &[Tag],
) -> Vec<LocalAndRemoteTag> {
    let mut pairs: Vec<LocalAndRemoteTag> = Vec::new();
    for tag in local_tags {
        if !pairs.iter().any(|pair| pair.name == tag.name) {
            pairs.push(LocalAndRemoteTag {
                name: tag.name.clone(),
                sha: tag.sha.clone(),
                local: Some(tag.clone()),
                remote: None,
            });
        }
    }
    for tag in remote_tags {
        match pairs.iter_mut().find(|pair| pair.name == tag.name) {
            Some(pair) => {
                pair.remote.get_or_insert_with(|| tag.clone());
            }
            None => pairs.push(LocalAndRemoteTag {
                name: tag.name.clone(),
                sha: tag.sha.clone(),
                local: None,
                remote: Some(tag.clone()),
            }),
        }
    }
    pairs
}

/// Tags by the commit they point to, a local and a remote tag of the same name and commit together.
pub fn tags_by_sha_and_name(
    local_tags: &[Tag],
    remote_tags: &[Tag],
) -> HashMap<String, Vec<LocalAndRemoteTag>> {
    let mut tags_by_sha: HashMap<String, Vec<LocalAndRemoteTag>> = HashMap::new();
    let all_tags = local_tags
        .iter()
        .map(|tag| (tag, true))
        .chain(remote_tags.iter().map(|tag| (tag, false)));
    for (tag, is_local) in all_tags {
        let group = tags_by_sha.entry(tag.sha.clone()).or_default();
        let index = match group.iter().position(|pair| pair.name == tag.name) {
            Some(index) => index,
            None => {
                group.push(LocalAndRemoteTag {
                    name: tag.name.clone(),
                    sha: tag.sha.clone(),
                    local: None,
                    remote: None,
                });
                group.len() - 1
            }
        };
        let side = if is_local {
            &mut group[index].local
        } else {
            &mut group[index].remote
        };
        side.get_or_insert_with(|| tag.clone());
    }
    tags_by_sha
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::branch::tests::test_repo;

    fn tag(name: &str, sha: &str) -> Tag {
        Tag {
            name: name.into(),
            sha: sha.into(),
            message: None,
        }
    }

    #[test]
    fn parses_lightweight_and_annotated_tags() {
        let output = "v1\0\0aaa\0first\nv2\0ccc\0bbb\0Release 2\ntags/v3\0\0ddd\0\n";
        assert_eq!(
            parse_tags(output).unwrap(),
            [
                Tag {
                    message: Some("first".into()),
                    ..tag("v1", "aaa")
                },
                Tag {
                    message: Some("Release 2".into()),
                    ..tag("v2", "ccc")
                },
                tag("v3", "ddd"),
            ]
        );
    }

    #[test]
    fn remote_tags_take_the_commit_of_annotated_tags() {
        let output = "aaa\trefs/tags/v1\nbbb\trefs/tags/v2\nccc\trefs/tags/v2^{}\n";
        assert_eq!(
            parse_remote_tags(output),
            [tag("v1", "aaa"), tag("v2", "ccc")]
        );
    }

    #[test]
    fn pairs_local_and_remote_tags_by_name() {
        let local = [tag("v1", "aaa"), tag("v2", "bbb")];
        let remote = [tag("v2", "bbb"), tag("v3", "ccc")];
        let pairs = local_and_remote_tags_by_name(&local, &remote);
        let summary: Vec<_> = pairs
            .iter()
            .map(|pair| {
                (
                    pair.name.as_str(),
                    pair.local.is_some(),
                    pair.remote.is_some(),
                )
            })
            .collect();
        assert_eq!(
            summary,
            [("v1", true, false), ("v2", true, true), ("v3", false, true)]
        );
    }

    #[test]
    fn groups_tags_by_sha_then_name() {
        let local = [tag("v1", "aaa"), tag("latest", "aaa")];
        let remote = [tag("v1", "aaa"), tag("v2", "bbb")];
        let groups = tags_by_sha_and_name(&local, &remote);
        let at_aaa: Vec<_> = groups["aaa"]
            .iter()
            .map(|pair| {
                (
                    pair.name.as_str(),
                    pair.local.is_some(),
                    pair.remote.is_some(),
                )
            })
            .collect();
        assert_eq!(at_aaa, [("v1", true, true), ("latest", true, false)]);
        assert_eq!(groups["bbb"][0].remote, Some(tag("v2", "bbb")));
    }

    #[test]
    fn reads_tags_from_git() {
        let (_dir, git) = test_repo();
        let head_sha = git.run(&["rev-parse", "HEAD"]).unwrap().trim().to_string();
        git.run(&["tag", "light"]).unwrap();
        git.run(&[
            "-c",
            "user.name=Test",
            "-c",
            "user.email=test@example.com",
            "-c",
            "tag.gpgsign=false",
            "tag",
            "-a",
            "annotated",
            "-m",
            "Release",
        ])
        .unwrap();

        let tags = tags(&git).unwrap();
        assert_eq!(
            tags,
            [
                Tag {
                    message: Some("Release".into()),
                    ..tag("annotated", &head_sha)
                },
                Tag {
                    message: Some("first".into()),
                    ..tag("light", &head_sha)
                },
            ]
        );

        let path = git.cwd().to_str().unwrap().to_string();
        assert_eq!(remote_tags(&git, &path).unwrap(), {
            let mut expected: Vec<Tag> = tags;
            expected.iter_mut().for_each(|tag| tag.message = None);
            expected
        });
    }
}
