//! A head or a draft that is another one by the time that somebody wants the plan published.

use super::*;

/// A site with two points and a role, and a draft that renames the first point.
fn renamed() -> (Site, DraftRef, PlanToken) {
    let mut site = Site::empty();
    site.head(None, &head("Fan", "Pump"));
    let draft = site.open(1);
    let draft = site.change(draft, &json!([["point", pt(1), { "name": "Blower" }]]));
    let token = site.plan(draft).token;
    (site, draft, token)
}

fn head(one: &str, two: &str) -> Value {
    let points = json!({ pt(1): { "name": one }, pt(2): { "name": two } });
    json!({ "point": points, "role": { "operator": { "rights": ["read"] } } })
}

#[test]
fn a_plan_on_the_present_head_gives_only_the_sections_that_change() {
    let (mut site, draft, token) = renamed();
    let before = site.everything();
    let publish = site.sections_for(&token).unwrap();
    assert_eq!(token.draft, draft);
    assert_eq!((publish.draft, publish.base.number()), (draft, Some(1)));
    let drivers = documents(&head("Blower", "Pump")).into_iter();
    let drivers = drivers.filter(|it| it.section() == Section::Drivers);
    assert_eq!(publish.sections, drivers.collect::<Vec<_>>());
    // Neither the plan nor this has changed anything.
    assert_eq!(site.everything(), before);
    assert_eq!(site.plan(draft).token, token);
}

/// Also when the head now says what the draft wants, or has the row no more.
#[test]
fn a_plan_is_refused_when_the_head_moved_in_a_row_of_the_draft() {
    let mut without = head("Fan", "Pump");
    without["point"] = json!({ pt(2): { "name": "Pump" } });
    for theirs in [head("Exhaust fan", "Pump"), head("Blower", "Pump"), without] {
        let (mut site, draft, token) = renamed();
        site.head(Some(1), &theirs);
        let row = RowId {
            record: "point".to_owned(),
            key: pt(1),
        };
        let mut rows = Listed::default();
        rows.extend([row]);
        let head = Some(2);
        assert_eq!(
            site.sections_for(&token),
            Err(PlanRefused::SameRows { head, rows })
        );
        // It can be planned again, and that plan shows what the head has there.
        let plan = site.plan(draft);
        assert_eq!(plan.token.head.unwrap().revision, 2);
        assert!(plan.rows[0].has_moved());
        // Also when the head says there what the draft wants.
        assert_eq!(plan.rows[0].fields().count(), 1);
        assert_eq!(
            plan.changes_nothing(),
            theirs == self::head("Blower", "Pump")
        );
        let again = site.sections_for(&plan.token);
        if theirs == self::head("Blower", "Pump") {
            assert_eq!(again, Err(PlanRefused::NothingToChange));
            // Now for one of its two rows only.
            let draft = site.change(draft, &json!([["point", pt(2), { "name": "Second pump" }]]));
            assert!(!site.plan(draft).changes_nothing());
        } else {
            assert_eq!(again.unwrap().base.number(), head);
        }
    }
}

/// What each row of the plan says of `name`: which revision the author read, what was there, what the head has, and what
/// the draft would set.
fn three_values(plan: &Plan) -> Vec<(Option<u64>, [Option<&str>; 3])> {
    let rows = plan.rows.iter().map(|row| {
        let of = [&row.read, &row.before, &row.after];
        let of = of.map(|row| row.as_ref().and_then(|row| row["name"].as_str()));
        (row.read_in, of)
    });
    rows.collect()
}

/// Edited, removed and created by somebody else. The row that nobody touched is read in the same revision.
#[test]
fn a_row_that_moved_after_it_was_drafted_shows_its_three_values_also_after_a_second_edit() {
    let three = |one: Value, three: Value| {
        let points = json!({ pt(1): one, pt(2): { "name": "Pump" }, pt(3): three });
        let points = fields(points).into_iter().filter(|(_, row)| !row.is_null());
        json!({ "point": Value::Object(points.collect()) })
    };
    let named = |name: &str| json!({ "name": name });
    for (theirs, now) in [
        (
            three(named("Exhaust fan"), named("Valve")),
            [Some("Exhaust fan"), Some("Valve")],
        ),
        (three(Value::Null, named("Valve")), [None, Some("Valve")]),
    ] {
        let mut site = Site::empty();
        site.head(None, &three(named("Fan"), Value::Null));
        let draft = site.open(1);
        let changes = json!([
            ["point", pt(1), named("Blower")],
            ["point", pt(2), named("Second pump")],
            ["point", pt(3), named("Damper")],
        ]);
        let draft = site.change(draft, &changes);
        site.head(Some(1), &theirs);
        let expected = |first| {
            vec![
                (Some(1), [Some("Fan"), now[0], Some(first)]),
                (Some(1), [Some("Pump"), Some("Pump"), Some("Second pump")]),
                (Some(1), [None, now[1], Some("Damper")]),
            ]
        };
        let plan = site.plan(draft);
        assert_eq!(three_values(&plan), expected("Blower"));
        let moved = plan.rows.iter().map(PlannedRow::has_moved);
        assert_eq!(moved.collect::<Vec<_>>(), [true, false, true]);
        // It blocks nothing.
        assert!(site.sections_for(&plan.token).is_ok());

        // Whoever goes on has read the new head, and still made the first change from the old one.
        let draft = site.change(draft, &json!([["point", pt(1), named("Big blower")]]));
        assert_eq!(three_values(&site.plan(draft)), expected("Big blower"));

        // Until both are taken back and made again.
        let draft = site.take_back(draft, 4);
        let draft = site.take_back(draft, 1);
        let draft = site.change(draft, &json!([["point", pt(1), named("Big blower")]]));
        let plan = site.plan(draft);
        assert_eq!(
            three_values(&plan)[0],
            (Some(2), [now[0], now[0], Some("Big blower")])
        );
        assert!(!plan.rows[0].has_moved());
    }
}

