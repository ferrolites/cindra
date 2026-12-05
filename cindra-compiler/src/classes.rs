//! Utility classes, named and measured as in Tailwind.
//!
//! One class becomes a few style declarations. A unit of spacing is 4 pixels, so
//! `p-4` is 16. Classes apply in the order written, so the rightmost wins.
//!
//! Text colour and size are inherited in CSS and not in the IR, so they are kept
//! apart here and handed down by `emit`.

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
    /// `overflow-y-auto` or `overflow-y-scroll`.
    pub scrolls: bool,
    /// `flex`: lay children out in a row, where a block would stack them.
    pub flex: bool,
    pub direction: Option<FlexDirection>,
}

const SPACING: f32 = 4.0;

/// Adds one class to `out`. The error says why it is not accepted.
pub(crate) fn apply(class: &str, out: &mut Classes) -> Result<(), String> {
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

    let base = &mut out.base;
    match class {
        "flex" => out.flex = true,
        "hidden" => base.push(Decl::Display(Display::None)),
        "flex-row" => out.direction = Some(FlexDirection::Row),
        "flex-col" => out.direction = Some(FlexDirection::Column),
        "flex-wrap" => base.push(Decl::FlexWrap(true)),
        "flex-1" | "grow" => base.push(Decl::FlexGrow(1.0)),
        "shrink-0" => base.push(Decl::FlexShrink(0.0)),
        "overflow-y-auto" | "overflow-y-scroll" => out.scrolls = true,
        "items-start" => base.push(Decl::AlignItems(Align::Start)),
        "items-center" => base.push(Decl::AlignItems(Align::Center)),
        "items-end" => base.push(Decl::AlignItems(Align::End)),
        "items-stretch" => base.push(Decl::AlignItems(Align::Stretch)),
        "justify-start" => base.push(Decl::JustifyContent(Distribute::Start)),
        "justify-center" => base.push(Decl::JustifyContent(Distribute::Center)),
        "justify-end" => base.push(Decl::JustifyContent(Distribute::End)),
        "justify-between" => base.push(Decl::JustifyContent(Distribute::SpaceBetween)),
        "justify-around" => base.push(Decl::JustifyContent(Distribute::SpaceAround)),
        "justify-evenly" => base.push(Decl::JustifyContent(Distribute::SpaceEvenly)),
        "w-full" => base.push(Decl::Width(Length::Percent(100.0))),
        "h-full" => base.push(Decl::Height(Length::Percent(100.0))),
        "rounded" => base.push(Decl::Radius(4.0)),
        "rounded-md" => base.push(Decl::Radius(6.0)),
        "rounded-lg" => base.push(Decl::Radius(8.0)),
        "rounded-xl" => base.push(Decl::Radius(12.0)),
        "rounded-full" => base.push(Decl::Radius(9999.0)),
        "text-xs" => out.font_size = Some(12.0),
        "text-sm" => out.font_size = Some(14.0),
        "text-base" => out.font_size = Some(16.0),
        "text-lg" => out.font_size = Some(18.0),
        "text-xl" => out.font_size = Some(20.0),
        "text-2xl" => out.font_size = Some(24.0),
        "text-3xl" => out.font_size = Some(30.0),
        _ => return apply_valued(class, out),
    }
    Ok(())
}

/// Classes that end in a number or a colour.
fn apply_valued(class: &str, out: &mut Classes) -> Result<(), String> {
    let unknown = || {
        let hint = if class.starts_with("border") {
            "; borders are not drawn yet"
        } else if class.starts_with("font-") {
            "; there is only one font weight so far"
        } else {
            ""
        };
        format!("unsupported class `{class}`{hint}")
    };
    let (name, value) = class.split_once('-').ok_or_else(unknown)?;

    match name {
        "bg" => out
            .base
            .push(Decl::Background(color(value).ok_or_else(unknown)?)),
        "text" => out.text_color = Some(color(value).ok_or_else(unknown)?),
        _ => {
            let units: f32 = value
                .parse()
                .ok()
                .filter(|n| *n >= 0.0)
                .ok_or_else(unknown)?;
            let px = units * SPACING;
            let sides: &[Side] = match name.get(1..).unwrap_or("") {
                "" => &[Side::Top, Side::Right, Side::Bottom, Side::Left],
                "x" => &[Side::Left, Side::Right],
                "y" => &[Side::Top, Side::Bottom],
                "t" => &[Side::Top],
                "r" => &[Side::Right],
                "b" => &[Side::Bottom],
                "l" => &[Side::Left],
                _ => &[],
            };
            match name {
                "gap" => out.base.push(Decl::Gap(px)),
                "w" => out.base.push(Decl::Width(Length::Px(px))),
                "h" => out.base.push(Decl::Height(Length::Px(px))),
                "p" | "px" | "py" | "pt" | "pr" | "pb" | "pl" => {
                    out.base
                        .extend(sides.iter().map(|&side| Decl::Padding(side, px)));
                }
                "m" | "mx" | "my" | "mt" | "mr" | "mb" | "ml" => {
                    out.base
                        .extend(sides.iter().map(|&side| Decl::Margin(side, Length::Px(px))));
                }
                _ => return Err(unknown()),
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
