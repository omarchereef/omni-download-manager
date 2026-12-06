<p align="center"><img src="docs/icon.png" width="112" alt="ODM logo"></p>
<h1 align="center">Omni Download Manager (ODM)</h1>
<p align="center">A fast, modern download manager for Windows with a Windows 11 design, smart folders, a scheduler and a browser extension that downloads videos, audio, images and 3D models from any site.</p>

<p align="center">
  <img src="docs/screenshot-cards.png" width="49%" alt="Card view with previews">
  <img src="docs/screenshot-list.png" width="49%" alt="List view with details">
</p>
<p align="center">
  <img src="docs/screenshot-fileinfo.png" width="44%" alt="Download file info window">
  <img src="docs/screenshot-progress.png" width="44%" alt="Download progress window">
</p>

## Features

**Download engine (works like IDM)**
- Splits each file into up to 32 parts downloaded at the same time.
- Dynamic segmentation: when a connection finishes its part, it takes over half of the largest remaining part, so all connections stay busy until the end.
- Pause and resume, even after closing the app or restarting the PC (when the server supports it).
- The first connection is itself the download (there is no separate test request), so links that work only once, such as WeTransfer's, download correctly.
- Automatic retries, expired-link recovery, a global speed limit, and cookies/referrer passed through from the browser for downloads that need a login.
- A live connection map that shows each part being downloaded.

**Smart folders.** Every download goes into its own folder inside *Downloads*:

| Folder | Examples |
|---|---|
| Videos | mp4, mkv, webm, mov, avi |
| Audio | mp3, wav, flac, m4a, ogg |
| Images | jpg, png, webp, gif, psd, avif |
| 3D Models | glb, gltf, fbx, obj, stl, blend, usdz, 3ds, dae |
| PDF | pdf |
| Documents | docx, xlsx, pptx, csv, txt, odt |
| Compressed | zip, rar, 7z, tar, gz, iso |
| Programs | exe, msi, msix, apk |
| Web Pages | pages saved by the extension (ZIP), html, mhtml |
| Other | everything else |

**Categories you control.** The ✎ button next to *Categories* opens the category manager. There you can hide, reorder or edit any category, and:
- **Add from the library:** Photoshop, Illustrator, InDesign, Adobe XD, Figma, Sketch, Affinity, Fonts, Brushes, LUTs, After Effects, Premiere Pro, DaVinci Resolve, Movies, Subtitles, Blender, Maya, 3ds Max, Cinema 4D, ZBrush, Houdini, Substance, Textures/HDRI, 3D printing, Unity, Unreal Engine, Godot, ROMs, Music, FL Studio, Ableton, MIDI, Samples, Plugins, Ebooks, Spreadsheets, Presentations, Android apps, Disk images, Torrents, Code and Databases.
- **Create your own:** name, folder, file extensions, optional size rules (for example *Movies* = videos over 700 MB), and an icon and colour chosen from ODM's own set, so the interface stays consistent.

The most specific category wins: a `.psd` goes to *Photoshop* if you have that category, otherwise to *Images*.

**Windows like IDM**
- **Download file info** window before each browser download: file name, category, folder (with “always save this category here”), description, *Start download* or *Download later*.
- A **progress window for every download** shows the percentage, downloaded size, speed and time left. *Show details* opens a table with every connection.

**Two views.** A **list view** with sortable columns, and a **card view** that previews images and videos (with their length). Both views have Open, Show in folder and Delete buttons. Selecting an item opens a details panel like Windows Explorer's: type, exact size, dimensions, length, location, full dates, download time, average speed, source and web page. Deleting a file from disk moves it to the Recycle Bin.

**Everything else**
- Add URL (also drag-and-drop or Ctrl+V), Resume, Pause, Pause all, Delete, Delete completed.
- A main queue with a **scheduler**: start and stop times, chosen days, how many downloads run at once, and an action when it finishes (close ODM, sleep or shut down).
- Video pages in *Add URL*: paste a YouTube (or other) link and pick the quality.
- Windows 11 look: Mica background, Fluent icons, light and dark themes that follow Windows, and your Windows accent colour.
- Tray icon, Windows notifications, start with Windows, optional clipboard watching, and it keeps the PC awake while downloading.

## Browser extension

<p><img src="docs/screenshot-extract.png" width="66%" alt="Extract images"> <img src="docs/screenshot-popup.png" width="28%" alt="Extension popup"></p>

