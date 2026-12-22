//! Scenario files: what there is, what happens to the graph and when, and the GlassBox script.
//!
//! ```text
//! places 3                       # places 0, 1 and 2, or one `place <name>` each
//! accounts 2
//! network rail speed 2           # distance per tick (networks named by an edge have speed 1)
//! unitdef farm Farm
//! mapdef Dust decay 0.5 diffuse 0.1 min 0 max 100
//! resource Flour agent reach 3 via road rail speed 1 timed private
//! steps 30
//!
//! edge 0 1 network road length 2 # at time 0
//! unit farm 0 1 as oldFarm
//! map Soil 0 2
//! at 10 edge 1 2 network rail    # an interaction event at time 10
//! at 12 node 3 factor 0.5 Soil 4 # a node-wise event: place 3 appears, or its features change
//! at 20 cut 0 1                  # deletion events
//! at 20 remove node 2
//! at 22 offer oldFarm cost 2 appeal *=1.5   # how `nearest` agents weigh what it sends
//! at 25 meta railways
//! ---
//! unitRule farm ... end          # GlassBox rules and meta blocks
//! ```
//!
//! Everything that is not a declaration is an event of the timeline; without `at <time>` it
//! happens at time 0, in the order of the file. `include <file>` reads more of these lines
//! from another file and `rules <file>` another script, both relative to the scenario.

use std::path::{Path, PathBuf};

use glassbox::{Error, MapDef, Scope};

use crate::meta::{Network, Op};

/// The version of the format this runner reads, as `glassbox <major>.<minor>` at the top of a
/// scenario. A file of a later version is refused; one that names none is read as this one.
pub const FORMAT: (u32, u32) = (0, 2);

/// `file:line: ignored "<words>"`: what a line had after everything that was understood.
fn ignored(file: &str, no: usize, words: &[&str]) -> String {
    format!("{file}:{no}: ignored {:?}", words.join(" "))
}

/// Whether a word is a whole number: such a word is never a name (of a unit, of an account).
pub fn numeric(word: &str) -> bool {
    word.parse::<u64>().is_ok()
}

