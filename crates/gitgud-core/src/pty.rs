//! PTY sessions: programs run in a pseudo terminal, kept until they exit or are killed, whichever view shows them.
//! Each session parses its output into a terminal grid here, so it keeps its screen while no view shows it.

use alacritty_terminal::event::{Event, EventListener};
use alacritty_terminal::grid::Dimensions;
use alacritty_terminal::index::{Column, Line};
use alacritty_terminal::term::{Config, Term};
use alacritty_terminal::vte::ansi::Processor;
use portable_pty::{ChildKiller, CommandBuilder, MasterPty, PtySize, native_pty_system};
use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex, MutexGuard};

/// The terminal crate the screens are built on, for views drawing them.
pub use alacritty_terminal;

const READ_BUFFER_BYTES: usize = 16 * 1024;
const SCROLLBACK_LINES: usize = 10_000;
const MIN_COLS: u16 = 10;
const MIN_ROWS: u16 = 2;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct PtyId(pub u64);

#[derive(Clone, Debug, Default)]
pub struct SpawnOptions {
    pub program: String,
    pub args: Vec<String>,
    pub cwd: PathBuf,
    pub env: Vec<(String, String)>,
    pub cols: u16,
    pub rows: u16,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PtyInfo {
    pub id: PtyId,
    pub program: String,
    pub cwd: PathBuf,
    pub is_running: bool,
    /// The program's exit code, once it has exited.
    pub exit_code: Option<u32>,
}

/// Collects what the terminal answers the program (e.g. the cursor position), sent back after each chunk.
#[derive(Clone, Default)]
pub struct ScreenEvents {
    replies: Arc<Mutex<Vec<String>>>,
}

impl EventListener for ScreenEvents {
    fn send_event(&self, event: Event) {
        if let Event::PtyWrite(text) = event {
            lock(&self.replies).push(text);
        }
    }
}

struct ScreenSize {
    cols: usize,
    rows: usize,
}

impl Dimensions for ScreenSize {
    fn total_lines(&self) -> usize {
        self.rows
    }
    fn screen_lines(&self) -> usize {
        self.rows
    }
    fn columns(&self) -> usize {
        self.cols
    }
}

/// A session's terminal state: its grid with scrollback, modes and selection.
pub struct Screen {
    pub term: Term<ScreenEvents>,
    parser: Processor,
    events: ScreenEvents,
}

impl Screen {
    fn new(cols: u16, rows: u16) -> Self {
        let events = ScreenEvents::default();
        let config = Config {
            scrolling_history: SCROLLBACK_LINES,
            ..Config::default()
        };
        let size = ScreenSize {
            cols: cols.into(),
            rows: rows.into(),
        };
        Self {
            term: Term::new(config, &size, events.clone()),
            parser: Processor::new(),
            events,
        }
    }

    /// Parses `bytes`, returning the terminal's replies to the program.
    fn advance(&mut self, bytes: &[u8]) -> Vec<String> {
        self.parser.advance(&mut self.term, bytes);
        std::mem::take(&mut *lock(&self.events.replies))
    }

    /// The visible lines, without trailing spaces.
    pub fn text(&self) -> String {
        let grid = self.term.grid();
        let lines: Vec<String> = (0..grid.screen_lines())
            .map(|line| {
                let row = &grid[Line(line as i32)];
                let text: String = (0..grid.columns())
                    .map(|column| row[Column(column)].c)
                    .collect();
                text.trim_end().to_string()
            })
            .collect();
        lines.join("\n").trim_end().to_string()
    }
}

struct Session {
    program: String,
    cwd: PathBuf,
    master: Mutex<Box<dyn MasterPty + Send>>,
    input: Sender<Vec<u8>>,
    killer: Mutex<Box<dyn ChildKiller + Send + Sync>>,
    screen: Arc<Mutex<Screen>>,
    exit_code: Arc<Mutex<Option<u32>>>,
}

/// The sessions started from GitGud.
pub struct PtySessions {
    sessions: Mutex<BTreeMap<PtyId, Arc<Session>>>,
    next_id: AtomicU64,
    on_output: Arc<dyn Fn() + Send + Sync>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|error| error.into_inner())
}

fn pty_size(cols: u16, rows: u16) -> PtySize {
    PtySize {
        rows: rows.max(MIN_ROWS),
        cols: cols.max(MIN_COLS),
        pixel_width: 0,
        pixel_height: 0,
    }
}

/// Writes queued input on its own thread, so a program not reading its input never blocks the caller.
fn input_queue(mut writer: Box<dyn Write + Send>) -> Sender<Vec<u8>> {
    let (input, queued) = std::sync::mpsc::channel::<Vec<u8>>();
    std::thread::spawn(move || {
        for bytes in queued {
            if writer
                .write_all(&bytes)
                .and_then(|()| writer.flush())
                .is_err()
            {
                break;
            }
        }
    });
    input
}

