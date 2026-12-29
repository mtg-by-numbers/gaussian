//! Two "any number of target" words in one triggered ability (CR 115.1d,
//! 601.2c, 603.3d): the words would share the eight places an ability may target, four each, so
//! the ability is refused until it has two runs (#4344).
//! Real card, cited by Oracle id. Skips, saying so, when the release is absent.

gx_alloc::install!();

use gx_front::census::Schema;
use gx_front::lower;
use gx_front::ogram;

/// An artifact creature whose enter trigger puts a counter on any number of
/// target creatures and another kind on any number of target artifacts.
const TWO_WORDS: &str = "44b90948-e85a-4f69-a9e2-aba63775ba40";

#[test]
fn two_any_number_words_in_one_trigger_are_refused_by_name() {
    let Some(dir) = ogram::default_dir() else {
        println!("two_any_words: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let schema = Schema::new(&rel.schema).expect("schema types");
    let mut seen = 0;
    rel.faces(|f, _| {
        if f.pool && f.status == "unique" && f.oracle_id == TWO_WORDS {
            seen += 1;
            let low = lower::judge(&schema, f);
            let why = format!("{:?}", low.err());
            assert!(why.contains("word of any number past eight places"), "{TWO_WORDS}: {why}");
        }
    })
    .expect("faces decode");
    assert_eq!(seen, 1, "the card is in the release");
}
