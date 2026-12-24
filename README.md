<p align="center"><img src="docs/icon.png" width="120" alt="ODM logo"></p>
<h1 align="center">Omni Download Manager</h1>
<p align="center"><b>A modern, fast, open-source download manager for Windows, designed for creators.</b><br>
Multi-connection downloads · smart categories · card view with previews · videos, audio, images and 3D models from any site.</p>

<p align="center">
  <a href="https://github.com/omarchereef/omni-download-manager/releases/latest"><img src="https://img.shields.io/github/v/release/omarchereef/omni-download-manager?label=download&color=3D5BF5" alt="Latest release"></a>
  <a href="https://github.com/omarchereef/omni-download-manager/releases"><img src="https://img.shields.io/github/downloads/omarchereef/omni-download-manager/total?color=6A2EE8" alt="Downloads"></a>
  <img src="https://img.shields.io/badge/platform-Windows%2010%20%7C%2011-2E9BFF" alt="Windows 10 and 11">
  <img src="https://img.shields.io/badge/license-MIT-green" alt="MIT license">
  <a href="https://ba9chich.com/en/omarcherifx33"><img src="https://img.shields.io/badge/support-Ba9chich-e8557a" alt="Support on Ba9chich"></a>
</p>

## ⬇️ Download

<table align="center">
  <tr><th>Version</th><th>Download</th><th>Requirements</th></tr>
  <tr>
    <td><b>⭐ Installer (recommended)</b><br><sub>Installs in seconds, no admin rights, updates itself</sub></td>
    <td align="center"><a href="https://github.com/omarchereef/omni-download-manager/releases/latest/download/ODM-Setup-x64.exe"><img src="https://img.shields.io/badge/Download-Setup%20.exe-0067C0?style=for-the-badge&logo=windows&logoColor=white" alt="Download the installer"></a></td>
    <td>Windows 10 / 11 (64-bit)</td>
  </tr>
  <tr>
    <td><b>Portable</b><br><sub>Unzip and run <code>ODM.exe</code>, nothing installed</sub></td>
    <td align="center"><a href="https://github.com/omarchereef/omni-download-manager/releases/latest/download/ODM-Portable-x64.zip"><img src="https://img.shields.io/badge/Download-Portable%20.zip-555E6B?style=flat-square&logo=windows&logoColor=white" alt="Download the portable version"></a></td>
    <td>Windows 10 / 11 (64-bit)</td>
  </tr>
  <tr>
    <td><b>Source code</b><br><sub>For developers only</sub></td>
    <td align="center"><a href="https://github.com/omarchereef/omni-download-manager/archive/refs/heads/main.zip"><img src="https://img.shields.io/badge/Download-Source%20.zip-555E6B?style=flat-square&logo=github&logoColor=white" alt="Download the source code"></a></td>
    <td>Rust, Node.js 22</td>
  </tr>
</table>

<p align="center"><sub>Not sure? Take the <b>blue button</b>. Then open the file and follow the steps.<br>
Windows may say <i>“Windows protected your PC”</i> the first time, because ODM isn't signed with a paid certificate: click <b>More info → Run anyway</b>.</sub></p>

<p align="center">
  <img src="docs/screenshot-cards.png" width="49%" alt="Card view with previews (dark)">
  <img src="docs/screenshot-list.png" width="49%" alt="List view with details (light)">
</p>

<p align="center">Created by <b>Omar Chereef</b>, a designer and motion designer from Tunisia who builds tools with AI.</p>

---


## ✨ What makes ODM different

### 🗂️ Categories you design yourself
Every download goes into its own folder automatically (Videos, Audio, Images, 3D Models, PDF, Documents, Compressed, Programs, Web Pages…). Click **✎** next to *Categories* to:
- **Add ready-made categories from a library of 45:** Photoshop, Illustrator, InDesign, Adobe XD, Figma, After Effects, Premiere Pro, DaVinci Resolve, Blender, Maya, 3ds Max, Cinema 4D, ZBrush, Houdini, Substance, Unity, Unreal Engine, Godot, Movies, Music, FL Studio, Ableton, Fonts, LUTs, Ebooks and more.
- **Create your own:** name, folder, file types, an icon and a colour, chosen from ODM's own set so the interface always stays clean.
- **Smart rules:** the most specific category wins (a `.psd` goes to *Photoshop*, not *Images*), and size rules let you send videos over 700 MB to *Movies*.
- Hide, reorder or edit any category.

<p align="center"><img src="docs/screenshot-categories.png" width="80%" alt="Category library"></p>

### 🖼️ Card view with real previews
Switch between a sortable **list** and a **card grid** that shows thumbnails of your images and videos (the same thumbnails Windows Explorer uses, cached so the view stays fast with thousands of files). Both views have quick **Open · Show in folder · Delete** buttons, and a **details panel** like Windows Explorer's: type, exact size, dimensions, length, location, full dates, download time and average speed.

### 🪟 IDM-style windows, redesigned
- **Download file info:** before each download, confirm the name, category and folder, or choose *Download later*.
- **A progress window for every download** with percentage, speed and time left, and *Show details* for a live map of every connection.

<p align="center">
  <img src="docs/screenshot-fileinfo.png" width="44%" alt="Download file info">
  <img src="docs/screenshot-progress.png" width="44%" alt="Progress window">
</p>

