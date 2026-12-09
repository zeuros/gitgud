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
