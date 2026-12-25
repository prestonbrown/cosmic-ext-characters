//! Drawing the popup and the toast. Colors come from the active COSMIC theme; only the rows in
//! view become widgets.

use cosmic::iced::{Alignment, Color, Font, Length, Padding, border};
use cosmic::widget::{self, container};
use cosmic::{Element, Theme};

use crate::app::{Message, Picked, Popup, TONES, Target, ToastKind};
use crate::fl;
use crate::fl::tone_name;
use crate::layout::{self, CELL, CELL_W, EMOJI_SIZE};
use crate::model::{Kind, Pos, Row};

mod popover;
mod shadow;

use shadow::shadowed;

/// Emoji cells name the color font: with the default fallback many emoji come out as monochrome
/// glyphs of other fonts.
const EMOJI_FONT: Font = Font::with_name("Noto Color Emoji");

/// Symbols are drawn smaller than emoji: they are line art, not pictures.
pub const SYMBOL_SIZE: f32 = 22.0;

const SOFT_ALPHA: f32 = 0.18;
const MUTED_ALPHA: f32 = 0.68;
const FAINT_ALPHA: f32 = 0.5;

/// The skin tone button shows a raised hand.
const HAND: &str = "\u{270B}";

#[derive(Clone, Copy)]
pub struct Palette {
    pub accent: Color,
    pub accent_soft: Color,
    pub text: Color,
    pub muted: Color,
    pub faint: Color,
    pub line: Color,
    pub background: Color,
    pub chip: Color,
    /// The panel's corner radius: the theme's medium step.
    pub radius: f32,
    /// The radius of cells and small buttons: the theme's small step.
    pub cell_radius: f32,
}

fn with_alpha(c: Color, a: f32) -> Color {
    Color { a, ..c }
}

impl Palette {
    pub fn current() -> Palette {
        let theme = cosmic::theme::active();
        let c = theme.cosmic();
        let accent: Color = c.accent_color().into();
        let text: Color = c.on_bg_color().into();
        Palette {
            accent,
            accent_soft: with_alpha(accent, SOFT_ALPHA),
            text,
            muted: with_alpha(text, MUTED_ALPHA),
            faint: with_alpha(text, FAINT_ALPHA),
            line: c.bg_divider().into(),
            background: c.bg_color().into(),
            chip: c.primary(false).base.into(),
            radius: c.corner_radii.radius_m[0],
            cell_radius: c.corner_radii.radius_s[0],
        }
    }
}

pub fn fill(color: Color, radius: f32) -> cosmic::style::Container<'static> {
    cosmic::style::Container::custom(move |_: &Theme| container::Style {
        background: Some(color.into()),
        border: border::rounded(radius),
        ..container::Style::default()
    })
}

/// A rounded box that tints the icons and text inside it.
pub fn tinted(
    color: Color,
    background: Option<Color>,
    radius: f32,
) -> cosmic::style::Container<'static> {
    cosmic::style::Container::custom(move |_: &Theme| container::Style {
        background: background.map(Into::into),
        icon_color: Some(color),
        text_color: Some(color),
        border: border::rounded(radius),
        ..container::Style::default()
    })
}

/// The ring and tint of a selected cell.
pub fn selected_look(pal: Palette) -> cosmic::style::Container<'static> {
    cosmic::style::Container::custom(move |_: &Theme| container::Style {
        background: Some(pal.accent_soft.into()),
        border: border::rounded(pal.cell_radius)
            .width(2.0)
            .color(pal.accent),
        ..container::Style::default()
    })
}

fn emoji_text<'a>(text: String, size: f32) -> widget::Text<'a, cosmic::Theme> {
    widget::text(text).size(size).font(EMOJI_FONT)
}

/// One button, cell-sized: an emoji in the color font, a symbol in the system font.
fn cell<'a>(pal: Palette, text: String, symbol: bool, selected: bool) -> Element<'a, Message> {
    let label = if symbol {
        widget::text(text).size(SYMBOL_SIZE)
    } else {
        emoji_text(text, EMOJI_SIZE)
    };
    let glyph = container(label)
        .center(Length::Fill)
        .width(CELL_W)
        .height(CELL);
    if selected {
        container(glyph)
            .width(CELL_W)
            .height(CELL)
            .class(selected_look(pal))
            .into()
    } else {
        glyph.into()
    }
}

