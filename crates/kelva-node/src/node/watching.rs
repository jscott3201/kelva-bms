//! Finds what ended without being asked: a part, or what watches them.

use std::future::pending;
use std::time::Duration;

use kelva_faults::recorder::{Now, Unknown};
use tokio::select;
use tokio::time::sleep;

use super::parts::{ENDED, Parts, Task};
use super::{Ended, Part, Why};

/// How often the threads are looked at. Tasks tell at once when they end, and threads do not.
const LOOK: Duration = Duration::from_secs(1);

impl Parts {
    /// Waits until a part ends that nobody stopped, or the supervisor does. Nothing is lost when this is dropped, and it
    /// can be asked again.
    pub(super) async fn until_one_ends(&mut self) -> Why {
        let Self {
            supervisor,
            authority,
            collection,
            recording,
            scan,
            loader,
            api,
            ..
        } = self;
        let path = authority.as_mut().and_then(|it| it.path.as_mut());
        let a_thread = async {
            let scan_ended = || scan.as_ref().is_some_and(|scan| scan.has_ended());
            let recorder_ended = || {
                let status = recording.as_ref().map(|it| it.monitor.status().now);
                status == Some(Now::Unknown(Unknown::Ended))
            };
            let loader_ended = || loader.as_ref().is_some_and(|loader| loader.has_ended());
            while !scan_ended() && !recorder_ended() && !loader_ended() {
                sleep(LOOK).await;
            }
            // The recorder also says that it ended when the scan thread did, a moment before that thread is gone.
            sleep(LOOK).await;
            if scan_ended() {
                Part::Scan
            } else if recorder_ended() {
                Part::Recorder
            } else {
                Part::Loader
            }
        };
        let (part, ended) = select! {
            ended = end_of(api.as_mut().map(|it| &mut it.task)) => (Part::Api, ended),
            ended = end_of(path) => (Part::Commands, ended),
            ended = end_of(collection.as_mut()) => match ended {
                // It goes on for as long as the driver does.
                Ok(()) => (Part::Driver, ended),
                Err(_) => (Part::Collection, ended),
            },
            part = a_thread => (part, Ok(())),
            () = supervisor.end() => return Why::Unwatched,
        };
        Why::Ended(Ended {
            part,
            cause: ended.err().unwrap_or_else(|| ENDED.to_owned()),
        })
    }
}

async fn end_of(task: Option<&mut Task>) -> Result<(), String> {
    match task {
        Some(task) => task.end().await,
        None => pending().await,
    }
}
