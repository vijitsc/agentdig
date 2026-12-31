//! Reads every conversation and prints a line about each:
//! `cargo run --example transcripts`

use agentdig_lib::{Item, Registry};

fn main() {
    let registry = Registry::default();
    let mut bytes = 0;
    for s in registry.list().sessions {
        match registry.conversation(s.source, &s.id) {
            Err(e) => println!("FAILED {} {}: {e}", s.source, s.id),
            Ok(c) => {
                let count = |f: fn(&Item) -> bool| c.items.iter().filter(|i| f(i)).count();
                println!(
                    "{} {} user={} assistant={} tools={} files={} folder={}",
                    s.source,
                    s.id,
                    count(|i| matches!(i, Item::User { .. })),
                    count(|i| matches!(i, Item::Assistant { .. })),
                    count(|i| matches!(i, Item::Tool { .. })),
                    c.items.iter().map(|i| match i { Item::Tool { files, .. } => files.len(), _ => 0 }).sum::<usize>(),
                    c.folder_exists,
                );
                bytes += c.items.iter().filter_map(Item::searchable).map(|t| t.len()).sum::<usize>();
            }
        }
    }
    eprintln!("{:.1} MB of searchable text", bytes as f64 / 1e6);
}
