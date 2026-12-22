//! The graph changes by events, the structures by meta-descriptors, and agents take time.

use glassbox_run::{Scenario, Sim};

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

#[test]
fn a_scenario_names_its_format() {
    assert_eq!(Scenario::parse("t", "glassbox 0.2\nplaces 1\n").unwrap().format, Some((0, 2)));
    assert_eq!(Scenario::parse("t", "glassbox 0.1\n").unwrap().format, Some((0, 1)));
    assert_eq!(Scenario::parse("t", "places 1\n").unwrap().format, None);
    let e = Scenario::parse("t", "glassbox 9.0\n").unwrap_err();
    assert!(e.message.contains("reads up to 0.2"), "{e}");
    assert!(Scenario::parse("t", "glassbox two\n").is_err());
}

#[test]
fn an_edge_keeps_its_direction_unless_told() {
    let mut s = Sim::parse(
        "t",
        "places 2\nsteps 4\nedge 0 1 oneway\nat 1 edge 1 0 length 2\nat 2 edge 1 0 oneway\nat 3 edge 0 1 twoway\n",
    )
    .unwrap();
    s.step().unwrap();
    let e = s.graph.edges[0].clone();
    assert_eq!((e.a, e.b, e.oneway, e.length), (0, 1, true, 1.0));
    s.step().unwrap(); // a new length, written the other way round: still from 0 to 1
    let e = s.graph.edges[0].clone();
    assert_eq!((e.a, e.b, e.oneway, e.length), (0, 1, true, 2.0));
    s.step().unwrap(); // a direction given: the one written
    let e = s.graph.edges[0].clone();
    assert_eq!((e.a, e.b, e.oneway, e.length), (1, 0, true, 2.0));
    s.step().unwrap();
    assert!(!s.graph.edges[0].oneway);
    assert_eq!(s.graph.edges.len(), 1);
}

#[test]
fn comments_and_trailing_words() {
    // `//` is a comment before `---` too; words that mean nothing are ignored with a warning.
    let s = Sim::parse(
        "t",
        "places 2 extra // two\nsteps 3 more\nplace town Soil 4\nmapdef Soil max 9 colour red\nunitdef farm\nunit farm town 0 as f now\nedge 0 1 lenght 3\noffer f cost 1 wrong 2\n",
    )
    .unwrap();
    assert_eq!(s.graph.len(), 3);
    assert_eq!(s.steps, 3);
    let w = s.warnings.join("\n");
    for ignored in ["\"extra\"", "\"more\"", "\"Soil 4\"", "\"colour red\"", "\"now\"", "\"lenght 3\"", "\"wrong 2\""] {
        assert!(w.contains(ignored), "{ignored} in {w}");
    }
    assert_eq!(s.warnings.len(), 7);
    assert!(w.contains("t:3: ignored"), "{w}");
    assert_eq!(s.graph.edges[0].length, 1.0);
    // A known setting that cannot apply is still an error.
    assert!(Sim::parse("t", "resource Cash global reach 3\n").is_err());
}

#[test]
fn numbers_are_units_and_names_are_names() {
    let e = Sim::parse("t", "places 1\nunitdef farm\nunit farm 0 as 7\n").unwrap_err();
    assert!(e.message.contains("cannot be named 7"), "{e}");
    let s = Sim::parse(
        "t",
        "places 1\nunitdef farm\nunit farm 0 as a\nunit farm 0 as b\nstock 1 Wood 5\nstock a Wood 2\n---\nunitRule farm\n Wood in 0\nend\n",
    )
    .unwrap();
    let wood = s.params.rules.resource("Wood").unwrap();
    assert_eq!(s.state.units[0].stock[wood], 2.0);
    assert_eq!(s.state.units[1].stock[wood], 5.0);
}

