//! Per-object this-turn history filter atoms (CR 120.2a, 120.3, 120.3d, 400.7,
//! 403.4, 508.4, 508.6, 701.15a): each reads its bit of `Candidate::turn_history`,
//! shares `needs::DEFENDER` so `Filter` keeps its exact size and padding, reports
//! `facet::DESIGNATION` in `self_reads`, and round-trips through `Filter::encode`
//! and `Filter::decode`.

gx_alloc::install!();

use gx_prog::filter::{
    self, Atom, Candidate, Filter, FilterCx, MAX_WORDS, atom, cmp, needs, turn_history,
};
use gx_prog::op::spec::facet;

/// `Filter` size must not grow when per-object this-turn history atoms share
/// `needs::DEFENDER` (owner decision 12-11 on #3607).
const _: () = assert!(core::mem::size_of::<Filter>() == 320);

fn with(kind: u8, op: u8) -> Filter {
    let mut f = Filter::ANY;
    f.atoms[0] = Atom {
        kind,
        cmp: op,
        value: 1,
        clauses: 0xff,
    };
    f.atoms_n = 1;
    f.with_reads()
}

fn cand(turn_history: u8) -> Candidate {
    Candidate {
        turn_history,
        ..Candidate::default()
    }
}

#[test]
fn filter_size_is_unchanged() {
    assert_eq!(core::mem::size_of::<Filter>(), 320);
}

#[test]
fn each_atom_tests_its_own_turn_history_bit_and_complement() {
    let cases = [
        (atom::WAS_DEALT_DAMAGE_THIS_TURN, turn_history::WAS_DEALT_DAMAGE),
        (atom::ATTACKED_THIS_TURN, turn_history::ATTACKED),
        (atom::DEALT_DAMAGE_THIS_TURN, turn_history::DEALT_DAMAGE),
    ];
    let all = turn_history::ENTERED
        | turn_history::WAS_DEALT_DAMAGE
        | turn_history::ATTACKED
        | turn_history::DEALT_DAMAGE;
    assert_eq!(all, 0b1111);
    let cx = FilterCx::default();
    for (kind, bit) in cases {
        let pos = with(kind, cmp::EQ);
        let neg = with(kind, cmp::NE);
        assert!(filter::test(&pos, &cand(bit), &cx));
        assert!(filter::test(&pos, &cand(all), &cx));
        assert!(!filter::test(&pos, &cand(0), &cx));
        assert!(!filter::test(&pos, &cand(all & !bit), &cx));

        assert!(!filter::test(&neg, &cand(bit), &cx));
        assert!(filter::test(&neg, &cand(0), &cx));
        assert!(filter::test(&neg, &cand(all & !bit), &cx));
    }
}

#[test]
fn atoms_share_needs_defender_report_designation_and_roundtrip_codec() {
    for kind in [
        atom::FACT,
        atom::WAS_DEALT_DAMAGE_THIS_TURN,
        atom::ATTACKED_THIS_TURN,
        atom::DEALT_DAMAGE_THIS_TURN,
    ] {
        let f = with(kind, cmp::EQ);
        assert!(f.reads_defender());
        assert!(f.reads_turn_history());
        assert_ne!(f.needs & needs::DEFENDER, 0);
        assert_eq!(f.self_reads, facet::DESIGNATION);
        assert_eq!((f.chars_reads, f.ctx_reads), (0, 0));

        let mut buf = [0u32; MAX_WORDS];
        let n = f.encode(&mut buf);
        assert!(n > 0);
        let dec = Filter::decode(&buf[..n]).expect("decodes");
        assert!(dec.reads_defender());
        assert!(dec.reads_turn_history());
        assert_eq!(dec.needs, f.needs);
        assert_eq!(dec.atoms[0], f.atoms[0]);
    }
    assert!(!Filter::ANY.reads_turn_history());
}

/// `FACT` reads the one bit its number names: 0 to 15 in `desig`, from 16 on in `turn_history`
/// (CR 109.3, 701.37b, 702.171b, 403.4).
#[test]
fn the_fact_atom_reads_its_own_bit_alone() {
    use atom::fact;
    let cx = FilterCx::default();
    for n in [
        fact::MONSTROUS,
        fact::RENOWNED,
        fact::SUSPECTED,
        fact::PREPARED,
        fact::SADDLED,
        fact::HARNESSED,
        fact::LEFT_UNLOCKED,
        fact::RIGHT_UNLOCKED,
        fact::PAID_OPTION,
        fact::ENTERED,
    ] {
        let of = |bits: u32| Candidate {
            desig: bits as u16,
            turn_history: (bits >> 16) as u8,
            ..Candidate::default()
        };
        let ask = |c| {
            let mut f = with(atom::FACT, c);
            f.atoms[0].value = n;
            f.with_reads()
        };
        let (only, rest) = (of(1 << n), of(!(1 << n)));
        assert!(filter::test(&ask(cmp::EQ), &only, &cx), "fact {n}");
        assert!(!filter::test(&ask(cmp::EQ), &rest, &cx), "fact {n}");
        assert!(filter::test(&ask(cmp::NE), &rest, &cx), "fact {n}");
        assert!(!filter::test(&ask(cmp::NE), &only, &cx), "fact {n}");
    }
}
