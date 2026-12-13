//! (i) A declaration root: its candidates are a subset of the macro variants
//! `{BASE, NONE, ALL}`, the choice is the chosen variant's first step, and
//! `macro_step` plays each variant through the declaration with a legal step
//! every time. A later decision of the same declaration is not searched.

use gx_core::control::{Env, Outcome as Step, StoreRng, apply};
use gx_search::sim::{Config, Never, Root, SearchCtx};
use gx_search::tree::Searcher;
use gx_search::tree::key::MACRO;
use gx_search::tree::macros::{NO_STEP, Variant, macro_step};
use gx_state::journal::NoJournal;
use gx_state::play::scratch::Scratch;

use super::roots::{self, St};

const VARIANTS: [Variant; 3] = [Variant::Base, Variant::None, Variant::All];

#[test]
fn a_declaration_root_searches_macro_variants() {
    let _g = super::GATE.read().unwrap_or_else(|e| e.into_inner());
    let Some(fx) = roots::build() else {
        return;
    };
    let r = &fx.attack;
    let program = fx.program();
    let cfg = Config {
        sims: 48,
        ..Config::DEFAULT
    };
    let mut s = Searcher::new(program);
    let root = Root::new(&r.g, &r.d, program, r.dec, &r.codes);
    let o = s.run(&root, &SearchCtx { seed: super::SEED }, &cfg, &mut Never);
    eprintln!("tree: (i) {}: {o:?}", r.label);
    assert!(o.searched && o.root_n >= 2, "{o:?}");
    let mut seen = Vec::new();
    for k in &o.root_keys[..usize::from(o.root_n)] {
        assert_eq!(
            k.class(),
            MACRO,
            "a declaration candidate is a macro: {k:?}"
        );
        let v = VARIANTS
            .into_iter()
            .find(|v| *v as u8 == k.aux())
            .unwrap_or_else(|| panic!("no such variant: {k:?}"));
        assert!(!seen.contains(&v), "variant {v:?} twice");
        seen.push(v);
    }
    assert_eq!(
        seen[0],
        Variant::Base,
        "the base answer is the first candidate"
    );
    let chosen = o.variant.expect("a declaration root chooses a variant");
    assert_eq!(
        macro_step(chosen, &r.g, &r.dec, &r.codes, o.base),
        o.choice,
        "the choice is the chosen variant's first step"
    );
    for &v in &seen {
        if v == Variant::Base {
            continue;
        }
        let steps = play(r, program, v);
        eprintln!("tree: (i) variant {v:?}: {steps} steps to the end of the declaration");
        assert!(steps >= 1, "variant {v:?} played nothing");
    }
    // A later decision of the declaration is the base answer, unsearched.
    let later = Root::new(&r.g, &r.d, program, r.dec, &r.codes).after(Some(&r.dec));
    let o = s.run(&later, &SearchCtx { seed: super::SEED }, &cfg, &mut Never);
    assert!(
        !o.searched,
        "a later declaration decision was searched: {o:?}"
    );
    assert_eq!(o.choice, o.base);
    assert_eq!(o.sims, 0);
}

/// Plays `v` from the root through its declaration in a copy of the root,
/// one `macro_step` per decision; panics on a step with no legal answer.
fn play(r: &roots::Root, program: &dyn gx_view::ce::part::Program, v: Variant) -> u32 {
    let mut g: Box<St> = Box::new(*r.g);
    let mut d = Box::new(*r.d);
    let mut x = Box::new(Scratch::ZERO);
    let mut buf = [0u32; 1024];
    let mut dec = r.dec;
    let mut steps = 0;
    loop {
        let n = roots::list_codes(&mut x, &mut g, &mut d, program, &dec, &mut buf);
        let at = macro_step(v, &g, &dec, &buf[..n], NO_STEP);
        assert_ne!(at, NO_STEP, "variant {v:?}: no legal step after {steps}");
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, program, &mut *x);
        let o =
            apply::<NoJournal, (), St, StoreRng>(&mut g, &mut d, &mut (), &mut env, dec.tag, at)
                .expect("variant step applies");
        steps += 1;
        assert!(steps <= n as u32 + 1, "variant {v:?} does not end");
        match o {
            Step::Decision(nd)
                if (nd.kind, nd.answerer, nd.frame) == (dec.kind, dec.answerer, dec.frame) =>
            {
                dec = nd;
            }
            _ => return steps,
        }
    }
}

/// A stand-in base policy: the first listed attack, else `DONE`.
fn first_attack(codes: &[u32]) -> u16 {
    use gx_core::legal::operand::{Action, decode};
    let at = |f: fn(Action) -> bool| codes.iter().position(|&c| f(decode(c)));
    at(|a| matches!(a, Action::Attack { .. }))
        .or_else(|| at(|a| a == Action::Done))
        .map_or(NO_STEP, |i| i as u16)
}

fn focus_cfg(on: bool) -> Config {
    Config {
        sims: 48,
        attack_focus: on,
        ..Config::DEFAULT
    }
}

