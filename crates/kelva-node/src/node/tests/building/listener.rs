//! The socket of a service manager, for a test that reads what its node tells it.

use std::fs;
use std::os::unix::net::UnixDatagram;
use std::path::PathBuf;

use super::Folder;
use crate::node::ServiceManager;

/// What the test itself sends, to fill the socket. No message to systemd is this.
const FILLS: &[u8] = b".";

pub struct Listener {
    path: PathBuf,
    /// `None` while the service manager is away.
    socket: Option<UnixDatagram>,
}

impl Listener {
    pub fn in_folder(folder: &Folder) -> Self {
        let mut listener = Self {
            path: folder.0.join("notify"),
            socket: None,
        };
        listener.comes();
        listener
    }

    /// Who a node is to tell, so that this hears it.
    pub fn manager(&self) -> ServiceManager {
        ServiceManager::named_by(Some(self.path.as_os_str()))
    }

    /// The service manager listens, on a socket that it makes for that.
    pub fn comes(&mut self) {
        let socket = UnixDatagram::bind(&self.path).unwrap();
        socket.set_nonblocking(true).unwrap();
        self.socket = Some(socket);
    }

    /// Takes the socket away.
    pub fn goes(&mut self) {
        self.socket = None;
        fs::remove_file(&self.path).unwrap();
    }

    /// Every message that is there now, and makes room for others.
    pub fn take(&self) -> Vec<String> {
        let mut messages = Vec::new();
        let mut text = [0; 256];
        while let Some(length) = self.socket.as_ref().and_then(|it| it.recv(&mut text).ok()) {
            if text[..length] != *FILLS {
                messages.push(String::from_utf8(text[..length].to_vec()).unwrap());
            }
        }
        messages
    }

    /// Fills the socket, so that not even one byte finds room in it. One sender alone may have used up its own room first.
    pub fn fill(&self) {
        loop {
            let sender = UnixDatagram::unbound().unwrap();
            sender.set_nonblocking(true).unwrap();
            let sends = || sender.send_to(FILLS, &self.path).is_ok();
            if std::iter::repeat_with(sends)
                .take_while(|sent| *sent)
                .count()
                == 0
            {
                return;
            }
        }
    }
}
