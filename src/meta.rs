//! Meta-descriptors: named changes to the GlassBox structures.
//!
//! The rules, maps, networks and agents of a run are stable. A meta-descriptor (a technology,
//! a law, a season) is a list of changes to them: railways double the speed of agents on the
//! rail network, a filter halves what a factory emits. The base structures are never edited:
//! the structures in force are the base ones with the active meta-descriptors applied in the
//! order they became active, so switching one off gives back exactly what was there before.
//!
//! ```text
//! meta railways
//!     at 20                           # becomes active at time 20, or
//!     when global Science atLeast 50  # once this holds (also: when metric <M> <cmp> <n>)
//!     requires steam                  # and only after this other one
//!     network rail speed *=2
//!     agent Flour reach +=2           # also: speed, via <networks>, private on|off, timed on|off
//!     map Pollution decay 0.2         # also: diffuse, min, max
//!     rule mustardFactory rate 5      # also: inputs, outputs, in <R>, out <R>, on, off
//! end
//! ```

use glassbox::{Block, Cmp, Error, Line, Rules, State};

/// A change to a number: `5` or `=5` sets it, `+=`, `-=`, `*=` and `/=` change it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Op {
    Set(f64),
    Add(f64),
    Sub(f64),
    Mul(f64),
    Div(f64),
}

impl Op {
    pub fn parse(word: &str) -> Option<Op> {
        let (make, rest): (fn(f64) -> Op, &str) = if let Some(r) = word.strip_prefix("+=") {
            (Op::Add, r)
        } else if let Some(r) = word.strip_prefix("-=") {
            (Op::Sub, r)
        } else if let Some(r) = word.strip_prefix("*=") {
            (Op::Mul, r)
        } else if let Some(r) = word.strip_prefix("/=") {
            (Op::Div, r)
        } else {
            (Op::Set, word.strip_prefix('=').unwrap_or(word))
        };
        let v = rest.parse::<f64>().ok().filter(|v| v.is_finite())?;
        let op = make(v);
        (op != Op::Div(0.0)).then_some(op)
    }

    pub fn apply(self, x: f64) -> f64 {
        match self {
            Op::Set(v) => v,
            Op::Add(v) => x + v,
            Op::Sub(v) => x - v,
            Op::Mul(v) => x * v,
            Op::Div(v) => x / v,
        }
    }
}

/// A kind of edge agents travel on.
#[derive(Clone, Debug, PartialEq)]
pub struct Network {
    pub id: String,
    /// Distance covered per tick.
    pub speed: f64,
}

/// How the agents carrying one agent resource travel.
#[derive(Clone, Debug, PartialEq)]
pub struct Agent {
    /// How long a trip may take, in ticks. On edges of length 1 at speed 1 this is GlassBox's
    /// reach in steps.
    pub reach: f64,
    /// Multiplies the speed of the network.
    pub speed: f64,
    /// The networks it can use; empty for all of them.
    pub via: Vec<usize>,
    /// What a sender could not give stays with it for the next tick, up to this much; the
    /// rest is lost. 0: nothing is kept, as in GlassBox.
    pub store: f64,
    /// The load arrives after the whole ticks the trip takes, instead of within the tick.
    pub timed: bool,
    /// Every unit takes from the nearest sender in reach, instead of the senders giving in
    /// their order (GlassBox's way) to whoever is nearest to them.
    pub nearest: bool,
}

