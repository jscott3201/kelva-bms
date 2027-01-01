//! That no broadcast leaves, and what a taken port does.

use bacnet_transport::bvll::encode_bip_mac;
use bacnet_transport::loopback::LoopbackTransport;

use super::*;

const LOCALHOST: Ipv4Addr = Ipv4Addr::LOCALHOST;

#[tokio::test]
async fn a_broadcast_succeeds_and_leaves_nothing_on_the_link_where_a_request_arrives() {
    let (link, mut other_end) = LoopbackTransport::pair(vec![1], vec![2]);
    let mut link = Quiet(link);
    let _received = link.start().await.unwrap();
    let mut heard = other_end.start().await.unwrap();
    link.send_broadcast(b"to all").await.unwrap();
    link.send_unicast(b"to one", &[2]).await.unwrap();
    assert_eq!(&heard.recv().await.unwrap().npdu[..], b"to one");
}

#[tokio::test]
async fn a_port_that_is_taken_meanwhile_is_left_for_another_one_five_times_at_most() {
    let taken = UdpSocket::bind((LOCALHOST, 0)).unwrap();
    let taken = taken.local_addr().map(|it| (it.port(), taken)).unwrap();
    for (times, error, tries) in [
        (0, None, 1),
        (4, None, 5),
        (5, Some(ErrorKind::AddrInUse), 5),
    ] {
        let mut tried = 0;
        let start = async |mut link: Quiet<BipTransport>| {
            tried += 1;
            if tried <= times {
                link = link_at(LOCALHOST, taken.0);
            }
            link.start().await
        };
        let failed = match on_a_free_port(LOCALHOST, start).await {
            Ok(_) => None,
            Err(Error::Transport(error)) => Some(error.kind()),
            Err(other) => panic!("{other}"),
        };
        assert_eq!((failed, tried), (error, tries));
    }
}

#[tokio::test]
async fn a_start_that_fails_for_another_reason_is_not_tried_again() {
    let mut tried = 0;
    let start = async |_| {
        tried += 1;
        Err::<(), _>(Error::Transport(ErrorKind::PermissionDenied.into()))
    };
    assert!(on_a_free_port(LOCALHOST, start).await.is_err());
    assert_eq!(tried, 1);
}

/// The stack refuses to start a link that names itself as the broadcast address anywhere but on loopback.
#[test]
fn a_link_at_another_address_than_loopback_hears_the_broadcasts_of_its_network() {
    for (address, broadcast) in [
        (LOCALHOST, LOCALHOST),
        (Ipv4Addr::new(10, 0, 0, 7), Ipv4Addr::BROADCAST),
    ] {
        let mac = encode_bip_mac(broadcast.octets(), 47_809);
        assert!(link_at(address, 47_809).is_broadcast_mac(&mac), "{address}");
    }
}

#[tokio::test]
async fn a_link_that_was_stopped_says_so() {
    let (link, _other_end) = LoopbackTransport::pair(vec![1], vec![2]);
    let mut link = Quiet(link);
    let _received = link.start().await.unwrap();
    assert!(!link.closed_on_purpose());
    link.stop().await.unwrap();
    assert!(link.closed_on_purpose());
}
