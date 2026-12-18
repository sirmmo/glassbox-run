# The GlassBox format

What a GlassBox run is written in, and what comes out of it: the scenario file, the rule
script, the meta-descriptors, the tick they are run by, and the records of the run.

This describes what `glassbox-run` 0.1.0 reads and writes, with the `glassbox` crate 0.1 for
the rule language. It is taken from the code (`src/scenario.rs`, `src/meta.rs`, `src/engine.rs`,
`src/sim.rs`, `src/output.rs`, `src/csv.rs`, and `script.rs` and `engine.rs` of the crate), and
where a behaviour is an accident of the code rather than a choice it is listed under
[Quirks](#11-quirks-and-what-is-not-defined), not hidden.

1. [Files](#1-files)
2. [Lexical rules](#2-lexical-rules)
3. [The model](#3-the-model)
4. [Scenario: declarations](#4-scenario-declarations)
5. [Scenario: events](#5-scenario-events)
6. [Script: rules](#6-script-rules)
7. [Script: meta-descriptors](#7-script-meta-descriptors)
8. [The tick](#8-the-tick)
9. [Agents](#9-agents)
10. [Output](#10-output)
11. [Quirks and what is not defined](#11-quirks-and-what-is-not-defined)
12. [Grammar](#12-grammar)

## 1. Files

| File | Holds | Read by |
| --- | --- | --- |
| scenario (`.scn`) | declarations and events, then optionally a line `---` and a script | `glassbox-run <file>`, `include <file>` |
| script (`.gbx`) | rule blocks and `meta` blocks only | `rules <file>`, or the part of a scenario after `---` |

The extensions are a habit, not a rule: nothing looks at them. Files are UTF-8 text, one
statement per line. `include` and `rules` take a path relative to the directory of the scenario
that was given on the command line (also from an included file in another directory). Files may
include each other 9 deep.

An included file is a scenario like any other: its declarations and events are added where the
`include` line stands, and it may end with its own `---` and script. All scripts are compiled
in the order they were met, into one set of rules; `meta` blocks from all of them are compiled
together, so one can require another from any file.

A scenario is the whole run: there is no other input. The same scenario gives the same output,
bit for bit.

## 2. Lexical rules

* A line is split into words at spaces and tabs. There is no quoting and no line continuation:
  a name is one word and cannot hold a space.
* Before `---`, `#` starts a comment that runs to the end of the line.
* In a script, `#` and `//` both start a comment.
* Blank lines mean nothing. Indentation means nothing.
* Words are case-sensitive: `unitRule`, `atLeast`, `repeatAfter`.
* A number is what Rust's `f64` parser reads (`3`, `-0.5`, `1e3`), and must be finite. Counts
  (`places`, `accounts`, `steps`, an account number) are whole and not negative.
* A change (*op*) is one word: `5` or `=5` sets a value, `+=5`, `-=5`, `*=5`, `/=5` change the
  value there is. `/=0` is refused. Nothing may stand between the sign and the number.
* An error is reported as `file:line: message` and stops the run before its first tick. The
  events are all tried once when the scenario is read, so an event of time 900 that names a
  place that will not exist then is reported at once.

## 3. The model

| Thing | What it is | Declared by |
| --- | --- | --- |
| place | a node of the graph; has an index (the order it was made), a name, an output factor (1) and a value on every map (0) | `places`, `place`, a `node` event |
| network | a kind of edge, with a speed: distance covered per tick | `network`, or the first edge that names it |
| edge | joins two places on one network, with a length; at most one per network between two places | `edge` event |
| account | holds the global resources; account 0 is the public one | `accounts` |
| resource | `local` (held by a unit), `global` (held by the unit's account) or `agent` (sent to the units that need it) | `resource`, `agent`, or first use in a rule |
| map | a number per place, with decay, diffusion, a minimum and a maximum | `mapdef`, or first use in a rule |
| unit kind | what rules apply to | `unitdef` only |
| unit | one unit of a kind at a place, on an account; has a stock of each local and agent resource and a satisfaction (0 to 1, starts at 1) | `unit` event |
| metric | a count per tick | first `log` that names it |
| rule | what units do (`unitRule`), what places do (`mapRule`), what agents leave on their way (`agentRule`) | script |
| meta-descriptor | a named set of changes to networks, agents, maps and rules that can be on or off | `meta` block |

Time is the number of ticks that have run. A tick has no unit of its own: the scenario decides
what it is (a day, a year), and so with lengths.

## 4. Scenario: declarations

Declarations have no time and cannot follow `at`. They may stand anywhere before `---`; their
order matters only where noted.

| Line | Meaning | Default |
| --- | --- | --- |
| `places <n>` | adds `n` places named by their index (`0`, `1`, ...) | |
| `place <name>` | adds a named place; two of the same name is an error | |
| `accounts <n>` | how many accounts there are (at least 1) | 1 |
| `steps <n>` | how many ticks to run | 1 |
| `network <id> [speed <n>]` | a network; speed 0 or more (0: nothing moves on it) | speed 1 |
| `unitdef <id> [<name> ...]` | a unit kind; the rest of the line is its display name | name = id |
| `mapdef <id> [decay <n>] [diffuse <n>] [min <n>] [max <n>]` | a map; two of the same id is an error | 0, 0, 0, no maximum |
| `resource <id> local` | a resource held by units | |
| `resource <id> global` | a resource held by accounts | |
| `resource <id> agent [<settings>]` | a resource carried by agents | see below |
| `agent <id> [<settings>]` | the same as `resource <id> agent ...` | |
| `include <file>` | reads a scenario file here | |
| `rules <file>` | reads a script file | |

Agent settings, in any order:

| Setting | Meaning | Default |
| --- | --- | --- |
| `reach <n>` | the longest trip, in ticks | 6 |
| `speed <n>` | multiplies the speed of every network for this agent | 1 |
| `via <network> ...` | the networks it may use (they must exist by the end of the scenario) | all |
| `timed` | a load arrives after the whole ticks its trip takes | within the tick |
| `nearest` | every unit takes from the best sender in reach | senders give in their order |
| `private` | delivered only to units of the sender's account | to any unit |

The network `default` always exists, with index 0: it is the network of an edge that names
none. A resource may be declared once in scenarios; a rule that uses an undeclared resource
declares it with the scope of the statement (`local`, `global`, `agent`) and the defaults
above; using a resource with another scope than it has is an error.

## 5. Scenario: events

Every line that is not a declaration is an event. `at <time> <event>` gives it a time, 0 or
more and not necessarily whole; without `at` the time is 0. Events are applied in order of
time, and at the same time in the order they were read. An event of time *t* is applied before
the first tick whose number is at least *t*: `at 2.5` before tick 3, `at 3` before tick 3 too
(ticks are numbered from 0).

Places, units, maps and resources are looked up when the event happens, so an event can name a
place or a unit that an earlier event made.

| Line | Meaning |
| --- | --- |
| `node <place> [factor <op>] [<map> <op>] ...` | node-wise event. Makes the place if there is none, then changes its output factor and its values on maps. `place` is a synonym after `at` |
| `map <map> <place> <op>` | the same, for one map |
| `factor <place> <op>` | the same, for the factor |
| `edge <a> <b> [network <id>] [length <n>] [oneway]` | interaction event. Adds the edge, or replaces the one of that network between the two places (in either direction). Network `default`, length 1 (or the length the edge had), both ways unless `oneway` (then from `a` to `b` only). The places must exist and differ; a network not seen before is declared with speed 1 |
| `cut <a> <b> [network <id>]` | deletion event. Removes the edges between the two places, or that network's only; an error if there is none |
| `remove node <place>` | removes the place and its edges, kills its units, zeroes its maps. Its index is never used again; a later `node` of the same name makes a new place. Also `remove place` |
| `unit <kind> <place> [<account>] [as <name>]` | makes a unit. Account 0 if not said. The name must not be that of a living unit |
| `remove unit <unit>` | kills the unit |
| `account <n> <resource> <op>` | changes what an account holds of a global resource |
| `stock <unit> <resource> <op>` | changes what a unit holds of a local or agent resource |
| `offer <unit> [cost <op>] [appeal <op>] [reach <op>]` | changes the unit's standing as a sender of `nearest` agents (see [Agents](#9-agents)); at least one of the three. Each is kept at 0 or more. Cost starts at 0, appeal at 1, reach at no limit; a change (`+=`, `*=`) to a reach that was never set starts from 0 |
| `meta <name>` | switches a meta-descriptor on |
| `unmeta <name>` | switches it off |

A `<unit>` is the name given with `as`, or the unit's number in the order units were made
(from 0, counting the dead). A name is tried first. Only living units are found.

## 6. Script: rules

A script is a sequence of blocks. A block runs from a header `<kind> <name>` to a line `end`.

| Kind | Runs |
| --- | --- |
| `unitRule` (also `rule`) | on every unit of the kinds it applies to |
| `mapRule` | on every living place, for account 0 |
| `agentRule` | on the places a load passes |
| `zoneRule` | never: read and ignored with a warning (a graph has no zones) |
| `meta` | see the next section |

Several rules may have the same name.

### Statements of `unitRule` and `mapRule`

| Statement | Meaning |
| --- | --- |
| `appliesTo <kind> ...` | unit rules only: the kinds it applies to. Default: the kind named as the rule. Each must be a `unitdef` |
| `rate <n>` | runs every `n` ticks (rounded, at least 1). Default 1 |
| `local <R> in <n>` | input: taken from the unit |
| `global <R> in <n>` | input: taken from the unit's account |
| `agent <R> in <n>` | input: taken from the unit, which agents refill |
| `local <R> out <n>`, `global <R> out <n>` | output: given to the unit, to its account |
| `agent <R> out <n>` | output: sent by agents in this tick |
| `<R> in <n>`, `<R> out <n>` | no scope: `local` |
| `global <R> <cmp> <n>` | test on the account. Only global resources can be tested |
| `map <M> <cmp> <n>` | test on the place's value |
| `map <M> in <n> [radius <r>]` | taken from the map, down to its minimum |
| `map <M> out <n> [radius <r>]` | added to the map |
| `test <test>` | the same test; `test` takes no `in` or `out` |
| `log [-<option> ...] <metric> [<n>]` | adds `n` (default 1) to the metric |
| `options`, `successEvent`, `onFail` | read and not simulated (a warning) |

`<cmp>` is `atLeast` (≥), `atMost` (≤), `greater` (>), `less` (<) or `is` (equal within 1e-9).
A map rule has no unit: it takes `map`, `test` and `log` statements only.

With a radius, a place *d* steps away gets (or loses) `n / (1 + d)`; steps are counted over
edges of any network, in both directions.

Options (`-timestamp=Time`, `-map=...`, `-sendTo`, `-via`, `-using`, `-count`, `-id`, as
`-key=value` or `-key value`) are those of SimCity's scripts. They are skipped, except `-map`
in `area`.

### Statements of `agentRule`

| Statement | Meaning |
| --- | --- |
| `condition resource=<R>` | required: the agent resource it follows |
| `repeatAfter <n>` | it emits on every `n`th place of the route, counting the start as the first. Default 1 |
| `area <M> <amount> [<radius>]` | adds `amount` times the load to the map |
| `area -map=<M> <sub> <amount> [<radius>]` | the same on the map `<M>.<sub>` (Extended GlassBox) |
| anything else | read and not simulated (a warning) |

## 7. Script: meta-descriptors

```text
meta <name>
    at <time>
    when global <R> <cmp> <n> [account <a>]
    when metric <M> <cmp> <n>
    requires <meta> ...
    <change>
    ...
end
```

The structures as declared are the *base*. The structures in force are the base with the
changes of the active meta-descriptors applied, in the order they became active; they are
worked out again from the base whenever one is switched, so switching one off gives back
exactly what was there.

**Becoming active.** A meta-descriptor with `at`, `when` or `requires` is automatic: it becomes
active by itself, once, at the first tick where its time has come, every `requires` is active
and every `when` holds. `when global` reads account 0 unless told; `when metric` reads the
metric's count of the tick before. One with none of the three is switched by `meta` and
`unmeta` events only. An event that switches a meta-descriptor by hand, on or off, stops it
switching by itself for the rest of the run. Automatic switching never switches off.

**Changes.**

| Line | Changes |
| --- | --- |
| `network <id> speed <op>` | the speed of a network (kept at 0 or more) |
| `agent <R> reach <op>` | the reach of an agent (0 or more) |
| `agent <R> speed <op>` | its speed (0 or more) |
| `agent <R> via <network> ...` | the networks it may use; none: all |
| `agent <R> private on\|off`, `timed on\|off`, `nearest on\|off` | how it delivers |
| `map <M> decay\|diffuse\|min\|max <op>` | a setting of a map |
| `rule <name> rate <op>` | how often the rule runs (rounded, at least 1) |
| `rule <name> inputs <op>` | everything it takes: resources and maps |
| `rule <name> outputs <op>` | everything it gives |
| `rule <name> in <R or M> <op>` | what it takes of one resource or map |
| `rule <name> out <R or M> <op>` | what it gives of one |
| `rule <name> on`, `rule <name> off` | whether it runs |

`rule <name>` means every unit rule and map rule of that name; there must be one, and for
`in`/`out` one of them must have that flow. Networks, agents, maps, metrics and other
meta-descriptors named in a block must exist. Two `meta` of the same name is an error, and one
cannot require itself.

## 8. The tick

Before each tick, the events whose time has come are applied, then the automatic
meta-descriptors that are ready are switched on (one may make another ready). Then:

1. **Metrics and the counts of deliveries are set to 0.**
2. **Unit rules**, unit by unit in the order units were made, each unit's rules in the order
   of the script. A rule of rate *n* runs for unit number *i* when `(tick + i) mod n = 0`, so
   units do not all fire on the same tick.
3. **Agents** (next section).
4. **Map rules**, rule by rule, on every living place. Rule number *k* of rate *n* runs on
   place number *p* when `(tick + p + k) mod n = 0`.
5. **Diffusion, then decay**, map by map. A place with neighbours loses `value × diffuse`,
   shared evenly among them (all of them work from the values before the step). Then every
   value is multiplied by `1 − decay` and kept between `min` and `max`.
6. The tick number goes up by one.

**Running a rule** at a place, for an account and perhaps a unit:

1. If a test fails, the rule does nothing and its share is 0.
2. The share *f* is the least, over the inputs, of `held / needed`, at most 1. With *f* = 0 it
   does nothing.
3. Every input is taken, times *f*.
4. Every output is given, times *f* times the place's output factor. An agent output goes to
   the unit's outbox, to be sent in step 3 of this same tick.
5. Maps are taken from (times *f*, never below the map's minimum) and added to (times *f*
   times the factor).
6. Metrics are added, times *f* times the factor.

A unit's satisfaction after a tick in which some of its rules ran is
`0.8 × before + 0.2 × mean share of those rules`.

Nothing is random; nothing iterates in hash order.

## 9. Agents

For each agent resource, in the order resources were declared:

1. **Arrivals.** Loads on their way whose tick has come are put in their unit's stock (or
   counted as undelivered if the unit died).
2. **Demand.** A living unit asks for `2 × what its active rules take of the resource per run
   − what it holds − what is on its way to it`, if that is more than 0.
3. **Search.** Each sender (a unit with something in its outbox), in the order units were
   made, looks for the units that ask, the quickest trip first. Crossing an edge takes
   `length / (network speed × agent speed)` ticks; edges of networks outside `via`, one-way
   edges against their direction, and networks of speed 0 cannot be used. A trip longer than
   the reach is not made. A unit does not send to itself, nor, for a `private` resource, to
   another account. Of two places as far, the one found first comes first.
4. **Delivery**, in one of two ways.
   * *Default (GlassBox's way).* The sender gives to each unit it finds what that unit still
     asks for, until it has nothing left. When there is more than enough, the first sender
     serves everyone in its reach.
   * *`nearest`.* Every sender in reach of a unit is an offer to it. When all senders have
     looked, the offers are taken up in order of `(cost + time of the trip) / appeal`, least
     first, and between equal ones the sender made first. `cost` and `appeal` are the sender's
     standing (`offer` events: 0 and 1 if never set). A sender of appeal 0 sends nothing. The
     trip is bounded by the agent's reach and by the sender's own reach, whichever is less.
5. **On the way.** A load of a `timed` agent whose trip takes *t* ticks is in the unit's stock
   `floor(t)` ticks later (a trip under one tick: at once). It is not lost if its road is cut
   after it left. The time is that of the speeds in force when it left.
6. **Traces.** For each load, every agent rule of the resource adds its `area` amounts, times
   the load, on the places of the route.
7. What a sender could not give is counted as undelivered and is gone: an outbox does not
   carry over.

With every edge of length 1, every speed 1, and no `timed` or `nearest` agent, a tick gives
the same state as `glassbox::step`, bit for bit.

## 10. Output

    glassbox-run [--steps n] [--every n] [--final] [--summary] [--out file] [--csv dir] [--check] <scenario>

| Option | Effect |
| --- | --- |
| `--steps <n>` | run `n` ticks instead of the scenario's `steps` |
| `--every <n>` | write every `n`th tick only (the last always) |
| `--final` | write the last tick only |
| `--summary` | a short text summary instead of JSON lines |
| `--out <file>` | write to a file instead of the standard output |
| `--csv <dir>` | write CSV tables; no JSON lines unless `--out` is given too |
| `--check` | read the scenario, try its events, run nothing |

### JSON lines

One JSON object per line. Numbers are written in the shortest form that reads back as the same
double; an infinite value is the string `"inf"` or `"-inf"`.

`{"type":"header", ...}` comes first, and again whenever a place has been added:

| Field | Value |
| --- | --- |
| `runner` | `glassbox-run <version>` |
| `places`, `networks`, `maps`, `resources`, `metrics`, `unitdefs`, `metas` | the names, in index order: every index in a tick record points into these |
| `warnings` | what the scripts said they do not simulate |

`{"type":"tick", ...}` is the state after a tick:

| Field | Value |
| --- | --- |
| `tick` | how many ticks have run |
| `events` | the lines of the events applied since the record before, and `meta <name>` for a meta-descriptor that switched on by itself |
| `metas` | the names of the active meta-descriptors, in the order they became active |
| `speeds` | the speed of each network in force |
| `edges` | `[from, to, network, length, oneway]` each |
| `alive` | for each place, whether it has not been removed |
| `maps` | `maps[map][place]` |
| `accounts` | `accounts[account][resource]`; 0 for resources that are not global |
| `units` | each `{def, place, account, alive, stock[resource], satisfaction}` |
| `metrics` | this tick's count of each metric |
| `delivered`, `undelivered`, `in_transit` | by resource: delivered this tick, lost this tick, on its way now |

### CSV tables

Fields are quoted when they hold a comma, a quote or a line break. A value that is not finite
is an empty field.

| File | Rows | Columns |
| --- | --- | --- |
| `ticks.csv` | one per tick | `tick, places, edges, units, metas`, then `metric_<M>`, then `delivered_<R>, undelivered_<R>, in_transit_<R>` per agent resource, `speed_<N>` per network, `sum_<M>` per map |
| `events.csv` | one per event applied | `tick, event` |
| `flows.csv` | one per unit that sent to another, per tick | `tick, resource, from_unit, from, from_place, to_unit, to, to_place, amount, time, length, hops` |
| `od.csv` | one per pair of units, at the end | `resource, from_unit, from, from_place, to_unit, to, to_place, amount, ticks, first_tick, last_tick, mean_time, mean_length, mean_hops` (means weighted by amount) |
| `places.csv` | every `--every` ticks and at the end: one per place with a unit or a non-zero map | `tick, place, units`, then one column per map |
| `units.csv` | same | `tick, unit, name, def, place, account, satisfaction, offer_cost, offer_appeal, offer_reach`, then one column per local and agent resource |
| `accounts.csv` | same | `tick, account`, then one column per global resource |

In `flows.csv` and `od.csv`, `from_unit` and `to_unit` are unit numbers, `from` and `to` their
names (empty if none). A load is counted when it leaves, also for timed agents; `time` is in
ticks, `length` in the scenario's unit of length, `hops` the edges crossed.

## 11. Quirks and what is not defined

These are what the code does today. Each is a decision still to take.

1. **No version line.** A file does not say which format it is written in.
2. **`place <name> ...` at time 0 is a declaration**, and the rest of the line is dropped
   without a warning: `place town Soil 4` does not set Soil. Use `node town Soil 4`.
3. **Replacing an edge resets its direction.** `edge a b length 2` on a one-way edge makes it
   two-way again; the length is kept when not given, `oneway` is not.
4. **Comments differ.** `//` is a comment in a script and part of a word before `---`.
5. **Unit numbers and names share a space.** A unit named `7` hides unit number 7.
6. **A resource's reach is rounded** to a whole number for the crate's own tick
   (`glassbox::step`); the runner uses it as written.
7. **`rules` and `include` paths** are relative to the first scenario's directory, not to the
   file that names them.
8. **Unknown trailing words are refused in most lines but not all**: `places 3 extra`,
   `steps 5 extra` and `accounts 2 extra` are read without complaint.
9. **Standing is per unit, not per resource.** A unit that sends two `nearest` resources has
   one cost, one appeal and one reach for both.
10. **`when` cannot test a map or a unit**, only a global resource or a metric.
11. **An outbox does not carry over**: what a `nearest` sender cannot place in a tick is lost,
    so a producer cannot build up a stock to sell later.
12. **No names for accounts**, and no way to make an account during a run.
13. **Staggering** (`(tick + index) mod rate`) is fixed; a rule cannot ask to run on the same
    tick for all its units.

## 12. Grammar

```ebnf
scenario    = { line } [ "---" script ] ;
line        = declaration | [ "at" number ] event ;

declaration = "places" count | "place" name | "accounts" count | "steps" count
            | "network" id [ "speed" number ]
            | "unitdef" id { word }
            | "mapdef" id { ( "decay" | "diffuse" | "min" | "max" ) number }
            | "resource" id ( "local" | "global" | "agent" { setting } )
            | "agent" id { setting }
            | ( "include" | "rules" ) path ;
setting     = "reach" number | "speed" number | "via" id { id }
            | "timed" | "nearest" | "private" ;

event       = ( "node" | "place" ) name { "factor" op | id op }
            | "map" id name op
            | "factor" name op
            | "edge" name name { "network" id | "length" number | "oneway" }
            | "cut" name name [ "network" id ]
            | "remove" ( "node" | "place" ) name
            | "remove" "unit" unit
            | "unit" id name [ count ] [ "as" name ]
            | "account" count id op
            | "stock" unit id op
            | "offer" unit { ( "cost" | "appeal" | "reach" ) op }
            | ( "meta" | "unmeta" ) id ;

script      = { block } ;
block       = ( "unitRule" | "rule" ) id { unitstmt } "end"
            | "mapRule" id { mapstmt } "end"
            | "agentRule" id { agentstmt } "end"
            | "zoneRule" id { anything } "end"
            | "meta" id { metastmt } "end" ;

unitstmt    = "appliesTo" id { id } | flow | mapstmt ;
flow        = [ "local" | "global" | "agent" ] id ( "in" | "out" ) number ;
mapstmt     = "rate" number
            | [ "test" ] "map" id cmp number
            | [ "test" ] "global" id cmp number            (* unit rules only *)
            | "map" id ( "in" | "out" ) number [ "radius" number ]
            | "log" { option } id [ number ]
            | ( "options" | "successEvent" | "onFail" ) { word } ;
agentstmt   = "condition" "resource=" id
            | "repeatAfter" number
            | "area" [ "-map=" id ] id number [ number ] ;

metastmt    = "at" number
            | "when" "global" id cmp number [ "account" count ]
            | "when" "metric" id cmp number
            | "requires" id { id }
            | "network" id "speed" op
            | "agent" id ( ( "reach" | "speed" ) op | "via" { id }
                         | ( "private" | "timed" | "nearest" ) ( "on" | "off" ) )
            | "map" id ( "decay" | "diffuse" | "min" | "max" ) op
            | "rule" id ( ( "rate" | "inputs" | "outputs" ) op
                        | ( "in" | "out" ) id op | "on" | "off" ) ;

cmp         = "atLeast" | "atMost" | "greater" | "less" | "is" ;
op          = [ "=" | "+=" | "-=" | "*=" | "/=" ] number ;     (* one word, no space *)
unit        = name | count ;
```
