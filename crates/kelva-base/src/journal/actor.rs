//! Who acted.

use std::error::Error;
use std::fmt;
use std::str::FromStr;

use serde_json::{Map, Value as Json};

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

const PERSON: &str = "person";
const AGENT: &str = "agent";
const APPLICATION: &str = "application";
const NODE_SERVICE: &str = "node_service";
const AT_THE_DEVICE: &str = "at_the_device";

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

    /// The text that a table of another crate keeps of who did something: a JSON object with the
    /// [words](Self::words) that there are. [`ActorWords::from_stored`] reads it.
    #[must_use]
    pub fn to_stored(&self) -> String {
        self.words().stored()
    }

    /// The columns `actor_kind` to `actor_known`, in the order of the table.
    pub(super) fn columns(&self) -> [Value<'_>; 7] {
        let mut sponsor = None;
        let (kind, id, name, known) = match &self.who {
            Who::Person { id, name } => {
                let id = Some(id.to_string());
                (PERSON, id, Some(name.as_str()), Some(SIGNED_IN))
            }
            Who::PersonAsNamed(name) => (PERSON, None, Some(name.as_str()), Some(GIVEN)),
            Who::Agent {
                id,
                name,
                sponsor: person,
            } => {
                sponsor = person.map(|person| person.to_string());
                let id = Some(id.to_string());
                (AGENT, id, Some(name.as_str()), Some(SIGNED_IN))
            }
            Who::Application { id, name } => {
                let id = Some(id.to_string());
                (APPLICATION, id, Some(name.as_str()), Some(SIGNED_IN))
            }
            Who::Service { service, id } => {
                let id = Some(id.to_string());
                (NODE_SERVICE, id, Some(service.name()), Some(OWN))
            }
            Who::AtTheDevice => (AT_THE_DEVICE, None, None, None),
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

    /// The actor of these [columns](Self::columns). `None` when they are not those of any actor that this build knows.
    pub(super) fn of_columns(columns: &[Value<'_>; 7]) -> Option<Self> {
        let [kind, id, name, sponsor, session, origin, known] = columns.each_ref().map(Value::text);
        let name = name.map(Name::new).transpose().ok()?;
        let who = match (kind?, id, name, known) {
            (PERSON, Some(id), Some(name), Some(SIGNED_IN)) => Who::Person {
                id: id.parse().ok()?,
                name,
            },
            (PERSON, None, Some(name), Some(GIVEN)) => Who::PersonAsNamed(name),
            (AGENT, Some(id), Some(name), Some(SIGNED_IN)) => Who::Agent {
                id: id.parse().ok()?,
                name,
                sponsor: sponsor.map(str::parse).transpose().ok()?,
            },
            (APPLICATION, Some(id), Some(name), Some(SIGNED_IN)) => Who::Application {
                id: id.parse().ok()?,
                name,
            },
            (NODE_SERVICE, Some(id), Some(name), Some(OWN)) => Who::Service {
                service: NodeService::called(name.as_str())?,
                id: id.parse().ok()?,
            },
            (AT_THE_DEVICE, None, None, None) => Who::AtTheDevice,
            _ => return None,
        };
        let actor = Self {
            who,
            session: session.map(Mark::new).transpose().ok()?,
            origin: origin.map(Mark::new).transpose().ok()?,
        };
        // Nothing of the columns is left out, such as a sponsor of somebody who is no agent.
        (actor.columns() == *columns).then_some(actor)
    }
}

/// An [`Actor`] in the words in which the journal has one.
///
/// Its debug form does not show the name.
#[derive(Clone, PartialEq, Eq)]
pub struct ActorWords {
    /// `person`, `agent`, `application`, `node_service` or `at_the_device`.
    pub kind: String,
    /// The id. There is none for a person whose name the caller gave and for somebody at the device.
    pub id: Option<String>,
    /// The name of that moment. It is somebody's text: show it as data.
    pub name: Option<String>,
    /// The id of the person whose agent it was.
    pub sponsor: Option<String>,
    /// The id of the session or the token.
    pub session: Option<String>,
    /// Where the call came from.
    pub origin: Option<String>,
    /// How the node knows it: `signed_in`, `given_by_caller` or `own`. There is none for somebody at the device.
    pub known: Option<String>,
}

impl ActorWords {
    /// The most bytes that [`Actor::to_stored`] gives, for whoever looks at the length before the text: those of an
    /// agent whose name has 256 quotation marks are some 900.
    pub const LONGEST_STORED: usize = 1024;

    /// Reads what [`Actor::to_stored`] has written.
    ///
    /// # Errors
    ///
    /// [`NotAnActor`] for every other text: when nobody can be like that, and also when it says the same in another
    /// form. Somebody has altered it then.
    pub fn from_stored(text: &str) -> Result<Self, NotAnActor> {
        if text.len() > Self::LONGEST_STORED {
            return Err(NotAnActor);
        }
        // The error of the reader can repeat a part of the text, and a name is in it.
        let words: Map<String, Json> = serde_json::from_str(text).map_err(|_| NotAnActor)?;
        let word = |name| words.get(name).and_then(Json::as_str).map(str::to_owned);
        let words = Self {
            kind: word("kind").unwrap_or_default(),
            id: word("id"),
            name: word("name"),
            sponsor: word("sponsor"),
            session: word("session"),
            origin: word("origin"),
            known: word("known"),
        };
        // Whatever else is in the text is not in this one.
        if words.can_be() && words.stored() == text {
            Ok(words)
        } else {
            Err(NotAnActor)
        }
    }

    fn stored(&self) -> String {
        // By their names, which is the order of the map in every build.
        let words = [
            ("id", self.id.as_deref()),
            ("kind", Some(&*self.kind)),
            ("known", self.known.as_deref()),
            ("name", self.name.as_deref()),
            ("origin", self.origin.as_deref()),
            ("session", self.session.as_deref()),
            ("sponsor", self.sponsor.as_deref()),
        ];
        let words = words.into_iter();
        let words = words.filter_map(|(name, word)| Some((name.to_owned(), word?.into())));
        Json::Object(words.collect()).to_string()
    }

    /// Whether these are the words of some [`Actor`].
    fn can_be(&self) -> bool {
        let id = self.id.as_deref();
        let is_named = self.name.as_deref().is_some_and(|it| Name::new(it).is_ok());
        let is_who = match (&*self.kind, self.known.as_deref()) {
            ("person", Some(SIGNED_IN)) => is_named && id.is_some_and(is_id::<PersonId>),
            ("person", Some(GIVEN)) => is_named && id.is_none(),
            ("agent", Some(SIGNED_IN)) => is_named && id.is_some_and(is_id::<AgentId>),
            ("application", Some(SIGNED_IN)) => is_named && id.is_some_and(is_id::<ApplicationId>),
            ("node_service", Some(OWN)) => is_named && id.is_some_and(is_id::<ServiceId>),
            ("at_the_device", None) => self.name.is_none() && id.is_none(),
            _ => false,
        };
        let sponsor = self.sponsor.as_deref();
        let has_sponsor = |id| self.kind == "agent" && is_id::<PersonId>(id);
        let mut marks = [&self.session, &self.origin].into_iter().flatten();
        is_who && sponsor.is_none_or(has_sponsor) && marks.all(|it| Mark::new(it).is_ok())
    }
}

fn is_id<T: FromStr>(text: &str) -> bool {
    text.parse::<T>().is_ok()
}

/// A text is not what [`Actor::to_stored`] gives of anybody. The error does not repeat it, because a name can be in it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NotAnActor;

impl fmt::Display for NotAnActor {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("the text says of nobody who it was")
    }
}

impl Error for NotAnActor {}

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
