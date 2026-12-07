use super::*;

#[test]
fn recent_folders_gone_from_the_disk_are_missing() {
    let existing = std::env::temp_dir();
    let gone = existing.join("gitgud-welcome-test-no-such-folder");
    assert_eq!(missing_folders(&[existing, gone.clone()]), [gone]);
}

#[test]
fn a_repository_is_named_after_its_folder() {
    assert_eq!(folder_name(Path::new("/home/me/projects/gitgud")), "gitgud");
    assert_eq!(
        folder_name(Path::new("/home/me/projects/gitgud/")),
        "gitgud"
    );
    assert_eq!(folder_name(Path::new("/")), "/");
}

#[test]
fn a_folder_outside_a_repository_is_not_found() {
    let lookup = lookup_folder(PathBuf::from("/"));
    assert_eq!(lookup.found, None);
}