/// One timed change. Places, units, maps and resources are named, and looked up when the
/// event happens: an event can name a place that an earlier event made.
#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    /// Node-wise event: makes the place if there is none, then sets its features.
    Node {
        place: String,
        factor: Option<Op>,
        maps: Vec<(String, Op)>,
    },
    /// Interaction event: adds the edge, or changes the one of that network between the two.
    Edge {
        a: String,
        b: String,
        network: usize,
        length: Option<f64>,
        /// `oneway` or `twoway`; not said, an edge that is there keeps its direction.
        oneway: Option<bool>,
    },
    Cut {
        a: String,
        b: String,
        network: Option<usize>,
    },
    RemoveNode {
        place: String,
    },
    Unit {
        def: String,
        place: String,
        /// A name or a number; account 0 if not said.
        account: Option<String>,
        name: Option<String>,
    },
    RemoveUnit {
        unit: String,
    },
    Account {
        account: String,
        resource: String,
        value: Op,
    },
    /// Makes an account, with a name.
    NewAccount {
        name: String,
    },
    Stock {
        unit: String,
        resource: String,
        value: Op,
    },
    /// How the unit's offers are weighed by `nearest` agents: see [`crate::engine::Standing`].
    Offer {
        unit: String,
        cost: Option<Op>,
        appeal: Option<Op>,
        reach: Option<Op>,
    },
    Meta {
        name: String,
        on: bool,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub struct Timed {
    /// In effect from the tick that starts at this time.
    pub t: f64,
    pub file: String,
    pub line: usize,
    /// The line as written, for the run's log.
    pub text: String,
    pub event: Event,
}

#[derive(Clone, Debug)]
pub struct ResourceDecl {
    pub id: String,
    pub scope: Scope,
    pub reach: Option<f64>,
    pub private: bool,
    pub via: Vec<String>,
    pub speed: f64,
    /// How much of what a sender could not give it keeps for the next tick.
    pub store: f64,
    pub timed: bool,
    pub nearest: bool,
    pub file: String,
    pub line: usize,
}

#[derive(Clone, Debug)]
pub struct Scenario {
    pub file: String,
    pub places: Vec<String>,
    pub accounts: usize,
    pub steps: u64,
    pub unitdefs: Vec<(String, String)>,
    pub mapdefs: Vec<MapDef>,
    pub resources: Vec<ResourceDecl>,
    /// The first is `default`, the network of edges that name none.
    pub networks: Vec<Network>,
    /// Sorted by time; events of the same time keep the order of the file.
    pub timeline: Vec<Timed>,
    /// File name and text of each script.
    pub scripts: Vec<(String, String)>,
    /// The version the scenario says it is written in, if it says.
    pub format: Option<(u32, u32)>,
    /// What was read and ignored.
    pub warnings: Vec<String>,
}

impl Scenario {
    pub fn load(path: &str) -> Result<Scenario, Error> {
        let text = read(path, path, 0)?;
        Scenario::parse_in(path, &text, Path::new(path).parent())
    }

    /// Reads a scenario that includes no other file.
    pub fn parse(file: &str, text: &str) -> Result<Scenario, Error> {
        Scenario::parse_in(file, text, None)
    }

    fn parse_in(file: &str, text: &str, dir: Option<&Path>) -> Result<Scenario, Error> {
        let mut sc = Scenario {
            file: file.to_string(),
            places: Vec::new(),
            accounts: 1,
            steps: 1,
            unitdefs: Vec::new(),
            mapdefs: Vec::new(),
            resources: Vec::new(),
            networks: vec![Network {
                id: "default".into(),
                speed: 1.0,
            }],
            timeline: Vec::new(),
            scripts: Vec::new(),
            format: None,
            warnings: Vec::new(),
        };
        sc.read(file, text, dir, 0)?;
        sc.timeline.sort_by(|a, b| a.t.total_cmp(&b.t));
        Ok(sc)
    }

    fn network(&mut self, id: &str) -> usize {
        match self.networks.iter().position(|n| n.id == id) {
            Some(i) => i,
            None => {
                self.networks.push(Network {
                    id: id.to_string(),
                    speed: 1.0,
                });
                self.networks.len() - 1
            }
        }
    }

    fn read(
        &mut self,
        file: &str,
        text: &str,
        dir: Option<&Path>,
        depth: u32,
    ) -> Result<(), Error> {
        let mut script_from = None;
        for (i, raw) in text.lines().enumerate() {
            let no = i + 1;
            if raw.trim() == "---" {
                script_from = Some(no);
                break;
            }
            // `#` and `//` start a comment, as in a script.
            let body = raw.split('#').next().unwrap_or("");
            let body = body.split("//").next().unwrap_or("");
            let w: Vec<&str> = body.split_whitespace().collect();
            if w.is_empty() {
                continue;
            }
            let e = |m: String| Error::new(file, no, m);
            let (t, w) = if w[0] == "at" {
                let t = w
                    .get(1)
                    .and_then(|x| x.parse::<f64>().ok())
                    .filter(|t| t.is_finite() && *t >= 0.0)
                    .ok_or_else(|| e("at needs a time, 0 or more".into()))?;
                (Some(t), &w[2..])
            } else {
                (None, &w[..])
            };
            if w.is_empty() {
                return Err(e("at needs an event".into()));
            }
            if t.is_none() && self.declaration(file, no, w, dir, depth)? {
                continue;
            }
            let event = self.event(file, no, w)?;
            self.timeline.push(Timed {
                t: t.unwrap_or(0.0),
                file: file.to_string(),
                line: no,
                text: body.split_whitespace().collect::<Vec<_>>().join(" "),
                event,
            });
        }
        if let Some(from) = script_from {
            // Blank lines in front keep the script's line numbers those of the file.
            let mut script = "\n".repeat(from);
            for l in text.lines().skip(from) {
                script.push_str(l);
                script.push('\n');
            }
            self.scripts.push((file.to_string(), script));
        }
        Ok(())
    }

    /// Reads a declaration. Returns false when the line is an event.
    fn declaration(
        &mut self,
        file: &str,
        no: usize,
        w: &[&str],
        dir: Option<&Path>,
        depth: u32,
    ) -> Result<bool, Error> {
        let e = |m: String| Error::new(file, no, m);
        let arg = |i: usize| {
            w.get(i)
                .copied()
                .ok_or_else(|| e(format!("{} is incomplete", w.join(" "))))
        };
        let num = |i: usize| -> Result<f64, Error> {
            let x = arg(i)?;
            x.parse::<f64>()
                .ok()
                .filter(|v| !v.is_nan())
                .ok_or_else(|| e(format!("expected a number, found {x:?}")))
        };
        let count = |i: usize| -> Result<u64, Error> {
            let x = arg(i)?;
            x.parse::<u64>()
                .map_err(|_| e(format!("expected a whole number, found {x:?}")))
        };
        // What a line has after its last word that means something is ignored, with a warning.
        let mut rest = match w[0] {
            "glassbox" | "places" | "place" | "accounts" | "steps" | "include" | "rules" => 2,
            _ => w.len(),
        };
        match w[0] {
            "glassbox" => {
                let v = arg(1)?;
                let parsed = v
                    .split_once('.')
                    .and_then(|(a, b)| Some((a.parse::<u32>().ok()?, b.parse::<u32>().ok()?)))
                    .ok_or_else(|| e(format!("expected a version as 0.2, found {v:?}")))?;
                if parsed > FORMAT {
                    return Err(e(format!(
                        "written for format {v}: this runner reads up to {}.{}",
                        FORMAT.0, FORMAT.1
                    )));
                }
                self.format = Some(parsed);
            }
            "places" => {
                for _ in 0..count(1)? {
                    self.places.push(self.places.len().to_string());
                }
            }
            "place" => {
                let name = arg(1)?;
                if self.places.iter().any(|p| p == name) {
                    return Err(e(format!("there are two places {name:?}")));
                }
                self.places.push(name.to_string());
            }
            "accounts" => self.accounts = count(1)?.max(1) as usize,
            "steps" => self.steps = count(1)?,
            "unitdef" => {
                let id = arg(1)?;
                let name = if w.len() > 2 {
                    w[2..].join(" ")
                } else {
                    id.to_string()
                };
                self.unitdefs.push((id.to_string(), name));
            }
            "mapdef" => {
                let mut d = MapDef::new(arg(1)?);
                if self.mapdefs.iter().any(|m| m.id == d.id) {
                    return Err(e(format!("there are two mapdef {}", d.id)));
                }
                let mut i = 2;
                while i < w.len() {
                    let field = match w[i] {
                        "decay" => &mut d.decay,
                        "diffuse" => &mut d.diffuse,
                        "min" => &mut d.min,
                        "max" => &mut d.max,
                        _ => {
                            rest = i;
                            break;
                        }
                    };
                    *field = num(i + 1)?;
                    i += 2;
                }
                self.mapdefs.push(d);
            }
            "network" => {
                let n = self.network(arg(1)?);
                let mut i = 2;
                while i < w.len() {
                    match w[i] {
                        "speed" => {
                            let v = num(i + 1)?;
                            if !(v >= 0.0 && v.is_finite()) {
                                return Err(e("a speed is 0 or more".into()));
                            }
                            self.networks[n].speed = v;
                        }
                        _ => {
                            rest = i;
                            break;
                        }
                    }
                    i += 2;
                }
            }
            "resource" | "agent" => {
                // `agent Flour ...` is `resource Flour agent ...`.
                let (scope, mut i) = if w[0] == "agent" {
                    (Scope::Agent, 2)
                } else {
                    let s = arg(2)?;
                    let scope = Scope::parse(s).ok_or_else(|| {
                        e(format!("expected local, global or agent, found {s:?}"))
                    })?;
                    (scope, 3)
                };
                let mut r = ResourceDecl {
                    id: arg(1)?.to_string(),
                    scope,
                    reach: None,
                    private: false,
                    via: Vec::new(),
                    speed: 1.0,
                    store: 0.0,
                    timed: false,
                    nearest: false,
                    file: file.to_string(),
                    line: no,
                };
                if self.resources.iter().any(|x| x.id == r.id) {
                    return Err(e(format!("there are two resources {}", r.id)));
                }
                const KEYS: [&str; 7] =
                    ["reach", "private", "via", "speed", "store", "timed", "nearest"];
                let mut travels = false;
                while i < w.len() {
                    if !KEYS.contains(&w[i]) {
                        rest = i;
                        break;
                    }
                    travels = true;
                    match w[i] {
                        "private" => r.private = true,
                        "timed" => r.timed = true,
                        "nearest" => r.nearest = true,
                        k @ ("reach" | "speed" | "store") => {
                            let v = num(i + 1)?;
                            if !(v >= 0.0) {
                                return Err(e(format!("{k} is 0 or more")));
                            }
                            match k {
                                "reach" => r.reach = Some(v),
                                "speed" => r.speed = v,
                                _ => r.store = v,
                            }
                            i += 1;
                        }
                        "via" => {
                            while i + 1 < w.len() && !KEYS.contains(&w[i + 1]) {
                                i += 1;
                                r.via.push(w[i].to_string());
                            }
                            if r.via.is_empty() {
                                return Err(e("via needs a network".into()));
                            }
                        }
                        _ => unreachable!("one of KEYS"),
                    }
                    i += 1;
                }
                if scope != Scope::Agent && travels {
                    return Err(e(format!(
                        "{} is not an agent resource: it does not travel",
                        r.id
                    )));
                }
                self.resources.push(r);
            }
            "include" | "rules" => {
                if depth > 8 {
                    return Err(e("files include each other".into()));
                }
                let name = arg(1)?;
                let path: PathBuf = dir.map_or_else(|| PathBuf::from(name), |d| d.join(name));
                let shown = path.to_string_lossy().to_string();
                let text = read(&shown, file, no)?;
                if w[0] == "rules" {
                    self.scripts.push((shown, text));
                } else {
                    self.read(&shown, &text, dir, depth + 1)?;
                }
            }
            _ => return Ok(false),
        }
        if rest < w.len() {
            self.warnings.push(ignored(file, no, &w[rest..]));
        }
        Ok(true)
    }

    fn event(&mut self, file: &str, no: usize, w: &[&str]) -> Result<Event, Error> {
        let e = |m: String| Error::new(file, no, m);
        let arg = |i: usize| {
            w.get(i)
                .map(|x| x.to_string())
                .ok_or_else(|| e(format!("{} is incomplete", w.join(" "))))
        };
        let op = |i: usize| -> Result<Op, Error> {
            let x = arg(i)?;
            Op::parse(&x).ok_or_else(|| {
                e(format!(
                    "expected a number or +=, -=, *=, /= and a number, found {x:?}"
                ))
            })
        };
        // Where the words that mean nothing start: they are ignored, with a warning.
        let mut rest = w.len();
        let event = match w[0] {
            "node" | "place" => {
                let mut factor = None;
                let mut maps = Vec::new();
                let mut i = 2;
                while i < w.len() {
                    if w[i] == "factor" {
                        factor = Some(op(i + 1)?);
                    } else {
                        maps.push((w[i].to_string(), op(i + 1)?));
                    }
                    i += 2;
                }
                Event::Node {
                    place: arg(1)?,
                    factor,
                    maps,
                }
            }
            "map" => {
                rest = 4;
                Event::Node {
                    place: arg(2)?,
                    factor: None,
                    maps: vec![(arg(1)?, op(3)?)],
                }
            }
            "factor" => {
                rest = 3;
                Event::Node {
                    place: arg(1)?,
                    factor: Some(op(2)?),
                    maps: Vec::new(),
                }
            }
            "edge" => {
                let (a, b) = (arg(1)?, arg(2)?);
                let (mut network, mut length, mut oneway) = (0, None, None);
                let mut i = 3;
                while i < w.len() {
                    match w[i] {
                        "oneway" => oneway = Some(true),
                        "twoway" => oneway = Some(false),
                        "network" => {
                            network = self.network(&arg(i + 1)?);
                            i += 1;
                        }
                        "length" => {
                            let x = arg(i + 1)?;
                            length = Some(
                                x.parse::<f64>()
                                    .ok()
                                    .filter(|v| v.is_finite() && *v >= 0.0)
                                    .ok_or_else(|| e("a length is 0 or more".into()))?,
                            );
                            i += 1;
                        }
                        _ => {
                            rest = i;
                            break;
                        }
                    }
                    i += 1;
                }
                Event::Edge {
                    a,
                    b,
                    network,
                    length,
                    oneway,
                }
            }
            "cut" => {
                let network = match w.get(3) {
                    None => None,
                    Some(&"network") => {
                        let id = arg(4)?;
                        rest = 5;
                        Some(
                            self.networks
                                .iter()
                                .position(|n| n.id == id)
                                .ok_or_else(|| e(format!("there is no network {id:?}")))?,
                        )
                    }
                    Some(_) => {
                        rest = 3;
                        None
                    }
                };
                Event::Cut {
                    a: arg(1)?,
                    b: arg(2)?,
                    network,
                }
            }
            "unit" => {
                // unit <kind> <place> [<account>] [as <name>]
                let mut i = 3;
                let account = match w.get(i) {
                    Some(&a) if a != "as" => {
                        i += 1;
                        Some(a.to_string())
                    }
                    _ => None,
                };
                let name = if w.get(i) == Some(&"as") {
                    let name = arg(i + 1)?;
                    if numeric(&name) {
                        return Err(e(format!(
                            "a unit cannot be named {name}: a number is the unit made in that order"
                        )));
                    }
                    i += 2;
                    Some(name)
                } else {
                    None
                };
                rest = i;
                Event::Unit {
                    def: arg(1)?,
                    place: arg(2)?,
                    account,
                    name,
                }
            }
            "remove" => {
                rest = 3;
                match arg(1)?.as_str() {
                    "unit" => Event::RemoveUnit { unit: arg(2)? },
                    "node" | "place" => Event::RemoveNode { place: arg(2)? },
                    k => return Err(e(format!("remove: expected unit or node, found {k:?}"))),
                }
            }
            "account" if w.len() == 2 => {
                let name = arg(1)?;
                if numeric(&name) {
                    return Err(e(format!(
                        "an account cannot be named {name}: a number is the account made in that order"
                    )));
                }
                Event::NewAccount { name }
            }
            "account" => {
                rest = 4;
                Event::Account {
                    account: arg(1)?,
                    resource: arg(2)?,
                    value: op(3)?,
                }
            }
            "stock" => {
                rest = 4;
                Event::Stock {
                    unit: arg(1)?,
                    resource: arg(2)?,
                    value: op(3)?,
                }
            }
            "offer" => {
                let (mut cost, mut appeal, mut reach) = (None, None, None);
                let mut i = 2;
                while i < w.len() {
                    match w[i] {
                        "cost" => cost = Some(op(i + 1)?),
                        "appeal" => appeal = Some(op(i + 1)?),
                        "reach" => reach = Some(op(i + 1)?),
                        _ => {
                            rest = i;
                            break;
                        }
                    }
                    i += 2;
                }
                if cost.is_none() && appeal.is_none() && reach.is_none() {
                    return Err(e("offer: expected cost, appeal or reach and a value".into()));
                }
                Event::Offer {
                    unit: arg(1)?,
                    cost,
                    appeal,
                    reach,
                }
            }
            "meta" | "unmeta" => {
                rest = 2;
                Event::Meta {
                    name: arg(1)?,
                    on: w[0] == "meta",
                }
            }
            k => return Err(e(format!("unknown line {k:?}"))),
        };
        if rest < w.len() {
            self.warnings.push(ignored(file, no, &w[rest..]));
        }
        Ok(event)
    }
}

fn read(path: &str, from: &str, line: usize) -> Result<String, Error> {
    std::fs::read_to_string(path).map_err(|err| Error::new(from, line, format!("{path}: {err}")))
}
