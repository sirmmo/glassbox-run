//! One tick: GlassBox's tick, with agents that travel the networks of a changing graph.
//!
//! The order is GlassBox's: unit rules, agents, map rules, then diffusion and decay. On a
//! graph whose edges all have length 1, with every speed at 1 and no timed agent, a tick gives
//! the same state as `glassbox::step`, bit for bit (see `tests/conformance.rs`).
//!
//! What differs is how agents find their way. GlassBox counts steps; here an edge takes
//! `length / (network speed x agent speed)` ticks, an agent takes the quickest way over the
//! networks it can use, and its reach is the longest trip it makes. A faster network therefore
//! brings more units within reach, and changes which unit is the nearest.

use std::cmp::Ordering;
use std::collections::BinaryHeap;

use glassbox::{around, emit, Body, Rules, Scope, State};

use crate::graph::Graph;
use crate::meta::Params;

/// An agent resource on its way to a unit (timed agents only).
#[derive(Clone, Debug, PartialEq)]
pub struct Shipment {
    /// It is in the unit's stock from the agents' turn of this tick.
    pub arrive: u64,
    pub unit: usize,
    pub resource: usize,
    pub amount: f64,
}

fn held(rules: &Rules, s: &State, r: usize, account: usize, unit: Option<usize>) -> f64 {
    match rules.resources[r].scope {
        Scope::Global => s.accounts[account][r],
        _ => unit.map_or(0.0, |u| s.units[u].stock[r]),
    }
}

fn take(rules: &Rules, s: &mut State, r: usize, account: usize, unit: Option<usize>, amount: f64) {
    match rules.resources[r].scope {
        Scope::Global => s.accounts[account][r] = (s.accounts[account][r] - amount).max(0.0),
        _ => {
            if let Some(u) = unit {
                s.units[u].stock[r] = (s.units[u].stock[r] - amount).max(0.0);
            }
        }
    }
}

fn give(rules: &Rules, s: &mut State, r: usize, account: usize, unit: Option<usize>, amount: f64) {
    match (rules.resources[r].scope, unit) {
        (Scope::Global, _) => s.accounts[account][r] += amount,
        (Scope::Agent, Some(u)) => s.units[u].outbox[r] += amount,
        (Scope::Local, Some(u)) => s.units[u].stock[r] += amount,
        _ => {}
    }
}

/// Runs a rule body at `place`, as GlassBox does. Returns the share of its needs that was met.
fn run(
    rules: &Rules,
    graph: &[Vec<usize>],
    s: &mut State,
    b: &Body,
    place: usize,
    account: usize,
    unit: Option<usize>,
) -> f64 {
    if !b
        .map_tests
        .iter()
        .all(|t| t.cmp.test(s.maps[t.map][place], t.value))
    {
        return 0.0;
    }
    if !b
        .global_tests
        .iter()
        .all(|t| t.cmp.test(s.accounts[account][t.resource], t.value))
    {
        return 0.0;
    }
    let mut f = 1.0f64;
    for i in &b.inputs {
        if i.amount > 0.0 {
            f = f.min(held(rules, s, i.resource, account, unit) / i.amount);
        }
    }
    let f = f.clamp(0.0, 1.0);
    if f <= 0.0 {
        return 0.0;
    }
    for i in &b.inputs {
        take(rules, s, i.resource, account, unit, i.amount * f);
    }
    let out = f * s.factor[place];
    for o in &b.outputs {
        give(rules, s, o.resource, account, unit, o.amount * out);
    }
    for m in &b.map_in {
        let floor = rules.maps[m.map].min;
        for (p, d) in around(graph, place, m.radius) {
            let v = &mut s.maps[m.map][p];
            *v -= (m.amount * f / f64::from(1 + d)).min(*v - floor).max(0.0);
        }
    }
    for m in &b.map_out {
        emit(graph, &mut s.maps[m.map], place, m.amount * out, m.radius);
    }
    for &(k, v) in &b.logs {
        s.metrics[k] += v * out;
    }
    f
}

/// What one unit sent to another in one tick: a cell of the origin-destination matrix.
#[derive(Clone, Debug, PartialEq)]
pub struct Flow {
    /// The unit that sent, and the unit that receives.
    pub from: usize,
    pub to: usize,
    pub resource: usize,
    pub amount: f64,
    /// The time on the way, in ticks, at the speeds of the tick it left.
    pub time: f64,
    /// The length of the route, and how many edges it has.
    pub length: f64,
    pub hops: u32,
}

