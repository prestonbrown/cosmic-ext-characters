# Characters manual

Characters is an emoji and symbols picker for the COSMIC desktop. You press a key, type a few
letters, press Enter, and the emoji is where you were typing.

This manual covers using it. For installing and building, see the [README](../README.md).

## Contents

- [Opening the popup](#opening-the-popup)
- [Opening at the text cursor](#opening-at-the-text-cursor)
- [Finding an emoji](#finding-an-emoji)
- [Inserting](#inserting)
- [Copying](#copying)
- [Skin tones](#skin-tones)
- [Symbols](#symbols)
- [The character viewer](#the-character-viewer)
- [Keyboard reference](#keyboard-reference)
- [Command line](#command-line)
- [Troubleshooting](#troubleshooting)

## Opening the popup

Super+; opens the popup over the window you are in, and closes it again. Super is the Windows key.

Set the key up once, in any of these ways:

- Click the notification shown the first time, then **Set up**.
- In the [character viewer](#the-character-viewer), click **Set up** in the line at the top.
- In the viewer, choose **View > Settings…** and switch on **Open with Super+;**.
- In a terminal, run `cosmic-ext-characters keys install`.

If Super+; already does something else, nothing is changed. The viewer names what has it, and
**Replace** in Settings takes the key; switching off gives it back. From a terminal that is
`keys install --replace`.

![The line that offers the key](images/key-line.png)

To use another key, open COSMIC Settings, then Input Devices, Keyboard, Keyboard Shortcuts, Custom
Shortcuts, and add one with the command `cosmic-ext-characters toggle`.

A click outside the popup closes it, as does Escape.

![The popup](images/popup.png)

## Opening at the text cursor

The popup can open right beside the text cursor instead. This is off at first. To turn it on, open
the character viewer (Ctrl+E in the popup), choose **View > Settings…**, and switch on **Open at the
text cursor**. It applies the next time the popup opens.

- The keys are the same. Shift+Enter keeps it open for the next emoji.
- It closes when you click elsewhere, when another window takes the keyboard, or when the app moves
  its text cursor. In a terminal it stays open while programs print. In COSMIC Terminal it then
  moves along with the cursor.
- On a small screen it is shorter, and may leave out the category bar.

The popup still opens over the middle of the window when:

- no text field is in use,
- the app does not say where its text cursor is (X11 apps never do),
- fcitx5 or ibus is running.

In Chromium browsers and terminals, a click in the window does not always close it. Press Escape or
Super+;.

## Finding an emoji

The search field has the keyboard when the popup opens. Type part of a name or a keyword. Every
word you type has to match.

![Searching for heart](images/search.png)

The codes GitHub and Slack use work too:

- `:+1:` or `+1` is thumbs up.
- `:tada:` is the party popper.
- `flag us` or `:flag-us:` is the United States flag.
- A code you have not finished, such as `:satisf`, lists the codes that begin that way.

Without a search, the popup lists your frequently used emoji and then every category. The bar at
the bottom jumps to a category. Arrows and Page keys move the selection, and the line above the
bar names the selected emoji.

## Inserting

Press Enter or click an emoji. The popup closes and the emoji appears where you were typing, in
the window you were in. The clipboard keeps what it had.

Shift+Enter inserts and brings the popup back for the next one.

What you insert into a password field is not added to your frequently used emoji, and a skin tone
you pick for it there is not kept.

Not every app can take an emoji this way. It is copied instead, a note says so, and you paste it
with Ctrl+V, when:

- the window has no text field that answers, as in X11 apps
- an input method like fcitx5 or ibus is running

While Prattle runs, the emoji goes in through it.

## Copying

Ctrl+C copies the selected emoji and leaves the app alone. To have Enter and clicks copy too,
switch **Insert into the app** off in the menu behind the hand button (Ctrl+T, then the arrows and
Enter), or in the character viewer under View > Settings….

A note at the bottom of the screen reminds you to paste with Ctrl+V. It also appears when an emoji
could not be inserted and was copied instead.

![The note after copying](images/toast.png)

## Skin tones

The hand button (or Ctrl+T) sets the tone used for every emoji that has one.

![The default tone menu](images/tone-menu.png)

For one emoji, right-click it, hold it, or select it and press the Menu key or Shift+F10. Choose a
tone with the arrows and Enter, or click it. The emoji is inserted in that tone, and Characters
remembers the tone for it. **Reset tones set for single emoji**, in the hand button's menu, forgets
them all. **Undo**, offered for a few seconds afterward, puts them back.

![The tones of one emoji](images/tone-popover-right.png)

Escape or a click beside the small popup closes it without choosing.

## Symbols

A search also lists symbols under the emoji, by their Unicode names: `arrow`, `euro`, `section`.
A code such as `U+2192` finds that character. A search that starts with `:` lists only emoji.

![Symbols under the emoji](images/popup-symbols.png)

## The character viewer

Ctrl+E, the expand button at the end of the category bar, or
`cosmic-ext-characters viewer` opens the viewer. It takes your search with it.

![The viewer](images/viewer.png)

- The sidebar holds your recent characters, your favorites, ten symbol sets and all of Unicode.
- The right pane shows the selected character: its name, code point, UTF-8 bytes, HTML entity,
  block, category, and how installed fonts draw it.
- Enter or a double-click copies the character. Two buttons copy its `U+` code or HTML entity.
- The star, or Ctrl+D, adds the character to your favorites or takes it out.
- The search field takes names, `U+` codes, or a pasted character.

![Searching by name](images/viewer-search.png)

![Favorites](images/viewer-favorites.png)

**View > Settings…** has **Insert into the app**, **Skin tone**,
[opening at the text cursor](#opening-at-the-text-cursor) and the [Super+; switch](#opening-the-popup).

**View > Keyboard shortcuts…** lists the keys in a side panel, and **View > About Characters…** shows
the version, license and links. Choosing the same entry again closes the panel.

In a narrow window the right pane moves under the grid, and the sidebar becomes a list at the top.

## Keyboard reference

Ctrl+? or F1 shows these lists in the popup and in the viewer.

### Popup

| Keys | Action |
|---|---|
| Arrows | Move |
| Page Up, Page Down | Move a page |
| Enter | Insert or copy, and close |
| Shift+Enter | Insert or copy, and stay open |
| Ctrl+C | Copy only |
| Menu, Shift+F10 | Tones of the selected emoji |
| Ctrl+T | Default tone and menu |
| Ctrl+E | Character viewer |
| Ctrl+?, F1 | Keyboard shortcuts |
| Esc | Close |

### Viewer

| Keys | Action |
|---|---|
| Arrows | Move |
| Page Up, Page Down | Move a page |
| Ctrl+Page Up, Ctrl+Page Down | Previous or next set |
| Ctrl+F | Search |
| Enter, Ctrl+C | Copy the character |
| Ctrl+Shift+C | Copy the U+ code |
| Ctrl+H | Copy the HTML entity |
| Ctrl+D | Add to or remove from favorites |
| Ctrl+, | Settings |
| Ctrl+?, F1 | Keyboard shortcuts |
| Ctrl+W | Close the window |
| Esc | Close the side panel, or clear the search |

## Command line

| Command | What it does |
|---|---|
| `toggle` | Show or hide the popup |
| `show`, `hide` | Show or hide it |
| `serve` | Run the background service |
| `quit` | Stop the service |
| `viewer [--search TEXT]` | Open the character viewer |
| `keys install`, `keys remove`, `keys status` | Manage the Super+; shortcut |

## Troubleshooting

**Super+; does nothing.** Look at the switch under **View > Settings…** in the viewer, and switch
it on. If it is on, run `cosmic-ext-characters toggle` in a terminal and read what it says.

**Enter does not put the emoji in the app.** If a note says it was copied, paste with Ctrl+V
(Ctrl+Shift+V in most terminals); this also happens when you switch windows before the emoji is in.
Which apps take it directly is under [Inserting](#inserting).

**The popup does not open at the text cursor.** Check that the setting is on, and see
[when it opens over the window instead](#opening-at-the-text-cursor).

**An emoji is missing.** The list is made for Noto Color Emoji 2.051 and is updated with Characters.

**The newest emoji are not listed, or one has no skin tones.** The installed Noto Color Emoji font
is older than 2.051, as on Ubuntu 24.04. Characters leaves out what the font cannot draw.

**The log.** The service writes `$XDG_RUNTIME_DIR/cosmic-ext-characters.log`. It holds timings and
errors, not what you typed or picked.
