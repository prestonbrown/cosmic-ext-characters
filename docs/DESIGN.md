# Characters: design

This file records what the code does.

## What it is

A popup of emoji over the focused window, opened with Super+;. A resident service draws it; the
`toggle` client tells the service over a Unix socket (`$XDG_RUNTIME_DIR/cosmic-ext-characters.sock`).

## Memory budget (a requirement)

Measured with `tools/memory-check.sh` in vdesk, from `/proc/PID/smaps_rollup`:

- Hidden: under 6 MB anonymous and under 20 MB RSS, under 16 MB when it was never opened.
- Growth from the 20th to the 80th opening: under 12 kB a cycle of the check. The first openings fill caches
  (fonts, text shaping, icons) that stay by design, about 1.2 MB in all. After that growth does not
  stop: libcosmic and smithay-clipboard keep Wayland objects of closed surfaces (surface data,
  viewport, fractional scale, clipboard offers). Over 300 openings in nested cosmic-comp that is
  2 kB for one closed with Escape and 3 kB for one that inserts; in sway 1 kB, and 5 kB with a copy
  or with a window over the clipboard anchor, whose frame callbacks sway then holds back.
- First frame under 50 ms after the show request (p95).

How the code holds it:

1. One resident process, software renderer only (no `wgpu` feature).
2. The popup is a layer surface created on show and destroyed on hide. While hidden there is
   no surface, no view state, no query and no result list.
3. The grid is virtual: `model::Content` describes sections as ranges or short index lists, and
   `view::grid` builds widgets for the rows in view only (about 8 rows of 8 cells).
4. The emoji tables are one string blob plus fixed-size records of offsets
   (`crates/characters-data`): no pointers, so no load-time relocation, and the pages are clean
   file pages the kernel can drop.
5. On hide the service calls `malloc_trim(0)` once the surface's buffers are gone. After 15 s hidden,
   and 15 s after the start, it gives back its clean file pages.
6. libcosmic's daemon starts a tokio runtime with one worker per core; `main::limit_threads` sets
   `TOKIO_WORKER_THREADS=2` and caps malloc arenas before any thread exists.
7. Emoji cells name the color font (`Noto Color Emoji`), which also keeps other fallback fonts untouched.

## Popup

Search field with the default skin tone button, a scrolling grid of 8 columns with section
headers, a status line naming the selected emoji, and a category bar (recents, then the nine
Unicode groups). Whole-row scrolling by wheel, arrows and Page keys.

Keys: Enter inserts and closes, Shift+Enter inserts and stays, Ctrl+C copies, Escape closes (first
the skin tone popover or the key list, if open). Each window's keys are a table (`keymap.rs`) that
both handles presses and draws the shortcut list, opened with Ctrl+? or F1; the popup also lists
them from the hand button's menu.

With `at_cursor` set (View > Settings… in the viewer) the popup opens beside the app's text cursor,
drawn into an input method's surface. Where that
cannot work it opens as described here. The setting is read at every show. The popup and the viewer
are two processes that save settings, so each writes only the entries it changed (`Config::change`).

## Skin tone popover

A right click, a press held for 450 ms, the Menu key or Shift+F10 opens a row of the six tones
beside the emoji; the hand button (or Ctrl+T) opens the same row for the default tone, with menu
rows under it. It floats in its own layer, so the grid does not move, and `layout::popover_at`
keeps it inside the panel. Arrows and Enter choose; choosing for one emoji picks it in that tone, which
is saved when the pick is recorded (Shift+Enter keeps the popup open). Escape or a click beside it closes only the
popover. An emoji with tones is picked when the button comes up, so that holding can open the
popover.

Picking closes the popup. An insert records the pick once it is delivered, unless the text field
says it holds a password, a PIN, or hidden or sensitive text; a copy records it at once. A copy writes the clipboard and shows a toast,
"Copied. Press Ctrl+V to paste.", for 4 seconds on a second layer surface that takes no input.

## Data

