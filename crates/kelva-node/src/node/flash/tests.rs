//! A made-up `/sys` stands for that of Linux, built as its source says. No test has a real eMMC.

use std::fs::Permissions;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::process::Command;
use std::time::{Duration, UNIX_EPOCH};

use kelva_base::clock::SimulatedClock;
use kelva_base::meter::Meter;
use kelva_base::store::Store;
use tokio::time::sleep;

use super::*;
use crate::node::metering::{Metering, figure, tell};
use crate::node::tests::building::{Building, Folder, Log};

/// A box with a store on the second partition of a device.
struct Machine {
    folder: Folder,
    clock: SimulatedClock,
    name: &'static str,
}

impl Machine {
    fn with(name: &'static str) -> Self {
        let clock = SimulatedClock::starting_at(UNIX_EPOCH);
        let folder = Folder::new();
        let it = Self {
            folder,
            clock,
            name,
        };
        fs::write(it.folder.store(), "").unwrap();
        for folder in [it.partition(), it.card(), it.links()] {
            fs::create_dir_all(folder).unwrap();
        }
        fs::write(it.partition().join("partition"), "2\n").unwrap();
        symlink(it.card(), it.device().join("device")).unwrap();
        it.has_the_store_on(&it.partition());
        it
    }

    /// One with an eMMC that has these three bytes: its two estimates, and what it says of its spare blocks.
    fn with_emmc(bytes: &str) -> Self {
        let it = Self::with("mmcblk0");
        let (life_time, pre_eol_info) = bytes.rsplit_once(' ').unwrap();
        it.says("type", "MMC\n");
        it.says("life_time", format!("{life_time}\n"));
        it.says("pre_eol_info", format!("{pre_eol_info}\n"));
        it
    }

    fn system(&self) -> PathBuf {
        self.folder.0.join("sys")
    }

    fn device(&self) -> PathBuf {
        self.system().join("devices/block").join(self.name)
    }

    fn partition(&self) -> PathBuf {
        self.device().join(format!("{}p2", self.name))
    }

    fn card(&self) -> PathBuf {
        self.system().join("devices/card")
    }

    fn links(&self) -> PathBuf {
        self.system().join("dev/block")
    }

    fn says(&self, file: &str, text: impl AsRef<[u8]>) {
        fs::write(self.card().join(file), text).unwrap();
    }

    /// The link to the folder of the device that really has the files of this test.
    fn link(&self) -> PathBuf {
        let number = stat(self.folder.store()).unwrap().st_dev;
        let number = format!("{}:{}", major(number), minor(number));
        self.links().join(number)
    }

    fn has_the_store_on(&self, folder: &Path) {
        let _ = fs::remove_file(self.link());
        symlink(folder, self.link()).unwrap();
    }

    fn wear(&self) -> FlashWear {
        let store = self.folder.store().into();
        FlashWear::as_said_in(Some(self.system()), store, self.clock.clock())
    }

    fn metering(&self) -> (Store, Metering) {
        let store = Store::open(&self.folder.store()).unwrap();
        let clock = self.clock.clock();
        let metering = Metering::of(Meter::new(clock.clone()), &store, clock);
        (store, metering.with(self.wear().into()))
    }
}

/// The figures of an eMMC as the log has them, and whether the flag is up.
fn figures(flash: &Flash) -> (String, bool) {
    assert_eq!(flash.device.as_deref(), Some("mmcblk0"));
    let wear = flash.wear.unwrap();
    let [a, b] = [wear.life_a, wear.life_b].map(figure);
    let spare = figure(wear.pre_end_of_life);
    (format!("{a}, {b}, {spare}"), flash.is_flagged)
}