/// Everything a meta-descriptor can change.
#[derive(Clone, Debug)]
pub struct Params {
    pub rules: Rules,
    pub networks: Vec<Network>,
    /// By resource; only read for agent resources.
    pub agents: Vec<Agent>,
    pub unit_rule_off: Vec<bool>,
    pub map_rule_off: Vec<bool>,
    /// Rules written `rate <n> together`: they run for every unit (every place) on the same
    /// ticks, instead of each unit having its own turn.
    pub unit_rule_together: Vec<bool>,
    pub map_rule_together: Vec<bool>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum MapField {
    Decay,
    Diffuse,
    Min,
    Max,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum RuleRef {
    Unit(usize),
    Map(usize),
}

#[derive(Clone, Debug, PartialEq)]
pub enum RuleChange {
    Rate(Op),
    /// Everything the rule takes.
    Inputs(Op),
    /// Everything the rule gives.
    Outputs(Op),
    /// What it takes of one resource or map.
    In(String, Op),
    /// What it gives of one resource or map.
    Out(String, Op),
    Enabled(bool),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Change {
    NetworkSpeed(usize, Op),
    AgentReach(usize, Op),
    AgentSpeed(usize, Op),
    AgentStore(usize, Op),
    AgentVia(usize, Vec<usize>),
    AgentPrivate(usize, bool),
    AgentTimed(usize, bool),
    AgentNearest(usize, bool),
    Map(usize, MapField, Op),
    Rule(RuleRef, RuleChange),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Cond {
    /// On an account that an event of the run makes, it does not hold until it is there.
    Global {
        resource: usize,
        cmp: Cmp,
        value: f64,
        account: usize,
    },
    /// On the metric's count in the tick before.
    Metric { metric: usize, cmp: Cmp, value: f64 },
}

impl Cond {
    pub fn holds(&self, s: &State) -> bool {
        match *self {
            Cond::Global {
                resource,
                cmp,
                value,
                account,
            } => s
                .accounts
                .get(account)
                .map_or(false, |a| cmp.test(a[resource], value)),
            Cond::Metric { metric, cmp, value } => {
                cmp.test(s.metrics.get(metric).copied().unwrap_or(0.0), value)
            }
        }
    }
}

#[derive(Clone, Debug)]
pub struct Meta {
    pub name: String,
    pub at: Option<f64>,
    pub when: Vec<Cond>,
    /// Indices of the meta-descriptors that must be active first.
    pub requires: Vec<usize>,
    pub changes: Vec<Change>,
}

impl Meta {
    /// Becomes active by itself, without an event of the timeline.
    pub fn automatic(&self) -> bool {
        self.at.is_some() || !self.when.is_empty() || !self.requires.is_empty()
    }
}

impl Params {
    pub fn network(&self, id: &str) -> Option<usize> {
        self.networks.iter().position(|n| n.id == id)
    }

    pub fn apply(&mut self, change: &Change) {
        match change {
            Change::NetworkSpeed(n, op) => {
                let s = &mut self.networks[*n].speed;
                *s = op.apply(*s).max(0.0);
            }
            Change::AgentReach(r, op) => {
                let a = &mut self.agents[*r];
                a.reach = op.apply(a.reach).max(0.0);
                // GlassBox's own reach counts whole steps: the whole part of this one.
                self.rules.resources[*r].reach = a.reach.floor() as u32;
            }
            Change::AgentStore(r, op) => {
                let a = &mut self.agents[*r];
                a.store = op.apply(a.store).max(0.0);
            }
            Change::AgentSpeed(r, op) => {
                let a = &mut self.agents[*r];
                a.speed = op.apply(a.speed).max(0.0);
            }
            Change::AgentVia(r, via) => self.agents[*r].via = via.clone(),
            Change::AgentPrivate(r, on) => self.rules.resources[*r].private = *on,
            Change::AgentTimed(r, on) => self.agents[*r].timed = *on,
            Change::AgentNearest(r, on) => self.agents[*r].nearest = *on,
            Change::Map(m, field, op) => {
                let d = &mut self.rules.maps[*m];
                match field {
                    MapField::Decay => d.decay = op.apply(d.decay),
                    MapField::Diffuse => d.diffuse = op.apply(d.diffuse),
                    MapField::Min => d.min = op.apply(d.min),
                    MapField::Max => d.max = op.apply(d.max),
                }
            }
            Change::Rule(rule, change) => self.apply_rule(*rule, change),
        }
    }

    fn apply_rule(&mut self, rule: RuleRef, change: &RuleChange) {
        if let RuleChange::Enabled(on) = change {
            match rule {
                RuleRef::Unit(i) => self.unit_rule_off[i] = !on,
                RuleRef::Map(i) => self.map_rule_off[i] = !on,
            }
            return;
        }
        let resources: Vec<String> = self.rules.resources.iter().map(|r| r.id.clone()).collect();
        let maps: Vec<String> = self.rules.maps.iter().map(|m| m.id.clone()).collect();
        let (every, body) = match rule {
            RuleRef::Unit(i) => {
                let r = &mut self.rules.unit_rules[i];
                (&mut r.every, &mut r.body)
            }
            RuleRef::Map(i) => {
                let r = &mut self.rules.map_rules[i];
                (&mut r.every, &mut r.body)
            }
        };
        match change {
            RuleChange::Rate(op) => *every = op.apply(f64::from(*every)).round().max(1.0) as u32,
            RuleChange::Inputs(op) | RuleChange::In(_, op) => {
                let only = match change {
                    RuleChange::In(id, _) => Some(id),
                    _ => None,
                };
                for f in &mut body.inputs {
                    if only.map_or(true, |id| *id == resources[f.resource]) {
                        f.amount = op.apply(f.amount);
                    }
                }
                for f in &mut body.map_in {
                    if only.map_or(true, |id| *id == maps[f.map]) {
                        f.amount = op.apply(f.amount);
                    }
                }
            }
            RuleChange::Outputs(op) | RuleChange::Out(_, op) => {
                let only = match change {
                    RuleChange::Out(id, _) => Some(id),
                    _ => None,
                };
                for f in &mut body.outputs {
                    if only.map_or(true, |id| *id == resources[f.resource]) {
                        f.amount = op.apply(f.amount);
                    }
                }
                for f in &mut body.map_out {
                    if only.map_or(true, |id| *id == maps[f.map]) {
                        f.amount = op.apply(f.amount);
                    }
                }
            }
            RuleChange::Enabled(_) => {}
        }
    }

    /// Whether a rule takes (`out` false) or gives (`out` true) the resource or map `id`.
    fn flows(&self, rule: RuleRef, id: &str, out: bool) -> bool {
        let body = match rule {
            RuleRef::Unit(i) => &self.rules.unit_rules[i].body,
            RuleRef::Map(i) => &self.rules.map_rules[i].body,
        };
        let (flows, map_flows) = if out {
            (&body.outputs, &body.map_out)
        } else {
            (&body.inputs, &body.map_in)
        };
        flows
            .iter()
            .any(|f| self.rules.resources[f.resource].id == id)
            || map_flows.iter().any(|f| self.rules.maps[f.map].id == id)
    }
}

fn word<'a>(file: &str, l: &'a Line, i: usize) -> Result<&'a str, Error> {
    l.words
        .get(i)
        .map(String::as_str)
        .ok_or_else(|| Error::new(file, l.no, format!("{} is incomplete", l.words.join(" "))))
}

fn op(file: &str, l: &Line, i: usize) -> Result<Op, Error> {
    let w = word(file, l, i)?;
    Op::parse(w).ok_or_else(|| {
        Error::new(
            file,
            l.no,
            format!("expected a number or +=, -=, *=, /= and a number, found {w:?}"),
        )
    })
}

fn switch(file: &str, l: &Line, i: usize) -> Result<bool, Error> {
    match word(file, l, i)? {
        "on" => Ok(true),
        "off" => Ok(false),
        w => Err(Error::new(
            file,
            l.no,
            format!("expected on or off, found {w:?}"),
        )),
    }
}

/// Compiles the `meta` blocks of a script against the base structures. `accounts` are the
/// names of the accounts of the run, those that events make included, in the order of their
/// numbers.
pub fn compile(
    base: &Params,
    accounts: &[String],
    file: &str,
    blocks: &[Block],
) -> Result<Vec<Meta>, Error> {
    let names: Vec<&str> = blocks.iter().map(|b| b.name.as_str()).collect();
    let mut out = Vec::new();
    for (bi, b) in blocks.iter().enumerate() {
        if names[..bi].contains(&b.name.as_str()) {
            return Err(Error::new(
                file,
                b.no,
                format!("there are two meta {}", b.name),
            ));
        }
        let mut m = Meta {
            name: b.name.clone(),
            at: None,
            when: Vec::new(),
            requires: Vec::new(),
            changes: Vec::new(),
        };
        for l in &b.lines {
            let e = |msg: String| Error::new(file, l.no, msg);
            match l.words[0].as_str() {
                "at" => {
                    let t = glassbox::number(file, l, 1)?;
                    if t < 0.0 {
                        return Err(e("a time cannot be negative".into()));
                    }
                    m.at = Some(t);
                }
                "requires" => {
                    for w in &l.words[1..] {
                        let i = names
                            .iter()
                            .position(|n| n == w)
                            .ok_or_else(|| e(format!("there is no meta {w:?}")))?;
                        if i == bi {
                            return Err(e(format!("meta {w} cannot require itself")));
                        }
                        m.requires.push(i);
                    }
                }
                "when" => m.when.push(condition(base, accounts, file, l)?),
                "network" => {
                    let id = word(file, l, 1)?;
                    let n = base
                        .network(id)
                        .ok_or_else(|| e(format!("there is no network {id:?}")))?;
                    match word(file, l, 2)? {
                        "speed" => m.changes.push(Change::NetworkSpeed(n, op(file, l, 3)?)),
                        w => return Err(e(format!("network {id}: expected speed, found {w:?}"))),
                    }
                }
                "agent" => {
                    let id = word(file, l, 1)?;
                    let r = base
                        .rules
                        .resource(id)
                        .filter(|&r| base.rules.resources[r].scope == glassbox::Scope::Agent)
                        .ok_or_else(|| e(format!("there is no agent resource {id:?}")))?;
                    m.changes.push(match word(file, l, 2)? {
                        "reach" => Change::AgentReach(r, op(file, l, 3)?),
                        "speed" => Change::AgentSpeed(r, op(file, l, 3)?),
                        "store" => Change::AgentStore(r, op(file, l, 3)?),
                        "private" => Change::AgentPrivate(r, switch(file, l, 3)?),
                        "timed" => Change::AgentTimed(r, switch(file, l, 3)?),
                        "nearest" => Change::AgentNearest(r, switch(file, l, 3)?),
                        "via" => {
                            let mut via = Vec::new();
                            for w in &l.words[3..] {
                                via.push(
                                    base.network(w)
                                        .ok_or_else(|| e(format!("there is no network {w:?}")))?,
                                );
                            }
                            Change::AgentVia(r, via)
                        }
                        w => {
                            return Err(e(format!(
                            "agent {id}: expected reach, speed, store, via, private, timed or nearest, found {w:?}"
                        )))
                        }
                    });
                }
                "map" => {
                    let id = word(file, l, 1)?;
                    let map = base
                        .rules
                        .map(id)
                        .ok_or_else(|| e(format!("there is no map {id:?}")))?;
                    let field = match word(file, l, 2)? {
                        "decay" => MapField::Decay,
                        "diffuse" => MapField::Diffuse,
                        "min" => MapField::Min,
                        "max" => MapField::Max,
                        w => {
                            return Err(e(format!(
                                "map {id}: expected decay, diffuse, min or max, found {w:?}"
                            )))
                        }
                    };
                    m.changes.push(Change::Map(map, field, op(file, l, 3)?));
                }
                "rule" => {
                    let id = word(file, l, 1)?;
                    let mut found: Vec<RuleRef> = Vec::new();
                    for (i, r) in base.rules.unit_rules.iter().enumerate() {
                        if r.name == id {
                            found.push(RuleRef::Unit(i));
                        }
                    }
                    for (i, r) in base.rules.map_rules.iter().enumerate() {
                        if r.name == id {
                            found.push(RuleRef::Map(i));
                        }
                    }
                    if found.is_empty() {
                        return Err(e(format!("there is no unit rule or map rule {id:?}")));
                    }
                    let change = match word(file, l, 2)? {
                        "rate" => RuleChange::Rate(op(file, l, 3)?),
                        "inputs" => RuleChange::Inputs(op(file, l, 3)?),
                        "outputs" => RuleChange::Outputs(op(file, l, 3)?),
                        "on" => RuleChange::Enabled(true),
                        "off" => RuleChange::Enabled(false),
                        dir @ ("in" | "out") => {
                            let what = word(file, l, 3)?;
                            if !found.iter().any(|&r| base.flows(r, what, dir == "out")) {
                                return Err(e(format!(
                                    "rule {id} has no `{what} {dir}` to change"
                                )));
                            }
                            let o = op(file, l, 4)?;
                            if dir == "in" {
                                RuleChange::In(what.to_string(), o)
                            } else {
                                RuleChange::Out(what.to_string(), o)
                            }
                        }
                        w => {
                            return Err(e(format!(
                            "rule {id}: expected rate, inputs, outputs, in, out, on or off, found {w:?}"
                        )))
                        }
                    };
                    for r in found {
                        m.changes.push(Change::Rule(r, change.clone()));
                    }
                }
                w => return Err(e(format!("unknown statement {w:?} in meta {}", b.name))),
            }
        }
        out.push(m);
    }
    Ok(out)
}

fn condition(base: &Params, accounts: &[String], file: &str, l: &Line) -> Result<Cond, Error> {
    let e = |msg: String| Error::new(file, l.no, msg);
    let kind = word(file, l, 1)?;
    let id = word(file, l, 2)?;
    let w = word(file, l, 3)?;
    let cmp = Cmp::parse(w).ok_or_else(|| {
        e(format!(
            "expected atLeast, atMost, greater, less or is, found {w:?}"
        ))
    })?;
    let value = glassbox::number(file, l, 4)?;
    match kind {
        "global" => {
            let resource = base
                .rules
                .resource(id)
                .filter(|&r| base.rules.resources[r].scope == glassbox::Scope::Global)
                .ok_or_else(|| e(format!("there is no global resource {id:?}")))?;
            let account = match l.words.get(5).map(String::as_str) {
                None => 0,
                Some("account") => {
                    let w = word(file, l, 6)?;
                    crate::sim::account(accounts, w)
                        .ok_or_else(|| e(format!("there is no account {w:?}")))?
                }
                Some(w) => return Err(e(format!("expected account, found {w:?}"))),
            };
            Ok(Cond::Global {
                resource,
                cmp,
                value,
                account,
            })
        }
        "metric" => {
            let metric = base
                .rules
                .metrics
                .iter()
                .position(|m| m == id)
                .ok_or_else(|| e(format!("no rule logs the metric {id:?}")))?;
            Ok(Cond::Metric { metric, cmp, value })
        }
        w => Err(e(format!("when: expected global or metric, found {w:?}"))),
    }
}
