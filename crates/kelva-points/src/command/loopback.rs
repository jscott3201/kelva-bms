//! Until v0.6 Command closes, the node changes nothing on a device that is not on the loopback interface.
//!
//! AIO-536 brings this rule, and AIO-526 lifts it: the command path has not passed its whole test on the bench yet.
//! So the simulated device on this machine can be commanded, and equipment on a real network is only read. **Nothing
//! turns the rule off**: no setting, no feature of the build, no argument, and no test.
//!
//! To lift it, delete this module and what does not compile without it:
//!
//! - the refusal in `path/writing.rs`, with the last argument of `check`, and [`Refusal::NotOnLoopback`] with its
//!   code in the API;
//! - the guard in `reach` in `path.rs`, and `claims_off_loopback` there with the line that the node logs for each;
//! - `WriteHalf::address_of` in the driver contract, if nothing else asks for it by then.
//!
//! Then go through the guide, which says it on the pages "Command a point" and "Write the configuration file".

use kelva_base::id::PointId;
use kelva_drivers::contract::StationAddress;

use super::check::refused;
use super::claim::{Refusal, Refused};

/// Whether a device at `address` is on the loopback interface: an IPv4 address in 127.0.0.0/8, and nothing else.
///
/// Everything that does not say so is not: a data link address, whatever is in it, a kind of address that a later
/// driver brings, and no address at all, which is what a driver gives for a device that it does not know.
pub(super) fn is_on_loopback(address: Option<&StationAddress>) -> bool {
    matches!(address, Some(StationAddress::Ip(at)) if at.ip().is_loopback())
}

/// Refuses a write to `point` if its device, which is at `address`, is not on loopback.
pub(super) fn check(point: PointId, address: Option<&StationAddress>) -> Result<(), Refused> {
    if is_on_loopback(address) {
        return Ok(());
    }
    let text = format!(
        "this version writes to devices on the loopback interface only, and the device of {point} is not on it"
    );
    Err(refused(Refusal::NotOnLoopback, text))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "a failed unwrap fails the test")]

    use std::time::UNIX_EPOCH;

    use super::*;

    fn ip(text: &str) -> StationAddress {
        StationAddress::Ip(text.parse().unwrap())
    }

    fn refusal(address: Option<&StationAddress>) -> Option<Refused> {
        let point = PointId::mint(UNIX_EPOCH, [1; 10]).unwrap();
        let checked = check(point, address);
        assert_eq!(checked.is_ok(), is_on_loopback(address), "{address:?}");
        checked.err()
    }

    #[test]
    fn an_address_in_the_loopback_network_is_let_through() {
        for text in [
            "127.0.0.0:47808",
            "127.0.0.1:47808",
            "127.0.0.2:47808",
            "127.0.0.2:1",
            "127.255.255.254:47808",
            "127.255.255.255:47808",
        ] {
            assert_eq!(refusal(Some(&ip(text))), None, "{text}");
        }
    }

    #[test]
    fn every_other_address_is_refused_and_so_is_none() {
        let others = [
            "126.255.255.255:47808",
            "128.0.0.0:47808",
            "0.0.0.0:47808",
            "10.0.0.1:47808",
            "192.0.2.2:47808",
            "1.0.0.127:47808",
        ];
        let others = others.map(|text| Some(ip(text)));
        // The octets of 127.0.0.1 are only octets on a data link: nobody knows what is there.
        let stations: [&[u8]; 4] = [&[127, 0, 0, 1, 0xBA, 0xC0], &[127, 0, 0, 1], &[127], &[]];
        let stations = stations.map(|octets| Some(StationAddress::Mac(octets.to_vec())));
        for address in others.into_iter().chain(stations).chain([None]) {
            let why = refusal(address.as_ref()).unwrap();
            assert_eq!(why.rule, Refusal::NotOnLoopback, "{address:?}");
            assert_eq!(why.try_again_in, None);
            let point = PointId::mint(UNIX_EPOCH, [1; 10]).unwrap().to_string();
            assert!(why.text.contains(&point), "{}", why.text);
        }
    }
}
