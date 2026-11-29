//! Generates this crate's records from the specs (tools/gen).

include!("../../tools/gen/cargo_gen.rs");

fn main() {
    generate("gx-prog", false);
}
