//! That a side row whose number is none any more is damage, and no error of the store.

use super::*;

/// Gives the byte that says what the number of the first side row is, or that of the last, this value.
fn retype(folder: &Folder, is_first: bool, says: u8) {
    let root = root_of(folder, "base_journal_subject");
    let mut file = fs::read(folder.file()).unwrap();
    let page = &mut file[root * PAGE..][..PAGE];
    assert_eq!(page[0], 10);
    let number = |page: &[u8], at: usize| usize::from(page[at]) * 256 + usize::from(page[at + 1]);
    // The places of the rows are after the head, and a row begins with its length and that of its own head.
    let place = if is_first { 0 } else { number(page, 3) - 1 };
    let row = number(page, 8 + 2 * place);
    assert_eq!(page[row + 1..][..2], [4, 1]);
    page[row + 2] = says;
    fs::write(folder.file(), file).unwrap();
}

/// Entries of which the third and the fifth have side rows.
fn with_side_rows() -> Folder {
    stored(&[bare(), bare(), full(), bare(), full(), bare()])
}

/// A text or a blob sorts after every number, so it is found at one of the two ends of the table, and the number of its
/// break is the same on every day. With any other value the entry is named that the row was of.
#[test]
fn a_side_row_without_a_number_is_named_and_the_check_comes_to_its_end() {
    let whole = with_side_rows();
    let (below, above) = ((0, None, UNREADABLE), ((1 << 52) + 1, None, UNREADABLE));
    // One other bit each, and then a number with a fraction, a blob and a text of one byte.
    let bits = (0..8).map(|bit| 1 ^ (1 << bit));
    for says in bits.chain([7, 14, 15]) {
        for (is_first, entry) in [(true, 3), (false, 5)] {
            let folder = whole.as_after_a_kill();
            retype(&folder, is_first, says);
            let (found, _) = found_in_steps(&read(&folder), 1);
            if [14, 15, 17, 33].contains(&says) {
                assert!(
                    found.contains(if is_first { &below } else { &above }),
                    "{says}: {found:?}"
                );
                append_some(&folder, 3);
                assert_eq!(named(&check(&folder).breaks), found, "{says}");
            } else {
                assert!(has(&found, entry), "{says}: {found:?}");
            }
        }
    }
}

/// With a row that has too high a number it is one break, also where the check ends because it has tried enough.
#[test]
fn a_side_row_without_a_number_is_no_third_break_at_the_end() {
    let folder = with_side_rows();
    let too_high = (1 << 60, None, UNREADABLE);
    let moves = format!(
        "UPDATE base_journal SET sequence = {} WHERE sequence = 6",
        1_i64 << 60
    );
    drop(tamper(&folder, &moves));
    retype(&folder, false, 15);
    let altered = (5, Some(5), Damage::Altered);
    let (found, _) = found_in_steps(&read(&folder), 1);
    assert_eq!(found, [altered, too_high]);
    damage_page(&folder, root_of(&folder, "base_journal"));
    damage_the_index_by_kind(&folder);
    let (found, _) = found_in_steps(&read(&folder), 9);
    let lowest = ((1 << 52) + 1, None, UNREADABLE);
    assert_eq!(found, [(1, None, UNREADABLE), lowest]);
}

/// The entries whose side rows were on it cannot be read, up to the last one. So the page is no break of its own after them.
#[test]
fn a_last_page_of_the_side_rows_that_cannot_be_read_is_one_break() {
    let folder = stored(&vec![full(); 100]);
    let root = root_of(&folder, "base_journal_subject");
    let file = fs::read(folder.file()).unwrap();
    let head = &file[root * PAGE..][..12];
    // A page with others below it, and the number of the last of these.
    assert_eq!((head[0], &head[8..10]), (2, &[0, 0][..]));
    damage_page(
        &folder,
        usize::from(head[10]) * 256 + usize::from(head[11]) - 1,
    );
    let (found, _) = found_in_steps(&read(&folder), 1);
    let [(first, Some(100), UNREADABLE)] = *found else {
        panic!("{found:?}")
    };
    assert!(first > 1);
}