fn category_icon(kind: Kind) -> widget::icon::Handle {
    let bytes: &'static [u8] = match kind {
        Kind::Recents | Kind::Results | Kind::Symbols => {
            include_bytes!("../../res/glyphs/recents.svg")
        }
        Kind::Group(0) => include_bytes!("../../res/glyphs/smileys.svg"),
        Kind::Group(1) => include_bytes!("../../res/glyphs/people.svg"),
        Kind::Group(2) => include_bytes!("../../res/glyphs/nature.svg"),
        Kind::Group(3) => include_bytes!("../../res/glyphs/food.svg"),
        Kind::Group(4) => include_bytes!("../../res/glyphs/travel.svg"),
        Kind::Group(5) => include_bytes!("../../res/glyphs/activities.svg"),
        Kind::Group(6) => include_bytes!("../../res/glyphs/objects.svg"),
        Kind::Group(7) => include_bytes!("../../res/glyphs/symbols.svg"),
        Kind::Group(_) => include_bytes!("../../res/glyphs/flags.svg"),
    };
    widget::icon::from_svg_bytes(bytes).symbolic(true)
}

fn category_bar<'a>(pal: Palette, p: &Popup) -> Element<'a, Message> {
    let current = p.current_kind();
    let kinds = std::iter::once(Kind::Recents)
        .chain((0..characters_data::group_names().len()).map(Kind::Group));
    let mut row = widget::Row::new().align_y(Alignment::Center);
    for kind in kinds {
        let active = current == Some(kind);
        let enabled = p.query.trim().is_empty();
        let (color, bg) = if active && enabled {
            (pal.accent, Some(pal.accent_soft))
        } else if enabled {
            (pal.muted, None)
        } else {
            (pal.faint, None)
        };
        let button = container(widget::icon(category_icon(kind)).size(20))
            .center(Length::Fill)
            .width(32)
            .height(32)
            .class(tinted(color, bg, 16.0));
        let area = widget::mouse_area(button);
        row = row.push(if enabled {
            area.on_press(Message::Category(kind))
        } else {
            area
        });
    }
    let expand = container(
        widget::icon(
            widget::icon::from_svg_bytes(include_bytes!("../../res/glyphs/expand.svg"))
                .symbolic(true),
        )
        .size(20),
    )
    .center(Length::Fill)
    .width(32)
    .height(32)
    .class(tinted(pal.muted, None, 16.0));
    row = row
        .push(
            container(widget::Space::new())
                .width(1)
                .height(20)
                .class(fill(pal.line, 0.0)),
        )
        .push(widget::mouse_area(expand).on_press(Message::OpenViewer));
    container(row)
        .center_x(Length::Fill)
        .height(layout::BAR_H)
        .align_y(Alignment::Center)
        .into()
}

fn tone_hand(tone: u8) -> String {
    characters_data::with_tone(HAND, tone)
}

fn tone_button<'a>(pal: Palette, p: &Popup) -> Element<'a, Message> {
    let face = container(emoji_text(tone_hand(p.config.default_tone), 20.0))
        .center(Length::Fill)
        .width(layout::TONE_BUTTON)
        .height(layout::TONE_BUTTON)
        .class(
            if p.chooser
                .as_ref()
                .is_some_and(|c| c.target == Target::Default)
            {
                selected_look(pal)
            } else {
                fill(pal.chip, layout::TONE_BUTTON as f32 / 2.0)
            },
        );
    widget::mouse_area(face).on_press(Message::ToneMenu).into()
}

fn header<'a>(pal: Palette, title: &str) -> Element<'a, Message> {
    container(widget::text::caption_heading(title.to_owned()))
        .height(crate::model::HEADER_H)
        .padding(Padding::from([0, 4]))
        .align_y(Alignment::Center)
        .class(tinted(pal.muted, None, 0.0))
        .into()
}

