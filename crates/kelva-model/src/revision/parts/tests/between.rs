//! What somebody does to the store after the head was read, and before the next revision is written.

use kelva_base::redacted::Personal;

use super::*;
use crate::revision::tests::build;
use crate::revision::{Publication, publish};

/// Publishes `sections` on a head that was read before.
fn publish_over(
    site: &mut Site,
    base: &Base,
    sections: &[SectionDocument],
) -> Result<Digests, ChangeError<NotPublished>> {
    let publication = Publication {
        base,
        at_utc_us: 1_800_000_000_000_000,
        publisher: &Personal::new("J. Meyer".to_owned()),
        summary: "Supply fan renamed",
        checked_by: &build(),
        sections,
    };
    site.writer.change(|change| publish(change, &publication))
}

/// Whether the section stays as it is or comes anew with the same part. Nobody could read the next revision.
#[test]
fn a_part_that_a_new_section_keeps_and_that_is_gone_since_the_head_was_read_refuses_the_publish() {
    let renamed = [(pt(1), "Heater"), (pt(2), "Pump")];
    let named = [(NAMED.to_owned(), "Fan 4")];
    for sections in [vec![], vec![drivers(renamed.into_iter().chain(named))]] {
        let mut site = site();
        let base = site.writer.read(Base::read).unwrap();
        let goes = "DELETE FROM model_section_part WHERE document LIKE '%Pump%'";
        Hand::of(&site.folder).does(goes);
        let stored = everything(&site.folder);
        let part = Part::OfSection(Section::Drivers, part_of(&pt(2)));
        let gone = Unreadable::Altered { revision: 4, part };
        let next = publish_over(&mut site, &base, &sections);
        assert_eq!(next, refused(gone.into()));
        assert_eq!(everything(&site.folder), stored);
    }
}

/// It would be a part of the next revision, which nobody has put there.
#[test]
fn a_part_that_gets_a_later_number_after_the_head_was_read_refuses_the_publish() {
    for text in [Some(point(&pt(3), "Heater")), None] {
        let mut site = site();
        let base = site.writer.read(Base::read).unwrap();
        let name = part_of(&pt(3));
        let hand = Hand::of(&site.folder);
        hand.names(5, "drivers", &name.to_string(), text.as_deref());
        let stored = everything(&site.folder);
        let part = Some((Section::Drivers, name));
        let later = NotPublished::NamedLater { revision: 5, part };
        let next = publish_over(&mut site, &base, &[]);
        assert_eq!(next, refused(later));
        assert_eq!(everything(&site.folder), stored);
    }
}
