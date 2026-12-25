//! Shows how the missing programs of a backup would be installed, and installs them with
//! `--install`:
//! `cargo run -p reseed-core --example restore -- <file> [--install]`

use std::path::Path;

use reseed_core::backup::load;
use reseed_core::compare::{Installed, same_kind};
use reseed_core::config::Config;
use reseed_core::install::{Stop, run};
use reseed_core::model::Source;
use reseed_core::restore::{Action, check, plan};
use reseed_core::scan::{installed_packages, scan};
use reseed_core::system::System;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let path = Path::new(args.first().ok_or("usage: restore <file> [--install]")?);
    let system = System::detect();
    let backup = load(path)?;
    let missing = async || {
        let mut programs = Vec::new();
        for source in [Source::Flatpak, Source::AppImage] {
            programs.extend(scan(source, &system, Vec::new()).await.unwrap_or_default());
        }
        let here = Installed::new(&installed_packages(&system).await?, &programs);
        let same = same_kind(&backup.system, &system);
        let list = backup.programs.iter().enumerate();
        let missing = list.filter(|(_, e)| !here.contains(e, same));
        Ok::<Vec<usize>, Box<dyn std::error::Error>>(missing.map(|(i, _)| i).collect())
    };
    let before = missing().await?;
    let actions = check(&backup, &before, &system).await?;
    let mut chosen = Vec::new();
    for i in &before {
        let name = backup.programs[*i].name.as_str();
        match &actions[i] {
            Action::Unavailable(reason) => println!("{name}: {}", reason.explain()),
            action => chosen.push((name, action)),
        }
    }
    let steps = plan(
        &chosen,
        &Config::default().restore_folder(),
        true,
        system.manager,
    );
    for step in &steps {
        println!("{}: {}", step.title, step.describe());
    }
    if args.iter().any(|a| a == "--install") {
        run(&steps, path, &Stop::default(), &|e| println!("{e:?}")).await;
        for i in missing().await? {
            println!("still missing: {}", backup.programs[i].name);
        }
    }
    Ok(())
}
