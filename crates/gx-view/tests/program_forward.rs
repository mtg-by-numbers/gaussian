//! Every `Program` method is in `forward_program!`, the one list every
//! wrapper program forwards through (`impl Program for &T`, gx-web's table
//! `Book`): a method missing there would answer its default on a wrapped
//! program, as landwalk and flex mana once did on web tables. Read from the
//! source, so a method added to the trait alone fails here.

gx_alloc::install!();

const PART: &str = include_str!("../src/ce/part.rs");

/// The names of the `fn`s at `indent` in the block that starts at `head`
/// and ends at the first line that is `end`.
fn names(head: &str, indent: &str, end: &str) -> Vec<String> {
    let start = PART.find(head).expect("the block is in part.rs");
    let mut out = Vec::new();
    for line in PART[start..].lines().skip(1) {
        if line == end {
            break;
        }
        if let Some(rest) = line
            .strip_prefix(indent)
            .and_then(|l| l.strip_prefix("fn "))
        {
            let name: String = rest
                .chars()
                .take_while(|c| *c == '_' || c.is_alphanumeric())
                .collect();
            out.push(name);
        }
    }
    out.sort();
    out
}

#[test]
fn every_program_method_is_forwarded() {
    let trait_fns = names("pub trait Program {", "    ", "}");
    let forwarded = names("macro_rules! forward_program {", "        ", "}");
    assert!(trait_fns.len() >= 26, "{trait_fns:?}");
    assert_eq!(trait_fns, forwarded);
}

#[test]
fn a_borrowed_program_forwards_through_the_macro() {
    assert!(PART.contains("Program for &T {\n    crate::forward_program!(self => (**self));\n}"));
}
