use percent_encoding::percent_decode_str;

use super::*;

fn environment() -> Environment {
    Environment {
        app_version: "3.0.0".into(),
        package_format: Some("Flatpak".into()),
        os: "linux".into(),
        arch: "x86_64".into(),
    }
}

fn body_of(url: &str) -> String {
    let encoded = url.split_once("?body=").unwrap().1;
    percent_decode_str(encoded)
        .decode_utf8()
        .unwrap()
        .into_owned()
}

#[test]
fn prefills_the_environment_in_the_issue_body() {
    let url = report_issue_url(&environment(), &[]);
    assert!(url.starts_with("https://github.com/zeuros/gitgud/issues/new?body="));
    let body = body_of(&url);
    assert!(body.contains("- GitGud: 3.0.0\n"));
    assert!(body.contains("- OS: linux x86_64"));
    assert!(body.contains("- Package: Flatpak"));
    assert!(!body.contains("git commands"));
}

#[test]
fn leaves_out_the_package_line_when_the_format_is_unknown() {
    let environment = Environment {
        package_format: None,
        ..environment()
    };
    assert!(!body_of(&report_issue_url(&environment, &[])).contains("Package"));
}

#[test]
fn adds_the_git_commands() {
    let body = body_of(&report_issue_url(&environment(), &["git push".into()]));
    assert!(body.ends_with("### Recent git commands\n\n```text\ngit push\n```"));
}

#[test]
fn leaves_out_the_oldest_git_commands_to_fit_the_url() {
    let git_commands: Vec<String> = (0..50)
        .map(|index| format!("git commit {index} {}", "x".repeat(300)))
        .collect();
    let url = report_issue_url(&environment(), &git_commands);
    assert!(url.len() <= MAX_ISSUE_URL_LENGTH);
    let body = body_of(&url);
    assert!(!body.contains("git commit 0 "));
    assert!(body.contains("git commit 49 "));
}
