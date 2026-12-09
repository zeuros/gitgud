//! `cargo xtask version x.y.z`: stamps the version into the workspace, the download links of the README and the
//! website, and adds the release to the AppStream metainfo with the feat and fix commits since the previous tag.

use std::path::Path;
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

const WORKSPACE_MANIFEST: &str = "Cargo.toml";
const LINK_FILES: [&str; 2] = ["README.md", "docs/index.html"];
const METAINFO: &str = "packaging/io.github.zeuros.gitgud.metainfo.xml";
const LINK_PREFIX: &str = "releases/download/v";
const MAX_NOTES: usize = 15;

pub fn run(version: &str) {
    let manifest = read(WORKSPACE_MANIFEST);
    write(
        WORKSPACE_MANIFEST,
        &with_workspace_version(&manifest, version),
    );
    let status = Command::new(std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into()))
        .args(["update", "--workspace", "--offline", "--quiet"])
        .status()
        .expect("runs cargo update");
    assert!(status.success(), "cargo update failed");

    for file in LINK_FILES {
        let text = read(file);
        if let Some(old_version) = link_version(&text)
            && old_version != version
        {
            write(file, &text.replace(old_version, version));
        }
    }

    let metainfo = read(METAINFO);
    if !metainfo.contains(&format!("<release version=\"{version}\"")) {
        let entry = release_entry(version, &today(), &release_notes(version));
        write(METAINFO, &with_release(&metainfo, &entry));
    }
    println!(
        "version {version}: Cargo.toml, Cargo.lock, {}, {METAINFO}",
        LINK_FILES.join(", ")
    );
}

/// The manifest with the `version` of `[workspace.package]` set.
fn with_workspace_version(manifest: &str, version: &str) -> String {
    let mut in_workspace_package = false;
    let lines: Vec<String> = manifest
        .lines()
        .map(|line| {
            if line.starts_with('[') {
                in_workspace_package = line == "[workspace.package]";
            } else if in_workspace_package && line.starts_with("version = ") {
                return format!("version = \"{version}\"");
            }
            line.to_string()
        })
        .collect();
    lines.join("\n") + "\n"
}

/// The version the first release download link points at.
fn link_version(text: &str) -> Option<&str> {
    let start = text.find(LINK_PREFIX)? + LINK_PREFIX.len();
    let length = text[start..].find('/')?;
    Some(&text[start..start + length])
}

/// The metainfo with `entry` first in its releases.
fn with_release(metainfo: &str, entry: &str) -> String {
    let releases_end = metainfo
        .find("<releases>\n")
        .expect("the metainfo has releases")
        + "<releases>\n".len();
    format!(
        "{}{entry}{}",
        &metainfo[..releases_end],
        &metainfo[releases_end..]
    )
}

fn release_entry(version: &str, date: &str, notes: &[String]) -> String {
    let description = if notes.is_empty() {
        "<p>Bug fixes and improvements.</p>".to_string()
    } else {
        let items: Vec<String> = notes
            .iter()
            .map(|note| format!("          <li>{}</li>", escape_xml(note)))
            .collect();
        format!(
            "<p>What's new in GitGud {version}:</p>\n        <ul>\n{}\n        </ul>",
            items.join("\n")
        )
    };
    format!(
        "    <release version=\"{version}\" date=\"{date}\">\n      <description>\n        {description}\n      \
         </description>\n    </release>\n"
    )
}

/// The feat then fix commit subjects since the previous tag, as release notes.
fn release_notes(version: &str) -> Vec<String> {
    let tag = format!("v{version}");
    let end = if git(&["rev-parse", "-q", "--verify", &format!("refs/tags/{tag}")]).is_empty() {
        "HEAD".to_string()
    } else {
        tag
    };
    let previous_tag = git(&[
        "describe",
        "--tags",
        "--abbrev=0",
        "--match",
        "v*",
        &format!("{end}^"),
    ]);
    if previous_tag.is_empty() {
        return Vec::new();
    }
    let log = git(&[
        "log",
        "--no-merges",
        "--format=%s",
        &format!("{previous_tag}..{end}"),
    ]);
    notes_from_subjects(log.lines())
}

fn notes_from_subjects<'a>(subjects: impl Iterator<Item = &'a str> + Clone) -> Vec<String> {
    ["feat", "fix"]
        .iter()
        .flat_map(|kind| {
            subjects
                .clone()
                .filter_map(move |subject| note(subject, kind))
        })
        .take(MAX_NOTES)
        .collect()
}

/// `✨ feat(log): move commits` is the note `Move commits` of kind `feat`.
fn note(subject: &str, kind: &str) -> Option<String> {
    let conventional =
        subject.trim_start_matches(|character: char| !character.is_ascii_alphabetic());
    let rest = conventional.strip_prefix(kind)?;
    let rest = match rest.strip_prefix('(') {
        Some(scoped) => &scoped[scoped.find(')')? + 1..],
        None => rest,
    };
    let text = rest.trim_start_matches('!').strip_prefix(':')?.trim();
    let mut characters = text.chars();
    let first = characters.next()?;
    Some(first.to_uppercase().chain(characters).collect())
}

fn escape_xml(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

/// Today's UTC date as `yyyy-mm-dd`.
fn today() -> String {
    let seconds = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("after 1970")
        .as_secs();
    let (year, month, day) = civil_date(seconds / 86_400);
    format!("{year:04}-{month:02}-{day:02}")
}

/// The proleptic Gregorian date `days` after 1970-01-01 (Howard Hinnant's `civil_from_days`).
fn civil_date(days: u64) -> (u64, u64, u64) {
    let shifted = days + 719_468;
    let era = shifted / 146_097;
    let day_of_era = shifted % 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_index = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_index + 2) / 5 + 1;
    let month = if month_index < 10 {
        month_index + 3
    } else {
        month_index - 9
    };
    let year = year_of_era + era * 400 + u64::from(month <= 2);
    (year, month, day)
}

fn git(arguments: &[&str]) -> String {
    Command::new("git")
        .args(arguments)
        .output()
        .ok()
        .filter(|output| output.status.success())
        .map(|output| String::from_utf8_lossy(&output.stdout).trim().to_string())
        .unwrap_or_default()
}

fn read(path: &str) -> String {
    std::fs::read_to_string(Path::new(path)).unwrap_or_else(|error| panic!("reads {path}: {error}"))
}

fn write(path: &str, text: &str) {
    std::fs::write(path, text).unwrap_or_else(|error| panic!("writes {path}: {error}"));
}

#[cfg(test)]
mod tests;
