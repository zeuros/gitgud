//! The LLM CLIs installed and their consoles running.

use super::*;

/// The `names` found on PATH, in the given order.
pub fn find_programs(names: &[&str]) -> Vec<String> {
    names
        .iter()
        .filter(|name| find_on_path(name).is_some())
        .map(|name| name.to_string())
        .collect()
}

pub(super) fn find_on_path(name: &str) -> Option<PathBuf> {
    let extensions: Vec<String> = if cfg!(windows) {
        std::env::var("PATHEXT")
            .unwrap_or_else(|_| ".EXE;.CMD;.BAT".into())
            .split(';')
            .map(str::to_lowercase)
            .collect()
    } else {
        vec![String::new()]
    };
    std::env::split_paths(&std::env::var_os("PATH")?)
        .flat_map(|dir| {
            extensions
                .iter()
                .map(move |extension| dir.join(format!("{name}{extension}")))
        })
        .find(|path| path.is_file())
}

/// Running processes started as one of `names` (the program itself, or the script an interpreter runs, as in
/// `node …/bin/gemini`). Other users' processes, whose directory can't be read, are left out.
pub fn find_processes(names: &[&str]) -> Vec<FoundProcess> {
    let Ok(mut system) = System::new() else {
        return Vec::new();
    };
    system.refresh_processes_specifics(
        ProcessesToUpdate::All,
        true,
        ProcessRefreshKind::nothing()
            .with_cmd(UpdateKind::Always)
            .with_cwd(UpdateKind::Always)
            .without_tasks(),
    );
    system
        .processes()
        .values()
        .filter_map(|process| {
            let name = process
                .cmd()
                .iter()
                .take(2)
                .filter_map(|arg| Path::new(arg).file_stem()?.to_str())
                .find(|program| names.contains(program))?
                .to_string();
            Some(FoundProcess {
                pid: process.pid().as_u32(),
                parent_pid: process.parent().map(|pid| pid.as_u32()),
                name,
                cwd: process.cwd()?.to_str()?.to_string(),
                start_time_secs: process.start_time(),
            })
        })
        .collect()
}

/// A CLI often runs as a launcher and its child (node wrapper + native binary): only the launcher is a console.
/// The oldest started first, so the order stays as consoles come and go.
pub fn llm_consoles(processes: &[FoundProcess]) -> Vec<FoundProcess> {
    let mut consoles: Vec<FoundProcess> = processes
        .iter()
        .filter(|process| {
            !processes
                .iter()
                .any(|parent| Some(parent.pid) == process.parent_pid && parent.name == process.name)
        })
        .cloned()
        .collect();
    consoles.sort_by_key(|console| (console.start_time_secs, console.pid));
    consoles
}