#[test]
fn accounts_have_names_and_can_be_made_during_a_run() {
    let mut s = Sim::parse(
        "t",
        "places 1\nsteps 3\nunitdef bank\naccount crown\naccount crown Cash 4\nunit bank 0 crown as b\nat 2 account guild\nat 2 account guild Cash 10\nat 2 unit bank 0 guild\n---\nunitRule bank\n global Cash out 1\nend\nmeta rich\n when global Cash atLeast 11 account guild\n rule bank outputs *=2\nend\n",
    )
    .unwrap();
    let cash = s.params.rules.resource("Cash").unwrap();
    assert_eq!(s.account_names, ["0", "crown"]);
    s.step().unwrap();
    assert_eq!(s.state.accounts[1][cash], 5.0);
    assert!(!s.is_active("rich")); // its account is not there yet
    s.step().unwrap();
    s.step().unwrap();
    assert_eq!(s.account_names, ["0", "crown", "guild"]);
    assert_eq!(s.state.accounts[2][cash], 11.0);
    assert_eq!(s.state.units[1].account, 2);
    s.step().unwrap();
    assert!(s.is_active("rich"));
    assert!(Sim::parse("t", "account 7\n").is_err());
    assert!(Sim::parse("t", "account a\naccount a\n").is_err());
    assert!(Sim::parse("t", "places 1\nunitdef bank\nunit bank 0 nobody\n").is_err());
}

#[test]
fn a_sender_stores_what_it_could_not_give_up_to_a_limit() {
    let text = |store: &str| {
        format!(
            "places 2\nsteps 6\nagent Stone reach 5 {store}\nunitdef quarry\nunitdef site\nunit quarry 0\nat 3 edge 0 1\nat 3 unit site 1\n---\nunitRule quarry\n agent Stone out 2\nend\nunitRule site\n agent Stone in 50\nend\n"
        )
    };
    let stone = |s: &Sim| s.params.rules.resource("Stone").unwrap();
    // Without `store`, what nobody takes is lost every tick.
    let mut s = Sim::parse("t", &text("")).unwrap();
    for _ in 0..3 {
        s.step().unwrap();
        assert_eq!(s.state.undelivered[stone(&s)], 2.0);
        assert_eq!(s.stored()[stone(&s)], 0.0);
    }
    s.step().unwrap();
    assert_eq!(s.state.delivered[stone(&s)], 2.0);
    // With `store 5` it piles up to 5, the rest is lost, and the pile goes when there is a taker.
    let mut s = Sim::parse("t", &text("store 5")).unwrap();
    let r = stone(&s);
    let mut seen = Vec::new();
    for _ in 0..4 {
        s.step().unwrap();
        seen.push((s.stored()[r], s.state.undelivered[r], s.state.delivered[r]));
    }
    assert_eq!(seen, [(2.0, 0.0, 0.0), (4.0, 0.0, 0.0), (5.0, 1.0, 0.0), (0.0, 0.0, 7.0)]);
    // A meta-descriptor can change the limit.
    let mut s = Sim::parse("t", &format!("{}meta sheds\n at 1\n agent Stone store 3\nend\n", text("store 5"))).unwrap();
    s.step().unwrap();
    s.step().unwrap();
    assert_eq!(s.stored()[r], 3.0);
}

#[test]
fn a_rule_can_run_for_all_its_units_together() {
    let text = |rate: &str| {
        format!(
            "places 3\nsteps 4\nunitdef mill\nunit mill 0\nunit mill 1\nunit mill 2\n---\nunitRule mill\n {rate}\n Flour out 1\n log Runs\nend\nmapRule rain\n {rate}\n map Water out 1\nend\n"
        )
    };
    let runs = |text: String| -> Vec<f64> {
        let mut s = Sim::parse("t", &text).unwrap();
        (0..4).map(|_| { s.step().unwrap(); s.state.metrics[0] }).collect()
    };
    // Each unit has its own turn: one of the three runs every tick.
    assert_eq!(runs(text("rate 3")), [1.0, 1.0, 1.0, 1.0]);
    // Together: all three on ticks 0 and 3, none between.
    assert_eq!(runs(text("rate 3 together")), [3.0, 0.0, 0.0, 3.0]);
    let mut s = Sim::parse("t", &text("rate 3 together")).unwrap();
    s.step().unwrap();
    assert_eq!(s.state.maps[0], [1.0, 1.0, 1.0]);
    s.step().unwrap();
    assert_eq!(s.state.maps[0], [1.0, 1.0, 1.0]);
}

#[test]
fn a_reach_that_is_not_whole_counts_whole_steps_for_glassbox() {
    let s = Sim::parse("t", "agent Flour reach 2.7\n").unwrap();
    assert_eq!(s.params.rules.resources[0].reach, 2);
    assert_eq!(s.params.agents[0].reach, 2.7);
}