/// The visible rows of the grid, and only those.
fn grid<'a>(pal: Palette, p: &Popup) -> Element<'a, Message> {
    let mut column = widget::Column::new();
    let mut used = 0;
    let mut r = p.top;
    while used < p.shape.grid_h {
        let Some(row) = p.content.row(r) else { break };
        used += row.height();
        match row {
            Row::Header(section) => column = column.push(header(pal, &section.title)),
            Row::Cells {
                section,
                first,
                count,
            } => {
                let mut cells = widget::Row::new();
                for col in 0..count {
                    let Some(idx) = section.items.get(first + col) else {
                        break;
                    };
                    let pos = Pos { row: r, col };
                    let selected = p.sel == Some(pos);
                    if section.kind == Kind::Symbols {
                        let Some(c) = characters_data::unicode::get(idx) else {
                            continue;
                        };
                        cells = cells.push(
                            widget::mouse_area(cell(pal, c.ch().to_string(), true, selected))
                                .on_press(Message::ActivateSymbol {
                                    index: idx,
                                    keep_open: false,
                                    copy: false,
                                })
                                .on_enter(Message::Hover(pos)),
                        );
                        continue;
                    }
                    let Some(e) = characters_data::get(idx) else {
                        continue;
                    };
                    let shown = e.toned(p.config.tone_for(e.text()));
                    cells = cells.push(
                        widget::mouse_area(cell(pal, shown, false, selected))
                            .on_press(Message::Press { pos, emoji: idx })
                            .on_release(Message::Release(pos))
                            .on_exit(Message::Unpress(pos))
                            .on_right_press(Message::OpenTones(pos))
                            .on_enter(Message::Hover(pos)),
                    );
                }
                column = column.push(cells);
            }
        }
        r += 1;
    }
    if p.content.rows() == 0 {
        column = column.push(
            container(widget::text::body(fl!("no-matches")))
                .center(Length::Fill)
                .height(p.shape.grid_h)
                .width(Length::Fill)
                .class(tinted(pal.muted, None, 0.0)),
        );
    }
    container(column)
        .width(Length::Fill)
        .height(p.shape.grid_h)
        .clip(true)
        .into()
}

fn status<'a>(pal: Palette, p: &Popup) -> Element<'a, Message> {
    if let Some(chooser) = &p.chooser
        && let Some(tone) = chooser.tone()
    {
        let (face, name) = match chooser.target {
            Target::Default => (tone_hand(tone), None),
            Target::Own { emoji, .. } => match characters_data::get(emoji) {
                Some(e) => (e.toned(tone), Some(e.name())),
                None => (String::new(), None),
            },
        };
        let mut row = widget::Row::new()
            .spacing(8)
            .align_y(Alignment::Center)
            .push(emoji_text(face, 24.0));
        if let Some(name) = name {
            row = row.push(widget::text::body(name));
        }
        let tone = tone_name(tone.min(TONES as u8 - 1));
        row = row.push(container(widget::text::caption(tone)).class(tinted(pal.muted, None, 0.0)));
        return container(row)
            .padding(Padding::from([0, layout::PAD as u16]))
            .height(layout::STATUS_H)
            .align_y(Alignment::Center)
            .into();
    }
    let mut row = widget::Row::new().spacing(8).align_y(Alignment::Center);
    match p.selected() {
        Some(Picked::Emoji(idx)) => {
            let e = characters_data::get(idx).expect("a selected emoji is in the table");
            let tone = p.config.tone_for(e.text());
            row = row
                .push(emoji_text(e.toned(tone), 24.0))
                .push(widget::text::body(e.name()));
            if e.has_tones() && tone != 0 {
                let own = p.config.override_for(e.text()).is_some();
                let name = tone_name(tone).to_lowercase();
                let note = if own {
                    fl!("tone-note-own", tone = name)
                } else {
                    fl!("tone-note", tone = name)
                };
                row = row.push(
                    container(widget::text::caption(note)).class(tinted(pal.muted, None, 0.0)),
                );
            }
            row = row.push(widget::Space::new().width(Length::Fill));
            row = row.push(status_tail(pal, p));
        }
        Some(Picked::Symbol(idx)) => {
            let c = characters_data::unicode::get(idx).expect("a selected symbol is in the table");
            let name = container(
                widget::text::body(c.display_name())
                    .wrapping(cosmic::iced::widget::text::Wrapping::None),
            )
            .width(Length::Fill)
            .clip(true);
            row = row
                .push(widget::text(c.ch().to_string()).size(SYMBOL_SIZE))
                .push(name)
                .push(
                    container(widget::text::caption(characters_data::unicode::code_label(
                        c.ch(),
                    )))
                    .class(tinted(pal.muted, None, 0.0)),
                )
                .push(status_tail(pal, p));
        }
        None => {
            row = row.push(
                container(widget::text::caption(fl!("nothing-selected")))
                    .class(tinted(pal.muted, None, 0.0)),
            );
        }
    }
    container(row)
        .padding(Padding::from([0, layout::PAD as u16]))
        .height(layout::STATUS_H)
        .align_y(Alignment::Center)
        .into()
}

