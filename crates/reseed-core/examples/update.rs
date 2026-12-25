//! Looks for a newer version of Reseed and installs it with `--install`. Only updates a copy
//! that was installed, so this program has to take the place of `/usr/bin/reseed`:
//! `cargo run -p reseed-core --example update -- [--install]`

use reseed_core::install::Stop;
use reseed_core::system::System;
use reseed_core::update::{install, newer};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let update = newer(&System::detect()).await?;
    println!("{update:?}");
    if let Some(update) = update
        && let Some(kind) = &update.kind
        && std::env::args().any(|a| a == "--install")
    {
        install(&update.version, kind, &Stop::default(), &|_| {}).await?;
        println!("installed");
    }
    Ok(())
}
