//! A device made up after the two captures of `netinstall-cli` (lab-ap1, 2026-12-20), driving
//! the server through a whole Netinstall on frames: ARP, BOOTP, TFTP with `blksize` 1452, the
//! Netinstall protocol, and its BOOTP after the install, which stays unanswered.
use super::{
    bootp,
    image::{BootArch, BootImages},
    protocol::{self, File},
    server::{DEVICE_IP, Engine, Note, SERVER_IP, SERVER_MAC, Stage, TransferState},
    wire::{self, BROADCAST, Frame, Mac, Udp},
};
use std::{net::Ipv4Addr, sync::Arc};
use tokio::time::Instant;

const DEVICE: Mac = [0xe4, 0x8d, 0x8c, 0x96, 0xcb, 0x48];
const TFTP_PORT: u16 = 27015;

fn images(kernel: &[u8]) -> BootImages {
    BootImages {
        version: "7.24.8".into(),
        images: [(BootArch::Mipsbe, Arc::from(kernel))].into(),
    }
}

fn from_device(source: (Ipv4Addr, u16), destination: (Ipv4Addr, u16), payload: &[u8]) -> Vec<u8> {
    wire::udp_frame(&Udp {
        source_mac: DEVICE,
        destination_mac: if destination.0 == SERVER_IP {
            SERVER_MAC
        } else {
            BROADCAST
        },
        source,
        destination,
        payload,
    })
}

/// The one answer to a frame, as UDP payload with its ports.
fn udp_answer(answers: &[Vec<u8>]) -> (u16, u16, Vec<u8>) {
    assert_eq!(answers.len(), 1, "{answers:?}");
    match wire::parse(&answers[0]) {
        Some(Frame::Udp(udp)) => (udp.source.1, udp.destination.1, udp.payload.to_vec()),
        other => panic!("no UDP: {other:?}"),
    }
}

fn netinstall(
    engine: &mut Engine,
    sequence: u16,
    acknowledged: u16,
    payload: &[u8],
) -> Vec<Vec<u8>> {
    let packet = protocol::packet(DEVICE, [0; 6], sequence, acknowledged, payload);
    engine.frame(
        &from_device(
            (Ipv4Addr::UNSPECIFIED, protocol::PORT),
            (Ipv4Addr::BROADCAST, protocol::PORT),
            &packet,
        ),
        Instant::now(),
    )
}

#[test]
fn a_device_is_installed_as_netinstall_cli_did() {
    let kernel: Vec<u8> = (0..5000u32).map(|i| (i * 7) as u8).collect();
    let mut engine = Engine::new(images(&kernel));
    let now = Instant::now();

    // the neighbor's own frames come through the bridge too
    let arp = wire::arp_frame(&wire::Arp {
        request: true,
        sender_mac: [0xd4, 1, 0xc3, 0x29, 0x67, 0x6c],
        sender_ip: Ipv4Addr::new(192, 168, 101, 10),
        target_mac: [0; 6],
        target_ip: Ipv4Addr::new(192, 168, 101, 11),
    });
    assert!(engine.frame(&arp, now).is_empty());

    // BOOTP: answered to the broadcast with the device's address and `/image`
    let request = bootp::test::routerboot_request(DEVICE, "Mips_boot");
    let (from, to, reply) = udp_answer(&engine.frame(
        &from_device(
            (Ipv4Addr::UNSPECIFIED, 68),
            (Ipv4Addr::BROADCAST, 67),
            &request,
        ),
        now,
    ));
    assert_eq!((from, to), (67, 68));
    assert_eq!(&reply[16..20], &DEVICE_IP.octets());
    assert_eq!(&reply[108..114], b"/image");
    assert_eq!(engine.arch(), Some(BootArch::Mipsbe));

    // ARP for the server
    let who_has = wire::arp_frame(&wire::Arp {
        request: true,
        sender_mac: DEVICE,
        sender_ip: DEVICE_IP,
        target_mac: [0; 6],
        target_ip: SERVER_IP,
    });
    let answers = engine.frame(&who_has, now);
    assert!(matches!(
        wire::parse(&answers[0]),
        Some(Frame::Arp(arp)) if !arp.request && arp.sender_mac == SERVER_MAC
    ));

    // TFTP from port 69 itself, at most 1400 bytes a block
    let rrq = b"\0\x01/image\0octet\0blksize\x001452\0";
    let tftp = |engine: &mut Engine, payload: &[u8]| {
        udp_answer(&engine.frame(
            &from_device((DEVICE_IP, TFTP_PORT), (SERVER_IP, 69), payload),
            now,
        ))
    };
    let (from, to, oack) = tftp(&mut engine, rrq);
    assert_eq!((from, to), (69, TFTP_PORT));
    assert_eq!(oack, b"\0\x06blksize\x001400\0");
    let mut received = Vec::new();
    let mut block: u16 = 0;
    loop {
        let answers = engine.frame(
            &from_device(
                (DEVICE_IP, TFTP_PORT),
                (SERVER_IP, 69),
                &[0, 4, (block >> 8) as u8, block as u8],
            ),
            now,
        );
        if answers.is_empty() {
            break;
        }
        let (_, _, data) = udp_answer(&answers);
        block += 1;
        assert_eq!(&data[..4], &[0, 3, (block >> 8) as u8, block as u8]);
        received.extend_from_slice(&data[4..]);
    }
    assert_eq!(received, kernel);
    assert_eq!(engine.stage, Stage::Starting);

    // the installing kernel asks before the packages are there: no answer yet
    let dscv = protocol::test::discovery_payload();
    assert!(netinstall(&mut engine, 1, 0, &dscv).is_empty());
    assert_eq!(engine.stage, Stage::WaitingForPackages);
    let npk: Arc<[u8]> = Arc::from(vec![9u8; 3000]);
    engine.set_files(vec![
        File {
            name: "routeros-7.24.8-mipsbe.npk".into(),
            data: npk.clone(),
        },
        File {
            name: "autorun.scr".into(),
            data: Arc::from(&b"/system identity set name=x\n"[..]),
        },
    ]);
    // asked again, answered now
    let (_, _, offer) = udp_answer(&netinstall(&mut engine, 1, 0, &dscv));
    assert!(
        protocol::parse(&offer)
            .unwrap()
            .payload
            .starts_with(b"OFFR\nKEYKEYKEY\n")
    );
    let mut server = 1;
    let mut sequence = 1;
    let mut exchange = |engine: &mut Engine, word: &[u8], sequence: u16| {
        let (_, _, answer) = udp_answer(&netinstall(engine, sequence, server, word));
        let packet = protocol::parse(&answer).unwrap();
        server = packet.sequence;
        packet.payload.to_vec()
    };
    assert!(exchange(&mut engine, b"YACK\n", sequence).is_empty());
    sequence += 1;
    assert!(exchange(&mut engine, b"STRT", sequence).is_empty());
    let mut file = Vec::new();
    let mut pieces = 0;
    loop {
        sequence += 1;
        let piece = exchange(&mut engine, b"RETR", sequence);
        pieces += 1;
        if piece.starts_with(b"FILE\nautorun.scr") {
            break;
        }
        if !piece.starts_with(b"FILE") {
            file.extend_from_slice(&piece);
        }
        assert!(pieces < 20);
    }
    assert_eq!(&file[..], &npk[..]);
    for _ in 0..3 {
        sequence += 1;
        exchange(&mut engine, b"RETR", sequence);
    }
    sequence += 1;
    assert_eq!(exchange(&mut engine, b"WTRM", sequence), b"TERM\n\0");
    assert_eq!(engine.stage, Stage::Done);

    // its next boot asks again: no answer, or it installs in a loop
    assert!(
        engine
            .frame(
                &from_device(
                    (Ipv4Addr::UNSPECIFIED, 68),
                    (Ipv4Addr::BROADCAST, 67),
                    &request
                ),
                now,
            )
            .is_empty()
    );
    assert_eq!(engine.ignored_after, 1);

    let notes = engine.take_notes();
    assert!(notes.contains(&Note::Booting {
        mac: DEVICE,
        vendor_class: Some("Mips_boot".into()),
        arch: Some(BootArch::Mipsbe),
        answered: true,
    }));
    assert!(notes.iter().any(|note| matches!(
        note,
        Note::Image {
            state: TransferState::Done,
            bytes: 5000,
            block_size: Some(1400),
            ..
        }
    )));
    assert!(notes.iter().any(|note| matches!(note, Note::Discovered { discovery, .. } if discovery.board == "SXT G-5HPacD")));
    assert!(notes.contains(&Note::Finished));
    // the neighbor and the device were heard
    assert_eq!(
        notes
            .iter()
            .filter(|note| matches!(note, Note::Heard { .. }))
            .count(),
        2
    );
}

