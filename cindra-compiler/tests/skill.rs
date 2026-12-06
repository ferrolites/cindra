//! The skill's reference is what the compiler says it is.

#[test]
fn the_skill_reference_is_up_to_date() {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../skills/cindra/references/markup.md"
    );
    let saved = std::fs::read_to_string(path)
        .expect("skills/cindra/references/markup.md exists")
        .replace("\r\n", "\n");
    assert!(
        saved == cindra_compiler::reference_file(),
        "markup.md is out of date; run `cargo run -p cindra-compiler --example skill`"
    );
}
