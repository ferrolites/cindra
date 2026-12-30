//! Reads HTML into a strict tree. Whatever a browser would guess at is an error.

use html5gum::{DefaultEmitter, Token, Tokenizer};

use crate::CompileError;

/// How deep elements may nest, which keeps every walk over the tree bounded.
const MAX_DEPTH: usize = 64;

/// One element as written.
#[derive(Debug)]
pub(crate) struct Element {
    pub name: String,
    pub attributes: Vec<(String, String)>,
    pub children: Vec<Element>,
    /// The text directly inside, with runs of white space made one space.
    pub text: String,
    /// Where its start tag begins.
    pub offset: usize,
}

impl Element {
    pub fn attribute(&self, name: &str) -> Option<&str> {
        self.attributes
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, value)| value.as_str())
    }
}

/// A file of markup: its `<link>`s and, in a component, its `<ui-props>`, then its
/// one root element.
pub(crate) struct Document {
    pub links: Vec<Element>,
    pub props: Option<Element>,
    pub root: Element,
}

/// The root element of `source`, and what comes before it.
pub(crate) fn parse(source: &str) -> Result<Document, CompileError> {
    let fail = |offset, message: String| Err(CompileError::at(source, offset, message));
    // Elements started and not yet ended, outermost first.
    let mut open: Vec<Element> = Vec::new();
    let mut root: Option<Element> = None;
    let mut links = Vec::new();
    let mut props: Option<Element> = None;

    let emitter = DefaultEmitter::<usize>::new_with_span();
    for token in Tokenizer::new_with_emitter(source, emitter) {
        let Ok(token) = token;
        match token {
            Token::StartTag(tag) => {
                let offset = tag.span.start;
                let name = String::from_utf8_lossy(&tag.name).into_owned();
                let element = Element {
                    attributes: tag
                        .attributes
                        .iter()
                        .map(|(n, v)| {
                            (
                                String::from_utf8_lossy(n).into_owned(),
                                String::from_utf8_lossy(&v.value).into_owned(),
                            )
                        })
                        .collect(),
                    children: Vec::new(),
                    text: String::new(),
                    offset,
                    name,
                };
                if element.name == "style" {
                    return fail(
                        offset,
                        "write rules in a .css file and link it with <link rel=\"stylesheet\">"
                            .into(),
                    );
                }
                if element.name == "link" {
                    if !open.is_empty() {
                        return fail(offset, "put <link> before the root element".into());
                    }
                    links.push(element);
                    continue;
                }
                if element.name == "ui-props"
                    && (!open.is_empty() || root.is_some() || props.is_some())
                {
                    let message = "write <ui-props> once, before the root element";
                    return fail(offset, message.into());
                }
                if open.is_empty() && root.is_some() {
                    return fail(
                        offset,
                        "a file has one root element; wrap these in a <div>".into(),
                    );
                }
                if open.len() == MAX_DEPTH {
                    return fail(offset, format!("elements nest more than {MAX_DEPTH} deep"));
                }
                if element.name == "input" {
                    // A void element: it has no end tag and holds nothing.
                    place(element, &mut open, &mut root);
                } else if tag.self_closing {
                    return fail(
                        offset,
                        format!("HTML ignores `/>` here; write <{0}></{0}>", element.name),
                    );
                } else {
                    open.push(element);
                }
            }
            Token::EndTag(tag) => {
                let name = String::from_utf8_lossy(&tag.name).into_owned();
                match open.pop() {
                    Some(element) if element.name == name && name == "ui-props" => {
                        if !element.children.is_empty() || !element.text.trim().is_empty() {
                            let message = "<ui-props> is empty; its attributes are the props";
                            return fail(element.offset, message.into());
                        }
                        props = Some(element);
                    }
                    Some(element) if element.name == name => {
                        place(element, &mut open, &mut root);
                    }
                    Some(element) => {
                        return fail(
                            tag.span.start,
                            format!("expected </{}> before </{name}>", element.name),
                        );
                    }
                    None => return fail(tag.span.start, format!("</{name}> closes nothing")),
                }
            }
            Token::String(text) => {
                let value = String::from_utf8_lossy(&text.value);
                match open.last_mut() {
                    // Text arrives in pieces; white space is tidied when the
                    // element closes.
                    Some(element) => element.text.push_str(&value),
                    None if value.trim().is_empty() => {}
                    None => return fail(text.span.start, "text outside the root element".into()),
                }
            }
            Token::Error(error) => {
                return fail(error.span.start, format!("bad HTML: {}", error.value));
            }
            Token::Comment(_) | Token::Doctype(_) => {}
            _ => return fail(0, "bad HTML".into()),
        }
    }

    if let Some(element) = open.last() {
        return fail(
            element.offset,
            format!("<{}> is never closed", element.name),
        );
    }
    match root {
        Some(root) => Ok(Document { links, props, root }),
        None => fail(0, "there is no element in this file".into()),
    }
}

/// Puts a finished element in its parent, or makes it the root.
fn place(mut element: Element, open: &mut [Element], root: &mut Option<Element>) {
    element.text = element
        .text
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    match open.last_mut() {
        Some(parent) => parent.children.push(element),
        None => *root = Some(element),
    }
}
