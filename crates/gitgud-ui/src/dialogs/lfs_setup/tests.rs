use super::*;

#[test]
fn macos_and_windows_install_with_their_package_manager() {
    assert_eq!(install_command("macos", ""), Some("brew install git-lfs"));
    assert_eq!(
        install_command("windows", ""),
        Some("winget install GitHub.GitLFS")
    );
}

#[test]
fn linux_installs_with_its_distribution_package_manager() {
    let fedora = "NAME=\"Fedora Linux\"\nID=fedora\nVERSION_ID=45\n";
    assert_eq!(
        install_command("linux", fedora),
        Some("sudo dnf install git-lfs")
    );
    let mint = "ID=linuxmint\nID_LIKE=\"ubuntu debian\"\n";
    assert_eq!(
        install_command("linux", mint),
        Some("sudo apt install git-lfs")
    );
    let tumbleweed = "ID=\"opensuse-tumbleweed\"\nID_LIKE=\"opensuse suse\"\n";
    assert_eq!(
        install_command("linux", tumbleweed),
        Some("sudo zypper install git-lfs")
    );
}

#[test]
fn an_unknown_distribution_has_no_command() {
    assert_eq!(install_command("linux", "ID=gentoo\n"), None);
    assert_eq!(install_command("linux", ""), None);
}
