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
mod tests {
    use super::*;

    const MERGE_STYLE: &str = "\
start
<<<<<<< HEAD
ours 1
ours 2
=======
theirs
>>>>>>> feature
end
";

    const DIFF3_STYLE: &str = "\
<<<<<<< HEAD
ours
||||||| 1234abc
base
=======
theirs
>>>>>>> feature
";

    fn conflicts(regions: &[Region]) -> Vec<&Conflict> {
        regions
            .iter()
            .filter_map(|region| match region {
                Region::Conflict(conflict) => Some(conflict),
                Region::Common(_) => None,
            })
            .collect()
    }

    #[test]
    fn parses_merge_style_conflict() {
        let regions = parse_conflicts(MERGE_STYLE);

        assert_eq!(regions.len(), 3);
        assert_eq!(regions[0], Region::Common("start\n".to_string()));
        assert_eq!(regions[2], Region::Common("end\n".to_string()));
        let conflict = conflicts(&regions)[0];
        assert_eq!(conflict.ours_label, "HEAD");
        assert_eq!(conflict.ours, "ours 1\nours 2\n");
        assert_eq!(conflict.base, None);
        assert_eq!(conflict.theirs_label, "feature");
        assert_eq!(conflict.theirs, "theirs\n");
    }

    #[test]
    fn parses_diff3_base() {
        let regions = parse_conflicts(DIFF3_STYLE);

        let conflict = conflicts(&regions)[0];
        assert_eq!(
            conflict.base,
            Some(("1234abc".to_string(), "base\n".to_string()))
        );
        assert_eq!(conflict.ours, "ours\n");
        assert_eq!(conflict.theirs, "theirs\n");
    }

    #[test]
    fn parses_several_conflicts_and_empty_sides() {
        let text =
            "<<<<<<< HEAD\n=======\nadded\n>>>>>>> b\nmid\n<<<<<<< HEAD\nx\n=======\n>>>>>>> b\n";
        let regions = parse_conflicts(text);

        assert_eq!(conflict_count(&regions), 2);
        let found = conflicts(&regions);
        assert_eq!(found[0].ours, "");
        assert_eq!(found[0].theirs, "added\n");
        assert_eq!(found[1].ours, "x\n");
        assert_eq!(found[1].theirs, "");
    }

    #[test]
    fn keeps_crlf_line_endings() {
        let text = "a\r\n<<<<<<< HEAD\r\nours\r\n=======\r\ntheirs\r\n>>>>>>> b\r\nz\r\n";
        let regions = parse_conflicts(text);

        let conflict = conflicts(&regions)[0];
        assert_eq!(conflict.ours, "ours\r\n");
        assert_eq!(conflict.theirs_label, "b");
        assert_eq!(resolved_text(&regions, &[None]), text);
    }

    #[test]
    fn honors_longer_markers() {
        let text = "<<<<<<<<< HEAD\n======= kept\n=========\nt\n>>>>>>>>> b\n";
        let regions = parse_conflicts(text);

        let conflict = conflicts(&regions)[0];
        assert_eq!(conflict.marker_size, 9);
        assert_eq!(conflict.ours, "======= kept\n");
        assert_eq!(conflict.theirs, "t\n");
    }

    #[test]
    fn keeps_unterminated_markers_as_text() {
        let text = "<<<<<<< HEAD\nours\n=======\ntheirs\n";

        assert_eq!(
            parse_conflicts(text),
            vec![Region::Common(text.to_string())]
        );
    }

    #[test]
    fn ignores_short_markers() {
        let text = "<<<<<< a\n======\n>>>>>> b\n";

        assert_eq!(conflict_count(&parse_conflicts(text)), 0);
    }

    #[test]
    fn handles_missing_final_newline() {
        let text = "<<<<<<< HEAD\nours\n=======\ntheirs\n>>>>>>> b";
        let regions = parse_conflicts(text);

        assert_eq!(conflict_count(&regions), 1);
        assert_eq!(resolved_text(&regions, &[None]), text);
    }

    #[test]
    fn takes_each_choice() {
        let regions = parse_conflicts(DIFF3_STYLE);
        let conflict = conflicts(&regions)[0];

        assert_eq!(conflict.take(Choice::Ours), "ours\n");
        assert_eq!(conflict.take(Choice::Theirs), "theirs\n");
        assert_eq!(conflict.take(Choice::Base), "base\n");
        assert_eq!(conflict.take(Choice::Both), "ours\ntheirs\n");
    }

    #[test]
    fn both_adds_a_line_break_between_sides() {
        let regions = parse_conflicts("<<<<<<< a\nx\n=======\ny\n>>>>>>> b");
        let conflict = conflicts(&regions)[0];

        assert_eq!(conflict.take(Choice::Both), "x\ny\n");
    }

    #[test]
    fn builds_resolved_text() {
        let regions = parse_conflicts(MERGE_STYLE);

        assert_eq!(
            resolved_text(&regions, &[Some("merged\n".to_string())]),
            "start\nmerged\nend\n"
        );
    }

    #[test]
    fn unresolved_conflicts_keep_their_markers() {
        assert_eq!(
            resolved_text(&parse_conflicts(MERGE_STYLE), &[]),
            MERGE_STYLE
        );
        assert_eq!(
            resolved_text(&parse_conflicts(DIFF3_STYLE), &[]),
            DIFF3_STYLE
        );
    }
}
