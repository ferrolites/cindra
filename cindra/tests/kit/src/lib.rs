//! State types and components that `library.rs` uses from outside.

use cindra::prelude::*;

mod author;

pub use author::Author;

/// Shares its name with a struct of the app that uses this.
#[derive(UiState)]
pub struct Note {
    pub id: u32,
    pub text: String,
    pub author: Author,
}

pub fn notes(texts: &[&str]) -> Vec<Note> {
    (1..)
        .zip(texts)
        .map(|(id, text)| Note {
            id,
            text: text.to_string(),
            author: Author {
                name: format!("Author {id}"),
            },
        })
        .collect()
}
