//! Claude Code's transcripts: `<config dir>/projects/<cwd, each non-alphanumeric character as '-'>/<session id>.jsonl`.
//! Read in chunks of the lines added since the last one; searched for words; titled by Claude.

use std::fs;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::time::UNIX_EPOCH;

use memchr::memmem;
use serde_json::Value;

const SNIPPET_CHARS_BEFORE: usize = 30;
const SNIPPET_CHARS_AFTER: usize = 80;
const MAX_MATCHES: usize = 50;
/// Of a tool's output, the agent view shows the start.
const MAX_RESULT_CHARS: usize = 2000;

/// Bumped by each search: a running search stops once a newer one starts.
static SEARCH_GENERATION: AtomicU64 = AtomicU64::new(0);

/// The folder name Claude Code gives a cwd's transcripts.
pub fn claude_project_dir_name(cwd: &str) -> String {
    cwd.chars()
        .map(|character| {
            if character.is_ascii_alphanumeric() {
                character
            } else {
                '-'
            }
        })
        .collect()
}

/// When the file last changed, in ms since the epoch.
pub fn modified_ms(path: &Path) -> Option<u64> {
    let modified = fs::metadata(path).ok()?.modified().ok()?;
    Some(modified.duration_since(UNIX_EPOCH).ok()?.as_millis() as u64)
}

/// A transcript with the words searched, around their first occurrence.
#[derive(Clone, Debug, PartialEq)]
pub struct TranscriptMatch {
    pub path: PathBuf,
    pub modified_ms: u64,
    pub title: Option<String>,
    pub before: String,
    pub matched: String,
    pub after: String,
}

/// Starts a search: the returned check stays true until a newer search starts.
pub fn begin_search() -> impl Fn() -> bool + Send + Sync + 'static {
    let generation = SEARCH_GENERATION.fetch_add(1, Ordering::SeqCst) + 1;
    move || SEARCH_GENERATION.load(Ordering::SeqCst) == generation
}

/// Searches the prompts and answers of the transcripts (`*.jsonl`) in `dirs`, ignoring case, the most recently
/// modified first. Calls `on_match` with each match as found, until it returns false, `keep_going` does, or
/// `MAX_MATCHES` were found. Returns the number of matches sent.
pub fn search(
    dirs: &[PathBuf],
    query: &str,
    keep_going: &(dyn Fn() -> bool + Sync),
    on_match: &(dyn Fn(TranscriptMatch) -> bool + Sync),
) -> usize {
    let query = query.trim().to_lowercase();
    if query.is_empty() {
        return 0;
    }

    let mut files: Vec<(PathBuf, u64)> = dirs
        .iter()
        .flat_map(|dir| fs::read_dir(dir).into_iter().flatten().flatten())
        .filter(|entry| entry.file_name().to_string_lossy().ends_with(".jsonl"))
        .map(|entry| {
            let path = entry.path();
            let modified_ms = modified_ms(&path).unwrap_or(0);
            (path, modified_ms)
        })
        .collect();
    files.sort_by_key(|(_, modified_ms)| std::cmp::Reverse(*modified_ms));

    // Threads take the next file, the newest first.
    let next_file = AtomicUsize::new(0);
    let match_count = Mutex::new(0);
    let sent_count = AtomicUsize::new(0);
    let threads = std::thread::available_parallelism()
        .map_or(4, |count| count.get())
        .min(8);
    std::thread::scope(|scope| {
        for _ in 0..threads {
            scope.spawn(|| {
                loop {
                    let Some((path, modified_ms)) =
                        files.get(next_file.fetch_add(1, Ordering::Relaxed))
                    else {
                        return;
                    };
                    if !keep_going() || *lock(&match_count) >= MAX_MATCHES {
                        return;
                    }
                    let Some((title, (before, matched, after))) = search_file(path, &query) else {
                        continue;
                    };
                    let mut count = lock(&match_count);
                    if *count >= MAX_MATCHES || !keep_going() {
                        return;
                    }
                    *count += 1;
                    let found = TranscriptMatch {
                        path: path.clone(),
                        modified_ms: *modified_ms,
                        title,
                        before,
                        matched,
                        after,
                    };
                    if on_match(found) {
                        sent_count.fetch_add(1, Ordering::Relaxed);
                    } else {
                        *count = MAX_MATCHES;
                    }
                }
            });
        }
    });
    sent_count.into_inner()
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|poison| poison.into_inner())
}