/// The right end of the status line: "Copied", the count of symbols that did not fit with the key
/// that opens them in the viewer, or what Enter does.
fn status_tail<'a>(pal: Palette, p: &Popup) -> Element<'a, Message> {
    let muted =
        |text: String| container(widget::text::caption(text)).class(tinted(pal.muted, None, 0.0));
    let mut row = widget::Row::new().spacing(8).align_y(Alignment::Center);
    if p.flash {
        row = row.push(
            container(widget::text::caption(fl!("status-copied")))
                .class(tinted(pal.accent, None, 0.0)),
        );
    } else if p.more_symbols > 0 {
        row = row
            .push(muted(fl!("more-symbols", count = p.more_symbols)))
            .push(kbd(pal, "Ctrl+E"));
    } else {
        let verb = if p.config.copy_only {
            fl!("status-copy")
        } else {
            fl!("status-insert")
        };
        row = row.push(kbd(pal, &fl!("key-enter"))).push(muted(verb));
    }
    row.into()
}

/// A key name in a small outlined chip.
fn kbd<'a>(pal: Palette, key: &str) -> Element<'a, Message> {
    container(widget::text::caption(key.to_owned()))
        .padding(Padding::from([1, 6]))
        .class(cosmic::style::Container::custom(move |_: &Theme| {
            container::Style {
                border: border::rounded(pal.cell_radius.min(6.0))
                    .width(1.0)
                    .color(pal.line),
                text_color: Some(pal.muted),
                ..container::Style::default()
            }
        }))
        .into()
}

fn divider<'a>(pal: Palette) -> Element<'a, Message> {
    container(widget::Space::new())
        .width(Length::Fill)
        .height(1)
        .class(fill(pal.line, 0.0))
        .into()
}

/// The popup's surface: transparent over the whole output, with the panel at its place. A click
/// anywhere but on the panel closes it.
pub fn popup<'a>(p: &'a Popup) -> Element<'a, Message> {
    if p.silent {
        return widget::Space::new().into();
    }
    let window = p.window.rect();
    cosmic::iced::widget::responsive(move |size| {
        let (x, y) = crate::focus::place(window, (size.width as i32, size.height as i32));
        let pad = layout::SHADOW_PAD as i32;
        let panel = shadowed(
            widget::mouse_area(panel(p)).on_press(Message::Noop).into(),
            Palette::current().radius,
            p.shape.panel_h(),
        );
        let placed = container(panel)
            .padding(Padding {
                left: (x - pad).max(0) as f32,
                top: (y - pad).max(0) as f32,
                ..Padding::ZERO
            })
            .width(Length::Fill)
            .height(Length::Fill);
        widget::mouse_area(placed).on_press(Message::Outside).into()
    })
    .into()
}

/// The surface at the text cursor: the panel with its shadow and nothing around it.
pub fn caret_panel<'a>(p: &'a Popup) -> Element<'a, Message> {
    shadowed(
        widget::mouse_area(panel(p)).on_press(Message::Noop).into(),
        Palette::current().radius,
        p.shape.panel_h(),
    )
}