#[test]
fn an_emmc_says_what_it_has_used_and_one_figure_that_says_its_end_is_near_raises_the_flag() {
    for (bytes, says) in [
        ("0x01 0x02 0x01", "up to 10 %, up to 20 %, normal"),
        ("0x0a 0x09 0x01", "up to 100 %, up to 90 %, normal"),
        ("0x0A 0x01 0x01", "up to 100 %, up to 10 %, normal"),
    ] {
        let machine = Machine::with_emmc(bytes);
        assert_eq!(figures(&machine.wear().look()), (says.into(), false));
    }
    for (bytes, says) in [
        ("0x01 0x01 0x02", "up to 10 %, up to 10 %, warning"),
        ("0x01 0x01 0x03", "up to 10 %, up to 10 %, urgent"),
        ("0x0b 0x01 0x01", "all, up to 10 %, normal"),
        ("0x01 0x0b 0x01", "up to 10 %, all, normal"),
    ] {
        let machine = Machine::with_emmc(bytes);
        assert_eq!(figures(&machine.wear().look()), (says.into(), true));
    }
}

/// An older device has none of them. That is not "no wear".
#[test]
fn a_figure_that_the_device_does_not_define_is_unknown_and_never_no_wear() {
    const NONE: &str = "unknown not_supported";
    for (bytes, says, is_flagged) in [
        ("0x00 0x00 0x00", [NONE; 3], false),
        ("0x00 0x03 0x01", [NONE, "up to 30 %", "normal"], false),
        ("0x00 0x00 0x02", [NONE, NONE, "warning"], true),
        ("0x0b 0x00 0x00", ["all", NONE, NONE], true),
    ] {
        let machine = Machine::with_emmc(bytes);
        let expected = (says.join(", "), is_flagged);
        assert_eq!(figures(&machine.wear().look()), expected);
    }
}

/// Each stands beside a figure that can be read, which stays as it is and keeps its flag.
#[test]
fn nonsense_in_one_file_is_unknown_and_takes_nothing_from_the_other_one() {
    const UNREAD: &str = "unknown not_read";
    let of_two = "|\n|0x01\n|0x01 0x01 0x01\n|0x01  0x01| 0x01 0x01|0x01\t0x01\n|01 01\n|0x1 0x1\n|0x+1 0x+1\n|\
                  0x001 0x1\n|0xg1 0x01\n|1 1\n|0x1 0x1\n\n|0x01 0x01\n0";
    let of_one = "|\n|0x02 0x02\n|02\n|0x2\n|0x+2\n|0x02\n\n|0x04\n|0xff\n|two\n|0x02 | 0x02|0x002";
    let too_long = "0x01 0x01\n".repeat(100_000);
    for text in of_two.split('|').chain([&*too_long]) {
        let machine = Machine::with_emmc("0x01 0x01 0x03");
        machine.says("life_time", text);
        let expected = (format!("{UNREAD}, {UNREAD}, urgent"), true);
        assert_eq!(figures(&machine.wear().look()), expected, "{text:.20?}");
    }
    for text in of_one.split('|').chain([&*too_long]) {
        for (bytes, life_b, flag) in [
            ("0x01 0x0b 0x01", "all", true),
            ("0x01 0x01 0x02", "up to 10 %", false),
        ] {
            let machine = Machine::with_emmc(bytes);
            machine.says("pre_eol_info", text);
            let expected = (format!("up to 10 %, {life_b}, {UNREAD}"), flag);
            assert_eq!(figures(&machine.wear().look()), expected, "{text:.20?}");
        }
    }
    // Nobody has defined one of the two.
    for (bytes, says) in [
        ("0x0c 0x02 0x01", [UNREAD, "up to 20 %", "normal"]),
        ("0x02 0xff 0x01", ["up to 20 %", UNREAD, "normal"]),
    ] {
        let machine = Machine::with_emmc(bytes);
        let expected = (says.join(", "), false);
        assert_eq!(figures(&machine.wear().look()), expected);
    }
}