/// A tool call, with its result once a later line brings it.
#[derive(Clone, Debug, PartialEq)]
pub struct ToolCall {
    pub id: String,
    pub name: String,
    /// The input that says what it does: the command run, the file read…
    pub summary: String,
    pub result: Option<ToolResult>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ToolResult {
    /// The start of the tool's output.
    pub text: String,
    pub is_error: bool,
}

/// What the agent view shows of a transcript.
#[derive(Clone, Debug, PartialEq)]
pub enum TranscriptEntry {
    Prompt(String),
    Text(String),
    Tool(ToolCall),
}

/// What a transcript line holds: an entry, or the result of a tool from an earlier line.
#[derive(Clone, Debug, PartialEq)]
pub enum ChunkEntry {
    Entry(TranscriptEntry),
    Result { tool_id: String, result: ToolResult },
}

/// The lines of a transcript from a byte on.
#[derive(Clone, Debug, PartialEq)]
pub struct TranscriptChunk {
    pub entries: Vec<ChunkEntry>,
    pub title: Option<String>,
    /// Where the next chunk starts: after the last complete line.
    pub next_byte: u64,
    /// The file is shorter than the byte asked (rewritten): read from its start.
    pub restarted: bool,
}

/// A transcript as read so far.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Transcript {
    pub title: Option<String>,
    pub entries: Vec<TranscriptEntry>,
    /// Where the next chunk starts.
    pub next_byte: u64,
}

impl Transcript {
    /// Adds the chunk's lines: a tool's result goes on its tool.
    pub fn append(&mut self, chunk: TranscriptChunk) {
        if chunk.restarted {
            *self = Transcript::default();
        }
        for entry in chunk.entries {
            match entry {
                ChunkEntry::Entry(entry) => self.entries.push(entry),
                // Results come soon after their tool: searched from the end.
                ChunkEntry::Result { tool_id, result } => {
                    let tool = self.entries.iter_mut().rev().find_map(|entry| match entry {
                        TranscriptEntry::Tool(tool) if tool.id == tool_id => Some(tool),
                        _ => None,
                    });
                    if let Some(tool) = tool {
                        tool.result = Some(result);
                    }
                }
            }
        }
        if chunk.title.is_some() {
            self.title = chunk.title;
        }
        self.next_byte = chunk.next_byte;
    }
}

/// Reads the transcript at `path` from `from_byte` on, up to its last complete line.
pub fn read_chunk(path: &Path, from_byte: u64) -> std::io::Result<TranscriptChunk> {
    let mut file = fs::File::open(path)?;
    let restarted = file.metadata()?.len() < from_byte;
    let start = if restarted { 0 } else { from_byte };
    file.seek(SeekFrom::Start(start))?;
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes)?;
    Ok(parse_chunk(&bytes, start, restarted))
}

/// Claude's title of each transcript at `paths`, `None` when it has none yet or can't be read.
pub fn titles(paths: &[PathBuf]) -> Vec<Option<String>> {
    paths
        .iter()
        .map(|path| fs::read(path).ok().and_then(|bytes| title(&bytes)))
        .collect()
}

pub fn parse_chunk(bytes: &[u8], start: u64, restarted: bool) -> TranscriptChunk {
    // The line being written is read with the next chunk.
    let complete = memchr::memrchr(b'\n', bytes).map_or(0, |index| index + 1);
    let mut chunk = TranscriptChunk {
        entries: Vec::new(),
        title: None,
        next_byte: start + complete as u64,
        restarted,
    };
    for line in bytes[..complete].split(|byte| *byte == b'\n') {
        if let Ok(entry) = serde_json::from_slice::<Value>(line) {
            add_line(&mut chunk, &entry);
        }
    }
    chunk
}

