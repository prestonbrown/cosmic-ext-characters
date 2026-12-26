//! The viewer's state and what each message does to it.

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::Duration;

use characters_data::unicode::{self, Char};
use cosmic::app::context_drawer::{self, ContextDrawer};
use cosmic::app::{Core, Task};
use cosmic::iced::event::{self, Event};
use cosmic::iced::keyboard::{self, Key};
use cosmic::iced::{Subscription, mouse, window};
use cosmic::widget::about::About;
use cosmic::widget::menu::{self, KeyBind, key_bind::Modifier};
use cosmic::widget::{self, text_input};
use cosmic::{Application, Element, executor};

use super::key::{Key as QuickKey, KeyMessage};
use super::keys::{self, Action, KEYS};
use super::sets::{self, Listing, SETS};
use super::shape::{self, Shape};
use super::{focus, fonts, view};
use crate::app::now_secs;
use crate::keymap;
use crate::menus::Menus;
use crate::model::{CELL_H, Content, Items, Kind, Pos, Section};
use crate::recents::{Favorites, Recents};
use crate::settings::Config;
use crate::{APP_ID, NAME, fl, log};

pub const WINDOW: (f32, f32) = (1080.0, 680.0);
const MIN_WINDOW: (f32, f32) = (360.0, 400.0);
const REPOSITORY: &str = env!("CARGO_PKG_REPOSITORY");
const SUPPORT: &str = concat!(env!("CARGO_PKG_REPOSITORY"), "/issues");
/// The developer name in the metainfo file.
const AUTHOR: &str = "Preston Brown";
/// Window height not taken by the grid: the header and the padding around the panes.
const CHROME_H: u32 = 72;
/// The detail strip under the grid of a window too narrow for the pane.
pub const STRIP_H: u32 = 96;
/// The dropdown over the grid of a window too narrow for the sidebar.
pub const PICKER_H: u32 = 48;
const FLASH: Duration = Duration::from_millis(1800);
/// How long the drawer takes to be in the widget tree.
const DRAWN: Duration = Duration::from_millis(60);
/// How many fonts the detail pane samples.
pub const FONT_SAMPLES: usize = 4;
/// How many rows one wheel notch moves.
const WHEEL_ROWS: f32 = 2.0;

/// What a copy puts on the clipboard.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CopyAs {
    Character,
    Code,
    Html,
}

/// What the context drawer shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Drawer {
    Settings,
    Shortcuts,
    About,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MenuAction {
    Settings,
    Shortcuts,
    About,
}

impl menu::Action for MenuAction {
    type Message = Message;

    fn message(&self) -> Message {
        match self {
            MenuAction::Settings => Message::ToggleDrawer(Drawer::Settings),
            MenuAction::Shortcuts => Message::ToggleDrawer(Drawer::Shortcuts),
            MenuAction::About => Message::ToggleDrawer(Drawer::About),
        }
    }
}

#[derive(Debug, Clone)]
pub enum Message {
    Query(String),
    /// An entry in the sidebar.
    Show(Listing),
    /// Adds the selected character to the favorites, or takes it out.
    ToggleFavorite,
    Select(Pos),
    /// Double-click or Enter on a cell: copy it as the character.
    Copy(CopyAs),
    Step(bool),
    Move(i32),
    Scroll(i32),
    Resized(f32, f32),
    /// The sidebar entry before (-1) or after (1) the one in view.
    Entry(i32),
    /// Opens the context drawer on a page, or closes it when it shows that page.
    ToggleDrawer(Drawer),
    CloseDrawer,
    SetAtCursor(bool),
    /// Whether picking in the popup inserts into the app, or only copies.
    SetInsert(bool),
    /// The default skin tone.
    SetTone(u8),
    /// The drawer is drawn: the keyboard goes to it.
    FocusDrawer,
    OpenUrl(String),
    Close,
    Surface(cosmic::surface::Action),
    Fonts(u32, Vec<String>),
    FlashDone(u64),
    /// The clipboard holder for a copy started (true) or could not run (false).
    Held(String, bool),
    Escape,
    /// The window got the keyboard: the search field takes it.
    FocusSearch,
    /// The line that offers Super+;, or the switch for it.
    Key(KeyMessage),
    /// Another start asked this window to come forward, searching for the query when it has one.
    Raise(String),
}

