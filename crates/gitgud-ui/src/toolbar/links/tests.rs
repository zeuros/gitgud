use std::path::PathBuf;
use std::time::{Duration, SystemTime};

use super::*;

fn record(args: &[&str], seconds: u64, success: bool) -> CommandRecord {
    CommandRecord {
        args: args.iter().map(|arg| arg.to_string()).collect(),
        cwd: PathBuf::from("/repo"),
        timestamp: SystemTime::UNIX_EPOCH + Duration::from_secs(seconds),
        success,
    }
}

#[test]
fn the_latest_git_commands_come_oldest_first() {
    let newest_first: Vec<CommandRecord> = (0..12)
        .rev()
        .map(|index| record(&["fetch"], index, index != 11))
        .collect();
    let lines = git_command_lines(&newest_first);
    assert_eq!(lines.len(), 10);
    assert_eq!(lines[0], "[1970-01-01T00:00:02Z] ok: git fetch");
    assert_eq!(lines[9], "[1970-01-01T00:00:11Z] failed: git fetch");
}
