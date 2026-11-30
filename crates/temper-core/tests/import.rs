//! Imports the fixtures built by scripts/make_fixtures.py.

use std::io::Write;
use std::path::PathBuf;

use temper_core::anki::{self, ImportError};
use temper_core::{CardFilter, Collection};

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(name)
}

fn assert_sample_imported(c: &Collection, summary: &anki::ImportSummary) {
    assert_eq!(summary.cards_added, 5);
    assert_eq!(summary.already_imported, 0);
    assert_eq!(summary.skipped.get("Cloze notes"), Some(&1));
    assert_eq!(summary.skipped.get("notes with an empty front"), Some(&1));
    assert_eq!(summary.decks_created, vec!["Default", "Linux::Shell"]);
    assert_eq!(summary.reviews_imported, 2);
    assert_eq!(summary.media_replaced, 2);

    let decks = c.decks().unwrap();
    let names: Vec<_> = decks
        .iter()
        .map(|d| (d.name.as_str(), d.card_count))
        .collect();
    assert_eq!(names, vec![("Default", 4), ("Linux::Shell", 1)]);

    let cards = c.cards(decks[0].id, &CardFilter::default()).unwrap();
    assert_eq!(cards[0].front, "What does `ls [gpq]*` match?");
    assert_eq!(
        cards[0].back,
        "Files starting with g, p or q.\n\nAlso: [^gpq]* negates."
    );
    assert_eq!(cards[1].front, "Name the stages\nof C compilation");
    assert_eq!(cards[2].front, "What does <b> do in HTML?");
    assert_eq!(cards[3].back, "[image: diagram.png] see [sound: hello.mp3]");
    assert_eq!(c.reviews(cards[0].id).unwrap().len(), 2);

    // "Shell" on the reversed note is the same Tag as "shell".
    let shell = c
        .tags()
        .unwrap()
        .into_iter()
        .find(|t| t.name.eq_ignore_ascii_case("shell"))
        .unwrap();
    assert_eq!((shell.name.as_str(), shell.count), ("shell", 2));
}

#[test]
fn imports_a_package() {
    let c = Collection::in_memory().unwrap();
    let summary = anki::import_package(&c, &fixture("sample.apkg")).unwrap();
    assert_sample_imported(&c, &summary);
}

#[test]
fn reimporting_skips_cards_already_imported() {
    let c = Collection::in_memory().unwrap();
    anki::import_package(&c, &fixture("sample.apkg")).unwrap();
    let again = anki::import_package(&c, &fixture("sample.apkg")).unwrap();
    assert_eq!((again.cards_added, again.already_imported), (0, 5));
    assert!(again.decks_created.is_empty());
    assert_eq!(again.reviews_imported, 0);
}

#[test]
fn imports_into_an_existing_deck_with_the_same_name() {
    let c = Collection::in_memory().unwrap();
    c.create_deck("default").unwrap();
    let summary = anki::import_package(&c, &fixture("sample.apkg")).unwrap();
    assert_eq!(summary.decks_created, vec!["Linux::Shell"]);
}

#[test]
fn imports_and_finds_a_profile() {
    let profiles = anki::find_profiles(&fixture("profile"));
    assert_eq!(profiles.len(), 1);
    assert_eq!(
        (profiles[0].name.as_str(), profiles[0].note_count),
        ("User 1", 7)
    );
    let c = Collection::in_memory().unwrap();
    let summary = anki::import_profile(&c, &profiles[0].dir).unwrap();
    assert_sample_imported(&c, &summary);
}

#[test]
fn rejects_legacy_and_non_packages() {
    let dir = tempfile::tempdir().unwrap();
    let legacy = dir.path().join("old.apkg");
    let mut zip = zip::ZipWriter::new(std::fs::File::create(&legacy).unwrap());
    zip.start_file("collection.anki2", zip::write::SimpleFileOptions::default())
        .unwrap();
    zip.write_all(b"not really sqlite").unwrap();
    zip.finish().unwrap();
    let not_zip = dir.path().join("notes.apkg");
    std::fs::write(&not_zip, "hello").unwrap();

    let c = Collection::in_memory().unwrap();
    assert!(matches!(
        anki::import_package(&c, &legacy),
        Err(ImportError::LegacyPackage)
    ));
    assert!(matches!(
        anki::import_package(&c, &not_zip),
        Err(ImportError::NotAnkiPackage)
    ));
    assert!(c.decks().unwrap().is_empty());
}