pub struct Viewer {
    core: Core,
    pub query: String,
    /// The sidebar entry in view.
    pub listing: Listing,
    pub recent: Vec<u32>,
    pub favorites: Favorites,
    pub counts: Vec<usize>,
    pub content: Content,
    pub top: usize,
    pub sel: Option<Pos>,
    /// Families per character; None while fontconfig is being asked.
    pub fonts: HashMap<u32, Option<Vec<&'static str>>>,
    pub flash: Option<CopyAs>,
    flashes: u64,
    view_h: u32,
    width: u32,
    height: u32,
    /// The width the panes have: the window's, less the drawer beside them.
    pub room: u32,
    pub drawer: Option<Drawer>,
    /// Sidebar entries by name, for the dropdown of a narrow window.
    pub entry_names: Vec<String>,
    /// The skin tones by name, for the settings' dropdown.
    pub tone_names: Vec<String>,
    pub about: About,
    pub config: Config,
    pub binds: HashMap<KeyBind, MenuAction>,
    pub(super) menus: Menus,
    /// Super+; as this window last saw it.
    pub(super) key: Option<QuickKey>,
}

/// The sidebar's entries, top to bottom.
pub fn entries() -> Vec<Listing> {
    [Listing::Recent, Listing::Favorites]
        .into_iter()
        .chain((0..SETS.len()).map(Listing::Set))
        .chain([Listing::All])
        .collect()
}

pub fn entry_name(listing: Listing) -> String {
    match listing {
        Listing::Recent => fl!("viewer-recent"),
        Listing::Favorites => fl!("viewer-favorites"),
        Listing::Set(i) => SETS
            .get(i)
            .map_or_else(String::new, |s| fl::set_title(s.id)),
        Listing::All => fl!("viewer-unicode"),
    }
}

fn about() -> About {
    About::default()
        .name(NAME)
        .icon(widget::icon::from_name(APP_ID))
        .version(env!("CARGO_PKG_VERSION"))
        .author(AUTHOR)
        .comments(fl!("about-comments"))
        .license(env!("CARGO_PKG_LICENSE"))
        .license_url("https://spdx.org/licenses/GPL-3.0-or-later")
        .links([
            (fl!("about-repository"), REPOSITORY),
            (fl!("about-support"), SUPPORT),
        ])
}

/// The keys the menu prints beside its entries.
fn menu_binds() -> HashMap<KeyBind, MenuAction> {
    [(",", MenuAction::Settings), ("?", MenuAction::Shortcuts)]
        .map(|(key, action)| {
            let bind = KeyBind {
                modifiers: vec![Modifier::Ctrl],
                key: Key::Character(key.into()),
            };
            (bind, action)
        })
        .into()
}

/// Family names live for the whole process: iced fonts name their family with a `'static` string.
fn intern(name: &str) -> &'static str {
    static NAMES: Mutex<Vec<&'static str>> = Mutex::new(Vec::new());
    let mut names = NAMES.lock().expect("name list lock");
    if let Some(n) = names.iter().find(|n| **n == name) {
        return n;
    }
    let leaked: &'static str = Box::leak(name.to_owned().into_boxed_str());
    names.push(leaked);
    leaked
}

