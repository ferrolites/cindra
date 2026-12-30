//! Style sheets: your own class names, built from the same pieces as the utility
//! classes.
//!
//! ```css
//! .btn { padding: 8px 16px; border-radius: 8px; @apply bg-blue-600 text-white; }
//! .btn:hover { @apply bg-blue-500; }
//! ```
//!
//! Variables are declared in `:root` as `--name: value;` and read with
//! `var(--name)`, in any sheet of the screen. They are replaced while compiling.
//!
//! Otherwise only a single class is a selector, optionally with `:hover` or `:active`. A
//! rule is a name for some declarations, nothing more: there is no cascade, and
//! classes on an element apply in the order they are written. Anything else is an
//! error with its line and column.

use std::collections::HashMap;

use cindra_ir::{Align, Color, Decl, Display, Distribute, FlexDirection, Length, Side};
use cssparser::{
    AtRuleParser, CowRcStr, DeclarationParser, ParseError, ParseErrorKind, Parser, ParserState,
    QualifiedRuleParser, RuleBodyItemParser, RuleBodyParser, StyleSheetParser, Token,
};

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
    variables: HashMap<String, String>,
}

impl Sheet {
    /// Adds the variables of one file. All files are given to this before any is
    /// given to [`add`](Self::add), so a variable can be used before its `:root`.
    pub fn declare_variables(&mut self, css: &str) -> Result<(), CompileError> {
        self.read(css, true)
    }

    /// Adds the rules of one file. Later files add to earlier ones.
    pub fn add(&mut self, css: &str) -> Result<(), CompileError> {
        self.read(css, false)
    }

    /// Reads a file for its `:root` blocks or for its other rules.
    fn read(&mut self, css: &str, variables: bool) -> Result<(), CompileError> {
        let mut input = Parser::new(css);
        let mut top = Top {
            sheet: self,
            css,
            variables,
        };
        let mut rules = StyleSheetParser::new(&mut input, &mut top);
        while let Some(result) = rules.next() {
            match result {
                // The parser closes an open block at the end of the file by itself.
                Ok(()) => {
                    let end = rules.input.position().byte_index();
                    if !css[..end].ends_with('}') {
                        return Err(CompileError::at(css, end, "a `{` is never closed"));
                    }
                }
                Err((error, slice, _)) => {
                    let (at, why) = match error.kind {
                        ParseErrorKind::Custom(why) => (why.at, why.message),
                        ParseErrorKind::Basic(_) => (None, "a rule needs `{ ... }`".into()),
                    };
                    let at = at.unwrap_or_else(|| offset(css, slice));
                    return Err(CompileError::at(css, at, why));
                }
            }
        }
        Ok(())
    }

    /// Every variable declared so far.
    pub fn variables(&self) -> &HashMap<String, String> {
        &self.variables
    }

    /// Replaces the variables that rules added after this can use.
    pub fn set_variables(&mut self, variables: HashMap<String, String>) {
        self.variables = variables;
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
        out.font_weight = rule.base.font_weight.or(out.font_weight);
        out.scrolls |= rule.base.scrolls;
        out.flex |= rule.base.flex;
        out.direction = rule.base.direction.or(out.direction);
        true
    }
}

/// Why something was refused. `at` is set when it is not where the parser says.
struct Why {
    at: Option<usize>,
    message: String,
}

fn refuse(message: impl Into<String>) -> ParseError<Why> {
    ParseError::custom(Why {
        at: None,
        message: message.into(),
    })
}

/// Where `slice`, which is a part of `css`, starts.
fn offset(css: &str, slice: &str) -> usize {
    slice.as_ptr() as usize - css.as_ptr() as usize
}

/// The rest of `input` as written, without comments.
fn text(input: &mut Parser<'_>) -> String {
    let start = input.position();
    let mut comments = Vec::new();
    while let Ok(token) = input.next_including_whitespace_and_comments() {
        if let Token::Comment(comment) = token {
            comments.push(format!("/*{comment}*/"));
        }
    }
    let mut text = input.slice_from(start).to_string();
    for comment in comments {
        text = text.replacen(&comment, " ", 1);
    }
    text.trim().to_string()
}

