//! Prints what the scanners find and how long they take:
//! `cargo run --release -p reseed-core --example scan [-- --list | --search <words>]`

use std::time::Instant;

use reseed_core::{model::Source, scan::scan, system::System};

#[tokio::main]
async fn main() {
    let system = System::detect();
    let list = std::env::args().any(|a| a == "--list");
    println!("{} ({:?})", system.name, system.manager);
    let mut args = std::env::args().skip_while(|a| a != "--search").skip(1);
    if let (Some(query), Some(manager)) = (args.next(), system.manager) {
        println!("{:#?}", manager.search(&query).await);
        return;
    }
    for source in Source::ALL {
        let start = Instant::now();
        match scan(source, &system, Vec::new()).await {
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
                        println!(
                            "  {} | {} | {:?} | {}",
                            p.name,
                            p.version,
                            p.origin,
                            p.homepage.as_deref().unwrap_or("no link")
                        );
                    }
                }
            }
            Err(e) => println!("{source:?}: {e}"),
        }
    }
}
