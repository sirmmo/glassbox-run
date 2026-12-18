//! The graph changes by events, the structures by meta-descriptors, and agents take time.

use glassbox_run::Sim;

/// A farm at one end of a line of places and a mill at the other, with the header given.
fn sim(head: &str, script: &str) -> Sim {
    let rules = "unitRule farm\n agent Flour out 1\nend\nunitRule mill\n agent Flour in 1\n log Milled\nend\n";
    let text = format!("unitdef farm Farm\nunitdef mill Mill\n{head}\n---\n{rules}{script}");
    Sim::parse("t.scn", &text).unwrap()
}

/// What was delivered in each of the next `n` ticks.
fn delivered(s: &mut Sim, n: usize) -> Vec<f64> {
    let flour = s.params.rules.resource("Flour").unwrap();
    (0..n)
        .map(|_| {
            s.step().unwrap();
            s.state.delivered[flour]
        })
        .collect()
}

#[test]
fn edges_come_and_go_with_the_event_stream() {
    let mut s = sim(
        "places 3\nunit farm 0\nunit mill 2\nedge 0 1\nat 2 edge 1 2\nat 4 cut 0 1",
        "",
    );
    // The mill takes twice its need at first, then what it mills.
    assert_eq!(delivered(&mut s, 6), vec![0.0, 0.0, 1.0, 1.0, 0.0, 0.0]);
    assert_eq!(s.graph.edges.len(), 1);
}

#[test]
fn a_node_event_makes_a_place_then_changes_it() {
    let mut s = sim(
        "places 1\nunit farm 0\nat 1 node mills factor 2\nat 1 edge 0 mills\nat 1 unit mill mills 0 as m\nat 3 node mills factor 0.5\nat 4 remove node mills",
        "",
    );
    let milled = |s: &Sim| s.state.metrics[0];
    assert_eq!(s.graph.len(), 1);
    s.step().unwrap();
    s.step().unwrap(); // the mill is there and gets flour
    assert_eq!(s.graph.place("mills"), Some(1));
    s.step().unwrap();
    assert_eq!(milled(&s), 2.0); // factor 2
    s.step().unwrap();
    assert_eq!(milled(&s), 0.5);
    s.step().unwrap();
    assert_eq!(s.graph.place("mills"), None);
    assert!(!s.state.units[1].alive);
    assert!(s.graph.edges.is_empty());
    assert_eq!(milled(&s), 0.0);
}

#[test]
fn a_technology_changes_the_speed_of_agents_on_a_network() {
    // Three ticks of rail at speed 1 is half the way; with the engines of time 2, all of it.
    let mut s = sim(
        "places 2\nresource Flour agent reach 3\nedge 0 1 network rail length 6\nunit farm 0\nunit mill 1\nat 2 meta engines\nat 4 unmeta engines",
        "meta engines\n network rail speed *=2\nend\n",
    );
    assert_eq!(delivered(&mut s, 6), vec![0.0, 0.0, 1.0, 1.0, 0.0, 0.0]);
    // The base structures were never touched.
    assert_eq!(s.base.networks[1].speed, 1.0);
    assert_eq!(s.params.networks[1].speed, 1.0);
    assert!(!s.is_active("engines"));
}

#[test]
fn agents_take_the_quickest_way_not_the_shortest() {
    // The mill by road is 2 away, the one by rail 3 away but 1.5 ticks at speed 2.
    let mut s = sim(
        "places 3\nnetwork rail speed 2\nedge 0 1 network road length 2\nedge 0 2 network rail length 3\nunit farm 0\nunit mill 1\nunit mill 2",
        "",
    );
    s.step().unwrap();
    let flour = s.params.rules.resource("Flour").unwrap();
    assert_eq!(s.state.units[2].stock[flour], 1.0);
    assert_eq!(s.state.units[1].stock[flour], 0.0);
}

#[test]
fn timed_agents_arrive_after_the_trip() {
    let mut s = sim(
        "places 2\nresource Flour agent reach 6 timed\nedge 0 1 length 2\nunit farm 0\nunit mill 1",
        "",
    );
    let flour = s.params.rules.resource("Flour").unwrap();
    s.step().unwrap();
    assert_eq!(s.in_transit()[flour], 1.0);
    assert_eq!(s.state.delivered[flour], 0.0);
    s.step().unwrap();
    // The mill wants 2 in all: one more leaves, and no more than that.
    assert_eq!(s.in_transit()[flour], 2.0);
    s.step().unwrap();
    assert_eq!(s.state.delivered[flour], 1.0);
    assert_eq!(s.state.units[1].stock[flour], 1.0);
    assert_eq!(s.in_transit()[flour], 1.0);
}

