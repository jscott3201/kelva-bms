//! The settings register: every value of the node that a site may want to tune, declared once.
//!
//! A [`Declaration`] says all there is to know of a setting: what stands in it and in which [bounds](ValueType), what the
//! node ships with, where it may be set, who may change it and which note explains it. The register is one table, in
//! `settings/register.rs`, and [`ALL`] has every row of it. A row is added by the issue that builds what reads the setting,
//! so that none is declared that nothing reads. The types of value, the scopes and the words for the safer direction come
//! the same way, with the first setting that needs them.
//!
//! # Reading one
//!
//! Whoever reads a setting names its [`Setting`], such as [`SERVICE_STALL_LIMIT`], and gets a duration, a count or a text:
//!
//! ```
//! use std::time::Duration;
//! use kelva_base::settings::SERVICE_STALL_LIMIT;
//!
//! const STALL_LIMIT: Duration = SERVICE_STALL_LIMIT.default();
//! assert_eq!(STALL_LIMIT, Duration::from_secs(30));
//! ```
//!
//! Only the register makes one, so nothing reads a setting that is not declared:
//!
//! ```compile_fail,E0451
//! use kelva_base::settings::{SERVICE_RESTART_COUNT, Setting};
//!
//! let _ = Setting { default: 100_u32, declaration: SERVICE_RESTART_COUNT.declaration() };
//! ```
//!
//! Before v0.4 (AIO-1272) nobody can change a setting on a node that runs, so a reader takes the default. The one exception
//! is the time zone of the site, which comes from the node file and the head revision.
//!
//! # A value from outside
//!
//! A file and the API name a setting by its key, as a text. [`by_key`] finds the declaration, and [`Declaration::check`]
//! says whether a value may stand there. One that may not is [refused](Refused). It is never moved to the nearest one that
//! may, because a person who asked for ten minutes has to learn that it is not ten minutes.
//!
//! ```
//! use std::time::Duration;
//! use kelva_base::settings::{Place, by_key};
//!
//! let ceiling = by_key("supervision.service.back_off_ceiling")?;
//! let ten_minutes = Duration::from_secs(600).into();
//! assert_eq!(ceiling.check(Place::Node, ten_minutes)?, ten_minutes);
//! let refused = ceiling.check(Place::Part("api"), ten_minutes).unwrap_err();
//! assert_eq!(refused.code(), "setting_out_of_bounds");
//! assert_eq!(
//!     refused.to_string(),
//!     "supervision.service.back_off_ceiling has to be from 1 s to 60 s for the part api"
//! );
//! # Ok::<(), kelva_base::settings::Refused>(())
//! ```
//!
//! # A field that is left out
//!
//! It does not compile, so a setting without bounds, without a word for the safer direction or without its note cannot
//! be declared. This one can:
//!
//! ```
//! use kelva_base::settings::{
//!     Changed, Declaration, Figure, Group, SaferDirection, Scope, TakesEffect, ValueType,
//! };
//!
//! const DOORS: Declaration = Declaration {
//!     key: "example.doors",
//!     value: ValueType::Count(Figure { default: 2, lowest: 1, highest: 9, fixed_floor: None, narrower: &[] }),
//!     unit: None,
//!     safer_direction: SaferDirection::Lower,
//!     widens_remote_reach: false,
//!     always_an_authority_change: false,
//!     scopes: &[Scope::Site],
//!     personal: false,
//!     group: Group::Commissioning,
//!     changed: Changed::Operated,
//!     takes_effect: TakesEffect::AtOnce,
//!     owning_note: "docs/design/settings-and-rights.md",
//! };
//! ```
//!
//! And without its bounds, its direction or its note, each a step of one line from the one above, it does not:
//!
//! ```compile_fail,E0063
//! # use kelva_base::settings::{
//! #     Changed, Declaration, Figure, Group, SaferDirection, Scope, TakesEffect, ValueType,
//! # };
//! const DOORS: Declaration = Declaration {
//!     key: "example.doors",
//!     value: ValueType::Count(Figure { default: 2, fixed_floor: None, narrower: &[] }),
//! #   unit: None,
//!     safer_direction: SaferDirection::Lower,
//! #   widens_remote_reach: false,
//! #   always_an_authority_change: false,
//! #   scopes: &[Scope::Site],
//! #   personal: false,
//! #   group: Group::Commissioning,
//! #   changed: Changed::Operated,
//! #   takes_effect: TakesEffect::AtOnce,
//!     owning_note: "docs/design/settings-and-rights.md",
//! };
//! ```
//!
//! ```compile_fail,E0063
//! # use kelva_base::settings::{
//! #     Changed, Declaration, Figure, Group, SaferDirection, Scope, TakesEffect, ValueType,
//! # };
//! const DOORS: Declaration = Declaration {
//!     key: "example.doors",
//!     value: ValueType::Count(Figure { default: 2, lowest: 1, highest: 9, fixed_floor: None, narrower: &[] }),
//! #   unit: None,
//! #   widens_remote_reach: false,
//! #   always_an_authority_change: false,
//! #   scopes: &[Scope::Site],
//! #   personal: false,
//! #   group: Group::Commissioning,
//! #   changed: Changed::Operated,
//! #   takes_effect: TakesEffect::AtOnce,
//!     owning_note: "docs/design/settings-and-rights.md",
//! };
//! ```
//!
//! ```compile_fail,E0063
//! # use kelva_base::settings::{
//! #     Changed, Declaration, Figure, Group, SaferDirection, Scope, TakesEffect, ValueType,
//! # };
//! const DOORS: Declaration = Declaration {
//!     key: "example.doors",
//!     value: ValueType::Count(Figure { default: 2, lowest: 1, highest: 9, fixed_floor: None, narrower: &[] }),
//! #   unit: None,
//!     safer_direction: SaferDirection::Lower,
//! #   widens_remote_reach: false,
//! #   always_an_authority_change: false,
//! #   scopes: &[Scope::Site],
//! #   personal: false,
//! #   group: Group::Commissioning,
//! #   changed: Changed::Operated,
//! #   takes_effect: TakesEffect::AtOnce,
//! };
//! ```
//!
//! What the compiler does not see is refused by a test over the whole register: two settings with one key, a default
//! outside of its bounds and the like.
//!
//! The design is the settings and rights note, `docs/design/settings-and-rights.md` (AIO-548).

