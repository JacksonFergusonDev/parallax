# Keyboard and screen reader support

What every view should do, how the checks cover it, and what still needs a person.

## Expected keyboard patterns

| Element | Keys and behaviour | Use |
| --- | --- | --- |
| Dialog | Focus moves in on opening and can't leave. Tab wraps at the ends. Escape closes it, unless its work can't be stopped or closing would lose work or choices (see below). Focus returns to whatever opened it, or to the current tab if that can't take it. Window shortcuts are off behind it. | [`Dialog`](../app/src/components/Dialog.tsx) |
| Menu button | Return or Space opens at the first item, Up Arrow at the last. Arrows, Home and End move. Escape and Tab close it and return to the button. | [`DropMenu`](../app/src/components/DropMenu.tsx) |
| Segmented choice (`radiogroup`) | One tab stop. Arrows, Home and End move and choose. | [`radioGroup`](../app/src/a11y/roving.ts) as the group's `ref` |
| Tabs (`tablist`) | One tab stop. Left, Right, Home and End move and choose. | [`tabList`](../app/src/a11y/roving.ts) as the list's `ref` |
| Book grids, shelves and lists | One tab stop per collection (roving `tabindex`). In cover grids and series shelves, all four arrow keys move in 2D using the rendered column count, wrapping across shelves; in list view, Up and Down move row by row; Home and End jump to the first and last book. `Shift` with arrows, Home or End extends selection. Windowed collections scroll the target into view and land focus without dropping it. | [`bookNav.ts`](../app/src/a11y/bookNav.ts), [`BookWindow`](../app/src/components/BookWindow.tsx) |
| Filters and view switches | Ordinary buttons with `aria-pressed`, each a tab stop. | |
| Other floating layers | Escape closes only the topmost. | [`pushLayer`](../app/src/a11y/layers.ts) |
| Book details | ⌘I (Ctrl+I) moves to the panel. In a field, Escape first leaves the field for the panel. Escape then closes the panel and returns to the book, also after Save has let the focus go. | |
| Reader panels and footnotes | Opened from the keyboard, focus moves in and returns to the button or link; opened with the mouse, it stays put. Going to a chapter, note, bookmark or search result puts focus on the page. Space presses a button reached by keyboard; a button left focused by a click doesn't take it, so Space turns the page. Up, Down and Page keys scroll an open panel instead of turning the page. | [`panels.ts`](../app/src/reader/panels.ts) |
| Reader dictionary popover | Choose **Define** on a 1 to 3 word selection (or press `D` in keyboard highlight mode). Clickable synonyms look up related words with **Back** history. Escape closes it and restores focus. | [`dictionary.ts`](../app/src/reader/dictionary.ts) |
| Reader keyboard highlighting | Press `H` (or **Highlight** in the Notes panel) to enter highlight mode on visible text. Arrows move by sentence or word, `Shift+Arrows` extend or shrink the selection, `S` switches between sentence and word units, `1` to `4` choose a colour, `D` defines a short selection, `N` saves and opens the note field, `Enter` saves, and `Escape` cancels and restores focus. Polite live-region announcements describe each change. | [`keyboardHighlight.ts`](../app/src/reader/keyboardHighlight.ts) |
| Reader illustration lightbox | Press `Enter` or `Space` on a focused illustration (or click it) to open the modal viewer. Focus is trapped inside the dialog; `+`/`-`/`0`/`1`/`2` zoom, arrow keys pan when zoomed, and `Escape` closes and returns focus to the page. | [`lightbox.ts`](../app/src/reader/lightbox.ts) |
| Comic pages | Arrows turn the page. When zoomed past 100%, they scroll the page first and turn once there's no further to go. | |

## Escape and unsaved work

Escape is easy to press by accident. Anything inside a dialog with `data-hold-escape` makes it wait: a lookup still running, ticks or text the user changed, a key half typed, a Kobo update in progress. The dialog's own buttons still work. Set the attribute in any new dialog that holds something Escape would throw away. A dialog or menu left open in a hidden tab doesn't count: it gets no keys or announcements.

On macOS, the web view may skip buttons when you press Tab unless **Keyboard navigation** is on in System Settings › Keyboard.

## Names, state and announcements

- Use a native element first. Add ARIA only for what HTML can't say.
- Every control needs a name that makes sense alone. Icon buttons take `aria-label`, fields take a label (a placeholder isn't one), and `<progress>` needs `aria-label`. Hide decorative icons and glyphs with `aria-hidden`.
- Say selection and expansion with `aria-pressed`, `aria-selected`, `aria-current` or `aria-expanded`, not color alone.
- Read out results with [`useAnnounce`](../app/src/a11y/announce.ts). It speaks from inside the open dialog, where screen readers can hear it. Errors shown in a dialog take `role="alert"`. Announce that work started and how it ended, never each book or percentage.
- Text for screen readers only takes the `.sr-only` class.

## Testing a new view

`pnpm --dir app test` runs these in jsdom.

- A view or dialog in the main window: add a line to `VIEWS` or `DIALOGS` in [`app.test.tsx`](../app/src/a11y/app.test.tsx). A dialog entry also checks its name, initial focus, Escape and where focus returns. It waits for results, so if the dialog shows a new loading message, add its words to `LOADING` in [`testing.ts`](../app/src/a11y/testing.ts), and give later screens their own test.
- Anything else: render it and `expect(await violations()).toEqual([])`, with [`violations`](../app/src/a11y/axe.ts) and the keyboard helpers in [`testing.ts`](../app/src/a11y/testing.ts).
- A state behind a mock flag (`?kindle`, `?setup`, `?readonly`) needs its own test file, using [`renderApp`](../app/src/a11y/mockApp.ts), because the mock reads its flags once.

jsdom computes no layout, so these checks can't judge contrast, focus visibility, target size or reflow. [`design.test.ts`](../app/src/design/design.test.ts) checks palette contrast; check the rest in the browser mock at 1280×900 and 800×560, in light and dark themes. Don't disable an axe rule for a view. An exception goes in `axe.ts` with the elements it covers and why.

## Known limits

- Some explanations appear only as hover tooltips.
- A book's accessible name is its title and author, which doesn't contain the badges drawn on its card as written. Voice Control users can say the title.

## VoiceOver checklist

The automated checks don't run a screen reader. Before a release with interface changes, turn VoiceOver on (⌘F5) in the built app and check:

- [ ] Library: the tabs, search field, filters and view switches are announced with their state. A book says its title, author, progress and device badge, and whether it's selected.
- [ ] Search for something: the number of books shown is read once.
- [ ] Select a book, press ⌘I, edit a field, save, then press Escape: you end up back on the book.
- [ ] Open Library tools and one tool: VoiceOver names each dialog, stays inside it and returns to where you were.
- [ ] Send a book: you hear that it started and how it ended, without a running commentary.
- [ ] Press ⇧⌘F and search inside your books: the number of passages is read once, and reading your books in the background doesn't interrupt. Down Arrow moves into the passages.
- [ ] Reading → Highlights: each **Copy** and **Open passage** button says which highlight it's for, and **Export…** says when it's done.
- [ ] On Kobo and Reading: the sidebar says which collection is current, and the charts say their numbers.
- [ ] Settings: each tab is named, and each control reads with its label.
- [ ] First-run setup: each step's title is read as you arrive.
- [ ] Book reader: open Contents, Notes, Search and Appearance, then a footnote. Press `H` to select and save a highlight with the keyboard, press `D` to define a word, and open an illustration in the lightbox. Focus follows and comes back.
- [ ] Comic reader: turning a page reads the page number.
