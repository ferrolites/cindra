//! Resolves IR styles into layout, paint and text settings.
//!
//! Layers apply in order. A box with no background paints nothing. Variants change
//! only the background.

use cindra_ir::{
    Align, Decl, Display, Distribute, FlexDirection, Length, NodeKind, Side, State, Style,
};
use taffy::style_helpers::{auto, length, percent};

use crate::ui::{PaintStyle, Rgb, TextStyle};

/// A style turned into what the tree takes.
pub(crate) struct Resolved {
    pub layout: taffy::Style,
    pub paint: PaintStyle,
    pub text: TextStyle,
}

/// Layout rules that follow from where a node is, not from what the module says.
///
/// A scroll container lets its contents run past its edge, so it needs the
/// overflow set. And what is directly inside one must not shrink to fit: that
/// would make every row squash instead of the list getting longer.
pub(crate) fn place(kind: NodeKind, parent_scrolls: bool, style: &mut taffy::Style) {
    if kind == NodeKind::Scroll {
        style.overflow = taffy::Point {
            x: taffy::Overflow::Visible,
            y: taffy::Overflow::Scroll,
        };
    }
    if parent_scrolls {
        style.flex_shrink = 0.0;
    }
}

/// A border given a width and no colour.
const DEFAULT_BORDER: Rgb = [0x52, 0x52, 0x5b];

/// The paint settings found so far while applying declarations.
#[derive(Clone, Copy, Default)]
struct Paint {
    /// `None` until a background is declared: the box is then not painted.
    background: Option<Rgb>,
    radius: f32,
    border_width: f32,
    border: Option<Rgb>,
    text: TextStyle,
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
            // A background that only a variant gives still makes a box.
            fill: active.background.is_some(),
            base: base.background.unwrap_or_default(),
            hover: hover.background.unwrap_or_default(),
            active: active.background.unwrap_or_default(),
            radius: f64::from(base.radius),
            border_width: f64::from(base.border_width),
            border: base.border.unwrap_or(DEFAULT_BORDER),
        },
        text: base.text,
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
        Decl::FlexBasis(l) => style.flex_basis = dimension(l),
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
        Decl::Background(color) => paint.background = Some(color.0),
        Decl::Radius(px) => paint.radius = px,
        Decl::TextColor(color) => paint.text.color = color.0,
        Decl::FontSize(px) => paint.text.size = px,
        Decl::FontWeight(weight) => paint.text.weight = weight,
        Decl::BorderColor(color) => paint.border = Some(color.0),
        Decl::BorderWidth(px) => {
            paint.border_width = px;
            style.border = taffy::Rect {
                left: length(px),
                right: length(px),
                top: length(px),
                bottom: length(px),
            };
        }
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
    #[test]
    fn no_background_means_nothing_is_painted() {
        let plain = style(vec![Decl::Width(Length::Px(10.0))]);
        assert!(!resolve(&[&plain]).paint.fill);

        let coloured = style(vec![Decl::Background(Color([1, 2, 3]))]);
        assert!(resolve(&[&coloured]).paint.fill);
    }

    #[test]
    fn font_size_and_text_colour_reach_the_text_style() {
        let own = style(vec![
            Decl::FontSize(28.0),
            Decl::TextColor(Color([9, 8, 7])),
        ]);
        let text = resolve(&[&own]).text;
        assert_eq!(text.size, 28.0);
        assert_eq!(text.color, [9, 8, 7]);
        assert_eq!(resolve(&[&style(vec![])]).text, TextStyle::default());
    }
}
