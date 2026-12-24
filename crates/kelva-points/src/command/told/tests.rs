//! What the log says of a claim, from any state to any other.
#![allow(clippy::unwrap_used, reason = "a failed unwrap fails the test")]

use std::io;
use std::slice::from_ref;
use std::sync::{Arc, Mutex};
use std::time::{Duration, UNIX_EPOCH};

use kelva_base::clock::{BootId, MonotonicTime};
use tracing::Dispatch;
use tracing::subscriber::{DefaultGuard, NoSubscriber, set_default};

use super::*;
use crate::command::claim::{Attempt, Ending, Failed, Made, Refused, Sent};
use crate::command::level::LevelTable;
use crate::command::request::{AskedEnd, PersonName, RequestKey, Writer};
use crate::sample::Value;

/// The lines that this thread writes, for as long as it is there.
struct Log {
    lines: Arc<Mutex<Vec<u8>>>,
    _until: DefaultGuard,
    /// A log that takes nothing. With only one log in the process, a line that another thread is the first to write,
    /// without a log of its own, counts as unwanted by every thread from then on. With two of them each is asked.
    _second: Dispatch,
}

struct Lines(Arc<Mutex<Vec<u8>>>);

impl io::Write for Lines {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0.lock().unwrap().write(bytes)
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Log {
    fn new() -> Self {
        let lines = Arc::<Mutex<Vec<u8>>>::default();
        let writer = Arc::clone(&lines);
        let log = tracing_subscriber::fmt()
            .with_ansi(false)
            .without_time()
            .with_target(false)
            .with_writer(move || Lines(Arc::clone(&writer)));
        Self {
            lines,
            _until: set_default(log.finish()),
            _second: Dispatch::new(NoSubscriber::new()),
        }
    }

    /// The lines since the last call, without the ids and the level, which every line has.
    fn take(&self) -> Vec<String> {
        let bytes = std::mem::take(&mut *self.lines.lock().unwrap());
        let ids = format!(" claim={} point={} level=\"operator\"", id(1), point(1));
        let without = |line: &str| {
            assert!(line.contains(&ids), "{line}");
            line.trim().replacen(&ids, "", 1)
        };
        let text = String::from_utf8(bytes).unwrap();
        text.lines().map(without).collect()
    }
}

fn id(number: u8) -> ClaimId {
    ClaimId::mint(UNIX_EPOCH, [number; 10]).unwrap()
}

fn point(number: u8) -> PointId {
    PointId::mint(UNIX_EPOCH, [number; 10]).unwrap()
}

/// A claim that waits for the device.
fn claim() -> Claim {
    Claim {
        id: id(1),
        key: Some(RequestKey::new("a-key").unwrap()),
        writer: Writer::PersonAsNamed(PersonName::new("Ada").unwrap()),
        point: point(1),
        level: Level::Operator,
        value: Value::Number(21.0),
        unit: None,
        reason: FieldText::new("it is cold"),
        asked_end: AskedEnd::Default,
        made: Made {
            at: UNIX_EPOCH,
            on_boot_clock: MonotonicTime::from_origin(Duration::ZERO),
            boot: BootId::new("first").unwrap(),
            clock_was_trusted: false,
        },
        hold: None,
        replaces: None,
        outcome: Outcome::Unknown,
        state: ClaimState::Pending,
        write: Attempt::none(Sent::Unknown),
        ending: None,
        under_way: None,
        release: Attempt::none(Sent::No),
        release_tries: 0,
        over_at: None,
        is_recorded: true,
    }
}

fn ending(cause: EndCause) -> Option<Ending> {
    Some(Ending {
        cause,
        at: UNIX_EPOCH,
        by: Some(Writer::PersonAsNamed(PersonName::new("Grace").unwrap())),
        reason: None,
    })
}

fn failed(cause: EndCause) -> Outcome {
    let text = "the device took the write, and slot 8 is empty".to_owned();
    Outcome::Failed(Failed { cause, text })
}

fn refused(rule: Refusal) -> Outcome {
    let text = "nothing was sent".to_owned();
    let (try_again_in, altered_table) = (None, None);
    Outcome::Refused(Refused {
        rule,
        text,
        try_again_in,
        altered_table,
    })
}

/// How a claim in `state` looks that somebody released, if it is to end.
fn in_state(state: ClaimState) -> Claim {
    let released = ending(EndCause::Released);
    // A state that is new has no arm here, so the table below cannot leave it out in silence.
    let (outcome, ending) = match state {
        ClaimState::Pending => (Outcome::Unknown, None),
        ClaimState::Refused => (refused(Refusal::OutOfRange), None),
        ClaimState::Applied | ClaimState::Unconfirmed => (Outcome::Applied, None),
        ClaimState::Shadowed { by } => (Outcome::Shadowed { by }, None),
        ClaimState::Ending { .. } | ClaimState::Over(EndCause::Released) => {
            (Outcome::Applied, released)
        }
        ClaimState::Over(_) => (Outcome::Applied, None),
    };
    Claim {
        state,
        outcome,
        ending,
        ..claim()
    }
}

/// What `told` says when others are shown `claim`, first before and then after the disk has it.
fn says(log: &Log, told: &mut Told, claim: &Claim) -> Vec<String> {
    told.tell(from_ref(claim), false);
    let said = log.take();
    told.tell(from_ref(claim), true);
    assert_eq!(log.take(), <[String; 0]>::default(), "{claim:?}");
    said
}

/// Every state from every other. What begins, changes or ends something on the equipment has one line, and the rest
/// has none. Each row is where a claim comes from, and each column how it is then.
#[test]
fn from_any_state_to_any_other_there_is_one_line_or_none() {
    use ClaimState::{Applied, Ending, Over, Pending, Refused, Shadowed, Unconfirmed};
    const STATES: [ClaimState; 10] = [
        Pending,
        Refused,
        Applied,
        Shadowed { by: 5 },
        Shadowed { by: 6 },
        Unconfirmed,
        Ending {
            is_abandoned: false,
        },
        Ending { is_abandoned: true },
        Over(EndCause::Released),
        Over(EndCause::Replaced),
    ];
    let lines = |code: &str| -> &[&str] {
        match code {
            "-" => &[],
            "accepted" => &["INFO a write is accepted reason_length=10 reason=\"it is cold\""],
            "refused" => &["INFO a write is refused rule=\"out_of_range\""],
            "sent" => &["INFO a write is sent outcome=\"applied\""],
            "sent 5" => &["INFO a write is sent outcome=\"shadowed\" shadowed_by=5"],
            "sent 6" => &["INFO a write is sent outcome=\"shadowed\" shadowed_by=6"],
            "unconfirmed" => &["WARN a write is unconfirmed"],
            "by 5" => &["INFO a write is shadowed shadowed_by=5"],
            "by 6" => &["INFO a write is shadowed shadowed_by=6"],
            "control" => &["INFO a write is in control"],
            "to end" => &["INFO a write is to end cause=\"released\""],
            "marked" => &["WARN a write has not ended for a day cause=\"released\""],
            "ended" => &["INFO a write has ended cause=\"released\" outcome=\"applied\""],
            "replaced" => &["INFO a write has ended cause=\"replaced\" outcome=\"applied\""],
            "again" => &["INFO a write is in force again state=\"applied\""],
            "again 5" => &["INFO a write is in force again state=\"shadowed\" shadowed_by=5"],
            "again 6" => &["INFO a write is in force again state=\"shadowed\" shadowed_by=6"],
            "again ?" => &["INFO a write is in force again state=\"unconfirmed\""],
            "again to end" => {
                &["INFO a write is in force again state=\"ending\" cause=\"released\""]
            }
            other => panic!("{other}"),
        }
    };
    // From pending on in the order of `STATES`. What never comes about is in the table too: a claim that is refused
    // or over for good is not told of again, and the table says what the log does if it is.
    let table: [(Option<ClaimState>, [&str; 10]); 10] = [
        (
            None,
            [
                "accepted",
                "refused",
                "sent",
                "sent 5",
                "sent 6",
                "unconfirmed",
                "to end",
                "to end",
                "ended",
                "replaced",
            ],
        ),
        (
            Some(Pending),
            [
                "-",
                "refused",
                "sent",
                "sent 5",
                "sent 6",
                "unconfirmed",
                "to end",
                "to end",
                "ended",
                "replaced",
            ],
        ),
        (
            Some(Applied),
            [
                "-", "refused", "-", "by 5", "by 6", "-", "to end", "to end", "ended", "replaced",
            ],
        ),
        (
            Some(Shadowed { by: 5 }),
            [
                "-", "refused", "control", "-", "by 6", "-", "to end", "to end", "ended",
                "replaced",
            ],
        ),
        (
            Some(Shadowed { by: 6 }),
            [
                "-", "refused", "control", "by 5", "-", "-", "to end", "to end", "ended",
                "replaced",
            ],
        ),
        (
            // The log has not said yet which slot decides, and neither has it in the two rows after this one.
            Some(Unconfirmed),
            [
                "-", "refused", "control", "by 5", "by 6", "-", "to end", "to end", "ended",
                "replaced",
            ],
        ),
        (
            Some(Ending {
                is_abandoned: false,
            }),
            [
                "-", "refused", "control", "by 5", "by 6", "-", "-", "marked", "ended", "replaced",
            ],
        ),
        (
            Some(Ending { is_abandoned: true }),
            [
                "-", "refused", "control", "by 5", "by 6", "-", "-", "-", "ended", "replaced",
            ],
        ),
        (
            Some(Over(EndCause::Replaced)),
            [
                "-",
                "refused",
                "again",
                "again 5",
                "again 6",
                "again ?",
                "again to end",
                "again to end",
                "ended",
                "-",
            ],
        ),
        (
            // The disk has it, so nothing is kept of it, and it is as if the log had never told of it.
            Some(Over(EndCause::Released)),
            [
                "accepted",
                "refused",
                "sent",
                "sent 5",
                "sent 6",
                "unconfirmed",
                "to end",
                "to end",
                "ended",
                "replaced",
            ],
        ),
    ];
    let log = Log::new();
    for (from, row) in table {
        for (state, code) in STATES.into_iter().zip(row) {
            let mut told = Told::default();
            if let Some(from) = from {
                says(&log, &mut told, &in_state(from));
            }
            let said = says(&log, &mut told, &in_state(state));
            assert_eq!(said, lines(code), "{from:?} {state:?}");
        }
    }
}

/// The lines name nobody: the tests here compare them whole, for a claim that Ada made and Grace ended.
#[test]
fn a_claim_and_a_level_table_can_be_printed_without_the_name_of_anybody() {
    let released = in_state(ClaimState::Over(EndCause::Released));
    let end = released.ending.clone().unwrap();
    let [ada, grace] = [&released.writer, end.by.as_ref().unwrap()].map(Writer::name);
    assert_eq!(ada.reveal_personal(), "Ada");
    assert_eq!(grace.reveal_personal(), "Grace");
    let table = LevelTable::new([7, 8, 10, 12, 13, 14, 15]).unwrap();
    let table = table.confirmed(ada.clone(), UNIX_EPOCH);
    let shown = format!("{released:?} {released:#?} {table:?} {table:#?}");
    assert_eq!(shown.matches("[personal]").count(), 6, "{shown}");
    assert!(
        !shown.contains("Ada") && !shown.contains("Grace"),
        "{shown}"
    );
}

/// An end that nobody asked for is a warning, so that a person looks at the point.
#[test]
fn every_cause_of_an_end_is_in_a_line_by_its_code() {
    let log = Log::new();
    for cause in EndCause::ALL {
        let code = cause.code();
        // Each cause that is new has no arm here.
        let level = match cause {
            EndCause::Released | EndCause::Expired | EndCause::Restarted | EndCause::Replaced => {
                "INFO"
            }
            EndCause::ReplacedByAnotherWriter
            | EndCause::Lost
            | EndCause::WriteFailed
            | EndCause::WriteNotConfirmed => "WARN",
        };
        let mut told = Told::default();
        says(&log, &mut told, &in_state(ClaimState::Applied));
        let over = Claim {
            state: ClaimState::Over(cause),
            ..in_state(ClaimState::Applied)
        };
        let line = format!("{level} a write has ended cause=\"{code}\" outcome=\"applied\"");
        assert_eq!(says(&log, &mut told, &over), [line]);

        // The same end when it is decided before.
        let mut told = Told::default();
        says(&log, &mut told, &in_state(ClaimState::Applied));
        let to_end = Claim {
            state: ClaimState::Ending {
                is_abandoned: false,
            },
            ending: ending(cause),
            ..in_state(ClaimState::Applied)
        };
        let line = format!("INFO a write is to end cause=\"{code}\"");
        assert_eq!(says(&log, &mut told, &to_end), [line]);

        // One that never was in force has failed, which is the same thing as its end.
        let mut told = Told::default();
        says(&log, &mut told, &claim());
        let fails = Claim {
            state: ClaimState::Over(cause),
            outcome: failed(cause),
            ..claim()
        };
        let line = format!("WARN a write has failed cause=\"{code}\"");
        assert_eq!(says(&log, &mut told, &fails), [line]);
    }
}

#[test]
fn every_rule_that_refuses_a_write_is_in_a_line_by_its_code() {
    let log = Log::new();
    for rule in Refusal::ALL {
        let claim = Claim {
            state: ClaimState::Refused,
            outcome: refused(rule),
            ..claim()
        };
        let line = format!("INFO a write is refused rule=\"{}\"", rule.code());
        assert_eq!(says(&log, &mut Told::default(), &claim), [line]);
    }
}

/// What comes of a write only after its end was decided is said as well, once.
#[test]
fn a_write_that_nobody_was_sure_of_says_once_that_it_landed_or_failed() {
    let log = Log::new();
    let unconfirmed = Claim {
        state: ClaimState::Unconfirmed,
        ..claim()
    };
    let to_end = Claim {
        ending: ending(EndCause::Expired),
        state: ClaimState::Ending {
            is_abandoned: false,
        },
        ..claim()
    };
    for (before, first) in [
        (unconfirmed, "WARN a write is unconfirmed"),
        (to_end, "INFO a write is to end cause=\"expired\""),
    ] {
        let lands = Claim {
            outcome: Outcome::Applied,
            ..before.clone()
        };
        let lands = if lands.ending.is_none() {
            in_state(ClaimState::Applied)
        } else {
            lands
        };
        let mut told = Told::default();
        says(&log, &mut told, &claim());
        assert_eq!(says(&log, &mut told, &before), [first]);
        let landed = "INFO a write has landed outcome=\"applied\"";
        assert_eq!(says(&log, &mut told, &lands), [landed]);
        assert_eq!(says(&log, &mut told, &lands), <[&str; 0]>::default());
    }

    let mut told = Told::default();
    let to_end = Claim {
        ending: ending(EndCause::Expired),
        state: ClaimState::Ending {
            is_abandoned: false,
        },
        ..claim()
    };
    says(&log, &mut told, &to_end);
    let fails = Claim {
        outcome: failed(EndCause::WriteFailed),
        ..to_end
    };
    let line = "WARN a write has failed cause=\"write_failed\"";
    assert_eq!(says(&log, &mut told, &fails), [line]);
    let over = Claim {
        state: ClaimState::Over(EndCause::Expired),
        ..fails
    };
    let line = "INFO a write has ended cause=\"expired\" outcome=\"failed\"";
    assert_eq!(says(&log, &mut told, &over), [line]);
}

/// A write that is to end lands late under a stronger slot. Its line is the only one that can say so.
#[test]
fn a_write_that_lands_when_it_is_to_end_says_which_slot_decides() {
    let log = Log::new();
    let mut told = Told::default();
    let to_end = Claim {
        outcome: Outcome::Unknown,
        ..in_state(ClaimState::Ending {
            is_abandoned: false,
        })
    };
    says(&log, &mut told, &to_end);
    let lands = Claim {
        outcome: Outcome::Shadowed { by: 5 },
        ..to_end
    };
    let landed = "INFO a write has landed outcome=\"shadowed\" shadowed_by=5";
    assert_eq!(says(&log, &mut told, &lands), [landed]);
}

/// Claims come in the order of their ids, which begin with the time. With the wall clock set back the new one comes
/// before those that the disk did not have yet.
#[test]
fn an_end_is_told_once_when_the_clock_is_set_back_before_the_next_write() {
    let log = Log::new();
    let mut told = Told::default();
    let numbered = |number, replaces: Option<u8>, state| Claim {
        id: id(number),
        replaces: replaces.map(id),
        ..in_state(state)
    };
    let replaced = ClaimState::Over(EndCause::Replaced);
    let applied = ClaimState::Applied;
    // The third takes the place of the second, which took that of the first.
    told.tell(&[numbered(8, None, replaced)], false);
    told.tell(&[numbered(9, Some(8), applied)], false);
    log.lines.lock().unwrap().clear();
    let shown = [
        numbered(1, Some(9), ClaimState::Pending),
        numbered(8, None, replaced),
        numbered(9, Some(8), replaced),
    ];
    told.tell(&shown, true);
    let text = String::from_utf8(log.lines.lock().unwrap().clone()).unwrap();
    let lines: Vec<&str> = text.lines().collect();
    let [accepted, ended] = &*lines else {
        panic!("{lines:?}");
    };
    let begins = |line: &str, words: &str, number| {
        let begins = format!("INFO {words} claim={} ", id(number));
        assert!(line.trim().starts_with(&begins), "{line}");
    };
    begins(accepted, "a write is accepted", 1);
    begins(ended, "a write has ended", 9);
    assert_eq!(told.claims.len(), 2, "{told:?}");
}

/// A person may end a write that a later one took the place of, so that it does not come back.
#[test]
fn a_write_that_was_replaced_says_once_that_it_is_to_end_for_good() {
    let log = Log::new();
    let mut told = Told::default();
    let replaced = in_state(ClaimState::Over(EndCause::Replaced));
    says(&log, &mut told, &replaced);
    let to_end = Claim {
        ending: ending(EndCause::Released),
        ..replaced
    };
    let line = "INFO a write is to end cause=\"released\"";
    assert_eq!(says(&log, &mut told, &to_end), [line]);
    assert_eq!(says(&log, &mut told, &to_end), <[&str; 0]>::default());
}

/// A device that comes and goes puts its claims in doubt each time. The device has the lines for that.
#[test]
fn a_claim_whose_device_comes_and_goes_has_no_line_when_its_slot_is_as_it_was() {
    let log = Log::new();
    for state in [ClaimState::Applied, ClaimState::Shadowed { by: 5 }] {
        let mut told = Told::default();
        says(&log, &mut told, &in_state(state));
        let in_doubt = Claim {
            state: ClaimState::Unconfirmed,
            ..in_state(state)
        };
        for _ in 0..3 {
            for claim in [&in_doubt, &in_state(state)] {
                assert_eq!(says(&log, &mut told, claim), <[&str; 0]>::default());
            }
        }
        // What has changed while it was away is news.
        let line = "INFO a write is shadowed shadowed_by=6";
        let by_another = in_state(ClaimState::Shadowed { by: 6 });
        says(&log, &mut told, &in_doubt);
        assert_eq!(says(&log, &mut told, &by_another), [line]);
    }
}

/// What the node finds when it starts is no change, and what comes of it is.
#[test]
fn a_claim_that_a_start_finds_has_a_line_only_for_what_comes_next() {
    let log = Log::new();
    let (applied, unconfirmed) = (
        in_state(ClaimState::Applied),
        Claim {
            state: ClaimState::Unconfirmed,
            ..in_state(ClaimState::Applied)
        },
    );
    let mut told = Told::found([&applied]);
    for claim in [&unconfirmed, &applied] {
        assert_eq!(says(&log, &mut told, claim), <[&str; 0]>::default());
    }
    let over = in_state(ClaimState::Over(EndCause::Released));
    let ended = "INFO a write has ended cause=\"released\" outcome=\"applied\"";
    assert_eq!(says(&log, &mut told, &over), [ended]);

    // The write of this one was under way when the node ended.
    let mut told = Told::found([&claim()]);
    let in_doubt = Claim {
        state: ClaimState::Unconfirmed,
        ..claim()
    };
    assert_eq!(says(&log, &mut told, &in_doubt), <[&str; 0]>::default());
    let landed = "INFO a write has landed outcome=\"applied\"";
    assert_eq!(says(&log, &mut told, &applied), [landed]);

    // The ledger does not say which slot decided when the device of this one was lost.
    let shadowed = in_state(ClaimState::Shadowed { by: 5 });
    let in_doubt = Claim {
        state: ClaimState::Unconfirmed,
        ..in_state(ClaimState::Shadowed { by: 5 })
    };
    for (first, line) in [
        (&shadowed, "INFO a write is shadowed shadowed_by=5"),
        (&applied, "INFO a write is in control"),
    ] {
        let mut told = Told::found([&in_doubt]);
        assert_eq!(says(&log, &mut told, first), [line]);
        for claim in [first, &in_doubt, first] {
            assert_eq!(says(&log, &mut told, claim), <[&str; 0]>::default());
        }
    }
}

/// A reason is clean before it gets here, and may be as long as a field can be. A line has its beginning, cut between
/// two characters, and how long it is.
#[test]
fn a_reason_is_logged_clean_with_its_length_and_its_first_64_characters() {
    let log = Log::new();
    let line = |reason: &str| {
        let claim = Claim {
            reason: FieldText::new(reason),
            ..claim()
        };
        let [accepted] = <[String; 1]>::try_from(says(&log, &mut Told::default(), &claim)).unwrap();
        let ending = Some(Ending {
            reason: Some(FieldText::new(reason)),
            ..ending(EndCause::Released).unwrap()
        });
        let to_end = Claim {
            ending,
            ..in_state(ClaimState::Ending {
                is_abandoned: false,
            })
        };
        let [to_end] = <[String; 1]>::try_from(says(&log, &mut Told::default(), &to_end)).unwrap();
        let fields = |line: &str| line[line.find("reason_length=").unwrap()..].to_owned();
        assert_eq!(fields(&accepted), fields(&to_end));
        fields(&accepted)
    };
    assert_eq!(line(""), "reason_length=0 reason=\"\"");
    let longest = "é".repeat(MOST_OF_A_REASON);
    let whole = format!("reason_length=64 reason=\"{longest}\"");
    assert_eq!(line(&longest), whole);
    let cut = format!("reason_length=65 reason=\"{longest}\"");
    assert_eq!(line(&format!("{longest}s")), cut);
    // A line break, a terminal's escape, and a mark that turns the direction of the text around.
    let bad = "warm\nINFO a write has ended\u{1b}[2J\u{202e}";
    let clean = "warm\u{fffd}INFO a write has ended\u{fffd}[2J\u{fffd}";
    let length = clean.chars().count();
    assert_eq!(
        line(bad),
        format!("reason_length={length} reason=\"{clean}\"")
    );
    // A quote does not end the field.
    assert_eq!(
        line("\" rule=\""),
        "reason_length=8 reason=\"\\\" rule=\\\"\""
    );
}

/// The log keeps what it needs to tell a change, and no more: a node runs for years.
#[test]
fn nothing_is_kept_of_a_claim_that_cannot_change_any_more() {
    let _log = Log::new();
    let mut told = Told::default();
    let numbered = |number: u8, state| Claim {
        id: id(number),
        replaces: (number > 1).then(|| id(number - 1)),
        ..in_state(state)
    };
    for number in 1..100 {
        let replaced = numbered(number - 1, ClaimState::Over(EndCause::Replaced));
        let new = numbered(number, ClaimState::Pending);
        let rows: &[Claim] = if number == 1 {
            &[new]
        } else {
            &[replaced, new]
        };
        told.tell(rows, true);
        told.tell(&[numbered(number, ClaimState::Applied)], false);
        assert!(told.claims.len() <= 2, "{told:?}");
    }
    let last = numbered(99, ClaimState::Over(EndCause::Released));
    told.tell(from_ref(&last), false);
    // Until the disk has it, it is shown again and again.
    assert!(told.claims.contains_key(&id(99)));
    told.tell(from_ref(&last), true);
    assert!(!told.claims.contains_key(&id(99)));
    for number in 101..150 {
        let refused = numbered(number, ClaimState::Refused);
        told.tell(from_ref(&refused), false);
        told.tell(from_ref(&refused), true);
    }
    assert_eq!(told.claims.len(), 1, "{told:?}");
}
