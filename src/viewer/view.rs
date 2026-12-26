//! Drawing the viewer: symbol sets on the left, the grid in the middle, the selected character on
//! the right. Colors come from the active COSMIC theme.

use characters_data::unicode::{self, Char};
use cosmic::iced::{Alignment, Font, Length, Padding, font, widget::text::Wrapping};
use cosmic::widget::{self, container, menu};
use cosmic::{Element, Theme};

use super::app::{
    CopyAs, Drawer, MenuAction, Message, PICKER_H, STRIP_H, Viewer, drawer_page_id, entries,
    search_id,
};
use super::key::{KeyMessage, ONE_ROW_W};
use super::keys::KEYS;
use super::sets::{Listing, SETS};
use super::shape::{self, Shape};
use super::shown;
use crate::keymap;
use crate::keys::State;
use crate::model::{CELL_H, HEADER_H, Pos, Row};
use crate::view::{Palette, SYMBOL_SIZE, fill, selected_look, tinted};
use crate::{NAME, fl};

const SIDEBAR_W: u32 = 224;
const DETAIL_W: u32 = 300;
const CELL_W: u32 = 48;
const PANE_RADIUS: f32 = 12.0;
const BIG_GLYPH: f32 = 72.0;

/// The header's View menu.
pub fn menu_bar(app: &Viewer) -> Element<'_, Message> {
    let view = vec![
        menu::Item::Button(fl!("menu-settings"), None, MenuAction::Settings),
        menu::Item::Button(fl!("menu-shortcuts"), None, MenuAction::Shortcuts),
        menu::Item::Divider,
        menu::Item::Button(fl!("menu-about", app = NAME), None, MenuAction::About),
    ];
    widget::responsive_menu_bar()
        .item_height(menu::ItemHeight::Dynamic(40))
        .item_width(menu::ItemWidth::Uniform(260))
        .into_element(
            cosmic::Application::core(app),
            &app.binds,
            app.menus.id(),
            Message::Surface,
            vec![(fl!("menu-view"), view)],
        )
}

/// The settings page in the context drawer.
pub fn settings(app: &Viewer) -> Element<'_, Message> {
    let config = &app.config;
    let tone = widget::dropdown(
        &app.tone_names,
        Some(usize::from(config.default_tone.min(5))),
        |i| Message::SetTone(i as u8),
    );
    let section = widget::settings::section()
        .title(fl!("settings-popup"))
        .add(
            widget::settings::item::builder(fl!("insert-on"))
                .toggler(!config.copy_only, Message::SetInsert),
        )
        .add(widget::settings::item::builder(fl!("settings-tone")).control(tone))
        .add(
            widget::settings::item::builder(fl!("settings-at-cursor"))
                .toggler(config.at_cursor, Message::SetAtCursor),
        );
    let mut page = widget::Column::new().spacing(16).push(section);
    if let Some(key) = key_section(app) {
        page = page.push(key);
    }
    drawer_page(page)
}

/// The switch for Super+;, showing what the key does now.
fn key_section(app: &Viewer) -> Option<Element<'_, Message>> {
    let key = app.key.as_ref()?;
    let state = key.state.as_ref()?;
    let taken = match state {
        State::Taken(what) => Some(what),
        _ => None,
    };
    let says = match taken {
        Some(what) => fl!("keys-switch-used-by", what = what.as_str()),
        None => fl!("keys-offer-super"),
    };
    // A switch cannot take a key from something else: that is the button under it.
    let switch = widget::toggler(*state == State::Ours).on_toggle_maybe(
        taken
            .is_none()
            .then_some(|on| Message::Key(KeyMessage::Switch(on))),
    );
    let mut section = widget::settings::section()
        .title(fl!("keys-title-settings"))
        .add(
            widget::settings::item::builder(fl!("keys-switch"))
                .description(says)
                .control(switch),
        );
    if taken.is_some() {
        section = section.add(widget::settings::item_row(vec![
            widget::button::standard(fl!("keys-replace"))
                .on_press(Message::Key(KeyMessage::Replace))
                .into(),
        ]));
    }
    if key.failed {
        section = section.add(widget::settings::item_row(vec![
            widget::text::body(fl!("keys-failed")).into(),
        ]));
    }
    Some(section.into())
}

