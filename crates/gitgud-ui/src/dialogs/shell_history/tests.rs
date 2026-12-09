use std::path::PathBuf;
use std::time::SystemTime;

use super::*;

fn record(args: &[&str]) -> CommandRecord {
    CommandRecord {
        args: args.iter().map(|arg| arg.to_string()).collect(),
        cwd: PathBuf::from("/repo"),
        timestamp: SystemTime::now(),
        success: true,
    }
}

#[test]
fn quotes_arguments_a_shell_would_split() {
    assert_eq!(
        command_line(&record(&["commit", "-m", "it's done", ""])),
        r"git commit -m 'it'\''s done' ''"
    );
    assert_eq!(
        command_line(&record(&["push", "origin", "main:main"])),
        "git push origin main:main"
    );
}
