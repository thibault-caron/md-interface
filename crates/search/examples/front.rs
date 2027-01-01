//! Times reading the values of a front matter key in a folder: `cargo run
//! --release -p mdi_search --example front -- <folder> <key>`. Files are in
//! the disk cache after the first run.

use std::{collections::HashMap, path::Path, sync::atomic::AtomicBool, time::Instant};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [folder, key] = args.as_slice() else {
        eprintln!("usage: front <folder> <key>");
        return;
    };
    for _ in 0..5 {
        let start = Instant::now();
        let values = |text: &str| mdi_markdown::front_matter::values(text, key);
        let cancelled = AtomicBool::new(false);
        let found =
            mdi_search::front_values(Path::new(folder), &HashMap::new(), &cancelled, values);
        let bytes: usize = found.iter().map(|(v, _)| v.capacity() + 32).sum();
        let time = start.elapsed();
        println!("{time:?}, {} values, {} KB", found.len(), bytes / 1024);
    }
}