/// What the grid lists for a query or, with none, a set.
pub fn build_content(query: &str, listing: Listing, mine: &[u32], cols: usize) -> Content {
    if !query.trim().is_empty() {
        let hits = unicode::search(query);
        return Content::with_cols(
            1,
            vec![Section {
                title: fl!("viewer-matches", count = hits.len(), query = query.trim()),
                kind: Kind::Results,
                items: Items::List(hits),
            }],
        );
    }
    let sections = match listing {
        Listing::Set(i) => SETS
            .get(i)
            .map_or_else(Vec::new, |s| sets::sections_of(&s.members())),
        Listing::All => sets::all_sections(),
        Listing::Recent => sets::picked_section(fl!("viewer-recent"), mine),
        Listing::Favorites => sets::picked_section(fl!("viewer-favorites"), mine),
    };
    Content::with_cols(cols, sections)
}

impl Viewer {
    pub(super) fn new(core: Core, query: String, menus: Menus) -> Viewer {
        let counts = SETS.iter().map(|s| s.members().len()).collect();
        let content = build_content(&query, Listing::Set(0), &[], shape::MAX_COLS);
        Viewer {
            core,
            sel: content.first_cell(),
            content,
            query,
            listing: Listing::Set(0),
            recent: recent_characters(),
            favorites: Favorites::load(Favorites::default_path()),
            counts,
            top: 0,
            fonts: HashMap::new(),
            flash: None,
            flashes: 0,
            view_h: WINDOW.1 as u32 - CHROME_H,
            width: WINDOW.0 as u32,
            height: WINDOW.1 as u32,
            room: WINDOW.0 as u32,
            drawer: None,
            entry_names: entries().into_iter().map(entry_name).collect(),
            tone_names: (0..6).map(fl::tone_name).collect(),
            about: about(),
            config: Config::default(),
            binds: menu_binds(),
            menus,
            key: None,
        }
    }

    /// Fits the panes again after something above them came or went.
    pub(super) fn refit(&mut self) {
        self.relayout(self.width, self.height, self.drawer.is_some());
    }

    /// Fits the panes to the window and the drawer.
    fn relayout(&mut self, width: u32, height: u32, drawer: bool) {
        let cols = shape::cols(self.room);
        (self.width, self.height) = (width, height);
        self.room = shape::room(width, drawer);
        // Beside the panes where there is room for both, over them where there is not.
        self.core.window.context_is_overlay = !shape::shares_with_drawer(width);
        let taken = CHROME_H
            + self.offer_height()
            + match shape::shape(self.room) {
                Shape::Wide => 0,
                Shape::Medium => STRIP_H,
                Shape::Narrow => STRIP_H + PICKER_H,
            };
        self.view_h = height.saturating_sub(taken).max(CELL_H);
        // A new number of columns moves every cell; the selection stays on its character.
        if shape::cols(self.room) != cols {
            let item = self.sel.and_then(|p| self.content.item_at(p));
            self.content = self.listed();
            self.top = 0;
            self.sel = item
                .and_then(|i| self.content.pos_of(i))
                .or_else(|| self.content.first_cell());
        }
        self.scroll_to_selection();
    }

    /// Height of the area the grid scrolls in.
    pub fn view_height(&self) -> u32 {
        self.view_h
    }

    /// The character under the selection.
    pub fn selected(&self) -> Option<Char> {
        unicode::get(self.content.item_at(self.sel?)?)
    }

    pub fn favorite_characters(&self) -> Vec<u32> {
        sets::indices_of(self.favorites.all())
    }

    pub fn selected_is_favorite(&self) -> bool {
        self.selected()
            .is_some_and(|c| self.favorites.contains(&c.ch().to_string()))
    }

    fn listed(&self) -> Content {
        let mine = match self.listing {
            Listing::Recent => self.recent.clone(),
            Listing::Favorites => self.favorite_characters(),
            _ => Vec::new(),
        };
        build_content(&self.query, self.listing, &mine, shape::cols(self.room))
    }

