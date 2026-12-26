//! What a start of the node would do with a node file, said before one. It is the second half of `kelva-node --check`.
//!
//! It takes the steps of a start that come before that is counted, through the same functions as the start: the tables of the
//! store are compared, the head is [read](crate::head::read), and what the head is to be is
//! [worked out](crate::head::work_out). So a refusal has the words of the start, and what would be published has those that
//! the start has for the log. A start can still be refused for what nobody knows before it, as when the disk is full.
//!
//! # What it leaves alone
//!
//! It stores nothing and takes no lock, so it answers beside a node that runs. It only [looks](Look) at the store, and for
//! that it has to be the user whose file it is, or root. Anybody else could leave a log and an index there that the node may
//! not write to. For the same reason it does not look at a store that its owner may not write to. And it does not open a file
//! that is empty, because SQLite would delete the log beside it.
//!
//! # What it knows
//!
//! | It finds | It says |
//! | --- | --- |
//! | rows of the head that the start refuses, a table or a file that is not this node's, a damaged file | [a start is refused](Outlook::Refused) |
//! | a store that is busy, or that it may not read | [nobody knows](Outlook::NotKnown), and why |
//! | no answer to who has set the time zone, where the start would be refused without one | [nobody knows](Outlook::NotKnown): the start asks again |
//! | the journal of a program that was killed in the middle of a change | [nobody knows](Outlook::NotKnown): a start takes that change back first |
//! | no store | what the first start publishes, or that its folder is missing |
//! | a log beside a store that is empty or not there | [nobody knows](Outlook::NotKnown), and that no node is to start: it would not be refused, and what the log has would be lost |
//!
//! **It reads and compares the site and nothing else,** and says so. A start also journals whether the allow list, the level
//! table and the commands per minute are others than at the last one. That is no change of the site, and nobody may take the
//! answer for one about them. A start also reads the end of the journal, its own counter and the ledger of the claims, and
//! can be refused for what is wrong there.
//!
//! A restore that was cut off refuses every start as well, and there is none yet. Its record is to be looked for before
//! anything else here ("The last step of a restore on a stopped node").
//!
//! The design is the configuration and identity note, `docs/design/configuration-identity.md` (AIO-17), "The node settings
//! file is kept small" and "Restore".

use std::fmt;
use std::fs;
use std::io::ErrorKind;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

use kelva_base::store::{InTheWay, Look, ReadTables, StoreError};
use kelva_base::time_zone::TimeZone;
use kelva_model::revision::Unreadable;
use kelva_model::rows::HeadNotRead;
use rustix::fs::{Access, access};
use rustix::process::geteuid;
use tokio::runtime::Builder;

use crate::configuration::Configuration;
use crate::head::{self, NoHead, ZoneStays, ignored_zone_in_words};
use crate::node::{NO_LONGER, StartFailed, TABLES};

/// What a start would do with a node file that has passed its own check.
#[derive(Debug)]
pub enum Outlook {
    /// It takes the file, as far as anybody can know that before it.
    Takes(Takes),
    /// It is refused, for this reason.
    Refused(StartFailed),
    /// Nobody can say. This is why, in words for a person.
    NotKnown(String),
}

/// What a start makes of the site when it takes the file.
#[derive(Debug)]
pub struct Takes {
    /// Where the store is, or will be.
    store: PathBuf,
    is_there: bool,
    /// The site revision that there is. `None` while the site has none.
    head: Option<u64>,
    /// One line for each change.
    changes: Vec<String>,
    zone: TimeZone,
    /// Why the time zone of the file is not used, when it is not.
    ignored_zone: Option<String>,
}

impl Takes {
    /// The time zone that the site has after that start, whoever has set it.
    #[must_use]
    pub const fn zone(&self) -> &TimeZone {
        &self.zone
    }

    /// One line for each change of the site, as the log of that start has them.
    #[must_use]
    pub fn changes(&self) -> &[String] {
        &self.changes
    }
}

impl fmt::Display for Outlook {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Takes(takes) => takes.fmt(f),
            Self::Refused(why) => why.fmt(f),
            Self::NotKnown(why) => f.write_str(why),
        }
    }
}

