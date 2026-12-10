use super::*;
use gitgud_git::status::FileStatusKind;

#[test]
fn many_paths_are_split_into_several_commands() {
    let paths: Vec<String> = (0..10_000)
        .map(|index| format!("node_modules/{index}"))
        .collect();
    let steps = path_steps(&["add", "--"], paths.iter().map(String::as_str));
    assert!(steps.len() > 1);
    for step in &steps {
        assert_eq!(step[..2], ["add", "--"]);
        assert!(
            step[2..].iter().map(|path| path.len() + 1).sum::<usize>()
                <= MAX_PATHS_BYTES_PER_COMMAND
        );
    }
    let split_paths: Vec<&String> = steps.iter().flat_map(|step| &step[2..]).collect();
    assert_eq!(split_paths, paths.iter().collect::<Vec<_>>());
}

#[test]
fn no_paths_no_command() {
    assert!(path_steps(&["clean", "-f", "--"], []).is_empty());
}

#[test]
fn unstaging_a_rename_resets_both_paths() {
    let rename = WorkingDirectoryFileChange {
        path: "new.rs".to_string(),
        kind: FileStatusKind::Renamed,
        old_path: Some("old.rs".to_string()),
        staged: true,
        unmerged: None,
    };
    assert_eq!(
        git_steps(&WorkingTreeAction::Unstage(vec![rename])).unwrap(),
        [["reset", "-q", "--", "new.rs", "old.rs"]]
    );
}

#[test]
fn stages_a_file_by_path() {
    assert_eq!(
        git_steps(&WorkingTreeAction::Stage(vec![
            "src/a b.rs".to_string(),
            "c".to_string()
        ]))
        .unwrap(),
        [["add", "--", "src/a b.rs", "c"]]
    );
}

#[test]
fn unstaged_height_is_a_share_of_the_lists() {
    assert_eq!(unstaged_height(0.5, 1000.0), 500.0);
    assert_eq!(unstaged_height(0.9, 400.0), 340.0);
    assert_eq!(unstaged_height(0.1, 400.0), 60.0);
    assert_eq!(unstaged_height(0.5, 80.0), 60.0);
}

/// Draws the lists in a window `window_height` tall, returning the unstaged list's height.
fn unstaged_list_height(
    ctx: &egui::Context,
    view: &mut FileListView,
    window_height: f32,
    unstaged_count: usize,
) -> f32 {
    let file = |index: usize, staged: bool| WorkingDirectoryFileChange {
        path: format!("src/file_{index}.rs"),
        kind: FileStatusKind::Modified,
        old_path: None,
        staged,
        unmerged: None,
    };
    let status = WorkDirStatus {
        unstaged: (0..unstaged_count)
            .map(|index| file(index, false))
            .collect(),
        staged: vec![file(unstaged_count, true)],
        ..Default::default()
    };
    let window = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(300.0, window_height));
    let input = egui::RawInput {
        screen_rect: Some(window),
        ..Default::default()
    };
    let mut parent_id = egui::Id::NULL;
    // A second frame, once the panels have settled.
    for _ in 0..2 {
        let mut output = ctx.run_ui(input.clone(), |ui| {
            parent_id = ui.scope_id();
            let mut menu = |_: FileMenu, _: &[&WorkingDirectoryFileChange], _: FileList| {};
            show(ui, &status, None, view, &mut menu, |ui| {
                ui.label("form");
            });
        });
        output.textures_delta.clear();
    }
    let unstaged_id = parent_id.with_salt(egui::IdSalt::new("unstaged_files"));
    egui::PanelState::load(ctx, unstaged_id).unwrap().size().y
}

#[test]
fn the_lists_keep_their_share_when_the_window_or_files_change() {
    let ctx = egui::Context::default();
    let mut view = FileListView::default();
    let tall = unstaged_list_height(&ctx, &mut view, 1200.0, 0);
    unstaged_list_height(&ctx, &mut view, 1200.0, 300);
    let short = unstaged_list_height(&ctx, &mut view, 700.0, 300);
    unstaged_list_height(&ctx, &mut view, 700.0, 0);
    let short_again = unstaged_list_height(&ctx, &mut view, 700.0, 0);
    // Halves of the lists, below a 150 points form.
    assert!((tall - 525.0).abs() < 1.0, "{tall}");
    assert!((short - 275.0).abs() < 1.0, "{short}");
    assert_eq!(short, short_again);
}
