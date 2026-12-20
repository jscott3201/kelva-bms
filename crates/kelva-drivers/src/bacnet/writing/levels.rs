//! The read of who the device is and what every level of a place holds.

use std::time::Duration;

use bacnet_ops::write::commands;
use bacnet_ops::{PropertyRef, Reading};
use bacnet_transport::port::TransportPort;
use bacnet_types::enums::{ErrorClass, ErrorCode, PropertyIdentifier};
use bacnet_types::error::RemoteError;
use bacnet_types::primitives::PropertyValue;
use kelva_base::clock::MonotonicTime;

use super::in_time;
use super::spot::Spot;
use crate::bacnet::board::{Board, Call};
use crate::bacnet::connection::{Connection, Why};
use crate::bacnet::network::End;
use crate::bacnet::values::{
    ObjectAddress, point_value, problem_of, reading_of, unit_of, value_of,
};
use crate::contract::{CallError, DeviceUnit, Levels, NotSent, ProtocolError, ReadProblem, Value};

/// Why the levels of a point could not be read.
pub(super) enum Unread {
    Call(CallError),
    /// The object has no priority array.
    NoLevels,
}

impl From<Unread> for NotSent {
    fn from(unread: Unread) -> Self {
        match unread {
            Unread::Call(error) => Self::Unread(error),
            Unread::NoLevels => Self::NotCommandable,
        }
    }
}

/// The levels of a place, and the unit that its device has it in.
pub(super) struct Seen {
    pub(super) levels: Levels,
    pub(super) unit: Result<Option<DeviceUnit>, ReadProblem>,
    /// Until when something may be written by what was seen.
    pub(super) until: MonotonicTime,
}

/// Reads who the device is and what each of its levels holds. The board hears of another device at once.
///
/// # How long it counts
///
/// What was read is already old when the answer comes. Another system may have written to the slot since the
/// device looked at it, and the request that follows would write over that or release it. So nothing is
/// written by it when the request does not come to the link within half a [request timeout] after the last
/// answer, or within two and a half after the priority array was asked for. To both comes the time that the
/// [pace] of the requests may hold them back.
///
/// The second limit is the longest time that answers can take which the driver waits for. A device that
/// answers everything in one request takes one timeout at most. One that reads one property at a time is
/// asked for the array last but one and for its name last, and each of these may take one. A shorter limit
/// would leave a device that is slow but answers without a way to end a write, and an override that nobody
/// can end is worse than one that is ended by what was read eight seconds before. At a device that is not
/// slow the first limit is the one that counts.
///
/// [request timeout]: crate::bacnet::Limits::request_timeout
/// [pace]: crate::bacnet::Limits::requests_per_second
pub(super) async fn levels<T: TransportPort + 'static>(
    board: &Board,
    connection: &Connection<T>,
    call: &Call<'_>,
    spot: &Spot,
    end: &mut End,
) -> Result<Seen, Unread> {
    let limits = &board.settings.limits;
    let array = PropertyRef::new(spot.address.0.object, PropertyIdentifier::PRIORITY_ARRAY);
    let wanted = std::iter::once(spot.address.0).chain(spot.address.unit());
    let asked = connection.ask_with_last(&board.clock, call, wanted.collect(), array);
    let read = in_time(limits.longest_call, asked, end).await;
    let ended = board.mark();
    let read = read.map_err(Unread::Call)?.map_err(|(why, _)| {
        if let Why::WrongDevice { instance } = why {
            board.found_another(ended, instance);
        }
        Unread::Call(why.into())
    })?;
    let (readings, longest) = (&read.readings, limits.longest_text);
    let present = value_of(spot.address, reading_of(spot.address.0, readings), longest);
    let (timeout, pace) = (limits.request_timeout, SECOND / limits.requests_per_second);
    let after_answer = ended.at.monotonic().saturating_add(timeout / 2 + pace);
    // The array, the name and the request that writes may each wait for the pace.
    let longest_answers = timeout * 2 + timeout / 2 + pace * 3;
    let after_question = read.asked.monotonic().saturating_add(longest_answers);
    Ok(Seen {
        unit: unit_of(spot.address, &present, readings),
        levels: Levels {
            in_use: in_use(spot.address, reading_of(array, readings), longest)?,
            present,
            read: read.asked,
        },
        until: after_answer.min(after_question),
    })
}

const SECOND: Duration = Duration::from_secs(1);

/// The levels that are in use with what each holds, the strongest first.
type InUse = Vec<(u8, Result<Value, ReadProblem>)>;

fn in_use(
    address: ObjectAddress,
    array: Option<&Reading>,
    longest_text: usize,
) -> Result<InUse, Unread> {
    let unreadable = || Unread::Call(CallError::Unreadable);
    let array = array.ok_or_else(unreadable)?;
    let array = array.value.as_ref().map_err(|error| {
        let no_array = RemoteError::Error {
            class: ErrorClass::PROPERTY,
            code: ErrorCode::UNKNOWN_PROPERTY,
        };
        match problem_of(error) {
            ReadProblem::Refused(error) if error == ProtocolError::Bacnet(no_array.into()) => {
                Unread::NoLevels
            }
            ReadProblem::Refused(error) => Unread::Call(CallError::Refused(error)),
            _ => unreadable(),
        }
    })?;
    let slots = commands(&array.raw).ok_or_else(unreadable)?;
    let in_use = (1..)
        .zip(slots)
        .filter(|(_, slot)| *slot != PropertyValue::Null);
    Ok(in_use
        .map(|(level, slot)| (level, point_value(address, slot, longest_text)))
        .collect())
}
