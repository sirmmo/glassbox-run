//! A run: the structures, the state, the graph, and the timeline that changes them.

use glassbox::{Error, ResourceDef, Rules, Scope, State};

use crate::engine::{tick_with, Flow, Shipment, Standing};
use crate::graph::{Edge, Graph};
use crate::meta::{self, Agent, Meta, Params};
use crate::scenario::{numeric, Event, Scenario, Timed};

/// The account a word means: a number is the account made in that order, anything else a name.
pub fn account(names: &[String], word: &str) -> Option<usize> {
    if numeric(word) {
        word.parse().ok().filter(|&a| a < names.len())
    } else {
        names.iter().position(|n| n == word)
    }
}

/// Which unit rules and map rules of a script are written `rate <n> together`, in the order
/// GlassBox compiles them.
fn together(text: &str) -> (Vec<bool>, Vec<bool>) {
    let (mut unit, mut map) = (Vec::new(), Vec::new());
    let mut kinds = glassbox::KINDS.to_vec();
    kinds.push("meta");
    // The script has been compiled: it splits.
    let blocks = glassbox::split_blocks("", glassbox::tokenize(text), &kinds).unwrap_or_default();
    for b in blocks {
        let flag = b
            .lines
            .iter()
            .filter(|l| l.words[0] == "rate")
            .last()
            .map_or(false, |l| l.words.get(2).map(String::as_str) == Some("together"));
        match b.kind.as_str() {
            "rule" | "unitRule" => unit.push(flag),
            "mapRule" => map.push(flag),
            _ => {}
        }
    }
    (unit, map)
}

#[derive(Clone, Debug)]
pub struct Sim {
    /// The structures as declared.
    pub base: Params,
    /// The structures in force: `base` with the active meta-descriptors applied.
    pub params: Params,
    pub metas: Vec<Meta>,
    /// The active meta-descriptors, in the order they became active.
    pub active: Vec<usize>,
    fired: Vec<bool>,
    pub graph: Graph,
    pub state: State,
    /// Agent resources on their way.
    pub transit: Vec<Shipment>,
    /// What each unit sent to each other unit in the last tick.
    pub flows: Vec<Flow>,
    /// How each unit's offers are weighed by `nearest` agents; the default past its end.
    pub standing: Vec<Standing>,
    /// The name of each unit that was given one.
    pub unit_names: Vec<Option<String>>,
    /// The name of each account: its number, for those that were given none.
    pub account_names: Vec<String>,
    pub timeline: Vec<Timed>,
    next: usize,
    /// How many ticks the scenario asks for.
    pub steps: u64,
    /// What the scripts said they do not simulate.
    pub warnings: Vec<String>,
    log: Vec<String>,
}

impl Sim {
    pub fn load(path: &str) -> Result<Sim, Error> {
        Sim::new(Scenario::load(path)?)
    }

    pub fn parse(file: &str, text: &str) -> Result<Sim, Error> {
        Sim::new(Scenario::parse(file, text)?)
    }

