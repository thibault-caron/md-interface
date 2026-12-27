//! Times a folder search: `cargo run --release -p mdi_search --example time
//! -- <folder> <query>`. Files are in the disk cache after the first run.

use std::{collections::HashMap, path::Path, sync::atomic::AtomicBool, time::Instant};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [folder, query] = args.as_slice() else {
        eprintln!("usage: time <folder> <query>");
        return;
    };
    let query = mdi_search::Query::parse(query);
    for _ in 0..5 {
        let start = Instant::now();
        let cancelled = AtomicBool::new(false);
        let results = mdi_search::search(Path::new(folder), &query, &HashMap::new(), &cancelled);
        println!("{:?}, {} files", start.elapsed(), results.file_count);
    }
}
