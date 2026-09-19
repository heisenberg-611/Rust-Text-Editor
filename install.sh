#!/bin/bash

# Meow Text Editor Installation & Upgrade Script

set -e

# Detect if meow is already installed
IS_UPGRADE=false
if command -v meow >/dev/null 2>&1 || [ -f "$HOME/.cargo/bin/meow" ]; then
    IS_UPGRADE=true
fi

if [ "$IS_UPGRADE" = true ]; then
    echo "🐾 Detected existing installation of Meow."
    echo "🔄 Upgrading Meow Text Editor to latest version..."
else
    echo "🐾 Installing Meow Text Editor for the first time..."
fi

# 1. Build and install binary using Cargo
echo "📦 Building and installing binary with 'cargo install --path .' ..."
cargo install --path .

# 2. Set up configuration directory and themes
CONFIG_DIR="$HOME/.config/meow"
THEMES_DIR="$CONFIG_DIR/themes"

mkdir -p "$THEMES_DIR"

if [ ! -f "$CONFIG_DIR/config.toml" ]; then
    if [ -f ".config/config.toml" ]; then
        cp ".config/config.toml" "$CONFIG_DIR/config.toml"
        echo "📄 Copied default config.toml to $CONFIG_DIR"
    fi
else
    if [ "$IS_UPGRADE" = true ]; then
        echo "📄 Preserved existing user config at $CONFIG_DIR/config.toml"
    else
        echo "📄 Config file already exists in $CONFIG_DIR, skipping overwrite."
    fi
fi

# Copy / update themes
if [ -d ".config/themes" ]; then
    cp .config/themes/*.toml "$THEMES_DIR/"
    echo "🎨 Synchronized themes to $THEMES_DIR"
fi

# 3. Check PATH only if necessary (for fresh install or missing PATH)
CARGO_BIN="$HOME/.cargo/bin"

if [[ ":$PATH:" != *":$CARGO_BIN:"* ]]; then
    echo ""
    echo "⚠️  WARNING: $CARGO_BIN is not in your PATH."
    echo "This means you won't be able to run 'meow' directly after closing this terminal."
    
    # Detect shell
    SHELL_NAME=$(basename "$SHELL")
    CONFIG_FILE=""

    if [ "$SHELL_NAME" = "zsh" ]; then
        CONFIG_FILE="$HOME/.zshrc"
    elif [ "$SHELL_NAME" = "bash" ]; then
        if [ -f "$HOME/.bashrc" ]; then
            CONFIG_FILE="$HOME/.bashrc"
        elif [ -f "$HOME/.bash_profile" ]; then
            CONFIG_FILE="$HOME/.bash_profile"
        fi
    fi

    if [ -n "$CONFIG_FILE" ]; then
        echo "Detected shell: $SHELL_NAME ($CONFIG_FILE)"
        read -p "Do you want me to add $CARGO_BIN to your PATH in $CONFIG_FILE? (y/n) " -n 1 -r
        echo ""
        if [[ $REPLY =~ ^[Yy]$ ]]; then
            echo "" >> "$CONFIG_FILE"
            echo "# Added by Meow Text Editor installer" >> "$CONFIG_FILE"
            echo "export PATH=\"\$HOME/.cargo/bin:\$PATH\"" >> "$CONFIG_FILE"
            echo "✅ Successfully updated $CONFIG_FILE."
            echo "Please restart your terminal or run 'source $CONFIG_FILE' to use 'meow'."
        else
            echo "Skipping PATH update."
            echo "You can manually add: export PATH=\"\$HOME/.cargo/bin:\$PATH\""
        fi
    else
        echo "Could not auto-detect shell configuration file."
        echo "Please add the following line to your shell config (.zshrc / .bashrc):"
        echo "export PATH=\"\$HOME/.cargo/bin:\$PATH\""
    fi
else
    if [ "$IS_UPGRADE" = false ]; then
        echo "✅ ~/.cargo/bin is already in your PATH."
    fi
fi

echo ""
if [ "$IS_UPGRADE" = true ]; then
    echo "✨ Upgrade complete! Meow is updated to the latest build."
else
    echo "🎉 Installation complete! You can now run 'meow <filename>' from anywhere."
fi
