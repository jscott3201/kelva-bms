//! Who has set the time zone of the site: when a start asks that, and what it does without an answer.

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::time::Duration;

use kelva_base::store::StoreError;
use kelva_base::store::faults::At;
use kelva_model::revision::{ChangedBy, LastChange};
use kelva_model::section::Section;
use kelva_node::configuration::{Configuration, time_zone_row};
use kelva_node::head::{
    LONGEST_QUESTION, NoHead, NobodySays, read, who_changed, who_set_the_zone, work_out,
};
use serde_json::json;
use tokio::select;
use tokio::sync::oneshot;
use tokio::time::advance;

use crate::fixture::{accepted, good, set};
use crate::starts::Starts;

pub fn with_zone(zone: &str) -> Configuration {
    let line = match zone {
        "" => String::new(),
        zone => format!("time_zone = {zone:?}"),
    };
    accepted(&set("[site]", "time_zone", &line))
}

/// Has every reading of the store come here first, and counts them.
fn counts_readings(starts: &Starts) -> Arc<AtomicU32> {
    let (count, at) = (Arc::new(AtomicU32::new(0)), At::TheReading);
    let counted = Arc::clone(&count);
    let store = starts.store.store();
    store.put_in(at, move || {
        counted.fetch_add(1, Ordering::Relaxed);
    });
    count
}

/// On a store with thousands of changes the answer takes many seconds, and nothing would come of it.
#[tokio::test]
async fn only_a_start_whose_file_names_another_zone_than_the_head_asks_who_has_set_it() {
    let mut starts = Starts::new();
    let readings = counts_readings(&starts);
    let asks = async |starts: &Starts, zone| {
        let head = read(starts.store.store()).unwrap();
        readings.store(0, Ordering::Relaxed);
        let answer = who_set_the_zone(starts.store.store(), &with_zone(zone), &head).await;
        let count = readings.load(Ordering::Relaxed);
        assert_eq!(answer.as_ref().unwrap().is_some(), count == 1);
        assert!(count <= 1);
        answer.unwrap().map(|it| it.by)
    };
    let (chicago, denver) = ("America/Chicago", "America/Denver");
    // There is no head, and then one without a time zone.
    assert_eq!(asks(&starts, denver).await, None);
    starts.start(&with_zone("")).await.unwrap();
    assert_eq!(asks(&starts, denver).await, None);
    let file = with_zone(chicago);
    starts.start(&file).await.unwrap();
    assert_eq!(asks(&starts, chicago).await, None);
    assert_eq!(asks(&starts, "").await, None);
    assert_eq!(
        asks(&starts, denver).await,
        Some(ChangedBy::NodeFile(file.file()))
    );
    starts.person_sets("Asia/Tokyo");
    assert_eq!(asks(&starts, "Asia/Tokyo").await, None);
    assert_eq!(asks(&starts, chicago).await, Some(ChangedBy::SomebodyElse));
    // The same zone in a row that is wrong. It is replaced when it is that of the file.
    let row = json!({ "setting": { "site.time_zone": { "value": chicago, "by": "A" } } });
    starts.store.put(&[(Section::Settings, row)]);
    assert_eq!(asks(&starts, chicago).await, Some(ChangedBy::NobodyCanSay));
}

/// The disk does not give what the question needs. Every step after it goes on, and nothing waits for the thread.
#[tokio::test(start_paused = true)]
async fn a_question_that_never_comes_back_is_given_up_and_holds_up_nothing() {
    let mut starts = Starts::after(&with_zone("America/Chicago")).await;
    let head = read(starts.store.store()).unwrap();
    let (go_on, hang) = mpsc::channel::<()>();
    let (tell, begun) = oneshot::channel();
    let first = Mutex::new(Some((tell, hang)));
    let is_back = Arc::new(AtomicBool::new(false));
    let comes_back = Arc::clone(&is_back);
    starts.store.store().put_in(At::TheReading, move || {
        // Only the question hangs: whoever reads after it has a disk that answers.
        let first = first.lock().unwrap().take();
        if let Some((tell, hang)) = first {
            tell.send(()).unwrap();
            let _ = hang.recv();
            comes_back.store(true, Ordering::Relaxed);
        }
    });
    let changed = with_zone("America/Denver");
    let store = starts.store.store().clone();
    let answer = {
        let mut asks = std::pin::pin!(who_set_the_zone(&store, &changed, &head));
        select! {
            biased;
            answer = &mut asks => panic!("{answer:?}"),
            begun = begun => begun.unwrap(),
        }
        // The thread that hangs keeps Tokio's clock from going on by itself.
        let last = Duration::from_millis(1);
        advance(LONGEST_QUESTION - last).await;
        select! {
            biased;
            answer = &mut asks => panic!("{answer:?}"),
            () = std::future::ready(()) => {}
        }
        advance(last).await;
        asks.await
    };
    let why = answer.unwrap_err();
    assert_eq!(why, NobodySays::TookTooLong);
    let says = "it takes longer than 10 s to look for it in the site revisions";
    assert_eq!(why.to_string(), says);

    // Nobody can say who has set it, so it stays, and everything else of the file is published.
    let text = set("[site]", "time_zone", "time_zone = \"America/Denver\"");
    let file = accepted(&text.replace("Operating mode", "Mode"));
    let wanted = work_out(&file, head, &Err(why)).unwrap();
    let ignored = wanted.ignored_zone.as_ref().unwrap();
    assert_eq!(ignored.of_the_site.as_str(), "America/Chicago");
    let draft = starts.clear(&file).unwrap().fill(wanted.difference);
    let _ = draft.unwrap().unwrap().publish().unwrap();
    assert_eq!(starts.zone().unwrap(), "America/Chicago");
    assert_eq!(starts.count(), ["2", "0"]);
    assert!(!is_back.load(Ordering::Relaxed));
    // The next start asks again.
    drop(go_on);
    starts.start(&file).await.unwrap().unwrap();
    assert_eq!(starts.zone().unwrap(), "America/Denver");
}

