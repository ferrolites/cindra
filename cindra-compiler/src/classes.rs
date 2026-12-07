//! Tailwind-style utility classes. One spacing unit is 4 pixels, and later classes
//! win. Text colour, size and weight are inherited, so `emit` handles them.
//!
//! The tables here are also what the agent skill's reference lists, so a class is added by
//! adding a row.

use crate::css::Sheet;
use cindra_ir::{Align, Color, Decl, Display, Distribute, FlexDirection, Length, Side, State};

/// What an element's classes add up to.
#[derive(Default)]
pub(crate) struct Classes {
    /// Layout and box paint, in order.
    pub base: Vec<Decl>,
    pub hover: Vec<Decl>,
    pub active: Vec<Decl>,
    pub text_color: Option<Color>,
    pub font_size: Option<f32>,
    pub font_weight: Option<u16>,
    /// `overflow-y-auto` or `overflow-y-scroll`.
    pub scrolls: bool,
    /// `flex`: lay children out in a row, where a block would stack them.
    pub flex: bool,
    pub direction: Option<FlexDirection>,
}

const SPACING: f32 = 4.0;

/// What a fixed class does.
enum Effect {
    Decl(Decl),
    Flex,
    /// `flex-1`: an equal share, whatever the content's own width.
    Share,
    Direction(FlexDirection),
    FontSize(f32),
    Weight(u16),
    Scrolls,
}

use Effect::{Decl as D, Direction, FontSize, Weight};

/// Classes that stand alone.
const FIXED: &[(&str, Effect)] = &[
    ("flex", Effect::Flex),
    ("hidden", D(Decl::Display(Display::None))),
    ("flex-row", Direction(FlexDirection::Row)),
    ("flex-col", Direction(FlexDirection::Column)),
    ("flex-wrap", D(Decl::FlexWrap(true))),
    ("flex-1", Effect::Share),
    ("grow", D(Decl::FlexGrow(1.0))),
    ("shrink-0", D(Decl::FlexShrink(0.0))),
    ("overflow-y-auto", Effect::Scrolls),
    ("overflow-y-scroll", Effect::Scrolls),
    ("items-start", D(Decl::AlignItems(Align::Start))),
    ("items-center", D(Decl::AlignItems(Align::Center))),
    ("items-end", D(Decl::AlignItems(Align::End))),
    ("items-stretch", D(Decl::AlignItems(Align::Stretch))),
    ("justify-start", D(Decl::JustifyContent(Distribute::Start))),
    (
        "justify-center",
        D(Decl::JustifyContent(Distribute::Center)),
    ),
    ("justify-end", D(Decl::JustifyContent(Distribute::End))),
    (
        "justify-between",
        D(Decl::JustifyContent(Distribute::SpaceBetween)),
    ),
    (
        "justify-around",
        D(Decl::JustifyContent(Distribute::SpaceAround)),
    ),
    (
        "justify-evenly",
        D(Decl::JustifyContent(Distribute::SpaceEvenly)),
    ),
    ("w-full", D(Decl::Width(Length::Percent(100.0)))),
    ("h-full", D(Decl::Height(Length::Percent(100.0)))),
    ("rounded", D(Decl::Radius(4.0))),
    ("rounded-md", D(Decl::Radius(6.0))),
    ("rounded-lg", D(Decl::Radius(8.0))),
    ("rounded-xl", D(Decl::Radius(12.0))),
    ("rounded-full", D(Decl::Radius(9999.0))),
    ("text-xs", FontSize(12.0)),
    ("text-sm", FontSize(14.0)),
    ("text-base", FontSize(16.0)),
    ("text-lg", FontSize(18.0)),
    ("text-xl", FontSize(20.0)),
    ("text-2xl", FontSize(24.0)),
    ("text-3xl", FontSize(30.0)),
    ("text-4xl", FontSize(36.0)),
    ("text-5xl", FontSize(48.0)),
    ("font-light", Weight(300)),
    ("font-normal", Weight(400)),
    ("font-medium", Weight(500)),
    ("font-semibold", Weight(600)),
    ("font-bold", Weight(700)),
    ("border", D(Decl::BorderWidth(1.0))),
    ("border-0", D(Decl::BorderWidth(0.0))),
    ("border-2", D(Decl::BorderWidth(2.0))),
    ("border-4", D(Decl::BorderWidth(4.0))),
];

