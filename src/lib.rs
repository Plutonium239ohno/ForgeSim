//! Forge Sim: a falling-sand world with real heat.
//!
//! The world is a grid of 5 mm cells. A cell holds a material (with its
//! temperature) or is empty: then it holds the atmosphere's gas, which has
//! its own temperature, oxygen and soot, and flows (hot gas rises).
pub mod mat;
pub mod alloy;
pub mod rng;
pub mod world;
pub mod motion;
pub mod heat;
pub mod air;
pub mod airgpu;
pub mod airmg;
pub mod fire;
pub mod chem;
pub mod devices;
pub mod scenes;
pub mod save;
pub mod signals;
pub mod clip;
pub mod bodies;