/// The line above the panes while Super+; is not set.
fn key_offer<'a>(pal: Palette, app: &Viewer) -> Element<'a, Message> {
    let key = app.key.as_ref();
    let (mut says, action) = match key.and_then(|k| k.state.as_ref()) {
        Some(State::Taken(what)) => (
            fl!("keys-used-by", what = what.as_str()),
            widget::button::standard(fl!("keys-open-settings"))
                .on_press(Message::ToggleDrawer(Drawer::Settings)),
        ),
        _ => (
            fl!("keys-offer-line"),
            widget::button::suggested(fl!("keys-set-up")).on_press(Message::Key(KeyMessage::SetUp)),
        ),
    };
    if key.is_some_and(|k| k.failed) {
        says = fl!("keys-failed");
    }
    let buttons = widget::Row::new().spacing(8).push(action).push(
        widget::button::standard(fl!("keys-not-now")).on_press(Message::Key(KeyMessage::NotNow)),
    );
    let body: Element<'a, Message> = if app.room < ONE_ROW_W {
        widget::Column::new()
            .spacing(8)
            .push(widget::text::body(says))
            .push(buttons)
            .into()
    } else {
        widget::Row::new()
            .spacing(12)
            .align_y(Alignment::Center)
            .push(widget::text::body(says).width(Length::Fill))
            .push(buttons)
            .into()
    };
    pane(
        pal,
        container(body)
            .padding(Padding::from([0, 12]))
            .width(Length::Fill)
            .height(Length::Fill)
            .align_y(Alignment::Center)
            .into(),
    )
    .width(Length::Fill)
    .height(app.offer_height() - 8)
    .into()
}

/// A page of the context drawer, marked so that the keyboard can be put on the drawer.
pub fn drawer_page<'a>(page: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
    container(page).id(drawer_page_id()).into()
}

/// The key list in the context drawer, from the table the window handles its keys with.
pub fn shortcuts<'a>() -> Element<'a, Message> {
    let mut column = widget::Column::new().spacing(16);
    for (group, lines) in keymap::listing(KEYS) {
        let mut section = widget::settings::section().title(fl::key_text(group));
        for (keys, label) in lines {
            section = section.add(widget::settings::item(
                fl::key_text(label),
                widget::text::body(keys),
            ));
        }
        column = column.push(section);
    }
    drawer_page(column)
}

pub fn search_field(app: &Viewer) -> Element<'_, Message> {
    let mut field = widget::search_input(fl!("viewer-search"), &app.query)
        .id(search_id())
        .on_input(Message::Query)
        .on_submit(|_| Message::Copy(CopyAs::Character))
        .width(Length::Fill);
    // The clear button is there only when there is something to clear.
    if !app.query.is_empty() {
        field = field.on_clear(Message::Query(String::new()));
    }
    container(field).max_width(380.0).into()
}

fn pane<'a>(pal: Palette, body: Element<'a, Message>) -> container::Container<'a, Message, Theme> {
    container(body).class(fill(pal.chip, PANE_RADIUS))
}

fn nav_item<'a>(
    pal: Palette,
    glyph: &str,
    name: String,
    count: usize,
    active: bool,
    message: Message,
) -> Element<'a, Message> {
    let row = widget::Row::new()
        .spacing(12)
        .align_y(Alignment::Center)
        .push(
            container(widget::text(glyph.to_owned()).size(16))
                .width(24)
                .center_x(Length::Fixed(24.0)),
        )
        .push(widget::text::body(name).width(Length::Fill))
        .push(
            container(widget::text::caption(count.to_string())).class(tinted(pal.muted, None, 0.0)),
        );
    let look = if active {
        tinted(pal.accent, Some(pal.accent_soft), 8.0)
    } else {
        tinted(pal.text, None, 8.0)
    };
    widget::mouse_area(
        container(row)
            .padding(Padding::from([8, 12]))
            .width(Length::Fill)
            .class(look),
    )
    .on_press(message)
    .into()
}

fn nav_title<'a>(pal: Palette, text: String) -> Element<'a, Message> {
    container(widget::text::caption_heading(text))
        .padding(Padding::from([10, 12, 4, 12]))
        .class(tinted(pal.muted, None, 0.0))
        .into()
}

