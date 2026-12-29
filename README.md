<div align="center">
  <img src="assets/fastvideo.png" width="82" alt="">
  <h1>FastVideo</h1>
  <p>A screen recorder designed for low memory use and low system load.<br>Capture a window, record your desktop, or save the last ten minutes.</p>
  <p><strong>Linux x86_64</strong> · X11 &amp; Wayland · Rust &amp; GTK 4</p>
  <p><a href="https://github.com/Karl-Fisher/FastVideo/releases/tag/v1.0.0"><strong>Download v1.0.0</strong></a> &nbsp; · &nbsp; <a href="#quick-start">Install</a> &nbsp; · &nbsp; <a href="README.ru.md">Русский</a> &nbsp; · &nbsp; <a href="windows/README.md">Windows beta</a></p>
  <img src="docs/fastvideo-en.png" alt="FastVideo showing a live preview, audio sources and instant replay" width="900">
</div>

## Quick start

[Download the Linux installer](https://github.com/Karl-Fisher/FastVideo/releases/download/v1.0.0/FastVideo-1.0.0-Linux-x86_64.tar.gz) in your browser. Open a terminal in your downloads folder and run

```bash
tar -xzf FastVideo-1.0.0-Linux-x86_64.tar.gz && ./FastVideo-1.0.0-Linux-x86_64/install-linux.sh
```

The archive includes all three native packages. The [installer](packaging/install-linux.sh) picks the one for your distribution, verifies its checksum and asks for sudo to run the package manager. No compiler or GitHub command-line tools are needed. While this repository is private, sign in to GitHub in your browser to download the archive.

## Keeping resource use low

**Low-power preview** refreshes less often without changing the recorded frame rate. Hardware encoding can reduce CPU load when supported. Instant replay uses no replay buffer while disabled. For long replays, choose disk storage or keep up to 64 MiB of recent footage in RAM and move older fragments to disk.

## What you can record

- **One window or a desktop.** Check the live preview before recording on X11. On Wayland, approve the source in the system dialog when capture starts.
- **The moment you just missed.** Enable instant replay in advance. Keep 1–10 minutes in RAM, on disk, or in a 64 MiB memory buffer with older footage on disk.
- **Audio you can edit.** Mix your microphone with system audio or individual PipeWire apps. Save up to six AAC tracks in one MP4.
- **Voice with less background noise.** Adjust gain, timing, noise suppression, gate, compression and peak limiting.

<details>
<summary>See the track mixer and microphone settings in Russian</summary>

![Track routing](docs/mixer.png)
![Microphone filters](docs/mic.png)

</details>

## Install

Choose a package from [Releases](https://github.com/Karl-Fisher/FastVideo/releases/tag/v1.0.0). Run the matching command in your download folder.

| Distribution | Install or run |
| --- | --- |
| Arch Linux · CachyOS | `sudo pacman -U ./fastvideo-1.0.0-1-x86_64.pkg.tar.zst` |
| Ubuntu 24.04+ · Debian 13+ · Linux Mint 22+ | `sudo apt install ./fastvideo_1.0.0-1_amd64.deb` |
| Fedora | `sudo dnf install ./fastvideo-1.0.0-1.x86_64.rpm` |
| AppImage | `chmod +x FastVideo-1.0.0-x86_64.AppImage && ./FastVideo-1.0.0-x86_64.AppImage` |

### Requirements

These x86_64 builds target glibc 2.39+ and GTK 4.12+. The AppImage uses the host GTK, FFmpeg and audio stack. Install FFmpeg with AAC, PulseAudio input, x11grab and a compatible video encoder. For software H.264, check that `ffmpeg -encoders` lists `libx264`. Fedora's default FFmpeg build may lack this encoder.

System audio needs `pactl` and PulseAudio or PipeWire with PulseAudio support. App audio needs PipeWire tools. Wayland also requires a ScreenCast portal for your desktop, Python 3, PyGObject, GStreamer with PipeWire, base and good plugins. Window selection and pointer visibility depend on the portal.

## First recording

1. Pick a source and an audio output. The microphone starts off. Hover over a setting for help.
2. Choose **Mix + tracks** for a ready-to-play mix alongside individual sources. To capture a single app's audio, start playback and select it under **App audio**.
3. Press **Ctrl + Shift + F9** to start or stop recording. To save an enabled replay, press **Ctrl + Shift + F10**. Shortcuts are global on X11 and require focus on Wayland.
4. Open the folder icon to find the MP4. Use the gear to change the destination, language, theme or video settings.

## Build from source

Install current stable Rust, pkg-config, GTK 4 development files and the runtime dependencies above.

```bash
git clone https://github.com/Karl-Fisher/FastVideo.git
cd FastVideo
./install.sh
```

This installs FastVideo for the current user. Git needs access to the private repository. To produce Linux packages, run `./packaging/build-linux.sh` with nFPM and appimagetool on PATH. Set `APPIMAGE_RUNTIME` to use a local x86_64 runtime.

## Third-party software

FastVideo uses [FFmpeg](https://ffmpeg.org/) as a separate program to capture and encode audio and video. See [FFmpeg licensing and source code](THIRD_PARTY_NOTICES.md#ffmpeg).