mod group;
mod refused;
mod register;
mod value;

use std::fmt;

pub use group::Group;
pub use refused::Refused;
pub use register::*;
pub use value::{Characters, Count, Figure, FixedFloor, Narrower, Text, Value, ValueType, Wording};

/// A setting of the register, for whoever reads it. `V` is what it is read as: a [duration](std::time::Duration), a
/// [`Count`] or a [`Text`].
#[derive(Clone, Copy, Debug)]
pub struct Setting<V: 'static> {
    declaration: &'static Declaration,
    default: V,
}

impl<V: Copy> Setting<V> {
    /// The value that the node ships with. Until somebody can set another one it is the value of every node, but for the
    /// time zone of the site.
    #[must_use]
    pub const fn default(&self) -> V {
        self.default
    }

    /// Its key, for a file or a record. Code that means the setting names the setting.
    #[must_use]
    pub const fn key(&self) -> &'static str {
        self.declaration.key
    }

    /// All that is declared of it.
    #[must_use]
    pub const fn declaration(&self) -> &'static Declaration {
        self.declaration
    }
}

/// All that is declared of a setting. One by itself declares nothing: only a row of the register does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Declaration {
    /// Its one name in a file, a record and the API: words in snake case with a dot between them. It is never given to
    /// another setting, also when this one is gone.
    pub key: &'static str,
    /// What stands in it, the shipped value, and the bounds.
    pub value: ValueType,
    /// The unit of a figure that has a physical one, by its code in the unit register of `kelva-points`. `None` for a
    /// duration, a count of things and a text.
    pub unit: Option<&'static str>,
    /// Which way is safer.
    pub safer_direction: SaferDirection,
    /// Whether a change can widen what may be done from outside of the site. Such a change is never made from a remote
    /// session.
    pub widens_remote_reach: bool,
    /// Whether every change of it is an authority change although its group is no [safety
    /// group](Group::is_a_safety_group). In a safety group every change is one anyway, and this is `false`.
    pub always_an_authority_change: bool,
    /// Where it may be set: at places of the box or at places of the site, never at both.
    pub scopes: &'static [Scope],
    /// Whether a person may set it for themselves.
    pub personal: bool,
    /// Its settings group, which says who may change it.
    pub group: Group,
    /// How a change of it comes about.
    pub changed: Changed,
    /// When a change of it counts.
    pub takes_effect: TakesEffect,
    /// The design note that explains it, as a path from the root of the repository.
    pub owning_note: &'static str,
}

