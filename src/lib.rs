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
pub mod liquid;
pub mod solution;
pub mod acid;
pub mod electro;
pub mod ore;
pub mod minerals;
pub mod reactions;
pub mod salts;
pub mod volatile;
pub mod gases;
pub mod airchem;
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
pub mod layers;

/// The worker threads: one per core, not per hardware thread (two threads
/// sharing a core only fight over its caches and memory here: 4% slower on
/// a Ryzen 7 5800H, and hotter). RAYON_NUM_THREADS still decides if set.
pub fn threads() {
    if std::env::var_os("RAYON_NUM_THREADS").is_some() {
        return;
    }
    let all = std::thread::available_parallelism().map_or(1, |n| n.get());
    let smt = std::fs::read_to_string("/sys/devices/system/cpu/smt/active").is_ok_and(|s| s.trim() == "1");
    let n = if smt && all >= 4 { all / 2 } else { all };
    let _ = rayon::ThreadPoolBuilder::new().num_threads(n).build_global();
}
