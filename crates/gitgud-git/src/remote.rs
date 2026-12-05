//! Remotes and their fetch urls (`git remote -v`).

use crate::{Git, Result};

#[derive(Clone, Debug, PartialEq)]
pub struct Remote {
    pub name: String,
    pub url: String,
}

pub fn remotes(git: &Git) -> Result<Vec<Remote>> {
    Ok(parse_remotes(&git.run(&["remote", "-v"])?))
}

/// One remote per `name\turl (fetch)` line; push lines are skipped.
pub fn parse_remotes(output: &str) -> Vec<Remote> {
    output
        .lines()
        .filter_map(|line| {
            let (name, url) = line.strip_suffix(" (fetch)")?.split_once('\t')?;
            let is_name = !name.is_empty() && !name.contains(char::is_whitespace);
            is_name.then(|| Remote {
                name: name.to_string(),
                url: url.to_string(),
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::branch::tests::test_repo;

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
        let (_dir, git) = test_repo();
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
}
