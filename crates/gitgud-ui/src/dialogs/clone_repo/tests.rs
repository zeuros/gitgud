use super::*;

#[test]
fn the_repository_is_named_after_the_url() {
    assert_eq!(
        repo_name_of("https://github.com/user/repo.git"),
        Some("repo")
    );
    assert_eq!(repo_name_of("https://github.com/user/repo/"), Some("repo"));
    assert_eq!(repo_name_of("git@github.com:user/repo.git"), Some("repo"));
    assert_eq!(repo_name_of("git@host:repo.git"), Some("repo"));
    assert_eq!(repo_name_of("/srv/git/project"), Some("project"));
    assert_eq!(repo_name_of(""), None);
}
