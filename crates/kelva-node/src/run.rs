//! Runs the node in this process, until a signal or a part that fails ends it.

use std::io;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;
use std::process;
use std::thread;
use std::time::Duration;

use kelva_base::clock::Clock;
use kelva_base::meter::Source;
use kelva_drivers::bacnet;
use kelva_node::configuration::{AppliedDefault, Configuration};
use kelva_node::node::{
    ClaimsNotKnown, Exit, LAST_LINES, LAST_WORK, LastLine, Node, Outside, ServiceRuntime,
    StartFailed, Stopped, Timekeeping, Why, bind,
};
use tokio::runtime::{Builder, Runtime};
use tokio::signal::unix::{Signal, SignalKind, signal};
use tokio::sync::watch;
use tokio::time::{Instant, timeout_at};
use tracing::{error, info, warn};

use crate::boot::{Boot, OF_LINUX, boot};
use crate::log::Log;

/// How long after the first signal others still belong to it. A program around the node may pass on what its terminal
/// has sent to both already.
const ONE_SIGNAL: Duration = Duration::from_secs(1);

/// The signal of a terminal that closes.
const HANG_UP: &str = "SIGHUP";

/// The exit code of a node that [could not go on](end_at_once).
const CORE_FAULT: i32 = 3;

/// Runs the node that `configuration` describes. Gives whether somebody stopped it, and it ended in
/// [order](Stopped::is_in_order).
///
/// # Errors
///
/// What kept the process from getting as far as a log.
pub fn run(file: &Path, configuration: Configuration) -> Result<bool, String> {
    let log = Log::start().map_err(|error| format!("cannot start the log: {error}"))?;
    let ended_well = run_logged(file, configuration, &log);
    log.finish(LAST_LINES);
    Ok(ended_well)
}

fn run_logged(file: &Path, configuration: Configuration, log: &Log) -> bool {
    // With only one, a task that blocks it would keep the node from hearing a signal.
    let threads = thread::available_parallelism().map_or(2, |count| count.get().max(2));
    let mut runtime = Builder::new_multi_thread();
    let runtime = { runtime.enable_all().worker_threads(threads) }
        .thread_name("kelva-node")
        .build();
    let runtime = match runtime {
        Ok(runtime) => runtime,
        Err(error) => return refuse(&format!("there are no threads: {error}")),
    };
    // The core parts are on it as well.
    let services = ServiceRuntime::of(runtime.handle().clone());
    let node = run_to_the_end(file, configuration, services, log);
    let stopped = run_on(&runtime, node, log);
    runtime.shutdown_timeout(LAST_WORK);
    // Only now nothing can write to the store any more, and the next node may have it.
    let Some((was_asked, stopped)) = stopped else {
        return false;
    };
    // It does not come back when the stop took too long, and the supervisor ends the process.
    let last = stopped.process_ends();
    tell_of_the_end(last, was_asked, &stopped);
    ended_well(was_asked, &stopped)
}

/// Runs `node`, the task that runs the node, to its end on this thread.
///
/// When that task panics nobody sees a part that ends any more, and nobody stops the node. So the process ends at once, as
/// for a [part that failed](kelva_node::node::CoreFault). It waits for nothing of the runtime: a runtime that is dropped
/// waits for each of its threads that may block, and the node goes on with parts that hang in one.
fn run_on<T>(runtime: &Runtime, node: impl Future<Output = T>, log: &Log) -> T {
    // The task is gone after a panic, and the process ends without a look at anything that it has left.
    let ended = catch_unwind(AssertUnwindSafe(|| runtime.block_on(node)));
    ended.unwrap_or_else(|_| {
        error!(
            "the task that runs the node failed, so the node ends now and keeps the claims that are left; start it again"
        );
        end_at_once(log)
    })
}

/// Ends the process of a node that could not go on. Its claims are on the equipment, and it wants to be started again. The
/// log has why.
fn end_at_once(log: &Log) -> ! {
    log.finish(LAST_LINES);
    process::exit(CORE_FAULT)
}

/// Whether the process ends with 0.
fn ended_well(was_asked: bool, stopped: &Stopped) -> bool {
    was_asked && stopped.is_in_order()
}

/// Whether somebody asked for the stop. For every other reason the process does not end with 0.
fn is_asked(why: &Why) -> bool {
    *why == Why::Asked
}

/// The last line. It says which of the things that a stop has to leave in order is not.
fn tell_of_the_end(_: LastLine, was_asked: bool, stopped: &Stopped) {
    let parts_in_order = stopped.parts_are_in_order();
    let left = match &stopped.claims {
        Ok(left) => left,
        Err(why) => {
            let claims_left = "not known";
            match why {
                ClaimsNotKnown::NotOpened => error!(
                    was_asked,
                    parts_in_order, claims_left, "the node has stopped before it read its ledger"
                ),
                ClaimsNotKnown::NotRead => error!(
                    was_asked,
                    parts_in_order,
                    claims_left,
                    "the node has stopped, and could not read its ledger at the end"
                ),
            }
            return;
        }
    };
    let (claims_left, unrecorded) = (left.on_the_equipment(), left.not_recorded());
    if ended_well(was_asked, stopped) {
        info!(claims_left, "the node has stopped");
    } else {
        error!(
            was_asked,
            parts_in_order, claims_left, unrecorded, "the node has stopped, and not as it should"
        );
    }
}

