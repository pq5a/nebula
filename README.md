# Nebula

Nebula is a small Windows desktop wrapper that opens Discord in its own window
(WebView2 via [wry](https://github.com/tauri-apps/wry) and [tao](https://github.com/tauri-apps/tao)),
with [Vencord](https://github.com/Vendicated/Vencord) injected into the page.

## Install

1. Go to the Nebula website: [nebula-client.space](https://nebula-client.space)
   and click the download button, or open the [latest release](https://github.com/pq5a/nebula/releases/latest)
   directly.
2. Download `Nebula.exe` from the release and save it to a folder of your choice.
3. Run `Nebula.exe`. Discord opens in its own window.

All versions are listed on the [releases page](https://github.com/pq5a/nebula/releases).
Nebula runs on Windows only.

> **Warning: Windows Defender may flag the download.**
> Defender can remove `Nebula.exe` and report it as `Trojan:Script/Wacatac.B!ml`. We
> believe this is a false positive: the `.exe` inside is clean on VirusTotal, and the
> flag is a machine-learning guess. We plan to send the file to Microsoft for review.
>
> - **Do not turn off virus protection** to get Nebula to run. While it's off, your PC
>   is open to other threats that have nothing to do with Nebula, and turning it back
>   on doesn't undo any damage done in the meantime.
> - Before running anything, check the file's SHA-256 hash against the one in
>   [Verify the download](#verify-the-download) below.
> - Only download Nebula from the [official release page](https://github.com/pq5a/nebula/releases).
> - This warning will be removed once Microsoft clears the flag.

### Verify the download

Each release asset has a SHA-256 digest on its release page. To check your copy,
run this in PowerShell from the folder with the download:

```powershell
Get-FileHash .\Nebula.exe -Algorithm SHA256
```

The hash must match the one listed for that release.

## Behaviour

- Discord (`discord.com`, `discordapp.com` and subdomains) stays inside the Nebula window.
- Other web links open in your default browser.
- Vencord is injected only on Discord pages. To start Nebula without it, create
  `%APPDATA%\Nebula\user-data.txt` with the line `no-vencord=yes`.
- Discord itself is the live web app at `discord.com/app`, so it is always current.
- Vencord updates itself. On each launch Nebula checks Vencord's `devbuild` GitHub
  release. A new build is downloaded in the background, each file is checked against
  the SHA-256 digest GitHub publishes for it, and it is stored in
  `%APPDATA%\Nebula\vencord`. It takes effect on the next launch. If there is no
  verified download, the copy compiled into the executable is used, so Nebula still
  starts offline.
- Nebula keeps its own copy of what Vencord saved: plugins and their settings, QuickCSS,
  themes and most plugin data. It is in `%APPDATA%\Nebula\vencord-data.json` (the second
  client's is in the `right-pane` folder) and is not encrypted, just like the browser
  profile it comes from. If the browser loses that data in an update, a restart or a
  sign-out, Nebula puts it back before Vencord starts.
- Nebula checks GitHub for a newer release each time it starts, after the window
  has loaded. If one exists, a prompt appears. Choosing **Update now** downloads
  `Nebula.exe` from that release, checks it against the SHA-256 digest GitHub
  publishes for it, replaces the running copy and restarts Nebula. **Later** keeps the
  current version. Debug builds never check.
- Press **F12** in Discord to split the window in half, like a tiling window manager.
  The window becomes two Discord clients side by side, each with its own title bar,
  settings and account list. The right client has its own profile folder
  (`%APPDATA%\Nebula\right-pane`), so it starts signed out and can be logged in to a
  second account. The **X** next to the right client's account button
  closes it again, and F12 can then reopen it. The split is not saved, so the next launch starts with one client.
- Right dock (off by default): turn on **Right dock** in the settings menu to show a
  panel along the right edge of the window. It has four glass-style cards that lean
  toward the pointer: the time and date, the current temperature and conditions,
  the signed-in Discord user (with a button that copies the user ID), and a user lookup. Each
  can be switched off under **Widgets**; with all of them off the dock is an empty panel. The Discord panes share the rest of the
  window. Cards can be dragged into any order, which is
  remembered. Weather comes from [Open-Meteo](https://open-meteo.com), refreshed every 30
  minutes and only while the dock is open. Unless you pick a city under **Locations**, the
  approximate location comes from [ipapi.co](https://ipapi.co), looked up from your IP address. The user lookup takes a
  user ID and asks Discord, through the signed-in client, for that account's name, username and
  picture. The join date is read from the ID itself. **Download picture** saves the picture from
  Discord's CDN to a file you choose. Nebula does not read or send anything else for the dock. The dock's animations rest while Nebula is in the background. The choice
  is saved to `%APPDATA%\Nebula\user-data.txt`.
- **Background picture** (Appearance tab of the settings): shows a picture behind Discord and the
  dock instead of a solid colour, with an adjustable blur. Pictures are shrunk to at most 2560
  pixels a side, and animated ones stay still. It is saved to
  `%APPDATA%\Nebula\background-image.txt` and is not part of exports.
- **Memory:** the dock shares Discord's browser process instead of running its own. After 20
  seconds in the background, Nebula asks WebView2 to give back memory it can load again. Pages
  keep running, so calls and notifications are not affected.
- **Liquid glass** (Appearance tab of the settings, off by default): frosted,
  see-through panels in the current theme's colours. The title bar, settings and
  accounts menus and the right dock get a blurred body, a light top edge and larger
  corners. Discord's main surfaces become slightly translucent over a slowly moving
  colour layer. Turning it off restores the solid look. The choice is saved to
  `%APPDATA%\Nebula\user-data.txt`.
- The theme also reaches the right dock, signed in or not: the page sends the theme's
  colours and the glass choice to Nebula on every change, and the dock follows them. Its
  background is the same colour as Discord's chat area.
- Button hover/press transitions are disabled in the injected stylesheet.
- The window has no native title bar. Nebula draws its own (`src/chrome.js`), 32px
  tall to match Windows 11's caption buttons, with minimize, maximize and close
  buttons. Close turns red on hover. While the window is maximized, the maximize
  button shows a restore icon. Double-clicking the bar toggles maximize.
- A settings icon at the top-left of the title bar opens the settings window over a blurred
  Discord. Its tabs are Themes, Appearance, Widgets, Performance, and Data & setup, and the
  signed-in Discord user is shown in its corner. Escape or a click outside closes it. It has:
  - **Theme:** eight built-in themes: Nebula, Midnight, Ember, Aurora, Rose, Forest,
    Solar and Graphite. A theme recolors the whole Discord client: backgrounds, text,
    and the brand accent. Discord's darkest surface becomes the theme's background, its main
    surface the panel colour and its brand colour the accent, with the shades between placed
    in proportion. Light text is lifted to at least 4.5:1 contrast against the surfaces. Red, green and yellow are
    unchanged.
  - **Make your own:** pick a background and an accent colour. The settings
    window follows as you pick, and the whole client once the picker rests. **Save theme** keeps the pair as a custom theme,
    which then appears in the theme list. The background is kept dark (lighter picks
    are darkened to a dark shade of the same hue), and the accent's lightness is kept
    within a range that reads on dark surfaces. Closing the settings without saving goes back to the saved
    theme.
  - **Cursor:** System (Windows' own pointer, the default), or one of four custom
    pointers: Cross, Dot, Ring or Corners. The custom pointers are white with
    `mix-blend-mode: difference`, so each one shows the inverse of the colour beneath
    it. The choice is saved to `%APPDATA%\Nebula\user-data.txt`.
  - **Power:** "Slow to 10 FPS when tabbed out", on by default. While the Nebula
    window is not the one in front, script and CSS animations run 10 times a second instead
    of at the display rate, which cuts background CPU and GPU use. Videos and calls are not
    slowed. Turn it off to keep
    full frame rate in the background. The choice is saved to
    `%APPDATA%\Nebula\user-data.txt`.
  - **Locations:** where the dock's weather and time come from. Search for a city, or keep
    "Automatic" weather and this PC's clock. Searches go to Open-Meteo's geocoding service.
  - **Setup:** "Restart set up" runs the first-run screens again, with your current
    choices already filled in.
  - **Data:** "Export data" saves your settings, card order, locations and saved accounts to
    one JSON file, and "Import data" applies such a file straight away. Accounts are encrypted
    with a password you choose (AES-256-GCM), or left out if you give none. Importing replaces
    settings and adds accounts to the ones you have. Discord logins are not included.
    "Wipe all data" shows a PowerShell command that removes Nebula and what it
    saved. A folder is only deleted as a whole if it is named `Nebula` and holds nothing but
    Nebula's own files; anywhere else, just those files are removed.
- An account button (person icon) sits in the top-right title bar. It opens a
  dropdown of saved accounts. To add one, enter a name, email and password and press
  Save. To switch, click the account: Nebula signs out the current session and opens
  Discord's login page with that email and password filled in, then submits the form.
  Signing out clears that client's browser data. What Vencord saved is put back.
  Discord performs the login itself, so any captcha or 2FA prompt still appears
  and must be completed by hand.
- Saved accounts are kept in `%APPDATA%\Nebula\accounts.dat`, encrypted with Windows
  DPAPI so only your Windows user can read them. The account list never includes
  passwords. When you switch, that account's email and password go only to Discord's own
  login page, where Vencord and its plugins also run. Anyone with access to your Windows
  account can decrypt them, so only save accounts you control.
- The chosen theme and the custom theme's two colors are saved in
  `%APPDATA%\Nebula\user-data.txt`, one `key=value` line each (with the other settings:
  cursor, dock, glass, low-power mode and setup progress). Older versions kept these in
  separate files; they are moved into `user-data.txt` the first time this version starts.
  The webview has no localStorage, so the values are read at startup and injected before the page loads, then sent again each time a Discord page reports ready (so changes made in this session also reach split panes and page reloads).
  The window and webview use the theme's background color until Discord paints, so
  startup never shows a white screen.
- The client recolors only when Discord's theme class actually changes or a new
  stylesheet appears, so idle Discord pages do no recoloring work.

## Building

Requires a Rust toolchain for `x86_64-pc-windows-msvc`.

```sh
cargo build --release
cargo test
```

`vendor/` holds a copy of the Vencord "devbuild" release, compiled into the executable
as the offline fallback. Its license notice is `vendor/vencord.browser.js.LEGAL.txt`.
The build does not download anything.

## Layout

- `src/main.rs` — entry point.
- `src/app.rs` — the window, its panes and the event loop.
- `src/pane.rs` — webview setup, injected scripts and pane layout.
- `src/message.rs`, `src/links.rs` — page messages, navigation rules, default-browser handoff.
- `src/prefs.rs`, `src/userdata.rs`, `src/themes.rs` — saved settings, themes and colours.
- `src/accounts.rs` — saved accounts, DPAPI encryption, and account requests from the page.
- `src/vencord.rs` — Vencord download, digest verification, cache, and page script.
- `src/vencord_data.rs`, `src/vencord_data.js` — the copy of Vencord's settings, themes and data.
- `src/places.rs` — city search, and the places chosen for weather and time.
- `src/backup.rs`, `src/dialogs.rs` — export and import, and the Windows file dialogs.
- `src/background.rs` — the background picture and its blur.
- `src/lookup.rs` — checks user lookups and downloads profile pictures.
- `src/foreground.rs` — notices when Nebula is tabbed out.
- `src/updater.rs` — release check, verified download and replacement.
- `src/setup.rs`, `src/setup.html` — first-run setup, installs and shortcuts.
- `src/wipe.rs` — the command that removes Nebula and its data.
- `src/chrome.js`, `src/chrome.css` — title bar, menus, cursor, theming and background throttle (injected).
- `src/dock.rs`, `src/dock.html`, `src/weather.rs` — right dock and its weather lookup.
- `src/flavor.rs` — what differs between builds.
- `build.rs` — embeds the Windows icon.
- `vendor/` — third-party Vencord files (fallback copy).
- `assets/icon.ico`, `Logo.png` — application icon and logo.

## License

Nebula is licensed under the GNU General Public License v3.0 (see `LICENSE`). The vendored Vencord and third-party files keep their own licenses, listed in `vendor/vencord.browser.js.LEGAL.txt`.