impl PtySessions {
    /// `on_output` runs on a reader thread each time a session writes, and when it exits.
    pub fn new(on_output: impl Fn() + Send + Sync + 'static) -> Self {
        Self {
            sessions: Mutex::default(),
            next_id: AtomicU64::new(1),
            on_output: Arc::new(on_output),
        }
    }

    pub fn spawn(&self, options: SpawnOptions) -> std::io::Result<PtyId> {
        let size = pty_size(options.cols, options.rows);
        let pair = native_pty_system()
            .openpty(size)
            .map_err(std::io::Error::other)?;
        let mut command = CommandBuilder::new(&options.program);
        command.args(&options.args);
        command.cwd(&options.cwd);
        command.env("TERM", "xterm-256color");
        command.env("COLORTERM", "truecolor");
        for (name, value) in &options.env {
            command.env(name, value);
        }
        let mut child = pair
            .slave
            .spawn_command(command)
            .map_err(std::io::Error::other)?;
        // The program holds the other end: reads end once it exits.
        drop(pair.slave);

        let mut reader = pair
            .master
            .try_clone_reader()
            .map_err(std::io::Error::other)?;
        let input = input_queue(pair.master.take_writer().map_err(std::io::Error::other)?);
        let screen = Arc::new(Mutex::new(Screen::new(size.cols, size.rows)));
        let exit_code = Arc::new(Mutex::new(None));
        let id = PtyId(self.next_id.fetch_add(1, Ordering::Relaxed));
        let session = Session {
            program: options.program,
            cwd: options.cwd,
            master: Mutex::new(pair.master),
            input: input.clone(),
            killer: Mutex::new(child.clone_killer()),
            screen: screen.clone(),
            exit_code: exit_code.clone(),
        };
        lock(&self.sessions).insert(id, Arc::new(session));

        let on_output = self.on_output.clone();
        std::thread::spawn(move || {
            let mut buffer = [0u8; READ_BUFFER_BYTES];
            while let Ok(read) = reader.read(&mut buffer) {
                if read == 0 {
                    break;
                }
                let replies = lock(&screen).advance(&buffer[..read]);
                for reply in replies {
                    let _ = input.send(reply.into_bytes());
                }
                on_output();
            }
            let code = child.wait().map(|status| status.exit_code()).unwrap_or(1);
            *lock(&exit_code) = Some(code);
            on_output();
        });
        Ok(id)
    }

    /// Every session, running or exited, oldest first.
    pub fn list(&self) -> Vec<PtyInfo> {
        lock(&self.sessions)
            .iter()
            .map(|(id, session)| {
                let exit_code = *lock(&session.exit_code);
                PtyInfo {
                    id: *id,
                    program: session.program.clone(),
                    cwd: session.cwd.clone(),
                    is_running: exit_code.is_none(),
                    exit_code,
                }
            })
            .collect()
    }

    fn session(&self, id: PtyId) -> Option<Arc<Session>> {
        lock(&self.sessions).get(&id).cloned()
    }

    /// Runs `read` on the session's screen, locked meanwhile; `None` for an unknown session.
    pub fn with_screen<R>(&self, id: PtyId, read: impl FnOnce(&mut Screen) -> R) -> Option<R> {
        let session = self.session(id)?;
        let mut screen = lock(&session.screen);
        Some(read(&mut screen))
    }

    /// Types `bytes` (keys, pasted text) into the session.
    pub fn write(&self, id: PtyId, bytes: &[u8]) {
        if let Some(session) = self.session(id) {
            let _ = session.input.send(bytes.to_vec());
        }
    }

    pub fn resize(&self, id: PtyId, cols: u16, rows: u16) {
        let Some(session) = self.session(id) else {
            return;
        };
        let size = pty_size(cols, rows);
        lock(&session.screen).term.resize(ScreenSize {
            cols: size.cols.into(),
            rows: size.rows.into(),
        });
        let _ = lock(&session.master).resize(size);
    }

    /// Stops the program; the session stays listed, exited, until removed.
    pub fn kill(&self, id: PtyId) {
        if let Some(session) = self.session(id)
            && lock(&session.exit_code).is_none()
        {
            let _ = lock(&session.killer).kill();
        }
    }

    /// Kills the session's program and forgets the session.
    pub fn remove(&self, id: PtyId) {
        self.kill(id);
        lock(&self.sessions).remove(&id);
    }
}

#[cfg(all(test, unix))]
mod tests {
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
}