/// Reads the rules of a file.
struct Top<'a> {
    sheet: &'a mut Sheet,
    css: &'a str,
    /// Whether this pass is for `:root` or for everything else.
    variables: bool,
}

/// What a rule's selector says to do with its block.
enum Prelude {
    Root,
    Class(String, State),
    /// Belongs to the other pass.
    Skip,
}

impl<'i> QualifiedRuleParser<'i> for Top<'_> {
    type Prelude = Prelude;
    type QualifiedRule = ();
    type Error = Why;

    fn parse_prelude(&mut self, input: &mut Parser<'i>) -> Result<Self::Prelude, ParseError<Why>> {
        let text = text(input);
        match (self.variables, text == ":root") {
            (true, true) => Ok(Prelude::Root),
            (false, false) => {
                let (name, state) = selector(&text).map_err(refuse)?;
                Ok(Prelude::Class(name, state))
            }
            _ => Ok(Prelude::Skip),
        }
    }

    fn parse_block(
        &mut self,
        prelude: Prelude,
        _: &ParserState,
        input: &mut Parser<'i>,
    ) -> Result<(), ParseError<Why>> {
        let Sheet { rules, variables } = &mut *self.sheet;
        let mut body = match prelude {
            Prelude::Root => Body {
                variables,
                rule: None,
                state: State::Base,
            },
            Prelude::Class(name, state) => Body {
                variables,
                rule: Some(rules.entry(name).or_default()),
                state,
            },
            Prelude::Skip => {
                text(input);
                return Ok(());
            }
        };
        for result in RuleBodyParser::new(input, &mut body) {
            let Err((error, slice, _)) = result else {
                continue;
            };
            let message = match error.kind {
                ParseErrorKind::Custom(why) => why.message,
                ParseErrorKind::Basic(_) if slice.contains('{') => "rules cannot be nested".into(),
                ParseErrorKind::Basic(_) => format!(
                    "`{}` needs a `:`, as in `padding: 8px`",
                    slice.trim_end_matches(';').trim()
                ),
            };
            return Err(ParseError::custom(Why {
                at: Some(offset(self.css, slice)),
                message,
            }));
        }
        Ok(())
    }
}

impl<'i> AtRuleParser<'i> for Top<'_> {
    type Prelude = ();
    type AtRule = ();
    type Error = Why;

    fn parse_prelude(
        &mut self,
        _: CowRcStr<'i>,
        _: &mut Parser<'i>,
    ) -> Result<(), ParseError<Why>> {
        Err(refuse(
            "`@media`, `@import` and other at-rules are not supported",
        ))
    }
}

/// `value` with every `var(--name)` and `var(--name, fallback)` replaced.
fn expand(
    value: &str,
    variables: &HashMap<String, String>,
    depth: usize,
) -> Result<String, String> {
    let Some(start) = value.find("var(") else {
        return Ok(value.to_string());
    };
    // Bounds both a variable that names itself and one that grows without end.
    if depth > 16 || value.len() > 4096 {
        return Err("these variables refer to each other without end".into());
    }
    let inside = &value[start + 4..];
    let mut open = 0;
    let end = inside
        .char_indices()
        .find(|&(_, c)| {
            open += i32::from(c == '(') - i32::from(c == ')');
            open < 0
        })
        .map(|(at, _)| at)
        .ok_or("`var(` is never closed")?;
    let (name, fallback) = match inside[..end].split_once(',') {
        Some((name, fallback)) => (name.trim(), Some(fallback.trim())),
        None => (inside[..end].trim(), None),
    };
    let found = variables
        .get(name)
        .map(String::as_str)
        .or(fallback)
        .ok_or_else(|| format!("`{name}` is not defined in `:root`"))?;
    let rest = &inside[end + 1..];
    let value = format!("{}{found}{rest}", &value[..start]);
    expand(&value, variables, depth + 1)
}

/// Reads what is between the braces of one rule.
struct Body<'a> {
    variables: &'a mut HashMap<String, String>,
    /// `None` inside `:root`.
    rule: Option<&'a mut Rule>,
    state: State,
}