### 🎨 Windows 11 design
Mica background, Fluent icons, light and dark themes that follow Windows, your Windows accent colour, rounded dialogs and smooth animations. Select files by dragging a selection box with the mouse, just like in Explorer.

### ⚡ A serious download engine
- Splits each file into up to **32 connections**, IDM-style: a free connection takes over half of the biggest remaining part.
- **Pause and resume**, even after a restart. Automatic retries. Recovery from expired links.
- The first connection *is* the download (no separate test request), so links that only work once, such as WeTransfer's, download correctly.
- A **scheduler** and queue: start and stop times, chosen days, how many downloads run at once, and shutdown, sleep or exit when it's done.
- Speed limit, tray mode, notifications, clipboard watching, and it keeps the PC awake while downloading.

### 🪶 Light on your PC
ODM is a native Windows app written in Rust, with no browser inside. The installer is about 8 MB, and ODM takes about 20–35 MB of memory while it waits.

### ⌨️ Keyboard shortcuts
**Ctrl + N** add a link · **Ctrl + V** add the copied link · **Ctrl + F** search · **Ctrl + A** select all · **Space** pause or resume · **Enter** open the file · **Delete** delete

### 🔄 Always up to date
ODM checks this repository's releases and **notifies you when a new version is out**. One click in *Options › Updates* downloads and installs it, with no administrator rights needed. Your downloads list and settings are kept.

---

## 🧩 Browser extension
For **Chrome, Edge, Opera / Opera GX, Brave, Vivaldi** and **Firefox**. Install it from *Options › Browser extension*, then choose **Allow** when ODM asks to connect the browser (once per browser).

- **Download this video:** a frosted-glass button just above any video. It lists **every quality with its size** (4K, 1080p60, 720p…), plus MP3 and the original audio. It works with YouTube, Instagram, Facebook, TikTok, X and thousands of other sites.
- **Download only a part:** trim a range on a timeline (e.g. 5 minutes out of a 1-hour video), and ODM downloads just that section.
- **Frame screenshot:** a camera button saves the current frame at the video's full resolution, paused or playing.
- **Images:** a small download icon when you hover an image (always the highest resolution).
- **Extract images:** see every image on a page, including CSS backgrounds and lazy-loaded ones, filter them, pick some, and download them into a folder named after the page.
- **Save web page:** saves the page with its HTML, CSS, JS, images and fonts as a ZIP that works offline.
- **3D models:** a floating bubble when a page contains GLB, GLTF, FBX, OBJ, STL or USDZ files.
- **Catches browser downloads** and sends them to ODM.

<p align="center"><img src="docs/screenshot-popup.png" width="30%" alt="Extension popup"></p>

Video sites are handled by the free, open-source **yt-dlp**, **FFmpeg** and **Deno**, which ODM downloads on first use. DRM-protected services (Netflix and similar) can't be downloaded.

---

## 💜 Support ODM
ODM is free and open source, and I build it in my spare time. If it helps you, you can support its development with a small tip on **[Ba9chich](https://ba9chich.com/en/omarcherifx33)**. Every bit helps me keep improving ODM and building more free tools.

You can also ⭐ **star this repository**, report bugs, suggest ideas in [Issues](https://github.com/omarchereef/omni-download-manager/issues), and share ODM with a friend. Inside the app, click **Support** next to *Options*.

---

## 🛠️ Build from source
Requirements on Windows: [Rust](https://rustup.rs) (the newest stable version), Node.js 22 (for the icons and the browser extension) and [NSIS](https://nsis.sourceforge.io) for the installer.

```bash
npm ci
npm run ext               # → extension/chromium and extension/firefox
cargo run -p odm-app      # run in development
cargo test --workspace    # run the tests
npm run dist              # → dist/Omni Download Manager/ODM.exe and dist/ODM-Setup-x.y.z-x64.exe
```

**Releasing:** raise `version` in `Cargo.toml`, write `RELEASE_NOTES.md` and push to `main`. The GitHub Action builds the installer, the portable zip and the extension packages, and updates a real ODM 1.5.3 on a Windows machine to check that nothing is lost. Then it creates the tag and publishes the release. Every installed copy of ODM gets an update notification.

```
Browser extension ──HTTP 127.0.0.1:6812──► ODM
  extension/src                             ├─ app/               the windows, the tray, what only Windows can do
                                            └─ crates/odm-core/   everything else, with its tests
                                                ├─ engine.rs      multi-connection downloader
                                                ├─ media.rs       yt-dlp formats & downloads
                                                ├─ manager.rs     list, queue, categories
                                                ├─ pagesaver.rs   offline web pages
                                                └─ updater.rs     updates from GitHub Releases
```
The local API answers only on `127.0.0.1` and refuses requests from web pages. A browser extension must be approved once in ODM (it then proves itself with a secret token), so other extensions can't control the app. Cookies are sent only to the site they belong to, and are stored encrypted.

## Credits
Created by **Omar Chereef** · [Ba9chich](https://ba9chich.com/en/omarcherifx33) · [Instagram](https://www.instagram.com/omar_chereef/) · [TikTok](https://www.tiktok.com/@omar_chereef)

Built with [Rust](https://www.rust-lang.org/), [GPUI](https://crates.io/crates/gpui), [yt-dlp](https://github.com/yt-dlp/yt-dlp), [FFmpeg](https://ffmpeg.org/), [Deno](https://deno.com/) and [Fluent UI System Icons](https://github.com/microsoft/fluentui-system-icons) (MIT).

## License
MIT © Omar Chereef
