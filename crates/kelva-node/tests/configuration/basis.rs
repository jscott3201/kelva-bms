//! What a point is bound to: when the digest of that changes, and when it does not.
//!
//! A test with a whole start needs a file that differs in one field alone, and no file that the node takes does so in three
//! of them: only one `property` can be a point, the `kind` goes with the type of the object, and a file has one device, so
//! a point with another `device` needs another id for that one too. These three are tested only here.

use std::collections::BTreeSet;

use kelva_base::digest::Digest;
use kelva_base::id::kind;
use kelva_model::record::{ChangeClass, DEVICE, FieldClass, POINT, Record};
use kelva_model::rows::{Fields, RowId, SiteRows};
use kelva_node::configuration::{binding_basis, rows_of};
use serde_json::json;

use crate::fixture::{accepted, good, id};

/// The status of the fan, which is the second point of the file.
fn status() -> RowId {
    row(POINT, id::<kind::Point>(2).to_string())
}

fn device(number: u16) -> RowId {
    row(DEVICE, id::<kind::Device>(number).to_string())
}

fn row(record: Record, key: String) -> RowId {
    let record = record.name().to_owned();
    RowId { record, key }
}

/// The rows of a site where a second device differs from the first in nothing but its id.
fn site() -> SiteRows {
    let mut rows = rows_of(accepted(&good()).site()).unwrap();
    rows.insert(device(2), rows[&device(1)].clone());
    rows
}

/// The digest for the status, after `edit` of the row.
fn after(row: &RowId, edit: impl FnOnce(&mut Fields)) -> Option<Digest> {
    let mut rows = site();
    edit(rows.get_mut(row).unwrap());
    binding_basis(&rows, id(2))
}

/// It walks over what the model declares. So a field that joins the class and is left out of the digest fails here.
#[test]
fn each_field_that_the_model_declares_as_binding_basis_changes_the_digest_and_no_other_field_does()
{
    let own = after(&status(), |_| {}).unwrap();
    let mut seen = BTreeSet::from([own]);
    for (record, row) in [(POINT, status()), (DEVICE, device(1))] {
        for field in record.fields() {
            let name = field.name;
            let another = match name {
                "device" => json!(id::<kind::Device>(2).to_string()),
                _ => json!("another"),
            };
            let changed = after(&row, |row| drop(row.insert(name.to_owned(), another)));
            let absent = after(&row, |row| drop(row.remove(name)));
            if field.class != FieldClass::Configured(ChangeClass::BindingBasis) {
                assert_eq!([changed, absent], [Some(own); 2], "{name}");
                continue;
            }
            assert!(seen.insert(changed.unwrap()), "{name}");
            // Without its device nobody can say what the point is bound to.
            let is_new = absent.is_none_or(|it| seen.insert(it));
            assert!(is_new && absent.is_none() == (name == "device"), "{name}");
        }
    }
}

#[test]
fn two_values_that_change_places_are_another_basis() {
    let own = after(&status(), |_| {});
    let in_one_row = after(&status(), |row| {
        let [one, other] = ["object_type", "property"].map(|it| row[it].clone());
        row.extend([("object_type".into(), other), ("property".into(), one)]);
    });
    assert_ne!(in_one_row, own);
    let mut rows = site();
    let [one, other] = [(status(), "object_instance"), (device(1), "instance")];
    let [first, second] = [&one, &other].map(|(row, name)| rows[row][*name].clone());
    for ((row, name), value) in [(one, second), (other, first)] {
        rows.get_mut(&row).unwrap().insert(name.to_owned(), value);
    }
    assert_ne!(binding_basis(&rows, id(2)), own);
}

#[test]
fn a_point_without_a_row_or_without_the_row_of_its_device_has_no_basis() {
    assert_eq!(binding_basis(&site(), id::<kind::Point>(77)), None);
    for missing in [status(), device(1)] {
        let mut rows = site();
        rows.remove(&missing).unwrap();
        assert_eq!(binding_basis(&rows, id(2)), None);
    }
}
