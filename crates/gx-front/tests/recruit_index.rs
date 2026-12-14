//! A keyword action reads its own earlier effect at the index it has in the body
//! it lands in (CR 608.2c, 701.70a); the samples are written by hand.

gx_alloc::install!();

use gx_front::ir::effect::Effect;
use gx_front::ir::filter::ObjSet;
use gx_front::ir::flow::Cond;
use gx_front::ir::value::Value as Num;
use gx_front::json::parse;
use gx_front::lower::ability::body;

const GAIN: &str = r#"{"args":{"operation":{"args":{"amount":{"args":1,"kind":"Constant"},"players":{"args":{"kind":"AbilityController"},"kind":"One"}},"kind":"GainLife"},"result":7},"kind":"Effect"}"#;
const RECRUIT: &str = r#"{"args":{"operation":{"args":{"action":"Recruit","actor":{"args":{"kind":"AbilityController"},"kind":"One"}},"kind":"Keyword"},"result":4294967294},"kind":"Effect"}"#;

/// (position of each recruit's test, the discard index it reads).
fn reads(parts: &[&str]) -> Vec<(usize, u8)> {
    let v = parse(format!(r#"{{"instructions":[{}]}}"#, parts.join(",")).as_bytes()).unwrap();
    let b = body(Some(&v), Vec::new()).unwrap();
    let test = |e: &Effect| match e {
        Effect::If { cond: Cond::Compare(Num::Count(s), ..), .. } => match &**s {
            ObjSet::MovedWhere(k, _) => Some(*k),
            _ => None,
        },
        _ => None,
    };
    b.effects.iter().enumerate().filter_map(|(at, e)| test(e).map(|k| (at, k))).collect()
}

/// Red before the repair: the index was 1 whatever came before.
#[test]
fn a_recruit_reads_its_own_discard_after_other_effects() {
    assert_eq!(reads(&[GAIN, RECRUIT]), vec![(3, 2)]);
    assert_eq!(reads(&[RECRUIT, RECRUIT]), vec![(2, 1), (5, 4)]);
}
