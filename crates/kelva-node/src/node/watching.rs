//! Finds a part that ended without being asked, and that nobody starts again.

use std::future::pending;
use std::time::Duration;

use tokio::select;
use tokio::sync::watch;
use tokio::time::sleep;

use super::parts::{ENDED, Parts, Task};
use super::{Ended, Part};

/// How often the threads are looked at. Tasks tell at once when they end, and threads do not.
const LOOK: Duration = Duration::from_secs(1);

impl Parts {
    /// Waits until a part ends that nobody stopped. Nothing is lost when this is dropped, and it can be asked again.
    pub(super) async fn until_one_ends(&mut self) -> Ended {
        let Self {
            authority,
            collection,
            scan,
            supervisor,
            api,
            ..
        } = self;
        let path = authority.as_mut().and_then(|it| it.path.as_mut());
        let the_scan = async {
            // It takes no lock.
            while !scan.as_ref().is_some_and(|scan| scan.has_ended()) {
                sleep(LOOK).await;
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
            () = the_scan => (Part::Scan, Ok(())),
            part = supervisor.lost() => (part, Ok(())),
        };
        Ended {
            part,
            cause: ended.err().unwrap_or_else(|| ENDED.to_owned()),
        }
    }

    /// Takes over that this part has ended without being asked. For a service the node has to stop now. For a core part
    /// the supervisor ends the process, and this never comes back, unless a stop was `asked` for at the last moment. That
    /// one goes on then, without the part.
    pub(super) async fn lost(&mut self, ended: Ended, asked: &mut watch::Receiver<bool>) {
        if ended.part == Part::Api
            && let Some(api) = &self.api
        {
            // The stop may come much later, and something of it may still run.
            api.fence.close();
        }
        let is_core = self.supervisor.ended_unasked(&ended);
        self.ended = Some(ended);
        if is_core {
            select! {
                // A stop goes before the end of the process.
                biased;
                _ = asked.wait_for(|asked| *asked) => {}
                never = self.supervisor.ends_the_process() => match never {},
            }
        }
    }
}

async fn end_of(task: Option<&mut Task>) -> Result<(), String> {
    match task {
        Some(task) => task.end().await,
        None => pending().await,
    }
}
