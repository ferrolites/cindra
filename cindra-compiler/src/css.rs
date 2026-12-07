//! Style sheets: your own class names, built from the same pieces as the utility
//! classes.
//!
//! ```css
//! .btn { padding: 8px 16px; border-radius: 8px; @apply bg-blue-600 text-white; }
//! .btn:hover { @apply bg-blue-500; }
//! ```
//!
//! Only a single class is a selector, optionally with `:hover` or `:active`. A
//! rule is a name for some declarations, nothing more: there is no cascade, and
//! classes on an element apply in the order they are written. Anything else is an
//! error with its line and column.

use std::collections::HashMap;

use cindra_ir::{Align, Color, Decl, Display, Distribute, FlexDirection, Length, Side};

use crate::CompileError;
use crate::classes::{self, Classes};

/// What one class name stands for.
#[derive(Default)]
struct Rule {
    base: Classes,
    hover: Vec<Decl>,
    active: Vec<Decl>,
}

/// The classes defined by the style sheets of a screen.
#[derive(Default)]
pub(crate) struct Sheet {
    rules: HashMap<String, Rule>,
}

impl Sheet {
    /// Adds the rules of one file. Later files add to earlier ones.
    pub fn add(&mut self, css: &str) -> Result<(), CompileError> {
        let fail = |offset, why: String| Err(CompileError::at(css, offset, why));
        let mut at = 0;
        loop {
            at = skip(css, at);
            if at >= css.len() {
                return Ok(());
            }
            if css[at..].starts_with('@') {
                return fail(
                    at,
                    "`@media`, `@import` and other at-rules are not supported".into(),
                );
            }
            let Some(open) = css[at..].find('{').map(|n| at + n) else {
                return fail(at, "a rule needs `{ ... }`".into());
            };
            let Some(close) = css[open..].find('}').map(|n| open + n) else {
                return fail(open, "this `{` is never closed".into());
            };
            if css[open + 1..close].contains('{') {
                return fail(open, "rules cannot be nested".into());
            }

            let (name, state) =
                selector(css[at..open].trim()).map_err(|why| CompileError::at(css, at, why))?;
            let rule = self.rules.entry(name.to_string()).or_default();
            body(css, open + 1, close, state, rule)?;
            at = close + 1;
        }
    }

    /// Adds the class to `out`, if the sheets define it.
    pub fn apply(&self, class: &str, out: &mut Classes) -> bool {
        let Some(rule) = self.rules.get(class) else {
            return false;
        };
        out.base.extend(rule.base.base.iter().copied());
        out.hover.extend(rule.base.hover.iter().copied());
        out.active.extend(rule.base.active.iter().copied());
        out.hover.extend(rule.hover.iter().copied());
        out.active.extend(rule.active.iter().copied());
        out.text_color = rule.base.text_color.or(out.text_color);
        out.font_size = rule.base.font_size.or(out.font_size);
        out.scrolls |= rule.base.scrolls;
        out.flex |= rule.base.flex;
        out.direction = rule.base.direction.or(out.direction);
        true
    }
}

