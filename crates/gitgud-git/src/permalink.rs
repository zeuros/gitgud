//! Web links to a remote's repository and to lines of a file.

/// The repository's web page from a remote url: `git@github.com:user/repo.git`, `ssh://git@host:22/user/repo`,
/// `https://token@host/user/repo.git` give `https://host/user/repo`; `None` for a local path.
pub fn remote_web_url(remote_url: &str) -> Option<String> {
    let url = remote_url.trim();
    let url = url
        .strip_suffix(".git/")
        .or_else(|| url.strip_suffix(".git"))
        .unwrap_or(url);
    let url = url.strip_suffix('/').unwrap_or(url);
    scp_like_web_url(url).or_else(|| standard_web_url(url))
}

/// `user@host:path`
fn scp_like_web_url(url: &str) -> Option<String> {
    let (host, path) = without_user(url).split_once(':')?;
    if host.is_empty() || host.contains('/') || path.is_empty() || path.starts_with("//") {
        return None;
    }
    Some(format!("https://{host}/{path}"))
}

/// `scheme://[user@]host[:port]/path`
fn standard_web_url(url: &str) -> Option<String> {
    let after_scheme = ["https://", "http://", "ssh://", "git://"]
        .iter()
        .find_map(|scheme| url.strip_prefix(scheme))?;
    let host_and_path = without_user(after_scheme);
    let host_end = host_and_path.find([':', '/'])?;
    let (host, rest) = host_and_path.split_at(host_end);
    let path = match rest.strip_prefix(':') {
        Some(port_and_path) => {
            let (port, path) = port_and_path.split_once('/')?;
            if port.is_empty() || !port.bytes().all(|byte| byte.is_ascii_digit()) {
                return None;
            }
            path
        }
        None => &rest[1..],
    };
    if host.is_empty() || path.is_empty() {
        return None;
    }
    Some(format!("https://{host}/{path}"))
}

/// Drops a leading `user@` (anything before the first `@` with no `/`).
fn without_user(url: &str) -> &str {
    match url.split_once('@') {
        Some((user, rest)) if !user.is_empty() && !user.contains('/') => rest,
        _ => url,
    }
}

/// Link to lines `start..=end` of a file at a commit, in the format of the host.
pub fn permalink(web_url: &str, sha: &str, path: &str, start: u32, end: u32) -> String {
    let encoded_path = path
        .split('/')
        .map(encode_uri_component)
        .collect::<Vec<_>>()
        .join("/");
    let is_single_line = start == end;
    if web_url.contains("gitlab") {
        let range = if is_single_line {
            String::new()
        } else {
            format!("-{end}")
        };
        format!("{web_url}/-/blob/{sha}/{encoded_path}#L{start}{range}")
    } else if web_url.contains("bitbucket") {
        let range = if is_single_line {
            String::new()
        } else {
            format!(":{end}")
        };
        format!("{web_url}/src/{sha}/{encoded_path}#lines-{start}{range}")
    } else {
        let range = if is_single_line {
            String::new()
        } else {
            format!("-L{end}")
        };
        format!("{web_url}/blob/{sha}/{encoded_path}#L{start}{range}")
    }
}

/// Percent-encodes as JavaScript's `encodeURIComponent`.
fn encode_uri_component(text: &str) -> String {
    let mut encoded = String::with_capacity(text.len());
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || b"-_.!~*'()".contains(&byte) {
            encoded.push(byte as char);
        } else {
            encoded.push_str(&format!("%{byte:02X}"));
        }
    }
    encoded
}

#[cfg(test)]
mod tests {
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
}
