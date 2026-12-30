# Stwdiu for Android

Stwdiu starts with a private draft inside its on-device vault. Tap the **library icon** at the top left to open the on-device vault overview or connect shared folders. The next launch restores your last screen and, when editing, your cursor position.

## Update from GitHub

The ARM64 phone build checks GitHub Releases when Stwdiu starts. Tap **Review** on the in-app notice or open **Settings → Updates** (the download icon) to check manually. **Later** hides the notice for this session. Prereleases are optional.

The **APK installer** dropdown starts on **Android default**, which uses your preferred APK handler. You can also choose **Ask every time**, select a compatible installer app on your device, or opt into **Built-in**. Stwdiu remembers your choice.

Tap **Update** to download the APK. Stwdiu checks the APK against the release’s `SHA256SUMS`, package name and version before opening the installer. Confirm the installation there. If you use **Built-in** and Android asks for permission, allow installs from Stwdiu, return and tap **Continue**. If verification fails, you can retry or open **View release**.

Updates require a compatible signing key. A local debug build usually cannot install the official release over itself. Uninstalling clears private drafts, so back them up first.

## Write by touch

- Tap the page to place the cursor. Swipe over the text to scroll, even with the keyboard open. Double-tap or hold a word to select it, then drag either handle to adjust the selection. You can also keep holding and slide across the text.
- The toolbar above the keyboard applies bold, italic, strikethrough, highlight, inline code, quotes and bullets. Tap the same style again to remove it. The changes are saved as Markdown.
- Tap **Edit** for cursor arrows, **Word**, **All**, cut, copy and paste. The arrows step over complete characters, including combined emoji. **All** selects the editable body and leaves a hidden title in place.
- Press Return to continue a bullet or quote. Press Return on an empty marker to end the block. Use the curved arrows to undo or redo.
- When a landscape keyboard leaves little room, the controls share one row. Switch between **Edit** and **Aa** to see selection or formatting tools. Tap the checkmark to save and get the full page back.

## Work with a vault

1. Tap **Open folder** and choose an existing vault or make a new folder in Android's picker. Tap **Use this folder** and allow access. You can connect several folders.
2. Tap a vault cover in the library to open its **Overview**. **Continue writing** takes you back to your last document or manuscript chapter at the saved cursor. **Recent** lists the other documents you opened. Tap the writing goal to edit it.
3. Choose a collection to browse manuscripts, outlines, wikis or texts. Use **New** to choose a template, destination and optional starting text. A new manuscript can link to an existing outline. For a wiki entry, open the wiki or one of its categories first.
4. Browse **Files** to create folders and documents. The menu beside a file lets you rename its title, move it or select it. Tap more files to add them to the selection, then choose **Move**. Moving files updates links in indexed Markdown documents. Refresh the overview to rescan the vault.
5. Stwdiu saves after a pause in typing and when the app loses focus. Tap the checkmark to save and hide the keyboard. **Saved to vault** means the storage provider returned the edited contents when Stwdiu read the file back.
6. Use Back to retrace your steps or **Go forward** to reopen a page. To disconnect a vault, use the menu below its cover and confirm **Forget folder**. Stwdiu releases the saved permission and clears that folder's working copies. The original files stay in place.

## Organize and customize

- In the library, use **New shelf** to group vaults. The menu on a book lets you assign a shelf, pick a cover image or choose a color.
- **Settings** includes writing preferences, spellcheck dictionaries, appearance, plugins, and keyboard shortcuts.
- Under **Settings → Plugins**, turn on the **Official catalog** to browse, install, update, and uninstall signed v2 plugins (check permissions and `min_app_version` before installing). Use **Import plugin folder** to copy a local v1 or v2 plugin folder including `plugin.toml`, Markdown templates, Lua scripts, CSS, and themes. Reimport a folder with the same ID to update it. The original folder stays untouched. Vault-local plugins inside `.twome/plugins/` stay paused until you trust the vault on this device.
- Standalone plugin page views open directly inside the mobile navigation stack with Back/Forward/Refresh. Template-backed interactive views run natively by touch: **Kanban** supports long-press drag-and-drop and tap-to-edit cards, **Whiteboard** supports touch drawing, panning, selection, and inline text editing, and **Mind Map** includes a floating bottom touch toolbar (**Add child**, **Add sibling**, **Edit**, **Delete**, **Fit**).
- Multilingual spellcheck downloads install Hunspell dictionaries directly as raw binary files (preserving non-UTF-8 encodings such as ISO-8859-1) under device storage.
- Open **Toggle sidebar** from the Command panel for project navigation. Use **Split view** inside a document to choose a second document. Wide screens show both panes. Tap a pane to edit it. On narrow screens, use the switch button to move between the two histories. Choose **Switch to single pane** to close the other document.

