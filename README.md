# Text Editor in Rust

<div align="center">

[![Apache 2.0 License](https://img.shields.io/badge/License-Apache%202.0-blue.svg?style=for-the-badge)](https://github.com/heisenberg-611/Rust-Text-Editor/blob/master/LICENSE.txt)
[![GitHub stars](https://img.shields.io/github/stars/heisenberg-611/Rust-Text-Editor?style=for-the-badge&color=gold)](https://github.com/heisenberg-611/Rust-Text-Editor/stargazers)
[![Rust](https://img.shields.io/badge/language-Rust-orange?style=for-the-badge&logo=rust)](https://www.rust-lang.org/)
[![Repo Size](https://img.shields.io/github/repo-size/heisenberg-611/Rust-Text-Editor?style=for-the-badge&color=brightgreen)](https://github.com/heisenberg-611/Rust-Text-Editor)

[![LinkedIn](https://img.shields.io/badge/LinkedIn-Profile-blue?style=for-the-badge&logo=linkedin)](https://www.linkedin.com/in/dhrubojyoti-saha-b75639349/)
[![Twitter/X](https://img.shields.io/badge/Twitter-X-black?style=for-the-badge&logo=x)](https://twitter.com/Dhrubojyoti279)

</div>

A modal text editor inspired by Neovim, built with Rust.

![Screenshot of editor](https://i.imgur.com/WVURAPQ.jpeg)
## Features

- **Modal Editing**: Normal, Insert, Command, and **Visual** modes.
- **Undo / Redo History**: Fast and robust `u` (undo) and `Ctrl+r` (redo).
- **Vim-like Keybindings**: `hjkl`, `w`, `b`, `e`, `0`, `$`, `gg`, `G`, `dd`, `yy`, `o`, `O`, `a`, `A`, `i`, `v`, `:w`, `:q`, `:q!`.
- **In-Buffer Live Hex Color Badges**: Automatic detection of `#RRGGBB` hex colors with live colored swatch badges (`■ #ff79c6`) right in the terminal buffer.
- **Inline Ghost Math Evaluator**: Auto-evaluates expressions (e.g. `//= 1024 * 768`) and renders results in ghost text with `Tab` to insert.
- **Cat Flow Companion & `:catnap` Pomodoro**: Live typing cadence companion (`(^._.^)~` → `(=^･ω･^=)` → `(=`ω`=)✧`) and built-in `:catnap 25` focus countdown timer.
- **Clipboard Integration**: Copy (`y`) and Paste (`p`) using system clipboard.
- **Mouse Support**: Click and drag to select text, scroll wheel navigation.
- **Extensive Themes**: 13 built-in themes (Dracula, Nord, Catppuccin, TokyoNight, Gruvbox, etc.) embedded in the binary with external override support.
- **Syntax Highlighting**: Auto-detection for Rust, C, C++, Java, JS/TS, and Python.
- **Buffer-Aware Auto-Completion**: Contextual suggestions from language keywords and active document identifiers.
- **Configuration**: Customizable via `.config/config.toml` or `~/.config/meow/config.toml`.
- **Performance**: Built with `ratatui`, `crossterm`, and `ropey` for high-performance TUI and large file manipulation.

## Tech Stack

- **Language**: Rust (2024 Edition)
- **Rendering**: [ratatui](https://github.com/ratatui/ratatui) - Fast terminal UI.
- **Input/Terminal**: [crossterm](https://github.com/crossterm-rs/crossterm) - Terminal manipulation.
- **Configuration**: [serde](https://serde.rs/) & [toml](https://toml.io) - Config parsing.
- **Data Structure**: [ropey](https://github.com/cessen/ropey) - UTF-8 B-tree text rope for instant edits.

## How to Install & Run

### Option A: Homebrew (macOS & Linux)
```bash
brew install heisenberg-611/tap/meow
```

### Option B: Automatic Script Installer
```bash
chmod +x install.sh
./install.sh
```

### Option C: Cargo Install
```bash
cargo install --path .
```

### Run
```bash
meow filename.txt
```

## Customization

The editor looks for a configuration file at `~/.config/meow/config.toml` (global) or `.config/config.toml` (local override).

### Default Configuration

```toml
[editor]
tab_size = 4
line_numbers = true
mouse_support = true
theme = "dracula" # dracula, tokyonight, catppuccin_mocha, nord, onedark, gruvbox_dark, etc.

[theme]
background = "#1e1e1e"
foreground = "#ffffff"
cursor = "#cccccc"
selection_bg = "#3e4451"
```

## Keybindings

### Normal Mode
- `h`, `j`, `k`, `l` or **Arrow Keys**: Move cursor Left, Down, Up, Right.
- `w` / `b` / `e`: Move forward by word / backward by word / to word end.
- `0` / `^` / `$`: Line start / First non-whitespace / Line end.
- `gg` / `G`: Top of document / Bottom of document.
- `i` / `a` / `A`: Enter Insert Mode / Append after cursor / Append at line end.
- `o` / `O`: Open new line below / above in Insert Mode.
- `u` / `Ctrl+r`: Undo / Redo change.
- `dd` / `yy`: Delete entire line / Yank (copy) entire line to clipboard.
- `D` / `C`: Delete to line end / Change to line end.
- `x`: Delete character under cursor.
- `v`: Enter Visual Mode.
- `p`: Paste from system clipboard.
- `/`: Enter Search Mode (`n` for next match, `N` for previous).
- `:`; Enter Command Mode.

### Insert Mode
- `Esc`: Return to Normal Mode.
- **Arrow Keys**: Navigate while typing.
- **Backspace**: Delete characters (merges lines if at start).
- **Tab**: Indent or insert computed result if on a math comment (`//= 1024 * 768`).
- **Auto-Completion**:
    - Typing triggers popup suggestions from syntax and document buffer.
    - `Up` / `Down`: Navigate suggestions.
    - `Tab` / `Enter`: Select suggestion.

### Visual Mode
- Move cursor or **Arrow Keys** to select text.
- `y`: Yank (Copy) selection to system clipboard.
- `d`: Delete selection.
- `x`: Cut selection (Copy to clipboard and delete).
- `Esc`: Return to Normal Mode.

### Command Mode
- `:w` or `:w <filename>`: Save file.
- `:q`: Quit (blocks if unsaved changes exist).
- `:q!`: Force quit without saving.
- `:wq` / `:x`: Save and Quit.
- `:wrap` / `:set wrap` / `:wrap on`: Enable soft text wrapping.
- `:nowrap` / `:set nowrap` / `:wrap off`: Disable text wrapping.
- `:catnap [mins]`: Start Pomodoro focus timer (e.g. `:catnap 25`).
- `:catnap stop`: Cancel active focus timer.

Open [DOCUMENTATION.md](DOCUMENTATION.md) for user docs, or [STUDY_GUIDE.md](STUDY_GUIDE.md) for an architectural deep dive.
