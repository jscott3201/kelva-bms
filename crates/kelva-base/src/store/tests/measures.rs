//! How long changes wait, how long the log gets and how long a store takes to close. They check nothing.
//!
//! `cargo test --release -p kelva-base --all-features -- --ignored --nocapture --test-threads=1 measures`

use std::sync::atomic::AtomicBool;

use super::*;

/// The value below which so many of a hundred are.
fn percentile(times: &mut [Duration], of: usize) -> Duration {
    times.sort_unstable();
    times[(times.len() * of / 100).min(times.len() - 1)]
}

/// Inserts rows until the change has lasted for `chunk`.
fn work(writer: &mut Writer, chunk: Duration) {
    let changed = writer.change(|transaction| {
        let wait = Wait::of(chunk);
        while !wait.left().is_zero() {
            insert(
                transaction,
                "a row of a bulk job, about as long as one of a trend log",
            )?;
        }
        Ok::<_, StoreError>(())
    });
    changed.unwrap();
}

/// The measure of the note: three jobs of 20 ms chunks, and a small change behind them.
#[test]
#[ignore = "it measures and checks nothing"]
fn how_long_a_small_change_waits_behind_three_bulk_jobs() {
    for lane in [Lane::Command, Lane::Other] {
        let folder = Folder::new();
        let (store, _writer) = open(&folder);
        let is_over = AtomicBool::new(false);
        let mut waited = Vec::new();
        thread::scope(|scope| {
            for _ in 0..3 {
                let mut bulk = store.writer(&[NOTES]).unwrap();
                let is_over = &is_over;
                scope.spawn(move || {
                    while !is_over.load(Ordering::Relaxed) {
                        work(&mut bulk, Duration::from_millis(20));
                    }
                });
            }
            let mut small = store.writer_in(lane, BUSY_TIMEOUT, &[NOTES]).unwrap();
            for _ in 0..500 {
                thread::sleep(Duration::from_millis(20));
                let wait = Wait::of(PATIENCE);
                let stored = small.change(|transaction| {
                    waited.push(wait.passed());
                    insert(transaction, "small")
                });
                stored.unwrap();
            }
            is_over.store(true, Ordering::Relaxed);
        });
        println!(
            "{lane:?}: 50 % {:?}, 99 % {:?}, longest {:?}",
            percentile(&mut waited, 50),
            percentile(&mut waited, 99),
            percentile(&mut waited, 100),
        );
        println!("  {:?}", store.checkpoints());
    }
}

/// What each commit costs. Run it in turns on two commits of the repository to compare them.
#[test]
#[ignore = "it measures and checks nothing"]
fn how_long_a_small_change_takes() {
    let folder = Folder::new();
    let (_store, mut writer) = open(&folder);
    let mut took = Vec::new();
    for _ in 0..20_000 {
        let wait = Wait::of(PATIENCE);
        writer.change(|change| insert(change, "small")).unwrap();
        took.push(wait.passed());
    }
    let mean = took.iter().sum::<Duration>() / 20_000;
    let [half, most] = [50, 99].map(|of| percentile(&mut took, of));
    println!("mean {mean:?}, 50 % {half:?}, 99 % {most:?}");
}

/// Four writers for a while, each with a change of `rows` rows and then a pause.
fn grow(rows: usize, pause: Duration, lasts: Duration) {
    let folder = Folder::new();
    let (store, _writer) = open(&folder);
    let changes = AtomicU64::new(0);
    let longest = thread::scope(|scope| {
        for _ in 0..4 {
            let mut writer = store.writer(&[NOTES]).unwrap();
            let changes = &changes;
            scope.spawn(move || {
                let wait = Wait::of(lasts);
                while !wait.left().is_zero() {
                    let changed = writer.change(|transaction| {
                        (0..rows).try_for_each(|_| insert(transaction, "a row of a bulk job"))
                    });
                    changed.unwrap();
                    changes.fetch_add(1, Ordering::Relaxed);
                    if !pause.is_zero() {
                        thread::sleep(pause);
                    }
                }
            });
        }
        let wait = Wait::of(lasts);
        let mut longest = 0;
        while !wait.left().is_zero() {
            longest = longest.max(fs::metadata(folder.log()).unwrap().len());
            thread::sleep(Duration::from_millis(50));
        }
        longest
    });
    let told = store.checkpoints();
    let closes = Wait::of(PATIENCE);
    drop((store, _writer));
    println!(
        "{rows} rows, pause {pause:?}, {lasts:?}: {} changes, log up to {} MB ({} pages), longest checkpoint {:?}, closed in {:?}",
        changes.into_inner(),
        longest / 1_000_000,
        longest / 4_120,
        told.longest,
        closes.passed(),
    );
}

#[test]
#[ignore = "it measures and checks nothing"]
fn how_long_the_log_gets_under_steady_writing() {
    let (ms, s) = (Duration::from_millis, Duration::from_secs);
    grow(20, ms(1_000), s(60));
    grow(20, ms(50), s(60));
    grow(20, ms(0), s(5));
    grow(20, ms(0), s(60));
}

#[test]
#[ignore = "it measures and checks nothing"]
fn how_long_the_last_connection_takes_to_close() {
    for pages in [1_000, 10_000, 100_000] {
        let folder = Folder::new();
        let (store, mut writer) = open(&folder);
        // No checkpoint takes the log away before.
        assert!(store.0.checkpointer.end(PATIENCE));
        let long = "x".repeat(4_000);
        let mut count = 0;
        while count < pages {
            let changed =
                writer.change(|transaction| (0..500).try_for_each(|_| insert(transaction, &long)));
            changed.unwrap();
            count = fs::metadata(folder.log()).unwrap().len() / 4_120;
        }
        let closes = Wait::of(PATIENCE);
        drop((store, writer));
        println!("{count} pages in the log: closed in {:?}", closes.passed());
        assert!(!folder.log().exists());
    }
}
