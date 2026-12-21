//! The value that a write read back, as an ordinary sample of the points at the slot.
//!
//! A release publishes nothing: it reads back for the report alone, and the value it leaves comes with the
//! next regular read.
//!
//! A sample of a present value comes with the device's flags for it, and with the unit. The read of the
//! slot after the request that writes asks for the unit and not for the flags, and it stays as it is: what
//! command authority is told comes from it alone. The flags are asked for after it, in a request of their
//! own, together with the name of the device. A larger read could fail where the smaller one passes, at a
//! device that takes fewer properties in one request, and then command authority would know less.
//!
//! Nothing is handed on when the flags do not come, are refused or cannot be read. The input gate takes a
//! sample without flags for one whose device reports no fault, so such a sample would let an input go that
//! the last poll holds. The value, its unit and its flags are judged by the functions that judge a poll's.

use bacnet_ops::PropertyRef;
use bacnet_transport::port::TransportPort;
use bacnet_types::enums::PropertyIdentifier;

use super::in_time;
use super::levels::Seen;
use super::spot::Spot;
use crate::bacnet::board::{Board, Call, Mark};
use crate::bacnet::connection::{Connection, Why};
use crate::bacnet::network::End;
use crate::bacnet::values::flags_of;
use crate::contract::{Flags, Sample, Via};

/// Hands what `seen` holds, with the flags of the value, to the streams of the points at `spot`, unless
/// nothing would take it. `began` is where the read of `seen` began, and its time is the time of the sample.
///
/// The flags are read only when a point would take the value. What becomes of that read does not change
/// what the order reports, and it takes as long as one step of an order at most.
pub(super) async fn publish<T: TransportPort + 'static>(
    board: &Board,
    connection: &Connection<T>,
    call: &Call<'_>,
    spot: &Spot,
    seen: &Seen,
    began: Mark,
    end: &mut End,
) {
    if !board.wants_read_back(began.place, spot.address) {
        return;
    }
    let Some(flags) = flags(board, connection, call, spot, end).await else {
        return;
    };
    board.read_back(began.place, spot.address, |point| Sample {
        point,
        value: seen.levels.present.clone(),
        unit: seen.unit,
        flags: Some(flags),
        arrived: began.at,
        device_time: None,
        via: Via::CheckRead,
    });
}

/// The flags of the value at `spot`, read with the name of the device. `None` when they cannot be had. The
/// board hears of another device at once.
async fn flags<T: TransportPort + 'static>(
    board: &Board,
    connection: &Connection<T>,
    call: &Call<'_>,
    spot: &Spot,
    end: &mut End,
) -> Option<Flags> {
    let wanted = PropertyRef::new(spot.address.0.object, PropertyIdentifier::STATUS_FLAGS);
    let asked = connection.ask(call, None, std::iter::once(wanted));
    let read = in_time(board.settings.limits.longest_call, asked, end).await;
    let ended = board.mark();
    match read.ok()? {
        Ok(readings) => flags_of(spot.address, &readings),
        Err((Why::WrongDevice { instance }, _)) => {
            board.found_another(ended, instance);
            None
        }
        Err(_) => None,
    }
}
