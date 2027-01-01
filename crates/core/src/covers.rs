//! Looking for a library book's cover online.

use parallax_covers::CoverQuery;
use parallax_library::Book;

/// What to search for to find `book`'s cover.
pub fn query(book: &Book) -> CoverQuery {
    CoverQuery {
        title: book.title.clone(),
        author: book.authors.first().cloned(),
        isbn: book.isbn().map(str::to_owned),
        asin: book.asin().map(str::to_owned),
    }
}
