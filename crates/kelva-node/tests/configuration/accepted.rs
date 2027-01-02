//! What the node gets from a file that it takes.

use std::net::Ipv4Addr;
use std::time::{Duration, UNIX_EPOCH};

use bacnet_types::enums::ObjectType;
use kelva_api::COMMANDS_PER_MINUTE;
use kelva_base::clock::Clock;
use kelva_base::digest::Digest;
use kelva_base::id::PointId;
use kelva_base::supervision::Heartbeat;
use kelva_drivers::bacnet::Limits;
use kelva_drivers::contract::{PointAddress, StationAddress};
use kelva_points::command::{LevelTable, PersonName};
use kelva_points::point::{Accepts, PointUnit, Scale, Unit};
use kelva_points::table::Intake;
use kelva_points::text::FieldText;
use kelva_runtime::author::Author;
use kelva_runtime::binding::{DeviceFault, OutOfService};

use crate::fixture::{COMMAND, RULE, STATUS, accepted, edit, good, id, line_of, set, set_in};

fn point(number: u16) -> PointId {
    id(number)
}

#[test]
fn every_value_of_the_file_is_in_the_configuration() {
    let configuration = accepted(&good());
    let site = configuration.site();

    let port = site.port();
    assert_eq!(port.interface, Ipv4Addr::new(192, 0, 2, 10));
    assert_eq!(port.port, 47_808);
    assert_eq!(port.broadcast, Ipv4Addr::new(192, 0, 2, 255));
    let network = site.network();
    assert_eq!(network.network, id::<kelva_base::id::kind::Network>(1));
    assert_eq!(network.device.id, id::<kelva_base::id::kind::Device>(1));
    assert_eq!(network.device.instance, 1001);
    let address = "192.0.2.20:47808".parse().unwrap();
    assert_eq!(network.device.address, StationAddress::Ip(address));
    assert_eq!(network.limits, Limits::default());

    let seconds = Duration::from_secs;
    let celsius = PointUnit {
        unit: Unit::DegreesCelsius,
        scale: Scale::Absolute,
    };
    let expected = [
        ("Supply fan command", Accepts::Boolean, 14),
        ("Supply fan status", Accepts::Boolean, 13),
        (
            "Supply air temperature",
            Accepts::Number {
                unit: Some(celsius),
                unit_is_stated: false,
                range: Some(-40.0..=85.5),
            },
            60,
        ),
        (
            "Outdoor air damper",
            Accepts::Number {
                unit: None,
                unit_is_stated: false,
                range: Some(0.0..=100.0),
            },
            900,
        ),
        (
            "Operating mode",
            Accepts::Multistate { range: Some(1..=4) },
            61,
        ),
        ("Nöte of the site", Accepts::Text, 62),
    ];
    assert_eq!(site.points().len(), expected.len());
    for (number, (found, (name, accepts, stale_after))) in
        (1..).zip(site.points().iter().zip(expected))
    {
        assert_eq!(found.point.id, point(number));
        assert_eq!(found.point.name, FieldText::new(name));
        assert_eq!(found.point.accepts, accepts);
        assert_eq!(found.point.stale_after, seconds(stale_after));
        assert!(found.point.enabled);
        assert_eq!(found.source.point, point(number));
        assert_eq!(found.source.device, network.device.id);
    }

    assert_eq!(site.rule().id(), RULE);
    assert_eq!(site.equipment(), id(1));
    let [command, status] = site.inputs() else {
        panic!("{:?}", site.inputs());
    };
    assert_eq!((&*command.input, command.point), (COMMAND, point(1)));
    let reason = FieldText::new("The board reports a fault that it does not have");
    let pass = DeviceFault::Pass {
        reason,
        approved_by: Author::NodeFile(Digest::of(good().as_bytes())),
    };
    assert_eq!(command.device_fault, pass);
    assert_eq!(command.out_of_service, OutOfService::Hold);
    assert_eq!((&*status.input, status.point), (STATUS, point(2)));

    let expected = LevelTable::new([7, 8, 10, 12, 13, 14, 15]).unwrap();
    let person = PersonName::new("A. Person").unwrap();
    let expected = expected.confirmed(person, UNIX_EPOCH + seconds(1_797_690_600));
    assert_eq!(configuration.level_table(), &expected);
    assert_eq!(configuration.allow_list(), [point(1), point(4)]);
    assert_eq!(
        configuration.store().to_str(),
        Some("/var/lib/kelva/node.db")
    );
    assert_eq!(configuration.api(), "127.0.0.1:8080".parse().unwrap());
    assert_eq!(configuration.commands_per_minute().get(), 45);
}

