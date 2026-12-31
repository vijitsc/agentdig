//! Exports everything without opening the app:
//! `cargo run --release --example export -- <existing folder> [html]`

use std::{path::Path, time::Instant};

use agentdig_lib::{Format, Options, Registry};

fn main() {
    let parent = std::env::args().nth(1).expect("give a folder to export to");
    let html = std::env::args().nth(2).is_some_and(|f| f == "html");
    let format = if html { Format::Html } else { Format::Markdown };
    let start = Instant::now();
    let options = Options { format, tool_details: true, hide_secrets: true };
    let exported = Registry::default().export_all(Path::new(&parent), options, |_, _| {}).unwrap();
    println!("{exported:#?}\n{:?}", start.elapsed());
}