    fn toggle_favorite(&mut self) -> Task<Message> {
        let Some(c) = self.selected() else {
            return Task::none();
        };
        self.favorites.toggle(&c.ch().to_string());
        if self.listing != Listing::Favorites || !self.query.trim().is_empty() {
            return Task::none();
        }
        // The list changed under the selection, which stays at its place in the grid.
        let at = self.sel;
        self.content = self.listed();
        self.top = self.top.min(self.content.max_top(self.view_h));
        self.sel = at
            .filter(|&p| self.content.item_at(p).is_some())
            .or_else(|| self.content.first_cell());
        self.selection_changed()
    }

    fn rebuild(&mut self) -> Task<Message> {
        self.content = self.listed();
        self.top = 0;
        self.sel = self.content.first_cell();
        self.flash = None;
        self.selection_changed()
    }

    fn scroll_to_selection(&mut self) {
        if let Some(sel) = self.sel {
            self.top = self.content.top_to_show(self.top, sel.row, self.view_h);
        }
    }

    /// Asks fontconfig which fonts have the selected character, once per character.
    fn selection_changed(&mut self) -> Task<Message> {
        let Some(c) = self.selected() else {
            return Task::none();
        };
        let cp = c.ch() as u32;
        if self.fonts.contains_key(&cp) {
            return Task::none();
        }
        self.fonts.insert(cp, None);
        cosmic::task::future(async move {
            let found = tokio::task::spawn_blocking(move || fonts::families_with(cp))
                .await
                .unwrap_or_default();
            Message::Fonts(cp, found)
        })
    }

    fn copy(&mut self, how: CopyAs) -> Task<Message> {
        let Some(c) = self.selected() else {
            return Task::none();
        };
        let text = match how {
            CopyAs::Character => c.ch().to_string(),
            CopyAs::Code => unicode::code_label(c.ch()),
            CopyAs::Html => c.html_entity(),
        };
        log("copied");
        // Closing right after a copy must not end the process before the holder has the text.
        let holding = crate::leave::Unfinished::start();
        let mut picks = Recents::load(Recents::default_path());
        picks.record(&c.ch().to_string(), now_secs());
        self.recent = recent_characters();
        self.flash = Some(how);
        self.flashes += 1;
        let n = self.flashes;
        Task::batch([
            // A separate process keeps the text on the clipboard after this window is closed.
            cosmic::task::future(async move {
                let held = {
                    let text = text.clone();
                    tokio::task::spawn_blocking(move || {
                        let _holding = holding;
                        crate::hold::spawn(&text)
                    })
                    .await
                    .unwrap_or(false)
                };
                Message::Held(text, held)
            }),
            cosmic::task::future(async move {
                tokio::time::sleep(FLASH).await;
                Message::FlashDone(n)
            }),
        ])
    }

