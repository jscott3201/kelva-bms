//! The list for readers: where each device answers, in a file that is there for as long as all of them do.

use std::borrow::Cow;
use std::fmt::Display;
use std::fs::{self, File};
use std::io::{self, ErrorKind, Write};
use std::net::Ipv4Addr;
use std::path::{Path, PathBuf};

use bacnet_transport::bvll::encode_bip_mac;
use serde::{Deserialize, Serialize};

#[cfg(test)]
mod tests;

/// Where a device answers, and as whom.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Deserialize, Serialize)]
pub struct Place {
    /// The address, which all devices of a run share.
    pub address: Ipv4Addr,
    /// The UDP port, which is the device's own.
    pub port: u16,
    /// The device instance.
    pub instance: u32,
}

impl Place {
    /// Its data link address.
    pub fn mac(self) -> [u8; 6] {
        encode_bip_mac(self.address.octets(), self.port)
    }

    /// The reason why a run fails that a device failed. It names the device.
    pub fn failed(self, what: impl Display) -> String {
        let Self {
            address,
            port,
            instance,
        } = self;
        format!("device {instance} at {address}:{port} {what}")
    }
}

/// The file, under another name until it is complete. It goes when this is dropped, because the devices then go too.
#[derive(Debug)]
pub struct List {
    path: PathBuf,
    unfinished: PathBuf,
    file: File,
    is_written: bool,
}

#[derive(Deserialize, Serialize)]
struct Content<'p> {
    devices: Cow<'p, [Place]>,
}

impl List {
    /// The list that will stand at `path`. Its unfinished file is made beside it at once, so that a folder in which
    /// none can be made is found before a device starts. Of several runs that begin together, one gets the list.
    ///
    /// # Errors
    ///
    /// One of the two files is there already, of another kind or from a run that still goes on or was killed, and is
    /// left alone. Or no file can be made there.
    pub fn at(path: PathBuf) -> io::Result<Self> {
        let mut unfinished = path.clone().into_os_string();
        unfinished.push(".unfinished");
        let unfinished = PathBuf::from(unfinished);
        let file = File::create_new(&unfinished).map_err(|error| match error.kind() {
            ErrorKind::AlreadyExists => is_there(&unfinished),
            _ => error,
        })?;
        let list = Self {
            path,
            unfinished,
            file,
            is_written: false,
        };
        // Only now, when no other run can begin or finish a list here. Looked at before, one could come in between.
        if list.path.symlink_metadata().is_ok() {
            return Err(is_there(&list.path));
        }
        Ok(list)
    }

    /// Writes the list in one step: a reader finds all of it or no file.
    ///
    /// # Errors
    ///
    /// The file cannot be written. None is left behind.
    pub fn write(&mut self, devices: &[Place]) -> io::Result<()> {
        let devices = devices.into();
        let mut text = serde_json::to_string_pretty(&Content { devices })?;
        text.push('\n');
        self.file.write_all(text.as_bytes())?;
        fs::rename(&self.unfinished, &self.path)?;
        self.is_written = true;
        Ok(())
    }

    /// The devices, as a reader finds them in the file.
    ///
    /// # Errors
    ///
    /// The file is not there, or is not as it was written.
    pub fn read(&self) -> io::Result<Vec<Place>> {
        let content: Content = serde_json::from_slice(&fs::read(&self.path)?)?;
        Ok(content.devices.into_owned())
    }
}

fn is_there(path: &Path) -> io::Error {
    let what = format!("{path:?} is there already: remove it if no other run needs it");
    io::Error::new(ErrorKind::AlreadyExists, what)
}

impl Drop for List {
    fn drop(&mut self) {
        let left = if self.is_written {
            &self.path
        } else {
            &self.unfinished
        };
        let _ = fs::remove_file(left);
    }
}
