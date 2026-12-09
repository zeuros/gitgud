use super::*;

#[test]
fn sets_only_the_workspace_package_version() {
    let manifest = "[workspace]\nmembers = []\n\n[workspace.package]\nversion = \"3.0.0-dev\"\nedition = \"2024\"\n\n[workspace.dependencies]\nversion = \"1\"\n";
    let stamped = with_workspace_version(manifest, "3.0.0");
    assert!(stamped.contains("[workspace.package]\nversion = \"3.0.0\"\n"));
    assert!(stamped.contains("[workspace.dependencies]\nversion = \"1\"\n"));
}

#[test]
fn reads_the_version_of_the_download_links() {
    let readme = "[.deb](https://github.com/zeuros/gitgud/releases/download/v2.17.0/GitGud_2.17.0_amd64.deb)";
    assert_eq!(link_version(readme), Some("2.17.0"));
    assert_eq!(link_version("no links"), None);
}

#[test]
fn notes_are_the_feats_then_the_fixes_without_their_kind_and_scope() {
    let subjects = [
        "🐛 fix(menu): shortcuts run from a focused list",
        "✨ feat(log): move commit up and down",
        "✅ test(e2e): menu shortcuts",
        "feat!: breaking change",
        "📝 docs: features list",
    ];
    assert_eq!(
        notes_from_subjects(subjects.into_iter()),
        [
            "Move commit up and down",
            "Breaking change",
            "Shortcuts run from a focused list"
        ]
    );
}

#[test]
fn a_release_lists_its_notes_escaped() {
    let entry = release_entry(
        "3.0.0",
        "2026-12-09",
        &["Diffs of <binary> & text".to_string()],
    );
    assert!(entry.starts_with("    <release version=\"3.0.0\" date=\"2026-12-09\">\n"));
    assert!(entry.contains("<li>Diffs of &lt;binary&gt; &amp; text</li>"));
}

#[test]
fn a_release_without_notes_says_so() {
    assert!(
        release_entry("3.0.1", "2026-12-10", &[]).contains("<p>Bug fixes and improvements.</p>")
    );
}

#[test]
fn the_new_release_comes_first() {
    let metainfo = "  <releases>\n    <release version=\"2.17.0\"/>\n  </releases>\n";
    let added = with_release(metainfo, "    <release version=\"3.0.0\"/>\n");
    assert_eq!(
        added,
        "  <releases>\n    <release version=\"3.0.0\"/>\n    <release version=\"2.17.0\"/>\n  </releases>\n"
    );
}

#[test]
fn dates_count_from_1970() {
    assert_eq!(civil_date(0), (1970, 1, 1));
    assert_eq!(civil_date(11_016), (2000, 2, 29));
    assert_eq!(civil_date(20_796), (2026, 12, 9));
}
