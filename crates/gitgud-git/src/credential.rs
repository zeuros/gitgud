//! HTTPS credentials: the binary as git's credential helper, keeping them in the system's keyring, and reading git's
//! authentication failures to ask for one.
//!
//! At startup the app adds `credential.helper` to the git it runs, after the user's own helpers, and disables git's
//! terminal prompts (`configure_git`). Git then runs `<binary> --git-credential <action>` with the request on stdin
//! (`protocol=https`, `host=…`, maybe `path=…` and `username=…`):
//! - `get`: answers with the credential the app's sign-in dialog passed in `GITGUD_CREDENTIAL_*`, or else the one
//!   saved for that URL; nothing when there's none, and git fails with an authentication error
//! - `store`: saves the credential git just authenticated with
//! - `erase`: deletes the credential the server rejected, so the next attempt asks again
//!
//! Credentials are kept per protocol and host (plus the path when git sends it): on Linux through Secret Service, or
//! in a Flatpak the Secret portal's file; on macOS in the Keychain; on Windows in the Credential Manager.

use std::collections::HashMap;
use std::io::{BufRead, Write};

use percent_encoding::percent_decode_str;
use url::Url;

use crate::shell_pool;

pub const HELPER_FLAG: &str = "--git-credential";
const SIGN_IN_URL: &str = "GITGUD_CREDENTIAL_URL";
const SIGN_IN_USERNAME: &str = "GITGUD_CREDENTIAL_USERNAME";
const SIGN_IN_PASSWORD: &str = "GITGUD_CREDENTIAL_PASSWORD";

/// What the user typed in the sign-in dialog.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GitCredential {
    pub username: String,
    pub password: String,
}

/// Where git failed to authenticate: the server to sign in to, and the username git used, if any.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AuthenticationFailure {
    /// `protocol://host`, as the credential helper matches it.
    pub server_url: String,
    pub username: Option<String>,
    /// The server knew who was asking but refused (HTTP 403), e.g. a token that can't push used to push.
    pub forbidden: bool,
}

/// Where to get a token for git over HTTPS on a host, and how to use SSH there instead.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HostHelp {
    /// The host's page creating a token, or explaining how to; none for hosts GitGud doesn't know.
    pub token_page_url: Option<&'static str>,
    pub ssh_guide_url: &'static str,
}

/// Each `'…'` quoted after `prefix` in `message`, with the text following its closing quote.
fn quoted_after<'a>(message: &'a str, prefix: &'a str) -> impl Iterator<Item = (&'a str, &'a str)> {
    message.match_indices(prefix).filter_map(move |(start, _)| {
        let rest = &message[start + prefix.len()..];
        let (quoted, after) = rest.split_once('\'')?;
        Some((quoted, after))
    })
}

fn failure_at(failed_url: &str, forbidden: bool) -> Option<AuthenticationFailure> {
    let url = Url::parse(failed_url).ok()?;
    let host = url.host_str()?;
    let port = url
        .port()
        .map(|port| format!(":{port}"))
        .unwrap_or_default();
    let username = percent_decode_str(url.username()).decode_utf8_lossy();
    Some(AuthenticationFailure {
        server_url: format!("{}://{host}{port}", url.scheme()),
        username: (!username.is_empty()).then(|| username.into_owned()),
        forbidden,
    })
}

/// The authentication failure a git error message reports, if it is one.
pub fn authentication_failure(message: &str) -> Option<AuthenticationFailure> {
    // Git had no credential to send (no helper had one, and it may not prompt), or the server rejected it.
    let no_credential = [
        "could not read Username for '",
        "could not read Password for '",
    ]
    .into_iter()
    .flat_map(|prefix| quoted_after(message, prefix));
    let rejected = quoted_after(message, "Authentication failed for '");
    let unauthenticated = no_credential
        .chain(rejected)
        .find_map(|(failed_url, _)| failure_at(failed_url, false));
    unauthenticated.or_else(|| {
        quoted_after(message, "unable to access '")
            .filter(|(_, after)| after.starts_with(": The requested URL returned error: 403"))
            .find_map(|(failed_url, _)| failure_at(failed_url, true))
    })
}

