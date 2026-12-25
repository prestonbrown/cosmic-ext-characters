//! Every size the popup uses, in logical pixels. The popup surface covers the output; the panel is
//! placed inside it (see `focus::place`).

use crate::model::{CELL_H, COLS, HEADER_H};

pub const CELL_W: u32 = 44;
pub const CELL: u32 = CELL_H;
/// Eight cells, the padding on both sides and the hairline border.
pub const PANEL_W: u32 = (COLS as u32) * CELL_W + 2 * PAD + 2 * BORDER;
pub const PAD: u32 = 12;
pub const FIELD_H: u32 = 40;
/// Height of the area the rows scroll in.
pub const GRID_H: u32 = 296;
pub const STATUS_H: u32 = 40;
pub const BAR_H: u32 = 44;
pub const BORDER: u32 = 1;
pub const EMOJI_SIZE: f32 = 24.0;
pub const TONE_BUTTON: u32 = 40;
pub const GAP: u32 = 8;

/// Transparent border around the panel; the drop shadow is drawn into it. At the text cursor it is
/// also the gap to the text.
pub const SHADOW_PAD: u32 = 12;
/// How far the centered panel stays from the edges of the output.
pub const EDGE_GAP: u32 = 32;
/// The width of the surface at the text cursor.
pub const CARET_W: u32 = PANEL_W + 2 * SHADOW_PAD;

/// How much of the panel fits: all of it, or on a small screen fewer rows and then no category bar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Shape {
    pub grid_h: u32,
    pub bar: bool,
}

/// The least grid worth keeping the category bar for: a section's title and three rows.
const BAR_GRID_H: u32 = HEADER_H + 3 * CELL_H;
/// The least grid at all: a section's title and one row.
const MIN_GRID_H: u32 = HEADER_H + CELL_H;
/// The panel without its grid and category bar.
const FRAME_H: u32 = 2 * BORDER + PAD + FIELD_H + GAP + STATUS_H;

impl Shape {
    pub const FULL: Shape = Shape {
        grid_h: GRID_H,
        bar: true,
    };

    /// The tallest panel at the text cursor, border included, that needs no more than `room`.
    pub fn within(room: u32) -> Shape {
        let grid = room.saturating_sub(2 * SHADOW_PAD + FRAME_H);
        if grid >= BAR_GRID_H + BAR_H {
            Shape {
                grid_h: (grid - BAR_H).min(GRID_H),
                bar: true,
            }
        } else {
            Shape {
                grid_h: grid.max(MIN_GRID_H),
                bar: false,
            }
        }
    }

    pub fn panel_h(self) -> u32 {
        FRAME_H + self.grid_h + if self.bar { BAR_H } else { 0 }
    }

    /// The height of the surface at the text cursor.
    pub fn caret_h(self) -> u32 {
        self.panel_h() + 2 * SHADOW_PAD
    }
}

/// The room for a surface below or above a cursor `cursor_h` high, whichever is more, wherever the
/// cursor is on an output `output_h` high.
pub fn room_at_cursor(output_h: u32, cursor_h: u32) -> u32 {
    output_h.saturating_sub(cursor_h) / 2
}

/// The panel's height.
pub const PANEL_H: u32 = 2 * BORDER + PAD + FIELD_H + GAP + GRID_H + STATUS_H + BAR_H;

pub const TOAST_W: u32 = 440;
pub const TOAST_H: u32 = 52;
/// Distance of the toast from the bottom of the screen.
pub const TOAST_MARGIN: i32 = 56;

/// The skin tone popover: a row of six faces, and under the hand button a title, the tone's name
/// and the menu rows.
pub const POP_PAD: u32 = 8;
pub const POP_FACE: u32 = 40;
pub const POP_FACE_GAP: u32 = 2;
pub const POP_W: u32 = 6 * POP_FACE + 5 * POP_FACE_GAP + 2 * POP_PAD;
pub const POP_TITLE_H: u32 = 24;
pub const POP_NAME_H: u32 = 24;
pub const POP_RULE_H: u32 = 9;
pub const POP_ROW_H: u32 = 32;
/// Space between the popover and what it belongs to, and the least space to the panel's edge.
const POP_GAP: u32 = 4;

/// The list of keys.
pub const HELP_W: u32 = 320;

/// The popover's height: the faces alone, or the whole menu with `rows` rows.
pub fn popover_h(menu: Option<usize>) -> u32 {
    let faces = POP_FACE + 2 * POP_PAD;
    match menu {
        None => faces,
        Some(rows) => faces + POP_TITLE_H + POP_NAME_H + POP_RULE_H + rows as u32 * POP_ROW_H,
    }
}

