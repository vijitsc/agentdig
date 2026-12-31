//! Prints what the app would show: `cargo run --example list`

use std::time::Instant;

fn main() {
    let registry = agentdig_lib::Registry::default();
    let start = Instant::now();
    let list = registry.list();
    let first = start.elapsed();
    let start = Instant::now();
    registry.list();
    println!("{}", serde_json::to_string_pretty(&list).unwrap());
    eprintln!("{} sessions; first load {first:?}, refresh {:?}", list.sessions.len(), start.elapsed());
}