/// Skips white space and comments, returning where the next token starts.
fn skip(css: &str, mut at: usize) -> usize {
    loop {
        let rest = &css[at..];
        let trimmed = rest.trim_start();
        at += rest.len() - trimmed.len();
        if trimmed.starts_with("/*") {
            at = css[at..].find("*/").map_or(css.len(), |n| at + n + 2);
        } else {
            return at;
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum State {
    Base,
    Hover,
    Active,
}

/// `.name`, `.name:hover` or `.name:active`.
fn selector(text: &str) -> Result<(&str, State), String> {
    let wrong = || {
        format!(
            "`{text}` is not supported: a selector is one class, such as `.card` or `.card:hover`"
        )
    };
    let text = text.strip_prefix('.').ok_or_else(wrong)?;
    let (name, state) = match text.split_once(':') {
        None => (text, State::Base),
        Some((name, "hover")) => (name, State::Hover),
        Some((name, "active")) => (name, State::Active),
        Some(_) => return Err(wrong()),
    };
    let valid = name.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-');
    if !valid {
        return Err(wrong());
    }
    // A built-in name could not say which of the two it means.
    if classes::apply(name, &mut Classes::default(), &Sheet::default()).is_ok() {
        return Err(format!(
            "`.{name}` is a built-in class; choose another name"
        ));
    }
    Ok((name, state))
}

/// The declarations between `from` and `to`.
fn body(
    css: &str,
    from: usize,
    to: usize,
    state: State,
    rule: &mut Rule,
) -> Result<(), CompileError> {
    let mut start = from;
    for piece in css[from..to].split(';') {
        let at = start;
        start += piece.len() + 1;
        let text = skip(piece, 0);
        let declaration = piece[text..].trim_end();
        if declaration.is_empty() {
            continue;
        }
        let offset = at + text;
        declare(declaration, state, rule).map_err(|why| CompileError::at(css, offset, why))?;
    }
    Ok(())
}

fn declare(declaration: &str, state: State, rule: &mut Rule) -> Result<(), String> {
    if let Some(names) = declaration.strip_prefix("@apply") {
        for name in names.split_whitespace() {
            apply_name(name, state, rule)?;
        }
        return Ok(());
    }
    if declaration.starts_with('@') {
        return Err("only `@apply` is supported".into());
    }
    let (property, value) = declaration
        .split_once(':')
        .ok_or_else(|| format!("`{declaration}` needs a `:`, as in `padding: 8px`"))?;
    let (property, value) = (property.trim(), value.trim());
    if value.contains("!important") {
        return Err("`!important` is not supported".into());
    }

    if state == State::Base {
        return property_into(property, value, &mut rule.base);
    }
    // The runtime can change only the background while hovered or pressed.
    if !matches!(property, "background" | "background-color") {
        return Err(format!(
            "only a background can change on `:hover` and `:active`, not `{property}`"
        ));
    }
    let color = color(value)?;
    match state {
        State::Hover => rule.hover.push(Decl::Background(color)),
        _ => rule.active.push(Decl::Background(color)),
    }
    Ok(())
}

/// One utility class named in `@apply`.
fn apply_name(name: &str, state: State, rule: &mut Rule) -> Result<(), String> {
    if state == State::Base {
        return classes::apply(name, &mut rule.base, &Sheet::default());
    }
    // On `:hover`, `bg-blue-500` means `hover:bg-blue-500`.
    let Some(color) = name.strip_prefix("bg-") else {
        return Err(format!(
            "only a `bg-*` class can be applied on `:hover` and `:active`, not `{name}`"
        ));
    };
    let prefix = if state == State::Hover {
        "hover"
    } else {
        "active"
    };
    let mut found = Classes::default();
    classes::apply(
        &format!("{prefix}:bg-{color}"),
        &mut found,
        &Sheet::default(),
    )?;
    rule.hover.extend(found.hover);
    rule.active.extend(found.active);
    Ok(())
}

/// A length in pixels: `12px`, `0.5rem` (16 pixels) or `0`.
fn pixels(value: &str) -> Result<f32, String> {
    let wrong = || format!("`{value}` is not a length; write it in `px` or `rem`");
    let (number, unit) = match value.find(|c: char| !(c.is_ascii_digit() || c == '.')) {
        Some(at) => value.split_at(at),
        None => (value, ""),
    };
    let number: f32 = number.parse().map_err(|_| wrong())?;
    match unit {
        "" if number == 0.0 => Ok(0.0),
        "px" => Ok(number),
        "rem" => Ok(number * 16.0),
        _ => Err(wrong()),
    }
}

fn length(value: &str) -> Result<Length, String> {
    if value == "auto" {
        return Ok(Length::Auto);
    }
    if let Some(percent) = value.strip_suffix('%') {
        let number: f32 = percent
            .parse()
            .map_err(|_| format!("`{value}` is not a length"))?;
        return Ok(Length::Percent(number));
    }
    pixels(value).map(Length::Px)
}

/// `#rgb` or `#rrggbb`.
fn color(value: &str) -> Result<Color, String> {
    let wrong = || format!("`{value}` is not a colour; write it as `#rrggbb`");
    let hex = value.strip_prefix('#').ok_or_else(wrong)?;
    if !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(wrong());
    }
    let digit = |i: usize| u8::from_str_radix(&hex[i..=i], 16).map(|n| n * 17);
    let pair = |i: usize| u8::from_str_radix(&hex[i..i + 2], 16);
    let (r, g, b) = match hex.len() {
        3 => (digit(0), digit(1), digit(2)),
        6 => (pair(0), pair(2), pair(4)),
        _ => return Err(wrong()),
    };
    match (r, g, b) {
        (Ok(r), Ok(g), Ok(b)) => Ok(Color([r, g, b])),
        _ => Err(wrong()),
    }
}

/// One to four values in CSS order (top, right, bottom, left).
fn sides<T: Copy>(
    value: &str,
    parse: impl Fn(&str) -> Result<T, String>,
) -> Result<[T; 4], String> {
    let values = value
        .split_whitespace()
        .map(parse)
        .collect::<Result<Vec<_>, _>>()?;
    match values[..] {
        [all] => Ok([all; 4]),
        [vertical, horizontal] => Ok([vertical, horizontal, vertical, horizontal]),
        [top, horizontal, bottom] => Ok([top, horizontal, bottom, horizontal]),
        [top, right, bottom, left] => Ok([top, right, bottom, left]),
        _ => Err(format!("`{value}` needs one to four values")),
    }
}

const ORDER: [Side; 4] = [Side::Top, Side::Right, Side::Bottom, Side::Left];

fn one<'a>(value: &'a str, allowed: &[&str]) -> Result<&'a str, String> {
    if allowed.contains(&value) {
        Ok(value)
    } else {
        Err(format!(
            "`{value}` is not supported here; use one of: {}",
            allowed.join(", ")
        ))
    }
}