#[test]
fn networks_can_be_closed_to_an_agent_and_edges_be_one_way() {
    let mut s = sim(
        "places 2\nresource Flour agent via road\nedge 0 1 network river\nunit farm 0\nunit mill 1\nat 1 edge 1 0 network road oneway\nat 2 edge 0 1 network road oneway",
        "",
    );
    assert_eq!(delivered(&mut s, 3), vec![0.0, 0.0, 1.0]);
}

#[test]
fn a_meta_descriptor_starts_by_itself_when_its_conditions_hold() {
    let mut s = sim(
        "places 2\nedge 0 1\nunit farm 0\nunit mill 1",
        "meta mechanised\n when metric Milled atLeast 1\n rule farm out Flour *=3\n rule mill inputs *=3\nend\nmeta night\n requires mechanised\n at 5\n rule mill off\nend\n",
    );
    let mut log = Vec::new();
    for _ in 0..7 {
        let tick = s.tick();
        for e in s.step().unwrap() {
            if e.starts_with("meta") {
                log.push((tick, e));
            }
        }
    }
    assert_eq!(
        log,
        vec![
            (2, "meta mechanised".to_string()),
            (5, "meta night".to_string())
        ]
    );
    assert_eq!(s.params.rules.unit_rules[0].body.outputs[0].amount, 3.0);
    assert_eq!(s.state.metrics[0], 0.0); // the mill is off
}

#[test]
fn events_change_numbers_in_place() {
    let mut s = Sim::parse(
        "t.scn",
        "places 1\nunitdef bank Bank\nunit bank 0 0 as b\naccount 0 Cash 10\nat 1 account 0 Cash +=5\nat 2 account 0 Cash *=2\n---\nunitRule bank\n global Cash in 1\nend\n",
    )
    .unwrap();
    let cash = s.params.rules.resource("Cash").unwrap();
    s.step().unwrap();
    assert_eq!(s.state.accounts[0][cash], 9.0);
    s.step().unwrap();
    assert_eq!(s.state.accounts[0][cash], 13.0);
    s.step().unwrap();
    assert_eq!(s.state.accounts[0][cash], 25.0);
}

#[test]
fn a_mistake_in_a_late_event_is_found_before_the_run() {
    let e = Sim::parse("t.scn", "places 2\nat 900 edge 0 nowhere\n").unwrap_err();
    assert_eq!((e.line, e.message.contains("nowhere")), (2, true));
    let e = Sim::parse("t.scn", "places 2\nat 3 cut 0 1\n").unwrap_err();
    assert!(e.message.contains("no edge"), "{e}");
    let e = Sim::parse(
        "t.scn",
        "places 1\n---\nmeta x\n network canal speed 2\nend\n",
    )
    .unwrap_err();
    assert_eq!(e.line, 4);
}

#[test]
fn the_example_runs_the_same_twice() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/examples/valley.scn");
    let run = || {
        let mut s = Sim::load(path).unwrap();
        let mut out = String::new();
        for _ in 0..s.steps {
            let events = s.step().unwrap();
            out.push_str(&glassbox_run::output::tick(&s, &events));
        }
        (out, s)
    };
    let (a, s) = run();
    assert_eq!(a, run().0);
    assert!(s.is_active("expressTrains") && s.is_active("tarmac"));
    assert_eq!(s.graph.place("hillside"), Some(4));
}