Emoji, groups, order and tone variants from `emoji-test.txt` (fully-qualified entries); keywords
from the CLDR English annotations. The generator shapes every entry with the installed Noto Color Emoji
(`crates/emoji-coverage`) and leaves out what the font does not draw as one glyph; a skin tone is
offered only when all five variants are drawn. `crates/emoji-coverage/tests/font.rs` checks the
committed tables against the font and fails when it is missing or has changed. The service runs the
same check once at start, in a child process (`missing-emoji`) so that neither the font nor the
shaper stays in its memory, and leaves out or untones what an older installed font lacks: with
Noto Color Emoji 2.047, 8 emoji, and the skin tones of the 3 bunny ears entries. 1,914 base emoji,
323 with the five single-person skin tones. Two-person tones are later.

A tone is applied by inserting the modifier right after the first character (dropping a
variation selector there); the generator checks that rule reproduces every single-person variant
in `emoji-test.txt` and fails otherwise.

## Symbols and the viewer

`crates/characters-data/src/unicode.rs` holds every character with its own Unicode name: parallel
arrays (code point, name offset, category) and one lower-case string blob, generated by
`tools/gen-unicode.py` from UnicodeData.txt and Blocks.txt. 1.4 MB in the binary's read-only
pages; the popup touches them only while a query is typed, and the idle page-out gives them back.

The popup lists symbols after the emoji: the first 200 matches with a general category of symbol,
punctuation or number, from outside the CJK blocks. Searching keeps one eight-byte key per match
(a query such as "a" matches most of the table).

`cosmic-ext-characters viewer` is its own process and window, started by Ctrl+E or the expand button
(the service ignores SIGCHLD, so it never waits for it). It shares `model::Content` (with ten columns,
or one for search results) and the tables with the popup. Fonts that have a character come from
`fc-list`, ordered by `fc-match -s`.

The header has a View menu (keyboard shortcuts, About), each opening in the side panel. Below 880 px the detail pane becomes a
strip under the grid and below 560 px the sidebar becomes a dropdown (`viewer/shape.rs`); the
grid has as many columns as fit, 10 at most.

The sidebar starts with Recent (the 100 characters copied or picked last, from the picks file both
processes write) and Favorites (the star button or Ctrl+D; `favorites.txt` beside the picks). The
viewer copies; it does not insert into another window.

## Search

Every word of the query must match: a name word (exact or prefix), a keyword (exact or prefix),
or, from three letters, a substring of the name. Better matches score higher; equal scores put the
shorter name first ("red heart" before "heart with arrow"). `:red_heart:` is searched as the words.

The shortcodes of GitHub (github/gemoji) and Slack (iamcal/emoji-data), both MIT, are compiled in
by `tools/gen-aliases.py` as a sorted name blob with 6-byte records: 2,518 names, read-only pages.
A code typed as one (`:+1:`, `+1`, `flag us`) comes first; a plain word that is also a code ranks
with the exact names, so `cat` still lists the cat before the cat face. An unfinished colon code
lists the codes it begins, and a colon query lists no Unicode symbols.

## Skin tone and recents

- Default tone and per-emoji tones: cosmic-config entry `io.github.prestonbrown.cosmic-ext-characters`,
  read at each show.
- Picks: `$XDG_STATE_HOME/cosmic-ext-characters/picks.tsv`, ranked like Sextant's frecency
  (weight halves every two weeks). Keyed by the plain emoji.

## Shortcut