/// Says why the node does not start. Gives false.
fn refuse(cause: &str) -> bool {
    error!(cause, "the node does not start");
    false
}

/// Starts the node and stops it when it is time. Gives whether somebody asked for the stop, and how it went. `None`
/// when no part was started.
async fn run_to_the_end(
    file: &Path,
    configuration: Configuration,
    services: ServiceRuntime,
    log: &Log,
) -> Option<(bool, Stopped)> {
    // From here on no signal ends the process by itself.
    let signals = match Signals::catch() {
        Ok(signals) => signals,
        Err(error) => {
            refuse(&format!("it cannot wait for a signal: {error}"));
            return None;
        }
    };
    let (ask, asked) = watch::channel(false);
    tokio::spawn(follow_signals(signals, ask, log.clone()));

    #[expect(
        clippy::disallowed_methods,
        reason = "the node makes the production clock here, once, and hands it on"
    )]
    let clock = Clock::system();
    let boot = match boot(Path::new(OF_LINUX), &clock) {
        Ok(boot) => boot,
        Err(error) => {
            refuse(&error.to_string());
            return None;
        }
    };
    tell_of_the_start(file, &configuration, &boot);
    let address = configuration.api();
    let port = match bind(address) {
        Ok(port) => port,
        Err(error) => {
            refuse(&format!(
                "it cannot take the port of its API, {address}: {error}"
            ));
            return None;
        }
    };
    let outside = Outside {
        clock,
        timekeeping: Timekeeping::of_the_system(),
        boot: boot.id,
        port,
        connect: bacnet::start,
        services,
        exit: {
            let log = log.clone();
            Exit::new(move |_| end_at_once(&log))
        },
    };
    let mut node = match Node::start(configuration, outside, asked).await {
        Ok(node) => node,
        Err(not_started) => {
            let was_asked = matches!(not_started.why, StartFailed::Asked);
            if was_asked {
                info!("told to stop before every part was up");
            } else {
                refuse(&not_started.to_string());
            }
            return Some((was_asked, *not_started.stopped));
        }
    };
    node.meter().add("log", Source::written(log.written()));
    let queue = log.clone();
    let queue = Source::estimated(move || queue.memory());
    node.meter().add("log_queue", queue);
    info!("the node runs");
    let was_asked = is_asked(&node.until_it_is_to_stop().await);
    Some((was_asked, node.stop().await))
}

/// The signals that ask the node to stop. Once they are caught none of them ends the process by itself, whatever the
/// program that started the node has set for them.
struct Signals {
    terminate: Signal,
    interrupt: Signal,
    /// The terminal was closed. A node that went on would do so where nobody sees it.
    hang_up: Signal,
}

impl Signals {
    fn catch() -> io::Result<Self> {
        Ok(Self {
            terminate: signal(SignalKind::terminate())?,
            interrupt: signal(SignalKind::interrupt())?,
            hang_up: signal(SignalKind::hangup())?,
        })
    }

    /// Waits for the next one, and gives its name.
    async fn next(&mut self) -> &'static str {
        tokio::select! {
            _ = self.terminate.recv() => "SIGTERM",
            _ = self.interrupt.recv() => "SIGINT",
            _ = self.hang_up.recv() => HANG_UP,
        }
    }
}

/// The first signal asks the node to stop. The second one ends the process at once, unless it is only that the terminal
/// closes: nobody asks for an end without the releases by that.
async fn follow_signals(mut signals: Signals, ask: watch::Sender<bool>, log: Log) {
    let signal = signals.next().await;
    #[expect(
        clippy::disallowed_methods,
        reason = "how long a second signal counts as the first, on Tokio's clock"
    )]
    let until = Instant::now() + ONE_SIGNAL;
    info!(signal, "told to stop");
    ask.send_replace(true);
    while let Ok(signal) = timeout_at(until, signals.next()).await {
        info!(
            signal,
            "told to stop again within a second, which counts as once"
        );
    }
    let signal = loop {
        match signals.next().await {
            HANG_UP => info!(signal = HANG_UP, "told to stop again, and the stop goes on"),
            signal => break signal,
        }
    };
    error!(
        signal,
        "told to stop a second time, so the node ends now; the next start goes on with the claims that are left"
    );
    log.finish(LAST_LINES);
    process::exit(1);
}