- **Videos:** a frosted-glass *Download this video* button just above the top-right corner of every video, like IDM's; it takes the brand colours when you hover it. It lists every quality with its size (4K, 1080p60, 720p…) plus MP3 and the original audio. In feeds (Instagram, Facebook, TikTok, X) it finds the post the video belongs to. Hover previews and ads are ignored, and the × hides the button for that video.
- **Extract images:** opens a page with every image on the current site, including lazy-loaded, `srcset` and CSS background images. Filter them by type and size, select the ones you want, and ODM downloads them into a folder named after the page.
- **Save web page:** saves the current page with its CSS, JavaScript, images and fonts as a ZIP in *Web Pages*. Unzip it and open `index.html` to use it offline.
- **Audio:** the same button on audio players. Audio playing in the background shows up in the floating bubble.
- **Images:** a small download icon in the top-right corner of images when you hover them. It picks the highest resolution from `srcset`.
- **3D models:** when a page has GLB / GLTF / FBX / OBJ / STL / USDZ… files, a round bubble appears at the bottom-right. Download one model, or all of them.
- **Voice messages:** a small download icon next to every voice message in Messenger, Facebook, Instagram DMs and other chat sites.
- **Catches browser downloads** and sends them to ODM. Every download opens the *Download file info* window first, so you can confirm or change the folder.
- **Toolbar popup:** a master on/off switch, a switch for each feature, a per-site switch, and a list of media found on the current page.

Supported browsers: **Chrome, Edge, Opera / Opera GX, Brave, Vivaldi** (`extension/chromium`) and **Firefox** (`extension/firefox`).

### Installing the extension
In ODM, open **Options › Browser extension** and click **Install extension** next to your browser. ODM copies the extension to a fixed folder, copies its path to the clipboard and opens the browser's extensions page. Then:
- **Chromium browsers:** turn on **Developer mode**, click **Load unpacked**, paste the path, and pick the folder.
- **Firefox:** on `about:debugging`, click **Load Temporary Add-on** and pick `manifest.json`. Firefox removes temporary add-ons when it restarts. To keep it permanently, sign it for free as an *unlisted* add-on on addons.mozilla.org (`npx web-ext sign --channel unlisted` inside `extension/firefox`) and install the signed `.xpi`.

Browsers don't allow apps to install unpacked extensions silently, so the last click is yours.

## Media engine
To list qualities and download streams (YouTube, HLS/DASH and thousands of sites), ODM uses **yt-dlp**, **FFmpeg** (merging and MP3) and **Deno** (which yt-dlp now needs for YouTube). ODM downloads them on first start, or from **Options › Media engine** (about 200 MB). The same page has an **Update** button for yt-dlp; use it when a site stops working. DRM-protected services (Netflix and similar) can't be downloaded.

## How it works

```
Browser extension ──HTTP 127.0.0.1:6812──► ODM (Electron main)
  • content script: buttons/icons/dock     ├─ engine.js   segmented HTTP downloader
  • background: sniffing + download catch  ├─ media.js    yt-dlp formats & downloads
                                           ├─ manager.js  list, queue, persistence
                                           ├─ scheduler.js
                                           └─ renderer/   Windows 11 UI
```
The local API answers only on `127.0.0.1` and refuses requests from web pages: only extension origins are accepted.

## Install
Download **ODM-Setup-x.y.z-x64.exe** from Releases and run it. ODM installs for your Windows account only (in `%LOCALAPPDATA%\Programs`), so it **never asks for administrator rights**. It adds Start menu and desktop shortcuts and an *Apps & features* entry with an uninstaller. Updating keeps your downloads list and settings. A portable zip is also available.

## Build from source
Requirements: Node.js 20+.

```bash
npm install
npm start                 # run in development
npm run dist:win          # → dist/ODM-win32-x64/ODM.exe (portable)
npm run dist:installer    # → dist/ODM-Setup-x.y.z-x64.exe (needs NSIS: choco install nsis / apt install nsis)
```
Pushing a tag such as `v1.0.0` runs the GitHub Action, which builds the installer, the portable zip and both extension zips, and attaches them to a release.

## Updates
ODM checks GitHub Releases at start-up and twice a day. When a new version is out you get a notification. **Options › Updates** then downloads the installer and updates ODM in place, with no administrator rights needed and with your downloads and settings kept.

## Support ODM 💜
ODM is free and open source. If it saves you time, you can support its development with a small tip on **[Ba9chich](https://ba9chich.com/en/omarcherifx33)**. Every bit helps me keep improving ODM and making more free tools. You can also star the repo ⭐ and share it with a friend.

Inside the app, click the ♥ button next to *Options*.

## Credits
[Electron](https://www.electronjs.org/) · [yt-dlp](https://github.com/yt-dlp/yt-dlp) · [FFmpeg](https://ffmpeg.org/) · [Deno](https://deno.com/) · [Fluent UI System Icons](https://github.com/microsoft/fluentui-system-icons) (MIT)

## License
MIT © Omar
