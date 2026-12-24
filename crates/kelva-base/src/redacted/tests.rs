//! What the two wrappers print, and which roads to the value they do not have.

use std::borrow::Borrow;
use std::ops::Deref;

use super::*;

/// Does not compile when `$type` has one of these traits: `it` is there twice then, and nothing says which one is
/// meant.
macro_rules! lacks {
    ($type:ty: $($road:path),+) => {
        $(const _: fn() = || {
            trait Lacks<Which> {
                fn it() {}
            }
            impl<T: ?Sized> Lacks<()> for T {}
            struct Has;
            impl<T: ?Sized + $road> Lacks<Has> for T {}
            let _ = <$type as Lacks<_>>::it;
        };)+
    };
}

lacks!(Personal<String>: Deref, AsRef<String>, AsRef<str>, Borrow<String>, Borrow<str>, Into<String>);
lacks!(Secret<String>: Deref, AsRef<String>, AsRef<str>, Borrow<String>, Borrow<str>, Into<String>);
lacks!(Secret<Vec<u8>>: Deref, AsRef<[u8]>, AsRef<Vec<u8>>, Borrow<[u8]>, Borrow<Vec<u8>>, Into<Vec<u8>>);
lacks!(Secret<String>: Clone, PartialEq);
#[cfg(feature = "store")]
lacks!(Personal<String>: serde::Serialize);
#[cfg(feature = "store")]
lacks!(Secret<String>: serde::Serialize);

/// Every way in which a value gets into a text.
fn printed(value: &(impl fmt::Debug + fmt::Display)) -> [String; 6] {
    [
        format!("{value}"),
        format!("{value:?}"),
        format!("{value:#?}"),
        format!("{value:#}"),
        format!("{value:>40}"),
        value.to_string(),
    ]
}

#[test]
fn each_prints_the_same_marker_for_every_value_in_every_form() {
    let long = "x".repeat(300);
    for value in ["", "a", "Ada Lovelace", "[secret]", "two\nlines", &long] {
        let name = Personal::new(value.to_owned());
        assert_eq!(printed(&name), ["[personal]"; 6], "{value:?}");
        assert_eq!(printed(&Secret::new(value)), ["[secret]"; 6], "{value:?}");
        assert_eq!(name.reveal_personal(), value);
        assert_eq!(*Secret::new(value).reveal_secret(), value);
    }
    // Whatever it is that they hold, also when nothing else can print it.
    struct Unprintable;
    assert_eq!(printed(&Personal::new(Unprintable)), ["[personal]"; 6]);
    assert_eq!(printed(&Secret::new([7_u8; 32])), ["[secret]"; 6]);
}

#[test]
fn a_type_that_holds_one_can_derive_its_debug_form() {
    #[derive(Debug)]
    #[expect(dead_code, reason = "only its debug form is looked at")]
    struct SignIn {
        id: u8,
        who: Option<Personal<&'static str>>,
        password: Secret<u32>,
    }
    let sign_in = SignIn {
        id: 7,
        who: Some(Personal::new("Ada")),
        password: Secret::new(std::process::id()),
    };
    let expected = "SignIn { id: 7, who: Some([personal]), password: [secret] }";
    assert_eq!(format!("{sign_in:?}"), expected);
}

#[test]
fn two_personal_values_are_the_same_when_what_they_hold_is() {
    let [ada, again, grace] = ["Ada", "Ada", "Grace"].map(Personal::new);
    assert!(ada == again && ada != grace);
}
