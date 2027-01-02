//! That a section is read whole or not at all, whatever somebody has done to its parts.

mod between;
mod bounds;
mod damage;
mod form;
mod later;
mod random;

use kelva_base::store::{ChangeError, StoreError, Writer};
use serde_json::{Value, json};

use super::*;
use crate::document::tests::texts;
use crate::draft::{DraftRefused, tests::Site};
use crate::plan::tests::{RULES, gt, pt};
use crate::revision::tests::hand::Hand;
use crate::revision::tests::{everything, publish_on};
use crate::revision::{self, Base};
use crate::tests::declared;

/// The name of the part that a record with this key is in.
fn part_of(key: &str) -> PartName {
    PartName::of_key(key)
}

/// The `drivers` section with points of these keys and names.
fn drivers<'a>(points: impl IntoIterator<Item = (String, &'a str)>) -> SectionDocument {
    let points = points.into_iter();
    let points = points.map(|(key, name)| (key, json!({ "name": name })));
    let points: serde_json::Map<String, Value> = points.collect();
    let document = match points.is_empty() {
        true => json!({}),
        false => json!({ "point": points }),
    };
    SectionDocument::of(declared::RECORDS, Section::Drivers, &document).unwrap()
}

/// The `access` section with a role, and with this grant.
fn access(grant: Option<&str>) -> SectionDocument {
    let mut document = json!({ "role": { "operator": { "rights": ["read"] } } });
    if let Some(grant) = grant {
        document["grant"] = json!({ grant: { "right": "publish" } });
    }
    SectionDocument::new(Section::Access, &document).unwrap()
}

/// The name of a point that is no id, so that it is in the part `_`.
const NAMED: &str = "AHU-1 fan";

/// A site with four revisions:
///
/// 1. Four points, each in a part of its own, a grant and a role.
/// 2. The third point and the grant are gone, and their parts with them.
/// 3. The first point has another name.
/// 4. The second one too.
fn site() -> Site {
    let mut site = Site::empty();
    let points = |one, two| {
        let all = [(pt(1), one), (pt(2), two), (NAMED.to_owned(), "Fan 4")];
        all.into_iter()
    };
    let third = [(pt(3), "Fan 3")];
    let first = drivers(points("Fan 1", "Fan 2").chain(third));
    for (base, sections) in [
        (None, vec![first, access(Some(&gt(1)))]),
        (
            Some(1),
            vec![drivers(points("Fan 1", "Fan 2")), access(None)],
        ),
        (Some(2), vec![drivers(points("Blower", "Fan 2"))]),
        (Some(3), vec![drivers(points("Blower", "Pump"))]),
    ] {
        publish_on(&mut site.writer, base, &sections).unwrap();
    }
    site
}

/// The text of the part with this one point.
fn point(key: &str, name: &str) -> String {
    json!({ "point": { key: { "name": name } } }).to_string()
}

/// What nothing but the refusal of a publish comes out of.
fn refused(refusal: NotPublished) -> Result<Digests, ChangeError<NotPublished>> {
    Err(ChangeError::NotStored(refusal))
}

fn read(writer: &mut Writer, revision: u64) -> Result<revision::Revision, Unreadable> {
    writer.read(|moment| revision::read(moment, revision))
}
