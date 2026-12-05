//! Latest GitHub release against the running version.

use std::time::{Duration, SystemTime};

use serde::{Deserialize, Serialize};

pub const LATEST_RELEASE_URL: &str = "https://api.github.com/repos/zeuros/gitgud/releases/latest";
/// A check isn't repeated within this time.
pub const CHECK_INTERVAL: Duration = Duration::from_secs(24 * 60 * 60);

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Asset {
    pub name: String,
    pub browser_download_url: String,
}

/// A release newer than the running version.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Release {
    pub version: String,
    pub url: String,
    pub assets: Vec<Asset>,
}

#[derive(Deserialize)]
struct GithubRelease {
    tag_name: String,
    html_url: String,
    #[serde(default)]
    assets: Vec<Asset>,
}

/// What the running build is, to pick its package among a release's assets.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Target {
    Windows {
        arm: bool,
    },
    MacOs {
        arm: bool,
    },
    LinuxAppImage {
        arm: bool,
    },
    LinuxRpm {
        arm: bool,
    },
    LinuxDeb {
        arm: bool,
    },
    /// A dev build, a tarball, a Flatpak: only the release page applies.
    Other,
}

/// True when a check is due: never done, or done at least a day ago.
pub fn is_check_due(last_checked_at: Option<SystemTime>, now: SystemTime) -> bool {
    match last_checked_at {
        None => true,
        Some(checked_at) => now
            .duration_since(checked_at)
            .is_ok_and(|elapsed| elapsed >= CHECK_INTERVAL),
    }
}

/// The latest release if it is newer than `current_version`; errors when offline or on a bad answer.
pub fn check_for_update(current_version: &str) -> Result<Option<Release>, ureq::Error> {
    let github: GithubRelease = ureq::get(LATEST_RELEASE_URL)
        .header("User-Agent", "gitgud")
        .header("Accept", "application/vnd.github+json")
        .call()?
        .body_mut()
        .read_json()?;
    Ok(newer_release(github, current_version))
}

fn newer_release(github: GithubRelease, current_version: &str) -> Option<Release> {
    let version = github.tag_name.trim_start_matches('v').to_string();
    is_newer(&version, current_version).then_some(Release {
        version,
        url: github.html_url,
        assets: github.assets,
    })
}

/// Where to send the user: the asset for their package, else the release page.
pub fn download_url<'a>(release: &'a Release, target: &Target) -> &'a str {
    let pick = |arm: bool, arm_name: &str, x86_name: &str| {
        if arm { arm_name } else { x86_name }.to_string()
    };
    // Tauri bundle names, e.g. GitGud_2.6.0_amd64.deb, GitGud-2.6.0-1.x86_64.rpm, GitGud_2.6.0_x64-setup.exe
    let suffix = match target {
        Target::Windows { arm } => format!("_{}-setup.exe", pick(*arm, "arm64", "x64")),
        Target::MacOs { arm } => format!("_{}.dmg", pick(*arm, "aarch64", "x64")),
        Target::LinuxAppImage { arm } => format!("_{}.AppImage", pick(*arm, "aarch64", "amd64")),
        Target::LinuxRpm { arm } => format!(".{}.rpm", pick(*arm, "aarch64", "x86_64")),
        Target::LinuxDeb { arm } => format!("_{}.deb", pick(*arm, "arm64", "amd64")),
        Target::Other => return &release.url,
    };
    release
        .assets
        .iter()
        .find(|asset| asset.name.ends_with(&suffix))
        .map_or(release.url.as_str(), |asset| {
            asset.browser_download_url.as_str()
        })
}

fn version_parts(version: &str) -> Vec<u64> {
    version
        .split('.')
        .map(|part| {
            let digits: String = part.chars().take_while(char::is_ascii_digit).collect();
            digits.parse().unwrap_or(0)
        })
        .collect()
}

/// Compares dotted versions part by part; a pre-release suffix on a part is ignored.
pub fn is_newer(latest: &str, current: &str) -> bool {
    let (mut latest, mut current) = (version_parts(latest), version_parts(current));
    let length = latest.len().max(current.len());
    latest.resize(length, 0);
    current.resize(length, 0);
    latest > current
}

#[cfg(test)]
mod tests {
    use super::*;

    fn release(assets: &[&str]) -> Release {
        Release {
            version: "2.6.0".into(),
            url: "https://github.com/zeuros/gitgud/releases/tag/v2.6.0".into(),
            assets: assets
                .iter()
                .map(|name| Asset {
                    name: (*name).into(),
                    browser_download_url: format!("https://download/{name}"),
                })
                .collect(),
        }
    }

    fn github(tag_name: &str) -> GithubRelease {
        GithubRelease {
            tag_name: tag_name.into(),
            html_url: "page".into(),
            assets: vec![],
        }
    }

    #[test]
    fn compares_versions_numerically() {
        assert!(is_newer("2.6.0", "2.5.9"));
        assert!(is_newer("2.10.0", "2.9.0"));
        assert!(is_newer("3.0.0", "2.99.99"));
        assert!(!is_newer("2.5.0", "2.5.0"));
        assert!(!is_newer("2.4.9", "2.5.0"));
        assert!(!is_newer("2.5", "2.5.0"));
    }

    #[test]
    fn a_tag_with_v_prefix_and_newer_version_is_a_release() {
        assert_eq!(
            newer_release(github("v2.6.0"), "2.5.0").unwrap().version,
            "2.6.0"
        );
    }

    #[test]
    fn the_current_version_is_not_an_update() {
        assert!(newer_release(github("v2.5.0"), "2.5.0").is_none());
    }

    #[test]
    fn picks_the_asset_for_the_package() {
        let release = release(&[
            "GitGud_2.6.0_amd64.deb",
            "GitGud-2.6.0-1.x86_64.rpm",
            "GitGud_2.6.0_arm64.deb",
            "GitGud_2.6.0_x64-setup.exe",
            "GitGud_2.6.0_aarch64.dmg",
            "GitGud_2.6.0_amd64.AppImage",
        ]);
        let url = |target| download_url(&release, &target).to_string();
        assert_eq!(
            url(Target::LinuxDeb { arm: false }),
            "https://download/GitGud_2.6.0_amd64.deb"
        );
        assert_eq!(
            url(Target::LinuxDeb { arm: true }),
            "https://download/GitGud_2.6.0_arm64.deb"
        );
        assert_eq!(
            url(Target::LinuxRpm { arm: false }),
            "https://download/GitGud-2.6.0-1.x86_64.rpm"
        );
        assert_eq!(
            url(Target::Windows { arm: false }),
            "https://download/GitGud_2.6.0_x64-setup.exe"
        );
        assert_eq!(
            url(Target::MacOs { arm: true }),
            "https://download/GitGud_2.6.0_aarch64.dmg"
        );
        assert_eq!(
            url(Target::LinuxAppImage { arm: false }),
            "https://download/GitGud_2.6.0_amd64.AppImage"
        );
    }

    #[test]
    fn falls_back_to_the_release_page() {
        let release = release(&["GitGud_2.6.0_amd64.deb"]);
        assert_eq!(download_url(&release, &Target::Other), release.url);
        assert_eq!(
            download_url(&release, &Target::MacOs { arm: false }),
            release.url
        );
    }

    #[test]
    fn a_check_is_due_once_a_day() {
        let now = SystemTime::now();
        assert!(is_check_due(None, now));
        assert!(!is_check_due(Some(now - Duration::from_secs(3600)), now));
        assert!(is_check_due(Some(now - CHECK_INTERVAL), now));
    }
}
