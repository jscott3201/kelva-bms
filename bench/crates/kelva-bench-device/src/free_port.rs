//! Starting the device on UDP at a free port of 127.0.0.1.
//!
//! The stack binds 127.0.0.1 itself only at a port that it is given: its mode that binds one
//! address refuses port 0. So the start asks the system for a free port of 127.0.0.1 first, lets
//! go of it, and starts the device there with [`SimulatedDevice::start_on_loopback_udp_port`].
//! Another program can take the port in between. Then the start tries another one, up to
//! [`SimulatedDevice::FREE_PORT_TRIES`] in all, and gives up with [`DeviceError::NoFreePort`].

use std::io;
use std::net::{Ipv4Addr, UdpSocket};
use std::num::NonZeroU16;

use bacnet_types::error::Error;

use crate::device::{DeviceError, DeviceOptions, SimulatedDevice};

impl SimulatedDevice {
    /// How many free ports [`Self::start_on_free_loopback_udp_port`] tries before it gives up.
    pub const FREE_PORT_TRIES: u8 = 5;

    /// Starts the device on UDP at 127.0.0.1, on a free port that [`Self::udp_address`] gives.
    /// Use this one in real time only.
    ///
    /// The device binds as [`Self::start_on_loopback_udp_port`] has it: 127.0.0.1 itself, so a
    /// unicast reaches it from this machine alone, and one sent to another address of this
    /// machine gets no answer. The port was free a moment before the device bound it. When another
    /// program took it first, the start tries another one.
    ///
    /// # Errors
    ///
    /// - [`DeviceError::NoFreePort`] when another program took every port it tried, which were
    ///   [`Self::FREE_PORT_TRIES`] in all.
    /// - [`DeviceError::Bacnet`] at the first try that fails otherwise: the stack refuses
    ///   `options`, or no socket binds 127.0.0.1 at all. It tries no other port then.
    pub async fn start_on_free_loopback_udp_port(
        options: DeviceOptions,
    ) -> Result<Self, DeviceError> {
        start_on_a_free_port(options, free_port).await
    }
}

/// [`SimulatedDevice::start_on_free_loopback_udp_port`], with `probe` to find a free port.
async fn start_on_a_free_port(
    options: DeviceOptions,
    mut probe: impl FnMut() -> io::Result<NonZeroU16>,
) -> Result<SimulatedDevice, DeviceError> {
    for _ in 0..SimulatedDevice::FREE_PORT_TRIES {
        let port = probe().map_err(|error| DeviceError::Bacnet(error.into()))?;
        match SimulatedDevice::start_on_loopback_udp_port(options.clone(), port).await {
            Err(error) if is_taken(&error) => {}
            started => return started,
        }
    }
    Err(DeviceError::NoFreePort)
}

/// A UDP port of 127.0.0.1 that nothing held a moment ago.
fn free_port() -> io::Result<NonZeroU16> {
    let socket = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0))?;
    let port = socket.local_addr()?.port();
    NonZeroU16::new(port).ok_or_else(|| io::Error::other("the system gave port 0"))
}

/// Whether a start failed because another socket holds the port.
fn is_taken(error: &DeviceError) -> bool {
    matches!(error, DeviceError::Bacnet(Error::Transport(os)) if os.kind() == io::ErrorKind::AddrInUse)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A port of 127.0.0.1 that the socket returned with it holds.
    fn taken_port() -> (UdpSocket, NonZeroU16) {
        let squatter = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let port = NonZeroU16::new(squatter.local_addr().unwrap().port()).unwrap();
        (squatter, port)
    }

    /// Another program can take the free port between the look and the start.
    #[tokio::test]
    async fn a_free_port_that_another_program_takes_first_is_given_up_for_another() {
        let (_squatter, taken) = taken_port();
        let mut probes = 0;
        let probe = || {
            probes += 1;
            if probes == 1 { Ok(taken) } else { free_port() }
        };
        let started = start_on_a_free_port(DeviceOptions::default(), probe)
            .await
            .unwrap();
        assert_eq!(probes, 2);
        let address = started.udp_address().unwrap();
        assert_eq!(*address.ip(), Ipv4Addr::LOCALHOST);
        assert_ne!(address.port(), taken.get());
        started.stop().await.unwrap();
    }

    #[tokio::test]
    async fn the_start_gives_up_with_no_free_port_once_every_port_it_tried_was_taken() {
        let (_squatter, taken) = taken_port();
        let mut probes = 0;
        let probe = || {
            probes += 1;
            Ok(taken)
        };
        let refused = start_on_a_free_port(DeviceOptions::default(), probe)
            .await
            .err()
            .unwrap();
        assert!(matches!(refused, DeviceError::NoFreePort), "{refused}");
        assert_eq!(probes, usize::from(SimulatedDevice::FREE_PORT_TRIES));
        let told = refused.to_string();
        let tries = SimulatedDevice::FREE_PORT_TRIES.to_string();
        assert!(
            told.contains("127.0.0.1") && told.contains(&tries),
            "{told}"
        );
    }

    /// The last of the tries may still find a port.
    #[tokio::test]
    async fn a_free_port_at_the_last_try_starts_the_device() {
        let (_squatter, taken) = taken_port();
        let last = usize::from(SimulatedDevice::FREE_PORT_TRIES);
        let mut probes = 0;
        let probe = || {
            probes += 1;
            if probes < last {
                Ok(taken)
            } else {
                free_port()
            }
        };
        let started = start_on_a_free_port(DeviceOptions::default(), probe)
            .await
            .unwrap();
        assert_eq!(probes, last);
        started.stop().await.unwrap();
    }

    #[tokio::test]
    async fn a_start_that_the_stack_refuses_is_not_tried_again() {
        let options = DeviceOptions {
            instance: 4_194_303,
            clock: None,
        };
        let mut probes = 0;
        let probe = || {
            probes += 1;
            free_port()
        };
        let refused = start_on_a_free_port(options, probe).await.err().unwrap();
        assert!(matches!(refused, DeviceError::Bacnet(_)), "{refused}");
        assert!(!is_taken(&refused), "{refused}");
        assert_eq!(probes, 1);
    }

    #[tokio::test]
    async fn a_look_for_a_free_port_that_fails_is_not_tried_again() {
        let mut probes = 0;
        let probe = || {
            probes += 1;
            Err(io::Error::other("no socket binds"))
        };
        let refused = start_on_a_free_port(DeviceOptions::default(), probe)
            .await
            .err()
            .unwrap();
        assert!(matches!(refused, DeviceError::Bacnet(_)), "{refused}");
        assert!(refused.to_string().contains("no socket binds"), "{refused}");
        assert_eq!(probes, 1);
    }

    #[tokio::test]
    async fn only_a_port_that_another_socket_holds_is_taken() {
        let (_squatter, taken) = taken_port();
        let refused = SimulatedDevice::start_on_loopback_udp_port(DeviceOptions::default(), taken)
            .await
            .err()
            .unwrap();
        assert!(is_taken(&refused), "{refused}");
        for other in [DeviceError::Stopped, DeviceError::NoFreePort] {
            assert!(!is_taken(&other), "{other}");
        }
    }
}