impl<'i> DeclarationParser<'i> for Body<'_> {
    type Declaration = ();
    type Error = Why;

    fn parse_value(
        &mut self,
        property: CowRcStr<'i>,
        input: &mut Parser<'i>,
        _: &ParserState,
    ) -> Result<(), ParseError<Why>> {
        let value = text(input);
        let Some(rule) = self.rule.as_deref_mut() else {
            if !property.starts_with("--") {
                return Err(refuse(
                    "`:root` holds only variables, such as `--accent: #2563eb`",
                ));
            }
            self.variables.insert(property.to_string(), value);
            return Ok(());
        };
        if property.starts_with("--") {
            return Err(refuse("declare variables in `:root`"));
        }
        let value = expand(&value, self.variables, 0).map_err(refuse)?;
        declare(&property, &value, self.state, rule).map_err(refuse)
    }
}

impl<'i> AtRuleParser<'i> for Body<'_> {
    type Prelude = ();
    type AtRule = ();
    type Error = Why;

    // `@apply` is done here, where an error can still carry a message.
    fn parse_prelude(
        &mut self,
        name: CowRcStr<'i>,
        input: &mut Parser<'i>,
    ) -> Result<(), ParseError<Why>> {
        let Some(rule) = self.rule.as_deref_mut() else {
            return Err(refuse("`:root` holds only variables"));
        };
        if &*name != "apply" {
            return Err(refuse("only `@apply` is supported"));
        }
        for class in text(input).split_whitespace() {
            apply_name(class, self.state, rule).map_err(refuse)?;
        }
        Ok(())
    }

    fn rule_without_block(&mut self, (): (), _: &ParserState) -> Result<(), ()> {
        Ok(())
    }
}

impl<'i> QualifiedRuleParser<'i> for Body<'_> {
    type Prelude = ();
    type QualifiedRule = ();
    type Error = Why;
}

impl<'i> RuleBodyItemParser<'i, (), Why> for Body<'_> {
    fn parse_declarations(&self) -> bool {
        true
    }

    fn parse_qualified(&self) -> bool {
        false
    }
}

#[derive(Clone, Copy, PartialEq)]
enum State {
    Base,
    Hover,
    Active,
}

/// `.name`, `.name:hover` or `.name:active`.
fn selector(text: &str) -> Result<(String, State), String> {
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
    Ok((name.to_string(), state))
}

/// One `property: value`.
fn declare(property: &str, value: &str, state: State, rule: &mut Rule) -> Result<(), String> {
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

/// `none`, or a width, then `solid` if written, then a colour.
fn border(value: &str, out: &mut Classes) -> Result<(), String> {
    if value == "none" {
        out.base.push(Decl::BorderWidth(0.0));
        return Ok(());
    }
    let parts: Vec<&str> = value.split_whitespace().filter(|p| *p != "solid").collect();
    let [width, rest @ ..] = &parts[..] else {
        return Err("write a border as `1px solid #333333`".into());
    };
    out.base.push(Decl::BorderWidth(pixels(width)?));
    match rest {
        [] => {}
        [tint] => out.base.push(Decl::BorderColor(color(tint)?)),
        _ => return Err("write a border as `1px solid #333333`".into()),
    }
    Ok(())
}

fn weight(value: &str) -> Result<u16, String> {
    match value {
        "normal" => Ok(400),
        "bold" => Ok(700),
        _ => value
            .parse()
            .ok()
            .filter(|n| (100..=900).contains(n))
            .ok_or_else(|| format!("`{value}` is not a weight; use 100 to 900")),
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
        "border-width" => out.base.push(Decl::BorderWidth(pixels(value)?)),
        "border-color" => out.base.push(Decl::BorderColor(color(value)?)),
        "border" => border(value, out)?,
        "font-weight" => out.font_weight = Some(weight(value)?),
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
            let hint = if property.starts_with("border-") {
                "; a border is the same on every side"
            } else {
                ""
            };
            return Err(format!("unsupported property `{property}`{hint}"));
        }
    }
    Ok(())
}
