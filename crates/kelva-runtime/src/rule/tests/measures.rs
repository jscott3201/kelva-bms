//! How long a rule takes to start fresh on its scan thread. It checks nothing.
//!
//! `cargo test --release -p kelva-runtime -- --ignored --nocapture --test-threads=1 measures`

use std::hint::black_box;
use std::time::Instant;

use super::*;

/// The rules that a new site is offered first: the fault detection note, "The first set".
const FIRST_SET: [&str; 8] = [
    "AHU-0002", "AHU-0003", "AHU-0016", "AHU-0025", "AHU-0028", "AHU-0030", "AHU-0039", "VAV-0003",
];

/// The program of a rule of the library, with whatever outputs it has, and how many blocks are in it.
pub(super) fn program(id: &str) -> (Program, Period, usize) {
    let bundle = open_control_library::bundle(id).unwrap();
    let mut engine = Engine::new();
    let (report, loaded) = engine.load_cxf(bundle.graph()).unwrap();
    let prefix = format!("{}.", report.model_id.as_str());
    let outputs = engine.frame_slots().unwrap().outputs().to_vec();
    let outputs: Vec<_> = outputs
        .iter()
        .map(|path| path.strip_prefix(&prefix).unwrap_or(path))
        .collect();
    let key = ProgramKey::of(bundle.graph());
    let program = Program::of(engine, key, &prefix, &outputs).unwrap();
    let period = period_of(bundle.vectors()).unwrap();
    (program, period, loaded.model.blocks.len())
}

/// What the frame after a gap does more than another: it makes an engine from the seed, compares its outputs with the
/// program's, and drops the old one. The bound is 1 ms (the runtime host note, "Building instances").
#[test]
#[ignore = "it measures and checks nothing"]
fn how_long_a_fresh_start_takes_on_the_scan_thread() {
    const TIMES: usize = 20_000;
    for id in FIRST_SET {
        let (program, period, blocks) = program(id);
        let mut engine = program.make().unwrap_or_else(|why| panic!("{why}"));
        let mut times: Vec<_> = (0..TIMES)
            .map(|_| {
                let began = Instant::now();
                let fresh = program.make().unwrap_or_else(|why| panic!("{why}"));
                drop(black_box(std::mem::replace(&mut engine, fresh)));
                began.elapsed()
            })
            .collect();
        times.sort_unstable();
        println!(
            "{id}: {blocks} blocks, {} s, {} inputs, {} outputs: 50 % {:?}, 99 % {:?}, longest {:?}",
            period.seconds(),
            program.inputs.len(),
            program.outputs.len(),
            times[TIMES / 2],
            times[TIMES * 99 / 100],
            times[TIMES - 1],
        );
    }
}