/// How a unit's offers are weighed by the units that take from a `nearest` agent: they take
/// first from the sender with the least `(cost + time of the trip) / appeal`. The cost is what
/// the load costs before it leaves, in the ticks of travel it is worth; the appeal is how much
/// the sender's goods are wanted. With appeal 0 nobody takes them. The trip alone is bounded by
/// the agent's reach and by the sender's own `reach`, whichever is less: a marble that only its
/// region uses does not travel as far as one the whole empire wants.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Standing {
    pub cost: f64,
    pub appeal: f64,
    pub reach: f64,
}

impl Default for Standing {
    fn default() -> Self {
        Standing {
            cost: 0.0,
            appeal: 1.0,
            reach: f64::INFINITY,
        }
    }
}

/// Advances the state by one tick on the graph as it is now.
pub fn tick(p: &Params, g: &Graph, s: &mut State, transit: &mut Vec<Shipment>) {
    tick_with(p, g, s, transit, &[], None);
}

/// [`tick`], adding to `flows` what each unit sent to each other unit (counted when it leaves,
/// also for timed agents). `standing` is by unit; a unit past its end has the default one.
pub fn tick_with(
    p: &Params,
    g: &Graph,
    s: &mut State,
    transit: &mut Vec<Shipment>,
    standing: &[Standing],
    flows: Option<&mut Vec<Flow>>,
) {
    let rules = &p.rules;
    let graph = g.hops();
    let n = graph.len();
    s.sync(rules, n);
    s.metrics.iter_mut().for_each(|m| *m = 0.0);
    s.delivered.iter_mut().for_each(|m| *m = 0.0);
    s.undelivered.iter_mut().for_each(|m| *m = 0.0);
    let mut by_unit = rules.rules_by_unit();
    for list in &mut by_unit {
        list.retain(|&ri| !p.unit_rule_off[ri]);
    }

    for i in 0..s.units.len() {
        if !s.units[i].alive {
            continue;
        }
        let (def, place, account) = (s.units[i].def, s.units[i].place, s.units[i].account);
        let (mut fired, mut met) = (0u32, 0.0);
        for &ri in &by_unit[def] {
            let rule = &rules.unit_rules[ri];
            // Each unit has its own turn, unless the rule is `together`.
            let turn = if p.unit_rule_together[ri] { 0 } else { i as u64 };
            if (s.tick + turn) % u64::from(rule.every.max(1)) != 0 {
                continue;
            }
            fired += 1;
            met += run(rules, graph, s, &rule.body, place, account, Some(i));
        }
        if fired > 0 {
            let u = &mut s.units[i];
            u.satisfaction = 0.8 * u.satisfaction + 0.2 * met / f64::from(fired);
        }
    }

    deliver(p, g, s, transit, &by_unit, standing, flows);

    for (ri, rule) in rules.map_rules.iter().enumerate() {
        if p.map_rule_off[ri] {
            continue;
        }
        for place in 0..n {
            let turn = if p.map_rule_together[ri] { 0 } else { (place + ri) as u64 };
            if g.alive[place] && (s.tick + turn) % u64::from(rule.every.max(1)) == 0 {
                run(rules, graph, s, &rule.body, place, 0, None);
            }
        }
    }

    for (m, def) in rules.maps.iter().enumerate() {
        if def.diffuse > 0.0 {
            let old = s.maps[m].clone();
            let v = &mut s.maps[m];
            for place in 0..n {
                if graph[place].is_empty() || old[place] == 0.0 {
                    continue;
                }
                let share = old[place] * def.diffuse;
                v[place] -= share;
                let each = share / graph[place].len() as f64;
                for &q in &graph[place] {
                    v[q] += each;
                }
            }
        }
        let keep = 1.0 - def.decay;
        for (place, x) in s.maps[m].iter_mut().enumerate() {
            if g.alive[place] {
                *x = (*x * keep).clamp(def.min, def.max);
            }
        }
    }
    s.tick += 1;
}

/// A place reached after `cost` ticks of travel. Of two places as far, the one found first
/// comes first, which is the order of GlassBox's breadth-first search.
struct Reached {
    cost: f64,
    seq: u64,
    place: usize,
}

impl PartialEq for Reached {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other) == Ordering::Equal
    }
}

impl Eq for Reached {}

