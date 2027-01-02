//! What a good case holds when it is read, and every kind of source, fact and line of context.

use std::time::{Duration, UNIX_EPOCH};

use super::{PLAIN, RECORDED, holds, place, rows, taken, with, written_out};
use crate::read::words::ROLES;

/// Everything that `PLAIN` holds, but for the release of the zone data and the instant of the start. The data is never that
/// of the machine.
const ALL_OF_IT: &str = r#"
Case { id: "cold-office", title: "The outdoor air damper stays shut",
source: Simulated(Simulated { line: 5, plant: "kelva/gate-plant", identity: Version("0123456789abcdef"),
weather: "winter", weather_digest: None, warmup_s: 86400, seed: Some(7) }),
clock: Clock { line: 13, start: LocalDateTime(2027-01-12T00:00:00),
zone: TimeZone { name: ZoneName("America/Chicago"), data: ZoneData { system: None,
reason: NoSystemFiles },
duration_s: 86400, step_s: 60 },
equipment: [Equipment { line: 20, id: "ahu1", class: "brick:Air_Handling_Unit", serves: ["floor-2"],
facts: [("share", Value(Quantity { value: Number(0.3), unit: Unit("1") })),
("has_coil", Value(Quantity { value: State(true), unit: Unit("bool") })),
("least", Table { by: "Speed_Sensor__Supply_Fan", by_unit: Unit("%"), rows: [[10.0, 15.0], [50.0, 10.5]],
unit: Unit("L/s") }), ("most", Point("Supply_Air_Flow_Sensor"))] },
Equipment { line: 36, id: "vav1", class: "brick:Variable_Air_Volume_Box", serves: [], facts: [] }],
faults: [Fault { line: 39, id: "f1", equipment: "ahu1", part: Named("Outside_Damper"), kind: Stuck,
size: Some(Quantity { value: Number(20.0), unit: Unit("%") }), stated_as: None,
during: Interval { from_s: 600, to_s: Some(1200) }, seen_by: None, form: None, seed: None }],
readings: Some(Readings { line: 50, seed: Some(9), changes: [Change { point: "Mixed_Air_Temperature_Sensor",
unit: Unit("K"), noise_sd: Some(0.1), offset: Some(0.3) }] }),
context: [ContextLine { id: "c1", kind: Note, says: Some("A team stays late."), period: None, occupied: None,
by: Some("tenant_contact"), known_from_s: Some(90), replaces: None },
ContextLine { id: "c2", kind: Hold, says: None,
period: Some(Period { area: "floor-2", during: Interval { from_s: -7200, to_s: None } }), occupied: None,
by: Some("operator"), known_from_s: None, replaces: Some("c1") }],
offered_fix: Some(OfferedFix { equipment: "ahu1", point: "Start_Stop_Command__Supply_Fan", value: State(false),
unit: "bool", offered_from_s: 12000, until_s: 100000, ends_s: Some(200000) }) }
"#;

const ALL_OF_THE_RECORDED: &str = r#"
source: Recorded(Recorded { line: 5, dataset: "https://doi.org/10.1234/5678", version: "2", file_digest: "sha256:0000
00ff", licence: "CC BY 4.0", measured: true }), clock: Clock { line: 13,
faults: [], readings: None, context: [], offered_fix: None }
"#;

/// Each row changes one thing in `PLAIN`, and has what the case then holds: parts with `..` between them.
const CHANGED: &str = r#"
"plant_version": "0123456789abcdef" | "plant_digest": "sha256:<0a*32>" | identity: Digest("sha256:<0a*32>")
"warmup_s": 86400, | | weather_digest: None, warmup_s: 0, seed: Some(7)
"seed": 7 | "weather_digest": "sha256:<0a*32>" | weather_digest: Some("sha256:<0a*32>"), warmup_s: 86400, seed: None
, "noise_sd": 0.1 | | noise_sd: None, offset: Some(0.3)
, "offset": 0.3 | | noise_sd: Some(0.1), offset: None
Supply_Air_Flow_Sensor | Made_Up_Sensor | ("most", Point("Made_Up_Sensor"))
"by_unit": "%" | "by_unit": "ppm" | by_unit: Unit("ppm")
Speed_Sensor__Supply_Fan | Fan_On_Off_Status__Supply_Fan | by: "Fan_On_Off_Status__Supply_Fan", by_unit: Unit("%")
"hold" | "schedule" | kind: Schedule, says: None .. occupied: None
"hold" | "booking", "says": "-" | kind: Booking, says: Some("-") .. occupied: None
"hold" | "calendar_exception", "occupied": false | kind: CalendarException .. occupied: Some(false)
"hold" | "hold", "occupied": true | kind: Hold .. occupied: Some(true)
"hold" | "override", "says": "-", "occupied": false | kind: Override, says: Some("-") .. occupied: Some(false)
"hold" | "override" | kind: Override, says: None .. occupied: None
, "by": "tenant_contact" | | kind: Note .. by: None
tenant_contact | person-1 | by: Some("person-1")
tenant_contact | reviewer-20 | by: Some("reviewer-20")
"replaces": "c1" | "replaces": "c9" | replaces: Some("c9")
false, "unit": "bool" | 3, "unit": "parsec" | value: Number(3.0), unit: "parsec"
"until_s": 100000, | "until_s": 12001, | until_s: 12001, ends_s: Some(200000)
The outdoor air damper stays shut | a\u00a0b | title: "a\u{a0}b"
The outdoor air damper stays shut | a\u00adb | title: "a\u{ad}b"
The outdoor air damper stays shut | a\ue000b | title: "a\u{e000}b"
The outdoor air damper stays shut | Größe 20 °C, 二号机组 | title: "Größe 20 °C, 二号机组"
"#;

#[test]
fn a_case_holds_what_its_file_says() {
    holds(&taken(PLAIN), ALL_OF_IT.lines());
    holds(&taken(RECORDED), ALL_OF_THE_RECORDED.lines());
    for [old, new, held] in rows(CHANGED) {
        let case = taken(&with(PLAIN, old, &written_out(new)));
        holds(&case, written_out(held).split(".."));
    }
    for role in ROLES {
        let held = format!("by: Some({role:?})");
        holds(
            &taken(&with(PLAIN, "tenant_contact", role)),
            [&*held].into_iter(),
        );
    }
    for dataset in ["10.1234/a", "doi:10.123456789/a(b)", "http://example.org"] {
        let held = format!("dataset: {dataset:?}");
        let text = with(RECORDED, "https://doi.org/10.1234/5678", dataset);
        holds(&taken(&text), [&*held].into_iter());
    }
}

#[test]
fn readings_without_a_change_are_a_case_too() {
    let (before, rest) = PLAIN.split_once("\"seed\": 9,").unwrap();
    let (_, behind) = rest.split_once("\n    ]").unwrap();
    let case = taken(&format!("{before}\"changes\": []{behind}"));
    holds(&case, ["seed: None, changes: [] }"].into_iter());
}

#[test]
fn a_start_is_judged_by_the_clocks_of_its_own_zone() {
    // On 14 March 2027 the clocks of Chicago go from 02:00 to 03:00. Those of Phoenix and of UTC do not.
    let skipped = with(PLAIN, "2027-01-12T00:00:00", "2027-03-14T02:30:00");
    assert_eq!(place(&skipped), "14 bad-value /clock/start");
    for zone in ["America/Phoenix", "UTC"] {
        taken(&with(&skipped, "America/Chicago", zone));
    }
    let midnight = with(PLAIN, "2027-01-12", "2018-11-04");
    // Chicago is at 05:00 before UTC until two hours later.
    let five_utc = UNIX_EPOCH + Duration::from_secs(1_541_307_600);
    assert_eq!(taken(&midnight).clock.instant, five_utc);
    let skipped = with(&midnight, "America/Chicago", "America/Sao_Paulo");
    assert_eq!(place(&skipped), "14 bad-value /clock/start");
}