/// What a spaced class sets, such as `p-4`.
#[derive(Clone, Copy)]
enum Spaced {
    Gap,
    Width,
    Height,
    Padding(&'static [Side]),
    Margin(&'static [Side]),
}

const ALL: &[Side] = &[Side::Top, Side::Right, Side::Bottom, Side::Left];
const HORIZONTAL: &[Side] = &[Side::Left, Side::Right];
const VERTICAL: &[Side] = &[Side::Top, Side::Bottom];

/// Classes followed by a number of 4 pixel units.
const SPACED: &[(&str, Spaced)] = &[
    ("gap", Spaced::Gap),
    ("w", Spaced::Width),
    ("h", Spaced::Height),
    ("p", Spaced::Padding(ALL)),
    ("px", Spaced::Padding(HORIZONTAL)),
    ("py", Spaced::Padding(VERTICAL)),
    ("pt", Spaced::Padding(&[Side::Top])),
    ("pr", Spaced::Padding(&[Side::Right])),
    ("pb", Spaced::Padding(&[Side::Bottom])),
    ("pl", Spaced::Padding(&[Side::Left])),
    ("m", Spaced::Margin(ALL)),
    ("mx", Spaced::Margin(HORIZONTAL)),
    ("my", Spaced::Margin(VERTICAL)),
    ("mt", Spaced::Margin(&[Side::Top])),
    ("mr", Spaced::Margin(&[Side::Right])),
    ("mb", Spaced::Margin(&[Side::Bottom])),
    ("ml", Spaced::Margin(&[Side::Left])),
];

/// The names of the fixed classes.
pub(crate) fn fixed_names() -> impl Iterator<Item = &'static str> {
    FIXED.iter().map(|(name, _)| *name)
}

/// The prefixes of the spaced classes.
pub(crate) fn spaced_prefixes() -> impl Iterator<Item = &'static str> {
    SPACED.iter().map(|(prefix, _)| *prefix)
}

