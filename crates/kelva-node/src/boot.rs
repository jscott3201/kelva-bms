//! Which run of the machine's boot clock this is.

use std::fs;
use std::path::Path;
use std::process;
use std::time::{SystemTime, UNIX_EPOCH};

use kelva_points::command::{BootId, NotABootId};

/// Where Linux says it. It is another one after each start of the machine.
pub const OF_LINUX: &str = "/proc/sys/kernel/random/boot_id";

/// A run of the boot clock.
#[derive(Debug, PartialEq, Eq)]
pub struct Boot {
    pub id: BootId,
    /// Whether the machine has named it. Otherwise this start has a run of its own, and the claims from before it
    /// are released. Nothing can tell then how long they may go on.
    pub is_of_machine: bool,
}

/// The run that the file at `path` names, or a new one when there is no such name.
///
/// # Errors
///
/// [`NotABootId`] never happens: the name that is made here is one.
pub fn boot(path: &Path) -> Result<Boot, NotABootId> {
    let named = fs::read_to_string(path).ok();
    if let Some(Ok(id)) = named.map(|it| BootId::new(it.trim())) {
        return Ok(Boot {
            id,
            is_of_machine: true,
        });
    }
    let since = SystemTime::now().duration_since(UNIX_EPOCH);
    let since = since.unwrap_or_default().as_nanos();
    let id = BootId::new(&format!("start-{since}-{}", process::id()))?;
    Ok(Boot {
        id,
        is_of_machine: false,
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used, reason = "a failed unwrap fails the test")]
mod tests {
    use super::*;

    #[test]
    fn the_name_that_the_machine_gives_is_taken_without_its_line_end() {
        let name = format!("kelva-node-boot-{}", process::id());
        let path = std::env::temp_dir().join(name);
        let run = |text: &str| {
            fs::write(&path, text).unwrap();
            boot(&path).unwrap()
        };
        let first = run("run-of-the-machine-1\n");
        assert_eq!(first.id.as_str(), "run-of-the-machine-1");
        assert!(first.is_of_machine);
        assert_eq!(run("run-of-the-machine-1\n"), first);
        for bad in ["", "\n", "two words", &"x".repeat(65)] {
            assert!(!run(bad).is_of_machine, "{bad:?}");
        }
        fs::remove_file(&path).unwrap();
    }

    /// Two starts that had one name would take the time of one for that of the other.
    #[test]
    fn each_start_is_a_run_of_its_own_where_the_machine_names_none() {
        let nowhere = Path::new("/nowhere/boot_id");
        let (first, second) = (boot(nowhere).unwrap(), boot(nowhere).unwrap());
        assert!(!first.is_of_machine);
        assert_ne!(first.id, second.id);
    }

    #[test]
    #[cfg(target_os = "linux")]
    fn linux_names_one_run_for_every_process() {
        let first = boot(Path::new(OF_LINUX)).unwrap();
        assert!(first.is_of_machine);
        assert_eq!(boot(Path::new(OF_LINUX)).unwrap(), first);
    }
}