#[test]
fn an_unknown_architecture_is_noted_and_left() {
    let mut engine = Engine::new(images(&[1; 10]));
    let request = bootp::test::routerboot_request(DEVICE, "Powerboot");
    let answers = engine.frame(
        &from_device(
            (Ipv4Addr::UNSPECIFIED, 68),
            (Ipv4Addr::BROADCAST, 67),
            &request,
        ),
        Instant::now(),
    );
    assert!(answers.is_empty());
    assert!(engine.take_notes().contains(&Note::Booting {
        mac: DEVICE,
        vendor_class: Some("Powerboot".into()),
        arch: None,
        answered: false,
    }));
    assert_eq!(engine.stage, Stage::WaitingForBoot);
}

/// A hAP lite (RB941-2nD): boots the mipsbe kernel, installs as `smips` and sends each `DSCV`
/// to a random port too, as in the capture of the job that hung there (production, 7.24.8).
#[test]
fn a_hap_lite_installs_as_smips() {
    let mut engine = Engine::new(images(&[1; 10]));
    let now = Instant::now();
    let request = bootp::test::routerboot_request(DEVICE, "Mips_boot");
    let bootp = from_device(
        (Ipv4Addr::UNSPECIFIED, 68),
        (Ipv4Addr::BROADCAST, 67),
        &request,
    );
    assert_eq!(engine.frame(&bootp, now).len(), 1);
    let dscv = b"DSCV\nSOFTWAREID\nKEYKEYKEY\nRB941-2nD\nsmips\n0.0\n7.24.8\nno\n16384000\n\0";
    let packet = protocol::packet(DEVICE, [0; 6], 1, 0, dscv);
    let copy = from_device(
        (Ipv4Addr::UNSPECIFIED, 59813),
        (Ipv4Addr::BROADCAST, 59813),
        &packet,
    );
    assert!(engine.frame(&copy, now).is_empty());
    assert!(netinstall(&mut engine, 1, 0, dscv).is_empty());
    assert_eq!(engine.stage, Stage::WaitingForPackages);
    let notes = engine.take_notes();
    assert!(
        notes.iter().any(|note| matches!(
            note,
            Note::Discovered { discovery, .. } if discovery.arch == "smips"
        )),
        "{notes:?}"
    );
    assert!(
        !notes
            .iter()
            .any(|note| matches!(note, Note::WrongArch { .. }))
    );
}
