//! How the window is laid out at its width.

/// The sidebar and its spacing.
const SIDEBAR: u32 = 232;
/// The detail pane beside the grid, and its spacing.
const DETAIL: u32 = 308;
/// The window's own padding and the grid pane's.
const PADDING: u32 = 40;
const CELL: u32 = 48;
pub const MAX_COLS: usize = 10;
/// The context drawer beside the panes.
const DRAWER: u32 = 488;
/// A window too narrow to share with the drawer has it laid over the panes.
const SHARES_WITH_DRAWER: u32 = 880;

pub fn shares_with_drawer(width: u32) -> bool {
    width >= SHARES_WITH_DRAWER
}

/// The width left for the panes.
pub fn room(width: u32, drawer: bool) -> u32 {
    if drawer && shares_with_drawer(width) {
        width - DRAWER
    } else {
        width
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shape {
    /// Sidebar, grid and detail side by side.
    Wide,
    /// The detail is a strip under the grid.
    Medium,
    /// The sidebar is a dropdown over the grid too.
    Narrow,
}

pub fn shape(width: u32) -> Shape {
    match width {
        880.. => Shape::Wide,
        560.. => Shape::Medium,
        _ => Shape::Narrow,
    }
}

/// Cells in a row of the grid.
pub fn cols(width: u32) -> usize {
    let side = match shape(width) {
        Shape::Wide => SIDEBAR + DETAIL,
        Shape::Medium => SIDEBAR,
        Shape::Narrow => 0,
    };
    ((width.saturating_sub(side + PADDING) / CELL) as usize).clamp(4, MAX_COLS)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn panes_fold_away_as_the_window_narrows() {
        assert_eq!(shape(880), Shape::Wide);
        assert_eq!(shape(879), Shape::Medium);
        assert_eq!(shape(560), Shape::Medium);
        assert_eq!(shape(360), Shape::Narrow);
    }

    #[test]
    fn an_open_drawer_takes_its_width_from_a_wide_window_only() {
        assert_eq!(room(1080, true), 592);
        assert_eq!(room(1080, false), 1080);
        assert_eq!(room(700, true), 700);
    }

    #[test]
    fn the_grid_has_as_many_cells_as_fit() {
        assert_eq!(cols(1080), 10);
        // 880 - 232 - 308 - 40 = 300.
        assert_eq!(cols(880), 6);
        // 700 - 232 - 40 = 428.
        assert_eq!(cols(700), 8);
        assert_eq!(cols(360), 6);
        assert_eq!(cols(100), 4);
    }
}
