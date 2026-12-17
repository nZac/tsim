//! Headless play: no window; an agent drives one company over stdin/stdout and
//! time only moves when it asks (`wait`). Good for testing agents and for
//! letting one play a whole game quickly.
//!
//! `sim --headless [--seed HEX] [--size 0-4] [--water 0-4] [--flat] [--rivals N] [--as ID] [--difficulty easy|normal|hard]`

use crate::agent::{self, Outcome, Reply};
use crate::sim::company::CompanyId;
use crate::sim::{Difficulty, Sim};
use crate::world::World;
use serde_json::json;
use std::io::{BufRead, Write};

pub struct Options {
    pub seed: u64,
    pub size_step: usize,
    pub water_step: usize,
    pub flat: bool,
    pub rivals: usize,
    pub company: CompanyId,
    pub difficulty: Difficulty,
}

pub fn run(o: Options) {
    let world = if o.flat {
        World::flat(1, o.seed, o.size_step)
    } else {
        World::generate_with_id(1, o.seed, o.size_step, o.water_step)
    };
    let mut sim = Sim::new_with(&world, o.rivals.max(o.company as usize), o.difficulty);
    sim.companies[o.company as usize].agent = true;
    let stdout = std::io::stdout();
    let mut out = stdout.lock();
    let hello = Reply::ok(json!({
        "hello": "transport sim agent protocol, headless",
        "company": o.company,
        "seed": format!("{:X}", o.seed),
        "difficulty": o.difficulty.label(),
        "send": "{\"op\":\"help\"}",
    }));
    let _ = writeln!(out, "{}", hello.line());
    let _ = out.flush();
    for line in std::io::stdin().lock().lines() {
        let Ok(line) = line else { break };
        if line.trim().is_empty() {
            continue;
        }
        let reply = match agent::handle_line(&mut sim, &world, o.company, &line) {
            Outcome::Now(r) => r,
            Outcome::WaitUntil(tick) => {
                let since = sim.news.last().map_or(0, |n| n.id);
                while sim.tick < tick {
                    sim.step(&world);
                }
                waited(&sim, o.company, since)
            }
        };
        let _ = writeln!(out, "{}", reply.line());
        let _ = out.flush();
    }
}

/// The reply to a finished wait: the date, money and what happened meanwhile.
pub fn waited(sim: &Sim, company: CompanyId, since: u32) -> Reply {
    let news: Vec<_> = sim
        .news
        .iter()
        .filter(|n| n.id > since)
        .map(|n| json!({ "id": n.id, "text": n.text, "tile": n.tile }))
        .collect();
    let c = sim.company(company);
    Reply::ok(json!({
        "date": sim.date().label(),
        "money": c.money,
        "bankrupt": c.bankrupt,
        "news": news,
    }))
}