/// The variants the root offers under `cfg`, with each one's first code.
fn offered(fx: &roots::Fixture, cfg: &Config) -> Vec<(Variant, u16)> {
    use gx_search::tree::macros::macro_candidates_for;
    let r = &fx.attack;
    let base = first_attack(&r.codes);
    let c = macro_candidates_for(
        &r.g,
        &r.dec,
        &r.codes,
        (r.dec.answerer, base),
        (6, cfg.attack_focus),
    );
    c.c[..usize::from(c.n)]
        .iter()
        .map(|c| (c.variant.unwrap(), c.code))
        .collect()
}

#[test]
fn attack_focus_offers_the_base_attackers_at_another_seat() {
    let _g = super::GATE.read().unwrap_or_else(|e| e.into_inner());
    let Some(fx) = roots::build() else {
        return;
    };
    let on = offered(&fx, &focus_cfg(true));
    let off = offered(&fx, &focus_cfg(false));
    eprintln!("tree: attack_focus on {on:?} off {off:?}");
    assert!(on.iter().any(|(v, _)| v.focus().is_some()), "{on:?}");
    assert!(off.iter().all(|(v, _)| v.focus().is_none()), "{off:?}");
    let today: Vec<_> = on.iter().filter(|(v, _)| v.focus().is_none()).collect();
    assert_eq!(today.len(), off.len(), "off is today's candidates");
    for (v, code) in on.iter().filter(|(v, _)| v.focus().is_some()) {
        let shared = on.iter().filter(|(w, c)| w != v && c == code).count();
        assert_eq!(shared, 0, "{v:?} shares its first code: {on:?}");
    }
}

#[test]
fn attack_focus_never_offers_a_seat_that_left() {
    let _g = super::GATE.read().unwrap_or_else(|e| e.into_inner());
    let Some(mut fx) = roots::build() else {
        return;
    };
    let seat = fx.attack.dec.answerer;
    let live_before = offered(&fx, &focus_cfg(true));
    for k in 1..4u8 {
        let t = (seat + k) % 4;
        fx.attack.g.header.seat_fields[core::mem::offset_of!(gx_state::store::d13_multiplayer::SeatHeader, left)] |= 1 << t;
        let now = offered(&fx, &focus_cfg(true));
        for (v, _) in &now {
            assert_ne!(v.focus(), Some(k), "left seat {t} offered: {now:?}");
        }
    }
    assert!(!live_before.is_empty());
}

#[test]
fn attack_focus_variants_play_through_the_declaration() {
    use gx_core::legal::operand::{Action, Ref, decode};
    let _g = super::GATE.read().unwrap_or_else(|e| e.into_inner());
    let Some(fx) = roots::build() else {
        return;
    };
    let r = &fx.attack;
    let program = fx.program();
    for v in gx_search::tree::macros::FOCUS {
        let k = v.focus().unwrap();
        let to = (r.dec.answerer + k) % 4;
        let mut g: Box<St> = Box::new(*r.g);
        let mut d = Box::new(*r.d);
        let mut x = Box::new(Scratch::ZERO);
        let mut buf = [0u32; 1024];
        let mut dec = r.dec;
        let mut steps = 0;
        loop {
            let n = roots::list_codes(&mut x, &mut g, &mut d, program, &dec, &mut buf);
            let base = first_attack(&buf[..n]);
            let at = macro_step(v, &g, &dec, &buf[..n], base);
            assert_ne!(at, NO_STEP);
            if let Action::Attack { target, .. } = decode(buf[usize::from(at)]) {
                let own = at == base;
                assert!(own || target == Ref::Seat(to), "{v:?}: {target:?}");
            }
            let mut src = StoreRng;
            let mut env = Env::new(&mut src, program, &mut *x);
            let o = apply::<NoJournal, (), St, StoreRng>(
                &mut g, &mut d, &mut (), &mut env, dec.tag, at,
            )
            .expect("variant step applies");
            steps += 1;
            assert!(steps <= n as u32 + 1, "{v:?} does not end");
            match o {
                Step::Decision(nd)
                    if (nd.kind, nd.answerer, nd.frame) == (dec.kind, dec.answerer, dec.frame) =>
                {
                    dec = nd;
                }
                _ => break,
            }
        }
        assert!(steps >= 1);
    }
}

#[test]
fn a_focused_search_plays_its_variants_without_a_failed_macro() {
    let _g = super::GATE.read().unwrap_or_else(|e| e.into_inner());
    let Some(fx) = roots::build() else {
        return;
    };
    let r = &fx.attack;
    let program = fx.program();
    let root = Root::new(&r.g, &r.d, program, r.dec, &r.codes);
    let mut s = Searcher::new(program);
    let o = s.run(&root, &SearchCtx { seed: super::SEED }, &focus_cfg(true), &mut Never);
    assert!(o.searched && o.root_n >= 2, "{o:?}");
    assert_eq!(o.macro_failed, 0, "a missing pair falls back to the base: {o:?}");
    let aux: Vec<u8> = o.root_keys[..usize::from(o.root_n)].iter().map(|k| k.aux()).collect();
    for (i, a) in aux.iter().enumerate() {
        assert!(!aux[..i].contains(a), "variant {a} twice: {aux:?}");
    }
}