#[test]
fn the_two_defaults_are_those_of_the_design_note_and_each_use_of_one_is_listed() {
    let text = good();
    let configuration = accepted(&text);
    let status = &configuration.site().inputs()[1];
    assert_eq!(status.device_fault, DeviceFault::Hold);
    assert_eq!(status.out_of_service, OutOfService::Pass);
    let listed = |text: &str| -> Vec<(usize, String, String)> {
        let configuration = accepted(text);
        let defaults = configuration.defaults().iter();
        defaults
            .map(|it| (it.place.line, it.place.key.clone(), it.value.clone()))
            .collect()
    };
    let line = line_of(&text, "# of status");
    assert_eq!(
        listed(&text),
        [
            (
                line,
                "rule.inputs[1].device_fault".into(),
                "\"hold\"".into()
            ),
            (
                line,
                "rule.inputs[1].out_of_service".into(),
                "\"pass\"".into()
            ),
        ]
    );

    // What the file says itself is no default, also when it says the same.
    let binding = format!("point = \"{}\"\n\n[level_table]", point(2));
    let said = edit(
        &text,
        &binding,
        &format!(
            "point = \"{}\"\ndevice_fault = \"hold\"\nout_of_service = \"pass\"\n\n[level_table]",
            point(2)
        ),
    );
    assert_eq!(listed(&said), []);
    assert_eq!(accepted(&said).site().inputs()[1], *status);
}

/// The setting is not in most files. It is then the number of the API, and listed like every other default.
#[test]
fn a_file_without_a_number_of_commands_gets_that_of_the_api() {
    let text = set("[api]", "commands_per_minute", "");
    let configuration = accepted(&text);
    assert_eq!(configuration.commands_per_minute(), COMMANDS_PER_MINUTE);
    let default = configuration.defaults().last().unwrap();
    assert_eq!(default.place.line, line_of(&text, "[api]"));
    assert_eq!(default.place.key, "api.commands_per_minute");
    assert_eq!(default.value, "30");
}

#[test]
fn a_table_that_nobody_confirmed_is_taken_and_has_no_confirmation() {
    let text = set("[level_table]", "confirmed_by", "");
    let text = set_in(&text, "[level_table]", "confirmed_at", "");
    let text = set_in(&text, "[level_table]", "confirmed", "confirmed = false");
    assert_eq!(accepted(&text).level_table().confirmation(), None);
}

#[test]
fn an_allow_list_may_be_empty() {
    let text = good();
    let begin = text.find("points = [").unwrap();
    let end = begin + text[begin..].find(']').unwrap();
    let text = format!("{}points = [{}", &text[..begin], &text[end..]);
    assert_eq!(accepted(&text).allow_list(), []);
}

/// A name is a label. The id tells two points apart.
#[test]
fn two_points_may_have_one_name() {
    let text = set("# mode", "name", "name = \"Supply fan status\"");
    assert_eq!(accepted(&text).site().points().len(), 6);
}

#[test]
fn loopback_addresses_do_for_a_device_on_the_same_machine() {
    let text = good()
        .replace("192.0.2.20:47808", "127.0.0.1:47809")
        .replace("192.0.2.10", "127.0.0.1")
        .replace("192.0.2.255", "127.0.0.1");
    assert!(accepted(&text).site().port().interface.is_loopback());
    let text = set("[api]", "address", "address = \"[::1]:443\"");
    assert_eq!(accepted(&text).api(), "[::1]:443".parse().unwrap());
}

/// The port of the network has to be one that a device finds again, and 0 there is refused.
#[test]
fn the_port_of_the_api_may_be_left_to_the_operating_system() {
    for address in ["127.0.0.1:0", "[::1]:0"] {
        let text = set("[api]", "address", &format!("address = \"{address}\""));
        assert_eq!(accepted(&text).api(), address.parse().unwrap());
    }
}

