use super::*;
use crate::repos::{SavedRepo, SavedRepos};

#[test]
fn saves_and_loads_a_value() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config/repos.json");
    let saved = SavedRepos {
        repos: vec![SavedRepo {
            id: "/a".into(),
            name: "a".into(),
            ..SavedRepo::default()
        }],
        selected_repo_id: Some("/a".into()),
        recent_repo_ids: vec!["/a".into()],
    };

    JsonFile::new(&path).save(&saved).unwrap();

    assert_eq!(JsonFile::new(&path).load::<SavedRepos>(), saved);
}

#[test]
fn a_missing_or_broken_file_gives_the_default() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("repos.json");

    assert_eq!(
        JsonFile::new(&path).load::<SavedRepos>(),
        SavedRepos::default()
    );

    std::fs::write(&path, "{not json").unwrap();
    assert_eq!(
        JsonFile::new(&path).load::<SavedRepos>(),
        SavedRepos::default()
    );
}

#[test]
fn an_unchanged_value_isnt_written_again() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("repos.json");
    let mut file = JsonFile::new(&path);
    file.save(&SavedRepos::default()).unwrap();
    std::fs::write(&path, "changed elsewhere").unwrap();

    file.save(&SavedRepos::default()).unwrap();

    assert_eq!(std::fs::read_to_string(&path).unwrap(), "changed elsewhere");
}
