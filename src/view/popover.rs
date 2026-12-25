//! The skin tone popover: a small box floating beside the emoji or the hand button it belongs to.

use cosmic::iced::widget::opaque;
use cosmic::iced::{Alignment, Color, Length, Padding, border};
use cosmic::widget::{self, container};
use cosmic::{Element, Theme};

use super::{Palette, emoji_text, fill, selected_look, tinted, tone_hand};
use crate::app::{Chooser, KEYS, MenuRow, Message, Popup, TONES, Target};
use crate::fl;
use crate::fl::tone_name;
use crate::{keymap, layout};

/// A layer over the whole panel holding the popover at its place. A click on the layer beside the
/// popover closes it and reaches nothing underneath.
pub fn layer<'a>(pal: Palette, p: &'a Popup, chooser: &'a Chooser) -> Element<'a, Message> {
    let (anchor, menu) = match chooser.target {
        Target::Default => (layout::TONE_BUTTON_BOX, Some(chooser.rows.len())),
        Target::Own { at, .. } => (p.cell_box(at), None),
    };
    let height = layout::popover_h(menu);
    let (x, y) = layout::popover_at(anchor, layout::POP_W, height, p.shape.panel_h());
    let boxed = container(widget::mouse_area(body(pal, p, chooser)).on_press(Message::Noop))
        .width(layout::POP_W)
        .height(height)
        .class(frame(pal));
    let placed = container(boxed)
        .padding(Padding {
            left: x as f32,
            top: y as f32,
            ..Padding::ZERO
        })
        .width(layout::PANEL_W)
        .height(p.shape.panel_h());
    opaque(widget::mouse_area(placed).on_press(Message::CloseChooser))
}

/// An opaque box with a firm outline, to stand out from the panel it floats over.
fn frame(pal: Palette) -> cosmic::style::Container<'static> {
    cosmic::style::Container::custom(move |_: &Theme| container::Style {
        background: Some(pal.chip.into()),
        icon_color: Some(pal.text),
        text_color: Some(pal.text),
        border: border::rounded(pal.radius.min(12.0))
            .width(1.0)
            .color(pal.faint),
        ..container::Style::default()
    })
}

fn body<'a>(pal: Palette, p: &'a Popup, chooser: &'a Chooser) -> Element<'a, Message> {
    let (emoji, chosen) = match chooser.target {
        Target::Default => (None, p.config.default_tone),
        Target::Own { emoji, .. } => {
            let e = characters_data::get(emoji);
            let chosen = e.map_or(0, |e| p.config.tone_for(e.text()));
            (e, chosen)
        }
    };
    let mut faces = widget::Row::new().spacing(layout::POP_FACE_GAP);
    for tone in 0..TONES as u8 {
        let text = emoji.map_or_else(|| tone_hand(tone), |e| e.toned(tone));
        let look = if chooser.tone() == Some(tone) {
            selected_look(pal)
        } else if chosen == tone {
            fill(pal.accent_soft, pal.cell_radius)
        } else {
            fill(Color::TRANSPARENT, pal.cell_radius)
        };
        let face = container(emoji_text(text, 24.0))
            .center(Length::Fill)
            .width(layout::POP_FACE)
            .height(layout::POP_FACE)
            .class(look);
        faces = faces.push(
            widget::mouse_area(face)
                .on_press(Message::ChooseTone(tone))
                .on_enter(Message::FocusChoice(usize::from(tone))),
        );
    }
    let mut column = widget::Column::new().padding(layout::POP_PAD as u16);
    if chooser.target != Target::Default {
        return column.push(faces).into();
    }
    let line = |content: Element<'a, Message>, height: u32| {
        container(content)
            .padding(Padding::from([0, 4]))
            .width(Length::Fill)
            .height(height)
            .align_y(Alignment::Center)
    };
    let shown = chooser.tone().unwrap_or(p.config.default_tone).min(5);
    column = column
        .push(line(
            widget::text::heading(fl!("tone-title")).into(),
            layout::POP_TITLE_H,
        ))
        .push(faces)
        .push(
            line(
                widget::text::caption(tone_name(shown)).into(),
                layout::POP_NAME_H,
            )
            .class(tinted(pal.muted, None, 0.0)),
        )
        .push(
            container(
                container(widget::Space::new())
                    .width(Length::Fill)
                    .height(1)
                    .class(fill(pal.line, 0.0)),
            )
            .height(layout::POP_RULE_H)
            .align_y(Alignment::Center),
        );
    for (i, row) in chooser.rows.iter().enumerate() {
        let (label, message) = match row {
            MenuRow::ResetTones => (fl!("tone-reset"), Message::ResetTones),
            MenuRow::Insert => (fl!("insert-on"), Message::SetCopyOnly(!p.config.copy_only)),
            MenuRow::Shortcuts => (fl!("keys-title"), Message::ToggleHelp),
        };
        let focused = chooser.focus == TONES + i;
        let label = widget::text::body(label);
        let content: Element<'a, Message> = if *row == MenuRow::Insert {
            let switch =
                widget::toggler(!p.config.copy_only).on_toggle(|on| Message::SetCopyOnly(!on));
            widget::Row::new()
                .align_y(Alignment::Center)
                .push(label.width(Length::Fill))
                .push(switch)
                .into()
        } else {
            label.into()
        };
        let entry = line(content, layout::POP_ROW_H).class(if focused {
            selected_look(pal)
        } else {
            fill(Color::TRANSPARENT, pal.cell_radius)
        });
        column = column.push(
            widget::mouse_area(entry)
                .on_press(message)
                .on_enter(Message::FocusChoice(TONES + i)),
        );
    }
    column.into()
}

/// The list of the popup's keys, floating over the panel.
pub fn help_layer<'a>(pal: Palette, panel_h: u32) -> Element<'a, Message> {
    let mut column = widget::Column::new()
        .spacing(2)
        .padding(Padding::from([8, 12]))
        .push(widget::text::heading(fl!("keys-title")));
    for (group, lines) in keymap::listing(KEYS) {
        column = column.push(
            container(widget::text::caption_heading(fl::key_text(group)))
                .padding(Padding::from([6, 0, 0, 0]))
                .class(tinted(pal.muted, None, 0.0)),
        );
        for (keys, label) in lines {
            column = column.push(
                widget::Row::new()
                    .spacing(8)
                    .push(widget::text::caption(keys).width(Length::Fixed(120.0)))
                    .push(widget::text::caption(fl::key_text(label))),
            );
        }
    }
    let boxed = container(widget::mouse_area(widget::scrollable(column)).on_press(Message::Noop))
        .width(layout::HELP_W)
        .max_height((panel_h - 2 * layout::GAP) as f32)
        .class(frame(pal));
    let placed = container(boxed)
        .center_x(Length::Fixed(layout::PANEL_W as f32))
        .center_y(Length::Fixed(panel_h as f32));
    opaque(widget::mouse_area(placed).on_press(Message::CloseChooser))
}
