![Apus icon](icons/apus-128.png)

# Apus

**English** · [简体中文](docs/i18n/README.zh-CN.md) · [Español](docs/i18n/README.es.md)

Apus is a GPU-accelerated Linux terminal emulator built with Rust and wgpu. It supports Wayland and XWayland, tabs, split panes, multilingual text and inline images.

[Installation](#installation) · [Benchmarks](#benchmarks) · [Current limitations](#current-limitations)

## Installation

Apus is still a prototype. It requires a Vulkan-capable graphics environment, Fontconfig (`libfontconfig.so.1`) and a monospace font. We recommend Noto Sans CJK for Chinese text and Noto Color Emoji for color emoji.

Download the package for your distribution from [GitHub Releases](https://github.com/rownix101/Apus/releases/latest). Run `uname -m` to check your architecture. For `x86_64`, choose `amd64`. For `aarch64`, choose `arm64`. Run the matching command in a directory containing only the selected package.

| Distribution | Install command |
| --- | --- |
| Debian / Ubuntu | `sudo apt install ./apus_*.deb` |
| Fedora | `sudo dnf install ./apus-*.rpm` |
| Arch Linux / Arch Linux ARM | `sudo pacman -U ./apus-*.pkg.tar.zst` |

To verify the package, download `SHA256SUMS` from the same release and run `sha256sum --ignore-missing -c SHA256SUMS`. After installation, launch `apus` from the application menu or a terminal.

## Run from source

Use a stable toolchain that supports Rust 2024.

```sh
cargo run --locked
# Or specify a program and its arguments
cargo run --locked -- /bin/bash --noprofile --norc
```

Apus opens your shell by default. Scroll through history with the wheel or Shift + PageUp / PageDown. Typing returns to the bottom. Apus supports basic keyboard input, IME commits, ANSI colors, true color, double-width Chinese characters and window size synchronization.

Use `Ctrl++` (or `Ctrl+=`) to zoom in, `Ctrl+-` to zoom out and `Ctrl+0` to reset. You can also hold `Ctrl` while scrolling with a wheel or touchpad. Zoom ranges from 60% to 240% and applies to all tabs and panes in the window. The tab bar, pane headers and command panel keep their original size.

Drag with the left button to select text. Double-click a word or triple-click a logical line, including wrapped text. Keep dragging to extend by word or line. `Ctrl+Shift+C` copies to the system clipboard and `Ctrl+Shift+V` pastes into the active pane. In bracketed paste mode, multiline text arrives as one paste. Click the terminal body to clear the selection. In applications that capture the mouse, hold `Shift` while dragging or double- or triple-clicking. `Ctrl+C` still goes to the terminal application.

Hover over an HTTP or HTTPS link to see a wavy underline. Left-click to open it in the default browser or drag to select text. Hold `Shift` to disable links temporarily. Wrapped URLs and OSC 8 web links work too. Install `xdg-utils` for `xdg-open`. Applications that capture the mouse handle their own clicks.

New sessions set `TERM_PROGRAM=apus` and `TERM_PROGRAM_VERSION` so Fastfetch can show the current build version in its Terminal field.

Mouse-enabled TUIs such as Neovim with `:set mouse=a` receive clicks, drags, wheel events and touchpad scrolling. Tap to left-click or swipe vertically with one finger to scroll. Hold Shift to scroll through terminal history. With mouse mode off, the normal screen scrolls through history. On the alternate screen, alternate scroll mode converts scrolling to up and down arrow keys.

By default, wheel and page scrolling ease over 140 ms, while pixel scrolling tracks the touchpad directly. For 100 ms after typing, Backspace, Delete, Enter, Tab, IME commits or pasting, the cursor follows echoed text immediately. Arrow keys restore animation at once. The cursor accelerates and decelerates, covering about 65% of a single cell in the first 30 ms of a 60 ms move. Moves across lines or long distances take up to 110 ms. Repeated arrows preserve velocity in the same direction. When Left, Right, Home, End or page keys change the content, the two views crossfade over 120 ms. From history, those keys smoothly return to the bottom. Typing jumps there immediately. Continuous redraws stop when animations finish.

## Shell commands

In an interactive Bash, Zsh or fish session started by Apus, type `apus` followed by a space and press Tab to complete subcommands, theme names or split directions. For example, Tab expands `apus theme pa` to `apus theme paper`. Temporary session scripts load completions without changing user configuration.

| Command | Action |
| --- | --- |
| `apus help` | Show usage and shortcuts |
| `apus theme list` | List built-in and custom themes |
| `apus theme paper` | Apply paper to every window in this Apus process and save the choice |
| `apus split right` | Open a shell beside the calling pane. Directions include `left`, `right`, `top` and `bottom` |
| `apus tab new` | Open a tab in the calling window |

`apus help` and `apus theme list` also work in external terminals. Other subcommands contact the current process over a private Unix socket. Running `apus` alone starts another instance. To run a program whose name matches a subcommand, specify its path.

## Themes

![Apus theme panel previewing midnight](docs/themes.png)

Press `Ctrl+Shift+P` or click the theme name on the right of the tab bar to open the command panel. Use `↑` / `↓` to preview in this window. Press `Enter` or click a theme row to apply it to all windows in the process. Press `Esc` to cancel. While the panel is open, command input stays out of the shell.

- `theme list` shows the themes and color swatches.
- `theme paper` selects the light theme. You can also type `theme pa`, press `Tab` to complete it and confirm with `Enter`.
- `theme midnight` restores the default dark blue theme. Other built-ins include purple `iris`, deep green `pine` and warm brown `ember`.

Themes control the tab bar, pane headers, default terminal foreground and background, and the first 16 ANSI colors. Application colors 16–255 and true color remain unchanged.

### Global configuration and live reload

Apus watches `~/.config/apus/config.toml` and `~/.config/apus/themes/`. When `$XDG_CONFIG_HOME` is an absolute path, the configuration directory is `$XDG_CONFIG_HOME/apus/`. Saving a file updates every window while existing shells and applications keep running.

On startup, Apus sets up inotify watches before loading the configuration. Idle and redraw paths use in-memory themes only. Normal saves reread only changed files. Replacing a directory or overflowing the event queue triggers a rescan. Theme lists and completions inside Apus query the process over a local socket. External queries and `apus --check-config` read from disk.

[config.toml](docs/config.toml) accepts three optional fields. The example uses [dusk.toml](docs/themes/dusk.toml). Place it in the adjacent `themes/` directory.

```toml
# ~/.config/apus/config.toml
theme = "dusk"
show_tabs = false
language = "auto"
```

- `theme` selects the startup theme. Changes apply immediately. Omit it to use the last theme saved from the panel or command line, falling back to `midnight`. Manual switching leaves TOML untouched.
- `language` controls the interface, command help, errors and configuration summaries. Saving updates the language without changing the shell locale. Available values are `zh-CN` (Simplified Chinese), `zh-TW` (Traditional Chinese), `en` (English), `ja` (Japanese), `ko` (Korean), `es` (Spanish), `fr` (French), `de` (German), `pt-BR` (Brazilian Portuguese), `ru` (Russian).
  - The default `auto` reads the first nonempty value of `LC_ALL`, `LC_MESSAGES` and `LANG` in order. Unknown system locales fall back to English. Explicitly setting an unsupported language causes a configuration error.
  - Regional forms such as `ja_JP.UTF-8` and `es-419` work. `zh-TW`, `zh-HK` and `zh-MO` use Traditional Chinese. Other Chinese regions default to Simplified Chinese. Explicit `zh-Hans` or `zh-Hant` takes precedence over the region.
- `show_tabs` defaults to `true`. Set it to `false` to hide the entire top row. Pane headers, tab shortcuts and the `Ctrl+Shift+P` theme panel remain available.

### Theme files

The [five built-in themes](themes/) and user themes share a TOML format. Apus embeds the built-ins at compile time, so no separate theme files are needed at runtime. To customize one, copy it to your theme directory under another name, or use `base` to inherit its palette and override individual colors.

Store each theme in `themes/<name>.toml`. Names are case-insensitive and contain 1–58 ASCII letters, digits, hyphens or underscores. Built-in names and `list` are reserved. Switch with `apus theme dusk`, or press `Ctrl+Shift+P` to preview the palette and `Enter` to apply the font, size and motion settings.

```toml
# ~/.config/apus/themes/dusk.toml
base = "iris"
font = "monospace"
cell_width = 11

[colors]
background = "#161421"
foreground = "#e9e4f6"
accent = "#eab0ca"

[motion]
enabled = true
cursor_ms = 50
cursor_max_ms = 100
scroll_ms = 100
return_ms = 160
page_ms = 90
tab_ms = 120
```

- `base` names the built-in theme to inherit, defaulting to `midnight`. Unspecified colors come from that theme. `[colors]` also accepts `bar`, `surface`, `muted` and an `ansi` array in index order 0–15. Use `"#RRGGBB"` for all colors.
- `font` defaults to `monospace`. You can specify any installed monospace family. List families with `fc-list : family`. `cell_width` ranges from 6 to 24 physical pixels and defaults to 10. Height scales proportionally. `Ctrl+0` restores the current theme’s size.
- `[motion]` uses milliseconds. `enabled = false` disables all animations while keeping direct touchpad scrolling. Defaults are listed below.

| Field | Default | Effect |
| --- | ---: | --- |
| `cursor_ms` | 60 | Single-cell cursor movement. Set to 0 to disable cursor animation |
| `cursor_max_ms` | 110 | Maximum duration for long cursor moves, at least `cursor_ms` |
| `scroll_ms` | 140 | Wheel and page scrolling |
| `return_ms` | 180 | Return from history to the bottom |
| `page_ms` | 120 | Page crossfade during navigation |
| `tab_ms` | 140 | Tab reordering and active indicator movement |

### Check configuration

Run `apus --check-config` to validate the main configuration and all themes without opening a window. Errors include the file path and reason, with line numbers for parse errors. The command exits with status 1 on failure. Running windows display a banner at the top. Press `Esc` to dismiss it. Files that fail to parse retain their last valid settings. Fix and save the file to clear the banner automatically.

## Tabs, panes and windows

Click `+` on the tab bar or press `Ctrl+Shift+T` to open a shell. A program specified at launch runs only in the first tab. `Ctrl+Tab` selects the next tab and `Ctrl+Shift+Tab` the previous one. `Alt+1` through `Alt+9` select tabs 1–9 from the left. A missing number leaves the current tab selected. Click a pane to focus it and press `Ctrl+Shift+W` to close it.

- **Scroll the tab bar** When tabs overflow, scroll horizontally or vertically over the bar with the wheel or touchpad. Scrolling keeps the current session active. Keyboard navigation brings the selected tab into view.
- **Resize** Drag the vertical divider between side-by-side panes or the horizontal divider between stacked panes. Nested splits resize independently and retain their proportions when the window changes size.
- **Maximize temporarily** Press `Ctrl+Shift+Z` to fill the tab with the active pane. Press again to restore the layout. Other sessions continue running. Each tab remembers its own state. Adding or removing panes restores the split layout.
- **Close a window** The close button or `Alt+F4` checks every tab and pane in the window. If a foreground program or background job is running, or Apus cannot confirm the shell is idle, a dialog opens with Cancel selected. Press `Esc` to return or `Tab` to select Close and `Enter` to confirm. Closing individual tabs or panes works as before.
- **Close a tab** Click `×` on the right to end all terminals in that tab, including split panes. Closing a background tab preserves the active tab. Closing the last tab closes the window.
- **Split** Drag another tab into the current terminal and release near any of its four edges. A translucent highlight in the theme accent color previews the split. A border outlines the new pane or group. Drop more tabs onto existing panes to nest splits.
- **Restore and reorder** Drag a pane header back to the tab bar to make a separate tab. Drag tabs along the bar to reorder them. Press `Esc` to cancel a drag.
- **Detach and merge** Drag out of the bar and move inside the window to preview a split. Drag a tab or pane header outside the window and a separate terminal follows the pointer. Release to keep it. Drop onto another window of the same process, on the bar to join as a tab or in the body to split. A tab carries its entire layout, a pane header only that terminal. Moving the last tab closes the empty window.

Moving preserves the PTY, child processes and history. Closing a window ends all its terminals. Native Wayland is preferred by default. X11 desktops use global coordinates. Set `APUS_BACKEND=x11` to force X11 or XWayland.

On Wayland, cross-window dragging uses compositor-provided local coordinates. Live tracking requires `xdg_toplevel_drag_v1`. Without it, drops into other windows of the same process still work, but the compositor may treat desktop drops as cancellations. Press `Ctrl+Shift+M` to move the active pane to the tab bar of the most recently used other Apus window.

## Data flow

1. `main.rs` collects window events with winit. alacritty_terminal processes output in order on the PTY thread. Duplicate redraw notifications within a frame are coalesced. Protocol replies pass through directly.
2. `screen.rs` compares characters, colors and styles in the regions reported by the terminal, then releases the terminal lock. Scrolling rotates the circular grid and verifies content to reuse unchanged rows. Cursor animation marks only the old and new positions.
3. `font.rs` shares parsed fonts. Up to 4 Rayon workers expand large batches of new glyph outlines in parallel. Atlas slots are assigned in first-seen order. Cache misses upload in batches.
4. The tab bar and panes in a window share a glyph rasterization compute pipeline but keep separate atlases. `raster.wgsl` finds intersecting edges per glyph scanline and computes nonzero winding fills with 4×4 subpixel sampling. Coverage resides in a GPU storage buffer with slot 0 empty. At the default size, the atlas grows from 128 to 8192 slots of 20×22 pixels, one byte per pixel, up to about 3.44 MiB. Color bitmaps are allocated separately.
5. `screen.rs` checks repeated cells in groups of 8 on x86-64 with AVX2 or ARM64 with NEON. Identical adjacent groups are packed once. A 512-entry direct-mapped glyph cache skips hash lookups on hits. Updates under 32 cells and unsupported CPUs use a scalar path. `gpu.rs` merges adjacent grid updates. Each 8-byte GPU cell stores a glyph ID, two true colors and style bits. For scattered updates, `scatter.wgsl` writes multiple patches from one upload to the grid in parallel.
6. `display.wgsl` redraws changed regions in a persistent texture. The GPU copies visible rows to the current window image. Full-screen changes and page crossfades draw a full frame directly. For small edits and cached image moves, Apus can reuse rendered pixels via XWayland copies or synchronized Wayland subsurfaces. It can read back glyphs and images asynchronously to prepare these caches. Set `APUS_X11_BLIT=0` or `APUS_WAYLAND_LAYERS=0` to disable the respective path.

## Asynchronous CPU and GPU pipeline

With the default `APUS_PIPELINE=auto`, a dedicated thread handles submission and presentation when any pane uploads at least 128 grid bytes or adds at least 16 glyphs. The main thread can process events, capture the next frame and prepare glyphs. It submits smaller updates directly. `APUS_PIPELINE=0` disables the thread and `APUS_PIPELINE=1` forces it for every Vulkan frame. Thread creation failure triggers automatic fallback.

Each window has at most one frame awaiting the worker’s submission and presentation calls. Apus collects the previous submission before writing GPU buffers for the next frame, reconfiguring the swap chain or closing the window. Normal drawing never waits for an idle GPU.

## GPU upload buffer reuse

The default `APUS_UPLOAD=ring` allocates 3 staging slots per renderer on demand, up to 2 MiB each. Grid data, sparse patches, glyph jobs and outlines share the frame’s slot. Reuse requires completed GPU reads and a successful remap. If slots are busy or too small, uploads go directly through the queue. GPU destination buffers and bind groups for glyph jobs and outlines are reused. Outline storage grows as needed.

`APUS_UPLOAD=reuse` reuses only glyph destination buffers and bind groups. `APUS_UPLOAD=legacy` restores the original upload path. All three modes work with `APUS_PIPELINE`. In `APUS_STATS=1`, `staged_bytes` includes staging alignment padding.

## Scrollback buffer

Each terminal keeps 10,000 lines by default. Scrolling typically reserves row indices in batches of 1,000 and allocates cells on demand. Terminals share a background thread that starts as needed to prepare empty rows. Each reader draws from its own single-producer, single-consumer ring queue targeting 96 KiB, with 2–48 rows. During continuous scrolling, the worker replenishes rows at the rate of consumption. After a queue empties, it checks for demand for 32 microseconds after refilling to reduce waits during bursts. After about 4 ms at capacity, checks pause until the next row is taken. If no row is ready, the current thread allocates one. Full history reuses rows cyclically.

## Benchmarks

On this machine, Apus had the highest median PTY throughput in all nine workloads. It processed continuous Chinese at **411.3 MiB/s** and mixed languages at **407.7 MiB/s**, ahead of Ghostty by 2.8% and 7.1% respectively. Each median covers 24 samples. Small differences varied between runs.

Apus 0.2.1 (release), Kitty 0.51.1, Alacritty 0.17.0 and Ghostty 1.4.0-arch2.1 ran in a private 60 Hz Mutter session. All four used 100 × 30 cells of 10 × 22 pixels and a 10,000-line history setting. A dash marks a missing Kitty graphics protocol response and a blank image test.

| Wayland PTY throughput (P50, MiB/s ↑) | Apus | Kitty | Alacritty | Ghostty |
| --- | ---: | ---: | ---: | ---: |
| ASCII | 403.2 | 231.6 | 104.2 | 393.3 |
| Chinese and English logs | 397.7 | 138.2 | 121.3 | 303.7 |
| CSI control sequences | 194.7 | 83.0 | 109.2 | 124.2 |
| Continuous Chinese text with automatic wrapping | 411.3 | 146.5 | 123.6 | 400.1 |
| Mixed languages | 407.7 | 141.5 | 129.3 | 380.6 |
| Emoji sequences | 186.9 | 101.7 | 125.3 | 65.9 |
| RGB image | 412.4 | 305.5 | — | 400.3 |
| RGBA image | 416.8 | 338.4 | — | 403.7 |
| PNG image | 409.0 | 312.1 | — | 401.5 |

The latest run covered throughput. Startup, scrolling, memory and latency results below come from the previous build on the same machine.

<details>
<summary>Startup, scrolling and memory</summary>

| Time and memory (P50 ↓) | Apus | Kitty | Alacritty | Ghostty |
| --- | ---: | ---: | ---: | ---: |
| Startup to first content submission in the main window | 54.13 ms | 130.34 ms | 82.61 ms | 197.38 ms |
| Empty lines, PTY round trip per line scrolled | 14.7 µs | 818.7 µs | 26.3 µs | 23.1 µs |
| Short text, PTY round trip per line scrolled | 14.7 µs | 803.5 µs | 28.9 µs | 23.6 µs |
| Batch scroll of 50,000 empty lines with full history | 1.52 ms | 14.30 ms | 1.58 ms | 1.75 ms |
| Batch scroll of 50,000 short lines with full history | 3.38 ms | 15.66 ms | 14.52 ms | 30.95 ms |
| Terminal process PSS (before short text / after 10,000 lines) | 25.3 / 49.7 MiB | 67.2 / 98.7 MiB | 40.6 / 64.0 MiB | 74.1 / 82.7 MiB |

</details>

<details>
<summary>Keyboard and image latency</summary>

Apus had the lowest median in each latency row. For one-column moves on XWayland, Kitty had a slightly lower P95.

Each supported case has 200 samples per terminal and backend. XWayland timing starts at the synthetic key request to Mutter or the PTY image write and ends at window pixel readback. The images are 384 × 256 pixels.

| XWayland pixel readback (P50 / P95, ms ↓) | Apus | Kitty | Alacritty | Ghostty |
| --- | ---: | ---: | ---: | ---: |
| Key to letter insertion or erasure | 0.948 / 2.144 | 1.266 / 2.804 | 1.222 / 2.879 | 18.602 / 26.206 |
| Key to caret movement | 0.923 / 2.037 | 1.218 / 2.858 | 1.217 / 2.386 | 18.760 / 26.151 |
| Key to background change | 0.953 / 2.359 | 1.228 / 2.616 | 1.243 / 3.015 | 18.498 / 25.639 |
| Cached RGB image, 50 columns | 0.484 / 1.771 | 0.824 / 1.813 | — | 0.965 / 2.639 |
| Cached RGB image, one column | 0.496 / 1.850 | 0.815 / 1.808 | — | 1.021 / 2.859 |
| Retransmit RGB | 1.882 / 3.542 | 4.095 / 5.469 | — | 10.950 / 18.461 |
| Retransmit RGBA | 2.113 / 3.041 | 4.255 / 4.734 | — | 10.077 / 18.861 |
| Retransmit PNG | 1.982 / 2.695 | 4.178 / 5.616 | — | 10.051 / 18.296 |

Native Wayland timing starts when the client receives the key or the PTY image write starts and ends at the next content commit. This excludes compositor painting and display scanout.

| Native Wayland commit (P50 / P95, ms ↓) | Apus | Kitty | Alacritty | Ghostty |
| --- | ---: | ---: | ---: | ---: |
| Key to letter insertion or erasure | 0.163 / 0.199 | 0.334 / 0.436 | 0.541 / 0.625 | 17.193 / 24.811 |
| Key to caret movement | 0.161 / 0.194 | 0.324 / 0.382 | 0.525 / 0.618 | 17.214 / 24.767 |
| Key to background change | 0.178 / 0.221 | 0.358 / 0.422 | 0.524 / 0.639 | 16.906 / 24.689 |
| Cached RGB image, 50 columns | 0.084 / 0.101 | 0.234 / 0.281 | — | 16.902 / 24.773 |
| Cached RGB image, one column | 0.084 / 0.102 | 0.249 / 0.303 | — | 16.746 / 24.758 |

</details>

[Test environment, methodology and reproduction commands](docs/benchmarks.md) · [Summary CSV](docs/benchmarks.csv)

## Inline images

Apus displays static [Kitty graphics](https://sw.kovidgoyal.net/kitty/graphics-protocol/) and [Sixel](https://invisible-island.net/xterm/ctlseqs/ctlseqs.html) directly in a pane. Try either command with a local image and the corresponding tool installed.

```sh
kitten icat --transfer-mode stream image.png
magick image.png sixel:-
```

- Kitty supports direct RGB, RGBA and PNG data, chunking, zlib compression, image IDs and numbers, cropping, scaling, placement and deletion by ID or number. File and shared-memory transfers, animations and Unicode placeholders are unsupported. Images stack by z-index above the text layer.
- Sixel supports 7-bit and 8-bit DCS, 256 color registers, RGB and HLS, repetition, transparency and private modes 80, 1070 and 8452.
- Images are limited to 4096 × 4096 pixels. Each screen holds up to 64 MiB of decoded pixels, 256 named images and 512 placements. The main and alternate screens keep separate image state.

## Verification

```sh
cargo test --locked
# Includes Vulkan readback and interactive shell editing. Requires Chinese and Latin fonts, Noto Color Emoji, Bash, Zsh and fish 4.x
cargo test --locked -- --include-ignored
cargo clippy --locked --all-targets --all-features -- -D warnings
```

## Text, input and recovery

- Default cells measure 10×22 physical pixels. Apus normalizes combined characters to NFC, then Rustybuzz positions remaining marks within each cell. Bold text uses Fontconfig’s bold match when available and falls back to regular glyphs.
- `vendor/alacritty_terminal` is based on 0.26.0. When writing, the terminal stores subsequent code points of an emoji in its first cell. Copying preserves the original sequence. Common families, professions, skin tones, flags, keycaps and red hearts with VS16 each occupy two columns. For example, `A👨‍👩‍👧‍👦B` spans four columns. Preserve this change and retest when upgrading the terminal dependency.
- For Bash, Zsh and fish, Apus creates temporary session scripts loaded through `PROMPT_COMMAND`, `ZDOTDIR` and `XDG_DATA_DIRS` without editing user configuration. Default Backspace and Delete remove whole emoji sequences, including with standard fish autopair bindings. For non-ASCII editing, Bash and Zsh pipe text to the running Apus executable to compute grapheme boundaries. Zsh enables `COMBINING_CHARS`. For default backspace bindings, Bash disables Readline’s `bind-tty-special-chars` to prevent key resets at every prompt. Bash in Apus also disables Readline active-region highlighting (`enable-active-region`) to avoid brief misalignment from moving highlights during fast pastes. Bracketed paste stays enabled.
- When the normal screen enters bracketed paste mode, Apus identifies the shell by foreground process group and maps cursor positions using the shell’s width calculations. Editing preserves logical shell lines. Display and copying reflow wrapped sequences to the available width and keep the cursor after the combined character. Nested fish can load deletion bindings too. Custom bindings, overridden startup variables, skipped scripts or a cleared environment may break integration. The alternate screen retains its cursor behavior.
- Common xterm modifier sequences work for F1–F12, arrows, Home, End, Insert, Delete and page keys. Apus shortcuts take precedence.
- On unexpected device loss or surface loss, the window attempts to rebuild GPU resources while preserving the PTY, child processes and history. Failed initialization retries after a delay.

## Current limitations

- Display uses at most the first 32 additional code points per cell. Each process registers up to 16384 distinct sequences. New sequences beyond that fall back to their first code point. Complex shaping across cells is unsupported. Emoji depend on PNG bitmaps in the font and may appear monochrome. Missing bitmaps fall back to outlines, base characters or replacement symbols. Some shells and TUIs calculate their own column widths and may drift out of sync during editing. When a command exceeds the shell editor’s visible area, the terminal can reflow only what the shell echoes. Scrolling back preserves the original row layout.
- Each renderer caches up to 8191 nonempty glyphs, counting regular and bold separately. If capacity or the device’s per-batch outline buffer runs out, unallocated glyphs appear as hollow squares.
- Apus supports the five [Kitty keyboard protocol](https://sw.kovidgoyal.net/kitty/keyboard-protocol/) flags. Apus shortcuts take priority. On focus, Apus refreshes Caps Lock and Num Lock from XKB on X11 or from the compositor on Wayland. GPU recovery has been tested with simulated loss notifications. Actual driver resets still need verification. Desktop input benchmarks do not measure total physical key-to-photon latency.

## Releases

GitHub Actions builds, tests and packages on native x86_64 and ARM64 runners with Ubuntu 26.04. Workflow artifacts are available for pushes to main, pull requests and manual runs. Pushing a tag matching the Cargo.toml version, such as `v0.2.2`, publishes a GitHub Release only after both architectures succeed.

Development and testing use stable Rust. The separate `dist` profile optimizes Apus, alacritty_terminal and vte for speed and favors size for other dependencies and the standard library. Releases use full LTO, strip symbols and standard library backtraces, and abort on panic. On build hosts with glibc 2.36 or later, packaging also enables RELR compression of relative relocations. These builds require a dynamic loader with RELR support. Use a regular development build for crash debugging.

Local packaging requires Python 3.11+ and nFPM 2.49.2. The following commands write packages for the current architecture to `dist/`.

```sh
rustup toolchain install nightly-2026-12-26 --profile minimal --component rust-src
packaging/build.sh
```

## License

Apus is licensed under the [GNU General Public License version 3](LICENSE) only (`GPL-3.0-only`). Third-party components in `vendor/` retain their own licenses.
