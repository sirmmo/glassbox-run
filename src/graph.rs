//! The graph of places at one moment: what the event stream has built so far.
//!
//! Following Temporal Graph Networks (Rossi et al., 2020), the graph is not stored as a series
//! of snapshots but as the result of timed events: node-wise events create a place or change
//! its features, interaction events add an edge between two places (several edges per pair are
//! allowed, one per network), and deletion events remove them. This type is the snapshot
//! `G(t)`, kept up to date as the events are applied.

/// An edge of a network between two places.
#[derive(Clone, Debug, PartialEq)]
pub struct Edge {
    pub a: usize,
    pub b: usize,
    /// Index into the networks of the run (roads, rails, rivers).
    pub network: usize,
    /// Distance: an agent crosses it in `length / speed` ticks.
    pub length: f64,
    /// Only from `a` to `b`.
    pub oneway: bool,
}

#[derive(Clone, Debug, Default)]
pub struct Graph {
    pub names: Vec<String>,
    /// False for a place that a deletion event removed. Its index is never used again.
    pub alive: Vec<bool>,
    /// In the order the events added them.
    pub edges: Vec<Edge>,
    hops: Vec<Vec<usize>>,
    out: Vec<Vec<usize>>,
}

impl Graph {
    pub fn len(&self) -> usize {
        self.names.len()
    }

    pub fn is_empty(&self) -> bool {
        self.names.is_empty()
    }

    /// The living place with this name.
    pub fn place(&self, name: &str) -> Option<usize> {
        (0..self.len()).find(|&i| self.alive[i] && self.names[i] == name)
    }

    pub fn add_place(&mut self, name: &str) -> usize {
        self.names.push(name.to_string());
        self.alive.push(true);
        self.hops.push(Vec::new());
        self.out.push(Vec::new());
        self.len() - 1
    }

    /// The edge of `network` between the two places, in either direction.
    pub fn edge(&self, a: usize, b: usize, network: usize) -> Option<usize> {
        self.edges.iter().position(|e| {
            e.network == network && ((e.a == a && e.b == b) || (e.a == b && e.b == a))
        })
    }

    /// Adds the edge, or changes the one of the same network between the same places. Returns
    /// true when it is new.
    pub fn set_edge(&mut self, edge: Edge) -> bool {
        let new = match self.edge(edge.a, edge.b, edge.network) {
            Some(i) => {
                self.edges[i] = edge;
                false
            }
            None => {
                self.edges.push(edge);
                true
            }
        };
        self.rebuild();
        new
    }

    /// Removes the edges between two places, of one network or of all. Returns how many.
    pub fn cut(&mut self, a: usize, b: usize, network: Option<usize>) -> usize {
        let before = self.edges.len();
        self.edges.retain(|e| {
            let between = (e.a == a && e.b == b) || (e.a == b && e.b == a);
            !(between && network.map_or(true, |n| n == e.network))
        });
        self.rebuild();
        before - self.edges.len()
    }

    /// Removes a place and its edges.
    pub fn remove_place(&mut self, place: usize) {
        self.alive[place] = false;
        self.edges.retain(|e| e.a != place && e.b != place);
        self.rebuild();
    }

    /// Each place's neighbours over any network, in the order the edges were added. This is
    /// the graph GlassBox's maps spread on.
    pub fn hops(&self) -> &[Vec<usize>] {
        &self.hops
    }

    /// The edges an agent can leave `place` by, in the order they were added.
    pub fn out(&self, place: usize) -> &[usize] {
        &self.out[place]
    }

    fn rebuild(&mut self) {
        for v in self.hops.iter_mut().chain(self.out.iter_mut()) {
            v.clear();
        }
        for (i, e) in self.edges.iter().enumerate() {
            self.out[e.a].push(i);
            if !e.oneway {
                self.out[e.b].push(i);
            }
            if !self.hops[e.a].contains(&e.b) {
                self.hops[e.a].push(e.b);
            }
            if !self.hops[e.b].contains(&e.a) {
                self.hops[e.b].push(e.a);
            }
        }
    }
}
