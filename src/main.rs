//! `glassbox-run <scenario>`: runs a scenario to its end and writes what happened.

use std::io::{BufWriter, Write};
use std::process::ExitCode;

use glassbox_run::{csv, output, Sim};

const USAGE: &str = "\
glassbox-run [options] <scenario>

Runs a GlassBox scenario from its first tick to its last, with nobody at the controls, and
writes the state after every tick as JSON lines.

  --steps <n>    run n ticks instead of the scenario's `steps`
  --every <n>    write every nth tick only (the last one is always written)
  --final        write the last tick only
  --summary      write a short text summary instead of JSON lines
  --out <file>   write to a file instead of the standard output
  --csv <dir>    write CSV tables into a directory: ticks.csv, events.csv and flows.csv for
                 every tick, places.csv, units.csv and accounts.csv every nth tick (--every)
                 and at the end, od.csv (the origin-destination matrix of the agents) at the
                 end. No JSON lines are written unless --out is given too
  --check        read the scenario, try its events, and run nothing
";

struct Options {
    scenario: String,
    steps: Option<u64>,
    every: u64,
    last_only: bool,
    summary: bool,
    out: Option<String>,
    csv: Option<String>,
    check: bool,
}

fn options() -> Result<Options, String> {
    let mut o = Options {
        scenario: String::new(),
        steps: None,
        every: 1,
        last_only: false,
        summary: false,
        out: None,
        csv: None,
        check: false,
    };
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        let mut value = |name: &str| args.next().ok_or(format!("{name} needs a value"));
        let whole = |name: &str, v: String| {
            v.parse::<u64>()
                .map_err(|_| format!("{name} needs a whole number, found {v:?}"))
        };
        match a.as_str() {
            "--steps" => o.steps = Some(whole("--steps", value("--steps")?)?),
            "--every" => o.every = whole("--every", value("--every")?)?.max(1),
            "--out" => o.out = Some(value("--out")?),
            "--csv" => o.csv = Some(value("--csv")?),
            "--final" => o.last_only = true,
            "--summary" => o.summary = true,
            "--check" => o.check = true,
            "-h" | "--help" => return Err(String::new()),
            x if x.starts_with('-') => return Err(format!("unknown option {x}")),
            _ if o.scenario.is_empty() => o.scenario = a,
            _ => return Err("only one scenario at a time".into()),
        }
    }
    if o.scenario.is_empty() {
        return Err("which scenario?".into());
    }
    Ok(o)
}

