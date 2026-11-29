//! Generates this crate's records and event kinds from the specs (tools/gen).

include!("../../tools/gen/cargo_gen.rs");

fn main() {
    generate("gx-state", true);
}
