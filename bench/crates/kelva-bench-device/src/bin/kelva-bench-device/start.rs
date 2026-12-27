//! How the program starts the device: on 127.0.0.1, at the port the person gave or a free one.

use std::num::NonZeroU16;

use kelva_bench_device::{DeviceError, DeviceOptions, SimulatedDevice};

/// Starts device `instance` at `port` on 127.0.0.1, or at a free port when `port` is 0
/// ([`SimulatedDevice::start_on_free_loopback_udp_port`], which tries another port when another
/// program takes the one it found first).
///
/// # Errors
///
/// The stack refused, the port is taken, or no free port could be held.
pub async fn device(instance: u32, port: u16) -> Result<SimulatedDevice, DeviceError> {
    let options = DeviceOptions {
        instance,
        clock: None,
    };
    match NonZeroU16::new(port) {
        Some(port) => SimulatedDevice::start_on_loopback_udp_port(options, port).await,
        None => SimulatedDevice::start_on_free_loopback_udp_port(options).await,
    }
}

#[cfg(test)]
mod tests {
    use std::io;
    use std::net::{Ipv4Addr, UdpSocket};

    use bacnet_types::error::Error;

    use super::*;

    /// Whether the start failed because another socket holds the port, as the library documents it.
    fn is_taken(error: &DeviceError) -> bool {
        matches!(error, DeviceError::Bacnet(Error::Transport(os)) if os.kind() == io::ErrorKind::AddrInUse)
    }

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
}