/// The author has not touched the field, and whoever accepts the plan has to see that it goes back.
#[test]
fn a_field_that_somebody_else_has_changed_is_shown_when_the_draft_undoes_it() {
    let points =
        |name: &str, unit: &str| json!({ "point": { pt(1): { "name": name, "unit": unit } } });
    let mut site = Site::empty();
    site.head(None, &points("Fan", "DEG_C"));
    let draft = site.open(1);
    let edit = json!([["point", pt(1), { "name": "Blower", "unit": "DEG_C" }]]);
    let draft = site.change(draft, &edit);
    site.head(Some(1), &points("Fan", "DEG_F"));
    let row = site.plan(draft).rows[0].to_string();
    let expected = format!(
        "~ changed point \"{}\", \"Fan\"\n    \
         Somebody has changed this row since it was read in the site revision 1:\n    \
         name: was \"Fan\", is \"Fan\" -> \"Blower\"\n    \
         unit: was \"DEG_C\", is \"DEG_F\" -> \"DEG_C\"\n",
        pt(1)
    );
    assert_eq!(row, expected);
}

/// Somebody has published another one, and then what was there before. Nobody's change would be undone.
#[test]
fn a_row_that_is_again_as_it_was_read_has_not_moved() {
    let (mut site, draft, _) = renamed();
    site.head(Some(1), &head("Exhaust fan", "Pump"));
    site.head(Some(2), &head("Fan", "Pump"));
    let plan = site.plan(draft);
    assert_eq!(
        three_values(&plan),
        [(Some(1), [Some("Fan"), Some("Fan"), Some("Blower")])]
    );
    assert!(!plan.rows[0].has_moved());
}

/// The plan reads the changes in another way than a page of them does, and is as strict.
#[test]
fn a_draft_that_is_altered_has_no_plan_and_is_not_published() {
    let long = "x".repeat(300);
    for (sets, what) in [
        ("key = ''".to_owned(), "key"),
        (format!("key = '{long}'"), "the length of a text"),
        ("ordinal = 2".to_owned(), "ordinal"),
        ("read_in = -1".to_owned(), "read_in"),
        ("before = '{ \"name\":\"Fan\"}'".to_owned(), "before"),
        ("after = '[]'".to_owned(), "after"),
    ] {
        let (mut site, draft, token) = renamed();
        let does =
            format!("PRAGMA ignore_check_constraints = ON; UPDATE model_draft_change SET {sets}");
        crate::revision::tests::by_hand(&site.folder, &does);
        let altered = PlanRefused::Draft(DraftRefused::Altered(what));
        assert_eq!(site.planned(draft), Err(altered.clone()), "{sets}");
        // The digest is another one, unless there is none.
        let refused = site.sections_for(&token).unwrap_err();
        let is_found = refused == altered || refused == PlanRefused::OtherChanges;
        assert!(is_found, "{sets}: {refused:?}");
    }
}

#[test]
fn a_plan_goes_on_a_head_that_moved_in_other_rows() {
    let (mut site, _, token) = renamed();
    site.head(Some(1), &head("Fan", "Second pump"));
    let publish = site.sections_for(&token).unwrap();
    assert_eq!(publish.base.number(), Some(2));
    let both = documents(&head("Blower", "Second pump"));
    assert_eq!(publish.sections.len(), 1);
    assert!(both.contains(&publish.sections[0]));
}

/// No row is in both. Each is right on the head that it was planned on, and not with the other one.
#[test]
fn a_change_that_is_not_valid_on_the_new_head_is_refused_though_no_row_is_shared() {
    let roles = json!({ "operator": { "rights": ["read"] } });
    let gives = json!([["grant", gt(1), grant(Some("operator"))]]);
    let removes = json!([["role", "operator", null]]);
    for (changes, theirs, is_drafted) in [
        (gives, json!({}), true),
        (
            removes,
            json!({ "role": roles, "grant": { gt(1): grant(Some("operator")) } }),
            false,
        ),
    ] {
        let mut site = Site::empty();
        site.head(None, &json!({ "role": roles }));
        let draft = site.open(1);
        let draft = site.change(draft, &changes);
        let plan = site.plan(draft);
        assert!(plan.findings.is_empty(), "{plan}");
        assert!(site.sections_for(&plan.token).is_ok());
        site.head(Some(1), &theirs);
        let Err(PlanRefused::NotValid { head, findings }) = site.sections_for(&plan.token) else {
            panic!("it was not refused");
        };
        assert_eq!(head, Some(2));
        assert_eq!(
            codes(&findings),
            [format!("grant \"{}\", role leads_nowhere", gt(1))]
        );
        assert_eq!(are_drafted(&findings), [is_drafted]);
    }
}

