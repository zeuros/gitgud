use super::*;

fn failure(server_url: &str) -> Option<AuthenticationFailure> {
    Some(AuthenticationFailure {
        server_url: server_url.into(),
        ..Default::default()
    })
}

#[test]
fn reads_the_server_git_had_no_credential_for() {
    assert_eq!(
        authentication_failure(
            "exited 128\nfatal: could not read Username for 'https://github.com': terminal prompts disabled"
        ),
        failure("https://github.com")
    );
    assert_eq!(
        authentication_failure(
            "fatal: could not read Username for 'https://github.com': No such device or address"
        ),
        failure("https://github.com")
    );
}

#[test]
fn keeps_the_username_git_asked_a_password_for() {
    assert_eq!(
        authentication_failure(
            "fatal: could not read Password for 'https://ada%40example.com@gitlab.example.com:8443': terminal prompts disabled"
        ),
        Some(AuthenticationFailure {
            server_url: "https://gitlab.example.com:8443".into(),
            username: Some("ada@example.com".into()),
            forbidden: false,
        })
    );
}

#[test]
fn reads_the_server_that_rejected_the_credential() {
    assert_eq!(
        authentication_failure(
            "remote: Invalid username or token.\nfatal: Authentication failed for 'https://github.com/ada/private.git/'"
        ),
        failure("https://github.com")
    );
}

#[test]
fn reads_the_server_that_refused_an_accepted_credential() {
    assert_eq!(
        authentication_failure(
            "remote: Permission to ada/repo.git denied to ada.\nfatal: unable to access 'https://github.com/ada/repo.git/': The requested URL returned error: 403"
        ),
        Some(AuthenticationFailure {
            server_url: "https://github.com".into(),
            username: None,
            forbidden: true,
        })
    );
}

#[test]
fn ignores_other_errors() {
    assert_eq!(
        authentication_failure(
            "fatal: unable to access 'https://github.com/ada/repo.git/': Could not resolve host: github.com"
        ),
        None
    );
    assert_eq!(
        authentication_failure("git@github.com: Permission denied (publickey)."),
        None
    );
    assert_eq!(authentication_failure(""), None);
}

#[test]
fn links_known_hosts_token_pages_and_ssh_guides() {
    assert!(
        host_help("https://github.com")
            .token_page_url
            .unwrap()
            .contains("github.com/settings/tokens")
    );
    assert_eq!(
        host_help("https://gitlab.com").ssh_guide_url,
        "https://docs.gitlab.com/user/ssh/"
    );
}

#[test]
fn only_has_the_ssh_guide_for_other_hosts() {
    let help = host_help("https://git.example.com:8443");
    assert_eq!(help.token_page_url, None);
    assert!(help.ssh_guide_url.contains("git-scm.com"));
}

#[test]
fn credential_env_names_the_server_the_credential_is_for() {
    let credential = GitCredential {
        username: "ada".into(),
        password: "token".into(),
    };
    assert_eq!(
        credential_env("https://github.com", &credential),
        [
            ("GITGUD_CREDENTIAL_URL", "https://github.com".to_string()),
            ("GITGUD_CREDENTIAL_USERNAME", "ada".to_string()),
            ("GITGUD_CREDENTIAL_PASSWORD", "token".to_string()),
        ]
    );
}

fn request(lines: &str) -> Request {
    parse_request(lines.as_bytes())
}

#[test]
fn parses_git_request_up_to_the_empty_line() {
    let parsed =
        request("protocol=https\nhost=github.com\nwwwauth[]=Basic realm=\"GitHub\"\n\nignored=1\n");
    assert_eq!(parsed.get("host").map(String::as_str), Some("github.com"));
    assert_eq!(
        parsed.get("wwwauth[]").map(String::as_str),
        Some("Basic realm=\"GitHub\"")
    );
    assert!(!parsed.contains_key("ignored"));
}

#[test]
fn credential_url_includes_the_path_only_when_git_sends_it() {
    assert_eq!(
        credential_url(&request("protocol=https\nhost=github.com\n")).as_deref(),
        Some("https://github.com")
    );
    assert_eq!(
        credential_url(&request(
            "protocol=https\nhost=example.com:8443\npath=team/repo.git\n"
        ))
        .as_deref(),
        Some("https://example.com:8443/team/repo.git"),
    );
    assert_eq!(credential_url(&request("protocol=https\n")), None);
}

#[test]
fn a_requested_username_must_match() {
    let credential = Credential::new("ada".into(), "token".into());
    assert!(matches_username(&request("host=github.com\n"), &credential));
    assert!(matches_username(&request("username=ada\n"), &credential));
    assert!(!matches_username(&request("username=bob\n"), &credential));
}

#[test]
fn erase_spares_a_credential_saved_with_another_password() {
    let credential = Credential::new("ada".into(), "token".into());
    assert!(matches_password(&request("username=ada\n"), &credential));
    assert!(matches_password(&request("password=token\n"), &credential));
    assert!(!matches_password(
        &request("password=rejected\n"),
        &credential
    ));
}

#[test]
fn get_answers_with_the_sign_in_credential_of_the_same_host() {
    let env = |key: &str| {
        let value = match key {
            SIGN_IN_URL => "https://github.com",
            SIGN_IN_USERNAME => "ada",
            SIGN_IN_PASSWORD => "token",
            _ => return None,
        };
        Some(value.to_string())
    };

    let github = request("protocol=https\nhost=github.com\n");
    let sign_in = sign_in_credential(&github, env);
    assert_eq!(sign_in, Some(Credential::new("ada".into(), "token".into())));
    let mut out = Vec::new();
    answer_get(&github, sign_in, &mut out).unwrap();
    assert_eq!(
        String::from_utf8(out).unwrap(),
        "username=ada\npassword=token\n"
    );

    assert_eq!(
        sign_in_credential(&request("protocol=https\nhost=gitlab.com\n"), env),
        None
    );
    assert_eq!(
        sign_in_credential(&request("protocol=http\nhost=github.com\n"), env),
        None
    );
}
