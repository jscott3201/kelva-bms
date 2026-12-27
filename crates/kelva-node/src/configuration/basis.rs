//! What tells whether a point is still bound to the same thing as before.

use kelva_base::digest::Digest;
use kelva_base::id::PointId;
use kelva_model::canonical;
use kelva_model::record::{ChangeClass, DEVICE, FieldClass, POINT, Record};
use kelva_model::rows::{Fields, RowId, SiteRows};
use serde_json::Value;

/// One digest of all that `point` is bound to: every field of the class [`ChangeClass::BindingBasis`] in its row and in the
/// row of its device, each with its name. The model declares which these are, so one that joins the class counts here too.
///
/// While it is the same, the values of the point come from the same thing. An address and a name are no part of it.
/// `None` when `rows` lacks one of the two, because then nobody can say what the point is bound to.
#[must_use]
pub fn binding_basis(rows: &SiteRows, point: PointId) -> Option<Digest> {
    let row = |record: Record, key: String| {
        let record = record.name().to_owned();
        rows.get(&RowId { record, key })
    };
    let of_point = row(POINT, point.to_string())?;
    let device = of_point.get("device")?.as_str()?;
    let of_device = row(DEVICE, device.to_owned())?;
    let basis = [basis_in(POINT, of_point), basis_in(DEVICE, of_device)];
    let basis = canonical::write(&Value::from_iter(basis)).ok()?;
    Some(Digest::of(basis.as_bytes()))
}

/// The name of the record with those fields of its row. One that is not there is left out.
fn basis_in(record: Record, row: &Fields) -> (String, Value) {
    let basis = FieldClass::Configured(ChangeClass::BindingBasis);
    let fields = record.fields().iter().filter(|field| field.class == basis);
    let fields =
        fields.filter_map(|field| Some((field.name.to_owned(), row.get(field.name)?.clone())));
    (record.name().to_owned(), fields.collect())
}
