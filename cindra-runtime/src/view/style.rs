//! Turning the IR's styles into what the tree understands.
//!
//! A node's look is layers of declarations: its own style first, then any
//! `:class` patches that are switched on, each overriding the last. Resolving them
//! gives a layout style for Taffy and a paint style for the painter.
//!
//! Limits for now: nothing is transparent, so a box with no background paints
//! black; `TextColor` is ignored because nothing draws text; and variants
//! (`hover:`, `active:`) can change paint only, never layout.

use cindra_ir::{Align, Decl, Display, Distribute, FlexDirection, Length, Side, State, Style};
use taffy::style_helpers::{auto, length, percent};

use crate::ui::{PaintStyle, Rgb};

/// A style turned into what the tree takes.
pub(crate) struct Resolved {
    pub layout: taffy::Style,
    pub paint: PaintStyle,
}

/// The paint settings found so far while applying declarations.
#[derive(Clone, Copy, Default)]
struct Paint {
    background: Rgb,
    radius: f32,
}

/// Applies `layers` in order, later ones overriding earlier ones.
pub(crate) fn resolve(layers: &[&Style]) -> Resolved {
    let mut layout = taffy::Style::default();
    let mut base = Paint::default();
    for layer in layers {
        for decl in &layer.base {
            apply(decl, &mut layout, &mut base);
        }
    }

    let hover = with_variants(base, layers, State::Hover);
    let active = with_variants(hover, layers, State::Active);
    Resolved {
        layout,
        paint: PaintStyle {
            base: base.background,
            hover: hover.background,
            active: active.background,
            radius: f64::from(base.radius),
        },
    }
}

/// `start` with the paint declarations of every variant for `state` on top.
fn with_variants(start: Paint, layers: &[&Style], state: State) -> Paint {
    let mut paint = start;
    let mut ignored = taffy::Style::default();
    for layer in layers {
        for (variant, decls) in &layer.variants {
            if *variant == state {
                for decl in decls.iter().filter(|d| d.is_paint_only()) {
                    apply(decl, &mut ignored, &mut paint);
                }
            }
        }
    }
    paint
}

fn apply(decl: &Decl, style: &mut taffy::Style, paint: &mut Paint) {
    match *decl {
        Decl::Display(Display::Flex) => style.display = taffy::Display::Flex,
        Decl::Display(Display::None) => style.display = taffy::Display::None,
        Decl::FlexDirection(FlexDirection::Row) => style.flex_direction = taffy::FlexDirection::Row,
        Decl::FlexDirection(FlexDirection::Column) => {
            style.flex_direction = taffy::FlexDirection::Column;
        }
        Decl::FlexWrap(true) => style.flex_wrap = taffy::FlexWrap::Wrap,
        Decl::FlexWrap(false) => style.flex_wrap = taffy::FlexWrap::NoWrap,
        Decl::FlexGrow(n) => style.flex_grow = n,
        Decl::FlexShrink(n) => style.flex_shrink = n,
        Decl::Width(l) => style.size.width = dimension(l),
        Decl::Height(l) => style.size.height = dimension(l),
        Decl::MinWidth(l) => style.min_size.width = length_or_auto(l),
        Decl::MinHeight(l) => style.min_size.height = length_or_auto(l),
        Decl::MaxWidth(l) => style.max_size.width = length_or_auto(l),
        Decl::MaxHeight(l) => style.max_size.height = length_or_auto(l),
        Decl::Padding(side, px) => match side {
            Side::Top => style.padding.top = length(px),
            Side::Right => style.padding.right = length(px),
            Side::Bottom => style.padding.bottom = length(px),
            Side::Left => style.padding.left = length(px),
        },
        Decl::Margin(side, l) => match side {
            Side::Top => style.margin.top = length_or_auto(l),
            Side::Right => style.margin.right = length_or_auto(l),
            Side::Bottom => style.margin.bottom = length_or_auto(l),
            Side::Left => style.margin.left = length_or_auto(l),
        },
        Decl::Gap(px) => {
            style.gap.width = length(px);
            style.gap.height = length(px);
        }
        Decl::AlignItems(a) => style.align_items = align_items(a),
        Decl::AlignContent(d) => style.align_content = distribute(d),
        Decl::JustifyContent(d) => style.justify_content = distribute(d),
        Decl::Background(color) => paint.background = color.0,
        Decl::Radius(px) => paint.radius = px,
        Decl::TextColor(_) => {}
    }
}

