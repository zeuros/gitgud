use super::*;

fn items(labels: &[(&str, Option<char>)]) -> Vec<(String, Option<char>)> {
    labels
        .iter()
        .map(|(label, letter)| (label.to_string(), *letter))
        .collect()
}

fn letters(mnemonics: &[Option<Mnemonic>]) -> Vec<Option<char>> {
    mnemonics
        .iter()
        .map(|mnemonic| mnemonic.map(|mnemonic| mnemonic.letter))
        .collect()
}

#[test]
fn the_words_first_letters_go_before_the_others_skipping_the_ones_taken() {
    let mnemonics = assign_mnemonics(&items(&[
        ("Checkout this commit", None),
        ("Create branch here", None),
        ("Cherry pick commit", None),
        ("Copy commit sha", None),
    ]));
    assert_eq!(
        letters(&mnemonics),
        [Some('c'), Some('b'), Some('p'), Some('s')]
    );
    assert_eq!(mnemonics[1].unwrap().char_index, Some(7));
}

#[test]
fn the_other_letters_are_used_once_the_first_ones_are_taken() {
    let mnemonics = assign_mnemonics(&items(&[("Move up", None), ("Move", None)]));
    assert_eq!(
        mnemonics[1],
        Some(Mnemonic {
            letter: 'o',
            char_index: Some(1)
        })
    );
}

#[test]
fn shortcut_letters_are_reserved_before_the_others_are_picked() {
    let mnemonics = assign_mnemonics(&items(&[
        ("Tidy", None),
        ("Create tag here", Some('t')),
        ("Apply", Some('x')),
    ]));
    assert_eq!(letters(&mnemonics), [Some('i'), Some('t'), Some('x')]);
    assert_eq!(mnemonics[1].unwrap().char_index, Some(7));
    assert_eq!(mnemonics[2].unwrap().char_index, None);
}

#[test]
fn only_a_shortcut_without_modifiers_typing_one_character_gives_its_letter() {
    assert_eq!(shortcut_letter(Some(letter(Key::B))), Some('b'));
    assert_eq!(shortcut_letter(Some(RENAME)), None);
    assert_eq!(shortcut_letter(Some(COPY)), None);
    assert_eq!(shortcut_letter(None), None);
}