    pub fn new(sc: Scenario) -> Result<Sim, Error> {
        let mut rules = Rules::default();
        for (id, name) in &sc.unitdefs {
            rules.declare_unit(id, name);
        }
        rules.maps = sc.mapdefs.clone();
        for r in &sc.resources {
            rules.resources.push(ResourceDef {
                id: r.id.clone(),
                scope: r.scope,
                // GlassBox's own reach counts whole steps: the whole part of this one.
                reach: r.reach.map_or(6, |v| v.floor() as u32),
                private: r.private,
            });
        }
        let mut warnings = sc.warnings.clone();
        let mut blocks = Vec::new();
        let (mut unit_together, mut map_together) = (Vec::new(), Vec::new());
        for (file, text) in &sc.scripts {
            let (w, b) = glassbox::compile(&mut rules, file, text, &["meta"])?;
            let (u, m) = together(text);
            unit_together.extend(u);
            map_together.extend(m);
            warnings.extend(w);
            blocks.extend(b.into_iter().map(|b| (file.clone(), b)));
        }

        let mut agents: Vec<Agent> = rules
            .resources
            .iter()
            .map(|r| Agent {
                reach: f64::from(r.reach),
                speed: 1.0,
                store: 0.0,
                via: Vec::new(),
                timed: false,
                nearest: false,
            })
            .collect();
        for (i, r) in sc.resources.iter().enumerate() {
            let a = &mut agents[i];
            a.reach = r.reach.unwrap_or(a.reach);
            a.speed = r.speed;
            a.store = r.store;
            a.timed = r.timed;
            a.nearest = r.nearest;
            for id in &r.via {
                let n = sc
                    .networks
                    .iter()
                    .position(|n| n.id == *id)
                    .ok_or_else(|| {
                        Error::new(&r.file, r.line, format!("there is no network {id:?}"))
                    })?;
                a.via.push(n);
            }
        }
        // A block that the two readings count differently would shift every flag after it.
        unit_together.resize(rules.unit_rules.len(), false);
        map_together.resize(rules.map_rules.len(), false);
        let base = Params {
            unit_rule_off: vec![false; rules.unit_rules.len()],
            map_rule_off: vec![false; rules.map_rules.len()],
            unit_rule_together: unit_together,
            map_rule_together: map_together,
            rules,
            networks: sc.networks.clone(),
            agents,
        };

        // Meta blocks are compiled together, so that one can require another from any file.
        let file = blocks.first().map_or(sc.file.clone(), |(f, _)| f.clone());
        let blocks: Vec<_> = blocks.into_iter().map(|(_, b)| b).collect();
        // The accounts a `when` can name: those declared, then those the events make, which
        // get their numbers in the order of the timeline.
        let account_names: Vec<String> = (0..sc.accounts).map(|a| a.to_string()).collect();
        let mut all_accounts = account_names.clone();
        for ev in &sc.timeline {
            if let Event::NewAccount { name } = &ev.event {
                all_accounts.push(name.clone());
            }
        }
        let metas = meta::compile(&base, &all_accounts, &file, &blocks)?;

        let mut graph = Graph::default();
        for p in &sc.places {
            graph.add_place(p);
        }
        let mut sim = Sim {
            state: State::new(&base.rules, graph.len(), sc.accounts),
            params: base.clone(),
            base,
            fired: vec![false; metas.len()],
            metas,
            active: Vec::new(),
            graph,
            transit: Vec::new(),
            flows: Vec::new(),
            standing: Vec::new(),
            unit_names: Vec::new(),
            account_names,
            timeline: sc.timeline,
            next: 0,
            steps: sc.steps,
            warnings,
            log: Vec::new(),
        };

        // What an event names depends only on the events before it: trying them all now finds
        // a misspelt place before the run starts, not at tick 900.
        let mut trial = sim.clone();
        for ev in &sim.timeline {
            trial.apply(ev)?;
        }
        sim.due()?;
        Ok(sim)
    }

    /// The time: how many ticks have run.
    pub fn tick(&self) -> u64 {
        self.state.tick
    }

    /// Applies the events due, runs one tick, and returns the events applied since the tick
    /// before (their lines, and `meta <name>` for those that became active by themselves).
    pub fn step(&mut self) -> Result<Vec<String>, Error> {
        self.due()?;
        self.flows.clear();
        tick_with(
            &self.params,
            &self.graph,
            &mut self.state,
            &mut self.transit,
            &self.standing,
            Some(&mut self.flows),
        );
        Ok(std::mem::take(&mut self.log))
    }

    /// Agent resources on their way, by resource.
    pub fn in_transit(&self) -> Vec<f64> {
        let mut v = vec![0.0; self.params.rules.resources.len()];
        for sh in &self.transit {
            v[sh.resource] += sh.amount;
        }
        v
    }

    pub fn is_active(&self, name: &str) -> bool {
        self.active.iter().any(|&m| self.metas[m].name == name)
    }