fn dimension(l: Length) -> taffy::Dimension {
    match l {
        Length::Auto => auto(),
        Length::Px(px) => length(px),
        Length::Percent(p) => percent(p / 100.0),
    }
}

fn length_or_auto(l: Length) -> taffy::LengthPercentageAuto {
    match l {
        Length::Auto => auto(),
        Length::Px(px) => length(px),
        Length::Percent(p) => percent(p / 100.0),
    }
}

fn align_items(a: Align) -> taffy::AlignItems {
    match a {
        Align::Start => taffy::AlignItems::FLEX_START,
        Align::Center => taffy::AlignItems::CENTER,
        Align::End => taffy::AlignItems::FLEX_END,
        Align::Stretch => taffy::AlignItems::STRETCH,
    }
}

fn distribute(d: Distribute) -> taffy::AlignContent {
    match d {
        Distribute::Start => taffy::AlignContent::FLEX_START,
        Distribute::Center => taffy::AlignContent::CENTER,
        Distribute::End => taffy::AlignContent::FLEX_END,
        Distribute::Stretch => taffy::AlignContent::STRETCH,
        Distribute::SpaceBetween => taffy::AlignContent::SPACE_BETWEEN,
        Distribute::SpaceAround => taffy::AlignContent::SPACE_AROUND,
        Distribute::SpaceEvenly => taffy::AlignContent::SPACE_EVENLY,
    }
}

#[cfg(test)]
mod tests {
    use cindra_ir::Color;

    use super::*;

    fn style(base: Vec<Decl>) -> Style {
        Style {
            base,
            variants: vec![],
        }
    }

    #[test]
    fn layout_declarations_reach_the_taffy_style() {
        let own = style(vec![
            Decl::FlexDirection(FlexDirection::Column),
            Decl::Width(Length::Px(120.0)),
            Decl::Padding(Side::Left, 8.0),
            Decl::Gap(4.0),
        ]);
        let resolved = resolve(&[&own]);
        assert_eq!(resolved.layout.flex_direction, taffy::FlexDirection::Column);
        assert_eq!(resolved.layout.size.width, length(120.0));
        assert_eq!(resolved.layout.padding.left, length(8.0));
        assert_eq!(resolved.layout.padding.right, length(0.0));
        assert_eq!(resolved.layout.gap.width, length(4.0));
    }

    #[test]
    fn later_layers_override_earlier_ones() {
        let own = style(vec![
            Decl::Background(Color([1, 1, 1])),
            Decl::Width(Length::Px(10.0)),
        ]);
        let patch = style(vec![Decl::Background(Color([2, 2, 2]))]);
        let resolved = resolve(&[&own, &patch]);
        assert_eq!(resolved.paint.base, [2, 2, 2]);
        assert_eq!(resolved.layout.size.width, length(10.0));
    }

    #[test]
    fn hover_builds_on_base_and_active_builds_on_hover() {
        let own = Style {
            base: vec![Decl::Background(Color([10, 10, 10])), Decl::Radius(6.0)],
            variants: vec![
                (State::Hover, vec![Decl::Background(Color([20, 20, 20]))]),
                (State::Active, vec![Decl::Background(Color([30, 30, 30]))]),
            ],
        };
        let paint = resolve(&[&own]).paint;
        assert_eq!(paint.base, [10, 10, 10]);
        assert_eq!(paint.hover, [20, 20, 20]);
        assert_eq!(paint.active, [30, 30, 30]);
        assert_eq!(paint.radius, 6.0);

        // With no active variant, pressing keeps the hover colour.
        let no_active = Style {
            variants: vec![(State::Hover, vec![Decl::Background(Color([20, 20, 20]))])],
            ..own
        };
        assert_eq!(resolve(&[&no_active]).paint.active, [20, 20, 20]);
    }

    #[test]
    fn variants_cannot_change_layout() {
        let own = Style {
            base: vec![Decl::Width(Length::Px(10.0))],
            variants: vec![(State::Hover, vec![Decl::Width(Length::Px(99.0))])],
        };
        assert_eq!(resolve(&[&own]).layout.size.width, length(10.0));
    }

    #[test]
    fn percent_is_a_whole_number_in_the_ir_and_a_fraction_in_taffy() {
        let own = style(vec![Decl::Width(Length::Percent(50.0))]);
        assert_eq!(resolve(&[&own]).layout.size.width, percent(0.5));
    }
}
