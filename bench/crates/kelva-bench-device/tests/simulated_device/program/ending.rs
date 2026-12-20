//! How the program ends: by a signal while it reads commands or after its input has ended, by a
//! second signal, by a device that ends by itself, or before the device starts. An output that
//! nobody reads holds up none of them.

use std::net::{Ipv4Addr, UdpSocket};
use std::process::Stdio;

use bacnet_transport::bip::BipTransport;
use bacnet_types::primitives::PropertyValue;
use kelva_bench_device::{ACTIVE, INACTIVE, Point};

use super::{Program, address_of, client_of, status_becomes};
use crate::support::Client;

/// Far more `show` than a pipe and the program's own queue hold together: a table of points is
/// about 600 bytes, and a pipe holds 64 KiB at most.
const SHOWS: usize = 2000;

/// Fills the output that the test no longer reads: commands the fan on, types [`SHOWS`] times
/// `show` and then `fail`, and waits until the fan status is off. The program has then carried out
/// every `show`, and printed or lost each table.
async fn fill_the_unread_output(program: &mut Program, client: &Client<BipTransport>) {
    client
        .write(Point::SupplyFanCommand, 8, ACTIVE)
        .await
        .unwrap();
    status_becomes(client, ACTIVE).await;
    for _ in 0..SHOWS {
        program.types("show");
    }
    program.types("fail");
    status_becomes(client, INACTIVE).await;
}

#[tokio::test]
async fn ctrl_c_and_sigterm_stop_the_device_while_it_reads_commands() {
    for signal in ["INT", "TERM"] {
        let mut program = Program::start(&["--port", "0"], Stdio::piped());
        let address = address_of(&mut program).await;
        let client = client_of(address).await;
        assert_eq!(client.read(Point::SupplyFanStatus).await.unwrap(), INACTIVE);
        program.types("show");
        program.says("Supply fan status").await;

        // Standard input is still open: the signal alone stops the device.
        program.signal(signal);
        program.says("Stopping the simulated device.").await;
        program.says("The simulated device has stopped.").await;
        assert_eq!(program.end().await.code(), Some(0), "after SIG{signal}");
        UdpSocket::bind(address).unwrap();
    }
}

#[tokio::test]
async fn ctrl_c_and_sigterm_stop_the_device_also_after_the_end_of_its_input() {
    for signal in ["INT", "TERM"] {
        let mut program = Program::start(&["--port", "0"], Stdio::null());
        let address = address_of(&mut program).await;
        program.says("Standard input has ended").await;
        // The device still answers.
        let client = client_of(address).await;
        assert_eq!(client.read(Point::SupplyFanStatus).await.unwrap(), INACTIVE);

        program.signal(signal);
        program.says("The simulated device has stopped.").await;
        assert_eq!(program.end().await.code(), Some(0), "after SIG{signal}");
        UdpSocket::bind(address).unwrap();
    }
}

/// A terminal paused with Ctrl+S, or a pipe into a program that hangs: the device answers on, the
/// commands are carried out, and a signal still stops it. The end waits a few seconds at most for
/// the output.
#[tokio::test]
async fn an_output_that_nobody_reads_holds_up_neither_the_device_nor_its_stop() {
    let (mut program, address, unread) = Program::start_and_stop_reading(&["--port", "0"]).await;
    let client = client_of(address).await;
    fill_the_unread_output(&mut program, &client).await;
    let temperature = client.read(Point::SupplyAirTemperature).await.unwrap();
    assert_eq!(temperature, PropertyValue::Real(13.0));

    program.signal("TERM");
    assert_eq!(program.end().await.code(), Some(0));
    drop(unread);
}

/// A stop that waits for something that never comes, here an output that nobody reads, ends at the
/// next signal. Signals within a second of the first count as that one.
#[tokio::test]
async fn a_second_signal_ends_a_stop_that_waits_at_once_with_1() {
    let (mut program, address, unread) = Program::start_and_stop_reading(&["--port", "0"]).await;
    let client = client_of(address).await;
    fill_the_unread_output(&mut program, &client).await;

    program.signal("TERM");
    let status = program.end_while_signalling(Some("TERM")).await;
    assert_eq!(status.code(), Some(1));
    program.complains("told to stop a second time").await;
    drop(unread);
}

/// Ctrl+C in a terminal can reach a program twice, and a person can press it twice at once. The stop
/// goes on then, and the program ends as it does after one signal, once its wait for the output
/// that nobody reads is over.
#[tokio::test]
async fn signals_within_a_second_of_the_first_count_as_one() {
    let (mut program, address, unread) = Program::start_and_stop_reading(&["--port", "0"]).await;
    let client = client_of(address).await;
    fill_the_unread_output(&mut program, &client).await;

    program.signal("TERM");
    program.signal("INT");
    assert_eq!(program.end().await.code(), Some(0));
    assert_eq!(program.every_complaint().await, Vec::<String>::new());
    drop(unread);
}

/// The device fails when one of its points is gone, such as one a client deleted. The program
/// does not wait for a signal then.
#[tokio::test]
async fn a_device_that_ends_by_itself_ends_the_program_with_1() {
    let mut program = Program::start(&["--port", "0"], Stdio::piped());
    let address = address_of(&mut program).await;
    let client = client_of(address).await;
    let fan = Point::SupplyFanCommand.object();
    client
        .bacnet
        .delete_object(&client.device_mac, fan)
        .await
        .unwrap();

    program.complains("the device has ended by itself").await;
    assert_eq!(program.end().await.code(), Some(1));
    UdpSocket::bind(address).unwrap();
}

#[tokio::test]
async fn a_port_that_is_taken_ends_the_program_with_1() {
    let holder = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let port = holder.local_addr().unwrap().port().to_string();
    let (code, output, errors) = Program::run(&["--port", &port]).await;
    assert_eq!(code, Some(1));
    assert_eq!(output, Vec::<String>::new());
    let [error] = errors.as_slice() else {
        panic!("one line of error, not {errors:?}");
    };
    assert!(
        error.starts_with("kelva-bench-device: the device does not start: "),
        "{error}"
    );
    assert!(
        error.contains(&format!("UDP port {port} on 127.0.0.1 is in use")),
        "{error}"
    );
}
