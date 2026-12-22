//! The run as CSV tables in a directory, for a spreadsheet or a data frame.
//!
//! - `ticks.csv`: one row per tick, the run's totals (metrics, deliveries, speeds, map sums);
//! - `events.csv`: what changed the graph or the structures, and when;
//! - `flows.csv`: what each unit sent to each other unit, tick by tick;
//! - `od.csv`: the origin-destination matrix, the flows summed over the run (written at the end);
//! - `places.csv`, `units.csv`, `accounts.csv`: snapshots, written when [`Tables::snapshot`]
//!   is called (the command line does it every `--every` ticks and at the end).

use std::collections::BTreeMap;
use std::fs::File;
use std::io::{BufWriter, Result, Write};
use std::path::Path;

use glassbox::Scope;

use crate::Sim;

/// A field, quoted when it has to be.
pub fn field(s: &str) -> String {
    if s.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        s.to_string()
    }
}

fn num(x: f64) -> String {
    if x.is_finite() {
        format!("{x}")
    } else {
        String::new()
    }
}

/// The resource and the two units of a flow, by index and by name.
fn ends(sim: &Sim, r: usize, from: usize, to: usize) -> Vec<String> {
    let unit = |u: usize| {
        let name = sim.unit_names.get(u).and_then(|n| n.as_deref());
        [
            u.to_string(),
            field(name.unwrap_or("")),
            field(&sim.graph.names[sim.state.units[u].place]),
        ]
    };
    let mut c = vec![field(&sim.params.rules.resources[r].id)];
    c.extend(unit(from));
    c.extend(unit(to));
    c
}

fn row(out: &mut impl Write, cells: &[String]) -> Result<()> {
    writeln!(out, "{}", cells.join(","))
}

/// A cell of the origin-destination matrix: what one unit sent to another over the run.
#[derive(Clone, Debug, Default)]
struct Cell {
    amount: f64,
    ticks: u64,
    first: u64,
    last: u64,
    /// Summed with the amount as the weight, to give the means.
    time: f64,
    length: f64,
    hops: f64,
}

pub struct Tables {
    flows: BufWriter<File>,
    od: BufWriter<File>,
    /// By (resource, from, to).
    cells: BTreeMap<(usize, usize, usize), Cell>,
    ticks: BufWriter<File>,
    events: BufWriter<File>,
    places: BufWriter<File>,
    units: BufWriter<File>,
    accounts: BufWriter<File>,
}

impl Tables {
    /// Creates the directory and the files, and writes their first lines. The columns come
    /// from the structures, which do not change during a run.
    pub fn create(dir: &str, sim: &Sim) -> Result<Tables> {
        std::fs::create_dir_all(dir)?;
        let open = |name: &str| File::create(Path::new(dir).join(name)).map(BufWriter::new);
        let r = &sim.params.rules;
        let mut t = Tables {
            flows: open("flows.csv")?,
            od: open("od.csv")?,
            cells: BTreeMap::new(),
            ticks: open("ticks.csv")?,
            events: open("events.csv")?,
            places: open("places.csv")?,
            units: open("units.csv")?,
            accounts: open("accounts.csv")?,
        };
        let mut h: Vec<String> = ["tick", "places", "edges", "units", "metas"]
            .map(String::from)
            .to_vec();
        h.extend(r.metrics.iter().map(|m| field(&format!("metric_{m}"))));
        for d in r.resources.iter().filter(|d| d.scope == Scope::Agent) {
            for what in ["delivered", "undelivered", "in_transit", "stored"] {
                h.push(field(&format!("{what}_{}", d.id)));
            }
        }
        h.extend(
            sim.params
                .networks
                .iter()
                .map(|n| field(&format!("speed_{}", n.id))),
        );
        h.extend(r.maps.iter().map(|m| field(&format!("sum_{}", m.id))));
        row(&mut t.ticks, &h)?;
        row(&mut t.events, &["tick".into(), "event".into()])?;
        let ends = [
            "resource",
            "from_unit",
            "from",
            "from_place",
            "to_unit",
            "to",
            "to_place",
        ];
        let mut h = vec!["tick"];
        h.extend(ends);
        h.extend(["amount", "time", "length", "hops"]);
        row(
            &mut t.flows,
            &h.iter().map(|s| s.to_string()).collect::<Vec<_>>(),
        )?;
        let mut h = ends.to_vec();
        h.extend([
            "amount",
            "ticks",
            "first_tick",
            "last_tick",
            "mean_time",
            "mean_length",
            "mean_hops",
        ]);
        row(
            &mut t.od,
            &h.iter().map(|s| s.to_string()).collect::<Vec<_>>(),
        )?;

        let mut h = vec!["tick".to_string(), "place".into(), "units".into()];
        h.extend(r.maps.iter().map(|m| field(&m.id)));
        row(&mut t.places, &h)?;

        let mut h: Vec<String> = [
            "tick",
            "unit",
            "name",
            "def",
            "place",
            "account",
            "satisfaction",
            "offer_cost",
            "offer_appeal",
            "offer_reach",
        ]
        .map(String::from)
        .to_vec();
        h.extend(
            r.resources
                .iter()
                .filter(|d| d.scope != Scope::Global)
                .map(|d| field(&d.id)),
        );
        row(&mut t.units, &h)?;

        let mut h = vec!["tick".to_string(), "account".into(), "name".into()];
        h.extend(
            r.resources
                .iter()
                .filter(|d| d.scope == Scope::Global)
                .map(|d| field(&d.id)),
        );
        row(&mut t.accounts, &h)?;
        Ok(t)
    }

