use super::*;

#[test]
fn turns_remote_urls_into_web_urls() {
    let web_url = |url| remote_web_url(url);
    assert_eq!(
        web_url("git@github.com:zeuros/gitgud.git").as_deref(),
        Some("https://github.com/zeuros/gitgud")
    );
    assert_eq!(
        web_url("https://github.com/zeuros/gitgud.git").as_deref(),
        Some("https://github.com/zeuros/gitgud")
    );
    assert_eq!(
        web_url("https://user:token@gitlab.com/group/sub/repo").as_deref(),
        Some("https://gitlab.com/group/sub/repo")
    );
    assert_eq!(
        web_url("ssh://git@gitlab.example.com:2222/group/repo.git").as_deref(),
        Some("https://gitlab.example.com/group/repo")
    );
    assert_eq!(web_url("/home/me/bare-repo"), None);
}

#[test]
fn links_lines_in_the_format_of_the_host() {
    assert_eq!(
        permalink("https://github.com/a/b", "abc", "src/my file.ts", 3, 3),
        "https://github.com/a/b/blob/abc/src/my%20file.ts#L3"
    );
    assert_eq!(
        permalink("https://github.com/a/b", "abc", "f.ts", 3, 8),
        "https://github.com/a/b/blob/abc/f.ts#L3-L8"
    );
    assert_eq!(
        permalink("https://gitlab.com/a/b", "abc", "f.ts", 3, 8),
        "https://gitlab.com/a/b/-/blob/abc/f.ts#L3-8"
    );
    assert_eq!(
        permalink("https://bitbucket.org/a/b", "abc", "f.ts", 3, 8),
        "https://bitbucket.org/a/b/src/abc/f.ts#lines-3:8"
    );
}
