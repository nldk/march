use clap::Parser;

/// MARCH Assembles Readable Clausewitz Hacks.
#[derive(Parser)]
#[command(name = "march", version, about)]
struct Cli {}

fn main() {
    let _cli = Cli::parse();
}
