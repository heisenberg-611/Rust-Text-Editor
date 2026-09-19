# 🐾 Meow Text Editor — Audit, Improvement Plan & Roadmap

This document provides a comprehensive technical audit, engineering roadmap, Homebrew distribution guide, and unique feature designs for **`meow`** — a modern modal terminal text editor written in Rust.

---

## 📑 Table of Contents
1. [Codebase & Architecture Audit](#1-codebase--architecture-audit)
2. [Prioritized Engineering Roadmap](#2-prioritized-engineering-roadmap)
3. [Homebrew Distribution Guide (Step-by-Step)](#3-homebrew-distribution-guide)
4. [Unique & Differentiating "Killer" Features](#4-unique--differentiating-killer-features)
5. [Implementation Checklist](#5-implementation-checklist)

---

## 1. Codebase & Architecture Audit

### 🚨 Critical Bugs & Safety Issues

| File & Line | Issue | Severity | Proposed Fix |
| :--- | :--- | :--- | :--- |
| [`src/editor.rs:534`](file:///Users/dhrubojyoti/Documents/Code/My%20Projects/Rust-Text-Editor/src/editor.rs#L534) | **Accidental Quitting**: Single-key `q` in Normal mode immediately exits without saving or checking `document.dirty`. | **Critical** | Remove single-key `q` quit. Require `:q` with dirty check, and `:q!` for force quitting. |
| [`src/theme.rs:11-28`](file:///Users/dhrubojyoti/Documents/Code/My%20Projects/Rust-Text-Editor/src/theme.rs#L11-L28) | **Missing Theme Fallback**: Themes are only read from relative filesystem paths. If installed globally via `cargo install` or `brew`, themes fail to load and silently drop back to default. | **High** | Embed default themes directly into the binary using `include_str!` or `rust-embed`. |
| [`src/editor.rs:380-385`](file:///Users/dhrubojyoti/Documents/Code/My%20Projects/Rust-Text-Editor/src/editor.rs#L380-L385) | **Unicode Width Misalignment**: Cursor column calculation assumes 1 character = 1 terminal column. Wide characters (emojis, CJK, tabs) cause visual cursor drift. | **Medium** | Use `unicode-width` (already in `Cargo.toml`) to calculate display column widths. |

### ⚡ Performance & Resource Allocation

| File & Line | Issue | Proposed Fix |
| :--- | :--- | :--- |
| [`src/document.rs:196`](file:///Users/dhrubojyoti/Documents/Code/My%20Projects/Rust-Text-Editor/src/document.rs#L196) | **Whole-Buffer Heap Cloning on Search**: `self.content.to_string()` clones the entire document into a new `String` on every search query. | Iterate through rope chunks directly using `self.content.chunks()` without cloning the entire buffer. |
| [`Cargo.toml:20-22`](file:///Users/dhrubojyoti/Documents/Code/My%20Projects/Rust-Text-Editor/Cargo.toml#L20-L22) | **Unused Tree-sitter Dependencies**: `tree-sitter`, `tree-sitter-rust`, and `streaming-iterator` are compiled into the binary but unused. | Integrate Tree-sitter for AST syntax highlighting or remove until ready to reduce build time & binary size. |

### ✏️ Editing Ergonomics & Features

* **No Undo/Redo Engine**: Modifications directly mutate the `Rope` with no undo stack (`u`) or redo stack (`Ctrl+r`).
* **Missing Standard Motions**: Missing `w` (next word), `b` (previous word), `0` (start of line), `$` (end of line), `gg` (top of document), `G` (bottom of document), `dd` (delete line), `yy` (yank line), `o`/`O` (insert line below/above).
* **Static Autocomplete**: Autocomplete only suggests predefined language keywords from [`src/syntax.rs`](file:///Users/dhrubojyoti/Documents/Code/My%20Projects/Rust-Text-Editor/src/syntax.rs), rather than scanning the current document for existing identifiers/variable names.

---

## 2. Prioritized Engineering Roadmap

```mermaid
graph TD
    A[Phase 1: Hardening & Safety] --> B[Phase 2: Editing Ergonomics]
    B --> C[Phase 3: Unique Differentiating Features]
    C --> D[Phase 4: Homebrew & Release Automation]
```

### Phase 1: Core Hardening & Safety (P0)
- [ ] **Unsaved Changes Guard**: Prompt warning when quitting with unsaved edits (`:q` checks `dirty`; `:q!` overrides).
- [ ] **Embedded Themes**: Bundle all 13 built-in themes into the compiled binary as fallbacks.
- [ ] **Rope-Based Search**: Search chunks directly rather than cloning full-file strings.
- [ ] **Unicode Display Width**: Calculate visual cursor positions using `unicode-width`.

### Phase 2: Editing Ergonomics & Vim Motion Set (P1)
- [ ] **Undo / Redo Action Stack**: Implement a history buffer supporting `u` (undo) and `Ctrl+r` (redo).
- [ ] **Word & Boundary Motions**: Implement `w`, `b`, `e`, `0`, `$`, `gg`, `G`.
- [ ] **Line Operations**: Implement `dd` (delete line), `yy` (yank line), `o`/`O` (open new line below/above), `a`/`A` (append).
- [ ] **Buffer-Aware Autocomplete**: Index document words and merge them into suggestion lists.

### Phase 3: Advanced Tree-sitter & Diagnostics (P2)
- [ ] Connect `tree-sitter` for robust AST syntax highlighting, multi-line string support, and block comment parsing.
- [ ] AST-based code folding and structural syntax selections (`Shift+v` to expand selection scope).

---

## 3. Homebrew Distribution Guide

Distribute `meow` on macOS and Linux using a **Custom Homebrew Tap** so users can install it with:
```bash
brew install heisenberg-611/tap/meow
```

### Step 1: Create a Tap Repository
1. On GitHub, create a new public repository:
   `https://github.com/heisenberg-611/homebrew-tap`
2. Create a folder named `Formula/` inside the repository.

### Step 2: Create the Formula File (`Formula/meow.rb`)
Add the following Ruby formula file inside `Formula/meow.rb`:

```ruby
class Meow < Formula
  desc "Fast, modal terminal text editor inspired by Neovim built with Rust"
  homepage "https://github.com/heisenberg-611/Rust-Text-Editor"
  url "https://github.com/heisenberg-611/Rust-Text-Editor/archive/refs/tags/v3.1416.0.tar.gz"
  sha256 "REPLACE_WITH_RELEASE_TARBALL_SHA256"
  license "Apache-2.0"
  head "https://github.com/heisenberg-611/Rust-Text-Editor.git", branch: "master"

  depends_on "rust" => :build

  def install
    system "cargo", "install", *std_cargo_args
  end

  test do
    # Simple sanity check
    assert_predicate bin/"meow", :exist?
  end
end
```

> **Note**: To calculate the SHA-256 checksum for a release archive:
> ```bash
> curl -sL https://github.com/heisenberg-611/Rust-Text-Editor/archive/refs/tags/v3.1416.0.tar.gz | shasum -a 256
> ```

### Step 3: Automated Release Pipeline (`.github/workflows/release.yml`)
Add a GitHub Actions workflow in the main repository to build cross-platform binaries and automatically update the Homebrew formula when a new release tag is pushed.

---

## 4. Unique & Differentiating "Killer" Features

To make `meow` stand out in the terminal editor ecosystem (Vim, Neovim, Helix, Micro, Kakoune), implement these distinctive built-in capabilities:

---

### 🎨 Feature 1: Live In-Buffer Hex & Color Swatch Badges
* **Description**: Automatically detects hex color codes (e.g., `#ff79c6`, `#50fa7b`) or CSS colors in any file and displays an inline colored swatch block (`■ #ff79c6`) next to the text.
* **Why it's unique**: No other CLI editor has native, zero-config color swatching without third-party Neovim plugins.

---

### 🧮 Feature 2: Inline Scratchpad & Ghost Math Evaluator
* **Description**: While writing comments or notes, typing an expression such as `//= 1024 * 768` or `//? (45 * 12) / 2` calculates and displays the result inline as subtle ghost text: `//= 1024 * 768 [786,432]`. Pressing `Tab` commits the evaluated number into the buffer.
* **Why it's unique**: Turns any code or markdown file into an instant interactive scratchpad.

---

### 🐱 Feature 3: Cat-Themed Focus & "Purr" Flow Indicator
* **Description**: Leaning into the editor's name:
  * **Typing Cadence & ASCII Mood**: Displays an ASCII companion in the statusline that reacts to typing flow (`(^._.^)~` idle, `(=^･ω･^=)` active flow, `(=`ω`=)` sustained streak).
  * **Built-in Pomodoro**: `:catnap 25` runs a subtle countdown timer directly in the status bar.
  * **Visual Pulse on Save**: Subtle border color pulse on successful `:w`.

---

### 🔍 Feature 4: Interactive In-Editor Regex & JSON Inspector
* **Description**:
  * Typing `:regex` opens an interactive bottom drawer to test regular expressions against the current buffer in real time with matched group highlights.
  * Typing `:json` provides instant JSON prettification and syntax validation directly within the terminal.

---

### ⏳ Feature 5: Zero-Config Local Diff Lens (Time-Machine)
* **Description**: Pressing `F3` or `:diff` toggles an inline visual diff highlighting lines added or modified since the file was opened, allowing a quick review before saving.

---

## 5. Implementation Checklist

- [x] Full architecture and codebase audit
- [ ] Safe exit checks (`:q` dirty protection, `:q!`)
- [ ] Embed built-in themes into the binary (`include_str!`)
- [ ] Implement undo/redo history stack (`u`, `Ctrl+r`)
- [ ] Complete core Vim navigation set (`w`, `b`, `0`, `$`, `dd`, `yy`)
- [ ] Create `heisenberg-611/homebrew-tap` repository and test formula
- [ ] Implement Live Hex Color Badges (`■ #hex`)
- [ ] Implement Inline Ghost Math Evaluator
- [ ] Connect Tree-sitter for syntax highlighting
