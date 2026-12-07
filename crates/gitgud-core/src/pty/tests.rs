use super::*;
use std::time::{Duration, Instant};

fn run(program: &str, args: &[&str]) -> (PtySessions, PtyId) {
    let sessions = PtySessions::new(|| {});
    let id = sessions
        .spawn(SpawnOptions {
            program: program.into(),
            args: args.iter().map(|arg| arg.to_string()).collect(),
            cwd: std::env::temp_dir(),
            env: vec![("GITGUD_TEST".into(), "value".into())],
            cols: 40,
            rows: 5,
        })
        .unwrap();
    (sessions, id)
}

fn wait_for_exit(sessions: &PtySessions, id: PtyId) -> PtyInfo {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let info = sessions
            .list()
            .into_iter()
            .find(|info| info.id == id)
            .unwrap();
        if !info.is_running || Instant::now() > deadline {
            return info;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn keeps_the_program_output_on_its_screen() {
    let (sessions, id) = run("sh", &["-c", "printf 'hi %s' \"$GITGUD_TEST\""]);
    wait_for_exit(&sessions, id);
    let text = sessions.with_screen(id, |screen| screen.text()).unwrap();
    assert_eq!(text, "hi value");
}

#[test]
fn reports_the_exit_code() {
    let (sessions, id) = run("sh", &["-c", "exit 3"]);
    let info = wait_for_exit(&sessions, id);
    assert!(!info.is_running);
    assert_eq!(info.exit_code, Some(3));
}

#[test]
fn writes_input_and_kills() {
    let (sessions, id) = run("cat", &[]);
    sessions.write(id, b"typed\r");
    let deadline = Instant::now() + Duration::from_secs(10);
    while !sessions
        .with_screen(id, |screen| screen.text())
        .unwrap()
        .contains("typed")
    {
        assert!(Instant::now() < deadline, "cat didn't echo the input");
        std::thread::sleep(Duration::from_millis(20));
    }

    sessions.resize(id, 60, 10);
    assert_eq!(
        sessions.with_screen(id, |screen| screen.term.columns()),
        Some(60)
    );

    sessions.kill(id);
    assert!(!wait_for_exit(&sessions, id).is_running);
    sessions.remove(id);
    assert!(sessions.list().is_empty());
    assert!(sessions.with_screen(id, |_| ()).is_none());
}