#[test]
fn csv_tables_have_a_row_per_tick_and_quote_fields() {
    let dir = std::env::temp_dir().join(format!("glassbox-run-csv-{}", std::process::id()));
    let dir_s = dir.to_str().unwrap();
    let mut sim = glassbox_run::Sim::load("examples/valley.scn").unwrap();
    let mut t = glassbox_run::csv::Tables::create(dir_s, &sim).unwrap();
    let steps = sim.steps;
    for _ in 0..steps {
        let events = sim.step().unwrap();
        t.tick(&sim, &events).unwrap();
    }
    t.snapshot(&sim).unwrap();
    t.finish(&sim).unwrap();
    let read = |f: &str| std::fs::read_to_string(dir.join(f)).unwrap();
    let ticks = read("ticks.csv");
    assert_eq!(ticks.lines().count() as u64, steps + 1);
    let cols = ticks.lines().next().unwrap().split(',').count();
    assert!(ticks.lines().all(|l| l.split(',').count() == cols));
    assert!(read("events.csv").lines().count() > 1);
    assert!(read("places.csv").lines().count() > 1);
    assert!(read("units.csv").lines().count() > 1);
    // The matrix holds everything that was sent: its amounts add up to the flows'.
    let total = |f: &str, col: usize| -> f64 {
        read(f)
            .lines()
            .skip(1)
            .map(|l| l.split(',').nth(col).unwrap().parse::<f64>().unwrap())
            .sum()
    };
    assert!(total("od.csv", 7) > 0.0);
    assert!((total("od.csv", 7) - total("flows.csv", 8)).abs() < 1e-6);
    assert_eq!(glassbox_run::csv::field("a,\"b\""), "\"a,\"\"b\"\"\"");
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn nearest_agents_serve_each_unit_from_the_closest_sender() {
    // Two mills and two bakeries on a line: far - millA - bakeA - bakeB - millB. In GlassBox's
    // order millA, declared first, feeds both bakeries; with `nearest` each takes from its own side.
    let scn = |opt: &str| {
        format!(
            "place a\nplace b\nplace c\nplace d\nunitdef mill Mill\nunitdef bakery Bakery\n\
             agent Flour reach 5 {opt}\n\
             edge a b\nedge b c\nedge c d\n\
             unit mill a 0 as millA\nunit mill d 0 as millB\n\
             unit bakery b 0 as bakeA\nunit bakery c 0 as bakeB\n\
             steps 3\n---\n\
             unitRule mill\n    agent Flour out 10\nend\n\
             unitRule bakery\n    agent Flour in 1\nend\n"
        )
    };
    let senders = |text: String| {
        let mut sim = glassbox_run::Sim::parse("t.scn", &text).unwrap();
        let mut seen = std::collections::BTreeSet::new();
        for _ in 0..3 {
            sim.step().unwrap();
            for f in &sim.flows {
                seen.insert((f.from, f.to));
            }
        }
        seen
    };
    let plain = senders(scn(""));
    let near = senders(scn("nearest"));
    assert!(
        plain.contains(&(0, 3)),
        "in order, the first mill reaches the far bakery"
    );
    assert_eq!(near.into_iter().collect::<Vec<_>>(), vec![(0, 2), (1, 3)]);
}

#[test]
fn nearest_agents_weigh_the_cost_and_the_appeal_of_a_sender() {
    // near - bakery - - - far: the bakery takes from the near mill, until the far one is wanted
    // four times as much (3 ticks of travel against 1), or the near one costs more at the door.
    let run = |events: &str| {
        let text = format!(
            "place a\nplace b\nplace c\nunitdef mill Mill\nunitdef bakery Bakery\n\
             agent Flour reach 5 nearest\n\
             edge a b\nedge b c length 3\n\
             unit mill a 0 as near\nunit mill c 0 as far\nunit bakery b 0 as bake\n\
             {events}steps 4\n---\n\
             unitRule mill\n    agent Flour out 10\nend\n\
             unitRule bakery\n    agent Flour in 1\nend\n"
        );
        let mut sim = glassbox_run::Sim::parse("t.scn", &text).unwrap();
        let mut from = Vec::new();
        for _ in 0..4 {
            sim.step().unwrap();
            from.extend(sim.flows.iter().map(|f| f.from));
        }
        from.dedup();
        from
    };
    assert_eq!(run(""), vec![0]);
    assert_eq!(run("offer far appeal 2\n"), vec![0]);
    assert_eq!(run("offer far appeal 4\n"), vec![1]);
    assert_eq!(run("offer near cost 2.5\n"), vec![1]);
    assert_eq!(run("at 2 offer near appeal 0\n"), vec![0, 1]);
    // A sender's own reach bounds its trips: the far mill, wanted or not, stops short.
    assert_eq!(run("offer far appeal 4 reach 2\n"), vec![0]);
    assert_eq!(run("offer far appeal 4 reach 3\n"), vec![1]);
    assert_eq!(run("offer near appeal 0\noffer far reach 2\n"), Vec::<usize>::new());
    assert!(glassbox_run::Sim::parse("t.scn", "place a\noffer nobody appeal 2\n").is_err());
}
