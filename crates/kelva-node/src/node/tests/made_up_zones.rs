//! A copy of the operating system's zone data that a test makes. The two test binaries of this package use it too.
//!
//! Every file in it has the rules of Tokyo, so that the offset says which copy a zone comes from.

#![allow(dead_code, reason = "not every one of the three uses all of it")]

use std::fs;
use std::path::{Path, PathBuf};

use kelva_base::time_zone::SystemZones;

/// Releases that are later and earlier than any bundled one.
pub const LATER: &str = "9999a";
pub const EARLIER: &str = "1996a";

/// No operating system has a copy here, so the bundled one answers whatever machine runs the test.
pub fn none() -> SystemZones {
    SystemZones::at("/no/such/folder")
}

/// A folder that is such a copy. Whoever made the folder around it removes it.
pub struct MadeUpZones(pub PathBuf);

impl MadeUpZones {
    /// Of `release`, with a file for each of `zones`. The list of the names in it has `America/Chicago` always.
    pub fn at(folder: PathBuf, release: &str, zones: &[&str]) -> Self {
        let copy = Self(folder);
        copy.is_of(release);
        for zone in zones {
            copy.put(zone, &tokyo());
        }
        copy
    }

    /// The copy says this release from now on.
    pub fn is_of(&self, release: &str) {
        let says = format!("# version {release}\nZ America/Chicago -5:50:36 - LMT 1883\n");
        self.put("tzdata.zi", says.as_bytes());
    }

    /// Puts a file there, and the folders above it.
    pub fn put(&self, file: impl AsRef<Path>, bytes: &[u8]) {
        let path = self.0.join(file);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, bytes).unwrap();
    }

    pub fn zones(&self) -> SystemZones {
        SystemZones::at(&self.0)
    }
}

/// A zone file in which the clocks are 9 hours ahead of UTC and nothing ever changes.
fn tokyo() -> Vec<u8> {
    let mut block = b"TZif2".to_vec();
    block.resize(20, 0);
    // The marks for UTC and for standard time, the leap seconds, the changes, the offsets and the letters.
    for count in [0_u32, 0, 0, 0, 1, 4] {
        block.extend(count.to_be_bytes());
    }
    block.extend(32_400_i32.to_be_bytes());
    block.extend(b"\0\0JST\0");
    [&block[..], &block, b"\nJST-9\n"].concat()
}