#[test]
fn the_layout_of_the_file_does_not_matter() {
    let expected = format!("{:?}", accepted(&good()).site().points());
    let windows = good().replace('\n', "\r\n");
    assert_eq!(
        format!("{:?}", accepted(&windows).site().points()),
        expected
    );
    let inline = edit(
        &good(),
        "[store]\npath = \"/var/lib/kelva/node.db\"",
        "[store]\n\"path\" = '/var/lib/kelva/node.db' # the store",
    );
    assert_eq!(accepted(&inline).store(), accepted(&good()).store());
}

/// The names in the file are those of the protocol, and each leads to the number that the driver reads.
#[test]
fn every_object_type_has_its_number_and_its_kind() {
    let unit = "unit = \"none\"\nrange = [0, 1]";
    let states = "range = [1, 2]";
    for (name, number, kind, rest) in [
        ("analog-input", ObjectType::ANALOG_INPUT, "number", unit),
        ("analog-output", ObjectType::ANALOG_OUTPUT, "number", unit),
        ("analog-value", ObjectType::ANALOG_VALUE, "number", unit),
        ("binary-input", ObjectType::BINARY_INPUT, "boolean", ""),
        ("binary-output", ObjectType::BINARY_OUTPUT, "boolean", ""),
        ("binary-value", ObjectType::BINARY_VALUE, "boolean", ""),
        (
            "multi-state-input",
            ObjectType::MULTI_STATE_INPUT,
            "multistate",
            states,
        ),
        (
            "multi-state-output",
            ObjectType::MULTI_STATE_OUTPUT,
            "multistate",
            states,
        ),
        (
            "multi-state-value",
            ObjectType::MULTI_STATE_VALUE,
            "multistate",
            states,
        ),
        (
            "characterstring-value",
            ObjectType::CHARACTERSTRING_VALUE,
            "text",
            "",
        ),
    ] {
        let point = "\n[[points]] # note";
        let text = set(point, "object_type", &format!("object_type = {name:?}"));
        let text = set_in(&text, point, "kind", &format!("kind = {kind:?}\n{rest}"));
        let configuration = accepted(&text);
        let address = configuration.site().points()[5].source.address;
        let number = u16::try_from(number.to_raw()).unwrap();
        assert_eq!(address, PointAddress::present_value(number, 6), "{name}");
    }
}

/// What the check takes, the crates that get the values take as well.
#[test]
fn the_driver_the_table_and_the_rule_take_what_the_check_took() {
    let configuration = accepted(&good());
    let site = configuration.site();
    let points = site.points().iter();
    let intake = Intake::new(points.map(|it| it.point.clone()), Clock::system(), 1).unwrap();
    let inputs = site.inputs().iter().cloned();
    site.rule().bind(inputs, &intake.latest_values()).unwrap();

    // Nothing drives the runtime, so the driver never gets to open its port.
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_time()
        .build()
        .unwrap();
    let _context = runtime.enter();
    let driver = kelva_drivers::bacnet::start(
        site.port(),
        site.network().clone(),
        Clock::system(),
        Heartbeat::default(),
    )
    .unwrap();
    let sources = site.points().iter().map(|it| it.source.clone());
    driver.read.watch(sources.collect()).unwrap();
}

/// Somebody prints one into the log by mistake one day. A text under any other key counts as a person's, also one that the
/// file gets tomorrow.
#[test]
fn the_debug_form_of_a_configuration_and_of_its_site_has_no_text_that_a_person_has_written() {
    let of_nobody = "time_zone id interface broadcast address device object_type property kind unit scale library_id \
                     program_key equipment input point device_fault out_of_service path";
    let of_nobody: Vec<_> = of_nobody.split(' ').collect();
    let text = good();
    let texts = text.lines().filter_map(|line| line.split_once(" = \""));
    let written = texts.filter(|(key, _)| !of_nobody.contains(key));
    let written: Vec<_> = written.map(|(_, it)| it.trim_end_matches('"')).collect();
    // The names of the points, one reason, and whoever has confirmed the level table.
    assert_eq!(written.len(), 8);
    let configuration = accepted(&text);
    let site = configuration.site();
    for shown in [
        format!("{configuration:?}"),
        format!("{configuration:#?}"),
        format!("{site:?}"),
        format!("{site:#?}"),
    ] {
        for it in &written {
            assert!(!shown.contains(it), "{it}: {shown}");
        }
        // What an operator looks for is there.
        for it in [
            &point(6).to_string(),
            RULE,
            STATUS,
            "192.0.2.20",
            "America/Chicago",
        ] {
            assert!(shown.contains(it), "{it}: {shown}");
        }
    }
}