pub fn host_help(server_url: &str) -> HostHelp {
    let host = Url::parse(server_url)
        .ok()
        .and_then(|url| url.host_str().map(str::to_string));
    match host.as_deref() {
        Some("github.com") => HostHelp {
            token_page_url: Some(
                "https://github.com/settings/tokens/new?scopes=repo&description=GitGud",
            ),
            ssh_guide_url: "https://docs.github.com/en/authentication/connecting-to-github-with-ssh",
        },
        Some("gitlab.com") => HostHelp {
            token_page_url: Some(
                "https://gitlab.com/-/user_settings/personal_access_tokens?name=GitGud&scopes=read_repository,write_repository",
            ),
            ssh_guide_url: "https://docs.gitlab.com/user/ssh/",
        },
        Some("bitbucket.org") => HostHelp {
            token_page_url: Some(
                "https://support.atlassian.com/bitbucket-cloud/docs/using-api-tokens/",
            ),
            ssh_guide_url: "https://support.atlassian.com/bitbucket-cloud/docs/configure-ssh-and-two-step-verification/",
        },
        _ => HostHelp {
            token_page_url: None,
            ssh_guide_url: "https://git-scm.com/book/en/v2/Git-on-the-Server-Generating-Your-SSH-Public-Key",
        },
    }
}

