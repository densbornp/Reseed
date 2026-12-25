//! Prints what the scanners find and how long they take:
//! `cargo run --release -p reseed-core --example scan [-- --list]`

use std::time::Instant;

use reseed_core::{model::Source, scan::scan, system::System};

#[tokio::main]
async fn main() {
    let system = System::detect();
    let list = std::env::args().any(|a| a == "--list");
    println!("{} ({:?})", system.name, system.manager);
    for source in Source::ALL {
        let start = Instant::now();
        match scan(source, &system).await {
            Ok(programs) => {
                let apps = programs.iter().filter(|p| p.is_app).count();
                let icons = programs.iter().filter(|p| p.icon.is_some()).count();
                println!(
                    "{source:?}: {} programs, {apps} apps, {icons} icons, {:.0?}",
                    programs.len(),
                    start.elapsed()
                );
                if list {
                    for p in &programs {
                        println!("  {} | {} | {:?}", p.name, p.version, p.origin);
                    }
                }
            }
            Err(e) => println!("{source:?}: {e}"),
        }
    }
}
