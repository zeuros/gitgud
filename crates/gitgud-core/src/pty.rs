//! PTY sessions: programs run in a pseudo terminal, kept until they exit or are killed, whichever view shows them.

use std::path::PathBuf;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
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
}

/// The sessions started from GitGud.
pub struct PtySessions {}

impl PtySessions {
    /// `on_output` runs on a reader thread each time a session writes.
    pub fn new(_on_output: impl Fn() + Send + Sync + 'static) -> Self {
        Self {}
    }

    pub fn spawn(&self, _options: SpawnOptions) -> std::io::Result<PtyId> {
        Err(std::io::Error::other("PTY sessions aren't implemented"))
    }

    pub fn list(&self) -> Vec<PtyInfo> {
        Vec::new()
    }

    pub fn write(&self, _id: PtyId, _bytes: &[u8]) {}

    pub fn resize(&self, _id: PtyId, _cols: u16, _rows: u16) {}

    pub fn kill(&self, _id: PtyId) {}
}