/// The environment handing a credential to the credential helper, for the server it's for.
pub fn credential_env(server_url: &str, credential: &GitCredential) -> [(&'static str, String); 3] {
    [
        (SIGN_IN_URL, server_url.to_string()),
        (SIGN_IN_USERNAME, credential.username.clone()),
        (SIGN_IN_PASSWORD, credential.password.clone()),
    ]
}

/// Adds the credential helper to the git the app runs, after the user's helpers, and disables git's terminal
/// prompts: an app started from a terminal would otherwise have git ask there, unseen.
/// Call after `sequence_editor::expose_binary_name`, which lets git find the binary.
pub fn configure_git() {
    shell_pool::set_env("GIT_TERMINAL_PROMPT", "0");
    // GIT_CONFIG_COUNT adds `-c` entries to every git command, after the user's config.
    let count: usize = shell_pool::env_var("GIT_CONFIG_COUNT")
        .and_then(|count| count.to_str()?.parse().ok())
        .unwrap_or(0);
    shell_pool::set_env(&format!("GIT_CONFIG_KEY_{count}"), "credential.helper");
    shell_pool::set_env(
        &format!("GIT_CONFIG_VALUE_{count}"),
        format!(
            "!\"${}\" {HELPER_FLAG}",
            crate::sequence_editor::BINARY_NAME
        ),
    );
    shell_pool::set_env("GIT_CONFIG_COUNT", (count + 1).to_string());
}

/// Git's request: its `key=value` lines.
type Request = HashMap<String, String>;

/// A saved credential, as JSON in the keyring: the format 2.x saved.
#[derive(serde::Serialize, serde::Deserialize, PartialEq, Debug)]
struct Credential {
    username: String,
    password: String,
    // Kept for the helpers that set them (e.g. an OAuth sign-in): git passes them back on `get`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    password_expiry_utc: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    oauth_refresh_token: Option<String>,
}

impl Credential {
    fn new(username: String, password: String) -> Self {
        Credential {
            username,
            password,
            password_expiry_utc: None,
            oauth_refresh_token: None,
        }
    }

    /// The credential git sends with `store` and `erase`.
    fn from_request(request: &Request) -> Option<Self> {
        Some(Credential {
            password_expiry_utc: request.get("password_expiry_utc").cloned(),
            oauth_refresh_token: request.get("oauth_refresh_token").cloned(),
            ..Credential::new(
                request.get("username")?.clone(),
                request.get("password")?.clone(),
            )
        })
    }
}

/// Git's request: its `key=value` lines up to an empty line.
fn parse_request(input: impl BufRead) -> Request {
    input
        .lines()
        .map_while(Result::ok)
        .take_while(|line| !line.is_empty())
        .filter_map(|line| {
            line.split_once('=')
                .map(|(key, value)| (key.to_string(), value.to_string()))
        })
        .collect()
}

/// `protocol://host[/path]`: what a credential is saved for.
fn credential_url(request: &Request) -> Option<String> {
    let (protocol, host) = (request.get("protocol")?, request.get("host")?);
    Some(match request.get("path").filter(|path| !path.is_empty()) {
        Some(path) => format!("{protocol}://{host}/{path}"),
        None => format!("{protocol}://{host}"),
    })
}

/// The credential the sign-in dialog passed (`env` reads its variables) for this request's protocol and host.
fn sign_in_credential(
    request: &Request,
    env: impl Fn(&str) -> Option<String>,
) -> Option<Credential> {
    let requested = format!("{}://{}", request.get("protocol")?, request.get("host")?);
    if env(SIGN_IN_URL)? != requested {
        return None;
    }
    Some(Credential::new(
        env(SIGN_IN_USERNAME)?,
        env(SIGN_IN_PASSWORD)?,
    ))
}

/// A request naming a username only matches a credential for that user.
fn matches_username(request: &Request, credential: &Credential) -> bool {
    request
        .get("username")
        .is_none_or(|username| *username == credential.username)
}

/// An `erase` naming a password only deletes a credential with that password: not one saved since.
fn matches_password(request: &Request, credential: &Credential) -> bool {
    request
        .get("password")
        .is_none_or(|password| *password == credential.password)
}

fn write_credential(credential: &Credential, out: &mut impl Write) -> std::io::Result<()> {
    write!(
        out,
        "username={}\npassword={}\n",
        credential.username, credential.password
    )?;
    if let Some(expiry) = &credential.password_expiry_utc {
        writeln!(out, "password_expiry_utc={expiry}")?;
    }
    if let Some(token) = &credential.oauth_refresh_token {
        writeln!(out, "oauth_refresh_token={token}")?;
    }
    Ok(())
}

fn answer_get(
    request: &Request,
    sign_in: Option<Credential>,
    out: &mut impl Write,
) -> std::io::Result<()> {
    let sign_in = sign_in.filter(|credential| matches_username(request, credential));
    match sign_in.or_else(|| keyring::load(request)) {
        Some(credential) => write_credential(&credential, out),
        None => Ok(()),
    }
}

fn answer(action: &str) -> std::io::Result<()> {
    let request = parse_request(std::io::stdin().lock());
    if credential_url(&request).is_none() {
        return Ok(());
    }
    match action {
        "get" => {
            let sign_in = sign_in_credential(&request, |key| std::env::var(key).ok());
            answer_get(&request, sign_in, &mut std::io::stdout().lock())
        }
        "store" => {
            if let Some(credential) = Credential::from_request(&request) {
                keyring::save(&request, &credential);
            }
            Ok(())
        }
        "erase" => {
            keyring::erase(&request);
            Ok(())
        }
        // Git asks helpers to ignore the actions they don't know.
        _ => Ok(()),
    }
}

/// When git started the binary as its credential helper, answers git and returns the exit code; None otherwise.
pub fn run_if_requested() -> Option<i32> {
    let mut args = std::env::args().skip(1);
    if args.next()? != HELPER_FLAG {
        return None;
    }
    let action = args.next().unwrap_or_default();
    Some(match answer(&action) {
        Ok(()) => 0,
        Err(error) => {
            eprintln!("GitGud's credential helper: {error}");
            1
        }
    })
}

#[cfg(target_os = "linux")]
mod keyring {
    use std::collections::HashMap;

    use super::{Credential, Request, credential_url, matches_password, matches_username};

    const SERVICE: &str = "GitGud";

    // One item per URL, holding the username with the password.
    fn attributes(request: &Request) -> Option<HashMap<&'static str, String>> {
        Some(HashMap::from([
            ("service", SERVICE.to_string()),
            ("url", credential_url(request)?),
        ]))
    }

    /// Secret Service, or the Secret portal's file in a Flatpak.
    fn with_keyring<T>(operation: impl AsyncFnOnce(&oo7::Keyring) -> oo7::Result<T>) -> Option<T> {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .ok()?;
        let result = runtime.block_on(async {
            let keyring = oo7::Keyring::new().await?;
            if keyring.is_locked().await? {
                keyring.unlock().await?;
            }
            operation(&keyring).await
        });
        result
            .map_err(|error| eprintln!("GitGud's credential helper: keyring: {error}"))
            .ok()
    }

    pub fn load(request: &Request) -> Option<Credential> {
        let attributes = attributes(request)?;
        let secret = with_keyring(async |keyring| {
            match keyring.search_items(&attributes).await?.first() {
                Some(item) => Ok(Some(item.secret().await?)),
                None => Ok(None),
            }
        })??;
        let credential: Credential = serde_json::from_slice(secret.as_bytes()).ok()?;
        matches_username(request, &credential).then_some(credential)
    }

    pub fn save(request: &Request, credential: &Credential) {
        let (Some(attributes), Ok(secret)) =
            (attributes(request), serde_json::to_string(credential))
        else {
            return;
        };
        let label = format!("GitGud: {}", attributes["url"]);
        with_keyring(async |keyring| keyring.create_item(&label, &attributes, secret, true).await);
    }

    pub fn erase(request: &Request) {
        let Some(attributes) = attributes(request) else {
            return;
        };
        if load(request).is_some_and(|saved| matches_password(request, &saved)) {
            with_keyring(async |keyring| keyring.delete(&attributes).await);
        }
    }
}

