use super::*;

#[test]
fn a_long_command_line_is_shortened() {
    let mut args = vec!["clean".to_string(), "-f".to_string(), "--".to_string()];
    args.extend((0..100).map(|index| format!("file{index}")));
    let error = Error::Git {
        args,
        status: Some(126),
        stderr: "Argument list too long\n".to_string(),
    };
    assert_eq!(
        error.to_string(),
        "git clean -f -- file0 file1 file2 file3 file4 … (95 more): Argument list too long"
    );
}
