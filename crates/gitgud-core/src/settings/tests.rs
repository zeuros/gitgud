use super::*;

#[test]
fn missing_file_gives_the_defaults() {
    let directory = tempfile::tempdir().unwrap();
    let settings = Settings::load_from(&directory.path().join("settings.json")).unwrap();
    assert_eq!(settings, Settings::default());
    assert_eq!(settings.auto_fetch_interval(), Duration::from_secs(300));
}

#[test]
fn saved_settings_load_back() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("nested").join("settings.json");
    let settings = Settings {
        theme: Theme::Ember,
        zoom_factor: 1.25,
        editor_command: "code -g {file}:{line}".into(),
        ..Settings::default()
    };
    settings.save_to(&path).unwrap();
    assert_eq!(Settings::load_from(&path).unwrap(), settings);
}

#[test]
fn missing_fields_take_their_default() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("settings.json");
    std::fs::write(&path, r#"{"theme":"forest"}"#).unwrap();
    let settings = Settings::load_from(&path).unwrap();
    assert_eq!(settings.theme, Theme::Forest);
    assert_eq!(settings.editor_command, DEFAULT_EDITOR_COMMAND);
    assert_eq!(settings.log_commit_count, DEFAULT_LOG_COMMIT_COUNT);
}

#[test]
fn unknown_theme_falls_back_to_the_system_one() {
    let settings: Settings = serde_json::from_str(r#"{"theme":"retired"}"#).unwrap();
    assert_eq!(settings.theme, Theme::System);
}

#[test]
fn corrupt_file_is_an_error() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("settings.json");
    std::fs::write(&path, "{").unwrap();
    assert!(Settings::load_from(&path).is_err());
}
