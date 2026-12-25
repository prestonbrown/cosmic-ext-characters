//! The grid as data: sections of emoji laid out in rows of [`COLS`] cells, the selection, and the
//! scroll position. Only the rows in view become widgets, so nothing here is sized by the number
//! of emoji and nothing is allocated per emoji except a result or recents list.

use std::ops::Range;

pub const COLS: usize = 8;
/// Height of a row of cells and of a section header, in logical pixels.
pub const CELL_H: u32 = 40;
pub const HEADER_H: u32 = 28;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Items {
    /// A run of table entries, such as one group.
    Range(Range<usize>),
    /// Table entries picked out by a search or the recents.
    List(Vec<u32>),
}

impl Items {
    pub fn len(&self) -> usize {
        match self {
            Items::Range(r) => r.len(),
            Items::List(l) => l.len(),
        }
    }

    pub fn get(&self, i: usize) -> Option<usize> {
        match self {
            Items::Range(r) => (i < r.len()).then(|| r.start + i),
            Items::List(l) => l.get(i).map(|&e| e as usize),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Recents,
    Group(usize),
    Results,
    /// Characters from the Unicode name tables, listed after the emoji results.
    Symbols,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Section {
    pub title: String,
    pub kind: Kind,
    pub items: Items,
}

/// A cell: a row of cells (not counting headers) and a column in it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pos {
    pub row: usize,
    pub col: usize,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Row<'a> {
    Header(&'a Section),
    Cells {
        section: &'a Section,
        first: usize,
        count: usize,
    },
}

impl Row<'_> {
    pub fn height(&self) -> u32 {
        match self {
            Row::Header(_) => HEADER_H,
            Row::Cells { .. } => CELL_H,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Content {
    sections: Vec<Section>,
    cols: usize,
}

impl Content {
    /// Empty sections are dropped.
    pub fn new(sections: Vec<Section>) -> Content {
        Content::with_cols(COLS, sections)
    }

    /// Rows of `cols` cells instead of the popup's [`COLS`].
    pub fn with_cols(cols: usize, sections: Vec<Section>) -> Content {
        Content {
            sections: sections.into_iter().filter(|s| s.items.len() > 0).collect(),
            cols: cols.max(1),
        }
    }

    pub fn cols(&self) -> usize {
        self.cols
    }

    fn cell_rows(&self, len: usize) -> usize {
        len.div_ceil(self.cols)
    }

    pub fn sections(&self) -> &[Section] {
        &self.sections
    }

    pub fn rows(&self) -> usize {
        self.sections
            .iter()
            .map(|s| 1 + self.cell_rows(s.items.len()))
            .sum()
    }

    pub fn row(&self, mut r: usize) -> Option<Row<'_>> {
        for s in &self.sections {
            let n = self.cell_rows(s.items.len());
            if r == 0 {
                return Some(Row::Header(s));
            }
            r -= 1;
            if r < n {
                let first = r * self.cols;
                return Some(Row::Cells {
                    section: s,
                    first,
                    count: (s.items.len() - first).min(self.cols),
                });
            }
            r -= n;
        }
        None
    }

    /// The row a section's header is on.
    pub fn section_row(&self, section: usize) -> usize {
        self.sections[..section]
            .iter()
            .map(|s| 1 + self.cell_rows(s.items.len()))
            .sum()
    }

    /// The section whose rows include row `r`.
    pub fn section_at(&self, r: usize) -> Option<usize> {
        let mut start = 0;
        for (i, s) in self.sections.iter().enumerate() {
            let end = start + 1 + self.cell_rows(s.items.len());
            if r < end {
                return Some(i);
            }
            start = end;
        }
        None
    }

    /// The section of kind `kind`, if the content has one.
    pub fn section_of(&self, kind: Kind) -> Option<usize> {
        self.sections.iter().position(|s| s.kind == kind)
    }

    pub fn first_cell(&self) -> Option<Pos> {
        (0..self.rows())
            .find(|&r| matches!(self.row(r), Some(Row::Cells { .. })))
            .map(|row| Pos { row, col: 0 })
    }

    fn cell_count(&self, row: usize) -> usize {
        match self.row(row) {
            Some(Row::Cells { count, .. }) => count,
            _ => 0,
        }
    }

    /// The kind of the section holding the cell at `pos`.
    pub fn kind_at(&self, pos: Pos) -> Option<Kind> {
        match self.row(pos.row)? {
            Row::Cells { section, .. } => Some(section.kind),
            Row::Header(_) => None,
        }
    }

    /// The table entry under `pos`.
    pub fn item_at(&self, pos: Pos) -> Option<usize> {
        match self.row(pos.row)? {
            Row::Cells {
                section,
                first,
                count,
            } if pos.col < count => section.items.get(first + pos.col),
            _ => None,
        }
    }

    /// The cell that holds table entry `item`, if any does.
    pub fn pos_of(&self, item: usize) -> Option<Pos> {
        (0..self.rows()).find_map(|row| {
            (0..self.cell_count(row))
                .map(|col| Pos { row, col })
                .find(|&p| self.item_at(p) == Some(item))
        })
    }

    fn next_cell_row(&self, from: usize, down: bool) -> Option<usize> {
        if down {
            (from + 1..self.rows()).find(|&r| self.cell_count(r) > 0)
        } else {
            (0..from).rev().find(|&r| self.cell_count(r) > 0)
        }
    }

    /// One cell left or right, wrapping to the neighboring row.
    pub fn step_across(&self, pos: Pos, forward: bool) -> Pos {
        if forward {
            if pos.col + 1 < self.cell_count(pos.row) {
                return Pos {
                    col: pos.col + 1,
                    ..pos
                };
            }
            match self.next_cell_row(pos.row, true) {
                Some(row) => Pos { row, col: 0 },
                None => pos,
            }
        } else if pos.col > 0 {
            Pos {
                col: pos.col - 1,
                ..pos
            }
        } else {
            match self.next_cell_row(pos.row, false) {
                Some(row) => Pos {
                    row,
                    col: self.cell_count(row) - 1,
                },
                None => pos,
            }
        }
    }

    /// `rows` rows of cells down (positive) or up, keeping the column where the row is long enough
    /// and stopping at the first or last row.
    pub fn step_down(&self, pos: Pos, rows: i32) -> Pos {
        let mut at = pos.row;
        for _ in 0..rows.unsigned_abs() {
            match self.next_cell_row(at, rows > 0) {
                Some(r) => at = r,
                None => break,
            }
        }
        Pos {
            row: at,
            col: pos.col.min(self.cell_count(at).saturating_sub(1)),
        }
    }

    /// The topmost row that still fills `height` pixels down to the end.
    pub fn max_top(&self, height: u32) -> usize {
        let mut used = 0;
        let mut top = self.rows();
        while top > 0 {
            let h = self.row(top - 1).map_or(0, |r| r.height());
            if used + h > height {
                break;
            }
            used += h;
            top -= 1;
        }
        top
    }

    /// The scroll position that shows row `row` completely, moving as little as possible. A first
    /// row of cells brings its header along.
    pub fn top_to_show(&self, top: usize, row: usize, height: u32) -> usize {
        let wanted = match self.row(row.wrapping_sub(1)) {
            Some(Row::Header(_)) if row > 0 => row - 1,
            _ => row,
        };
        if wanted < top {
            return wanted;
        }
        let mut top = top;
        loop {
            let used: u32 = (top..=row)
                .filter_map(|r| self.row(r))
                .map(|r| r.height())
                .sum();
            if used <= height || top >= row {
                return top;
            }
            top += 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sec(title: &str, kind: Kind, items: Items) -> Section {
        Section {
            title: title.into(),
            kind,
            items,
        }
    }

    /// Recents of 3, then a group of 10 entries 100..110: rows are
    /// 0 header, 1 cells(3), 2 header, 3 cells(8), 4 cells(2).
    fn sample() -> Content {
        Content::new(vec![
            sec("Recent", Kind::Recents, Items::List(vec![7, 8, 9])),
            sec("Faces", Kind::Group(0), Items::Range(100..110)),
        ])
    }

    #[test]
    fn rows_count_headers_and_partial_rows() {
        assert_eq!(sample().rows(), 5);
    }

    #[test]
    fn rows_describe_their_cells() {
        let c = sample();
        assert!(matches!(c.row(0), Some(Row::Header(s)) if s.title == "Recent"));
        assert!(matches!(
            c.row(1),
            Some(Row::Cells {
                first: 0,
                count: 3,
                ..
            })
        ));
        assert!(matches!(c.row(2), Some(Row::Header(s)) if s.title == "Faces"));
        assert!(matches!(
            c.row(3),
            Some(Row::Cells {
                first: 0,
                count: 8,
                ..
            })
        ));
        assert!(matches!(
            c.row(4),
            Some(Row::Cells {
                first: 8,
                count: 2,
                ..
            })
        ));
        assert!(c.row(5).is_none());
    }

    #[test]
    fn empty_sections_vanish() {
        let c = Content::new(vec![
            sec("Recent", Kind::Recents, Items::List(vec![])),
            sec("Faces", Kind::Group(0), Items::Range(0..1)),
        ]);
        assert_eq!(c.rows(), 2);
        assert_eq!(c.section_of(Kind::Recents), None);
    }

    #[test]
    fn items_come_from_a_range_or_a_list() {
        let c = sample();
        assert_eq!(c.item_at(Pos { row: 1, col: 2 }), Some(9));
        assert_eq!(c.item_at(Pos { row: 1, col: 3 }), None);
        assert_eq!(c.item_at(Pos { row: 3, col: 0 }), Some(100));
        assert_eq!(c.item_at(Pos { row: 4, col: 1 }), Some(109));
        assert_eq!(
            c.item_at(Pos { row: 0, col: 0 }),
            None,
            "a header holds no cell"
        );
    }

    #[test]
    fn section_lookup_by_row_and_by_kind() {
        let c = sample();
        assert_eq!(c.section_row(1), 2);
        assert_eq!(c.section_at(1), Some(0));
        assert_eq!(c.section_at(2), Some(1));
        assert_eq!(c.section_at(4), Some(1));
        assert_eq!(c.section_at(5), None);
        assert_eq!(c.section_of(Kind::Group(0)), Some(1));
    }

    #[test]
    fn the_first_cell_skips_the_header() {
        assert_eq!(sample().first_cell(), Some(Pos { row: 1, col: 0 }));
        assert_eq!(Content::default().first_cell(), None);
    }

    #[test]
    fn right_wraps_to_the_next_row_and_left_wraps_back() {
        let c = sample();
        assert_eq!(
            c.step_across(Pos { row: 1, col: 2 }, true),
            Pos { row: 3, col: 0 },
            "past the last recent, onto the next section's first row"
        );
        assert_eq!(
            c.step_across(Pos { row: 3, col: 0 }, false),
            Pos { row: 1, col: 2 }
        );
        assert_eq!(
            c.step_across(Pos { row: 4, col: 1 }, true),
            Pos { row: 4, col: 1 },
            "the last cell stays"
        );
        assert_eq!(
            c.step_across(Pos { row: 1, col: 0 }, false),
            Pos { row: 1, col: 0 },
            "the first cell stays"
        );
    }

    #[test]
    fn down_keeps_the_column_and_clamps_it_to_a_short_row() {
        let c = sample();
        assert_eq!(
            c.step_down(Pos { row: 3, col: 5 }, 1),
            Pos { row: 4, col: 1 }
        );
        assert_eq!(
            c.step_down(Pos { row: 1, col: 2 }, 1),
            Pos { row: 3, col: 2 }
        );
        assert_eq!(
            c.step_down(Pos { row: 4, col: 1 }, -1),
            Pos { row: 3, col: 1 }
        );
        assert_eq!(
            c.step_down(Pos { row: 3, col: 6 }, -1),
            Pos { row: 1, col: 2 }
        );
    }

    #[test]
    fn down_and_up_stop_at_the_ends() {
        let c = sample();
        assert_eq!(
            c.step_down(Pos { row: 4, col: 0 }, 5),
            Pos { row: 4, col: 0 }
        );
        assert_eq!(
            c.step_down(Pos { row: 1, col: 1 }, -5),
            Pos { row: 1, col: 1 }
        );
        assert_eq!(
            c.step_down(Pos { row: 1, col: 0 }, 5),
            Pos { row: 4, col: 0 }
        );
    }

    #[test]
    fn max_top_fills_the_view_to_the_end() {
        // Heights: header 28, cells 40, header 28, cells 40, cells 40 = 176.
        let c = sample();
        assert_eq!(c.max_top(300), 0, "all of it fits");
        assert_eq!(c.max_top(100), 3, "40 + 40 fit, a third row would make 108");
        assert_eq!(c.max_top(108), 2, "28 + 40 + 40 is exactly 108");
    }

    #[test]
    fn showing_a_row_scrolls_as_little_as_possible() {
        let c = sample();
        // A 100 px view holds two rows of cells.
        assert_eq!(c.top_to_show(0, 1, 100), 0);
        assert_eq!(
            c.top_to_show(3, 1, 100),
            0,
            "row 1 is the first cells row: header 0 comes too"
        );
        assert_eq!(
            c.top_to_show(0, 4, 100),
            3,
            "rows 3 and 4 fit; the header row 2 scrolls away"
        );
        assert_eq!(c.top_to_show(3, 4, 100), 3, "already visible");
    }

    #[test]
    fn showing_a_first_row_of_cells_brings_its_header() {
        let c = sample();
        assert_eq!(c.top_to_show(3, 3, 300), 2);
    }
}
