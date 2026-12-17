# Stwdiu reference

[Back to the README](README.md) · [Search the writing guide](https://twdoor.github.io/stwdiu/guide.html)

- [Library and vaults](#use-stwdiu)
- [Writing and organization](#write-and-organize)
- [Keyboard shortcuts](#keyboard-shortcuts)
- [Files and folders](#files-and-folders)
- [Manuscripts and outlines](#writing-a-manuscript)
- [Export and print preview](#export-and-print-preview)
- [Math and diagrams](#math-and-diagrams)
- [Local template plugins](#local-template-plugins)
- [Themes and Noctalia](#theme-stwdiu)

## Use Stwdiu

Choose **Add vault → Open folder** to use an existing Markdown folder. For a new project, choose **Add vault → New vault** and give it a name. Stwdiu creates a folder with that name in your Documents folder (normally `~/Documents`). Select **Browse** to choose a different parent folder.

Each vault appears as a book in the library. Right-click a book to pick a generated cover color or select **Choose cover image**. Stwdiu copies the image into the vault’s hidden `.twome` folder. Choose **Change cover image** to replace it or **Remove cover image** to restore the generated cover. Both actions keep the original file and any previously imported copies.

Click **New shelf** to add a shelf with its name selected for editing. Double-click an existing shelf title to rename it. Drag books between shelves, or right-click a book to move it. Stwdiu saves shelf assignments and book order. Removing a shelf returns its books to the first shelf. **Remove from library** removes the vault from this device’s shelves and keeps its files and vault session.

The vault overview shows recent documents, creation shortcuts, collections and writing progress. The ribbon on a library book marks the vault you can resume. Choose **Continue writing** to restore the most recent vault, document and typing position, including the active chapter of a manuscript. Inside a vault, the same action shows the chapter you left off in and resumes its draft. Back and forward restore the cursor for each file. Stwdiu centers the restored cursor line when resuming partway through a draft. Use the refresh button to pick up outside changes.

The project sidebar groups documents by collection. Click a heading to collapse a group or the **+** beside it to create a document. Click a document to open it in the active pane, or Ctrl-click to open it beside your work. **Overview** and **Files** are available above the groups.

In texts and manuscripts, the toolbar retracts toward the top edge and the word count fades as you write. Move the pointer to the top edge of the window or press **Esc** to bring the controls back. **Ctrl+Shift+B** (**Command+Shift+B** on macOS) toggles the project sidebar. **Chapters** opens manuscript navigation and **Links** shows connections. Panels grow from the page edges and leave your lines in place. Tooltips grow from the pointer. Menus open from the center. Typing in the draft hides the panels. The toolbar stays available while you browse the library, vault overview, or wiki.

The bottom of the overview shows consecutive local calendar days with saved work and the time the vault is open in the focused Stwdiu window. Click **Set daily goal** to start tracking net words added through saved edits. Click **Words left** to change your target. Progress resets at local midnight. Each vault has its own totals and target.

To use a vault on another device, sync the whole folder, including its hidden `.twome` directory and any wiki `.twome-category.toml` files, then open the synced folder in Stwdiu. Older vault sessions migrate from local app storage when Stwdiu can access the vault. Recent documents, cursor positions, covers, word goals, and writing history travel with the vault. Stwdiu combines work from each device and reloads synced session data on open, on refresh, and periodically while the vault is open. Appearance settings, shelf layout, and device identity stay in each device’s Stwdiu config directory.

## Write and organize

- **Text.** Open a document and start typing. Stwdiu autosaves as you write and reveals Markdown punctuation on the active line.
- **Manuscript.** Write chapter files in one continuous scroll. Enter starts a paragraph, two consecutive presses insert a `***` page break, and Shift+Enter inserts a single newline. Backspace immediately after an Enter shortcut reverses the break. Use **Split chapter at caret** in the Command panel to move the remaining text into a new chapter. Press Backspace in an empty chapter to unlink it while keeping its Markdown draft.
- **Outline.** Edit titles and notes inline. An outline row's title also names its primary chapter in the manuscript. Enter saves a title and opens a new sibling, Alt+Enter starts a child, and Ctrl+Enter opens the note. In a note, Shift+Enter inserts a newline, and Enter saves. Click away to cancel an edit. Hover a row to reveal its drag handle. Choose **…** for section actions such as attaching a chapter or removing a section. Removing a section also removes its subsections from the outline. Linked document files stay in the vault. Row numbers use Roman numerals at the top, ordinary numbers for children, and dotted numbers for deeper levels. A linked row’s word count opens its chapter. Use the pen icon to edit the underlying Markdown directly.
- **Wiki.** A wiki has a category tree, overview, and editable entries. Sidebar search supports abbreviations across category names, entry titles, aliases, and tags. New wikis live in `Wikis/<name>/`. Existing folders named `Wiki/` are recognized. Drag the divider to resize the category sidebar. A category can store a description and default facts for new entries. Entry facts are Markdown header lines such as `- **Age** : 17` and appear in the infobox, where you can edit a value, follow its wiki link, or remove the field. Aliases appear as editable chips in the entry header. Wiki prose is rendered as Markdown. Click a block to edit its source in place and use Esc to return to formatted text. Stwdiu also indexes inline `#tags`. **Linked from**, **Mentions**, and **Links to** expand individually. Hover a reference and click its card to open the entry. Ctrl-click also opens it while writing. Use `[[Entry Name]]`, `[[Entry Name|display text]]`, or relative Markdown links for explicit links.
- **Images.** Click an image or wiki cover to open it. Scroll or pinch to zoom at the pointer, then drag to pan. Double-click to zoom in or fit the image again. Use **+** and **−** to zoom, **1** for actual size, **0** to fit, and the arrow keys to pan. Press **Esc** or click outside the image to close it.
- **Split view.** Choose **Split** and type a title or path to find another document. Use ↑/↓ and Enter to open it, or Esc to close the picker. You can also Ctrl-click an internal link to open it beside the current document (Command-click on macOS). Drag the divider to adjust the pane widths. Each pane has its own back and forward history. Below 900 pixels wide, Stwdiu shows only the active pane. Use the switch button in the toolbar to see the other file. Widen the window to restore both panes and the divider position. Click the vault name to return to a single vault home panel.

In a draft, double-click to select a word or triple-click to select a line. Right-click the selection to see formatting commands and their current shortcuts. Use the arrow keys and **Enter** to choose, or **Esc** to return to the same selection.

In text files and wiki entries, Enter inserts a newline. Press Enter twice to start a new paragraph.

**Ctrl+Z** and **Ctrl+Shift+Z** undo and redo text edits, manuscript breaks, and chapter changes in the active pane. In a wiki article, you can undo prose edits after pressing Esc or moving to a different block. On macOS, use Command for undo and redo.

Opening brackets, quotes, and Markdown marks such as `*`, `$`, and backticks insert a matching closer. Type the closer to move past it, or press Backspace between an empty pair to remove both characters. Typing an opener with text selected wraps the selection. Under **Settings → Writing** (or via the Command panel), you can independently toggle pairing, **Smart typography** (auto-converting straight quotes to curly quotes `“ ”` / `‘ ’`, `--` to `—`, and `...` to `…` outside code, math, links, comments, and `---` rules), **Typewriter scrolling** (keeping the active line vertically centered as you type), **Focus dimming** (softly fading surrounding paragraphs and inactive manuscript chapters), fading status hints, and spellcheck.

**Spellcheck** underlines unrecognized words while you write using Hunspell dictionaries (from `<vault>/.twome/dictionaries/`, `<config_dir>/dictionaries/`, or system Hunspell folders) and automatically accepts wiki entry titles and aliases from the open vault. Right-click a marked word on desktop (or place the caret in it on Android to use the suggestion strip above the writing bar) to apply a suggestion, add it to the vault dictionary (`.twome/dictionary.txt`, synced with the vault), or add it to your personal dictionary (`dictionary.txt` in your config directory). Under **Settings → Writing**, set a global default language, override the language per vault (saved in `.twome/spellcheck.toml` so switching vaults switches languages automatically), download missing dictionaries directly from the language picker, or run **Toggle spellcheck** from the Command panel.

**Find and replace.** Press **Ctrl+F** to find in the active document or across all chapters of an open manuscript, or **Ctrl+H** to open with replacement controls. Toggle **Match case**, **Whole word**, and **Regular expression** directly in the bar. Use **Enter** / **Shift+Enter** (or **F3** / **Shift+F3**) to step through matches, **Replace** to change the active match, **All** to replace every match in the document or manuscript, and **Esc** to close the bar. Press **Ctrl+Shift+F** to search prose across every file in the vault, then press **Enter** (or **Ctrl+Enter** to open beside) to jump straight to a matching line. On macOS, use Command in place of Ctrl.

Open the **Command panel** with **Ctrl+Space** or the toolbar search button. Search for a file by title or path, or run actions such as **New text**, **Refresh vault from disk**, and **Settings**. Click the terminal icon or start the query with `>` to show only commands. Click a result or use **↑/↓** and **Enter**. Try `sttngs` for **Settings** or `nw txt` for **New text**. When text is selected, formatting actions appear first. You can also search for an assigned shortcut or a topic such as `format`, `font`, `theme`, or `keybinds`.

Use **Ctrl+Enter**, **Ctrl-click**, or a file result’s **Open beside** button to open it in the other pane. On macOS, use Command for the modified actions. When a split is already active, a regular file open lets you choose **Left** or **Right** with the mouse or arrow keys.

Right-click a file, folder, wiki sidebar item, collection card, outline section, or manuscript chapter for actions on that item. For example, right-click a wiki category and choose **New entry here**, or right-click a selected file and choose **Move to folder** to move the selection.

Use **Ctrl+N** to start a new text, **Ctrl+O** for a vault folder path, **Ctrl+S** to save, and **Ctrl+K** to insert a local link while editing. Select a word or phrase before inserting a link to keep it as the label. Search by title or path, move through the results with **↑/↓**, and press **Enter** to link the highlighted document. On macOS, use Command for those shortcuts. Mouse-wheel steps ease through the writing pane, and trackpad gestures use their native pixel deltas.

### Keyboard shortcuts

Open **Settings** with the toolbar gear or **Ctrl+,**, then choose **Shortcuts**. The command panel also has a **Shortcuts** button. Search by action or key. Click **+** to add another shortcut, or click an existing shortcut to replace or remove it. Press the keys together and choose **Save**. If another action uses that shortcut, Stwdiu names it before you choose **Reassign**. **Esc** cancels recording. **Reset all** restores the built-in shortcuts after confirmation.

Select text and press **Ctrl+B** for bold, **Ctrl+I** for italic, **Ctrl+Shift+X** for strikethrough, **Ctrl+Shift+H** for highlight, or **Ctrl+E** for inline code. A mix of formatted and plain paragraphs gets a consistent style in one undo step. Press the same shortcut again to remove the formatting. With no selection, type between the inserted marks and press the shortcut again to continue outside them. **Block quote** and **Bulleted list** work on whole lines. Find them in the command panel or assign your own keys. On macOS, the default editing shortcuts use Command in place of Ctrl.

You can also edit the `[keybinds]` table in [config.toml](config/config.toml). The folder icon in Settings reveals your copy. Each shortcut has one action, and multiple shortcuts can share an action. For example, these lines give the palette two shortcuts.

```toml
[keybinds]
"Ctrl+Space" = "open palette"
"Ctrl+P" = "open palette"
"Ctrl+B" = "bold"
"Ctrl+Shift+B" = "toggle sidebar"
```

Add lines to the existing table to keep your other shortcuts. A missing table uses the defaults. An empty table clears all app shortcuts. Stwdiu reloads changes while running and keeps the last working shortcuts if an edit is invalid. The first edit in Settings writes the complete table for older configs. Generated themes stay separate.

Use the lowercase action labels from Settings. For a local template, use `new template` followed by its ID, such as `new template local.character-sheet`. Shortcuts need Ctrl, Alt, or Super (Command on macOS), or a function key from F1 through F24. Shift can be added to any of them. Escape stays available for closing panels.

### Files and folders

Type a title and press Enter to create a file in its default folder. The panel shows the final path before saving. To change the file type, open the menu beside the panel title. Your title and any compatible folder you picked stay in place.

- **Folder** lists destinations in the vault. Search by name or path, choose **Vault root**, or type a new path such as `Drafts/Act One`. Hover over a folder and click its folder-plus icon to start a subfolder there. Stwdiu creates new folders when you create the file.
- **Outline** lets you link an existing outline to a new manuscript. Search by title or path and check the path under each result. Choose **No outline** to clear the selection.
- Use the arrow keys and Enter to select a result. Escape closes the list and keeps the title. Press Enter in the title field to create the file. When adding optional starting text, sections, or a description, use **Ctrl+Enter** (**Command+Enter** on macOS) to create it.

Open **Files** from the vault home or use **Browse files** in the Command panel. Choose **New file** or press **Ctrl+N** to create a file in the current folder. You can also right-click a folder and choose **New file here**. Click to select a file and double-click to open it. Ctrl-click (Command-click on macOS) adds or removes a file from the selection, and Shift-click selects a range in the current sort order. Drag a file or a selection onto a folder to move it. Pause over a folder, the `..` parent folder row, or the vault root shortcut to open that location mid-drag. Drop inside the file list to move into the current folder. You can also use **Move to folder** from a file’s context menu. **New folder** accepts a vault-relative path such as `Books/Sangu`. Stwdiu updates links that would break or change targets after the move. Convert compiled BYOK manuscripts to links before moving them. **Delete file** and **Delete folder** ask for confirmation, then move the item and any contents to the vault’s hidden `.twome/trash` folder. Each deleted copy keeps its original relative path inside a unique trash directory so it can be restored manually.

### Writing a manuscript

Top-level outline sections with subsections appear as dividers in the manuscript. Click **Start writing** on an empty chapter or a planned outline entry to begin drafting. Scroll to the end of the manuscript and hover over the bottom center of the pane to open **New chapter** and **Attach file**.

Pause at the **left edge** of a manuscript pane to see the full chapter list. Move away to hide it, or use **Chapters** in the header to keep it open. The right edge stays free for scrolling. Click a title to jump to it. Press **Ctrl+J** (**Command+J** on macOS) to search by title or chapter number, then use **↑/↓** and **Enter** to jump. **Esc** returns to the draft.

Hover over a chapter number to reveal its drag handle and drag to reorder. Use **…** on a row for chapter actions or beside **Chapters** for manuscript and outline actions. Click a missing chapter to choose a replacement file. **New chapter** and **Attach file** are also available at the bottom of the last chapter. Each manuscript saves its own chapter order, even with no outline. Stwdiu saves the effective chapter list the first time you open an existing linked manuscript.

```markdown
<!-- twome: manuscript -->
<!-- twome: chapter list -->

outline = [[./Sangu Outline.md]]

## Chapters

- [[./Drafts/The Crossing.md]]
- [[./Drafts/The Harbour.md]]
```

**Link outline** associates chapters with uniquely matching outline rows. Use **Assign outline row** in **Chapters** to set or change an association. **Apply outline order** reorders matched chapters in the current manuscript. **Import chapters from outline** adds files already linked from unused outline rows. **Duplicate manuscript with chapters** creates a sibling manuscript and a folder of independent chapter copies that share the same outline. Links between copied chapters point to the copies, and links to research and other documents retain their targets.

Double-click the title at the top of any open Markdown document to rename it in place. You can also double-click a chapter heading inside a manuscript. The title is saved inside the Markdown, and the filename remains a stable link target. Chapter renames also update linked outline rows and manuscript labels.

Outline rows are Markdown list items. A row may have a chapter link, indented notes, and child rows.

```markdown
- The crossing [[Chapter One]]
  Establish the route before the storm.
  - Return to the harbour [[Chapter Two]]
```

Stwdiu can recognize a BYOK export when its compiled manuscript matches the numbered snapshots and the original chapters can be identified unambiguously. It opens the original files for editing and hides the snapshots from the vault list. **Convert to links** replaces the compiled Markdown with a Stwdiu manuscript. Existing snapshot files stay on disk. Legacy wiki UUID links resolve by the exported link label when it identifies a wiki entry.

### Export and print preview

Export any open text, wiki entry, or full manuscript from the **Command panel** (**Ctrl+Space** → **Export document**, or search `pdf`, `epub`, `print`, or `ieee`). Stwdiu opens a full **Print preview & export** page in the active pane (use **Back** or **Esc** to return to your draft), keeping the toolbar clutter-free. On Android, Print Preview adapts to narrow screens with a **Preview** / **Style & font** switcher and writes exported files straight into the vault’s `Exports/` folder (including synced SAF vaults).

- **Formats.** Export to **PDF** (built-in offline typesetter with embedded TrueType/OpenType Unicode fonts), **EPUB** (EPUB 3.3 package with chapters, cover image, embedded fonts, and linked notes), or **Compiled Markdown** (single Markdown file with resolved `[[Wiki|Label]]` links and assembled chapters).
- **Fonts and style templates.** Choose any installed system font (or fonts placed in `<config_dir>/fonts/`) and switch between built-in styles: **Novel** (6 × 9 in trade book), **Clean Paper** (A4 single-column), **IEEE Paper** (US Letter two-column layout with Roman section numbering and numbered `[1]` footnote citations collected into a `REFERENCES` section), and **Submission Manuscript** (double-spaced monospace). You can also override footnote placement between **Page**, **Endnotes**, and **IEEE [1]**, and add optional author/subtitle metadata before saving.
- **Custom export templates.** Click the folder button next to **Style template** (or create `<config_dir>/export-templates/`) and add either `<id>.toml` or `<id>/template.toml` (with an optional `extra.css` appended to EPUB stylesheets).

```toml
name = "University Thesis"
page_size = "a4"            # a4 | letter | trade | digest | custom
columns = 1                 # 1 or 2
body_font = "DejaVu Serif"
font_size = 11.0
line_height = 1.5
justify = true
number_headings = "decimal" # none | ieee | decimal
footnotes = "page"          # page | endnotes | ieee_references
```

### Math and diagrams

Write inline LaTeX as `$E = mc^2$` or `\(E = mc^2\)`. For a centered equation, use `$$` or `\[` and `\]` on their own lines, or a fenced block labeled `math`. Equations scale with the writing font size in Settings.

```markdown
The area of a circle is $A = \pi r^2$.

$$
\int_0^1 x^2\,dx = \frac{1}{3}
$$
```

Use a fenced block labeled `mermaid` for a diagram. Click a rendered equation or diagram to reveal its Markdown source while editing.

````markdown
```mermaid
flowchart LR
    Draft --> Review --> Publish
```
````

## Local template plugins

### Try the character sheet

On Linux, run these commands from the repository checkout. Launching with Cargo runs the build from this checkout.

```sh
config_home="${XDG_CONFIG_HOME:-$HOME/.config}"
mkdir -p "$config_home/twome/plugins"
cp -r examples/plugins/character-sheet "$config_home/twome/plugins/"
cargo run --locked
```

Open a vault and choose **New character sheet** on its overview. You can also find it in the Command panel with **Ctrl+Space**. Enter a name such as `Mara` and choose **Create**. In the **Overview** card, click **Add value** beside **Role** to edit that field in the Markdown. **Background** and **Relationships** have their own cards. The creation form lets you change the destination or append starting text.

Each installed template has a tab under **Documents** with the number of documents that use it in the current vault. Moving a document keeps it in its template’s collection. If the template is absent, its documents appear under **Texts**.

Stwdiu reads local plugins when it starts. If you add, edit, or remove a plugin while a vault is open, click **Refresh vault from disk** to update **Create**, **Collections**, and the Command panel.

### Write a template

Create a folder such as `research-note` inside `twome/plugins` in your config directory. Put these two files directly inside it.

```text
research-note/
  plugin.toml
  starter.md
```

In `plugin.toml`, describe how the template appears in Stwdiu.

```toml
version = 1
id = "local.research-note"
name = "research note"
default_folder = "Research"
```

| Field | Meaning |
| --- | --- |
| `version` | Use `1` for the current template format. |
| `id` | A unique ID that stays with the documents. Use lowercase letters, digits, hyphens, and underscores in dot-separated segments that start with a letter. Stwdiu reserves the `twome.` prefix. |
| `name` | The label for the collection tab and the name after **New** in the menus. Use any single-line name. |
| `default_folder` | An optional path inside the vault. Omit it for `Texts` or use `.` for the vault root. |

Write the body of the template in `starter.md`. Stwdiu adds a level-one heading using the name entered in the creation form, so use level-two headings for sections.

```markdown
## Question

## Sources

## Notes
```

Changing the starter only affects documents created afterward. Stwdiu records the ID in a Markdown comment on the first line. Keep the same ID when you rename the plugin or move its folder. Existing documents still open in the base editor on a device where the plugin is absent.

### Style a template

Put an optional `style.toml` beside `plugin.toml` and `starter.md`. This example gives the **Sources** section its own card and shows labeled bullets under **Notes** as fields.

```toml
width = 740
drop_cap = false
scene_break = "◇  ◇  ◇"

[sections.Sources]
layout = "card"

[sections.Notes]
layout = "fields"
tone = "accent"
```

| Setting | Effect |
| --- | --- |
| `width` | Maximum width of the writing column in pixels. Omit it to use the app setting. |
| `drop_cap` | Enlarge the first letter of the opening paragraph. |
| `scene_break` | Replace Markdown horizontal rules with this single line of text. Use an empty string for ordinary rules. |
| `layout` | Use `card` to group a heading and its contents, or `fields` to also lay out labeled bullets as field rows. The default is `card`. |
| `tone` | Tint a card using `neutral`, `accent`, `success`, `warning`, or `danger` from the active theme. |

Section names match heading text exactly. Use a quoted key for a heading with spaces, such as `[sections."Further reading"]`. A section runs to the next heading at the same or a higher level. You can style a subsection separately.

For field rows, use an unordered list with one bold label and a colon per item.

```markdown
## Notes

- **Status**: Draft
- **Next step**:
```

Click any value or **Add value** to edit the Markdown in place. Ordinary lists and richer content render as Markdown inside the card. The same style applies to existing documents that use the template. Use **Refresh vault from disk** to see your changes. Stwdiu reports invalid styles and opens affected documents with the default layout.

### If a template is missing

- Launch this checkout with `cargo run --locked` while testing the local plugin support. An older installation launched from the application menu may predate it.
- On Windows, check `%APPDATA%\twome\plugins`. On Linux, check `$XDG_CONFIG_HOME/twome/plugins` or `~/.config/twome/plugins` when `XDG_CONFIG_HOME` is unset. Each plugin needs its own folder with both files saved as UTF-8.
- Open a vault and click **Refresh vault from disk**. Stwdiu reports manifest errors, duplicate IDs, and missing starter files at the bottom of the window.

## Theme Stwdiu

Stwdiu starts with a dark theme. **Settings** changes the base theme, palette, font family, font size, line height, writing width, default sidebar width, and corner radius. The corner radius slider defaults to 6 px and ranges from 0 px for square corners to 12 px. The writing page and the curves where panels meet it use twice that radius. The `writing_font` family applies to prose. Controls use a separate sans-serif font. Writing font size applies to document content across texts, manuscripts, outlines, and wikis. On Windows, Stwdiu uses `%APPDATA%\twome\config.toml`. On Linux, it uses `$XDG_CONFIG_HOME/twome/config.toml` with `~/.config` as the default config home. The optional `theme.toml` next to [config.toml](config/config.toml) overrides matching keys. Appearance changes reload while the app runs.

The sample under **Settings → Writing** previews your font, size and line height together. **Settings → Appearance** groups the theme, palette and interface controls. Enable **Reduce motion** to open and dismiss panels immediately, keep books still on hover and turn off mouse-wheel easing. This setting is stored as `reduce_motion` under `[appearance.layout]`.

For Noctalia, install the [palette template](config/noctalia.toml.in) and register it in Noctalia's theme configuration.

```sh
config_home="${XDG_CONFIG_HOME:-$HOME/.config}"
install -Dm644 config/noctalia.toml.in "$config_home/noctalia/templates/twome.toml"
```

```toml
[theme.templates.user.twome]
input_path = "$XDG_CONFIG_HOME/noctalia/templates/twome.toml"
output_path = "$XDG_CONFIG_HOME/twome/theme.toml"
```
