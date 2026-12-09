use super::*;
use crate::test_repo::TestRepo;

#[test]
fn keeps_the_fetch_url_of_each_remote() {
    let output = "origin\tgit@github.com:user/repo.git (fetch)\n\
                  origin\tgit@github.com:user/repo.git (push)\n\
                  fork\thttps://example.com/my repo (fetch)\n";
    assert_eq!(
        parse_remotes(output),
        [
            Remote {
                name: "origin".into(),
                url: "git@github.com:user/repo.git".into()
            },
            Remote {
                name: "fork".into(),
                url: "https://example.com/my repo".into()
            },
        ]
    );
}

#[test]
fn reads_remotes_from_git() {
    let repo = TestRepo::new();
    let git = repo.git();
    assert_eq!(remotes(&git).unwrap(), []);
    git.run(&["remote", "add", "origin", "https://example.com/repo.git"])
        .unwrap();
    assert_eq!(
        remotes(&git).unwrap(),
        [Remote {
            name: "origin".into(),
            url: "https://example.com/repo.git".into()
        }]
    );
}