/// Ways to make a file one that nobody can read.
const SPOILT: [fn(&Path); 3] = [
    |file| fs::remove_file(file).unwrap(),
    |file| {
        fs::set_permissions(file, Permissions::from_mode(0o000)).unwrap();
        if File::open(file).is_ok() {
            eprintln!("not tested: a file without rights, because this process may read each one");
            fs::remove_file(file).unwrap();
        }
    },
    |file| {
        fs::remove_file(file).unwrap();
        fs::create_dir(file).unwrap();
    },
];

/// The figures of an hour ago do not stand in for those that could not be read, and no flash gets better.
#[test]
fn a_file_that_can_no_longer_be_read_leaves_its_figures_unknown_and_the_flag_up() {
    const UNREAD: &str = "unknown not_read";
    for spoil in SPOILT {
        for (bytes, is_flagged) in [
            ("0x0b 0x01 0x01", true),
            ("0x01 0x01 0x02", true),
            ("0x01 0x01 0x01", false),
        ] {
            let machine = Machine::with_emmc(bytes);
            let wear = machine.wear();
            assert_eq!(wear.look().is_flagged, is_flagged);
            for file in ["life_time", "pre_eol_info"] {
                spoil(&machine.card().join(file));
            }
            let says = [UNREAD; 3].join(", ");
            assert_eq!(figures(&wear.look()), (says, is_flagged));
            // A node that starts then has no flag, and says that it knows nothing.
            assert!(!figures(&machine.wear().look()).1);
            spoil(&machine.card().join("type"));
            let flash = wear.look();
            assert_eq!(flash.wear, Err(Reason::NotRead));
            assert_eq!(flash.is_flagged, is_flagged);
            // The device was found, so nobody asks for it any more.
            fs::remove_file(machine.link()).unwrap();
            assert_eq!(wear.look(), flash);
        }
    }
}

#[test]
fn only_an_emmc_has_figures_and_every_other_device_says_why_it_has_none() {
    for (name, kind, reason) in [
        ("nvme0n1", None, Reason::NeedsPrivilege),
        ("mmcblk0", Some("SD\n"), Reason::NotSupported),
        ("mmcblk0", None, Reason::NotRead),
        ("sda", None, Reason::NotSupported),
        // An encrypted volume. What lies below is not looked for.
        ("dm-0", Some("MMC\n"), Reason::NotSupported),
    ] {
        let machine = Machine::with(name);
        machine.says("life_time", "0x0b 0x0b\n");
        machine.says("pre_eol_info", "0x03\n");
        if let Some(kind) = kind {
            machine.says("type", kind);
        }
        for folder in [machine.partition(), machine.device()] {
            machine.has_the_store_on(&folder);
            let expected = Flash {
                device: Some(name.to_owned()),
                wear: Err(reason),
                is_flagged: false,
            };
            assert_eq!(machine.wear().look(), expected);
        }
    }
}

/// It is looked for again each time, so an answer that comes later counts.
#[test]
fn a_device_that_nobody_can_tell_has_no_name_and_no_figures_until_somebody_can() {
    let machine = Machine::with_emmc("0x01 0x01 0x02");
    let [wear, elsewhere] = [machine.wear(), machine.wear()];
    let nobody = |wear| Flash {
        device: None,
        wear: Err(wear),
        is_flagged: false,
    };
    fs::remove_file(machine.link()).unwrap();
    assert_eq!(wear.look(), nobody(Reason::NotSupported));
    symlink(machine.link(), machine.link()).unwrap();
    assert_eq!(wear.look(), nobody(Reason::NotRead));
    machine.has_the_store_on(&machine.device());
    assert!(wear.look().is_flagged);
    fs::remove_file(machine.folder.store()).unwrap();
    assert_eq!(elsewhere.look(), nobody(Reason::NotRead));
    assert!(wear.look().is_flagged);
    let store: Arc<Path> = machine.folder.store().into();
    let not_linux = FlashWear::as_said_in(None, store, machine.clock.clock());
    assert_eq!(not_linux.look(), nobody(Reason::NotOnThisSystem));
}

