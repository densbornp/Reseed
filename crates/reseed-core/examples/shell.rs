//! Shows what is missing for the shell setup, and sets it up with `--install`:
//! `cargo run -p reseed-core --example shell -- [--install] [--default] [preset] [font…]`

use std::path::Path;

use reseed_core::install::{Event, Stop, run};
use reseed_core::shell::{Choice, State, offers, plan};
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
    let state = State::read().expect("no home folder");
    println!("{state:#?}");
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
    let steps = plan(&state, Some(&offers), &choice, &System::detect());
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