## Whiteboards, Kanban and moodboards

To find an existing file, search by title or vault path. The board links to the original document.

- On a **Whiteboard** template, tap the file-plus icon beside **Redo** to add a linked note in the middle of the view.
- In **Kanban**, select a column and tap **From file** to create a linked card. Tap the diagonal arrow on a card with one linked file to open it. On a Kanban template, **From file** appears at the bottom of each column.
- On a **moodboard**, tap **Add → From file** to place a document, another board or an existing vault image. Drag the selected item to reposition it.
- Choosing a wiki category on a built-in board imports its entries as a moodboard column or a Kanban checklist.

On a whiteboard or moodboard, move both fingers together to pan while pinching to zoom. Lift both fingers to finish. Tap **Fit** to bring the whole board back into view.

In Kanban, tap a column at the top and use **Add card** at the bottom. Tap a card to edit it, check off tasks directly on the board, or tap **Move** to pick another column. Use **List** to see all columns together.

On a moodboard, use **Add** to place a note, to-do list, photo, column, swatch or sub-board. Tap an item to select it, then drag to move it or pull the corner to resize it. Drag the background to pan and pinch to zoom. **Connect** draws an arrow between items. **Draw** lets you sketch. Tap **Select** to return to moving items.

Edits appear immediately while the app saves in the background. Wait for **Saving…** to clear before closing the app. If a save fails, use **Retry** or **Keep a private copy**. The private vault includes board files, cards and pending attachments. Previously saved attachments stay in the original vault.

## Find a file or run a command

Tap the magnifier or press **Ctrl+Space** to open the desktop **Command panel**. Type a title, file path or action name. Tap a result, or use the arrow keys and Return. Type **>** or tap the terminal icon to show commands only. For example, enter `>new outline` to create an outline or `>go to vault home` to return to the overview. The panel prioritizes formatting actions when you select text. Back or Escape dismisses it.

The available actions depend on the screen. The panel searches file names, titles and paths. It does not search the text inside each document.

## Work with linked documents

Open the folder that contains the whole vault so Stwdiu can find chapters, outlines and wiki entries in neighboring folders. Stwdiu recognizes the same Markdown markers and folder conventions as the desktop app.

