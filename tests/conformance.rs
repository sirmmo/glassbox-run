//! On a fixed graph of plain edges, a tick is `glassbox::step`, bit for bit. The scenarios are
//! those the JavaScript port of GlassBox is checked against.

use glassbox_run::Sim;

fn scenarios() -> Vec<String> {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/scenarios");
    let mut v: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().path().to_string_lossy().to_string())
        .filter(|p| p.ends_with(".scn"))
        .collect();
    v.sort();
    v
}

#[test]
fn a_tick_on_a_fixed_graph_is_glassbox_step() {
    let mut ran = 0;
    for path in scenarios() {
        if path.contains("errors") {
            assert!(Sim::load(&path).is_err(), "{path}");
            continue;
        }
        let mut sim = Sim::load(&path).unwrap();
        // The reference graph is read here, the way GlassBox's own conformance tool does.
        let text = std::fs::read_to_string(&path).unwrap();
        let mut graph = vec![Vec::new(); sim.graph.len()];
        for l in text.lines() {
            let w: Vec<&str> = l.split_whitespace().collect();
            if w.first() == Some(&"edge") {
                let (a, b): (usize, usize) = (w[1].parse().unwrap(), w[2].parse().unwrap());
                graph[a].push(b);
                graph[b].push(a);
            }
        }
        let rules = sim.params.rules.clone();
        let mut reference = sim.state.clone();
        assert!(sim.steps > 0);
        for _ in 0..sim.steps {
            glassbox::step(&rules, &graph, &mut reference);
            sim.step().unwrap();
            assert_eq!(sim.state, reference, "{path} at tick {}", reference.tick);
        }
        ran += 1;
    }
    assert!(ran >= 4, "the scenarios are missing");
}
