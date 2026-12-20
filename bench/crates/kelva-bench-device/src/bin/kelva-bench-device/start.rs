//! How the program starts the device: on 127.0.0.1, at the port the person gave or a free one.

use std::io;
use std::net::{Ipv4Addr, UdpSocket};
use std::num::NonZeroU16;

use bacnet_types::error::Error;
use kelva_bench_device::{DeviceError, DeviceOptions, SimulatedDevice};

/// How many free ports the program tries when it is to pick one.
const FREE_PORT_TRIES: usize = 5;

/// Starts device `instance` at `port` on 127.0.0.1, or at a free port when `port` is 0.
///
/// The device binds 127.0.0.1 itself only at a port that it is given
/// ([`SimulatedDevice::start_on_loopback_udp_port`]), so for 0 the program asks the system for a
/// free port first. Another program can take that port before the device binds it: then the
/// program tries another one, up to [`FREE_PORT_TRIES`] in all.
///
/// # Errors
///
/// The error of the last start: the stack refused, or the port is taken.
pub async fn device(instance: u32, port: u16) -> Result<SimulatedDevice, DeviceError> {
    starting(instance, port, free_port).await
}

/// [`device`], with `probe` to find a free port.
async fn starting(
    instance: u32,
    port: u16,
    mut probe: impl FnMut() -> io::Result<NonZeroU16>,
) -> Result<SimulatedDevice, DeviceError> {
    let options = || DeviceOptions {
        instance,
        clock: None,
    };
    if let Some(port) = NonZeroU16::new(port) {
        return SimulatedDevice::start_on_loopback_udp_port(options(), port).await;
    }
    let mut tries = 1;
    loop {
        let port = probe().map_err(|error| DeviceError::Bacnet(error.into()))?;
        match SimulatedDevice::start_on_loopback_udp_port(options(), port).await {
            Err(error) if is_taken(&error) && tries < FREE_PORT_TRIES => tries += 1,
            started => return started,
        }
    }
}

/// A UDP port on 127.0.0.1 that nothing held a moment ago.
fn free_port() -> io::Result<NonZeroU16> {
    let socket = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0))?;
    let port = socket.local_addr()?.port();
    NonZeroU16::new(port).ok_or_else(|| io::Error::other("the system gave port 0"))
}

/// Whether the start failed because another socket holds the port.
fn is_taken(error: &DeviceError) -> bool {
    matches!(error, DeviceError::Bacnet(Error::Transport(os)) if os.kind() == io::ErrorKind::AddrInUse)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, reason = "a failed unwrap fails the test")]
mod tests {
    use super::*;

    #[tokio::test]
    async fn port_0_starts_the_device_on_a_free_port_of_127_0_0_1() {
        let (one, other) = (
            device(1001, 0).await.unwrap(),
            device(1002, 0).await.unwrap(),
        );
        let (one_address, other_address) =
            (one.udp_address().unwrap(), other.udp_address().unwrap());
        for address in [one_address, other_address] {
            assert_eq!(*address.ip(), Ipv4Addr::LOCALHOST);
            assert_ne!(address.port(), 0);
        }
        assert_ne!(one_address.port(), other_address.port());
        one.stop().await.unwrap();
        other.stop().await.unwrap();
    }

    #[tokio::test]
    async fn a_port_that_another_socket_holds_is_taken() {
        let holder = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let port = holder.local_addr().unwrap().port();
        let refused = device(1001, port).await.err().unwrap();
        assert!(is_taken(&refused), "{refused}");
        assert!(refused.to_string().contains(&port.to_string()), "{refused}");
    }

    #[tokio::test]
    async fn the_device_holds_its_port_until_it_stops() {
        let started = device(1001, 0).await.unwrap();
        let port = started.udp_address().unwrap().port();
        let again = device(1002, port).await.err().unwrap();
        assert!(is_taken(&again), "{again}");
        started.stop().await.unwrap();
        UdpSocket::bind((Ipv4Addr::LOCALHOST, port)).unwrap();
    }

    /// Another program can take the free port between the look and the start.
    #[tokio::test]
    async fn a_free_port_that_another_program_takes_first_is_given_up_for_another() {
        let squatter = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let taken = NonZeroU16::new(squatter.local_addr().unwrap().port()).unwrap();
        let mut probes = 0;
        let probe = || {
            probes += 1;
            if probes == 1 { Ok(taken) } else { free_port() }
        };
        let started = starting(1001, 0, probe).await.unwrap();
        assert_eq!(probes, 2);
        assert_ne!(started.udp_address().unwrap().port(), taken.get());
        started.stop().await.unwrap();
    }

    #[tokio::test]
    async fn the_program_gives_up_after_so_many_free_ports_that_are_taken() {
        let squatter = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let taken = NonZeroU16::new(squatter.local_addr().unwrap().port()).unwrap();
        let mut probes = 0;
        let probe = || {
            probes += 1;
            Ok(taken)
        };
        let refused = starting(1001, 0, probe).await.err().unwrap();
        assert!(is_taken(&refused), "{refused}");
        assert_eq!(probes, FREE_PORT_TRIES);
    }

    /// Bound to 127.0.0.1 itself, the device leaves the port free on every other address. On the
    /// wildcard address it would hold it on all of them. Linux has the whole of 127.0.0.0/8 on
    /// loopback; macOS has only 127.0.0.1 unless a person adds another.
    #[cfg(target_os = "linux")]
    #[tokio::test]
    async fn the_device_binds_127_0_0_1_itself_and_leaves_the_port_on_another_address() {
        let started = device(1001, 0).await.unwrap();
        let port = started.udp_address().unwrap().port();
        UdpSocket::bind((Ipv4Addr::new(127, 0, 0, 2), port)).unwrap();
        started.stop().await.unwrap();
    }

    #[tokio::test]
    async fn a_start_that_the_stack_refuses_is_not_a_taken_port() {
        let refused = device(4_194_303, 0).await.err().unwrap();
        assert!(!is_taken(&refused), "{refused}");
        assert!(!is_taken(&DeviceError::Stopped));
    }
}
