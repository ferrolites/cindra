//! Rewrites the markup reference of the Cindra agent skill from the compiler.
//!
//!   cargo run -p cindra-compiler --example skill

use std::error::Error;
use std::fs;

fn main() -> Result<(), Box<dyn Error>> {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../skills/cindra/references/markup.md"
    );
    fs::write(path, cindra_compiler::reference_file())?;
    println!("wrote {path}");
    Ok(())
}
