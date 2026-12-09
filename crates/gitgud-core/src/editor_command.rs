//! The user's editor command as program and arguments, its `{file}` and `{line}` filled in.

/// `code -g "{file}:{line}"` gives `["code", "-g", "/repo/a b.rs:12"]`: placeholders are filled after splitting, so a
/// path with spaces stays one argument.
pub fn editor_command_args(command: &str, file: &str, line: usize) -> Vec<String> {
    split_arguments(command)
        .into_iter()
        .map(|argument| {
            argument
                .replace("{file}", file)
                .replace("{line}", &line.to_string())
        })
        .collect()
}

/// Splits on whitespace, a quoted argument (`"…"` or `'…'`) kept whole without its quotes.
fn split_arguments(command: &str) -> Vec<String> {
    let mut arguments = Vec::new();
    let mut rest = command.trim_start();
    while let Some(first) = rest.chars().next() {
        let quoted_end = matches!(first, '"' | '\'')
            .then(|| rest[1..].find(first))
            .flatten();
        let (argument, after) = match quoted_end {
            Some(end) => (&rest[1..=end], &rest[end + 2..]),
            None => {
                let end = rest.find(char::is_whitespace).unwrap_or(rest.len());
                (&rest[..end], &rest[end..])
            }
        };
        arguments.push(argument.to_string());
        rest = after.trim_start();
    }
    arguments
}

#[cfg(test)]
mod tests;