fn add_line(chunk: &mut TranscriptChunk, line: &Value) {
    if line["isSidechain"].as_bool() == Some(true) {
        return;
    }
    let kind = line["type"].as_str().unwrap_or_default();
    if kind == "ai-title" {
        if let Some(title) = line["aiTitle"].as_str() {
            chunk.title = Some(title.to_string());
        }
        return;
    }
    let is_user = match kind {
        "user" => true,
        "assistant" => false,
        _ => return,
    };
    let content = &line["message"]["content"];
    if let Some(text) = content.as_str() {
        chunk
            .entries
            .extend(text_entry(text, is_user).map(ChunkEntry::Entry));
        return;
    }
    for block in content.as_array().into_iter().flatten() {
        let entry = match block["type"].as_str() {
            Some("text") => block["text"]
                .as_str()
                .and_then(|text| text_entry(text, is_user))
                .map(ChunkEntry::Entry),
            Some("tool_use") => block["id"].as_str().map(|id| {
                ChunkEntry::Entry(TranscriptEntry::Tool(ToolCall {
                    id: id.to_string(),
                    name: block["name"].as_str().unwrap_or("Tool").to_string(),
                    summary: tool_summary(&block["input"]),
                    result: None,
                }))
            }),
            Some("tool_result") => {
                block["tool_use_id"]
                    .as_str()
                    .map(|tool_id| ChunkEntry::Result {
                        tool_id: tool_id.to_string(),
                        result: ToolResult {
                            text: result_text(&block["content"])
                                .chars()
                                .take(MAX_RESULT_CHARS)
                                .collect(),
                            is_error: block["is_error"].as_bool() == Some(true),
                        },
                    })
            }
            _ => None,
        };
        chunk.entries.extend(entry);
    }
}

/// A prompt the user wrote (not a tag Claude Code adds: command output, reminders), or an answer.
fn text_entry(text: &str, is_user: bool) -> Option<TranscriptEntry> {
    let text = text.trim();
    if text.is_empty() || (is_user && text.starts_with('<')) {
        return None;
    }
    let text = text.to_string();
    Some(if is_user {
        TranscriptEntry::Prompt(text)
    } else {
        TranscriptEntry::Text(text)
    })
}

/// The input that says what a tool call does: the command run, the file read…
fn tool_summary(input: &Value) -> String {
    let value = ["command", "file_path", "pattern", "url", "description"]
        .iter()
        .find_map(|key| input[key].as_str())
        .or_else(|| input.as_object()?.values().find_map(Value::as_str));
    value
        .and_then(|value| value.lines().next())
        .unwrap_or_default()
        .to_string()
}

fn result_text(content: &Value) -> String {
    match content {
        Value::String(text) => text.clone(),
        Value::Array(blocks) => blocks
            .iter()
            .map(|block| block["text"].as_str().unwrap_or_default())
            .collect::<Vec<_>>()
            .join("\n"),
        _ => String::new(),
    }
}

/// The transcript's title and the first prompt or answer holding `query` (lowercase), split around it.
fn search_file(path: &Path, query: &str) -> Option<(Option<String>, (String, String, String))> {
    let bytes = fs::read(path).ok()?;
    let query_chars: Vec<char> = query.chars().collect();
    let found = lines_holding(&bytes, query)
        .filter_map(|line| serde_json::from_slice::<Value>(line).ok())
        .find_map(|entry| {
            texts(&entry)
                .into_iter()
                .find_map(|text| split_around(&text, &query_chars))
        })?;
    Some((title(&bytes), found))
}