    /// The row of the tick that just ran, and the events applied before it.
    pub fn tick(&mut self, sim: &Sim, events: &[String]) -> Result<()> {
        let r = &sim.params.rules;
        let s = &sim.state;
        // The events were applied before the tick ran: they carry the time it started at.
        let at = sim.tick().saturating_sub(1);
        for e in events {
            row(&mut self.events, &[at.to_string(), field(e)])?;
        }
        for f in &sim.flows {
            let mut c = vec![at.to_string()];
            c.extend(ends(sim, f.resource, f.from, f.to));
            c.extend([
                num(f.amount),
                num(f.time),
                num(f.length),
                f.hops.to_string(),
            ]);
            row(&mut self.flows, &c)?;
            let cell = self.cells.entry((f.resource, f.from, f.to)).or_default();
            if cell.amount == 0.0 {
                cell.first = at;
            }
            if cell.last != at || cell.ticks == 0 {
                cell.ticks += 1;
            }
            cell.last = at;
            cell.amount += f.amount;
            cell.time += f.time * f.amount;
            cell.length += f.length * f.amount;
            cell.hops += f64::from(f.hops) * f.amount;
        }
        let metas: Vec<&str> = sim
            .active
            .iter()
            .map(|&m| sim.metas[m].name.as_str())
            .collect();
        let mut c = vec![
            sim.tick().to_string(),
            sim.graph.alive.iter().filter(|a| **a).count().to_string(),
            sim.graph.edges.len().to_string(),
            s.units.iter().filter(|u| u.alive).count().to_string(),
            field(&metas.join(" ")),
        ];
        c.extend(s.metrics.iter().map(|m| num(*m)));
        let transit = sim.in_transit();
        let stored = sim.stored();
        for (i, d) in r.resources.iter().enumerate() {
            if d.scope == Scope::Agent {
                c.push(num(s.delivered.get(i).copied().unwrap_or(0.0)));
                c.push(num(s.undelivered.get(i).copied().unwrap_or(0.0)));
                c.push(num(transit[i]));
                c.push(num(stored[i]));
            }
        }
        c.extend(sim.params.networks.iter().map(|n| num(n.speed)));
        for m in &s.maps {
            let sum: f64 = m
                .iter()
                .zip(&sim.graph.alive)
                .filter(|(_, a)| **a)
                .map(|(v, _)| v)
                .sum();
            c.push(num(sum));
        }
        row(&mut self.ticks, &c)
    }

    /// Where things stand now: every place that holds something, every unit, every account.
    pub fn snapshot(&mut self, sim: &Sim) -> Result<()> {
        let r = &sim.params.rules;
        let s = &sim.state;
        let tick = sim.tick().to_string();
        let mut units = vec![0usize; sim.graph.len()];
        for u in s.units.iter().filter(|u| u.alive) {
            units[u.place] += 1;
        }
        for (p, name) in sim.graph.names.iter().enumerate() {
            if !sim.graph.alive[p] || (units[p] == 0 && s.maps.iter().all(|m| m[p] == 0.0)) {
                continue;
            }
            let mut c = vec![tick.clone(), field(name), units[p].to_string()];
            c.extend(s.maps.iter().map(|m| num(m[p])));
            row(&mut self.places, &c)?;
        }
        for (i, u) in s.units.iter().enumerate().filter(|(_, u)| u.alive) {
            let name = sim.unit_names.get(i).and_then(|n| n.as_deref());
            let st = sim.standing.get(i).copied().unwrap_or_default();
            let mut c = vec![
                tick.clone(),
                i.to_string(),
                field(name.unwrap_or("")),
                field(&r.units[u.def].id),
                field(&sim.graph.names[u.place]),
                u.account.to_string(),
                num(u.satisfaction),
                num(st.cost),
                num(st.appeal),
                // Empty: no limit of its own, the agent's reach alone.
                if st.reach.is_finite() {
                    num(st.reach)
                } else {
                    String::new()
                },
            ];
            for (k, d) in r.resources.iter().enumerate() {
                if d.scope != Scope::Global {
                    c.push(num(u.stock.get(k).copied().unwrap_or(0.0)));
                }
            }
            row(&mut self.units, &c)?;
        }
        for (a, acc) in s.accounts.iter().enumerate() {
            let name = sim.account_names.get(a).map_or("", String::as_str);
            let mut c = vec![tick.clone(), a.to_string(), field(name)];
            for (k, d) in r.resources.iter().enumerate() {
                if d.scope == Scope::Global {
                    c.push(num(acc.get(k).copied().unwrap_or(0.0)));
                }
            }
            row(&mut self.accounts, &c)?;
        }
        Ok(())
    }

    /// Writes the origin-destination matrix and closes the files. `sim` is the run at its end.
    pub fn finish(mut self, sim: &Sim) -> Result<()> {
        for (&(r, from, to), cell) in &self.cells {
            let mut c = ends(sim, r, from, to);
            c.extend([
                num(cell.amount),
                cell.ticks.to_string(),
                cell.first.to_string(),
                cell.last.to_string(),
                num(cell.time / cell.amount),
                num(cell.length / cell.amount),
                num(cell.hops / cell.amount),
            ]);
            row(&mut self.od, &c)?;
        }
        self.flows.flush()?;
        self.od.flush()?;
        self.ticks.flush()?;
        self.events.flush()?;
        self.places.flush()?;
        self.units.flush()?;
        self.accounts.flush()
    }
}
