//! How much memory a publish takes with the publisher at work. `plan/tests/size.rs` says how that is measured.

use super::*;
use crate::plan::tests::size::{edited_rows_with_the_longest_keys, section};
use crate::section::Section;

/// Somebody else publishes another section while the subsystem is asked, so all of it is worked out once more. The draft is
/// the heaviest that is known for that.
#[test]
#[ignore = "it measures, and checks only that there are two rounds"]
fn memory_of_a_publish_that_needs_its_second_round() {
    let (site, draft) = edited_rows_with_the_longest_keys();
    let file = site.folder.file();
    let publishes: Does = Box::new(move || {
        let meaning = section(Section::Model, "point_meaning", 1, r#"{"class":"Fan"}"#);
        publish_on(&mut writer(file), Some(1), &[meaning]).unwrap();
    });
    let (part, asked) = meanwhile(vec![publishes]);
    let plan = willing(&site).plan(draft.id).unwrap().plan.token;
    let published = publisher(&site, vec![part]).publish(&Request {
        plan,
        by: PublishedBy::Actor(&site.by().actor),
        summary: "Fans renamed",
        operation: None,
    });
    assert_eq!(published.map(|it| it.revision.revision()), Ok(3));
    assert_eq!(asked.load(Ordering::SeqCst), 2);
}
