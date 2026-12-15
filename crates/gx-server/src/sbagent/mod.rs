//! `gx-server::sbagent`: SpellBench v2 Agent Role (`gx-sbagent`) NDJSON driver.
//! Design: [28-rl-interface-spec.md](../../../../docs/hld/28-rl-interface-spec.md).

pub mod choice;
pub mod msg;
pub mod policy;

use std::io::{self, BufRead, Read, Write};

use crate::json::Out;
use crate::sbagent::msg::{
    PROTOCOL, ReqType, canonical_json, parse_choose, parse_envelope, parse_game_over,
    parse_game_start, push_canonical_str,
};
use crate::sbagent::policy::Policy;
use gx_front::json::{Value, parse};

pub const MAX_LINE_BYTES: usize = 8 * 1024 * 1024;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AgentConfig {
    pub name: String,
    pub version: String,
    pub echo: bool,
    pub stats: bool,
}
impl Default for AgentConfig {
    fn default() -> Self {
        let (n, v) = ("gx-sbagent".into(), env!("CARGO_PKG_VERSION").into());
        Self {
            name: n,
            version: v,
            echo: true,
            stats: false,
        }
    }
}

pub struct Agent<P: Policy> {
    cfg: AgentConfig,
    pub policy: P,
    decisions: u64,
}
impl<P: Policy> Agent<P> {
    pub fn new(cfg: AgentConfig, policy: P) -> Self {
        Self {
            cfg,
            policy,
            decisions: 0,
        }
    }
    pub fn serve_lines<R: BufRead, W: Write>(&mut self, mut r: R, mut w: W) -> io::Result<()> {
        let mut buf = Vec::new();
        while let Some(ok) = read_line(&mut r, &mut buf, MAX_LINE_BYTES)? {
            let mut out = Out::new();
            match ok.then(|| core::str::from_utf8(&buf).ok()).flatten() {
                Some(line) => self.handle_line(line, &mut out),
                None => write_err(&mut out, "", "malformed_json", "bad framing"),
            }
            writeln!(w, "{}", out.as_str()).and_then(|()| w.flush())?;
        }
        Ok(())
    }
    pub fn handle_line(&mut self, line: &str, out: &mut Out) {
        let Ok(val) = parse(line.as_bytes()) else {
            return write_err(out, "", "malformed_json", "invalid JSON");
        };
        let env = match parse_envelope(&val) {
            Ok(e) => e,
            Err((code, rid, m)) => return write_err(out, &rid, code, &m),
        };
        let rid = &env.request_id;
        match env.request_type {
            ReqType::Hello => {
                out.obj().obj_at("bot");
                kv(out, "name", &self.cfg.name);
                kv(out, "version", &self.cfg.version);
                out.end_obj().raw("extensions_accepted", "[]");
                kv(out, "protocol", PROTOCOL);
                kv(out, "request_id", rid);
                out.raw("requires", r#"{"extensions":[],"observation":[]}"#);
                out.str("response_type", "hello_ok").end_obj();
            }
            ReqType::Choose => self.handle_choose(&val, rid, out),
            rt => {
                if rt == ReqType::GameStart {
                    self.decisions = 0;
                    self.policy.game_start(&parse_game_start(&val));
                } else if rt == ReqType::GameOver {
                    let over = parse_game_over(&val);
                    self.policy.game_over(&over);
                    self.cfg.stats.then(|| self.flush_stats(&over));
                }
                write_env(out.obj(), rid, "ack").end_obj();
            }
        }
    }
    fn handle_choose(&mut self, val: &Value, rid: &str, out: &mut Out) {
        let req = parse_choose(val);
        self.decisions += 1;
        let p = self.policy.choose(&req);
        let cs = &req.decision.candidates;
        let cand = cs.iter().find(|c| c.candidate_id == p).or(cs.first());
        let cid = cand.map_or(0, |c| c.candidate_id);
        write_env(out.obj(), rid, "choice")
            .obj_at("selection")
            .uint("candidate_id", cid)
            .uint("seat_step", req.decision.seat_step);
        if self.cfg.echo
            && let Some(c) = cand
        {
            out.raw("semantic_echo", &canonical_json(&c.semantic.raw_semantic));
        }
        out.end_obj().end_obj();
    }
    fn flush_stats(&self, over: &msg::GameOver) {
        let mut o = Out::new();
        let s = self.policy.stats_json().unwrap_or_else(|| {
            o.obj().uint("decisions", self.decisions);
            kv(&mut o, "game_id", &over.game_id);
            kv(&mut o, "outcome", &over.outcome);
            kv(&mut o, "reason", &over.reason);
            o.end_obj().as_str().to_owned()
        });
        let _ = writeln!(io::stderr().lock(), "{s}");
    }
}

fn read_line<R: BufRead>(r: &mut R, buf: &mut Vec<u8>, cap: usize) -> io::Result<Option<bool>> {
    buf.clear();
    let n = r.by_ref().take(cap as u64 + 2).read_until(b'\n', buf)?;
    if n == 0 {
        return Ok(None);
    }
    if buf.pop_if(|b| *b == b'\n').is_none() && n == cap + 2 {
        let _ = r.skip_until(b'\n')?;
        return Ok(Some(false));
    }
    buf.pop_if(|b| *b == b'\r');
    Ok(Some(buf.len() <= cap))
}
fn kv(out: &mut Out, key: &str, val: &str) {
    let mut s = String::new();
    push_canonical_str(&mut s, val);
    out.raw(key, &s);
}
fn write_env<'a>(out: &'a mut Out, rid: &str, rt: &str) -> &'a mut Out {
    kv(out.str("protocol", PROTOCOL), "request_id", rid);
    out.str("response_type", rt)
}
fn write_err(out: &mut Out, rid: &str, code: &str, msg: &str) {
    out.obj().obj_at("error");
    kv(out, "code", code);
    kv(out, "message", msg);
    write_env(out.end_obj(), rid, "error").end_obj();
}
