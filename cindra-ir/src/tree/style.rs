//! Compiled styles. These are the IR's own types, so it needs no layout crate.

use serde::{Deserialize, Serialize};

/// Declarations to apply in order. A `:class` patch is also a `Style`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Style {
    pub base: Vec<Decl>,
    /// Applied on top of `base` while the node is in that state.
    pub variants: Vec<(State, Vec<Decl>)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum State {
    Hover,
    Active,
    Focus,
    Disabled,
}

/// One property.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum Decl {
    // Layout
    Display(Display),
    FlexDirection(FlexDirection),
    FlexWrap(bool),
    FlexGrow(f32),
    FlexShrink(f32),
    Width(Length),
    Height(Length),
    MinWidth(Length),
    MinHeight(Length),
    MaxWidth(Length),
    MaxHeight(Length),
    /// Pixels.
    Padding(Side, f32),
    Margin(Side, Length),
    /// Pixels.
    Gap(f32),
    AlignItems(Align),
    AlignContent(Distribute),
    JustifyContent(Distribute),
    // Paint
    Background(Color),
    /// Corner radius in pixels.
    Radius(f32),
    TextColor(Color),
    /// Width of the border on every side, in pixels. It takes up room.
    BorderWidth(f32),
    BorderColor(Color),
    // Text
    /// From 100 to 900; 400 is regular and 700 bold.
    FontWeight(u16),
    /// Font size in pixels. It changes how big text is, so unlike the paint
    /// declarations it can move things.
    FontSize(f32),
    /// The size an item starts from before it grows or shrinks.
    FlexBasis(Length),
}

impl Decl {
    /// True if changing this property cannot move anything.
    pub fn is_paint_only(&self) -> bool {
        matches!(
            self,
            Self::Background(_) | Self::Radius(_) | Self::TextColor(_) | Self::BorderColor(_)
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Display {
    Flex,
    None,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum FlexDirection {
    Row,
    Column,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum Length {
    Auto,
    Px(f32),
    /// 100.0 is the whole of the parent.
    Percent(f32),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Side {
    Top,
    Right,
    Bottom,
    Left,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Align {
    Start,
    Center,
    End,
    Stretch,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Distribute {
    Start,
    Center,
    End,
    Stretch,
    SpaceBetween,
    SpaceAround,
    SpaceEvenly,
}

/// Opaque RGB.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Color(pub [u8; 3]);
