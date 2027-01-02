# Nebula

Nebula is a small Windows desktop wrapper that opens Discord in its own window
(WebView2 via [wry](https://github.com/tauri-apps/wry) and [tao](https://github.com/tauri-apps/tao)),
with [Vencord](https://github.com/Vendicated/Vencord) injected into the page.

## Install

1. Go to the Nebula website: [nebula-client.space](https://nebula-client.space)
   and click the download button, or open the [latest release](https://github.com/pq5a/nebula/releases/latest)
   directly.
2. Download `Nebula.exe` from the release and save it to a folder of your choice.
3. Run `Nebula.exe`. The first run opens setup, which goes through themes, looks, fonts, widgets, the window,
   speed and mods, and shows the shortcuts. **Skip to install** leaves the rest as it is. Setup copies `Nebula.exe` to a folder you choose,
   can add desktop and Start menu shortcuts, and then opens the installed copy. Discord opens in
   its own window.

The newest version is always on the [releases page](https://github.com/pq5a/nebula/releases).
Nebula runs on Windows only.

> **Warning: Windows Defender may flag the download.**
> Defender can remove `Nebula.exe` and report it as `Trojan:Script/Wacatac.B!ml`. We
> believe this is a false positive, as the flag is a machine-learning guess. For a second
> opinion, upload the file to [VirusTotal](https://www.virustotal.com/). We plan to send the file to Microsoft for review.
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

## User guide

### Discord, Vencord and updates

- Discord (`discord.com`, `discordapp.com` and subdomains) stays inside the Nebula window.
- Other web links open in your default browser.
- Vencord is injected only on Discord pages. To start Nebula without it, close Nebula
  and add the line `no-vencord=yes` to `%APPDATA%\Nebula\user-data.txt`. Keep the other lines, which
  are your settings.
- Discord itself is the live web app at `discord.com/app`, so it is always current.
- Vencord updates itself. On each launch Nebula checks Vencord's `devbuild` GitHub
  release. A new build is downloaded in the background, each file is checked against
  the SHA-256 digest GitHub publishes for it, and it is stored in
  `%APPDATA%\Nebula\vencord`. It takes effect on the next launch. If there is no
  verified download that Nebula can use, the copy compiled into the executable is used, so Nebula still
  starts offline.
- Nebula keeps its own copy of what Vencord saved: plugins and their settings, QuickCSS,
  themes and most plugin data. It is in `%APPDATA%\Nebula\vencord-data.json` (the second
  client's is in the `right-pane` folder) and is not encrypted, just like the browser
  profile it comes from. If the browser loses that data in an update, a restart or a
  sign-out, Nebula puts it back before Vencord starts. Changed settings are copied within a second, and
  QuickCSS, themes and plugin data within a few seconds. The copy has room for about 4 million
  characters of themes, and as much again of QuickCSS and plugin data. The largest entries are left out
  beyond that, as are a few kinds of plugin data that cannot be saved as text. The page's console
  names them. A copy the disk refuses is tried again, and
  windows that are open side by side keep each other's changes. An older copy
  (`vencord-data.backup.json`) is kept in case the newest cannot be read. Both are only deleted
  with Nebula itself, by the command **Wipe all data** gives you.
- Nebula checks GitHub for a newer release each time it starts. If one exists, the prompt
  appears once Discord has loaded, with that release's notes. Choosing **Update now**
  downloads `Nebula.exe` from that release, checks it against the SHA-256 digest GitHub
  publishes for it, replaces the running copy and restarts Nebula. **Later** keeps the
  current version. Debug builds never check.

### Two clients and the dock

- Press **F12** in Discord to split the window in half, like a tiling window manager.
  The window becomes two Discord clients side by side, each with its own title bar,
  settings and account list. The right client has its own profile folder
  (`%APPDATA%\Nebula\right-pane`), so it starts signed out and can be logged in to a
  second account. The **X** next to the right client's account button
  closes it again, and F12 can then reopen it. The split is not saved, so the next launch starts with one client.
- Dock (off by default): turn on **Show the dock** under **Widgets** in the settings menu to
  show a panel along the edge of the window. **Side** puts it on the left or the right, which is the default. It has six glass-style cards that lean
  toward the pointer: the time and date, the current temperature and conditions,
  the signed-in Discord user (with a button that copies the user ID), a user lookup, and two
  cards that are off until you switch them on, **Notes** and **Timer**. Each card can be switched
  on or off under **Widgets**; with all of them off the dock is an empty panel. The cards shrink with the window, so all six fit without scrolling. The Discord panes share the rest of the
  window. Cards can be dragged into any order, which is
  remembered. Weather comes from [Open-Meteo](https://open-meteo.com), refreshed every 30
  minutes and only while its card can be seen. The card keeps the location hidden each time the dock opens, until you click it. Unless you pick a city under **Locations**, the
  approximate location comes from [ipapi.co](https://ipapi.co), looked up from your IP address. The user lookup takes a
  user ID and asks Discord, through the signed-in client, for that account's name, username and
  picture. The join date is read from the ID itself. **Download picture** saves the picture from
  Discord's CDN to a file you choose. Nebula does not read or send anything else for the dock. The dock's animations rest while Nebula is in the background. The choice
  is saved to `%APPDATA%\Nebula\user-data.txt`.
- **Notes** is a text box that saves as you type, up to 4,000 characters. What two
  windows write at the same time is joined, so neither is lost. **Timer** counts
  down from a preset or a custom time of up to 24 hours. Both are saved in
  `%APPDATA%\Nebula\user-data.txt`, as plain text, and both are included in exports.
- The dock's time uses 12-hour or 24-hour format, and its temperature is in °C or °F. Both are
  set under **Widgets**, in **Locations**. **Auto**, the default clock setting, follows the regional
  format set in Windows.

### Look and speed

- **Background picture** (Appearance tab of the settings): shows a picture behind Discord and the
  dock instead of a solid colour, with an adjustable blur. Pictures are shrunk to at most 2560
  pixels a side, and animated ones stay still. It is saved to
  `%APPDATA%\Nebula\background-image.txt` and is not part of exports. **Picture behind sidebars**
  (off by default) also shows it behind the server list, channel and message lists, your user
  panel and profile panels, with one even tint across the whole window.
- **Memory:** the dock shares Discord's browser process instead of running its own. After 20
  seconds in the background, or 5 when minimized or closed to the tray, Nebula asks WebView2 to give
  back memory it can load again. It also does so in front: three
  times in the first minute, whenever Nebula goes over about 420 MB for each open window while you use it, and otherwise
  about every 5 minutes. During a call or stream it does so at most every 5 seconds while you leave
  Nebula alone. Pages keep running, so calls, streams and notifications are not affected.
- **Streams:** once a stream or camera has shown that your upload is fast enough, later ones start at
  a higher bitrate, so viewers get a sharp picture sooner. Discord's own bitrate limit is not raised.
  The measured upload speed is kept in the browser profile and is not sent anywhere.
- **Liquid glass** (Appearance tab of the settings, off by default): frosted,
  see-through panels in the current theme's colours. The title bar, settings and
  accounts menus and the dock get a blurred body, a light top edge and larger
  corners. The server list, the channel or message list, your user panel, the message bar and the member list become rounded
  panels with a gap around each. Profile panels and Discord's menus and submenus turn to glass too. Discord's main surfaces become slightly translucent over a slowly moving
  colour layer. Turning it off restores the solid look. Four sliders under the switch set its blur,
  opacity, colour and shine, and **Reset glass** puts them back. An example button under them follows as you drag.
  Every glass surface, the dock too, changes once you let go. The settings and update windows always keep some blur and tint, so they stay readable. The choices are
  saved to `%APPDATA%\Nebula\user-data.txt`.
- The theme also reaches the dock, signed in or not: the page sends the theme's
  colours and the glass choice to Nebula on every change, and the dock follows them. Its
  background is the same colour as Discord's chat area.

### Window and lock

- The window has no native title bar. Nebula draws its own (`src/chrome.js`), 32px
  tall to match Windows 11's caption buttons, with minimize, maximize and close
  buttons, drawn as rounded buttons that turn to glass with liquid glass on. Close turns red on hover. While the window is maximized, the maximize
  button shows a restore icon. Double-clicking the bar toggles maximize.
- **Window memory:** Nebula opens at the place, size and maximized state it had when it was last closed.
- **App lock:** the lock in the title bar, or **Alt+Shift+L**, hides Discord behind a lock screen with your theme and
  background picture. The first time, it lets you choose a PIN of 4 to 64 characters of any kind. Nebula then asks for it
  each time it is opened, also from beside the clock, but not after minimizing, and not for a second window while the first is
  unlocked. Locking or unlocking one window does the same to all. Until then messages, accounts and settings are out of
  reach, the dock is blurred, and windows Discord popped out, such as a call, are hidden until you unlock. Calls keep running, and notifications only say that there is one. After five wrong PINs in a row, each further try has to wait, from 30 seconds up to
  5 minutes. Change the PIN or turn it off on the Window tab of the settings. Nebula cannot reset
  a forgotten PIN. To start over, quit Nebula and delete the whole `%APPDATA%\Nebula` folder, which removes the PIN together with your
  Discord login, saved accounts and settings. The PIN is saved as a salted PBKDF2 hash and is never exported. The lock keeps out people
  at your keyboard; it does not encrypt Nebula's files.
- **Several windows:** starting Nebula again opens another window. So do **Alt+Shift+N**, the button on the
  Window tab of the settings, and **New window** on the icon beside the clock. If Nebula is hidden beside the clock,
  starting it again brings it back instead. All windows share one Discord login, and settings changed in one
  reach the others. Each window is a separate program. Updating, switching accounts, restarting set up or wiping data in one
  window closes the others, and **Quit** beside the clock closes them all. Only the first window remembers its place,
  and only the last one left hides beside the clock if the first is gone.
- **Full screen:** **F11** fills the screen with the whole window. A video that Discord puts full
  screen fills the window too.
- **Offline page:** if Discord can't be reached, Nebula shows a page that says so, and keeps
  trying until Discord answers. Of the keyboard shortcuts, only **F11** works there.

### Settings

- A settings icon at the top-left of the title bar opens the settings window over a blurred
  Discord. Its tabs are Themes, Appearance, Widgets, Window, Performance, Shortcuts, Data & setup, and Info,
  and the signed-in Discord user is shown in its corner. Click it for a card about the
  account: ID, join date, Nitro, two-factor login, servers, friends, and the email and phone number, which stay
  covered until you press Show. Nebula reads these from Discord's page and does not save or send them. Escape or a click outside closes it.
  A search box at the top finds a setting on any tab. It has:
  - **Theme:** twelve built-in themes: Nebula, Midnight, Ember, Aurora, Rose, Forest,
    Solar, Graphite, Eclipse, Crimson, Orchid and Mocha. A theme recolors the whole Discord client: backgrounds, text,
    and the brand accent. Discord's darkest surface becomes the theme's background, its main
    surface the panel colour and its brand colour the accent, with the shades between placed
    in proportion. Light text is lifted to at least 4.5:1 contrast against the surfaces. Red, green and yellow are
    unchanged.
  - **Make your own:** pick a background and an accent colour in Nebula's own colour picker. The settings
    window follows as you pick, and the whole client once the picker rests. **Save theme** keeps the pair as a custom theme,
    which then appears in the theme list. The background is kept dark (lighter picks
    are darkened to a dark shade of the same hue), and the accent's lightness is kept
    within a range that reads on dark surfaces. Closing the settings without saving goes back to the saved
    theme.
  - **Theme codes:** **Copy theme code** gives a code such as `NB1-0d0a1f-a78bfa`, which holds a
    theme's background and accent colours. Paste a code into the box and press **Preview code**
    to try it. **Match my picture** takes both colours from your background picture.
  - **Cursor:** System (Windows' own pointer, the default), or one of four custom
    pointers: Cross, Dot, Ring or Corners. The custom pointers are white with
    a dark outline. **Use your own picture** makes a pointer from a picture or a `.cur` file: the empty space around it is cut off,
    it is shrunk to at most 32 pixels, and **Clicks with** sets whether its top left corner or its centre clicks. Animated ones stay still.
    Windows draws them all, so they move exactly with the mouse. The choice is saved to `%APPDATA%\Nebula\user-data.txt`.
  - **Font** (Appearance tab): the font for all text in Discord, in Nebula's own bars and menus there, and in the dock's widgets.
    Default keeps the usual fonts. The others are Sans, Serif, Mono, Classic, Humanist, Wide, Narrow, Comic and Handwritten, which all come
    with Windows, so nothing is downloaded. The list under them has every other font installed on this PC. If a chosen font is
    missing, as after an import on another PC, Discord's own is shown. Code blocks stay monospaced. To fill the list, Nebula hands the
    names of your fonts to Discord's page when the settings are opened.
  - **Discord home button:** the Discord logo, or one of ten colours (blue, red, green, purple,
    orange, pink, teal, yellow, white or black) for the home button in the server list. **Nebula logo**
    (off by default) shows Nebula's moon there instead, in the colour you picked. **Choose picture** puts your own
    picture on the button, cut to a square. **Remove** goes back to the logo.
  - **Window:** zoom from 50% to 200% (also **Ctrl+=**, **Ctrl+-** and **Ctrl+0**), **Always on top**,
    **Close to tray** (the close button hides Nebula beside the clock instead of quitting),
    **Start with Windows** (adds Nebula to your sign-in apps through the registry's `Run` key),
    and **Unread badge** (the count of unread mentions on the taskbar button, shown as `9+` above nine).
  - **Full performance** (Performance tab, off by default): makes Discord and Nebula as light as
    possible. It leaves out themes, the background picture, liquid glass, custom fonts and cursors, the home button
    colour, the dock and animations, and tells Discord that you prefer reduced motion. Nothing saved is
    changed, so turning it off brings everything back. Vencord's own themes and plugins stay on.
  - **Power** (Performance tab): "Slow to 10 FPS when tabbed out", on by default. While the Nebula
    window is not the one in front, script and CSS animations run 10 times a second instead
    of at the display rate, which cuts background CPU and GPU use. Videos and calls are not
    slowed. Turn it off to keep
    full frame rate in the background. The choice is saved to
    `%APPDATA%\Nebula\user-data.txt`.
  - **Locations:** where the dock's weather and time come from. Search for a city, or keep
    "Automatic" weather, which uses your IP address as above, and this PC's clock. Searches go to Open-Meteo's geocoding service.
  - **Info:** the version and updates, a button that copies the invite to Nebula's Discord server, and a
    link to this repository. "Check for updates" looks for a newer release and shows its notes. Nebula also looks by itself when it starts
    and once a day. A download shows its progress. The version before it is kept until the new one has loaded
    Discord once. If the new one closes with an error before that, the old one is put back and Nebula tells you.
  - **Setup:** "Restart set up" runs the first-run screens again, with your current
    choices already filled in.
  - **Data:** "Export data" saves your settings, card order, locations, notes, timer and saved accounts to
    one JSON file. The settings are plain text, while accounts are encrypted, and "Import data" applies such a file straight away. Accounts are encrypted
    with a password you choose, of 8 characters or more (AES-256-GCM), or left out if you press
    **Leave accounts out**. Importing replaces settings and adds accounts to the ones you have. An
    account with an email you already saved stays as it is. Discord logins, the background picture and what
    Vencord saved (plugins, their settings, QuickCSS and themes) are not included. Vencord's own settings can
    export its plugins, settings and QuickCSS.
    "Wipe all data" asks first, then shows a PowerShell command that removes what Nebula saved, see below.

### Friends and accounts

- A message button (speech bubble) beside the account button sends one message to several friends.
  Write the message, tick the friends and press Send. Only people on your friends list are offered,
  and each is checked again just before sending. Messages go out one at a time, two seconds apart, through
  Discord's own code, so you can close the panel and keep using Discord. **Stop** ends it early. If Discord
  holds messages back, Nebula stops too.
- An account button (person icon) sits in the top-right title bar. It opens a
  dropdown of saved accounts. To add one, press **Add account** and enter a name, email and password.
  To switch, click the account and confirm: Nebula signs out the current session and opens
  Discord's login page with that email and password filled in, then submits the form.
  Signing out clears that client's browser data. What Vencord saved is put back.
  Discord performs the login itself, so any captcha or 2FA prompt still appears
  and must be completed by hand.
- Saved accounts are kept in `%APPDATA%\Nebula\accounts.dat`, encrypted with Windows
  DPAPI so only your Windows user can read them. The account list in Discord's
  page never includes passwords or whole email addresses. Passwords are typed, and adding, removing or switching accounts,
  exporting them, wiping data and restarting set up are confirmed, in a page of Nebula's own that Discord and plugins
  cannot reach. When you switch, that account's email and password go only to Discord's own
  login page, where Vencord and its plugins also run. Anyone with access to your Windows
  account can decrypt them, so only save accounts you control.

### Keyboard shortcuts

| Keys | Action |
| --- | --- |
| F12 | Split the window into two clients |
| Alt+Shift+N | Open another window |
| F11 | Full screen |
| Ctrl+= and Ctrl+- | Zoom in and out |
| Ctrl+0 | Reset zoom |
| Alt+Shift+S | Open or close settings |
| Alt+Shift+D | Show or hide the dock |
| Alt+Shift+T | Always on top |
| Alt+Shift+L | Lock Nebula |

### Wipe all data

"Wipe all data" in the settings shows a PowerShell command. Run it in an administrator
PowerShell after closing Nebula. Before that, Nebula asks whether you are sure. It deletes what Nebula saved, including saved accounts,
Discord logins and settings in `%APPDATA%\Nebula`. It also removes Nebula's shortcuts and taskbar pins and
every copy of `Nebula.exe` it can find. `%APPDATA%\Nebula` is deleted with everything in it, also files
you put there yourself. Files anywhere else are never deleted: a folder is removed only
if it is named `Nebula` and is empty once Nebula's own files are gone. Nothing can be undone.

## Privacy

- Everything Nebula saves is in `%APPDATA%\Nebula`. Saved accounts are encrypted for your Windows
  user. Settings, dock notes and the copy of Vencord's data are plain text.
- Nebula contacts GitHub for updates of itself and Vencord, and Discord. With the dock open it also
  asks Open-Meteo for the weather, and ipapi.co for your approximate location unless you picked a
  city. City searches go to Open-Meteo.
- What is exported, and what an export leaves out, is under **Data** in [Settings](#settings).
- [Known limits](SECURITY.md#known-limits) says what Nebula does not protect against.

## Internals

- Button hover/press transitions are disabled in the injected stylesheet.
- The chosen theme and the custom theme's two colors are saved in
  `%APPDATA%\Nebula\user-data.txt`, one `key=value` line each (with the other settings:
  cursor, dock, glass, low-power mode and setup progress). Older versions kept these in
  separate files; they are moved into `user-data.txt` the first time this version starts.
  Nebula reads the values at startup and injects them before the page loads, and sends them again each time a Discord page reports ready (so changes made in this session also reach split panes and page reloads).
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
Cargo downloads the crates in `Cargo.lock` on the first build. Nebula's own build script downloads nothing.

## Layout

- `src/main.rs` — entry point.
- `src/app.rs` — the window, its panes and the event loop.
- `src/pane.rs` — webview setup, injected scripts and pane layout.
- `src/message.rs`, `src/links.rs` — page messages, navigation rules, default-browser handoff.
- `src/prefs.rs`, `src/userdata.rs`, `src/themes.rs` — saved settings, themes and colours.
- `src/accounts.rs` — saved accounts, DPAPI encryption, and account requests from the page.
- `src/vencord.rs` — Vencord download, digest verification, cache, and page script.
- `src/vencord_data.rs`, `src/vencord_data.js` — the copy of Vencord's settings, themes and data.
- `src/lock.rs`, `src/lock.html` — the app lock, its PIN and its screen.
- `src/form.rs`, `src/form.html` — Nebula's own page for passwords and for confirming what matters.
- `src/places.rs` — city search, and the places chosen for weather and time.
- `src/backup.rs`, `src/dialogs.rs` — export and import, and the Windows file dialogs.
- `src/background.rs` — the background picture and its blur.
- `src/lookup.rs` — checks user lookups and downloads profile pictures.
- `src/fonts.rs` — lists the fonts installed on this PC.
- `src/foreground.rs` — notices when Nebula is tabbed out.
- `src/frame.rs` — fits the maximized window to the screen.
- `src/memory.rs`, `src/trim.rs` — how much memory Nebula and its browser use, and when to free some.
- `src/updater.rs` — release check, verified download and replacement, and going back if the new version fails.
- `src/net.rs` — the web clients every download uses.
- `src/setup.rs`, `src/setup.html` — first-run setup and installs.
- `src/shortcuts.rs`, `src/elevation.rs` — Windows shortcuts, and starting without administrator rights.
- `src/lock_state.rs`, `src/popups.rs`, `src/notifications.js` — when the lock shows, and what it hides besides Discord.
- `src/timers.rs` — events that are sent later.
- `src/wipe.rs` — the command that removes Nebula and its data.
- `src/chrome.js`, `src/chrome.css` — title bar, menus, cursor, theming and background throttle (injected).
- `src/streams.js` — how streams start, and telling Nebula while one runs (injected).
- `src/dock.rs`, `src/dock.html`, `src/weather.rs` — the dock and its weather lookup.
- `src/saver.rs`, `src/alarm.rs`, `src/region.rs` — saving for the dock, its timer's alarm, and Windows' regional format.
- `src/badge.rs` — the count of unread mentions on the taskbar button.
- `src/tray.rs` — Nebula's icon beside the clock, and what the taskbar tells the window.
- `src/window_state.rs` — remembers the window's place and size.
- `src/instance.rs` — what starting Nebula again does.
- `src/siblings.rs` — how open windows tell each other what changed.
- `src/startup.rs` — start with Windows, through the registry's `Run` key.
- `src/offline.html` — the page shown when Discord cannot be reached.
- `src/flavor.rs` — what differs between builds.
- `build.rs` — embeds the Windows icon.
- `vendor/` — third-party Vencord files (fallback copy).
- `vendor/wry/` — wry 0.47.2 with Nebula's changes, used through `[patch.crates-io]`. See `vendor/wry/NEBULA-PATCHES.md`.
- `assets/icon.ico`, `Logo.png` — application icon and logo.

## License

Nebula is licensed under the GNU General Public License v3.0 (see `LICENSE`). The vendored Vencord and third-party files keep their own licenses, listed in `vendor/vencord.browser.js.LEGAL.txt`.

[![Buy me AI tokens](https://buymeatokens.com/api/badge/god)](https://buymeatokens.com/god?ref=badge)
