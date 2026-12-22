# glassbox-run

Runs a [GlassBox](https://crates.io/crates/glassbox) simulation from its first tick to its last
with nobody at the controls: you give it the graph, the GlassBox elements on it (units, maps,
resources, rules) and the agents, and it writes what happened.

    cargo run --release -- examples/valley.scn             # the state after every tick, as JSON lines
    cargo run --release -- --summary examples/valley.scn   # a short text summary
    cargo test

Pure Rust, and `glassbox` is its only dependency. It needs Rust 1.75 or later.

Three things are added to GlassBox's tick:

* **The graph changes over time.** It is not a series of snapshots but a stream of timed events,
  as in Temporal Graph Networks (Rossi et al., 2020): *node-wise events* make a place or change
  its features, *interaction events* add an edge between two places (several per pair, one per
  network), *deletion events* remove them.
* **The GlassBox structures are stable, and change through meta-descriptors.** A `meta` block
  is a named set of changes to networks, agents, maps and rules: a technology, a law, a season.
  The structures in force are the declared ones with the active meta-descriptors applied, so
  switching one off gives back exactly what was there.
* **Agents travel networks at a speed.** An edge has a network and a length, a network has a
  speed, and an agent takes the quickest way within its reach.

A run is deterministic: the same scenario gives the same output, bit for bit. On a graph of
plain edges that does not change, a tick gives the same state as `glassbox::step`
(`tests/conformance.rs` checks it on the scenarios GlassBox's JavaScript port is checked with,
which this runner reads as they are).

## A scenario

The whole format (files, every line, the tick, the output records, a grammar, and the
behaviours that are still accidents) is in [docs/FORMAT.md](docs/FORMAT.md); this is the short
version.

A scenario is declarations and events, a line `---`, then the GlassBox script.
[examples/valley.scn](examples/valley.scn) uses nearly all of it.

### Declarations

| Line | Meaning |
| --- | --- |
| `glassbox 0.2` | the format the file is written in |
| `places 5` | places `0` to `4` |
| `place town` | a named place |
| `accounts 2` | how many accounts hold global resources (0 is the public one) |
| `network rail speed 2` | a network and the distance covered on it per tick (1 if not said; an edge that names a new network declares it) |
| `unitdef farm Farm` | a kind of unit |
| `mapdef Dust decay 0.3 diffuse 0.1 min 0 max 100` | a map |
| `resource Cash global` | a resource: `local`, `global` or `agent` |
| `agent Flour reach 3 via road rail speed 1 store 10 timed nearest private` | an agent resource and how its agents travel (same as `resource Flour agent ...`) |
| `steps 40` | how many ticks to run |
| `include more.scn`, `rules economy.gbx` | more of these lines, or another script, from a file next to the scenario |

### Events

Every other line is an event. With `at <time>` in front it happens at that time; without, at
time 0, in the order of the file. An event is in effect from the tick that starts at its time
(times need not be whole: `at 2.5` is in effect from tick 3).

| Line | Meaning |
| --- | --- |
| `node town factor 0.5 Soil 4` | node-wise event: makes the place if there is none, then sets its features (its output factor and its values on maps). Also written `map Soil town 4`, `factor town 0.5` |
| `offer mill cost 2 appeal *=1.5 reach 3` | how the units that take from a `nearest` agent weigh what this unit sends (see Agents) |
| `edge a b network rail length 3 oneway` | interaction event: adds the edge, or changes the one of that network between the two places. Network `default`, length 1 and both ways if not said; an edge that is there keeps its length and direction unless told (`oneway`, `twoway`) |
| `cut a b` | removes the edges between two places (`network rail`: that one only) |
| `remove node town` | removes a place, its edges and its units |
| `unit farm town 1 as oldFarm` | a unit: kind, place, account, and a name to call it by later |
| `remove unit oldFarm` | by name, or by number in the order they were made |
| `account crown` | makes an account with a name |
| `account 1 Cash 20`, `account crown Cash 20` | a global resource in an account |
| `stock oldFarm Flour 2` | a resource held by a unit |
| `meta railways`, `unmeta railways` | switches a meta-descriptor on or off |

Numbers that are set can be changed instead: `account 1 Cash +=100`, `factor town *=0.5`
(`+=`, `-=`, `*=`, `/=`).

The events are tried when the scenario is read, so a place misspelt in an event of time 900 is
reported before the run, with its line.

### Script

The script is GlassBox's (`unitRule`, `mapRule`, `agentRule`: see the
[language](https://github.com/sirmmo/lilienstern/blob/main/docs/SCRIPTING.md)), plus `meta`
blocks:

```text
meta railways
    at 20                             # becomes active at time 20,
    when global Science atLeast 50    # once this holds (in account 0, or `account 1`),
    when metric Shipments atLeast 3   # and this (the metric's count in the tick before),
    requires steam                    # and only after this other one
    network rail speed *=2
    agent Flour reach +=2             # also: speed, store, via <networks>, private|timed|nearest on|off
    map Pollution decay 0.2           # also: diffuse, min, max
    rule mustardFactory rate 5        # also: inputs, outputs, in <R>, out <R>, on, off
end
```

A meta-descriptor with `at`, `when` or `requires` becomes active by itself, once, when all of
them hold. One with none is switched by `at <time> meta <name>` events only. `rule <name>`
changes every unit rule and map rule of that name: `inputs` and `outputs` everything it takes
or gives, `in Flour` and `out Pollution` one resource or map, `off` stops it.

## Agents

GlassBox sends each agent resource to the nearest units that need it, counting steps along the
graph. Here:

* crossing an edge takes `length / (network speed x agent speed)` ticks;
* an agent takes the quickest way over the networks it can use (`via`), and `reach` is the
  longest trip it makes, in ticks. A faster network brings more units within reach and can
  change which one is nearest;
* by default the load is there within the tick, as in GlassBox. A `timed` agent's load arrives
  after the whole ticks its trip takes (a trip of 2.5 ticks: 2 ticks later), and what is on its
  way to a unit counts against what the unit still asks for. A load on its way is not lost if
  its road is cut; it is if its unit is removed.
* by default each sender, in the order the units were made, gives to the units nearest to it, as
  in GlassBox: when there is more than enough, the first sender serves everyone in its reach. A
  `nearest` agent turns it round: every unit takes from the nearest sender in reach (the
  cheapest trips are served first). Use it when who supplies whom matters, as in `od.csv`.
* a sender of a `nearest` agent can have a standing, set by `offer <unit> cost <n> appeal <n> reach <n>`
  events: units take first from the sender with the least `(cost + time of the trip) / appeal`.
  The cost is what the load costs before it leaves, in ticks of travel; the appeal is how much
  it is wanted (1 if not said; with 0 nobody takes it). The trip alone is bounded by the agent's reach and, if the sender
  has one, by its own, whichever is less.

* what a sender cannot give in a tick is lost, as in GlassBox, unless the agent has `store <n>`:
  then the sender keeps up to `n` of it and offers it again in the next tick.

A rule written `rate 10 together` runs for all its units on the same ticks; without `together`
each unit has its own turn, as in GlassBox.

Maps spread over all edges, whatever their network or direction.

## Output

JSON lines. A `header` names what the indices mean (places, networks, maps, resources, metrics,
unit kinds), and is written again when a place is added. Then one `tick` per tick: the events
applied before it, the meta-descriptors in force, network speeds, edges
(`[from, to, network, length, oneway]`), and GlassBox's state (maps, accounts, units, metrics,
what agents delivered, what nobody took, what is on its way).

    glassbox-run [--steps n] [--every n] [--final] [--summary] [--out file] [--check] <scenario>

## As a library

```rust
let mut sim = glassbox_run::Sim::load("examples/valley.scn")?;
for _ in 0..sim.steps {
    let events = sim.step()?;          // events applied, then one tick
    println!("{}", glassbox_run::output::tick(&sim, &events));
}
```

`sim.state` is a `glassbox::State`, `sim.graph` the graph as it is now, `sim.params` the
structures in force and `sim.base` the ones declared.

Licence: GPL-3.0-or-later, as GlassBox.

## CSV tables

`--csv <dir>` writes the run as tables instead of JSON lines:

| file | rows | columns |
|---|---|---|
| `ticks.csv` | one per tick | places, edges, units, active metas, `metric_*`, `delivered_*` / `undelivered_*` / `in_transit_*` per agent resource, `speed_*` per network, `sum_*` per map |
| `events.csv` | one per event applied | the tick it took effect at, its line (`meta <name>` for one that switched on by itself) |
| `flows.csv` | one per unit that sent to another, per tick | resource, the two units (index, name, place), amount, time on the way, length of the route, edges crossed |
| `od.csv` | one per pair of units, at the end | the origin-destination matrix: `flows.csv` summed over the run, with the first and last tick and the means weighted by amount |
| `places.csv` | every `--every` ticks and at the end | one row per place that holds a unit or a non-zero map: the maps, the number of units |
| `units.csv` | same | name, unitdef, place, account, satisfaction, stock of each local and agent resource |
| `accounts.csv` | same | the global resources of each account |

    glassbox-run --csv out --every 10 examples/valley.scn

From Rust: `glassbox_run::csv::Tables` (`create`, `tick`, `snapshot`, `finish`); the flows of
the last tick are in `Sim::flows`.