/// The head has not moved, and the edit is of a row that the plan does not have.
#[test]
fn a_draft_that_was_edited_after_its_plan_is_refused_at_its_publish() {
    let (mut site, draft, token) = renamed();
    let publish = site.sections_for(&token).unwrap();
    let edited = site.change(draft, &json!([["point", pt(2), { "name": "Second pump" }]]));
    let moved = DraftRefused::Moved {
        given: draft.revision,
        present: edited.revision,
    };
    assert_eq!(
        site.sections_for(&token),
        Err(PlanRefused::Draft(moved.clone()))
    );
    // Also when the sections were made before the edit. Then the revision is given up with it.
    let checked_by = crate::revision::Build {
        node_version: "0.2.0".to_owned(),
        pins: BTreeMap::new(),
    };
    let publication = crate::revision::Publication {
        base: &publish.base,
        at_utc_us: crate::revision::micros(kelva_base::clock::Clock::system().now().civil()),
        publisher: &kelva_base::redacted::Personal::new("J. Meyer".to_owned()),
        summary: "Fan renamed",
        checked_by: &checked_by,
        sections: &publish.sections,
    };
    let answer = site.writer.change(|change| {
        let digests = revision::publish(change, &publication).unwrap();
        published(change, publish.draft, &digests)
    });
    assert_eq!(refused(answer), moved);
    let head = site.writer.read(revision::head_record).unwrap().unwrap();
    assert_eq!(head.digests.revision(), 1);
    let plan = site.plan(edited);
    assert_eq!(plan.rows.len(), 2);
    assert!(site.sections_for(&plan.token).is_ok());
}

#[test]
fn a_plan_made_before_the_first_revision_goes_by_the_same_rules() {
    for (theirs, is_shared) in [(pt(1), true), (pt(2), false)] {
        let mut site = Site::empty();
        let draft = site.open(1);
        let draft = site.change(draft, &json!([["point", pt(1), { "name": "Fan" }]]));
        let token = site.plan(draft).token;
        assert_eq!(token.head, None);
        assert_eq!(site.sections_for(&token).unwrap().base.number(), None);
        site.head(None, &json!({ "point": { theirs: { "name": "Pump" } } }));
        let answer = site.sections_for(&token);
        if is_shared {
            assert!(matches!(answer, Err(PlanRefused::SameRows { .. })));
        } else {
            assert_eq!(answer.unwrap().base.number(), Some(1));
        }
    }
}

#[test]
fn a_plan_on_a_head_that_this_site_does_not_have_is_refused() {
    let (mut site, _, token) = renamed();
    let on = |revision, digest| PlanToken {
        head: Some(HeadRef { revision, digest }),
        ..token
    };
    let digest = token.head.unwrap().digest;
    let other = site.sections_for(&on(1, Digest::of(b"another site")));
    assert_eq!(other, Err(PlanRefused::OtherHead(1)));
    let never = Unreadable::NeverPublished(9);
    assert_eq!(
        site.sections_for(&on(9, digest)),
        Err(PlanRefused::Unreadable(never))
    );
    // The one that it was made on is gone by now.
    site.head(Some(1), &head("Fan", "Second pump"));
    let gone = "DELETE FROM model_revision WHERE number = 1";
    crate::revision::tests::by_hand(&site.folder, gone);
    let part = revision::Part::Row;
    let altered = Unreadable::Altered { revision: 1, part };
    assert_eq!(
        site.sections_for(&token),
        Err(PlanRefused::Unreadable(altered))
    );
}

#[test]
fn a_draft_that_is_discarded_has_no_plan_and_is_not_published() {
    let (mut site, draft, token) = renamed();
    site.discard(draft);
    let closed = PlanRefused::Draft(DraftRefused::NotOpen(State::Discarded));
    assert_eq!(site.planned(draft), Err(closed.clone()));
    assert_eq!(site.sections_for(&token), Err(closed));
}

/// Whoever publishes with the sections of one head on another one is refused there, and asks again.
#[test]
fn sections_that_were_made_for_an_older_head_are_not_published() {
    let (mut site, _, token) = renamed();
    let publish = site.sections_for(&token).unwrap();
    site.head(Some(1), &head("Fan", "Second pump"));
    let late = publish_on(&mut site.writer, publish.base.number(), &publish.sections);
    assert!(matches!(
        late,
        Err(ChangeError::NotStored(
            revision::NotPublished::HeadMoved { .. }
        ))
    ));
    let publish = site.sections_for(&token).unwrap();
    assert!(publish_on(&mut site.writer, publish.base.number(), &publish.sections).is_ok());
}
