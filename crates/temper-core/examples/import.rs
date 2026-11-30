//! Imports an Anki Package or Anki Profile into a throwaway in-memory
//! Collection and prints the summary: `cargo run -p temper-core --example import -- PATH`.

fn main() {
    let path = std::path::PathBuf::from(std::env::args().nth(1).expect("usage: import PATH"));
    let c = temper_core::Collection::in_memory().unwrap();
    let summary = if path.is_dir() {
        temper_core::anki::import_profile(&c, &path)
    } else {
        temper_core::anki::import_package(&c, &path)
    };
    println!("{summary:#?}");
    for deck in c.decks().unwrap() {
        println!("{} ({} cards)", deck.name, deck.card_count);
    }
    println!(
        "tags: {:?}",
        c.tags()
            .unwrap()
            .iter()
            .map(|t| format!("{}×{}", t.name, t.count))
            .collect::<Vec<_>>()
    );
}