`keys install` binds `Super+;` (`Super+semicolon` in COSMIC's files) to `cosmic-ext-characters toggle`
through `crates/cosmic-shortcuts`, refusing a key already in use unless `--replace`, and stores an
undo record so `keys remove` restores what was there.

It is also offered without a terminal. When the service starts and the question was never posted or
answered, it runs `offer-keys` (`src/keys_offer.rs`), a process of its own, so the service holds no
bus connection for it. If the key is free that posts one notification. COSMIC draws no buttons on the
card, so a click on it opens the viewer, whose line at the top asks (`src/viewer/key.rs`). View >
Settings has the switch; replacing what else has the key is only there.

The package's post-install script starts the service for users logged in to COSMIC, through their
systemd, and restarts it on an upgrade. Chroots, containers and other roots are left alone.

## Placement and clicks

The popup's layer surface covers the output and is transparent; the panel sits inside it, centered
on the focused window (`focus::place`) or on the output. The service keeps one connection bound to
`zcosmic_toplevel_info_v1` and `ext_foreign_toplevel_list_v1` (`focus::watch`, a thread that sleeps
until the compositor speaks), so a show reads the activated window and its rectangle at once.
cosmic-comp reports them only at its refresh, 90 to 180 ms after being asked in a nested session,
which a first frame cannot wait for. A show before the first report opens on the output, and learns
its window when the report comes. A change of focus is reported up to 300 ms late, so the popup looks
again 400 ms after it opened and takes the window named then; the panel stays where it is. A click on the surface outside the panel closes the popup. The shadow is drawn as
gradient strips and corner tiles, since the software renderer has no shadows.

## Typing

Enter and a click insert into the app below; Ctrl+C copies. With "Insert into the app" switched off,
in the tone menu or the viewer's settings, Enter copies too, and then nothing below runs.

Text only ever goes to the window that had the focus at show time, told apart by its
`ext_foreign_toplevel` identifier: if another one is activated after the popup closes, the
character is copied. cosmic-comp keeps that window activated while the popup
has the keyboard, so activation cannot say that the popup is gone. The input method is created
30 ms after the popup is destroyed, enough for the request to be sent (under 1 ms measured) and
never before it, or the popup's search field would answer. It then waits for the field itself.
cosmic-comp hands the keyboard back at its next refresh, 16 to 180 ms later in a nested session.

A launcher, such as Sextant, is a layer surface that holds the keyboard, which the compositor does
not report: over a window, that window stays the activated one, and the text goes to whatever gets
the keyboard back, the launcher. With no window activated at show time, nothing says whether a
launcher or nothing at all had the keyboard. The popup then waits 400 ms, for a window that takes
the focus meanwhile to be named, and tries the input method and Prattle: a text field that
answers while no window is activated belongs to a layer surface. Otherwise it copies. A launcher that closes over a window
while the popup is open cannot be told from one that stayed.

1. Input method (`crates/text-insert`). On a connection of its own it creates a
   `zwp_input_method_v2`, waits for `activate` and `done`, sends `commit_string`, waits for the
   compositor to have handled it and destroys the object. Right before the text goes out it asks
   again which window is activated and copies when it is another; it also copies when the field left
   before the text was handled. In a nested cosmic-comp, from an idle desktop, Enter to text is
   230 ms at the median and 290 ms at the 95th percentile. Nearly all of it is the wait for the
   keyboard: cosmic-comp refreshes the focus at most every 150 ms. The seat has one input method, so it is never held while idle. The wait is 300 ms in two halves with a new
   object for the second: Qt 6 ignores the first `enter` and answers after a `leave`.
   Where another input method holds the seat and it is Prattle, Prattle is asked to insert
   (`app/through_dictation.rs`), once the keyboard has left the popup: until then the field Prattle
   holds is the popup's own, and it would report the text as inserted.
2. Clipboard, where no field answers, another input method holds the seat and it is not Prattle,
   the protocol is missing, or an insertion was not confirmed. Text that may have arrived is never
   sent a second time.

`app/route.rs` holds these choices as plain functions.

**A pick is never sent as key presses.** The other way into a window on COSMIC is the text device
of the RemoteDesktop portal. cosmic-comp commits that text through text input only when the window
has a text field and no input method holds the seat, which is where route 1 works already.
Otherwise smithay builds a keymap for the moment and taps its keycodes from 9 up: the codes of
Escape, then 1 to 0, minus, equals, Backspace, Tab, Q to ], Enter and left Ctrl. Chromium-type
programs go by the keycode where the symbol is not a Latin letter or digit, and an X11 program may
read the old keymap, so one emoji arrives as Escape, and a joined one can press the others.
`tools/insert-nested-check.sh` watches a page in Chromium for any key event.

On cosmic-comp, GTK 3, GTK 4, Qt 6, cosmic-term, cosmic-edit, cosmic-files, Firefox, Brave and
kitty answer. X11 windows under XWayland never do, so the pick is copied there. libcosmic apps
hold two text input objects: cosmic-comp sends `enter` to both when the input method appears and
the right one enables, while sway 1.11 sends it to one only, the other, so there the pick is
copied too.

A copy that follows a failed insert needs a surface with the keyboard, or the compositor drops
the write: the popup comes back without drawing anything, copies when it is focused and closes.

With Shift+Enter the popup comes back afterwards with the same query, scroll and selection
(`app::Resume`).
