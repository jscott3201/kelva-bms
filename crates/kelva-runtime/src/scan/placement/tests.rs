//! Where instances go, without a thread.

#![allow(clippy::unwrap_used, reason = "a failed unwrap fails the test")]

use std::time::UNIX_EPOCH;

use super::*;

fn equipment(number: u8) -> EquipmentId {
    EquipmentId::mint(UNIX_EPOCH, [number; 10]).unwrap()
}

/// The threads of instances that are added one after another: the equipment of each, and its period in
/// seconds.
fn threads(of: usize, instances: &[(u8, u64)]) -> Vec<usize> {
    let mut placement = Placement::on(of);
    let mut places = Vec::new();
    let add = |&(number, seconds): &(u8, u64)| {
        let (thread, place) = placement.place(equipment(number), Period::of_seconds(seconds));
        places.push(place);
        thread
    };
    instances.iter().map(add).collect()
}

#[test]
fn the_first_instance_of_an_equipment_goes_where_the_fewest_frames_are_due_and_not_the_fewest_instances()
 {
    // One frame a second on thread 0 is as much as five instances at 5 s.
    let instances = [(1, 1), (2, 5), (3, 5), (4, 5), (5, 5), (6, 5), (7, 5)];
    assert_eq!(threads(2, &instances), [0, 1, 1, 1, 1, 1, 0]);
}

#[test]
fn of_threads_with_as_many_frames_the_lowest_number_gets_the_next_equipment() {
    let at_60 = [1, 2, 3, 4, 5, 6].map(|number| (number, 60));
    assert_eq!(threads(3, &at_60), [0, 1, 2, 0, 1, 2]);
    // Three at 15 s are as much as one at 5 s, to the last bit.
    let instances = [(1, 5), (2, 15), (2, 15), (2, 15), (3, 300)];
    assert_eq!(threads(2, &instances), [0, 1, 1, 1, 0]);
}

#[test]
fn the_other_instances_of_an_equipment_follow_the_first_however_full_its_thread_is() {
    let instances = [(1, 1), (2, 300), (1, 1), (1, 1), (2, 1), (1, 2)];
    assert_eq!(threads(4, &instances), [0, 1, 0, 0, 1, 0]);
}

#[test]
fn an_instance_counts_until_it_has_left_and_its_equipment_stays_while_one_is_there() {
    let mut placement = Placement::on(2);
    let mut add = |number, seconds| {
        let (thread, place) = placement.place(equipment(number), Period::of_seconds(seconds));
        (thread, Some(place))
    };
    let (_, mut first) = add(1, 1);
    let (thread, mut second) = add(1, 300);
    assert_eq!(thread, 0);
    let (thread, _other) = add(2, 60);
    assert_eq!(thread, 1);

    // The one that ran each second is gone, so thread 0 has the fewest. The equipment is still there.
    first.take();
    let (thread, third) = add(1, 300);
    assert_eq!(thread, 0);
    let (thread, _other) = add(3, 1);
    assert_eq!(thread, 0);

    // Now nothing of it is anywhere, and it begins again on the thread that has the fewest.
    second.take();
    drop(third);
    let (thread, _again) = add(1, 300);
    assert_eq!(thread, 1);
}

#[test]
fn every_period_of_a_fault_rule_divides_the_span_in_which_frames_are_counted() {
    for &seconds in Period::FOR_FAULT_RULES {
        assert_eq!(SPAN % seconds, 0, "{seconds}");
    }
}