    fn handle(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Query(q) => {
                self.query = q;
                self.rebuild()
            }
            Message::Show(listing) => {
                if listing == Listing::Recent {
                    // The popup records picks too.
                    self.recent = recent_characters();
                }
                self.listing = listing;
                self.query.clear();
                self.rebuild()
            }
            Message::ToggleFavorite => self.toggle_favorite(),
            Message::Select(pos) => {
                self.sel = Some(pos);
                self.flash = None;
                self.selection_changed()
            }
            Message::Copy(how) => self.copy(how),
            Message::Step(forward) => {
                if let Some(sel) = self.sel {
                    self.sel = Some(self.content.step_across(sel, forward));
                    self.scroll_to_selection();
                }
                self.flash = None;
                self.selection_changed()
            }
            Message::Move(rows) => {
                if let Some(sel) = self.sel {
                    self.sel = Some(self.content.step_down(sel, rows));
                    self.scroll_to_selection();
                }
                self.flash = None;
                self.selection_changed()
            }
            Message::Scroll(rows) => {
                let max = self.content.max_top(self.view_h) as i32;
                self.top = (self.top as i32 + rows).clamp(0, max) as usize;
                Task::none()
            }
            Message::Resized(width, height) => {
                self.relayout(width as u32, height as u32, self.drawer.is_some());
                Task::none()
            }
            Message::Entry(by) => {
                let all = entries();
                let at = all.iter().position(|&e| e == self.listing).unwrap_or(0);
                let next = (at as i32 + by).rem_euclid(all.len() as i32) as usize;
                self.handle(Message::Show(all[next]))
            }
            Message::ToggleDrawer(drawer) if self.drawer == Some(drawer) => {
                self.handle(Message::CloseDrawer)
            }
            Message::ToggleDrawer(drawer) => {
                if drawer == Drawer::Settings {
                    self.config = Config::load();
                    self.refresh_key();
                }
                self.relayout(self.width, self.height, true);
                self.drawer = Some(drawer);
                self.core.window.show_context = true;
                // The drawer's controls exist only once it has been drawn.
                cosmic::task::future(async {
                    tokio::time::sleep(DRAWN).await;
                    Message::FocusDrawer
                })
            }
            Message::FocusDrawer => {
                cosmic::iced::advanced::widget::operate(focus::focus_before(drawer_page_id()))
            }
            Message::CloseDrawer => {
                self.relayout(self.width, self.height, false);
                self.drawer = None;
                self.core.window.show_context = false;
                text_input::focus(search_id())
            }
            Message::SetAtCursor(on) => {
                self.config.change(|c| c.at_cursor = on);
                Task::none()
            }
            Message::SetInsert(on) => {
                self.config.change(|c| c.copy_only = !on);
                Task::none()
            }
            Message::SetTone(tone) => {
                self.config.change(|c| c.default_tone = tone);
                Task::none()
            }
            Message::OpenUrl(url) => {
                open_url(url);
                Task::none()
            }
            Message::Close => crate::leave::leave(),
            Message::Surface(action) => {
                self.menus.send(action);
                Task::none()
            }
            Message::Fonts(cp, families) => {
                let names = families
                    .iter()
                    .take(FONT_SAMPLES)
                    .map(|f| intern(f))
                    .collect();
                self.fonts.insert(cp, Some(names));
                Task::none()
            }
            Message::Held(text, held) => {
                if held {
                    Task::none()
                } else {
                    log("no clipboard holder; copying from this window");
                    cosmic::iced::clipboard::write(text)
                }
            }
            Message::FlashDone(n) => {
                if n == self.flashes {
                    self.flash = None;
                }
                Task::none()
            }
            Message::FocusSearch => {
                self.refresh_key();
                text_input::focus(search_id())
            }
            Message::Key(message) => {
                self.change_key(message);
                Task::none()
            }
            Message::Raise(query) => {
                let mut tasks = Vec::new();
                if !query.trim().is_empty() {
                    self.query = query;
                    tasks.push(self.rebuild());
                }
                if let Some(id) = self.core.main_window_id() {
                    tasks.push(window::minimize::<cosmic::Action<Message>>(id, false));
                    tasks.push(window::gain_focus::<cosmic::Action<Message>>(id));
                }
                tasks.push(text_input::focus(search_id()));
                Task::batch(tasks)
            }
            Message::Escape => {
                if self.menus.close() {
                    Task::none()
                } else if self.drawer.is_some() {
                    self.handle(Message::CloseDrawer)
                } else if self.query.is_empty() {
                    Task::none()
                } else {
                    self.query.clear();
                    self.rebuild()
                }
            }
        }
    }
}

/// How many characters "Recent" lists.
const RECENT_SHOWN: usize = 100;

/// The characters copied or picked last, as Unicode table indices.
fn recent_characters() -> Vec<u32> {
    let picks = Recents::load(Recents::default_path());
    let mut out = sets::indices_of(picks.latest(usize::MAX).into_iter());
    out.truncate(RECENT_SHOWN);
    out
}

/// Marks the page in the context drawer, after the drawer's own Close button.
pub fn drawer_page_id() -> widget::Id {
    widget::Id::new("viewer-drawer-page")
}

