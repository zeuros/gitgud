use super::*;

#[test]
fn a_github_noreply_email_gets_its_github_avatar() {
    assert_eq!(
        avatar_url("123+ada@users.noreply.github.com"),
        "https://avatars.githubusercontent.com/u/123?s=96&v=4"
    );
    assert_eq!(
        avatar_url("ada@users.noreply.github.com"),
        "https://avatars.githubusercontent.com/ada?s=96"
    );
}

#[test]
fn another_email_gets_its_gravatar_from_its_trimmed_lowercase_hash() {
    assert_eq!(
        avatar_url(" Foo@Example.com "),
        "https://www.gravatar.com/avatar/b48def645758b95537d4424c84d1a9ff?d=404&s=96"
    );
}

#[test]
fn a_missing_avatar_is_asked_again_a_day_later() {
    let now = SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000);
    let mut missing = MissingAvatars::default();
    missing.remember("https://a", now);
    assert!(missing.is_missing("https://a", now + Duration::from_secs(60)));
    assert!(!missing.is_missing("https://a", now + MISSING_AVATAR_TTL));
    assert!(!missing.is_missing("https://b", now));
}

#[test]
fn remembering_forgets_the_expired_urls() {
    let now = SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000);
    let mut missing = MissingAvatars::default();
    missing.remember("https://old", now);
    missing.remember("https://new", now + MISSING_AVATAR_TTL);
    assert_eq!(missing.since.len(), 1);
}

#[test]
fn even_digits_fill_the_cells_mirrored() {
    let identicon = identicon_of_hash("f0000000000000000000000000000000");
    assert!(!identicon.cells[0][2]);
    assert!(identicon.cells[1][2]);
    let identicon = identicon_of_hash("00000f00000000000000000000000000");
    assert!(!identicon.cells[0][1] && !identicon.cells[0][3]);
    assert!(identicon.cells[0][0] && identicon.cells[0][4]);
}

#[test]
fn the_hue_comes_from_the_last_seven_digits() {
    assert_eq!(identicon_of_hash(&"0".repeat(32)).rgb, [217, 38, 38]);
    let third = format!("{}{:07x}", "0".repeat(25), 0x0fff_ffff / 3);
    assert_eq!(identicon_of_hash(&third).rgb, [38, 217, 38]);
}