/// The lines of `bytes` holding `query` (lowercase), ignoring case. An ASCII query is found in the bytes directly,
/// without decoding the lines that don't hold it.
fn lines_holding<'a>(bytes: &'a [u8], query: &str) -> Box<dyn Iterator<Item = &'a [u8]> + 'a> {
    if !query.is_ascii() {
        let query = query.to_string();
        return Box::new(bytes.split(|byte| *byte == b'\n').filter(move |line| {
            String::from_utf8_lossy(line)
                .to_lowercase()
                .contains(&query)
        }));
    }

    let lowered = bytes.to_ascii_lowercase();
    let finder = memmem::Finder::new(query.as_bytes()).into_owned();
    let mut searched_to = 0;
    Box::new(std::iter::from_fn(move || {
        let hit = searched_to + finder.find(&lowered[searched_to..])?;
        let (start, end) = line_bounds(bytes, hit);
        searched_to = (end + 1).min(bytes.len());
        Some(&bytes[start..end])
    }))
}

fn line_bounds(bytes: &[u8], position: usize) -> (usize, usize) {
    let start = memchr::memrchr(b'\n', &bytes[..position]).map_or(0, |index| index + 1);
    let end =
        memchr::memchr(b'\n', &bytes[position..]).map_or(bytes.len(), |index| position + index);
    (start, end)
}

/// The last title Claude Code gave the session.
pub fn title(bytes: &[u8]) -> Option<String> {
    let position = memmem::rfind(bytes, b"\"ai-title\"")?;
    let (start, end) = line_bounds(bytes, position);
    let entry: Value = serde_json::from_slice(&bytes[start..end]).ok()?;
    entry["aiTitle"].as_str().map(String::from)
}

/// The prompt or answer texts of a transcript line, as the agent view shows them.
fn texts(entry: &Value) -> Vec<String> {
    let is_message = matches!(entry["type"].as_str(), Some("user" | "assistant"));
    if !is_message || entry["isSidechain"].as_bool() == Some(true) {
        return Vec::new();
    }
    let content = &entry["message"]["content"];
    let texts = match content.as_str() {
        Some(text) => vec![text.to_string()],
        None => content
            .as_array()
            .into_iter()
            .flatten()
            .filter(|block| block["type"] == "text")
            .filter_map(|block| block["text"].as_str().map(String::from))
            .collect(),
    };
    // Tag-prefixed user texts are what Claude Code adds (command output, reminders).
    texts
        .into_iter()
        .filter(|text| !text.trim_start().starts_with('<'))
        .collect()
}

