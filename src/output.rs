//! The run as JSON lines: a `header` naming what the indices mean, then one `tick` per tick.

use std::fmt::Write;

use crate::Sim;

/// A number as JSON: the shortest form that reads back as the same double.
pub fn num(x: f64) -> String {
    if x.is_nan() {
        "null".into()
    } else if x.is_infinite() {
        if x > 0.0 { "\"inf\"" } else { "\"-inf\"" }.into()
    } else {
        format!("{x:?}")
    }
}

pub fn list(v: &[f64]) -> String {
    let parts: Vec<String> = v.iter().map(|x| num(*x)).collect();
    format!("[{}]", parts.join(","))
}

pub fn strings<S: AsRef<str>>(v: impl IntoIterator<Item = S>) -> String {
    let parts: Vec<String> = v.into_iter().map(|x| format!("{:?}", x.as_ref())).collect();
    format!("[{}]", parts.join(","))
}

/// The names behind the indices of the tick records. Written again when a place is added.
pub fn header(sim: &Sim) -> String {
    let r = &sim.params.rules;
    format!(
        "{{\"type\":\"header\",\"runner\":\"glassbox-run {}\",\"format\":\"{}.{}\",\"accounts\":{},\"places\":{},\"networks\":{},\"maps\":{},\"resources\":{},\"metrics\":{},\"unitdefs\":{},\"metas\":{},\"warnings\":{}}}",
        env!("CARGO_PKG_VERSION"),
        crate::scenario::FORMAT.0,
        crate::scenario::FORMAT.1,
        strings(&sim.account_names),
        strings(&sim.graph.names),
        strings(sim.params.networks.iter().map(|n| &n.id)),
        strings(r.maps.iter().map(|m| &m.id)),
        strings(r.resources.iter().map(|x| &x.id)),
        strings(&r.metrics),
        strings(r.units.iter().map(|u| &u.id)),
        strings(sim.metas.iter().map(|m| &m.name)),
        strings(&sim.warnings),
    )
}

/// The state after a tick, with the events applied before it.
pub fn tick(sim: &Sim, events: &[String]) -> String {
    let s = &sim.state;
    let maps: Vec<String> = s.maps.iter().map(|m| list(m)).collect();
    let accounts: Vec<String> = s.accounts.iter().map(|a| list(a)).collect();
    let units: Vec<String> = s
        .units
        .iter()
        .map(|u| {
            format!(
                "{{\"def\":{},\"place\":{},\"account\":{},\"alive\":{},\"stock\":{},\"satisfaction\":{}}}",
                u.def,
                u.place,
                u.account,
                u.alive,
                list(&u.stock),
                num(u.satisfaction)
            )
        })
        .collect();
    let edges: Vec<String> = sim
        .graph
        .edges
        .iter()
        .map(|e| {
            format!(
                "[{},{},{},{},{}]",
                e.a,
                e.b,
                e.network,
                num(e.length),
                e.oneway
            )
        })
        .collect();
    let mut out = String::new();
    write!(
        out,
        "{{\"type\":\"tick\",\"tick\":{},\"events\":{},\"metas\":{},\"speeds\":{},\"edges\":[{}],\"alive\":[{}],\"maps\":[{}],\"accounts\":[{}],\"units\":[{}],\"metrics\":{},\"delivered\":{},\"undelivered\":{},\"in_transit\":{},\"stored\":{}}}",
        s.tick,
        strings(events),
        strings(sim.active.iter().map(|&m| &sim.metas[m].name)),
        list(&sim.params.networks.iter().map(|n| n.speed).collect::<Vec<_>>()),
        edges.join(","),
        sim.graph.alive.iter().map(|a| a.to_string()).collect::<Vec<_>>().join(","),
        maps.join(","),
        accounts.join(","),
        units.join(","),
        list(&s.metrics),
        list(&s.delivered),
        list(&s.undelivered),
        list(&sim.in_transit()),
        list(&sim.stored()),
    )
    .unwrap();
    out
}