impl Declaration {
    /// Whether `value` may be set at `place`. When it may, this gives the same value back.
    ///
    /// The register knows a part of the node only when it has [narrower bounds](Figure::narrower). So whoever takes the
    /// name of a part from outside makes sure first that the node has one of that name: any other name has the bounds of
    /// the setting.
    ///
    /// Whether a text means something is not asked here. That a site is in a time zone which nobody knows is found by
    /// whoever looks the zone up.
    ///
    /// # Errors
    ///
    /// Any [`Refused`] but [`Refused::Unknown`].
    pub fn check<'v>(
        &'static self,
        place: Place<'_>,
        value: Value<'v>,
    ) -> Result<Value<'v>, Refused> {
        if !self.scopes.contains(&place.scope()) {
            return Err(Refused::ScopeNotAllowed(self));
        }
        match (&self.value, value) {
            (ValueType::Duration(figure), Value::Duration(it)) if value::is_in_whole_ms(it) => {
                figure.check(self, place, it)?;
            }
            (ValueType::Count(figure), Value::Count(it)) => figure.check(self, place, it)?,
            (ValueType::Text(wording), Value::Text(it)) if wording.takes(it) => {}
            _ => return Err(Refused::WrongType(self)),
        }
        Ok(value)
    }
}

/// The declaration of the setting with this key, for a file or the API. Code names the [`Setting`].
///
/// # Errors
///
/// [`Refused::Unknown`] when no setting has it. The refusal does not have the key, so whoever asked names it in the answer,
/// escaped: a file with many keys is refused as a whole, and a person has to learn which one is wrong.
pub fn by_key(key: &str) -> Result<&'static Declaration, Refused> {
    let mut all = ALL.iter().copied();
    all.find(|it| it.key == key).ok_or(Refused::Unknown)
}

/// Which way a setting is safer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SaferDirection {
    /// Down.
    Lower,
    /// It has no order. Every change counts as one to the less safe side.
    None,
}

/// A kind of place at which a setting may be set.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scope {
    /// The whole node. It is a scope of the box.
    Node,
    /// One part of the node. It is a scope of the box.
    Part,
    /// The whole site.
    Site,
    /// One deployment of a program, on the site.
    Deployment,
}

/// With an article, for a sentence.
impl fmt::Display for Scope {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Node => "the node",
            Self::Part => "a part of the node",
            Self::Site => "the site",
            Self::Deployment => "a deployment",
        })
    }
}

/// A place at which somebody sets a setting.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place<'a> {
    /// The whole node.
    Node,
    /// The part of the node that the journal calls so, such as `api` or `event_recorder`.
    Part(&'a str),
    /// The whole site.
    Site,
    /// A deployment. Which one it is changes nothing for a check.
    Deployment,
}

impl Place<'_> {
    /// What kind of place it is.
    #[must_use]
    pub const fn scope(self) -> Scope {
        match self {
            Self::Node => Scope::Node,
            Self::Part(_) => Scope::Part,
            Self::Site => Scope::Site,
            Self::Deployment => Scope::Deployment,
        }
    }
}

/// How a change of a setting comes about.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Changed {
    /// With a site revision that is published.
    Configured,
    /// At once, with a record of who did it.
    Operated,
}

/// When a change of a setting counts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TakesEffect {
    /// While the node runs: from the next time that it is read, or once its reader has the new site revision.
    AtOnce,
    /// When the instance of the rule or the sequence is started again.
    AtTheNextStartOfTheInstance,
}

#[cfg(test)]
mod tests;
