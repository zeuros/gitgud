//! Conflicted files: their marked regions, and resolving them.

/// One region of a conflicted file. Texts keep their line endings.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Region {
    /// Lines both sides agree on.
    Common(String),
    Conflict(Conflict),
}

/// The lines between a `<<<<<<<` and its `>>>>>>>`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Conflict {
    /// The marker's length: 7 unless the `conflict-marker-size` attribute says otherwise.
    pub marker_size: usize,
    /// The label after `<<<<<<<`, e.g. `HEAD`.
    pub ours_label: String,
    pub ours: String,
    /// The base, written by `merge.conflictStyle` `diff3` or `zdiff3`: its label and text.
    pub base: Option<(String, String)>,
    /// The label after `>>>>>>>`, e.g. a branch name.
    pub theirs_label: String,
    pub theirs: String,
    /// The line endings of the opening and closing markers, for marking the region again.
    pub line_ending: String,
    pub end_line_ending: String,
}

/// Which text a conflict takes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Choice {
    Ours,
    Theirs,
    Base,
    /// Ours, then theirs.
    Both,
}

impl Conflict {
    /// The text `choice` takes; `Base` is empty without a base.
    pub fn take(&self, choice: Choice) -> String {
        match choice {
            Choice::Ours => self.ours.clone(),
            Choice::Theirs => self.theirs.clone(),
            Choice::Base => self
                .base
                .as_ref()
                .map(|(_, text)| text.clone())
                .unwrap_or_default(),
            Choice::Both => joined(&self.ours, &self.theirs),
        }
    }

    /// The region as git wrote it, markers included.
    pub fn marked(&self) -> String {
        let marker_line = |marker: char, label: &str| {
            let line_ending = if marker == '>' {
                &self.end_line_ending
            } else {
                &self.line_ending
            };
            let run = marker.to_string().repeat(self.marker_size);
            if label.is_empty() {
                format!("{run}{line_ending}")
            } else {
                format!("{run} {label}{line_ending}")
            }
        };
        let mut text = marker_line('<', &self.ours_label);
        text.push_str(&self.ours);
        if let Some((label, base)) = &self.base {
            text.push_str(&marker_line('|', label));
            text.push_str(base);
        }
        text.push_str(&marker_line('=', ""));
        text.push_str(&self.theirs);
        text.push_str(&marker_line('>', &self.theirs_label));
        text
    }
}

/// `first` then `second`, with a line break between them if `first` lacks one.
fn joined(first: &str, second: &str) -> String {
    if first.is_empty() || first.ends_with('\n') || second.is_empty() {
        format!("{first}{second}")
    } else {
        format!("{first}\n{second}")
    }
}

/// The file's regions. Unterminated markers are kept as common text.
pub fn parse_conflicts(text: &str) -> Vec<Region> {
    let lines: Vec<&str> = text.split_inclusive('\n').collect();
    let mut regions = Vec::new();
    let mut common = String::new();
    let mut index = 0;
    while index < lines.len() {
        if let Some((conflict, next_index)) = parse_conflict(&lines, index) {
            if !common.is_empty() {
                regions.push(Region::Common(std::mem::take(&mut common)));
            }
            regions.push(Region::Conflict(conflict));
            index = next_index;
        } else {
            common.push_str(lines[index]);
            index += 1;
        }
    }
    if !common.is_empty() {
        regions.push(Region::Common(common));
    }
    regions
}

/// The conflict opening at `lines[start]`, and the index of the line after it.
fn parse_conflict(lines: &[&str], start: usize) -> Option<(Conflict, usize)> {
    let opening = without_line_ending(lines[start]);
    let marker_size = opening.chars().take_while(|&char| char == '<').count();
    if marker_size < 7 {
        return None;
    }
    let ours_label = marker_label(opening, '<', marker_size)?;

    let mut sections: [String; 3] = Default::default();
    let mut section = 0;
    let mut base_label = None;
    for (index, line) in lines.iter().enumerate().skip(start + 1) {
        let content = without_line_ending(line);
        if section == 0
            && let Some(label) = marker_label(content, '|', marker_size)
        {
            base_label = Some(label);
            section = 1;
        } else if section < 2 && marker_label(content, '=', marker_size) == Some(String::new()) {
            section = 2;
        } else if section == 2
            && let Some(theirs_label) = marker_label(content, '>', marker_size)
        {
            let [ours, base, theirs] = sections;
            let conflict = Conflict {
                marker_size,
                ours_label,
                ours,
                base: base_label.map(|label| (label, base)),
                theirs_label,
                theirs,
                line_ending: lines[start][opening.len()..].to_string(),
                end_line_ending: line[content.len()..].to_string(),
            };
            return Some((conflict, index + 1));
        } else if section == 0 && marker_label(content, '<', marker_size).is_some() {
            return None;
        } else {
            sections[section].push_str(line);
        }
    }
    None
}

/// The label of a marker line made of `marker_size` `marker`s, then nothing or a space and the label.
fn marker_label(line: &str, marker: char, marker_size: usize) -> Option<String> {
    let run_length = line.chars().take_while(|&char| char == marker).count();
    if run_length != marker_size {
        return None;
    }
    let rest = &line[marker_size..];
    if rest.is_empty() {
        Some(String::new())
    } else {
        rest.strip_prefix(' ').map(str::to_string)
    }
}

fn without_line_ending(line: &str) -> &str {
    line.strip_suffix('\n')
        .map(|line| line.strip_suffix('\r').unwrap_or(line))
        .unwrap_or(line)
}

/// The file's text with each conflict replaced by its resolution, in order; a conflict without one keeps its markers.
pub fn resolved_text(regions: &[Region], resolutions: &[Option<String>]) -> String {
    let mut text = String::new();
    let mut conflict_index = 0;
    for region in regions {
        match region {
            Region::Common(common) => text.push_str(common),
            Region::Conflict(conflict) => {
                match resolutions.get(conflict_index).and_then(Option::as_ref) {
                    Some(resolution) => text.push_str(resolution),
                    None => text.push_str(&conflict.marked()),
                }
                conflict_index += 1;
            }
        }
    }
    text
}

/// How many conflicts the regions hold.
pub fn conflict_count(regions: &[Region]) -> usize {
    regions
        .iter()
        .filter(|region| matches!(region, Region::Conflict(_)))
        .count()
}

#[cfg(test)]
mod tests;