/// Says what this node goes by.
fn tell_of_the_start(file: &Path, configuration: &Configuration, boot: &Boot) {
    let version = env!("CARGO_PKG_VERSION");
    let (store, id) = (configuration.store(), boot.id.as_str());
    info!(version, ?file, ?store, boot = id, "the node starts");
    if !boot.is_of_machine {
        // Nothing is released yet, and a start that is refused later releases nothing.
        info!(
            "this system does not name its boots, so a node that runs releases the claims from before its start"
        );
    }
    // Without the key the site keeps the time zone that it has. The log says that one once the store is read.
    let is_of_the_node = |it: &&AppliedDefault| it.place.key != "site.time_zone";
    for default in configuration.defaults().iter().filter(is_of_the_node) {
        info!(place = default.place.to_string(), value = %default.value, "a default applies");
    }
    if configuration.level_table().confirmation().is_none() {
        warn!("the level table is not confirmed, so every write is refused");
    }
}

#[cfg(test)]
mod tests {
    use std::env;
    use std::io::{Read, pipe};
    use std::process::{Command, Stdio};
    use std::sync::Arc;

    use kelva_node::node::{ClaimsLeft, Ended, Part};
    use tokio::sync::oneshot;
    use tokio::task::spawn_blocking;

    use super::*;

    /// Tells the test below that it is the process that ends itself, which the test has started.
    const IS_TO_END: &str = "KELVA_TEST_IS_TO_END";

    /// Without a look at the panic it would wait for the thread for good. The last line is the one that says why it ends. It
    /// waits behind more than a pipe takes in, and nobody reads that at first.
    #[test]
    fn a_panic_of_the_task_that_runs_the_node_ends_the_process_with_3_while_a_thread_hangs() {
        if env::var_os(IS_TO_END).is_some() {
            let log = Log::start().unwrap();
            let runtime = Runtime::new().unwrap();
            let fails = async {
                let (tell, hangs) = oneshot::channel();
                spawn_blocking(|| {
                    tell.send(()).unwrap();
                    loop {
                        thread::park();
                    }
                });
                hangs.await.unwrap();
                let words = "a line before it ".repeat(12);
                (0..1000).for_each(|_| info!("{words}"));
                panic!("a bug")
            };
            run_on(&runtime, fails, &log)
        }
        let name =
            "a_panic_of_the_task_that_runs_the_node_ends_the_process_with_3_while_a_thread_hangs";
        let mut process = Command::new(env::current_exe().unwrap())
            .args(["--exact", &format!("run::tests::{name}"), "--nocapture"])
            .env(IS_TO_END, "")
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let mut stderr = process.stderr.take().unwrap();
        let reads = thread::spawn(move || {
            let (mut first, mut log) = ([0], String::new());
            stderr.read_exact(&mut first).unwrap();
            thread::sleep(Duration::from_millis(300));
            stderr.read_to_string(&mut log).unwrap();
            log
        });
        let mut tries = 0..3000;
        let status = loop {
            if let Some(status) = process.try_wait().unwrap() {
                break Some(status);
            }
            if tries.next().is_none() {
                process.kill().unwrap();
                break None;
            }
            thread::sleep(Duration::from_millis(10));
        };
        let log = reads.join().unwrap();
        let code = status.and_then(|status| status.code());
        assert_eq!(code, Some(CORE_FAULT), "{log}");
        let lines: Vec<_> = log.lines().filter(|line| line.contains("ERROR")).collect();
        let [panic, end] = *lines else {
            panic!("{log}");
        };
        assert!(
            panic.contains("a panic") && panic.contains("a bug"),
            "{log}"
        );
        let words = "the task that runs the node failed, so the node ends now and keeps the claims that are left";
        assert!(end.contains(words), "{log}");
    }

    /// Each of these stops is in order.
    #[test]
    fn a_node_that_nobody_asked_to_stop_does_not_end_with_0() {
        let mut stopped = Stopped::default();
        stopped.claims = Ok(ClaimsLeft::default());
        let ended = Why::Ended(Ended {
            part: Part::Api,
            cause: "a bug".to_owned(),
        });
        for (why, ends_with_0) in [(Why::Asked, true), (ended, false)] {
            assert_eq!(ended_well(is_asked(&why), &stopped), ends_with_0, "{why:?}");
        }
    }

    /// Nobody knows of any claim then, which is not the same as that there is none.
    #[test]
    fn a_stop_that_could_not_read_its_ledger_says_so_and_does_not_end_with_0() {
        for (why, words) in [
            (ClaimsNotKnown::NotOpened, "before it read its ledger"),
            (
                ClaimsNotKnown::NotRead,
                "and could not read its ledger at the end",
            ),
        ] {
            let mut stopped = Stopped::default();
            stopped.claims = Err(why);
            assert!(!ended_well(true, &stopped));
            let (mut told, log) = pipe().unwrap();
            let log = tracing_subscriber::fmt().with_writer(Arc::new(log));
            tracing::subscriber::with_default(log.finish(), || {
                tell_of_the_end(stopped.process_ends(), true, &stopped);
            });
            let mut line = String::new();
            told.read_to_string(&mut line).unwrap();
            assert!(line.contains("ERROR") && line.contains(words), "{line}");
            assert!(line.contains("claims_left=\"not known\""), "{line}");
        }
    }
}