fn sidebar<'a>(pal: Palette, app: &Viewer) -> Element<'a, Message> {
    let browsing = app.query.trim().is_empty();
    let mine = [
        (
            Listing::Recent,
            "\u{25F7}",
            fl!("viewer-recent"),
            app.recent.len(),
        ),
        (
            Listing::Favorites,
            "\u{2606}",
            fl!("viewer-favorites"),
            app.favorite_characters().len(),
        ),
    ];
    let mut column = widget::Column::new().spacing(2);
    for (listing, glyph, name, count) in mine {
        column = column.push(nav_item(
            pal,
            glyph,
            name,
            count,
            browsing && app.listing == listing,
            Message::Show(listing),
        ));
    }
    column = column.push(nav_title(pal, fl!("viewer-symbols")));
    for (i, set) in SETS.iter().enumerate() {
        column = column.push(nav_item(
            pal,
            set.glyph,
            fl::set_title(set.id),
            app.counts[i],
            browsing && app.listing == Listing::Set(i),
            Message::Show(Listing::Set(i)),
        ));
    }
    column = column
        .push(nav_title(pal, fl!("viewer-all")))
        .push(nav_item(
            pal,
            "U",
            fl!("viewer-unicode"),
            unicode::len(),
            browsing && app.listing == Listing::All,
            Message::Show(Listing::All),
        ));
    container(widget::scrollable(column.padding(8)))
        .width(SIDEBAR_W)
        .height(Length::Fill)
        .into()
}

fn cell<'a>(pal: Palette, c: Char, selected: bool) -> Element<'a, Message> {
    let glyph = container(widget::text(shown(c)).size(SYMBOL_SIZE))
        .center(Length::Fill)
        .width(CELL_W)
        .height(CELL_H);
    if selected {
        container(glyph)
            .width(CELL_W)
            .height(CELL_H)
            .class(selected_look(pal))
            .into()
    } else {
        glyph.into()
    }
}

/// One search result: the character, its name and its code.
fn result_row<'a>(pal: Palette, c: Char, selected: bool) -> Element<'a, Message> {
    let row = widget::Row::new()
        .align_y(Alignment::Center)
        .spacing(12)
        .push(
            container(widget::text(shown(c)).size(SYMBOL_SIZE))
                .center_x(Length::Fixed(40.0))
                .width(40),
        )
        .push(
            container(widget::text::body(c.display_name()).wrapping(Wrapping::None))
                .width(Length::Fill)
                .clip(true),
        )
        .push(
            container(
                widget::text::caption(unicode::code_label(c.ch())).font(cosmic::font::mono()),
            )
            .padding(Padding::from([0, 12, 0, 0]))
            .class(tinted(pal.muted, None, 0.0)),
        );
    let base = container(row)
        .width(Length::Fill)
        .height(CELL_H)
        .align_y(Alignment::Center);
    if selected {
        base.class(selected_look(pal)).into()
    } else {
        base.into()
    }
}

fn section_header<'a>(pal: Palette, title: &str) -> Element<'a, Message> {
    container(widget::text::caption_heading(title.to_owned()))
        .height(HEADER_H)
        .padding(Padding::from([0, 8]))
        .align_y(Alignment::Center)
        .class(tinted(pal.muted, None, 0.0))
        .into()
}

/// The rows in view, and a couple past the bottom edge that the container clips.
fn grid<'a>(pal: Palette, app: &Viewer) -> Element<'a, Message> {
    let mut column = widget::Column::new();
    let mut used = 0;
    let mut r = app.top;
    while used < app.view_height() + CELL_H * 2 {
        let Some(row) = app.content.row(r) else { break };
        used += row.height();
        match row {
            Row::Header(section) => column = column.push(section_header(pal, &section.title)),
            Row::Cells {
                section,
                first,
                count,
            } => {
                let mut cells = widget::Row::new();
                for col in 0..count {
                    let Some(c) = section.items.get(first + col).and_then(unicode::get) else {
                        continue;
                    };
                    let pos = Pos { row: r, col };
                    let selected = app.sel == Some(pos);
                    let body = if app.content.cols() == 1 {
                        result_row(pal, c, selected)
                    } else {
                        cell(pal, c, selected)
                    };
                    cells = cells.push(
                        widget::mouse_area(body)
                            .on_press(Message::Select(pos))
                            .on_double_click(Message::Copy(CopyAs::Character)),
                    );
                }
                column = column.push(cells);
            }
        }
        r += 1;
    }
    if app.content.rows() == 0 {
        let why = match app.listing {
            _ if !app.query.trim().is_empty() => fl!("no-matches-viewer"),
            Listing::Favorites => fl!("viewer-no-favorites"),
            Listing::Recent => fl!("viewer-no-recent"),
            _ => fl!("no-matches-viewer"),
        };
        column = column.push(
            container(widget::text::body(why))
                .center(Length::Fill)
                .width(Length::Fill)
                .height(200)
                .class(tinted(pal.muted, None, 0.0)),
        );
    }
    column.into()
}

