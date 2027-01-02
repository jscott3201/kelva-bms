//! The forms of the format's ids, names and roles. The length of each is the caller's.

/// Who can have said something, so that no person's name slips in. A person and a reviewer have a number as well.
pub const ROLES: [&str; 9] = [
    "building_schedule",
    "site_record",
    "tenant_contact",
    "operator",
    "technician",
    "booking_system",
    "control_system",
    "weather_service",
    "example",
];

fn is_lower_or_digit(byte: u8) -> bool {
    byte.is_ascii_lowercase() || byte.is_ascii_digit()
}

/// Whether `text` is one or more parts with one `mark` between two, each of one or more bytes that `is` takes.
fn in_parts(text: &str, mark: char, is: fn(u8) -> bool) -> bool {
    let mut parts = text.split(mark);
    parts.all(|part| !part.is_empty() && part.bytes().all(is))
}

/// Lower-case letters and digits with single hyphens between them.
pub fn is_id(text: &str) -> bool {
    in_parts(text, '-', is_lower_or_digit)
}

/// Lower-case words with single underscores between them.
pub fn is_fact_name(text: &str) -> bool {
    text.starts_with(|ch: char| ch.is_ascii_lowercase()) && in_parts(text, '_', is_lower_or_digit)
}

/// The name of a class without its prefix, such as `Outside_Damper`.
pub fn is_class(text: &str) -> bool {
    let is_letter_or_digit = |byte: u8| byte.is_ascii_alphanumeric();
    text.starts_with(|ch: char| ch.is_ascii_uppercase()) && in_parts(text, '_', is_letter_or_digit)
}

pub fn is_equipment_class(text: &str) -> bool {
    let name = text.strip_prefix("brick:").or(text.strip_prefix("oco:"));
    name.is_some_and(is_class)
}

/// A point of a dictionary: a class, and where that has several a second part, such as `Speed_Sensor__Supply_Fan`.
pub fn is_point(text: &str) -> bool {
    match text.split_once("__") {
        Some((class, part)) => is_class(class) && (is_class(part) || is_fact_name(part)),
        None => is_class(text),
    }
}

pub fn is_digest(text: &str) -> bool {
    let digits = text.strip_prefix("sha256:").unwrap_or_default();
    let is_hex = |byte: u8| matches!(byte, b'0'..=b'9' | b'a'..=b'f');
    digits.len() == 64 && digits.bytes().all(is_hex)
}

/// A DOI or a web address. Its characters are looked at as in every text for people.
pub fn is_dataset(text: &str) -> bool {
    let after_a_doi = || {
        let number = text.strip_prefix("doi:").unwrap_or(text);
        let (digits, rest) = number.strip_prefix("10.")?.split_once('/')?;
        let is_registrant = digits.bytes().all(|byte| byte.is_ascii_digit());
        ((4..=9).contains(&digits.len()) && is_registrant).then_some(rest)
    };
    let address = text.strip_prefix("https://");
    let address = address.or(text.strip_prefix("http://"));
    let is_refused = |ch: char| ch.is_whitespace() || ch == '\\';
    let rest = address.or_else(after_a_doi);
    rest.is_some_and(|rest| !rest.is_empty() && !rest.contains(is_refused))
}

/// A path and no name: from a root, a home or a drive, with a backslash, or with a part that is empty, `.` or `..`.
pub fn is_path(text: &str) -> bool {
    text.starts_with('~')
        || text.contains('\\')
        || text.contains(":/")
        || text.split('/').any(|part| matches!(part, "" | "." | ".."))
}

pub fn is_role(text: &str) -> bool {
    let number = text.strip_prefix("person-");
    let number = number.or(text.strip_prefix("reviewer-"));
    let is_number = |digits: &str| {
        let is_from_one = digits.starts_with(|ch: char| matches!(ch, '1'..='9'));
        is_from_one && digits.bytes().all(|byte| byte.is_ascii_digit())
    };
    ROLES.contains(&text) || number.is_some_and(is_number)
}
