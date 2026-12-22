//! Who acted.

use std::error::Error;
use std::fmt;

use serde::{Deserialize, Serialize};

use super::bytes::Value;
use super::service::NodeService;
use crate::id::{AgentId, ApplicationId, PersonId, ServiceId};
use crate::text::{can_be_seen, is_unsafe};

/// Who acted, as an entry keeps it: the name is the one of that moment, and nobody has to look it up later.
///
/// [`session`](Self::session) and [`origin`](Self::origin) are `None` where there is none.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Actor {
    /// Who.
    pub who: Who,
    /// The id of the session or the token with which the call came. Never the secret of either.
    pub session: Option<Mark>,
    /// Where the call came from.
    pub origin: Option<Mark>,
}

/// Who acted, and how the node knows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Who {
    /// A person who is signed in.
    Person {
        /// The person.
        id: PersonId,
        /// What the person was called then.
        name: Name,
    },
    /// Somebody of whom the node knows only the name that the caller gave. There is no id.
    PersonAsNamed(Name),
    /// An agent, by its token.
    Agent {
        /// The agent.
        id: AgentId,
        /// What it was called then.
        name: Name,
        /// The person whose agent it was. `None` for one that stands alone.
        sponsor: Option<PersonId>,
    },
    /// An application outside the node, by its token.
    Application {
        /// The application.
        id: ApplicationId,
        /// What it was called then.
        name: Name,
    },
    /// The node itself. Nobody asked for the act.
    Service {
        /// The part of the node.
        service: NodeService,
        /// The id that this site [has for it](NodeService::id).
        id: ServiceId,
    },
    /// Somebody at the device. Nobody knows who.
    AtTheDevice,
}

/// Without a session and an origin.
impl From<Who> for Actor {
    fn from(who: Who) -> Self {
        Self {
            who,
            session: None,
            origin: None,
        }
    }
}

const SIGNED_IN: &str = "signed_in";
const GIVEN: &str = "given_by_caller";
const OWN: &str = "own";

impl Actor {
    /// The same in the words of the journal, for a table of another crate that says who did something.
    #[must_use]
    pub fn words(&self) -> ActorWords {
        let words = self.columns().map(Value::into_text);
        let [kind, id, name, sponsor, session, origin, known] = words;
        ActorWords {
            // It is never missing.
            kind: kind.unwrap_or_default(),
            id,
            name,
            sponsor,
            session,
            origin,
            known,
        }
    }

    /// The columns `actor_kind` to `actor_known`, in the order of the table.
    pub(super) fn columns(&self) -> [Value<'_>; 7] {
        let mut sponsor = None;
        let (kind, id, name, known) = match &self.who {
            Who::Person { id, name } => {
                let id = Some(id.to_string());
                ("person", id, Some(name.as_str()), Some(SIGNED_IN))
            }
            Who::PersonAsNamed(name) => ("person", None, Some(name.as_str()), Some(GIVEN)),
            Who::Agent {
                id,
                name,
                sponsor: person,
            } => {
                sponsor = person.map(|person| person.to_string());
                let id = Some(id.to_string());
                ("agent", id, Some(name.as_str()), Some(SIGNED_IN))
            }
            Who::Application { id, name } => {
                let id = Some(id.to_string());
                ("application", id, Some(name.as_str()), Some(SIGNED_IN))
            }
            Who::Service { service, id } => {
                let id = Some(id.to_string());
                ("node_service", id, Some(service.name()), Some(OWN))
            }
            Who::AtTheDevice => ("at_the_device", None, None, None),
        };
        [
            kind.into(),
            id.into(),
            name.into(),
            sponsor.into(),
            self.session.as_ref().map(Mark::as_str).into(),
            self.origin.as_ref().map(Mark::as_str).into(),
            known.into(),
        ]
    }
}

/// An [`Actor`] in the words in which the journal has one. Another table keeps it whole, as the JSON of this type, in
/// which what is missing is left out.
///
/// Its debug form does not show the name.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ActorWords {
    /// `person`, `agent`, `application`, `node_service` or `at_the_device`.
    pub kind: String,
    /// The id. There is none for a person whose name the caller gave and for somebody at the device.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// The name of that moment. It is somebody's text: show it as data.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// The id of the person whose agent it was.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sponsor: Option<String>,
    /// The id of the session or the token.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub session: Option<String>,
    /// Where the call came from.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub origin: Option<String>,
    /// How the node knows it: `signed_in`, `given_by_caller` or `own`. There is none for somebody at the device.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub known: Option<String>,
}

/// Without the name, because this goes into the log.
impl fmt::Debug for ActorWords {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ActorWords")
            .field("kind", &self.kind)
            .field("id", &self.id)
            .field("known", &self.known)
            .finish_non_exhaustive()
    }
}

/// What somebody or something is called: at most 256 bytes, with a character that can be seen and none that is
/// [unsafe](is_unsafe).
///
/// It is somebody's text: show it as data. Its debug form does not show it.
#[derive(Clone, PartialEq, Eq)]
pub struct Name(Box<str>);

impl Name {
    /// Takes `raw` as a name.
    ///
    /// # Errors
    ///
    /// [`NotKept::Name`] when it is longer than 256 bytes, when nothing in it can be seen, or when it has an unsafe
    /// character. Nothing is replaced here: whoever takes the name from outside does that.
    pub fn new(raw: &str) -> Result<Self, NotKept> {
        if raw.len() <= 256 && can_be_seen(raw) && !raw.contains(is_unsafe) {
            Ok(Self(raw.into()))
        } else {
            Err(NotKept::Name)
        }
    }

    /// The name.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// Without the name, because this goes into the log.
impl fmt::Debug for Name {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Name({} bytes)", self.0.len())
    }
}

/// The name of a session, a token or an origin: 1 to 64 visible ASCII characters.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mark(Box<str>);

impl Mark {
    /// Takes `raw` as it is.
    ///
    /// # Errors
    ///
    /// [`NotKept::Mark`] when it is empty, too long, or holds anything but visible ASCII characters.
    pub fn new(raw: &str) -> Result<Self, NotKept> {
        let is_visible = raw.bytes().all(|byte| byte.is_ascii_graphic());
        if (1..=64).contains(&raw.len()) && is_visible {
            Ok(Self(raw.into()))
        } else {
            Err(NotKept::Mark)
        }
    }

    /// The text.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// A text that an entry does not keep of an actor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NotKept {
    /// It is no [`Name`].
    Name,
    /// It is no [`Mark`].
    Mark,
}

impl fmt::Display for NotKept {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Name => "the name of an actor has at most 256 bytes, something that can be seen and no unsafe character",
            Self::Mark => "the name of a session or an origin has 1 to 64 visible ASCII characters",
        })
    }
}

impl Error for NotKept {}
