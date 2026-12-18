//! A run: the structures, the state, the graph, and the timeline that changes them.

use glassbox::{Error, ResourceDef, Rules, Scope, State};

use crate::engine::{tick_with, Flow, Shipment, Standing};
use crate::graph::{Edge, Graph};
use crate::meta::{self, Agent, Meta, Params};
use crate::scenario::{Event, Scenario, Timed};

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
                reach: r.reach.map_or(6, |v| v.round() as u32),
                private: r.private,
            });
        }
        let mut warnings = Vec::new();
        let mut blocks = Vec::new();
        for (file, text) in &sc.scripts {
            let (w, b) = glassbox::compile(&mut rules, file, text, &["meta"])?;
            warnings.extend(w);
            blocks.extend(b.into_iter().map(|b| (file.clone(), b)));
        }

        let mut agents: Vec<Agent> = rules
            .resources
            .iter()
            .map(|r| Agent {
                reach: f64::from(r.reach),
                speed: 1.0,
                via: Vec::new(),
                timed: false,
                nearest: false,
            })
            .collect();
        for (i, r) in sc.resources.iter().enumerate() {
            let a = &mut agents[i];
            a.reach = r.reach.unwrap_or(a.reach);
            a.speed = r.speed;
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
        let base = Params {
            unit_rule_off: vec![false; rules.unit_rules.len()],
            map_rule_off: vec![false; rules.map_rules.len()],
            rules,
            networks: sc.networks.clone(),
            agents,
        };

        // Meta blocks are compiled together, so that one can require another from any file.
        let file = blocks.first().map_or(sc.file.clone(), |(f, _)| f.clone());
        let blocks: Vec<_> = blocks.into_iter().map(|(_, b)| b).collect();
        let metas = meta::compile(&base, sc.accounts, &file, &blocks)?;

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

    fn unit(&self, name: &str) -> Option<usize> {
        self.unit_names
            .iter()
            .position(|n| n.as_deref() == Some(name))
            .or_else(|| name.parse().ok().filter(|&i| i < self.state.units.len()))
            .filter(|&i| self.state.units[i].alive)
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
                let old = self.graph.edge(a, b, *network);
                let length = length.unwrap_or(old.map_or(1.0, |i| self.graph.edges[i].length));
                self.graph.set_edge(Edge {
                    a,
                    b,
                    network: *network,
                    length,
                    oneway: *oneway,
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
                if *account >= self.state.accounts.len() {
                    return Err(e(format!("there is no account {account}")));
                }
                if let Some(n) = name {
                    if self.unit(n).is_some() {
                        return Err(e(format!("there is already a unit {n:?}")));
                    }
                }
                self.state.add_unit(&self.params.rules, d, p, *account);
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
                let a = self
                    .state
                    .accounts
                    .get_mut(*account)
                    .ok_or_else(|| e(format!("there is no account {account}")))?;
                a[r] = value.apply(a[r]);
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
