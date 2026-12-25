//! Whose a site revision is by the body of an entry whose hash is right.

use kelva_base::digest::Digest;
use kelva_base::journal::NodeService;

use super::*;
use crate::draft::entry::says;
use crate::revision::ChangedBy;

#[test]
fn a_body_that_no_publication_writes_makes_a_revision_nobodys() {
    let mut site = Site::empty();
    let other = site.publish(&[("pt_1", "Fan")]);
    let revision = site.publish(&[("pt_1", "Blower")]);
    let is = revision.digest().to_string();
    let was = other.digest().to_string();
    let file = Digest::of(b"the node file");
    let which = file.to_string();
    let (long, short) = (which.clone() + "0", &which[1..]);
    let by_file = |file: Value| json!({ "site_revision": 2, "digest": is, "node_file": file });
    let by_person =
        |number: Value, digest: Value| json!({ "site_revision": number, "digest": digest });
    let nobody = ChangedBy::NobodyCanSay;
    let the_file = Some(NodeService::NodeFile);
    for (service, body, expected) in [
        (the_file, by_file(json!(which)), ChangedBy::NodeFile(file)),
        (
            None,
            by_person(json!(2), json!(is)),
            ChangedBy::SomebodyElse,
        ),
        (
            Some(NodeService::Node),
            by_person(json!(2), json!(is)),
            ChangedBy::SomebodyElse,
        ),
        // Whose it is and which file go together.
        (the_file, by_person(json!(2), json!(is)), nobody),
        (None, by_file(json!(which)), nobody),
        (Some(NodeService::Node), by_file(json!(which)), nobody),
        (None, by_file(Value::Null), nobody),
        // No digest of a file.
        (the_file, by_file(Value::Null), nobody),
        (the_file, by_file(json!("")), nobody),
        (the_file, by_file(json!(long)), nobody),
        (the_file, by_file(json!(short)), nobody),
        (the_file, by_file(json!(which.to_uppercase())), nobody),
        (the_file, by_file(json!([which])), nobody),
        // Another revision, by its number or by its digest alone.
        (None, by_person(json!(1), json!(is)), nobody),
        (None, by_person(json!(2), json!(was)), nobody),
        (None, by_person(json!("2"), json!(is)), nobody),
        (None, by_person(json!(2.5), json!(is)), nobody),
        (None, by_person(Value::Null, json!(is)), nobody),
        (None, by_person(json!(2), Value::Null), nobody),
        (
            the_file,
            json!({ "site_revision": 1, "digest": is, "node_file": which }),
            nobody,
        ),
        (
            the_file,
            json!({ "site_revision": 2, "digest": was, "node_file": which }),
            nobody,
        ),
        (None, json!({}), nobody),
        (None, json!([]), nobody),
        (None, json!("body"), nobody),
    ] {
        assert_eq!(
            says(service, &body.to_string(), &revision),
            expected,
            "{service:?} {body}"
        );
    }
    let whole = by_person(json!(2), json!(is)).to_string();
    for body in ["", "body", &whole[1..], &whole[..whole.len() - 1]] {
        assert_eq!(says(None, body, &revision), nobody, "{body}");
    }
}