#[cfg(any(target_os = "macos", target_os = "windows"))]
mod keyring {
    use super::{Credential, Request, credential_url, matches_password, matches_username};

    const SERVICE: &str = "GitGud";

    // One entry per URL, holding the username with the password.
    fn entry(request: &Request) -> Option<keyring_core::Entry> {
        #[cfg(target_os = "macos")]
        let store = apple_native_keyring_store::keychain::Store::new();
        #[cfg(target_os = "windows")]
        let store = windows_native_keyring_store::Store::new();
        let store = store
            .map_err(|error| eprintln!("GitGud's credential helper: keyring: {error}"))
            .ok()?;
        keyring_core::set_default_store(store);
        keyring_core::Entry::new(SERVICE, &credential_url(request)?).ok()
    }

    pub fn load(request: &Request) -> Option<Credential> {
        let credential: Credential =
            serde_json::from_str(&entry(request)?.get_password().ok()?).ok()?;
        matches_username(request, &credential).then_some(credential)
    }

    pub fn save(request: &Request, credential: &Credential) {
        if let (Some(entry), Ok(secret)) = (entry(request), serde_json::to_string(credential)) {
            let _ = entry.set_password(&secret);
        }
    }

    pub fn erase(request: &Request) {
        if load(request).is_some_and(|saved| matches_password(request, &saved))
            && let Some(entry) = entry(request)
        {
            let _ = entry.delete_credential();
        }
    }
}

// No keyring: only the credential the sign-in dialog passes.
#[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
mod keyring {
    use super::{Credential, Request};

    pub fn load(_request: &Request) -> Option<Credential> {
        None
    }

    pub fn save(_request: &Request, _credential: &Credential) {}

    pub fn erase(_request: &Request) {}
}

#[cfg(test)]
mod tests {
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
        let parsed = request(
            "protocol=https\nhost=github.com\nwwwauth[]=Basic realm=\"GitHub\"\n\nignored=1\n",
        );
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
}