- **Manuscripts** open as a continuous page with chapters, outline sections and planned drafts. Tap a passage to edit it in place. The other chapters stay on the page. Tap another chapter or use the arrows to switch. Stwdiu saves the current chapter before activating the next one. Back leaves editing mode at the same place in the manuscript.
- **Chapters** opens the chapter navigator. You can also tap the chapter number in the editor. Search by title or number, jump to a chapter or open a linked outline. Use the chapter menu to rename, move or relink a chapter. From the manuscript you can create or attach chapters, link an outline, import its chapters, apply its order or duplicate a manuscript with its drafts.
- Tap an unwritten chapter to start a draft. **Split chapter at caret** creates a second file and updates the linked outline. Undo and redo cover these changes. Backspace in an empty chapter removes the link from the manuscript and keeps the file.
- **Convert to links** replaces a recognized compiled manuscript with links to the original chapters. Stwdiu keeps the numbered snapshot files.
- **Outlines** show numbered sections, notes and linked drafts. Tap the chevron to fold a branch, a title to rename the section, a note to edit it or a linked draft to open it. Use the section menu to add a subsection, edit a note, move a branch among its siblings or remove it. Removal asks for confirmation and keeps linked files. **Add section** starts a new top-level section.
- **Source** opens the Markdown for an outline or manuscript. You can create a new draft for a section or attach an existing one. Renaming a section with a linked draft updates the primary draft’s title.
- **Wiki categories** have editable descriptions and default facts for new entries. Entry covers and inserted images are stored in the vault’s `Attachments` folder. Use the image button on the **Links** screen to insert an image.
- Tap an image to open its menu. Choose **Open image** for the full-screen viewer. You can also edit alt text, replace the image or remove it from the page. A wiki cover has **Change cover** and **Remove cover** instead. Removing an image from a page leaves the attachment in the vault.
- Tap a task checkbox directly in a chapter or wiki entry to update the Markdown without entering the editor.
- **Wiki entries** show aliases, tags, facts and formatted prose. Tap an alias, a fact value or **Tags** to edit it. Use **Add alias** for one alias at a time or **Add fact** for a name and value separated by a colon. Tap the arrow beside a linked fact to open the entry. **Edit** opens the body and keeps the entry's metadata.
- **Links** (the chain icon in the editor) lists linked documents, wiki mentions and incoming links. Back retraces the documents you opened. Stwdiu waits for pending saves before switching files.
- Type `[[` to see link suggestions. To create a link with the picker, place the cursor or select a label on one line. Tap the chain icon, then **Insert link**. Search by document title or path and tap a result, or press Return for the first match. Stwdiu inserts a wiki link for a wiki entry and a relative Markdown link for other documents.

## Reopening a vault

The first complete scan saves a private index on this device. Existing vaults build it on their first complete scan after the update. On later opens Stwdiu checks the folder permission, shows the saved overview and checks for changes in the background. New, changed or deleted files may take a moment to appear. Opening a document checks the current file before editing. Pending local drafts stay separate.

Stwdiu compares each document’s ID, modification time and size. If a provider omits this information, Stwdiu reads the contents in the background. A sync tool can preserve the timestamp and file size when replacing content. Use **Refresh vault from disk** to force a full read if the overview looks out of date. **Forget folder** also clears the private index.

If a standalone text reopens without an index, Stwdiu loads it when you request links, start a link draft or search. Large or cloud-backed vaults can take longer. **Stop loading** cancels a full scan after the current provider operation. The index is limited to 10,000 items, 64 MiB of Markdown and folders less than 32 levels deep. An incomplete scan can leave documents out of the overview and search. It does not replace a previously completed index. You can still browse folders directly.

## Shared vault history

Stwdiu uses the same per-device records in `.twome` as desktop. Opening or refreshing a linked vault reads other devices’ recent documents, cursor positions, activity, goals and covers, and syncs `.twome/spellcheck.toml`, `.twome/dictionary.txt` (union-merging words on conflict), `.twome/plugins.toml`, and `.twome/plugin-data/*.json`. Each device writes its own session record. A folder sync app must include hidden files for these records and wiki category defaults to travel with the vault. Library shelves, app preferences, vault plugin trust, and imported global plugins are local to the device.

## Conflicts and recovery

Stwdiu keeps a working copy and the last confirmed contents of each opened file in private storage. Before a save, it checks that the original still matches. If another writer changed the file or a save fails, choose **Retry** after restoring access or **Keep a private copy** to separate the phone's edits from the shared file. The copy appears under **On this device** in the library. Reopen the folder through the picker if its permission was revoked.

For a change involving multiple files, Stwdiu checks the originals and saves new drafts before linking them. If a write fails, it tries to restore the earlier files and reports conflicts. Android storage providers cannot guarantee that a group of writes will finish together. If the device shuts down during an operation, check the affected files before repeating it. Avoid editing the same file on two devices at once. A provider can report a local save before completing its own cloud sync.

Deleting a file or folder moves it into a unique directory inside `.twome/trash` with its original relative path. A provider that cannot move the item will report an error. To restore it, move it back using a file manager that shows hidden folders.

Clearing Stwdiu's data or uninstalling it removes private drafts, recovery copies and pending edits. With a debug build, you can copy the original private draft to your computer from the repository root.