/// A box in panel coordinates.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Box2 {
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
}

/// Where a `w` by `h` popover goes: centered above `anchor`, below it when there is no room above,
/// and always inside the panel, which is `panel_h` high.
pub fn popover_at(anchor: Box2, w: u32, h: u32, panel_h: u32) -> (u32, u32) {
    let max_x = PANEL_W.saturating_sub(w + POP_GAP);
    let max_y = panel_h.saturating_sub(h + POP_GAP);
    let x = (anchor.x + anchor.w / 2)
        .saturating_sub(w / 2)
        .clamp(POP_GAP, max_x);
    let y = match anchor.y.checked_sub(h + POP_GAP) {
        Some(above) if above >= POP_GAP => above,
        _ => anchor.y + anchor.h + POP_GAP,
    };
    (x, y.min(max_y))
}

/// The hand button's box.
pub const TONE_BUTTON_BOX: Box2 = Box2 {
    x: PANEL_W - BORDER - PAD - TONE_BUTTON,
    y: BORDER + PAD,
    w: TONE_BUTTON,
    h: TONE_BUTTON,
};

/// Where the grid starts, from the panel's top left.
pub const GRID_X: u32 = BORDER + PAD;
pub const GRID_Y: u32 = BORDER + PAD + FIELD_H + GAP;

#[cfg(test)]
mod tests {
    use super::*;

    fn cell(x: u32, y: u32) -> Box2 {
        Box2 { x, y, w: 44, h: 40 }
    }

    // The panel is 378 by 442; the six faces are 266 by 56.
    #[test]
    fn the_popover_sits_centered_above_its_cell() {
        assert_eq!((POP_W, popover_h(None)), (266, 56));
        assert_eq!(popover_at(cell(145, 200), 266, 56, 442), (34, 140));
    }

    #[test]
    fn the_popover_stays_inside_at_the_left_and_right_edges() {
        assert_eq!(popover_at(cell(13, 200), 266, 56, 442), (4, 140));
        assert_eq!(popover_at(cell(321, 200), 266, 56, 442), (108, 140));
    }

    #[test]
    fn the_popover_goes_below_when_there_is_no_room_above() {
        assert_eq!(popover_at(cell(145, 63), 266, 56, 442), (34, 107));
        assert_eq!(popover_at(cell(145, 64), 266, 56, 442), (34, 4));
    }

    #[test]
    fn a_tall_popover_is_held_inside_the_bottom_edge() {
        assert_eq!(popover_at(cell(145, 200), 266, 300, 442), (34, 138));
    }

    #[test]
    fn a_popover_stays_inside_a_short_panel() {
        assert_eq!(popover_at(cell(145, 100), 266, 56, 194), (34, 40));
        assert_eq!(popover_at(TONE_BUTTON_BOX, 266, 185, 194), (108, 5));
    }

    // Around the grid: 2 border, 12 padding, 40 field, 8 gap, 40 status, 44 bar; 24 of shadow.
    #[test]
    fn the_panel_at_the_cursor_is_as_tall_as_there_is_room() {
        let full = Shape {
            grid_h: 296,
            bar: true,
        };
        assert_eq!(Shape::within(2000), full);
        assert_eq!(Shape::within(466), full);
        assert_eq!((full.panel_h(), full.caret_h()), (442, 466));
        // 1080 pixels at 125 %: 864 logical, a cursor of 20.
        let room = room_at_cursor(864, 20);
        assert_eq!(room, 422);
        let less = Shape::within(room);
        assert_eq!(
            less,
            Shape {
                grid_h: 252,
                bar: true
            }
        );
        assert_eq!(less.caret_h(), 422);
        // At 200 %: 540 logical. The bar gives its place to a third row.
        let small = Shape::within(room_at_cursor(540, 20));
        assert_eq!(
            small,
            Shape {
                grid_h: 134,
                bar: false
            }
        );
        assert_eq!(small.caret_h(), 260);
    }

    #[test]
    fn the_bar_stays_while_three_rows_fit_and_one_row_always_does() {
        assert_eq!(
            Shape::within(318),
            Shape {
                grid_h: 148,
                bar: true
            }
        );
        assert_eq!(
            Shape::within(317),
            Shape {
                grid_h: 191,
                bar: false
            }
        );
        assert_eq!(
            Shape::within(100),
            Shape {
                grid_h: 68,
                bar: false
            }
        );
    }
}
