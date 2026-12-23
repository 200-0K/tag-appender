# Tag Appender

Tag any file quickly, in folders of any size. Tags are saved in a small text file next to each file, so other programs can read them and nothing is locked into this app.

<p align="center"><img src="docs/demo.gif" width="850" alt="Tagging a few photos one by one, then several at once in the grid"></p>

## What it does

- **Stays quick**, with a million files in the folder and with files of any size. Large photos, GIFs, videos and documents show something at once. Click a picture to see every pixel.
- **Shows almost everything**: photos including camera raw, videos and sound of nearly any format, PDF, Photoshop, and other project files through the picture saved inside them. Files it cannot show can still be tagged, and open in their own app with one key.
- **Tags one file or many** with the same clicks. For many files it shows which tags they share.
- **Keeps files safe**: it never overwrites a file without asking, and every change can be undone, also after a restart.
- **Moves tagged files** to another folder if you want.
- **Stays private**: it works on your computer only. The one thing it goes online for is to look for a new version.

## Install

Get the newest version from the [releases](../../releases/latest).

- **Windows**: run the `.exe`. Windows may warn that it does not know the publisher. Choose "More info", then "Run anyway".
- **Linux**: use the `.AppImage` or the `.deb`. Which videos play depends on the installed GStreamer plugins.
- **macOS**: open the `.dmg`. macOS blocks the first start. Allow it in System Settings under "Privacy & Security".

Coming from version 2: install version 3 by hand once. It brings over your workspaces and tag lists when it first starts, and leaves the old files as they are. You can then uninstall version 2.

## Tagging

Click a tag to select only that one. **Ctrl+click** adds or removes one tag and leaves the others. **Tag** (or Enter) saves the tags and goes to the next file. The tags you selected stay selected for it.

| Mark | Meaning |
| --- | --- |
| Green | The file has this tag |
| Blue | Will be added |
| Red, crossed out | Will be removed |
| Yellow | The file has this tag, but it is not in your list |
| Green outline, "3 of 9" | Only some of the selected files have it, and that stays so |

**Lock** a tag to keep it selected for every file.

**Many files**: open the grid (G) and select files with Ctrl, Shift or Ctrl+A. A plain click on a tag replaces the tags of all selected files, and Ctrl+click changes only that tag.

<p align="center"><img src="docs/grid.webp" width="850" alt="Several photos selected in the grid"></p>

**Tag lists**: type or paste tags into the field above the list, separated by commas or line breaks. The pencil opens the list for editing, where Shift and Ctrl select several tags to move, lock or delete. `+ Group` there adds a group, and the `⋯` next to its name renames or deletes it. Drag tags into groups, and tags and groups to sort them. Right-click a tag to rename or remove it in every file of the folder.

All shortcuts are listed in Settings.

## Good to know

- **Tag files**: `photo.jpg` has its tags in `photo.txt`, separated by commas.
- **Files that share a name**, such as `cat.jpg` and `cat.mp4`, would share `cat.txt`. The app asks before it tags one of them, and can give each its own name.
- **Your own text files are safe.** If `photo.txt` holds something other than tags, it is never changed.
- **Moving**: a file takes only its own tag file along. If the name is taken, you can keep both, replace the old file (it goes to the Recycle Bin) or not move it.
- **History**: the app remembers which files you viewed, where moved files came from and the last 200 changes, so that you can go on, undo or move a file back after a restart. Clear it with Ctrl+Shift+Del or in Settings, for the last hour up to all time. Your files and tags stay as they are.
- **Portable use**: start the app with `--current` to keep its data in the folder you start it from, or with `--data=folder` to choose one.

### Auto tagging

The app can run a tagging program of your own. Set it with Ctrl+click on **Auto tag**, for example:

```
python "D:\My tools\tagger.py" --threshold 0.4
```

The path of the file is added as the last argument, and the program writes the `.txt` itself. To run several commands, put them into a `.bat` or `.ps1` file.

## Development

You need [Node.js](https://nodejs.org) 22 or newer, [Rust](https://rustup.rs), and what [Tauri needs](https://tauri.app/start/prerequisites/) on your system.

```
npm install
npm run mpv      # Windows only: gets the video player
npm run dev      # starts the app and reloads it on changes
npm run build    # makes the installer
```

| Folder | What is in it |
| --- | --- |
| `core` | Everything about files, tags, undo and previews. Has no interface and can be tested alone |
| `src-tauri` | The app around it: windows, commands, the video player, updates |
| `src` | The interface, written with Svelte |
| `e2e` | Tests that use the real app like a person would |

Tests: `cargo test --workspace`, `npm test`, and `npm run test:app` after `npx tauri build --debug --no-bundle`. The last one needs `tauri-driver` (`cargo install tauri-driver`), and on Windows also `$env:NATIVE_DRIVER = ./scripts/edge-driver.ps1` in PowerShell.

To support another file type, add it to the table in `core/src/formats.rs`. If it needs a converter of its own, add that in `core/src/preview`.

### Releases

1. Change the version in `src-tauri/Cargo.toml`, and commit.
2. Push a tag with the same version, such as `v3.0.1`.
3. The installers appear in a draft release after some minutes. Publish it when you are happy with it.

Updates are signed, so that nobody else can send one. This needs a key, once:

1. Run `npx tauri signer generate -w tag-appender.key` and choose a password.
2. In the repository settings, under *Secrets and variables, Actions*, add the secrets `TAURI_SIGNING_PRIVATE_KEY` (the content of `tag-appender.key`) and `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`, and the variable `UPDATER_PUBLIC_KEY` (the content of `tag-appender.key.pub`).
3. Keep the key and the password somewhere safe, outside the repository. Without them, installed copies cannot be updated any more.

## License

[GPL-3.0](LICENSE). The Windows version comes with [mpv](https://mpv.io), which plays video and sound. Icons are from [Tabler](https://tabler.io/icons).