/// Linux has read the device at its boot. The clock of this node says how long ago that was, also in a node that starts later.
#[tokio::test(start_paused = true)]
async fn the_log_warns_at_the_start_each_hour_and_at_the_end_and_says_how_old_the_figures_are() {
    const MINUTE: Duration = Duration::from_secs(60);
    let log = Log::new();
    let machine = Machine::with_emmc("0x0b 0x02 0x01");
    machine.clock.advance(5 * 60 * MINUTE);
    let (_store, mut metering) = machine.metering();
    let time_passes = async {
        for _ in 0..61 {
            machine.clock.advance(MINUTE);
            sleep(MINUTE).await;
        }
    };
    tokio::select! {
        biased;
        () = time_passes => {}
        never = metering.follow() => match never {},
    }
    fs::remove_file(machine.card().join("life_time")).unwrap();
    machine.clock.advance(60 * MINUTE);
    metering.tell_the_last().await;
    let known = "life_a=\"all\" life_b=\"up to 20 %\" pre_end_of_life=\"normal\"";
    let unread =
        "life_a=\"unknown not_read\" life_b=\"unknown not_read\" pre_end_of_life=\"normal\"";
    let begins =
        "WARN the flash was nearly worn out when the box started part=\"flash\" device=\"mmcblk0\"";
    let lines = [(5, known), (6, known), (7, unread)];
    let lines = lines.map(|(hours, says)| format!("{begins} hours_ago={hours} {says}"));
    assert_eq!(log.with("part=\"flash\""), lines);
}

/// A pipe that nobody writes to stands for a driver that does not come back.
#[test]
fn a_look_that_hangs_leaves_the_figures_unknown_and_the_flag_up() {
    let unknown = "WARN a part does not say what it uses part=\"flash\"";
    let end =
        "WARN the flash was nearly worn out when the box started part=\"flash\" device=\"mmcblk0\"";
    for (bytes, begins) in [("0x01 0x02 0x01", unknown), ("0x0b 0x02 0x01", end)] {
        let log = Log::new();
        let machine = Machine::with_emmc(bytes);
        let (_store, metering) = machine.metering();
        drop(metering.meter.readings(Duration::from_secs(30)));
        let pipe = machine.card().join("life_time");
        fs::remove_file(&pipe).unwrap();
        let made = Command::new("mkfifo").arg(&pipe).status();
        assert!(made.unwrap().success());
        for _ in 0..2 {
            tell(&metering.meter.readings(Duration::from_millis(100)));
        }
        let line = format!("{begins} reason=\"no_answer\"");
        assert_eq!(log.with("part=\"flash\""), [&*line, &*line]);
        // The look can end.
        let both_ends = File::options().read(true).write(true).open(&pipe);
        drop(both_ends.unwrap());
    }
}

/// Only Linux says what it knows of a device, so elsewhere nothing else would notice another file.
#[tokio::test(start_paused = true)]
async fn the_node_asks_about_the_device_with_its_own_store() {
    let (building, node) = Building::with_node().await;
    assert_eq!(*node.node.health.sources.flash.store, *building.store());
    node.end().await;
}

/// Every device that this machine really has, whatever that is.
#[test]
fn on_linux_each_number_of_a_device_leads_to_the_folder_of_the_whole_device() {
    if !cfg!(target_os = "linux") {
        return eprintln!("not tested: the devices of a real system, because this is not Linux");
    }
    let system = Path::new(OF_LINUX);
    let numbers = fs::read_dir(system.join("dev/block")).unwrap();
    for number in numbers.map(|link| link.unwrap().file_name()) {
        let (major, minor) = number.to_str().unwrap().split_once(':').unwrap();
        let number = (major.parse().unwrap(), minor.parse().unwrap());
        let folder = folder_of(system, number).unwrap().unwrap();
        let whole = system.join("block").join(folder.file_name().unwrap());
        assert_eq!(fs::canonicalize(whole).unwrap(), folder, "{number:?}");
    }
}
