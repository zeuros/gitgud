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
