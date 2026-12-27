//! What an API that is over had ordered, or still orders, and how many commands the next one takes.

use kelva_base::supervision::Place;
use serde_json::{Value as Json, json};

use super::*;
use crate::node::tests::building::{OFF, setpoint};
use crate::node::tests::given_up::{MODES, REFUSED};

const SETPOINT: Simulated = Simulated::SupplyAirTemperatureSetpoint;

/// The body of a command that turns the fan on or off.
fn turn(is_on: bool) -> Json {
    let value = json!({"kind": "boolean", "boolean": is_on});
    json!({"value": value, "level": "operator", "by": "Ada", "reason": "Filter change", "ends": null})
}

/// A request that was held on its way orders something in the end.
fn order_late(late: &Commands) -> impl Future<Output = Answer> + use<> {
    late.write(request("late", setpoint(), Value::Number(25.0)))
}

/// Nothing is in front of it, so it is refused at once. Waits until the store has that, which can be after the answer.
async fn is_refused(late: &Commands) {
    part_is_over(order_late(late)).await;
    let has_it = || late.unrecorded_claims().is_empty();
    until("the store has the refusal", has_it).await;
}

async fn part_is_over(answer: impl Future<Output = Answer>) {
    let answer = timeout(SECOND, answer).await.unwrap();
    assert!(is_over(&answer), "{answer:?}");
}

/// The writes of the node are in front, and nobody has seen that the API is gone when the turn of its order comes.
#[tokio::test(start_paused = true)]
async fn an_order_in_the_line_of_an_api_that_ended_is_refused_before_any_look_and_the_same_request_works_later()
 {
    let site = Site::of(Building::with_modes(MODES).await).await;
    site.running.write_every_mode(&site.building);
    let api = site.running.api;
    let asked = tokio::spawn(async move { api.command_with_key("fan", fan(), &turn(true)).await });
    let mut rounds = 0..100;
    until("the API has it", || rounds.next().is_none()).await;
    let late = site.running.handle_of_the_api();

    site.dies().await;
    asked.await.unwrap().unwrap_err();
    let answer = order_late(&late);
    until("their turn has come", || site.building.refused().len() == 2).await;
    assert_eq!(site.building.refused(), [REFUSED; 2]);
    part_is_over(answer).await;
    site.building.device.answer_truly();
    assert_eq!(site.building.slot(FAN).await, None);

    assert_eq!(site.look_after(Duration::ZERO), ChildState::BackingOff);
    site.comes_back().await;
    let (status, claim) = { api.command_with_key("fan", fan(), &turn(true)).await }.unwrap();
    assert_eq!((status, &claim["state"]["is"]), (200, &json!("applied")));
    assert_eq!(site.building.slot(FAN).await, Some(ON));
    is_refused(&late).await;
    assert_eq!(site.building.slot(SETPOINT).await, None);
    site.stops().await;
}

/// It hangs, and a request of it is held on its way until the next API has a command in force. Nobody lets go of its task, so
/// that ends when it is aborted.
#[tokio::test(start_paused = true)]
async fn an_api_that_was_given_up_orders_nothing_from_then_on_and_its_claims_go_on() {
    let site = Site::new().await;
    site.running.turn_on_the_fan().await;
    let late = site.running.handle_of_the_api();
    let hangs = site.hangs().await;
    // The next one waits for its start.
    is_refused(&late).await;
    assert_eq!(site.building.slot(FAN).await, Some(ON));
    site.comes_back().await;
    let api = site.running.api;
    let (status, claim) = { api.command_with_key("off", fan(), &turn(false)).await }.unwrap();
    assert_eq!(status, 200, "{claim}");
    is_refused(&late).await;
    site.look_after(11 * SECOND);
    assert!(!site.looker.is_rid_of_all(API));
    until("it has ended", || {
        site.look_after(SECOND);
        site.looker.is_rid_of_all(API)
    })
    .await;
    is_refused(&late).await;
    drop(hangs);
    assert_eq!(site.building.slot(FAN).await, Some(OFF));
    assert_eq!(site.building.slot(SETPOINT).await, None);
    assert_eq!(site.building.refused(), [REFUSED; 3]);
    site.stops().await;
}

/// The node has begun to stop, or has given the start up, when its helper hands the API over. That is dropped then.
#[tokio::test(start_paused = true)]
async fn an_api_that_is_never_told_to_begin_answers_nobody_and_orders_nothing() {
    let site = Site::new().await;
    site.fails().await;
    let mut service = site.looker.api(ApiService::clone);
    let start = service.start(Heartbeat::default());
    let run = thread::spawn(move || start(&Place::default()));
    let run = run.join().unwrap().ok().unwrap();
    let late = service.another_handle();
    assert!(!site.answers().await);
    drop(run);
    is_refused(&late).await;
    assert!(!site.answers().await);
    assert!(site.bound_anew().is_empty());
    drop(service);
    site.comes_back().await;
    site.stops().await;
}

/// The file says two in a minute. An API that fails after each command would let any number through otherwise.
#[tokio::test(start_paused = true)]
async fn the_next_api_goes_on_with_the_count_of_the_minute_and_takes_a_release_at_any_time() {
    let mut building = Building::new().await;
    let address = "address = \"127.0.0.1:8080\"".to_owned();
    let more = format!("{address}\ncommands_per_minute = 2");
    building.edits.push((address, more));
    let site = Site::of(building).await;
    let api = site.running.api;
    let turn_on = async |key: &str| {
        let answer = api.command_with_key(key, fan(), &turn(true)).await;
        answer.unwrap()
    };
    let began = site.now();
    let (_, first) = turn_on("first").await;
    assert_eq!(turn_on("second").await.0, 200);
    site.fails().await;
    site.comes_back().await;
    let (status, refused) = turn_on("third").await;
    let too_many = json!("too_many_commands");
    assert_eq!((status, &refused["code"]), (429, &too_many));
    let (claim, by) = (first["id"].as_str().unwrap(), r#"{"by":"Ada"}"#);
    let release = format!(
        "POST /api/v0/claims/{claim}/release HTTP/1.1\r\nContent-Type: application/json\r\nContent-Length: {}",
        by.len()
    );
    assert_eq!(api.ask(&release, by).await.unwrap().0, 200);
    let wait = refused["retry_after_s"].as_u64().unwrap();
    sleep(Duration::from_secs(wait)).await;
    assert_eq!(turn_on("third").await.0, 200);
    let took = site.now().checked_duration_since(began).unwrap();
    assert!((60..65).contains(&took.as_secs()), "{took:?}");
    site.stops().await;
}