/// The colour families and shades, such as `zinc` and `800`.
pub(crate) fn palette() -> (impl Iterator<Item = &'static str>, &'static [&'static str]) {
    (PALETTE.iter().map(|(family, _)| *family), &SHADES)
}

/// Adds one class to `out`. The error says why it is not accepted.
pub(crate) fn apply(class: &str, out: &mut Classes, sheet: &Sheet) -> Result<(), String> {
    if sheet.apply(class, out) {
        return Ok(());
    }
    if let Some((variant, rest)) = class.split_once(':') {
        let state = match variant {
            "hover" => State::Hover,
            "active" => State::Active,
            _ => return Err(format!("the `{variant}:` variant is not supported yet")),
        };
        // The runtime can change only the background per state.
        let color = rest.strip_prefix("bg-").and_then(color).ok_or_else(|| {
            format!("`{class}`: only a background colour can follow `{variant}:`")
        })?;
        let list = if state == State::Hover {
            &mut out.hover
        } else {
            &mut out.active
        };
        list.push(Decl::Background(color));
        return Ok(());
    }

    if let Some((_, effect)) = FIXED.iter().find(|(name, _)| *name == class) {
        match effect {
            Effect::Decl(decl) => out.base.push(*decl),
            Effect::Flex => out.flex = true,
            Effect::Share => out.base.extend([
                Decl::FlexGrow(1.0),
                Decl::FlexShrink(1.0),
                Decl::FlexBasis(Length::Px(0.0)),
            ]),
            Effect::Direction(direction) => out.direction = Some(*direction),
            Effect::FontSize(px) => out.font_size = Some(*px),
            Effect::Weight(weight) => out.font_weight = Some(*weight),
            Effect::Scrolls => out.scrolls = true,
        }
        return Ok(());
    }
    apply_valued(class, out)
}

/// Classes that end in a number or a colour.
fn apply_valued(class: &str, out: &mut Classes) -> Result<(), String> {
    let unknown = || format!("unsupported class `{class}`");
    let (name, value) = class.split_once('-').ok_or_else(unknown)?;

    match name {
        "bg" => out
            .base
            .push(Decl::Background(color(value).ok_or_else(unknown)?)),
        "border" => out
            .base
            .push(Decl::BorderColor(color(value).ok_or_else(unknown)?)),
        "text" => out.text_color = Some(color(value).ok_or_else(unknown)?),
        _ => {
            let (_, spaced) = SPACED
                .iter()
                .find(|(prefix, _)| *prefix == name)
                .ok_or_else(unknown)?;
            // Digits and a point only: `parse` would also take `inf` and `1e30`.
            let units: f32 = value
                .bytes()
                .all(|b| b.is_ascii_digit() || b == b'.')
                .then(|| value.parse().ok())
                .flatten()
                .ok_or_else(unknown)?;
            let px = units * SPACING;
            match *spaced {
                Spaced::Gap => out.base.push(Decl::Gap(px)),
                Spaced::Width => out.base.push(Decl::Width(Length::Px(px))),
                Spaced::Height => out.base.push(Decl::Height(Length::Px(px))),
                Spaced::Padding(sides) => out
                    .base
                    .extend(sides.iter().map(|&side| Decl::Padding(side, px))),
                Spaced::Margin(sides) => out
                    .base
                    .extend(sides.iter().map(|&side| Decl::Margin(side, Length::Px(px)))),
            }
        }
    }
    Ok(())
}

/// The shades of a palette, in the order of its colours.
const SHADES: [&str; 11] = [
    "50", "100", "200", "300", "400", "500", "600", "700", "800", "900", "950",
];

/// Part of Tailwind's palette.
const PALETTE: [(&str, [u32; 11]); 6] = [
    (
        "slate",
        [
            0xf8fafc, 0xf1f5f9, 0xe2e8f0, 0xcbd5e1, 0x94a3b8, 0x64748b, 0x475569, 0x334155,
            0x1e293b, 0x0f172a, 0x020617,
        ],
    ),
    (
        "gray",
        [
            0xf9fafb, 0xf3f4f6, 0xe5e7eb, 0xd1d5db, 0x9ca3af, 0x6b7280, 0x4b5563, 0x374151,
            0x1f2937, 0x111827, 0x030712,
        ],
    ),
    (
        "zinc",
        [
            0xfafafa, 0xf4f4f5, 0xe4e4e7, 0xd4d4d8, 0xa1a1aa, 0x71717a, 0x52525b, 0x3f3f46,
            0x27272a, 0x18181b, 0x09090b,
        ],
    ),
    (
        "red",
        [
            0xfef2f2, 0xfee2e2, 0xfecaca, 0xfca5a5, 0xf87171, 0xef4444, 0xdc2626, 0xb91c1c,
            0x991b1b, 0x7f1d1d, 0x450a0a,
        ],
    ),
    (
        "green",
        [
            0xf0fdf4, 0xdcfce7, 0xbbf7d0, 0x86efac, 0x4ade80, 0x22c55e, 0x16a34a, 0x15803d,
            0x166534, 0x14532d, 0x052e16,
        ],
    ),
    (
        "blue",
        [
            0xeff6ff, 0xdbeafe, 0xbfdbfe, 0x93c5fd, 0x60a5fa, 0x3b82f6, 0x2563eb, 0x1d4ed8,
            0x1e40af, 0x1e3a8a, 0x172554,
        ],
    ),
];

/// `white`, `black` or `name-shade`.
fn color(name: &str) -> Option<Color> {
    let rgb = match name {
        "white" => 0xff_ffff,
        "black" => 0,
        _ => {
            let (family, shade) = name.split_once('-')?;
            let shade = SHADES.iter().position(|&s| s == shade)?;
            PALETTE.iter().find(|(n, _)| *n == family)?.1[shade]
        }
    };
    let [_, r, g, b] = u32::to_be_bytes(rgb);
    Some(Color([r, g, b]))
}