fn run(o: &Options) -> Result<(), String> {
    let mut sim = Sim::load(&o.scenario).map_err(|e| e.to_string())?;
    for w in &sim.warnings {
        eprintln!("{w}");
    }
    if o.check {
        eprintln!(
            "{}: {} places, {} events, {} rules, {} meta",
            o.scenario,
            sim.graph.len(),
            sim.timeline.len(),
            sim.params.rules.unit_rules.len()
                + sim.params.rules.map_rules.len()
                + sim.params.rules.agent_rules.len(),
            sim.metas.len()
        );
        return Ok(());
    }
    let mut out: BufWriter<Box<dyn Write>> = BufWriter::new(match &o.out {
        Some(path) => Box::new(std::fs::File::create(path).map_err(|e| format!("{path}: {e}"))?),
        None => Box::new(std::io::stdout()),
    });
    let io = |e: std::io::Error| e.to_string();
    let steps = o.steps.unwrap_or(sim.steps);
    let json = !o.summary && (o.csv.is_none() || o.out.is_some());
    let mut tables = match &o.csv {
        Some(dir) => Some(csv::Tables::create(dir, &sim).map_err(|e| format!("{dir}: {e}"))?),
        None => None,
    };
    let mut places = sim.graph.len();
    if json {
        writeln!(out, "{}", output::header(&sim)).map_err(io)?;
    }
    let mut totals = vec![0.0; sim.params.rules.metrics.len()];
    let mut delivered = vec![0.0; sim.params.rules.resources.len()];
    let mut undelivered = delivered.clone();
    let mut happened: Vec<(u64, String)> = Vec::new();
    let mut pending: Vec<String> = Vec::new();
    for i in 0..steps {
        let at = sim.tick();
        let events = sim.step().map_err(|e| e.to_string())?;
        for (t, m) in totals.iter_mut().zip(&sim.state.metrics) {
            *t += m;
        }
        for (t, m) in delivered.iter_mut().zip(&sim.state.delivered) {
            *t += m;
        }
        for (t, m) in undelivered.iter_mut().zip(&sim.state.undelivered) {
            *t += m;
        }
        happened.extend(events.iter().filter(|_| at > 0).map(|e| (at, e.clone())));
        let last = i + 1 == steps;
        if let Some(t) = &mut tables {
            t.tick(&sim, &events).map_err(io)?;
            if last || (!o.last_only && (i + 1) % o.every == 0) {
                t.snapshot(&sim).map_err(io)?;
            }
        }
        pending.extend(events);
        if json && (last || (!o.last_only && (i + 1) % o.every == 0)) {
            if sim.graph.len() != places {
                places = sim.graph.len();
                writeln!(out, "{}", output::header(&sim)).map_err(io)?;
            }
            writeln!(out, "{}", output::tick(&sim, &pending)).map_err(io)?;
            pending.clear();
        }
    }
    if o.summary {
        let r = &sim.params.rules;
        let alive = sim.graph.alive.iter().filter(|a| **a).count();
        let units = sim.state.units.iter().filter(|u| u.alive).count();
        writeln!(out, "{}: {} ticks", o.scenario, sim.tick()).map_err(io)?;
        writeln!(
            out,
            "graph: {alive} places, {} edges, {units} units",
            sim.graph.edges.len()
        )
        .map_err(io)?;
        if !happened.is_empty() {
            writeln!(out, "events after the start:").map_err(io)?;
            for (t, e) in &happened {
                writeln!(out, "  {t:>6}  {e}").map_err(io)?;
            }
        }
        let active: Vec<&str> = sim
            .active
            .iter()
            .map(|&m| sim.metas[m].name.as_str())
            .collect();
        writeln!(
            out,
            "meta in force: {}",
            if active.is_empty() {
                "none".into()
            } else {
                active.join(", ")
            }
        )
        .map_err(io)?;
        writeln!(out, "networks:").map_err(io)?;
        for n in &sim.params.networks {
            writeln!(out, "  {:<24} speed {}", n.id, n.speed).map_err(io)?;
        }
        if !r.metrics.is_empty() {
            writeln!(out, "metrics, summed over the run:").map_err(io)?;
            for (m, t) in r.metrics.iter().zip(&totals) {
                writeln!(out, "  {m:<24} {t}").map_err(io)?;
            }
        }
        let in_transit = sim.in_transit();
        let mut first = true;
        for (i, def) in r.resources.iter().enumerate() {
            if def.scope != glassbox::Scope::Agent {
                continue;
            }
            if first {
                writeln!(out, "agents (delivered / nobody took / still on the way):")
                    .map_err(io)?;
                first = false;
            }
            writeln!(
                out,
                "  {:<24} {} / {} / {}",
                def.id, delivered[i], undelivered[i], in_transit[i]
            )
            .map_err(io)?;
        }
        writeln!(out, "accounts at the end:").map_err(io)?;
        for (a, acc) in sim.state.accounts.iter().enumerate() {
            let held: Vec<String> = r
                .resources
                .iter()
                .enumerate()
                .filter(|(_, d)| d.scope == glassbox::Scope::Global)
                .map(|(i, d)| format!("{} {}", d.id, acc[i]))
                .collect();
            writeln!(out, "  {:<24} {}", sim.account_names[a], held.join(", ")).map_err(io)?;
        }
    }
    if let Some(t) = tables {
        t.finish(&sim).map_err(io)?;
    }
    out.flush().map_err(io)
}

fn main() -> ExitCode {
    let o = match options() {
        Ok(o) => o,
        Err(m) => {
            if m.is_empty() {
                print!("{USAGE}");
                return ExitCode::SUCCESS;
            }
            eprintln!("glassbox-run: {m}\n\n{USAGE}");
            return ExitCode::from(2);
        }
    };
    match run(&o) {
        Ok(()) => ExitCode::SUCCESS,
        Err(m) => {
            eprintln!("glassbox-run: {m}");
            ExitCode::FAILURE
        }
    }
}