#[tokio::test]
async fn a_question_that_fails_or_finds_a_damaged_store_is_no_answer_and_ends_nothing() {
    let starts = Starts::after(&accepted(&good())).await;
    let store = starts.store.store();
    let head = read(store).unwrap();
    let ask = async || {
        let rows = vec![time_zone_row()];
        let answers = who_changed(store, head.digests().unwrap(), rows).await;
        answers.map(|it| it[&time_zone_row()].by)
    };
    store.put_in(At::TheReading, || panic!("a mistake"));
    assert_eq!(ask().await, Err(NobodySays::Failed));
    store.put_in(At::TheReading, || {});
    assert!(matches!(ask().await, Ok(ChangedBy::NodeFile(_))));
    // Somebody has altered the entry that says whose the revision is.
    starts.by_hand("UPDATE base_journal SET at_utc_us = 1 WHERE kind = 'model.revision.published'");
    assert_eq!(ask().await, Ok(ChangedBy::NobodyCanSay));
    // The table of another build.
    starts.by_hand("ALTER TABLE model_draft ADD COLUMN more INTEGER");
    let why = ask().await.unwrap_err();
    assert_eq!(
        why,
        NobodySays::Store(StoreError::OtherShape("model_draft"))
    );
}

/// The one case in which a start without an answer does not go on. A person can only do something about it when they learn
/// that nobody could say who has set the zone, and why.
#[tokio::test]
async fn a_zone_that_no_node_can_run_by_stays_unless_the_file_has_set_it_and_the_refusal_says_why()
{
    let file = accepted(&good());
    let mut starts = Starts::after(&file).await;
    let set_by = |by| {
        let site_revision = Some(1);
        Ok(Some(LastChange { site_revision, by }))
    };
    let took_too_long = Err(NobodySays::TookTooLong);
    let of_the_file = set_by(ChangedBy::NodeFile(file.file()));
    let nobody = "nobody can say who has set that of the site, because what the store has of that change was altered, ";
    let too_long = "nobody can say who has set that of the site: it takes longer than 10 s to look for it in the site revisions";
    let again = "nothing was changed. Start the node again, which asks again who has set the time zone of the site. Only if it says \
                 the same again: If something";
    let says = [
        (
            &set_by(ChangedBy::SomebodyElse),
            "somebody else has set that of the site",
        ),
        (&set_by(ChangedBy::NobodyCanSay), nobody),
        (&took_too_long, too_long),
    ];
    let row = |fields| {
        (
            Section::Settings,
            json!({ "setting": { "site.time_zone": fields } }),
        )
    };
    let settings = [
        json!({ "value": "America/Nowhere" }),
        json!({ "value": "Etc/UTC", "by": "A" }),
    ];
    for fields in settings {
        starts.store.put(&[row(fields)]);
        let head = || read(starts.store.store()).unwrap();
        for (set, why) in says {
            let refused = work_out(&file, head(), set).unwrap_err();
            let begins =
                "\nThe site keeps its time zone, and the one of the node file is not used: ";
            let text = refused.to_string();
            let (_, said) = text.split_once(begins).expect(&text);
            assert!(said.starts_with(why), "{said}");
            // Another start can only help when this one had no answer.
            assert_eq!(text.contains(again), set.is_err(), "{text}");
            assert!(!text.contains("asks again") || set.is_err(), "{text}");
        }
        let wanted = work_out(&file, head(), &of_the_file).unwrap();
        assert_eq!(wanted.zone.name().as_str(), "America/Chicago");
        // Nobody was asked, because the file names none.
        let refused = work_out(&with_zone(""), head(), &Ok(None)).unwrap_err();
        assert!(matches!(refused, NoHead::NoZone(_)), "{refused}");
    }
    // Something else is wrong, and the zone is not.
    let pump = (Section::Model, json!({ "pump": { "P1": {} } }));
    starts
        .store
        .put(&[row(json!({ "value": "Asia/Tokyo" })), pump]);
    for (file, set) in [(&file, &took_too_long), (&with_zone(""), &Ok(None))] {
        let head = read(starts.store.store()).unwrap();
        let refused = work_out(file, head, set).unwrap_err();
        assert!(
            matches!(
                refused,
                NoHead::NotWanted {
                    zone_stays: None,
                    ..
                }
            ),
            "{refused}"
        );
    }
}
