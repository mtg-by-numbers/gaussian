//! "Each player secretly chooses a number" over the real cards (CR 101.4). Real cards, cited by Oracle id. Skips,
//! saying so, when the release is absent.

gx_alloc::install!();

#[path = "named_faces/mod.rs"]
mod named_faces;

use gx_front::{lower, ogram};

fn release() -> Option<ogram::Release> {
    let Some(dir) = ogram::default_dir() else {
        println!("secret_choice: SKIP: {}", ogram::ABSENT);
        return None;
    };
    Some(ogram::Release::open(&dir).expect("the pinned release checks"))
}

/// Any number, or one of at least 0: with what the card reads of the numbers after the reveal.
const FROM_ZERO: [(&str, &[&str]); 2] = [
    ("10aff3f6-8347-4e1b-b8e7-c204c9e46657", &["Of(", "Highest", "Lowest"]),
    ("8efcd591-c576-4d25-9670-578c5e3263a1", &["Of(", "Highest"]),
];
/// A number greater than 0: a question from above 0 offers too few.
const FROM_ONE: &str = "4a10c945-";

#[test]
fn a_secret_number_from_zero_lowers_and_one_from_above_zero_is_refused_by_name() {
    let Some((schema, faces)) = named_faces::faces(release, include_str!("secret_choice.rs")) else {
        return;
    };
    let (mut seen, mut refused) = (0, 0);
    for f in faces.iter().filter(|f| f.pool && f.status == "unique") {
        let id = f.oracle_id.as_str();
        let low = lower::judge(&schema, f);
        if let Some((_, reads)) = FROM_ZERO.iter().find(|c| c.0 == id) {
            seen += 1;
            let card = format!("{:?}", low.unwrap_or_else(|e| panic!("{id}: {e:?}")).card);
            let at = |w: &str| card.find(w).unwrap_or_else(|| panic!("{id}: no {w}"));
            let (choice, reveal) = (at("Secret(Number("), at("Secret(Reveal)"));
            assert!(choice < reveal, "{id}");
            for r in *reads {
                assert!(at(&format!("Secret({r}")) > reveal, "{id}: {r}");
            }
        } else if id.starts_with(FROM_ONE) {
            refused += 1;
            let rs = low.expect_err("refused");
            assert_eq!(rs, ["shape:secret choice of a number from above 0"], "{id}");
        }
    }
    assert_eq!((seen, refused), (2, 1), "all three cards are in the release");
}