    /// Events and meta-descriptors whose time has come.
    fn due(&mut self) -> Result<(), Error> {
        let now = self.state.tick as f64;
        while self.next < self.timeline.len() && self.timeline[self.next].t <= now {
            let ev = self.timeline[self.next].clone();
            self.next += 1;
            self.apply(&ev)?;
            self.log.push(ev.text);
        }
        loop {
            let ready = (0..self.metas.len()).find(|&i| {
                let m = &self.metas[i];
                m.automatic()
                    && !self.fired[i]
                    && m.at.map_or(true, |t| t <= now)
                    && m.requires.iter().all(|r| self.active.contains(r))
                    && m.when.iter().all(|c| c.holds(&self.state))
            });
            let Some(i) = ready else { break };
            self.fired[i] = true;
            if !self.active.contains(&i) {
                self.active.push(i);
                self.rebuild();
            }
            self.log.push(format!("meta {}", self.metas[i].name));
        }
        Ok(())
    }

    fn rebuild(&mut self) {
        let mut p = self.base.clone();
        for &m in &self.active {
            for c in &self.metas[m].changes {
                p.apply(c);
            }
        }
        self.params = p;
    }

    /// The living unit a word means: a number is the unit made in that order, anything else
    /// a name.
    fn unit(&self, name: &str) -> Option<usize> {
        if numeric(name) {
            name.parse().ok().filter(|&i| i < self.state.units.len())
        } else {
            self.unit_names
                .iter()
                .position(|n| n.as_deref() == Some(name))
        }
        .filter(|&i| self.state.units[i].alive)
    }

    /// What senders keep of each agent resource for the next tick, by resource.
    pub fn stored(&self) -> Vec<f64> {
        let mut v = vec![0.0; self.params.rules.resources.len()];
        for u in self.state.units.iter().filter(|u| u.alive) {
            for (x, o) in v.iter_mut().zip(&u.outbox) {
                *x += o;
            }
        }
        v
    }

