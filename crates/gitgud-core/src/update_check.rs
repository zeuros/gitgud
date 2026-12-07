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
    /// Flathub updates it: only the release page applies.
    Flatpak,
    /// A dev build, a tarball: only the release page applies.
    Other,
}

impl Target {
    /// The running build's target. On Linux it asks rpm and dpkg which owns the executable: run it off the UI thread.
    pub fn running() -> Self {
        let arm = cfg!(target_arch = "aarch64");
        if cfg!(target_os = "windows") {
            return Self::Windows { arm };
        }
        if cfg!(target_os = "macos") {
            return Self::MacOs { arm };
        }
        if std::path::Path::new("/.flatpak-info").exists() {
            return Self::Flatpak;
        }
        if std::env::var_os("APPIMAGE").is_some() {
            return Self::LinuxAppImage { arm };
        }
        let Ok(executable) = std::env::current_exe() else {
            return Self::Other;
        };
        let owns_executable = |program: &str, flag: &str| {
            std::process::Command::new(program)
                .arg(flag)
                .arg(&executable)
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .status()
                .is_ok_and(|status| status.success())
        };
        if owns_executable("rpm", "-qf") {
            Self::LinuxRpm { arm }
        } else if owns_executable("dpkg", "-S") {
            Self::LinuxDeb { arm }
        } else {
            Self::Other
        }
    }

    /// The package format's name, for issue reports; `None` when unknown.
    pub fn package_format(&self) -> Option<&'static str> {
        match self {
            Self::Windows { .. } | Self::MacOs { .. } | Self::Other => None,
            Self::Flatpak => Some("Flatpak"),
            Self::LinuxAppImage { .. } => Some("AppImage"),
            Self::LinuxRpm { .. } => Some("rpm"),
            Self::LinuxDeb { .. } => Some("deb"),
        }
    }
}

/// What is kept between runs: when the last check ran, and the newer release it found.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct UpdateCheckState {
    pub last_checked_at: Option<SystemTime>,
    pub release: Option<Release>,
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
        Target::Flatpak | Target::Other => return &release.url,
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
mod tests;
