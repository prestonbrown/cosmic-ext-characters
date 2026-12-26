# Characters

An emoji and symbols picker for the COSMIC desktop. A small popup opens over the window you are
in; type a few letters of a name, press Enter, and the emoji lands where you were typing.

![The popup, with frequently used emoji first](docs/images/popup.png)

## What it does

- Searches emoji by name and keyword, and by the codes GitHub and Slack use (`:+1:`, `:tada:`,
  `flag us`).
- Lists ten categories along the bottom, with the emoji you use most first.
- Offers a default skin tone, and a tone of its own for any single emoji: right-click it, hold it,
  or press the Menu key.
- Lists symbols too, by Unicode name (`arrow`, `euro`) or code (`U+2665`).
- Puts the emoji into the app you were typing in, without touching the clipboard. Where an app
  cannot take it that way, it is copied and a note says so. "Insert into the app" can be switched
  off, to only copy.
- Can open beside the text cursor instead of over the window (View > Settings… in the viewer; off
  at first).
- Has a character viewer window with symbol sets, every named Unicode character, favorites and
  recents.

The [manual](docs/MANUAL.md) covers each of these.

## Install

Download the `.deb` from the
[releases page](https://github.com/prestonbrown/cosmic-ext-characters/releases), then:

```sh
sudo apt install ./cosmic-ext-characters_*.deb
```

The package is built for x86_64 on Ubuntu 24.04, and also installs on Debian 13.

A notification asks to open Characters with Super+; (Super is the Windows key). Click it, then
**Set up**. The same switch is in the character viewer under **View > Settings…**. From a
terminal, `cosmic-ext-characters keys install` does it too.

If you see no notification, open Characters from the app library.

## Keys

In the popup: Enter inserts and closes, Shift+Enter inserts and stays open, Ctrl+C copies,
Ctrl+E opens the viewer, Escape closes. Ctrl+? lists every key, in the popup and in the viewer.

## Where your data is

- `~/.local/state/cosmic-ext-characters/`: what you picked (`picks.tsv`), viewer favorites
  (`favorites.txt`) and the record `keys remove` uses.
- `~/.config/cosmic/io.github.prestonbrown.cosmic-ext-characters/`: skin tones, where the
  popup opens, and whether to insert or only copy.

## What it connects to

Nothing on the network. Where an app does not take the emoji directly, Characters copies it. The links under
View > About Characters… open in your browser.

## Limits

- Search words are English.
- Two-person emoji have no skin tone choice.
- With a Noto Color Emoji older than 2.051, as on Ubuntu 24.04, the newest few emoji are left out.
- The viewer has no CJK ideographs or Hangul syllables, and does not insert into other windows.

## Building

```sh
cargo build --release
just test
```

Needs a current stable Rust, `just`, `pkg-config`, the libwayland and libxkbcommon development
files, and the Noto Color Emoji font. The tests also need `dbus-daemon`, and check the emoji list
against Noto Color Emoji 2.051.

`just package` builds a `.deb` from your checkout.

Emoji data comes from Unicode and CLDR, shortcodes from
[gemoji](https://github.com/github/gemoji) and [emoji-data](https://github.com/iamcal/emoji-data);
`tools/gen-emoji.py` and `tools/gen-aliases.py` rebuild the tables.

## License

GPL-3.0-or-later. Third-party licenses are in [THIRD-PARTY-LICENSES.md](THIRD-PARTY-LICENSES.md).
