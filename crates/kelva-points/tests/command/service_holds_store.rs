//! A service of the node holds the lock of the store with a statement that does not end. The time is the real one.

use std::thread;

use kelva_base::journal::NotAppended;
use kelva_base::store::{ChangeError, Prepared, Shape, Statement, Step, Store, StoreError};
use kelva_points::command::{AskedEnd, ClaimState, EndCause, Outcome};
use rusqlite::Connection;
use tokio::runtime::Builder;
use tokio::time::{pause, resume, sleep};

use crate::slow_disk::{Slots, refused_with, request, start};
use crate::support::{Folder, SECOND, end_of};

const OF_A_SERVICE: Shape = Shape {
    name: "faults_numbers",
    table: "CREATE TABLE faults_numbers (x INTEGER) STRICT",
    indexes: &[],
};

const ENDLESS: &str = "INSERT INTO faults_numbers \
    WITH RECURSIVE n (x) AS (SELECT 1 UNION ALL SELECT x + 1 FROM n) SELECT count(*) FROM n";

#[test]
fn a_write_is_refused_and_a_release_goes_out_while_a_service_holds_the_store_until_it_is_ended() {
    let runtime = Builder::new_current_thread().enable_time().build().unwrap();
    runtime.block_on(async {
        let (folder, slots) = (Folder::new(), Slots::default());
        let commands = start(&folder, &slots);
        let first = commands.write(request(1, AskedEnd::Default)).await;
        assert_eq!(first.outcome, Outcome::Applied);
        let first = first.claim.unwrap().id;

        // The refusal takes 0.8 s and the release less, so both are there long before the guard ends the service.
        let limit = 5 * SECOND;
        let store = Store::open(&folder.file()).unwrap();
        let service = store.service_writer("fault_numbers", &[OF_A_SERVICE], limit);
        let mut service = service.unwrap();
        let trips = service.trips();
        // On a busy machine its thread may get less than half of the time, so nothing here says whose doing it was.
        let trips = move || trips.own() + trips.of_the_disk();
        let endless = vec![Step::Run(Statement::new(ENDLESS, Vec::new()))];
        let endless = Prepared::of(None, endless).unwrap();
        let holds = thread::spawn(move || service.change(&endless));
        while store.holder().is_none_or(|it| it.by != Some("faults")) {
            sleep(SECOND / 50).await;
        }

        // However long a busy machine takes for it, the call is not given up, so the refusal is that of a busy store.
        pause();
        let refused = commands.write(request(2, AskedEnd::Default)).await;
        resume();
        assert_eq!(refused_with(&refused.outcome), "storage_failed");
        assert_eq!(commands.storage_error(), Some(StoreError::Busy));
        assert_eq!(slots.held.lock().unwrap().len(), 1);
        let released = commands.release(end_of(first)).await.unwrap();
        assert_eq!(released.state, ClaimState::Over(EndCause::Released));
        assert!(slots.held.lock().unwrap().is_empty());
        assert_eq!((released.is_recorded, trips()), (false, 0));

        let ended = ChangeError::NotStored(NotAppended::Store(StoreError::HeldTooLong(limit)));
        assert_eq!(holds.join().unwrap(), Err(ended));
        assert_eq!(trips(), 1);
        let next = commands.write(request(3, AskedEnd::Default)).await;
        assert_eq!(next.outcome, Outcome::Applied);
        while !commands.unrecorded_claims().is_empty() {
            sleep(SECOND / 50).await;
        }
        let rows = "SELECT group_concat(ifnull(over_cause, state)), \
                    (SELECT count(*) FROM faults_numbers) FROM points_claim WHERE state <> 'refused'";
        let other = Connection::open(folder.file()).unwrap();
        let rows = other.query_row(rows, [], |row| Ok((row.get(0)?, row.get(1)?)));
        assert_eq!(rows, Ok(("released,applied".to_owned(), 0)));
    });
}
