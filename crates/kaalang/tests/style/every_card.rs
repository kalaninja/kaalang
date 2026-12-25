//! Every part of a type's cards a style paints, with Markdown on the focus
//! card's header and on the cards.

#![allow(dead_code)]

use kaalang::kaa;

#[kaa(r#"A <mark>shelf</mark> of the <color name="blue">library</color>, `wide` by $w$."#)]
struct Shelf {
    #[kaa::value(r#"The <mark>first</mark> <color name="purple">letter</color> on it: $a_0$."#)]
    first: char,
    #[kaa::refer(Shelf, "The shelf below.")]
    below: Option<Box<Shelf>>,
}

#[kaa("Where a book is.")]
enum Place {
    #[kaa::case("In the library.")]
    Shelved(#[kaa::refer(Shelf, "The book's shelf.")] usize),
    #[kaa::case(r#"With a <color name="muted">reader</color>."#)]
    Lent(#[kaa::refer(Place, "Where it returns to.")] Box<Place>),
}

#[test]
fn a_shelf_stands_on_another() {
    let shelf = Shelf {
        first: 'n',
        below: Some(Box::new(Shelf {
            first: 'a',
            below: None,
        })),
    };
    assert_eq!(shelf.below.unwrap().first, 'a');
}