/// The panel itself: a rounded hairline-bordered box.
fn panel<'a>(p: &'a Popup) -> Element<'a, Message> {
    let pal = Palette::current();
    // The field's icons are embedded: a named icon would load the whole icon theme index and keep it.
    let glyph = |bytes: &'static [u8]| {
        widget::icon(widget::icon::from_svg_bytes(bytes).symbolic(true)).size(16)
    };
    let mut field = widget::text_input(fl!("search-placeholder"), &p.query)
        .style(cosmic::theme::TextInput::Search)
        .padding([0, 8])
        .id(crate::app::search_id())
        .on_input(Message::Query)
        .leading_icon(
            container(glyph(include_bytes!("../../res/glyphs/search.svg")))
                .padding(8)
                .into(),
        )
        .width(Length::Fill);
    if !p.query.is_empty() {
        field = field.trailing_icon(
            widget::button::custom(glyph(include_bytes!("../../res/glyphs/clear.svg")))
                .class(cosmic::theme::Button::Icon)
                .on_press(Message::Query(String::new()))
                .padding(8)
                .into(),
        );
    }
    let top = widget::Row::new()
        .spacing(8)
        .align_y(Alignment::Center)
        .push(field)
        .push(tone_button(pal, p));
    let body = grid(pal, p);
    let mut column = widget::Column::new()
        .push(
            container(top)
                .padding(Padding::from([
                    layout::PAD as u16,
                    layout::PAD as u16,
                    0,
                    layout::PAD as u16,
                ]))
                .height(layout::PAD + layout::FIELD_H),
        )
        .push(widget::Space::new().height(layout::GAP))
        .push(container(body).padding(Padding::from([0, layout::PAD as u16])))
        .push(status(pal, p));
    if p.shape.bar {
        column = column.push(divider(pal)).push(category_bar(pal, p));
    }
    // The hairline is a line-colored rounded fill with the panel's fill inset by its width.
    let inner = container(column)
        .width(Length::Fill)
        .height(Length::Fill)
        .class(fill(
            pal.background,
            (pal.radius - layout::BORDER as f32).max(0.0),
        ));
    let panel = container(inner)
        .padding(layout::BORDER as u16)
        .width(layout::PANEL_W)
        .height(p.shape.panel_h())
        .class(fill(pal.line, pal.radius));
    // The popover floats in a layer over the panel, so the grid under it does not move.
    let mut layers = cosmic::iced::widget::Stack::new().push(panel);
    if p.undo.is_some() {
        layers = layers.push(undo_toast(pal, p.shape));
    }
    if let Some(chooser) = &p.chooser {
        layers = layers.push(popover::layer(pal, p, chooser));
    }
    if p.help {
        layers = layers.push(popover::help_layer(pal, p.shape.panel_h()));
    }
    layers.into()
}

/// The toast inside the panel after "Reset tones", over the status line.
fn undo_toast<'a>(pal: Palette, shape: layout::Shape) -> Element<'a, Message> {
    let row = widget::Row::new()
        .spacing(16)
        .align_y(Alignment::Center)
        .push(widget::text::body(fl!("toast-tones-reset")))
        .push(widget::button::text(fl!("toast-undo")).on_press(Message::UndoReset));
    let inner = container(row)
        .padding(Padding::from([0, 4]).left(16))
        .height(layout::STATUS_H - 6)
        .align_y(Alignment::Center)
        .class(tinted(
            pal.text,
            Some(pal.background),
            (layout::STATUS_H / 2) as f32,
        ));
    let pill = container(inner)
        .padding(1)
        .class(fill(pal.line, (layout::STATUS_H / 2) as f32));
    let bar = if shape.bar { layout::BAR_H } else { 0 };
    container(pill)
        .width(layout::PANEL_W)
        .height(shape.panel_h())
        .padding(Padding::ZERO.bottom((bar + layout::BORDER + 2) as u16))
        .align_x(Alignment::Center)
        .align_y(Alignment::End)
        .into()
}

/// The toast: a pill saying that the character was copied.
pub fn toast<'a>(emoji: &str, kind: ToastKind) -> Element<'a, Message> {
    let pal = Palette::current();
    let mut row = widget::Row::new().spacing(8).align_y(Alignment::Center);
    if !emoji.is_empty() {
        row = row.push(emoji_text(emoji.to_owned(), 24.0));
    }
    let before = match kind {
        ToastKind::Copied => fl!("toast-copied-before"),
        ToastKind::FailedCopied => fl!("toast-failed-before"),
    };
    row = row
        .push(widget::text::body(before))
        .push(kbd(pal, "Ctrl+V"))
        .push(widget::text::body(fl!("toast-copied-after")));
    let inner = container(row)
        .padding(Padding::from([0, 18]))
        .align_x(Alignment::Center)
        .align_y(Alignment::Center)
        .width(Length::Fill)
        .height(Length::Fill)
        .class(tinted(
            pal.text,
            Some(pal.background),
            (layout::TOAST_H / 2 - 1) as f32,
        ));
    container(inner)
        .padding(1)
        .width(layout::TOAST_W)
        .height(layout::TOAST_H)
        .class(fill(pal.line, (layout::TOAST_H / 2) as f32))
        .into()
}
