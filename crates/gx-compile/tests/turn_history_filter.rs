//! Compilation of per-object this-turn history `Filter` variants (CR 120.2a,
//! 120.3, 120.3d, 400.7, 403.4, 508.4, 508.6, 701.15a): positive and negated
//! forms compile to their residual atoms, share `needs::DEFENDER`, report
//! `facet::DESIGNATION` in `self_reads`, and evaluate against
//! `Candidate::turn_history`.

gx_alloc::install!();

use gx_compile::filter::{Site, Subtypes, compile, type_bit};
use gx_ir::filter::{CardType, Filter};
use gx_prog::filter::{self, Candidate, FilterCx, atom, cmp, sig, turn_history};
use gx_prog::op::spec::facet;

fn creature(th: u8) -> Candidate {
    Candidate {
        sig: 1u128 << (sig::TYPES + type_bit(CardType::Creature)),
        turn_history: th,
        ..Candidate::default()
    }
}

#[test]
fn positive_and_negated_turn_history_filters_compile_and_evaluate() {
    let st = Subtypes::default();
    let cases = [
        (
            Filter::EnteredThisTurn,
            atom::ENTERED_THIS_TURN,
            turn_history::ENTERED,
        ),
        (
            Filter::WasDealtDamageThisTurn,
            atom::WAS_DEALT_DAMAGE_THIS_TURN,
            turn_history::WAS_DEALT_DAMAGE,
        ),
        (
            Filter::AttackedThisTurn,
            atom::ATTACKED_THIS_TURN,
            turn_history::ATTACKED,
        ),
        (
            Filter::DealtDamageThisTurn,
            atom::DEALT_DAMAGE_THIS_TURN,
            turn_history::DEALT_DAMAGE,
        ),
    ];
    let cx = FilterCx::default();
    for (variant, want_kind, bit) in cases {
        let pos_ir = Filter::AllOf(vec![Filter::Type(CardType::Creature), variant.clone()]);
        let pos = compile(&pos_ir, Site::Other, &st).expect("positive compiles");
        assert_eq!(pos.atoms_n, 1);
        assert_eq!(pos.atoms[0].kind, want_kind);
        assert_eq!(pos.atoms[0].cmp, cmp::EQ);
        assert!(pos.reads_defender());
        assert!(pos.reads_turn_history());
        assert_ne!(pos.self_reads & facet::DESIGNATION, 0);
        assert!(filter::test(&pos, &creature(bit), &cx));
        assert!(!filter::test(&pos, &creature(0), &cx));

        let neg_ir = Filter::AllOf(vec![
            Filter::Type(CardType::Creature),
            Filter::Not(Box::new(variant)),
        ]);
        let neg = compile(&neg_ir, Site::Other, &st).expect("negated compiles");
        assert_eq!(neg.atoms_n, 1);
        assert_eq!(neg.atoms[0].kind, want_kind);
        assert_eq!(neg.atoms[0].cmp, cmp::NE);
        assert!(neg.reads_defender());
        assert!(neg.reads_turn_history());
        assert!(!filter::test(&neg, &creature(bit), &cx));
        assert!(filter::test(&neg, &creature(0), &cx));
    }
}