/// Turns `property: value` into what the utility classes would have made.
fn property_into(property: &str, value: &str, out: &mut Classes) -> Result<(), String> {
    let number = |value: &str| {
        value
            .parse::<f32>()
            .ok()
            .filter(|n| *n >= 0.0)
            .ok_or_else(|| format!("`{value}` is not a number"))
    };
    match property {
        "width" => out.base.push(Decl::Width(length(value)?)),
        "height" => out.base.push(Decl::Height(length(value)?)),
        "min-width" => out.base.push(Decl::MinWidth(length(value)?)),
        "min-height" => out.base.push(Decl::MinHeight(length(value)?)),
        "max-width" => out.base.push(Decl::MaxWidth(length(value)?)),
        "max-height" => out.base.push(Decl::MaxHeight(length(value)?)),
        "padding" => {
            for (side, px) in ORDER.into_iter().zip(sides(value, pixels)?) {
                out.base.push(Decl::Padding(side, px));
            }
        }
        "margin" => {
            for (side, length) in ORDER.into_iter().zip(sides(value, length)?) {
                out.base.push(Decl::Margin(side, length));
            }
        }
        "padding-top" => out.base.push(Decl::Padding(Side::Top, pixels(value)?)),
        "padding-right" => out.base.push(Decl::Padding(Side::Right, pixels(value)?)),
        "padding-bottom" => out.base.push(Decl::Padding(Side::Bottom, pixels(value)?)),
        "padding-left" => out.base.push(Decl::Padding(Side::Left, pixels(value)?)),
        "margin-top" => out.base.push(Decl::Margin(Side::Top, length(value)?)),
        "margin-right" => out.base.push(Decl::Margin(Side::Right, length(value)?)),
        "margin-bottom" => out.base.push(Decl::Margin(Side::Bottom, length(value)?)),
        "margin-left" => out.base.push(Decl::Margin(Side::Left, length(value)?)),
        "gap" => out.base.push(Decl::Gap(pixels(value)?)),
        "background" | "background-color" => out.base.push(Decl::Background(color(value)?)),
        "color" => out.text_color = Some(color(value)?),
        "font-size" => out.font_size = Some(pixels(value)?),
        "border-radius" => out.base.push(Decl::Radius(pixels(value)?)),
        "display" => match one(value, &["flex", "block", "none"])? {
            "flex" => out.flex = true,
            "none" => out.base.push(Decl::Display(Display::None)),
            _ => {}
        },
        "flex-direction" => {
            out.direction = Some(match one(value, &["row", "column"])? {
                "row" => FlexDirection::Row,
                _ => FlexDirection::Column,
            });
        }
        "flex-wrap" => out
            .base
            .push(Decl::FlexWrap(one(value, &["wrap", "nowrap"])? == "wrap")),
        "flex-grow" => out.base.push(Decl::FlexGrow(number(value)?)),
        "flex-shrink" => out.base.push(Decl::FlexShrink(number(value)?)),
        "align-items" => {
            let align = match one(
                value,
                &[
                    "start",
                    "flex-start",
                    "center",
                    "end",
                    "flex-end",
                    "stretch",
                ],
            )? {
                "start" | "flex-start" => Align::Start,
                "center" => Align::Center,
                "end" | "flex-end" => Align::End,
                _ => Align::Stretch,
            };
            out.base.push(Decl::AlignItems(align));
        }
        "justify-content" => {
            let all = [
                "start",
                "flex-start",
                "center",
                "end",
                "flex-end",
                "stretch",
                "space-between",
                "space-around",
                "space-evenly",
            ];
            let distribute = match one(value, &all)? {
                "start" | "flex-start" => Distribute::Start,
                "center" => Distribute::Center,
                "end" | "flex-end" => Distribute::End,
                "space-between" => Distribute::SpaceBetween,
                "space-around" => Distribute::SpaceAround,
                "space-evenly" => Distribute::SpaceEvenly,
                _ => Distribute::Stretch,
            };
            out.base.push(Decl::JustifyContent(distribute));
        }
        "overflow" | "overflow-y" => {
            out.scrolls |= matches!(
                one(value, &["auto", "scroll", "visible", "hidden"])?,
                "auto" | "scroll"
            );
        }
        _ => {
            let hint = if property.starts_with("border") {
                "; borders are not drawn yet"
            } else if property.starts_with("font-") {
                "; there is only one font weight so far"
            } else {
                ""
            };
            return Err(format!("unsupported property `{property}`{hint}"));
        }
    }
    Ok(())
}