pub fn search_id() -> widget::Id {
    widget::Id::new("viewer-search")
}

/// The query the viewer starts with, from `--search TEXT`.
fn start_query(args: &[String]) -> String {
    match args {
        [flag, q, ..] if flag == "--search" => q.clone(),
        _ => String::new(),
    }
}

/// Runs the viewer window until it closes. `args` are what followed `viewer` on the command line.
pub fn run(args: &[String]) -> Result<(), Box<dyn std::error::Error>> {
    let query = start_query(args);
    let socket = crate::ipc::viewer_socket_path();
    let claim = match crate::ipc::claim(&socket) {
        Ok(Some((claim, listener))) => {
            crate::ipc::set_listener(listener);
            Some(claim)
        }
        Ok(None) => {
            if crate::ipc::raise_viewer(&socket, &query).is_ok() {
                log("viewer already open, raised it");
                return Ok(());
            }
            None
        }
        Err(e) => {
            log(&format!("viewer socket unavailable: {e}"));
            None
        }
    };
    let settings = cosmic::app::Settings::default()
        .size(cosmic::iced::Size::new(WINDOW.0, WINDOW.1))
        .size_limits(
            cosmic::iced::Limits::NONE
                .min_width(MIN_WINDOW.0)
                .min_height(MIN_WINDOW.1),
        );
    let result = cosmic::app::run::<Viewer>(settings, query);
    if claim.is_some() {
        let _ = std::fs::remove_file(&socket);
    }
    result?;
    Ok(())
}

impl Application for Viewer {
    type Executor = executor::Default;
    type Flags = String;
    type Message = Message;
    const APP_ID: &'static str = APP_ID;

    fn core(&self) -> &Core {
        &self.core
    }

    fn core_mut(&mut self) -> &mut Core {
        &mut self.core
    }

    fn init(mut core: Core, query: String) -> (Self, Task<Message>) {
        crate::fl::init();
        core.set_header_title(NAME.to_owned());
        core.window.context_is_overlay = !shape::shares_with_drawer(WINDOW.0 as u32);
        let (menus, menu_actions) = Menus::new("viewer-menu");
        let mut viewer = Viewer::new(core, query, menus);
        let first = viewer.rebuild();
        let line = std::env::var_os(crate::keys_offer::NO_OFFER).is_none();
        viewer.find_key(crate::keys::Setup::from_env().ok(), line);
        (
            viewer,
            Task::batch([menu_actions, first, text_input::focus(search_id())]),
        )
    }

    fn update(&mut self, message: Message) -> Task<Message> {
        self.handle(message)
    }

    fn on_app_exit(&mut self) -> Option<Message> {
        Some(Message::Close)
    }

    fn on_close_requested(&self, id: window::Id) -> Option<Message> {
        self.menus.closed(id);
        (Some(id) == self.core.main_window_id()).then_some(Message::Close)
    }

