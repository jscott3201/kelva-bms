//! Who acted.

use std::error::Error;
use std::fmt;

use serde_json::{Map, Value as Json};

use super::bytes::Value;
use super::service::NodeService;
use crate::id::{AgentId, ApplicationId, PersonId, ServiceId};
use crate::redacted::Personal;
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
    /// Where the call came from. It can be the network address of a person.
    pub origin: Option<Personal<Mark>>,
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
            name: name.map(Personal::new),
            sponsor,
            session,
            origin: origin.map(Personal::new),
            known,
        }
    }

    /// The text that a table of another crate keeps of who did something: a JSON object with the
    /// [words](Self::words) that there are. [`ActorWords::from_stored`] reads it. The name is in it.
    #[must_use]
    pub fn to_stored(&self) -> Personal<String> {
        Personal::new(self.words().stored())
    }

    /// The columns `actor_kind` to `actor_known`, in the order of the table.
    pub(super) fn columns(&self) -> [Value<'_>; 7] {
        let mut sponsor = None;
        let (kind, id, name, known) = match &self.who {
            Who::Person { id, name } => {
                let id = Some(id.to_string());
                (PERSON, id, Some(name.reveal_personal()), Some(SIGNED_IN))
            }
            Who::PersonAsNamed(name) => (PERSON, None, Some(name.reveal_personal()), Some(GIVEN)),
            Who::Agent {
                id,
                name,
                sponsor: person,
            } => {
                sponsor = person.map(|person| person.to_string());
                let id = Some(id.to_string());
                (AGENT, id, Some(name.reveal_personal()), Some(SIGNED_IN))
            }
            Who::Application { id, name } => {
                let id = Some(id.to_string());
                (
                    APPLICATION,
                    id,
                    Some(name.reveal_personal()),
                    Some(SIGNED_IN),
                )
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
            self.origin
                .as_ref()
                .map(|origin| origin.reveal_personal().as_str())
                .into(),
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
                service: NodeService::called(name.reveal_personal())?,
                id: id.parse().ok()?,
            },
            (AT_THE_DEVICE, None, None, None) => Who::AtTheDevice,
            _ => return None,
        };
        let actor = Self {
            who,
            session: session.map(Mark::new).transpose().ok()?,
            origin: origin.map(Mark::new).transpose().ok()?.map(Personal::new),
        };
        // Nothing of the columns is left out, such as a sponsor of somebody who is no agent.
        (actor.columns() == *columns).then_some(actor)
    }
}

/// An [`Actor`] in the words in which the journal has one.
///
/// Its debug form shows neither the name nor where the call came from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ActorWords {
    /// `person`, `agent`, `application`, `node_service` or `at_the_device`.
    pub kind: String,
    /// The id. There is none for a person whose name the caller gave and for somebody at the device.
    pub id: Option<String>,
    /// The name of that moment. It is somebody's text: show it as data.
    pub name: Option<Personal<String>>,
    /// The id of the person whose agent it was.
    pub sponsor: Option<String>,
    /// The id of the session or the token.
    pub session: Option<String>,
    /// Where the call came from.
    pub origin: Option<Personal<String>>,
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
    /// form. Somebody has altered it then. As in the journal, a part of the node has to be a [`NodeService`] that this
    /// build knows by its name.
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
            name: word("name").map(Personal::new),
            sponsor: word("sponsor"),
            session: word("session"),
            origin: word("origin").map(Personal::new),
            known: word("known"),
        };
        // Whatever else is in the text is not in this one.
        if Actor::of_columns(&words.columns()).is_some() && words.stored() == text {
            Ok(words)
        } else {
            Err(NotAnActor)
        }
    }

    /// The part of the node that it was, by its [name](NodeService::name), which stays for good. The id does not say so: a
    /// part whose own one is damaged gets another. `None` for everybody else, also for somebody of the same name.
    #[must_use]
    pub fn service(&self) -> Option<NodeService> {
        let name = raw(&self.name).filter(|_| self.kind == NODE_SERVICE);
        name.and_then(NodeService::called)
    }

    fn stored(&self) -> String {
        // By their names, which is the order of the map in every build.
        let words = [
            ("id", self.id.as_deref()),
            ("kind", Some(&*self.kind)),
            ("known", self.known.as_deref()),
            ("name", raw(&self.name)),
            ("origin", raw(&self.origin)),
            ("session", self.session.as_deref()),
            ("sponsor", self.sponsor.as_deref()),
        ];
        let words = words.into_iter();
        let words = words.filter_map(|(name, word)| Some((name.to_owned(), word?.into())));
        Json::Object(words.collect()).to_string()
    }

    /// The [columns](Actor::columns) of the journal with these words.
    fn columns(&self) -> [Value<'_>; 7] {
        [
            Some(&*self.kind),
            self.id.as_deref(),
            raw(&self.name),
            self.sponsor.as_deref(),
            self.session.as_deref(),
            raw(&self.origin),
            self.known.as_deref(),
        ]
        .map(Value::from)
    }
}

fn raw(word: &Option<Personal<String>>) -> Option<&str> {
    word.as_ref().map(|word| &**word.reveal_personal())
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

/// What somebody or something is called: at most 256 bytes, with a character that can be seen and none that is
/// [unsafe](is_unsafe).
///
/// It is somebody's text: show it as data. Its debug form does not show it, also when it is the name of an agent or an
/// application: a person chose that, and often it has their own in it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Name(Personal<Box<str>>);

impl Name {
    /// Takes `raw` as a name.
    ///
    /// # Errors
    ///
    /// [`NotKept::Name`] when it is longer than 256 bytes, when nothing in it can be seen, or when it has an unsafe
    /// character. Nothing is replaced here: whoever takes the name from outside does that.
    pub fn new(raw: &str) -> Result<Self, NotKept> {
        if raw.len() <= 256 && can_be_seen(raw) && !raw.contains(is_unsafe) {
            Ok(Self(Personal::new(raw.into())))
        } else {
            Err(NotKept::Name)
        }
    }

    /// The name itself, by [the one call](Personal::reveal_personal) that the gate looks for.
    #[must_use]
    pub fn reveal_personal(&self) -> &str {
        self.0.reveal_personal()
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
