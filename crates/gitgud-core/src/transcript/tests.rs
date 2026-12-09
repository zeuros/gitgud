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
    let tag = json!({"type": "user", "message": {"content": "<command-name>/x</command-name>"}});
    let answer = json!({"type": "assistant", "message": {"content": [{"type": "text", "text": "hi"}, {"type": "tool_use"}]}});
    let sidechain = json!({"type": "assistant", "isSidechain": true, "message": {"content": "no"}});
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