fn split_around(text: &str, query: &[char]) -> Option<(String, String, String)> {
    let chars: Vec<char> = text
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .collect();
    let lowered: Vec<char> = chars
        .iter()
        .map(|character| character.to_lowercase().next().unwrap_or(*character))
        .collect();
    let start = lowered
        .windows(query.len())
        .position(|window| window == query)?;
    let end = start + query.len();
    let before_start = start.saturating_sub(SNIPPET_CHARS_BEFORE);
    let after_end = (end + SNIPPET_CHARS_AFTER).min(chars.len());
    let before = format!(
        "{}{}",
        if before_start > 0 { "…" } else { "" },
        chars[before_start..start].iter().collect::<String>()
    );
    let after = format!(
        "{}{}",
        chars[end..after_end].iter().collect::<String>(),
        if after_end < chars.len() { "…" } else { "" }
    );
    Some((before, chars[start..end].iter().collect(), after))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn query(text: &str) -> Vec<char> {
        text.chars().flat_map(char::to_lowercase).collect()
    }

    fn found_lines<'a>(bytes: &'a [u8], query: &str) -> Vec<&'a str> {
        lines_holding(bytes, query)
            .map(|line| std::str::from_utf8(line).unwrap())
            .collect()
    }

    fn lines(values: &[Value]) -> String {
        values.iter().map(|line| format!("{line}\n")).collect()
    }

    fn prompt(text: &str) -> ChunkEntry {
        ChunkEntry::Entry(TranscriptEntry::Prompt(text.into()))
    }

    fn tool(id: &str, name: &str, summary: &str) -> ToolCall {
        ToolCall {
            id: id.into(),
            name: name.into(),
            summary: summary.into(),
            result: None,
        }
    }

    fn failing_result() -> ToolResult {
        ToolResult {
            text: "1 failing".into(),
            is_error: true,
        }
    }

    #[test]
    fn project_dir_name_replaces_each_non_alphanumeric_character_with_a_dash() {
        assert_eq!(
            claude_project_dir_name("/home/me/.config/my_repo"),
            "-home-me--config-my-repo"
        );
    }

    #[test]
    fn splits_around_the_words_ignoring_case() {
        let (before, matched, after) =
            split_around("Fix the\n  Watcher limit", &query("watcher")).unwrap();
        assert_eq!(
            (before.as_str(), matched.as_str(), after.as_str()),
            ("Fix the ", "Watcher", " limit")
        );
    }

    #[test]
    fn finds_each_line_holding_the_words_once_ignoring_case() {
        let bytes = b"one Tauri tauri\ntwo\nthree TAURI";
        assert_eq!(
            found_lines(bytes, "tauri"),
            ["one Tauri tauri", "three TAURI"]
        );
    }

    #[test]
    fn finds_words_with_accents_ignoring_case() {
        assert_eq!(found_lines("un Été\ndeux".as_bytes(), "été"), ["un Été"]);
    }

    #[test]
    fn reads_the_last_title() {
        let bytes = b"{\"type\":\"ai-title\",\"aiTitle\":\"Old\"}\n{\"type\":\"user\"}\n{\"type\":\"ai-title\",\"aiTitle\":\"New\"}";
        assert_eq!(title(bytes).as_deref(), Some("New"));
    }

    #[test]
    fn reads_prompts_and_answers_not_tags_nor_sidechains() {
        let prompt = json!({"type": "user", "message": {"content": "hello"}});
        let tag =
            json!({"type": "user", "message": {"content": "<command-name>/x</command-name>"}});
        let answer = json!({"type": "assistant", "message": {"content": [{"type": "text", "text": "hi"}, {"type": "tool_use"}]}});
        let sidechain =
            json!({"type": "assistant", "isSidechain": true, "message": {"content": "no"}});
        assert_eq!(texts(&prompt), ["hello"]);
        assert!(texts(&tag).is_empty());
        assert_eq!(texts(&answer), ["hi"]);
        assert!(texts(&sidechain).is_empty());
    }

    #[test]
    fn reads_prompts_answers_tools_and_their_results() {
        let bytes = lines(&[
            json!({"type": "user", "message": {"content": "fix the build"}}),
            json!({"type": "assistant", "message": {"content": [
                {"type": "text", "text": "Looking."},
                {"type": "tool_use", "id": "t1", "name": "Bash", "input": {"command": "npm test\nmore"}}]}}),
            json!({"type": "user", "message": {"content": [
                {"type": "tool_result", "tool_use_id": "t1", "content": [{"type": "text", "text": "1 failing"}], "is_error": true}]}}),
            json!({"type": "ai-title", "aiTitle": "Fix the build"}),
        ]);
        let chunk = parse_chunk(bytes.as_bytes(), 0, false);
        assert_eq!(chunk.title.as_deref(), Some("Fix the build"));
        assert_eq!(chunk.next_byte, bytes.len() as u64);
        assert_eq!(
            chunk.entries,
            [
                prompt("fix the build"),
                ChunkEntry::Entry(TranscriptEntry::Text("Looking.".into())),
                ChunkEntry::Entry(TranscriptEntry::Tool(tool("t1", "Bash", "npm test"))),
                ChunkEntry::Result {
                    tool_id: "t1".into(),
                    result: failing_result()
                },
            ]
        );
    }

    #[test]
    fn skips_subagents_added_messages_and_stops_before_the_line_being_written() {
        let complete = lines(&[
            json!({"type": "user", "isSidechain": true, "message": {"content": "subagent task"}}),
            json!({"type": "user", "message": {"content": "<command-name>/clear</command-name>"}}),
            json!({"type": "user", "message": {"content": [
                {"type": "text", "text": "<system-reminder>…</system-reminder>"}, {"type": "text", "text": "and the docs"}]}}),
        ]);
        let bytes = format!("{complete}{{\"type\":\"assistant\",\"mess");
        let chunk = parse_chunk(bytes.as_bytes(), 10, false);
        assert_eq!(chunk.entries, [prompt("and the docs")]);
        assert_eq!(chunk.next_byte, 10 + complete.len() as u64);
    }

    #[test]
    fn reads_from_a_byte_on_or_from_the_start_once_rewritten() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("session.jsonl");
        let first = lines(&[json!({"type": "user", "message": {"content": "one"}})]);
        let second = lines(&[json!({"type": "user", "message": {"content": "two"}})]);
        fs::write(&path, format!("{first}{second}")).unwrap();

        let chunk = read_chunk(&path, first.len() as u64).unwrap();
        assert_eq!(chunk.entries, [prompt("two")]);
        assert!(!chunk.restarted);

        let chunk = read_chunk(&path, 10_000).unwrap();
        assert_eq!(chunk.entries.len(), 2);
        assert!(chunk.restarted);
    }

    fn first_transcript() -> Transcript {
        let mut transcript = Transcript::default();
        transcript.append(TranscriptChunk {
            title: Some("Fix the build".into()),
            next_byte: 100,
            restarted: false,
            entries: vec![
                prompt("fix the build"),
                ChunkEntry::Entry(TranscriptEntry::Tool(tool("t1", "Bash", "npm test"))),
            ],
        });
        transcript
    }

    #[test]
    fn puts_a_result_coming_in_a_later_chunk_on_its_tool_keeping_the_title() {
        let mut transcript = first_transcript();
        transcript.append(TranscriptChunk {
            title: None,
            next_byte: 150,
            restarted: false,
            entries: vec![
                ChunkEntry::Result {
                    tool_id: "t1".into(),
                    result: failing_result(),
                },
                ChunkEntry::Entry(TranscriptEntry::Text("Fixed.".into())),
            ],
        });
        assert_eq!(
            transcript,
            Transcript {
                title: Some("Fix the build".into()),
                next_byte: 150,
                entries: vec![
                    TranscriptEntry::Prompt("fix the build".into()),
                    TranscriptEntry::Tool(ToolCall {
                        result: Some(failing_result()),
                        ..tool("t1", "Bash", "npm test")
                    }),
                    TranscriptEntry::Text("Fixed.".into()),
                ],
            }
        );
    }

    #[test]
    fn starts_over_when_the_file_was_rewritten() {
        let mut transcript = first_transcript();
        transcript.append(TranscriptChunk {
            title: None,
            next_byte: 20,
            restarted: true,
            entries: vec![prompt("new")],
        });
        assert_eq!(
            transcript,
            Transcript {
                title: None,
                next_byte: 20,
                entries: vec![TranscriptEntry::Prompt("new".into())],
            }
        );
    }

    #[test]
    fn searches_the_newest_transcripts_first_and_a_newer_search_stops_it() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(
            dir.path().join("a.jsonl"),
            lines(&[json!({"type": "user", "message": {"content": "Fix the watcher limit"}})]),
        )
        .unwrap();
        fs::write(dir.path().join("b.jsonl"), "no match\n").unwrap();
        let dirs = [dir.path().to_path_buf()];

        let found = Mutex::new(Vec::new());
        let keep_going = begin_search();
        let count = search(&dirs, " WATCHER ", &keep_going, &|found_match| {
            lock(&found).push(found_match);
            true
        });
        assert_eq!(count, 1);
        let found = found.into_inner().unwrap();
        assert_eq!(
            (found[0].before.as_str(), found[0].matched.as_str()),
            ("Fix the ", "watcher")
        );

        let _newer = begin_search();
        assert!(!keep_going());
        assert_eq!(search(&dirs, "watcher", &keep_going, &|_| true), 0);
    }
}