fn key_value<'a>(pal: Palette, key: String, value: String, mono: bool) -> Element<'a, Message> {
    let mut text = widget::text::body(value);
    if mono {
        text = text.font(cosmic::font::mono());
    }
    widget::Row::new()
        .spacing(8)
        .push(
            container(widget::text::caption(key))
                .width(96)
                .class(tinted(pal.muted, None, 0.0)),
        )
        .push(text)
        .into()
}

fn font_chips<'a>(pal: Palette, app: &Viewer, c: Char) -> Element<'a, Message> {
    let cp = c.ch() as u32;
    let families = match app.fonts.get(&cp) {
        Some(Some(f)) => f,
        _ => return widget::Space::new().into(),
    };
    if families.is_empty() {
        return container(widget::text::caption(fl!("viewer-no-fonts")))
            .class(tinted(pal.muted, None, 0.0))
            .into();
    }
    let mut row = widget::Row::new().spacing(6);
    for &family in families {
        let face = Font {
            family: font::Family::Name(family),
            ..Font::DEFAULT
        };
        let chip = widget::Column::new()
            .align_x(Alignment::Center)
            .spacing(2)
            .push(widget::text(shown(c)).size(24).font(face))
            .push(
                container(
                    widget::text::caption(family)
                        .size(10)
                        .align_x(Alignment::Center),
                )
                .width(Length::Fill)
                .center_x(Length::Fill),
            );
        row = row.push(
            container(chip)
                .padding(Padding::from([6, 4]))
                .width(Length::FillPortion(1))
                .height(72)
                .align_y(Alignment::Center)
                .class(fill(pal.background, pal.cell_radius)),
        );
    }
    row.into()
}

fn detail<'a>(pal: Palette, app: &Viewer) -> Element<'a, Message> {
    let Some(c) = app.selected() else {
        return container(widget::text::body(fl!("viewer-none")))
            .center(Length::Fill)
            .class(tinted(pal.muted, None, 0.0))
            .into();
    };
    let big = container(widget::text(shown(c)).size(BIG_GLYPH))
        .center(Length::Fill)
        .width(Length::Fill)
        .height(132)
        .class(fill(pal.background, 10.0));
    let copied = |how: CopyAs| app.flash == Some(how);
    let button = |label: String, how: CopyAs, primary: bool| {
        let label = if copied(how) {
            fl!("viewer-copied")
        } else {
            label
        };
        let b = if primary {
            widget::button::suggested(label)
        } else {
            widget::button::standard(label)
        };
        b.on_press(Message::Copy(how))
    };
    let buttons = widget::Column::new()
        .width(Length::Fill)
        .spacing(8)
        .push(
            widget::Row::new()
                .width(Length::Fill)
                .spacing(8)
                .push(button(fl!("viewer-copy"), CopyAs::Character, true).width(Length::Fill))
                .push(favorite_button(app)),
        )
        .push(
            widget::Row::new()
                .spacing(8)
                .push(button(fl!("viewer-copy-code"), CopyAs::Code, false).width(Length::Fill))
                .push(button(fl!("viewer-copy-html"), CopyAs::Html, false).width(Length::Fill)),
        );
    let details = widget::Column::new()
        .spacing(6)
        .push(key_value(
            pal,
            fl!("viewer-code-point"),
            unicode::code_label(c.ch()),
            true,
        ))
        .push(key_value(pal, fl!("viewer-utf8"), c.utf8_hex(), true))
        .push(key_value(pal, fl!("viewer-html"), c.html_entity(), true))
        .push(key_value(
            pal,
            fl!("viewer-block"),
            c.block().to_owned(),
            false,
        ))
        .push(key_value(
            pal,
            fl!("viewer-category"),
            c.category().to_owned(),
            false,
        ));
    let info = widget::Column::new()
        .spacing(12)
        .push(big)
        .push(widget::text::title4(c.display_name()))
        .push(details)
        .push(
            container(widget::text::caption_heading(fl!("viewer-fonts")))
                .class(tinted(pal.muted, None, 0.0)),
        )
        .push(font_chips(pal, app, c));
    widget::Column::new()
        .spacing(12)
        .padding(16)
        .push(widget::scrollable(info).height(Length::Fill))
        .push(buttons)
        .push(
            container(widget::text::caption(fl!("viewer-hint")))
                .class(tinted(pal.muted, None, 0.0)),
        )
        .into()
}