impl fmt::Display for Takes {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let store = &self.store;
        match self.head {
            None if self.is_there => write!(
                f,
                "The store {store:?} has no site yet. The first start publishes it:"
            )?,
            None => write!(
                f,
                "There is no store {store:?} yet. The first start makes it and publishes the site:"
            )?,
            Some(head) if self.changes.is_empty() => write!(
                f,
                "A start would change nothing of the site. Its revision {head} says the same."
            )?,
            Some(head) => write!(
                f,
                "A start would change this of the site, which is at revision {head}:"
            )?,
        }
        for change in &self.changes {
            write!(f, "\n  {change}")?;
        }
        if let Some(ignored) = &self.ignored_zone {
            write!(f, "\nNot of the file: {ignored}.")?;
        }
        if self.is_there {
            f.write_str(
                "\nOnly the site was read and compared. Whether the allow list, the level table, the commands per minute or a \
                 setting of the node itself is another one than at the last start, this check does not say. If something \
                 else in the store is damaged, a start can still be refused.",
            )?;
        }
        Ok(())
    }
}

/// What a start would do with this file, by what the store that it names has now.
///
/// It takes some milliseconds, and the time of [a question](crate::head::LONGEST_QUESTION) when nobody can say who has set
/// the time zone. Another program that keeps the store to itself holds it up for five seconds.
#[must_use]
pub fn look_ahead(file: &Configuration) -> Outlook {
    let runtime = match Builder::new_current_thread().enable_time().build() {
        Ok(runtime) => runtime,
        Err(error) => return Outlook::NotKnown(not_looked(file.store(), &error)),
    };
    let outlook = runtime.block_on(of(file));
    // A question that was given up has its thread until the process ends.
    runtime.shutdown_background();
    outlook
}

pub(crate) async fn of(file: &Configuration) -> Outlook {
    let path = file.store();
    let is_there = match may_look(path) {
        Ok(is_there) => is_there,
        Err(why) => return Outlook::NotKnown(not_looked(path, &why)),
    };
    let look = Look::at(path);
    let place = match look.place() {
        Ok(place) => place,
        Err(why) => return Outlook::NotKnown(not_looked(path, &why)),
    };
    if !is_there && !place.parent().is_some_and(Path::is_dir) {
        return Outlook::NotKnown(no_folder(path, &place));
    }
    let taken = match look.check(&TABLES, &NO_LONGER) {
        Ok(()) => takes(&look, is_there, file).await,
        Err(why) => Err(StartFailed::Store(why)),
    };
    what_it_means(path, taken, look.in_the_way())
}

/// The steps of the start itself, with the same functions.
pub(crate) async fn takes(
    store: &impl ReadTables,
    is_there: bool,
    file: &Configuration,
) -> Result<Takes, StartFailed> {
    let refused = |why| StartFailed::Head(Box::new(why));
    let head = head::read(store).map_err(refused)?;
    let revision = head.digests().map(|head| head.revision());
    let zone_set = head::who_set_the_zone(store, file, &head).await;
    let wanted = head::work_out(file, head, &zone_set).map_err(refused)?;
    let ignored = wanted.ignored_zone.as_ref();
    Ok(Takes {
        store: file.store().to_owned(),
        is_there,
        head: revision,
        changes: wanted.difference.in_words(),
        ignored_zone: ignored.map(|it| ignored_zone_in_words(it, &zone_set)),
        zone: wanted.zone,
    })
}

fn not_looked(store: &Path, why: &dyn fmt::Display) -> String {
    format!(
        "This check has not looked into the store {store:?}: {why}. So it does not say what a start would change, and what is \
         in the store can still refuse one. Put that right, and check again before you restart the node."
    )
}

/// The service unit of a node can make the folder just before the start, so this refuses nothing.
fn no_folder(store: &Path, place: &Path) -> String {
    let is_link = fs::symlink_metadata(store).is_ok();
    let (because, first) = match is_link {
        // Such a link mostly leads to a disk that is not there now.
        true => (
            format!(": it is a link to {place:?}"),
            "If that is on a disk that is missing now, the store can be there, so bring the disk back first. ",
        ),
        false => (String::new(), ""),
    };
    format!(
        "There is no store {store:?} yet, and no folder for it{because}. A start does not make the folder and is refused \
         without it. {first}With the folder and no store in it, the first start makes the store and publishes the site."
    )
}

/// `bytes` is what the log has.
fn log_alone(store: &Path, bytes: u64, is_there: bool) -> String {
    let what = match is_there {
        true => format!("The store {store:?} is empty"),
        false => format!("The store {store:?} is not there"),
    };
    format!(
        "{what}, but the log beside it has {bytes} bytes: what was stored last, or all of it. Do not start the node. It would \
         begin with an empty store, and what the log has would be lost. Copy the whole folder of the store before you do \
         anything else. Never put an older copy of the store beside this log: the two would be mixed, and nothing would tell."
    )
}

