use super::*;
use crate::settings::DEFAULT_EDITOR_COMMAND;

#[test]
fn fills_the_placeholders_keeping_paths_with_spaces_in_one_argument() {
    assert_eq!(
        editor_command_args(DEFAULT_EDITOR_COMMAND, "/repo/my file.ts", 12),
        ["code", "-g", "/repo/my file.ts:12"]
    );
    assert_eq!(
        editor_command_args("idea --line {line} {file}", "/a.ts", 3),
        ["idea", "--line", "3", "/a.ts"]
    );
    assert_eq!(
        editor_command_args(r#""/opt/My Editor/bin/edit" '+{line}' {file}"#, "/a.ts", 3),
        ["/opt/My Editor/bin/edit", "+3", "/a.ts"]
    );
}

#[test]
fn an_unclosed_quote_stays_in_its_argument() {
    assert_eq!(split_arguments(r#"edit "{file}"#), ["edit", "\"{file}"]);
    assert!(split_arguments("   ").is_empty());
}