fn favorite_button<'a>(app: &Viewer) -> Element<'a, Message> {
    let (star, hint) = if app.selected_is_favorite() {
        ("\u{2605}", fl!("viewer-unfavorite"))
    } else {
        ("\u{2606}", fl!("viewer-favorite"))
    };
    widget::tooltip(
        widget::button::standard(star).on_press(Message::ToggleFavorite),
        widget::text::body(hint),
        widget::tooltip::Position::Top,
    )
    .into()
}

/// The detail of a window with no room for the pane: the character, its name and code, and the
/// two things most done with it.
fn strip<'a>(pal: Palette, app: &Viewer) -> Element<'a, Message> {
    let Some(c) = app.selected() else {
        return container(widget::text::body(fl!("viewer-none")))
            .center(Length::Fill)
            .class(tinted(pal.muted, None, 0.0))
            .into();
    };
    let names = widget::Column::new()
        .spacing(4)
        .width(Length::Fill)
        .push(
            container(widget::text::body(c.display_name()).wrapping(Wrapping::None))
                .width(Length::Fill)
                .clip(true),
        )
        .push(
            container(widget::text::caption(unicode::code_label(c.ch())))
                .class(tinted(pal.muted, None, 0.0)),
        );
    let copy = if app.flash == Some(CopyAs::Character) {
        fl!("viewer-copied")
    } else {
        fl!("viewer-copy")
    };
    widget::Row::new()
        .spacing(12)
        .padding(Padding::from([0, 12]))
        .align_y(Alignment::Center)
        .push(widget::text(shown(c)).size(40))
        .push(names)
        .push(widget::button::suggested(copy).on_press(Message::Copy(CopyAs::Character)))
        .push(favorite_button(app))
        .height(Length::Fill)
        .into()
}

pub fn window(app: &Viewer) -> Element<'_, Message> {
    let pal = Palette::current();
    let shape = shape::shape(app.room);
    let grid_pane = pane(
        pal,
        container(grid(pal, app))
            .padding(12)
            .width(Length::Fill)
            .height(Length::Fill)
            .clip(true)
            .into(),
    )
    .width(Length::Fill)
    .height(Length::Fill);
    let mut middle = widget::Column::new().spacing(8);
    if shape == Shape::Narrow {
        let at = entries().iter().position(|&e| e == app.listing);
        middle = middle.push(
            container(
                widget::dropdown(&app.entry_names, at, |i| {
                    Message::Show(entries().get(i).copied().unwrap_or(Listing::All))
                })
                .width(Length::Fill),
            )
            .height(PICKER_H - 8)
            .align_y(Alignment::Center),
        );
    }
    middle = middle.push(grid_pane);
    if shape != Shape::Wide {
        middle = middle.push(
            pane(pal, strip(pal, app))
                .width(Length::Fill)
                .height(STRIP_H - 8),
        );
    }
    let mut row = widget::Row::new()
        .spacing(8)
        .padding(Padding::from([0, 8, 8, 8]));
    if shape != Shape::Narrow {
        row = row.push(sidebar(pal, app));
    }
    row = row.push(middle.width(Length::Fill).height(Length::Fill));
    if shape == Shape::Wide {
        row = row.push(
            pane(pal, detail(pal, app))
                .width(DETAIL_W)
                .height(Length::Fill),
        );
    }
    if !app.offers_key() {
        return row.into();
    }
    widget::Column::new()
        .push(container(key_offer(pal, app)).padding(Padding::from([0, 8, 8, 8])))
        .push(row.height(Length::Fill))
        .into()
}
