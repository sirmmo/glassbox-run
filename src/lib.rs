//! A headless runner for GlassBox simulations on a graph that changes over time.
//!
//! [`glassbox`] gives the rule language and one tick on a fixed graph of places. This crate
//! runs a whole simulation without anybody at the controls:
//!
//! * the **graph** is a stream of timed events, as in Temporal Graph Networks (Rossi et al.,
//!   2020): node-wise events make a place or change its features, interaction events add an
//!   edge, deletion events remove them ([`scenario::Event`], [`graph::Graph`]);
//! * the **GlassBox structures** (rules, maps, resources) are stable, and change only through
//!   **meta-descriptors**: named sets of changes, such as a technology that doubles the speed
//!   of agents on a network ([`meta`]);
//! * **agents** travel networks at a speed: an edge has a length and a network, an agent
//!   resource has a reach in ticks, and can take the time of the trip to arrive ([`engine`]).
//!
//! The run is deterministic: the same scenario gives the same output bit for bit. On a fixed
//! graph of edges of length 1, a tick is `glassbox::step`.
//!
//! ```
//! let mut sim = glassbox_run::Sim::parse("demo.scn", "
//! places 2
//! unitdef farm Farm
//! unitdef mill Mill
//! unit farm 0
//! unit mill 1
//! at 2 edge 0 1
//! ---
//! unitRule farm
//!     agent Flour out 1
//! end
//! unitRule mill
//!     agent Flour in 1
//!     log Milled
//! end
//! ").unwrap();
//! let flour = sim.params.rules.resource("Flour").unwrap();
//! sim.step().unwrap();
//! assert_eq!(sim.state.delivered[flour], 0.0); // no way to the mill yet
//! sim.step().unwrap();
//! sim.step().unwrap();
//! assert_eq!(sim.state.delivered[flour], 1.0); // the edge of time 2 is there
//! ```

pub mod csv;
pub mod engine;
pub mod graph;
pub mod meta;
pub mod output;
pub mod scenario;
pub mod sim;

pub use glassbox::Error;
pub use scenario::Scenario;
pub use sim::Sim;