    fn header_start(&self) -> Vec<Element<'_, Message>> {
        vec![view::menu_bar(self)]
    }

    fn context_drawer(&self) -> Option<ContextDrawer<'_, Message>> {
        if !self.core.window.show_context {
            return None;
        }
        Some(match self.drawer? {
            Drawer::Settings => {
                context_drawer::context_drawer(view::settings(self), Message::CloseDrawer)
                    .title(fl!("settings-title"))
            }
            Drawer::Shortcuts => {
                context_drawer::context_drawer(view::shortcuts(), Message::CloseDrawer)
                    .title(fl!("keys-title"))
            }
            Drawer::About => context_drawer::context_drawer(
                view::drawer_page(widget::about(&self.about, |url| {
                    Message::OpenUrl(url.to_owned())
                })),
                Message::CloseDrawer,
            ),
        })
    }

    fn header_center(&self) -> Vec<Element<'_, Message>> {
        vec![view::search_field(self)]
    }

    fn subscription(&self) -> Subscription<Message> {
        Subscription::batch([
            raise_requests(),
            event::listen_with(|event, status, _| match event {
                Event::Window(window::Event::Resized(size)) => {
                    Some(Message::Resized(size.width, size.height))
                }
                Event::Window(window::Event::Focused) => Some(Message::FocusSearch),
                Event::Mouse(mouse::Event::WheelScrolled { delta }) => {
                    (status == event::Status::Ignored).then(|| {
                        let rows = match delta {
                            mouse::ScrollDelta::Lines { y, .. } => -y * WHEEL_ROWS,
                            mouse::ScrollDelta::Pixels { y, .. } => -y / CELL_H as f32,
                        };
                        Message::Scroll(rows.round() as i32)
                    })
                }
                Event::Keyboard(keyboard::Event::KeyPressed { key, modifiers, .. }) => {
                    key_message(key.as_ref(), modifiers, status == event::Status::Ignored)
                }
                _ => None,
            }),
        ])
    }

    fn view(&self) -> Element<'_, Message> {
        view::window(self)
    }
}

/// Reads raise requests off the viewer's socket for the window's lifetime.
fn raise_requests() -> Subscription<Message> {
    use cosmic::iced::futures::SinkExt;
    use cosmic::iced::futures::channel::mpsc::Sender;
    use tokio::io::{AsyncBufReadExt, BufReader};
    struct Socket;
    Subscription::run_with(std::any::TypeId::of::<Socket>(), |_| {
        cosmic::iced::stream::channel(4, |mut output: Sender<Message>| async move {
            let listener = crate::ipc::take_listener()
                .ok_or_else(|| std::io::Error::other("no claimed socket"))
                .and_then(|l| {
                    l.set_nonblocking(true)?;
                    tokio::net::UnixListener::from_std(l)
                });
            let Ok(listener) = listener else {
                std::future::pending::<()>().await;
                return;
            };
            loop {
                let Ok((stream, _)) = listener.accept().await else {
                    continue;
                };
                let mut lines = BufReader::new(stream).lines();
                let wait = Duration::from_secs(1);
                while let Ok(Ok(Some(line))) = tokio::time::timeout(wait, lines.next_line()).await {
                    if let Some(query) = crate::ipc::parse_raise(&line)
                        && output.send(Message::Raise(query)).await.is_err()
                    {
                        return;
                    }
                }
            }
        })
    })
}

/// Opens a web page in the browser.
fn open_url(url: String) {
    std::thread::spawn(
        move || match std::process::Command::new("xdg-open").arg(&url).status() {
            Ok(status) if status.success() => {}
            _ => log("could not open the web page"),
        },
    );
}

/// `free` is false when a widget took the key: a text field's editing keys and a button's Enter
/// stay their own.
fn key_message(key: Key<&str>, modifiers: keyboard::Modifiers, free: bool) -> Option<Message> {
    let keys::Do {
        action,
        field_first,
    } = keymap::find(KEYS, key, modifiers)?.action;
    if field_first && !free {
        return None;
    }
    Some(match action {
        Action::Move(rows) => Message::Move(rows),
        Action::Step(forward) => Message::Step(forward),
        Action::Entry(by) => Message::Entry(by),
        Action::Search => Message::FocusSearch,
        Action::Copy => Message::Copy(CopyAs::Character),
        Action::CopyCode => Message::Copy(CopyAs::Code),
        Action::CopyHtml => Message::Copy(CopyAs::Html),
        Action::Favorite => Message::ToggleFavorite,
        Action::Help => Message::ToggleDrawer(Drawer::Shortcuts),
        Action::Settings => Message::ToggleDrawer(Drawer::Settings),
        Action::Close => Message::Close,
        Action::Escape => Message::Escape,
    })
}

#[cfg(test)]
#[path = "tests.rs"]
mod tests;
