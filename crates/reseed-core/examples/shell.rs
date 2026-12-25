//! Shows what is missing for the shell setup, and sets it up with `--install`:
//! `cargo run -p reseed-core --example shell -- [--install] [--default] [preset] [font…]`
//! With `--remove`, the names of parts follow instead, as they are shown.

use std::path::Path;

use reseed_core::install::{Event, Stop, run};
use reseed_core::shell::{Choice, State, offers, plan, plan_removal, removable};
use reseed_core::system::System;

#[tokio::main]
async fn main() {
    let mut words: Vec<String> = std::env::args().skip(1).collect();
    let mut flag = |name: &str| {
        let before = words.len();
        words.retain(|w| w != name);
        words.len() < before
    };
    let (install, default_shell) = (flag("--install"), flag("--default"));
    let remove = flag("--remove");
    let state = State::read().expect("no home folder");
    println!("{state:#?}");
    let system = System::detect();
    let steps = if remove {
        let parts = removable(&state, &system);
        for (part, reason) in &parts {
            println!("Removable: {} {reason:?}", part.label());
        }
        let parts = parts.into_iter().map(|(part, _)| part);
        let chosen = parts.filter(|p| words.iter().any(|w| w == p.label()));
        plan_removal(&state, &chosen.collect(), &system)
    } else {
        let offers = offers(state.starship.clone()).await;
        println!("Presets: {:?}", offers.presets);
        match &offers.fonts {
            Ok(fonts) => println!("{} fonts", fonts.len()),
            Err(e) => println!("Fonts: {e}"),
        }
        let mut words = words.into_iter();
        let choice = Choice {
            default_shell,
            preset: words.next(),
            fonts: words.collect(),
        };
        plan(&state, Some(&offers), &choice, &system)
    };
    for step in &steps {
        println!("- {}\n    {}", step.title, step.describe());
    }
    if install {
        run(
            &steps,
            Path::new(""),
            &Stop::default(),
            &|event| match event {
                Event::Started(i) => println!("== {}", steps[i].title),
                Event::Line(line) => println!("   {line}"),
                Event::Progress(_) => {}
                Event::Finished(_, result) => println!("   {result:?}"),
            },
        )
        .await;
    }
}