fn journal(store: &Path) -> String {
    format!(
        "This check has not looked into the store {store:?}: a program was killed in the middle of a change to it, and the \
         journal of that change is still beside it. The next start takes the change back first. So this check does not say \
         what a start would change, and what is in the store can still refuse one. Leave the journal where it is: without it \
         the store is damaged."
    )
}

/// Whether there is a store at `path`, or why this process may not look at it.
fn may_look(path: &Path) -> Result<bool, String> {
    let found = match fs::metadata(path) {
        Ok(found) => found,
        Err(error) if matches!(error.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory) => {
            return Ok(false);
        }
        Err(error) => return Err(error.to_string()),
    };
    if !found.is_file() {
        return Err("it is no file".to_owned());
    }
    is_for(found.uid(), geteuid().as_raw())?;
    // Nobody opens one that is empty, so this has to be asked. It is not opened here either: whoever closes a file takes away
    // the locks that its process has on it.
    access(path, Access::READ_OK).map_err(|error| error.to_string())?;
    is_open_to_its_owner(found.mode())?;
    Ok(true)
}

/// Whether the owner of a store with this mode may use it. SQLite gives the mode to the log and the index that it makes for a
/// look. They keep it when somebody changes that of the store, and would refuse the start then.
///
/// It goes by the mode, because root may read and write whatever that is.
pub(crate) fn is_open_to_its_owner(mode: u32) -> Result<(), String> {
    let what = match (mode & 0o400, mode & 0o200) {
        (0, _) => "read",
        (_, 0) => "write to",
        _ => return Ok(()),
    };
    Err(format!(
        "its owner may not {what} it. The node cannot do that either, and a start is refused until that is changed"
    ))
}

/// Whether the user `user` may look at a store that belongs to `owner`.
pub(crate) fn is_for(owner: u32, user: u32) -> Result<(), String> {
    const ROOT: u32 = 0;
    if user == owner || user == ROOT {
        return Ok(());
    }
    let by_whom = match owner {
        ROOT => "root".to_owned(),
        _ => format!("user {owner} or as root"),
    };
    Err(format!(
        "it belongs to user {owner}, and this is user {user}, who could leave files there that the node may not write to; run \
         the check as {by_whom}"
    ))
}

/// What the outcome of the steps for a look says of a start that comes, and what the look has found in its way.
pub(crate) fn what_it_means(
    store: &Path,
    taken: Result<Takes, StartFailed>,
    in_the_way: Option<InTheWay>,
) -> Outlook {
    match in_the_way {
        // Also when a later reading has found the store as it should be.
        Some(InTheWay::LogAlone { bytes, is_there }) => {
            return Outlook::NotKnown(log_alone(store, bytes, is_there));
        }
        Some(InTheWay::Journal) => return Outlook::NotKnown(journal(store)),
        Some(InTheWay::Damage) | None => {}
    }
    let why = match taken {
        Ok(takes) => return Outlook::Takes(takes),
        Err(why) => why,
    };
    let of_the_store = match &why {
        StartFailed::Store(of) => of,
        StartFailed::Head(head) => match &**head {
            NoHead::NotRead(HeadNotRead::Unreadable(Unreadable::Store(of))) => of,
            // The start asks again. Its advice is to do just that, and that is none for somebody whose node runs.
            NoHead::NotWanted {
                zone_stays: Some(ZoneStays::NoAnswer(_)),
                ..
            } => {
                return Outlook::NotKnown(format!(
                    "Nobody can say now whether a start is refused. Check again before you restart the node. A start that \
                     finds the same says: {why}"
                ));
            }
            _ => return Outlook::Refused(why),
        },
        // The steps for a look give no other.
        _ => return Outlook::NotKnown(not_looked(store, &why)),
    };
    match of_the_store {
        StoreError::OtherProgram | StoreError::OtherShape(_) => Outlook::Refused(why),
        StoreError::Sqlite(_) if in_the_way == Some(InTheWay::Damage) => Outlook::Refused(why),
        // The look itself has failed, and a start may find the store as it should be.
        _ => Outlook::NotKnown(not_looked(store, of_the_store)),
    }
}