```sh
adb exec-out run-as org.twdoor.twome cat files/Vault/Texts/Draft.md > Draft.md
```

## Build on Linux

Use Rust 1.100 or newer, a JDK (tested with 21), `patch` and the [Android command-line tools](https://developer.android.com/tools/sdkmanager). Set `JAVA_HOME` to your JDK and `ANDROID_HOME` to your SDK. The script defaults to `~/Android/Sdk`. Add the SDK's `cmdline-tools/latest/bin` and `platform-tools` directories to your PATH.

```sh
sdkmanager 'platform-tools' 'platforms;android-36' 'build-tools;36.0.0' 'ndk;29.0.14206865'
cargo install cargo-ndk --locked
rustup target add aarch64-linux-android
scripts/build-android.sh
adb install -r dist/Stwdiu-Android-arm64-v8a-debug.apk
```

The standard build produces only the ARM64 phone APK in `dist/`. The script compiles the Rust application and its dependencies in release mode and packages them in a debug-signed APK. It requires Android 8.0 (API 26) or newer. Keep the same debug signing key when updating an existing install.

### Optional emulator testing

The x86-64 build runs only when explicitly requested and stays under `target/android/`. The test device used here is an Android 16 AVD named `Twome_Test_API_36`. To create it on a new machine with hardware virtualization enabled, run the first two commands once. Start the emulator and wait for the home screen before installing.

```sh
sdkmanager 'emulator' 'system-images;android-36;default;x86_64'
avdmanager create avd -n Twome_Test_API_36 -k 'system-images;android-36;default;x86_64' -d pixel_5
"$ANDROID_HOME/emulator/emulator" -avd Twome_Test_API_36 -gpu host -no-snapshot &
adb -e wait-for-device
adb -e shell settings put secure show_ime_with_hard_keyboard 1
rustup target add x86_64-linux-android
scripts/build-android.sh x86_64
adb -e install -r target/android/Stwdiu-Android-x86_64-debug.apk
adb -e shell am start -n org.twdoor.twome/.TwomeActivity
```

## Implementation

Desktop and Android share one Rust workspace and one lockfile. The default member is the desktop app. Desktop builds and tests require no mobile source checkout, SDK or NDK.

### Where to change a workflow

- Both platforms render the [vault overview](../src/workspace/home.rs) and [Command panel](../src/workspace/commands.rs). Change collection ordering, file ranking, command labels and availability there.
- The [workspace](../src/workspace/mod.rs) handles form input, link insertion and outline edits, with shared form specs and platform capabilities in [platform.rs](../src/workspace/platform.rs). Both platforms use the same [wiki fields](../src/workspace/wiki.rs) and [document templates](../src/templates.rs). The [mobile view](../src/workspace/mobile/view.rs) presents fields full-screen and keeps the controls above the keyboard.
- Both platforms use the [Markdown renderer and input layer](../src/workspace/markdown_view.rs). The pane caches parsed text for the current page, including its chapters. [Touch selection](../src/workspace/mobile/selection.rs) handles finger drags and selection handles.
- [Mobile storage](../src/mobile_storage.rs) stages the active file and checks for external edits. The [Android provider bridge](app/src/main/java/org/twdoor/twome/VaultDocuments.java) uses document IDs from folder listings to scan a vault. On local storage it reuses those IDs to read the current file contents when opening a document. Saves resolve the path again and check the original contents. [Mobile navigation](../src/workspace/mobile.rs) waits for the provider to confirm a write before changing files.
- The [SQLite index](../src/mobile_storage/index.rs) lives at `files/linked/<id>/index.sqlite` in private app storage. It includes the text, parsed links, titles, word counts and wiki category data. Confirmed edits update individual rows. The index can be rebuilt from the linked folder. Recovery uses the separate working and original copies.
- Both platforms use the [manuscript page](../src/workspace/documents.rs), [chapter navigator](../src/workspace/chapter_navigator.rs) and [structured outline](../src/workspace/outline_view.rs). The [mobile overview](../src/workspace/mobile/overview.rs) adds the header and chapter navigation while editing. Both desktop and Android plan structural edits into a pure [`VaultPatch`](../src/vault/store.rs) and commit it through a `VaultStore` (`LocalFsStore` on local storage, or [`SafStore`](../src/mobile_storage/changes.rs) on Android's provider queue). [Session storage](../src/mobile_storage/session.rs) keeps the per-device records separate from document saves.

### Platform build

The build script verifies and unpacks [gpui-mobile](https://github.com/itsbalamurali/gpui-mobile) under `target/android`. The pinned revision includes the [first-tap keyboard fix](https://github.com/itsbalamurali/gpui-mobile/pull/111). The [Android platform manifest](gpui-mobile/Cargo.toml) selects the Android dependencies, clipboard and file picker and uses Stwdiu's GPUI version. When updating the upstream revision, check its Android dependencies and features against this manifest. Gradle packages its Android input host, clipboard, file picker and fallback emoji font. Stwdiu uses [Android's Storage Access Framework](https://developer.android.com/training/data-storage/shared/documents-files) with a persisted grant for each selected folder. It requests no broad storage permissions.

The build applies [an Android input patch](gpui-mobile-input.patch) to the unpacked source. When a canvas claims a pinch, the patch cancels the single-finger gesture so it cannot launch a fling on release. Outside an active composition, it sends single Backspace, Delete and Return events through Stwdiu's normal key handling. This keeps deletion within a selection and lets Return continue lists and quotes. Composing text and longer replacement ranges still go through gpui-mobile's input method handler.

## Check editing and persistence

1. Use a test folder with a long, nested Markdown file. Open it through the picker. Swipe over the middle of the text with the keyboard open and closed. Edit the file and check its contents from outside Stwdiu.
2. Press Home while editing, then reopen Stwdiu. Move the cursor and tap the checkmark. Run `adb shell am force-stop org.twdoor.twome` and launch Stwdiu again. Check the file, cursor and keyboard.
3. Change the test file outside Stwdiu while it is open. Type in Stwdiu and keep a private copy. Check both versions, then forget the folder and verify that the external file remains.
4. Open a manuscript with two chapters, an outline and a wiki link. Tap a passage midway through a chapter. Check that the manuscript stays on screen, edit the passage and immediately switch chapters. Restart the app and check that only the first chapter file changed. Tap the chapter number, search by number and open the result. Clear the search before testing reorder.
5. From **Chapters**, open the linked outline. Fold and expand a branch, edit a note and move a subsection. Check that its note, links and row ID moved with it and that the chapter files stayed intact. Open a linked chapter, then follow a wiki link, edit a fact and verify the Markdown outside Stwdiu.
6. Hold a word, drag a handle over a second word, apply bold and check the saved Markdown. Try cutting, pasting and undoing. Select a word again, use **Insert link** and verify that the word becomes the link label.
7. With the soft keyboard open, rotate the screen, continue a list and exit the empty item. Check that the caret stays visible. Select a word and press Backspace to check that both neighboring characters survive.
8. Use the magnifier to switch files immediately after typing. Verify the first file saved, then open the overview and check **Recent**. Return to the library and tap **Continue writing** to check the cursor and chapter.
9. In a disposable vault, split a chapter and check the manuscript, chapter and outline files. Undo and redo the split. Move a draft into another folder and confirm the links still open it. Delete the folder and verify that the entire folder appears under `.twome/trash`.
10. Open the same vault on another device after sync. Change the daily goal, refresh on the first device, and check the goal, cursor and cover. Open two files side by side on a tablet and switch while typing.
11. Add a wiki cover and a body image. Preview the cover, return with Back and remove it. Edit the image’s alt text, toggle a task in the entry and check that its tags, facts and attachments survived.
12. Return to the library, close Stwdiu and reopen a large vault. Add a document, edit a chapter and remove a test file outside Stwdiu. Reopen the vault and check that all three changes appear without manually refreshing.
13. Run `cargo test --locked --lib workspace::mobile` from the repository root for editing, storage, navigation and lifecycle tests.
