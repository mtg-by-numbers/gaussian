//! A pool card whose characteristic-defining ability sets only one of power and
//! toughness (a `*/N` or `N/*` card; CR 208.2a, 604.3) keeps the other side's
//! printed number as its base size, so it is no 0/0 once it is a creature (CR
//! 704.5f), whether printed a creature or a Vehicle (CR 301.7b). Reads the
//! pinned release and skips when it is absent.

gx_alloc::install!();

use gx_front::census::Schema;
use gx_front::ir::ability::Ability;
use gx_front::ir::cda::CdaChange;
use gx_front::ir::change::Change;
use gx_front::ir::statics::Scope;
use gx_front::lower;
use gx_front::ogram;

/// Which side the card's own ability sets (not one it grants another object): `Some(true)` power, `Some(false)`
/// toughness, `None` neither alone.
fn side_set(card: &gx_front::ir::card::Card) -> Option<bool> {
    card.abilities.iter().find_map(|a| {
        let Ability::Static(s) = a else { return None };
        if s.scope != Scope::This {
            return None;
        }
        s.changes.iter().find_map(|c| match c {
            Change::Cda(x) => match x.change {
                CdaChange::SetPower(_) | CdaChange::SetPowerCount(_) => Some(true),
                CdaChange::SetToughness(_) => Some(false),
                _ => None,
            },
            _ => None,
        })
    })
}

#[test]
fn a_size_set_on_one_side_keeps_the_printed_number_of_the_other() {
    let Some(dir) = ogram::default_dir() else {
        println!("size_one_side: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let schema = Schema::new(&rel.schema).expect("schema types");
    let (mut found, mut bad) = (Vec::new(), Vec::new());
    rel.faces(|f, _| {
        if !f.pool {
            return;
        }
        let Ok(l) = lower::judge(&schema, f) else {
            return;
        };
        let Some(power) = side_set(&l.card) else {
            return;
        };
        let sides = f.card.get("characteristics").and_then(|c| c.get("power_toughness"));
        let printed = sides.and_then(|s| s.arr()).and_then(|s| {
            let n = |x: &gx_front::json::Value| x.int().and_then(|x| i16::try_from(x).ok());
            Some((n(s.first()?), n(s.get(1)?)))
        });
        let other = printed.and_then(|(p, t)| if power { t } else { p });
        let kept = l.card.pt.map(|(p, t)| if power { t } else { p });
        found.push(f.name.clone());
        if other.is_none() || kept != other {
            bad.push(format!("{}: printed {printed:?}, card {:?}", f.name, l.card.pt));
        }
    })
    .expect("faces decode");
    println!("size_one_side: {} cards: {found:?}", found.len());
    assert!(bad.is_empty(), "{bad:?}");
}
