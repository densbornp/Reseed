//! Backs up all apps, opens the file again and compares it with this system:
//! `cargo run --release -p reseed-core --example backup -- <file> [--files]`

use std::path::Path;
use std::time::Instant;

use reseed_core::backup::{Progress, Request, load, save};
use reseed_core::compare::Installed;
use reseed_core::model::Source;
use reseed_core::scan::{ScanError, installed_packages, scan};
use reseed_core::system::System;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let path = Path::new(args.first().ok_or("usage: backup <file> [--files]")?);
    let system = System::detect();
    let mut programs = Vec::new();
    for source in Source::ALL {
        match scan(source, &system, Vec::new()).await {
            Ok(found) => programs.extend(found),
            Err(ScanError::NotInstalled) => {}
            Err(e) => return Err(e.into()),
        }
    }
    programs.retain(|p| p.is_app);
    let packages = installed_packages(&system).await?;
    let here = Installed::new(&packages, &programs);

    let request = Request {
        system,
        programs,
        links: Default::default(),
        include_files: args.iter().any(|a| a == "--files"),
    };
    let start = Instant::now();
    save(path, &request, &Progress::default())?;
    println!("saved in {:.1?}", start.elapsed());

    let start = Instant::now();
    let backup = load(path)?;
    let missing = backup.programs.iter().filter(|e| !here.contains(e, true));
    println!(
        "opened {} programs in {:.1?}, {} missing here",
        backup.programs.len(),
        start.elapsed(),
        missing.count()
    );
    Ok(())
}
