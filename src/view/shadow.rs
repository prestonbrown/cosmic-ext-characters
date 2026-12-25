//! The panel's drop shadow, built from pieces: the software renderer draws none.

use std::f32::consts::{FRAC_PI_2, PI};

use cosmic::iced::{Background, Color, Gradient, Length, gradient};
use cosmic::widget::{self, container};
use cosmic::{Element, Theme};

use super::{fill, with_alpha};
use crate::app::Message;
use crate::layout;

/// Alpha of the shadow right at the panel's edge. It ends after a few pixels, so on a white page more
/// than this looks like a thick gray frame.
const SHADOW_PEAK_ALPHA: f32 = 0.2;
/// Gradient stops per shadow strip.
const SHADOW_STRIP_STOPS: usize = 6;
/// Tiles per side in a shadow corner.
const SHADOW_CORNER_TILES: usize = 8;

fn shadow_alpha(distance: f32) -> f32 {
    let fade = 1.0 - distance.clamp(0.0, 1.0);
    SHADOW_PEAK_ALPHA * fade * fade
}

/// A strip of shadow fading along `angle` (iced angles: 0 points up).
fn shadow_strip<'a>(width: f32, height: f32, angle: f32) -> Element<'a, Message> {
    let mut g = gradient::Linear::new(angle);
    for step in 0..=SHADOW_STRIP_STOPS {
        let at = step as f32 / SHADOW_STRIP_STOPS as f32;
        g = g.add_stop(at, with_alpha(Color::BLACK, shadow_alpha(at)));
    }
    let background = Background::Gradient(Gradient::Linear(g));
    container(widget::Space::new())
        .width(width)
        .height(height)
        .class(cosmic::style::Container::custom(move |_: &Theme| {
            container::Style {
                background: Some(background),
                ..container::Style::default()
            }
        }))
        .into()
}

/// A shadow corner: a square of flat tiles whose rows and columns are listed by their distance
/// from the panel, in drawing order.
fn shadow_corner<'a>(rows: &[usize], columns: &[usize]) -> Element<'a, Message> {
    let reach = layout::SHADOW_PAD as f32;
    let tile = reach / SHADOW_CORNER_TILES as f32;
    let mut grid = widget::Column::new();
    for &y in rows {
        let mut line = widget::Row::new();
        for &x in columns {
            let distance = ((x as f32 + 0.5) * tile).hypot((y as f32 + 0.5) * tile) / reach;
            line = line.push(
                container(widget::Space::new())
                    .width(tile)
                    .height(tile)
                    .class(fill(with_alpha(Color::BLACK, shadow_alpha(distance)), 0.0)),
            );
        }
        grid = grid.push(line);
    }
    grid.into()
}

/// The shadow's darkest shade under the panel's four rounded corners, which would otherwise show
/// the surface's transparency through the cut-out.
fn corner_underlay<'a>(radius: f32, panel_h: u32) -> Element<'a, Message> {
    let square = || {
        container(widget::Space::new())
            .width(radius)
            .height(radius)
            .class(fill(with_alpha(Color::BLACK, SHADOW_PEAK_ALPHA), 0.0))
    };
    let edge = || {
        widget::Row::new()
            .push(square())
            .push(widget::Space::new().width(Length::Fill))
            .push(square())
    };
    container(
        widget::Column::new()
            .push(edge())
            .push(widget::Space::new().height(Length::Fill))
            .push(edge()),
    )
    .width(layout::PANEL_W)
    .height(panel_h)
    .into()
}

/// The panel with its soft shadow. The software renderer draws no shadows, so this is built from
/// pieces that paint only the shadow's own pixels: a gradient strip along each edge and a small
/// grid of flat tiles in each corner, fading out from the panel.
pub(super) fn shadowed<'a>(
    panel: Element<'a, Message>,
    radius: f32,
    panel_h: u32,
) -> Element<'a, Message> {
    let reach = layout::SHADOW_PAD as f32;
    let (w, h) = (layout::PANEL_W as f32, panel_h as f32);
    let tiles = SHADOW_CORNER_TILES;
    let order = |near_start: bool| -> Vec<usize> {
        if near_start {
            (0..tiles).rev().collect()
        } else {
            (0..tiles).collect()
        }
    };
    let corner = |top: bool, left: bool| shadow_corner(&order(top), &order(left));
    let body = cosmic::iced::widget::stack![corner_underlay(radius, panel_h), panel];
    widget::Column::new()
        .push(
            widget::Row::new()
                .push(corner(true, true))
                .push(shadow_strip(w, reach, 0.0))
                .push(corner(true, false)),
        )
        .push(
            widget::Row::new()
                .push(shadow_strip(reach, h, 3.0 * FRAC_PI_2))
                .push(body)
                .push(shadow_strip(reach, h, FRAC_PI_2)),
        )
        .push(
            widget::Row::new()
                .push(corner(false, true))
                .push(shadow_strip(w, reach, PI))
                .push(corner(false, false)),
        )
        .into()
}