impl PartialOrd for Reached {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Reached {
    fn cmp(&self, other: &Self) -> Ordering {
        // Reversed: the heap gives the nearest first.
        other
            .cost
            .total_cmp(&self.cost)
            .then(other.seq.cmp(&self.seq))
    }
}

/// A unit in reach of a sender that looks for the nearest.
struct Offer {
    /// What the receiver weighs: see [`Standing`].
    rank: f64,
    cost: f64,
    from: usize,
    to: usize,
    place: usize,
    length: f64,
    hops: u32,
}

type Load = Flow;

/// Gives a load to the unit it is for (or puts it on its way), notes it in the flows, and
/// leaves on the places of its route what the agent rules say. `parent` leads from the place
/// of the receiver back to the sender's.
#[allow(clippy::too_many_arguments)]
fn hand(
    g: &Graph,
    s: &mut State,
    transit: &mut Vec<Shipment>,
    flows: &mut Option<&mut Vec<Flow>>,
    ars: &[&glassbox::AgentRule],
    timed: bool,
    load: &Load,
    place: usize,
    parent: &[usize],
) {
    let (r, amount) = (load.resource, load.amount);
    if let Some(f) = flows.as_deref_mut() {
        f.push(load.clone());
    }
    let ticks = if timed { load.time.floor() as u64 } else { 0 };
    if ticks > 0 {
        transit.push(Shipment {
            arrive: s.tick + ticks,
            unit: load.to,
            resource: r,
            amount,
        });
    } else {
        s.units[load.to].stock[r] += amount;
        s.delivered[r] += amount;
    }
    if ars.is_empty() {
        return;
    }
    let mut path = vec![place];
    let mut q = place;
    while parent[q] != usize::MAX {
        q = parent[q];
        path.push(q);
    }
    path.reverse();
    for a in ars {
        let every = a.every.max(1) as usize;
        for (h, &pl) in path.iter().enumerate() {
            if h % every == 0 {
                for area in &a.areas {
                    emit(
                        g.hops(),
                        &mut s.maps[area.map],
                        pl,
                        area.amount * amount,
                        area.radius,
                    );
                }
            }
        }
    }
}

/// What a sender could not give: it keeps up to `store` of it for the next tick, and the rest
/// is lost (counted as undelivered).
fn keep(s: &mut State, store: f64, unit: usize, r: usize, left: f64) {
    let kept = left.min(store).max(0.0);
    s.units[unit].outbox[r] += kept;
    if left - kept > 1e-12 {
        s.undelivered[r] += left - kept;
    }
}

/// Agents: loads on their way arrive, then every unit with agent resources to send gives them
/// to the nearest units that need them, and agent rules emit along the way. A unit takes up to
/// twice what its rules need per run, less what it holds and what is on its way to it.
fn deliver(
    p: &Params,
    g: &Graph,
    s: &mut State,
    transit: &mut Vec<Shipment>,
    by_unit: &[Vec<usize>],
    standing: &[Standing],
    mut flows: Option<&mut Vec<Flow>>,
) {
    let rules = &p.rules;
    let n = g.len();
    let now = s.tick;

    let mut k = 0;
    while k < transit.len() {
        if transit[k].arrive > now {
            k += 1;
            continue;
        }
        let sh = transit.remove(k);
        if s.units[sh.unit].alive {
            s.units[sh.unit].stock[sh.resource] += sh.amount;
            s.delivered[sh.resource] += sh.amount;
        } else {
            s.undelivered[sh.resource] += sh.amount;
        }
    }

    let mut stamp = vec![0u32; n];
    let mut done = vec![0u32; n];
    let mut best = vec![0.0f64; n];
    let mut parent = vec![usize::MAX; n];
    let mut far = vec![0.0f64; n];
    let mut hops = vec![0u32; n];
    let mut gen = 0u32;
    let mut heap = BinaryHeap::new();
    for r in 0..rules.resources.len() {
        let def = &rules.resources[r];
        if def.scope != Scope::Agent {
            continue;
        }
        let agent = &p.agents[r];
        let mut coming = vec![0.0f64; s.units.len()];
        for sh in transit.iter().filter(|sh| sh.resource == r) {
            coming[sh.unit] += sh.amount;
        }
        let mut demand: Vec<f64> = s
            .units
            .iter()
            .enumerate()
            .map(|(i, u)| {
                if !u.alive {
                    return 0.0;
                }
                let need: f64 = by_unit[u.def]
                    .iter()
                    .flat_map(|&ri| rules.unit_rules[ri].body.inputs.iter())
                    .filter(|f| f.resource == r)
                    .map(|f| f.amount)
                    .sum();
                (need * 2.0 - u.stock[r] - coming[i]).max(0.0)
            })
            .collect();
        let mut at: Vec<Vec<usize>> = vec![Vec::new(); n];
        for (i, u) in s.units.iter().enumerate() {
            if demand[i] > 0.0 {
                at[u.place].push(i);
            }
        }
        let ars: Vec<_> = rules
            .agent_rules
            .iter()
            .filter(|a| a.resource == r)
            .collect();
        let mut offers: Vec<Offer> = Vec::new();
        // For each sender with offers: what it still has, and the way back from every place.
        let mut routes: Vec<(usize, f64, Vec<usize>)> = Vec::new();
        for i in 0..s.units.len() {
            let mut left = s.units[i].outbox[r];
            if left <= 0.0 {
                continue;
            }
            s.units[i].outbox[r] = 0.0;
            if !s.units[i].alive {
                continue;
            }
            let st = standing.get(i).copied().unwrap_or_default();
            if agent.nearest && !(st.appeal > 0.0) {
                keep(s, agent.store, i, r, left);
                continue;
            }
            let (start, account) = (s.units[i].place, s.units[i].account);
            gen += 1;
            heap.clear();
            let mut seq = 0u64;
            stamp[start] = gen;
            best[start] = 0.0;
            far[start] = 0.0;
            hops[start] = 0;
            parent[start] = usize::MAX;
            heap.push(Reached {
                cost: 0.0,
                seq,
                place: start,
            });
            'search: while let Some(Reached { cost, place, .. }) = heap.pop() {
                if done[place] == gen || cost > best[place] {
                    continue;
                }
                done[place] = gen;
                for &c in &at[place] {
                    if c == i || demand[c] <= 0.0 || (def.private && s.units[c].account != account)
                    {
                        continue;
                    }
                    if agent.nearest {
                        // Every unit in reach is an offer: they are taken up, the nearest
                        // first, when all the senders have looked.
                        offers.push(Offer {
                            rank: (st.cost + cost) / st.appeal,
                            cost,
                            from: i,
                            to: c,
                            place,
                            length: far[place],
                            hops: hops[place],
                        });
                        continue;
                    }
                    let amount = left.min(demand[c]);
                    demand[c] -= amount;
                    left -= amount;
                    let load = Load {
                        from: i,
                        to: c,
                        resource: r,
                        amount,
                        time: cost,
                        length: far[place],
                        hops: hops[place],
                    };
                    hand(
                        g,
                        s,
                        transit,
                        &mut flows,
                        &ars,
                        agent.timed,
                        &load,
                        place,
                        &parent,
                    );
                    if left <= 1e-12 {
                        break 'search;
                    }
                }
                for &ei in g.out(place) {
                    let edge = &g.edges[ei];
                    let q = if edge.a == place { edge.b } else { edge.a };
                    if done[q] == gen
                        || !(agent.via.is_empty() || agent.via.contains(&edge.network))
                    {
                        continue;
                    }
                    let speed = p.networks[edge.network].speed * agent.speed;
                    if !(speed > 0.0) {
                        continue;
                    }
                    let to = cost + edge.length / speed;
                    if to <= agent.reach.min(st.reach) && (stamp[q] != gen || to < best[q]) {
                        stamp[q] = gen;
                        best[q] = to;
                        far[q] = far[place] + edge.length;
                        hops[q] = hops[place] + 1;
                        parent[q] = place;
                        seq += 1;
                        heap.push(Reached {
                            cost: to,
                            seq,
                            place: q,
                        });
                    }
                }
            }
            if agent.nearest {
                if offers.last().map_or(false, |o| o.from == i) {
                    routes.push((i, left, parent.clone()));
                } else {
                    keep(s, agent.store, i, r, left);
                }
            } else {
                keep(s, agent.store, i, r, left);
            }
        }
        // The offers of the senders that look for the nearest: the cheapest trip first (weighed
        // by the sender's standing), and between equal ones the sender that comes first.
        offers.sort_by(|a, b| a.rank.total_cmp(&b.rank).then(a.from.cmp(&b.from)));
        for o in offers.drain(..) {
            let k = routes
                .binary_search_by(|x| x.0.cmp(&o.from))
                .expect("a sender with offers has a route");
            let amount = routes[k].1.min(demand[o.to]);
            if amount <= 1e-12 {
                continue;
            }
            routes[k].1 -= amount;
            demand[o.to] -= amount;
            let load = Load {
                from: o.from,
                to: o.to,
                resource: r,
                amount,
                time: o.cost,
                length: o.length,
                hops: o.hops,
            };
            hand(
                g,
                s,
                transit,
                &mut flows,
                &ars,
                agent.timed,
                &load,
                o.place,
                &routes[k].2,
            );
        }
        for (i, left, _) in routes.drain(..) {
            keep(s, agent.store, i, r, left);
        }
    }
}
