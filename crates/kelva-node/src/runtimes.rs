//! The two runtimes of the process: how many threads each has, and how they end together.
//!
//! The core parts have one to themselves, so that nothing a service does holds them up: `kelva_node::node` says what runs
//! where. The design is the supervision note, `docs/design/supervision-recovery.md` (AIO-537), "Bulkheads".

use std::io;
use std::thread;

use kelva_base::clock::Clock;
use kelva_node::node::{LAST_WORK, ServiceRuntime};
use tokio::runtime::{Builder, Runtime};

/// How many workers the core has. Its parts wait nearly all the time, and what may block is on other threads. With only
/// one, a task that blocks it would hold up every other.
const CORE_WORKERS: usize = 2;

/// The fewest that the services have.
const FEWEST_SERVICE_WORKERS: usize = 2;

/// How many threads of the services may block at the same time. However many requests an API has, it needs two at most: the
/// questions to the store for events take turns, and so do those for claims that are over. One that hangs at the disk keeps
/// its thread, also when its API has ended, and the next API needs two of its own. So this has room for several of them.
/// It is a bound for a defect, such as a question that takes no turn: Tokio alone would give that 512 threads. Whoever
/// finds none waits for one until the time of the question is over.
const MOST_BLOCKING_SERVICE_THREADS: usize = 16;

/// The runtimes of a node.
pub struct Runtimes {
    /// Where the node's own task has to run.
    pub core: Runtime,
    services: Runtime,
}

impl Runtimes {
    /// Makes both for this machine.
    ///
    /// # Errors
    ///
    /// What the operating system says when it gives no thread.
    pub fn start() -> io::Result<Self> {
        Self::for_cores(thread::available_parallelism().map_or(1, usize::from))
    }

    fn for_cores(cores: usize) -> io::Result<Self> {
        let service_workers = cores
            .saturating_sub(CORE_WORKERS)
            .max(FEWEST_SERVICE_WORKERS);
        let core = Builder::new_multi_thread()
            .enable_all()
            .worker_threads(CORE_WORKERS)
            .thread_name("kelva-core")
            .build()?;
        let services = Builder::new_multi_thread()
            .enable_all()
            .worker_threads(service_workers)
            .max_blocking_threads(MOST_BLOCKING_SERVICE_THREADS)
            .thread_name("kelva-service")
            .build()?;
        Ok(Self { core, services })
    }

    /// The one of the services, for the node.
    pub fn services(&self) -> ServiceRuntime {
        ServiceRuntime::of(self.services.handle().clone())
    }

    /// Ends both within [`LAST_WORK`], that of the services first. One that hangs is left behind, and leaves the other one at
    /// least half of the time.
    pub fn shut_down(self, clock: &Clock) {
        let began = clock.now().monotonic();
        self.services.shutdown_timeout(LAST_WORK / 2);
        let took = clock.now().monotonic().checked_duration_since(began);
        let left = LAST_WORK.saturating_sub(took.unwrap_or_default());
        self.core.shutdown_timeout(left.max(LAST_WORK / 2));
    }
}

#[cfg(test)]
mod tests {
    use std::future::pending;
    use std::sync::mpsc::{Sender, channel};
    use std::thread;
    use std::time::{Duration, Instant};

    use super::*;

    const LONG: Duration = Duration::from_secs(30);

    /// Has a thread of `runtime` that may block do so, until what this gives is dropped. The other end hears when it begins.
    fn block(runtime: &Runtime, tell: &Sender<String>) -> Sender<()> {
        let (lets_go, held) = channel::<()>();
        let tell = tell.clone();
        runtime.spawn_blocking(move || {
            tell.send(thread::current().name().unwrap().to_owned())
                .unwrap();
            let _ = held.recv();
        });
        lets_go
    }

    #[test]
    fn the_core_has_two_workers_and_the_services_have_the_other_cores_but_two_at_least() {
        for (cores, of_the_services) in [(1, 2), (2, 2), (3, 2), (4, 2), (5, 3), (16, 14)] {
            let runtimes = Runtimes::for_cores(cores).unwrap();
            let workers = |runtime: &Runtime| runtime.metrics().num_workers();
            let both = (workers(&runtimes.core), workers(&runtimes.services));
            assert_eq!(both, (2, of_the_services), "{cores}");
        }
    }

    /// A disk that hangs keeps no more of them. Whoever looks at the threads of the process can tell which is which.
    #[test]
    fn sixteen_threads_of_the_services_may_block_and_each_thread_has_the_name_of_its_runtime() {
        let runtimes = Runtimes::for_cores(4).unwrap();
        let (tell, told) = channel();
        let mut blocked: Vec<_> = (0..17).map(|_| block(&runtimes.services, &tell)).collect();
        for _ in 0..16 {
            assert_eq!(told.recv_timeout(LONG).unwrap(), "kelva-service");
        }
        assert!(told.recv_timeout(Duration::from_millis(200)).is_err());
        blocked.remove(0);
        assert!(told.recv_timeout(LONG).is_ok());
        let _blocked = block(&runtimes.core, &tell);
        assert_eq!(told.recv_timeout(LONG).unwrap(), "kelva-core");
    }

    /// Takes a while to let go of what it has, and tells when it has done so.
    struct TidiesUp(Sender<()>);

    impl Drop for TidiesUp {
        fn drop(&mut self) {
            thread::sleep(LAST_WORK * 3 / 10);
            self.0.send(()).unwrap();
        }
    }

    /// The limit of the whole stop has this time in it once.
    #[test]
    fn both_runtimes_end_within_the_last_two_seconds_whichever_of_them_hangs() {
        for (core_hangs, services_hang) in
            [(false, false), (true, false), (false, true), (true, true)]
        {
            let runtimes = Runtimes::for_cores(4).unwrap();
            let (tell, told) = channel();
            let mut hang = Vec::new();
            for (hangs, runtime) in [
                (core_hangs, &runtimes.core),
                (services_hang, &runtimes.services),
            ] {
                if hangs {
                    hang.push(block(runtime, &tell));
                    told.recv_timeout(LONG).unwrap();
                }
            }
            // The core has work left. It is done whatever the services do, and takes longer than half of the time.
            let (done, is_done) = channel();
            let (began_work, begins) = channel();
            let (tidies_up, begins_too) = (TidiesUp(done.clone()), began_work.clone());
            runtimes.core.spawn_blocking(move || {
                began_work.send(()).unwrap();
                thread::sleep(LAST_WORK * 13 / 20);
                done.send(()).unwrap();
            });
            // This one hears of the end only when the turn of the core has come.
            runtimes.core.spawn(async move {
                let _tidies_up = tidies_up;
                begins_too.send(()).unwrap();
                pending::<()>().await;
            });
            for _ in 0..2 {
                begins.recv_timeout(LONG).unwrap();
            }
            let began = Instant::now();
            runtimes.shut_down(&Clock::system());
            let took = began.elapsed();
            assert!(took < LAST_WORK + LAST_WORK / 4, "{took:?}");
            assert_eq!(is_done.try_iter().count(), 2);
            // What does not hang is not waited for.
            let is_quick = !core_hangs && !services_hang;
            assert!(!is_quick || took < LAST_WORK, "{took:?}");
        }
    }
}