    fn apply(&mut self, ev: &Timed) -> Result<(), Error> {
        let e = |m: String| Error::new(&ev.file, ev.line, m);
        let place = |g: &Graph, name: &str| {
            g.place(name)
                .ok_or_else(|| e(format!("there is no place {name:?}")))
        };
        match &ev.event {
            Event::Node {
                place: name,
                factor,
                maps,
            } => {
                let p = match self.graph.place(name) {
                    Some(p) => p,
                    None => {
                        let p = self.graph.add_place(name);
                        self.state.sync(&self.params.rules, self.graph.len());
                        p
                    }
                };
                if let Some(op) = factor {
                    self.state.factor[p] = op.apply(self.state.factor[p]);
                }
                for (id, op) in maps {
                    let m = self
                        .params
                        .rules
                        .map(id)
                        .ok_or_else(|| e(format!("there is no map {id:?}")))?;
                    self.state.maps[m][p] = op.apply(self.state.maps[m][p]);
                }
            }
            Event::Edge {
                a,
                b,
                network,
                length,
                oneway,
            } => {
                let (a, b) = (place(&self.graph, a)?, place(&self.graph, b)?);
                if a == b {
                    return Err(e("an edge joins two places".into()));
                }
                let old = self.graph.edge(a, b, *network).map(|i| self.graph.edges[i].clone());
                let length = length.unwrap_or(old.as_ref().map_or(1.0, |e| e.length));
                // An edge that is there keeps its direction unless the event gives one.
                let (a, b, oneway) = match (oneway, old) {
                    (Some(o), _) => (a, b, *o),
                    (None, Some(e)) => (e.a, e.b, e.oneway),
                    (None, None) => (a, b, false),
                };
                self.graph.set_edge(Edge {
                    a,
                    b,
                    network: *network,
                    length,
                    oneway,
                });
            }
            Event::Cut { a, b, network } => {
                let (pa, pb) = (place(&self.graph, a)?, place(&self.graph, b)?);
                if self.graph.cut(pa, pb, *network) == 0 {
                    return Err(e(format!("there is no edge between {a} and {b} to cut")));
                }
            }
            Event::RemoveNode { place: name } => {
                let p = place(&self.graph, name)?;
                self.graph.remove_place(p);
                for u in &mut self.state.units {
                    if u.place == p {
                        u.alive = false;
                    }
                }
                for m in &mut self.state.maps {
                    m[p] = 0.0;
                }
            }
            Event::Unit {
                def,
                place: at,
                account,
                name,
            } => {
                let d = self
                    .params
                    .rules
                    .unit(def)
                    .ok_or_else(|| e(format!("there is no unitdef {def:?}")))?;
                let p = place(&self.graph, at)?;
                let account = match account {
                    None => 0,
                    Some(a) => crate::sim::account(&self.account_names, a)
                        .ok_or_else(|| e(format!("there is no account {a:?}")))?,
                };
                if let Some(n) = name {
                    if self.unit(n).is_some() {
                        return Err(e(format!("there is already a unit {n:?}")));
                    }
                }
                self.state.add_unit(&self.params.rules, d, p, account);
                self.unit_names.push(name.clone());
            }
            Event::RemoveUnit { unit } => {
                let u = self
                    .unit(unit)
                    .ok_or_else(|| e(format!("there is no unit {unit:?}")))?;
                self.state.units[u].alive = false;
            }
            Event::Account {
                account,
                resource,
                value,
            } => {
                let r = self
                    .params
                    .rules
                    .resource(resource)
                    .filter(|&r| self.params.rules.resources[r].scope == Scope::Global)
                    .ok_or_else(|| e(format!("there is no global resource {resource:?}")))?;
                let a = crate::sim::account(&self.account_names, account)
                    .ok_or_else(|| e(format!("there is no account {account:?}")))?;
                let a = &mut self.state.accounts[a];
                a[r] = value.apply(a[r]);
            }
            Event::NewAccount { name } => {
                if self.account_names.contains(name) {
                    return Err(e(format!("there is already an account {name:?}")));
                }
                self.account_names.push(name.clone());
                self.state.accounts.push(Vec::new());
                self.state.sync(&self.params.rules, self.graph.len());
            }
            Event::Stock {
                unit,
                resource,
                value,
            } => {
                let u = self
                    .unit(unit)
                    .ok_or_else(|| e(format!("there is no unit {unit:?}")))?;
                let r = self
                    .params
                    .rules
                    .resource(resource)
                    .filter(|&r| self.params.rules.resources[r].scope != Scope::Global)
                    .ok_or_else(|| {
                        e(format!("there is no local or agent resource {resource:?}"))
                    })?;
                let s = &mut self.state.units[u].stock[r];
                *s = value.apply(*s);
            }
            Event::Offer {
                unit,
                cost,
                appeal,
                reach,
            } => {
                let u = self
                    .unit(unit)
                    .ok_or_else(|| e(format!("there is no unit {unit:?}")))?;
                if self.standing.len() <= u {
                    self.standing.resize(u + 1, Standing::default());
                }
                let st = &mut self.standing[u];
                if let Some(op) = cost {
                    st.cost = op.apply(st.cost).max(0.0);
                }
                if let Some(op) = appeal {
                    st.appeal = op.apply(st.appeal).max(0.0);
                }
                if let Some(op) = reach {
                    // An op on a reach that was never set starts from 0, not from no limit.
                    let was = if st.reach.is_finite() { st.reach } else { 0.0 };
                    st.reach = op.apply(was).max(0.0);
                }
            }
            Event::Meta { name, on } => {
                let m = self
                    .metas
                    .iter()
                    .position(|m| m.name == *name)
                    .ok_or_else(|| e(format!("there is no meta {name:?}")))?;
                let was = self.active.contains(&m);
                if *on && !was {
                    self.active.push(m);
                } else if !*on {
                    self.active.retain(|&x| x != m);
                }
                // Switched by hand, it no longer switches itself.
                self.fired[m] = true;
                if was != *on {
                    self.rebuild();
                }
            }
        }
        Ok(())
    }
}
