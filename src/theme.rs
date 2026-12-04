use crate::config::ThemeConfig;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};

pub const BUILTIN_THEME_NAMES: &[&str] = &[
    "default",
    "ayu_mirage",
    "catppuccin_latte",
    "catppuccin_mocha",
    "dracula",
    "github_dark",
    "gruvbox_dark",
    "gruvbox_light",
    "monokai",
    "nord",
    "onedark",
    "solarized_dark",
    "solarized_light",
    "tokyonight",
];

fn get_builtin_theme(name: &str) -> Option<&'static str> {
    match name {
        "ayu_mirage" => Some(include_str!("../.config/themes/ayu_mirage.toml")),
        "catppuccin_latte" => Some(include_str!("../.config/themes/catppuccin_latte.toml")),
        "catppuccin_mocha" => Some(include_str!("../.config/themes/catppuccin_mocha.toml")),
        "dracula" => Some(include_str!("../.config/themes/dracula.toml")),
        "github_dark" => Some(include_str!("../.config/themes/github_dark.toml")),
        "gruvbox_dark" => Some(include_str!("../.config/themes/gruvbox_dark.toml")),
        "gruvbox_light" => Some(include_str!("../.config/themes/gruvbox_light.toml")),
        "monokai" => Some(include_str!("../.config/themes/monokai.toml")),
        "nord" => Some(include_str!("../.config/themes/nord.toml")),
        "onedark" => Some(include_str!("../.config/themes/onedark.toml")),
        "solarized_dark" => Some(include_str!("../.config/themes/solarized_dark.toml")),
        "solarized_light" => Some(include_str!("../.config/themes/solarized_light.toml")),
        "tokyonight" => Some(include_str!("../.config/themes/tokyonight.toml")),
        _ => None,
    }
}

pub fn load_theme(name: &str) -> Option<ThemeConfig> {
    if name == "default" {
        return Some(ThemeConfig::default());
    }

    // 1. Try global user path ~/.config/meow/themes/<name>.toml
    if let Ok(home) = env::var("HOME") {
        let global_path = Path::new(&home).join(format!(".config/meow/themes/{}.toml", name));
        if global_path.exists()
            && let Ok(content) = fs::read_to_string(&global_path)
            && let Ok(theme) = toml::from_str::<ThemeConfig>(&content)
        {
            return Some(theme);
        }
    }

    // 2. Try local path .config/themes/<name>.toml
    let local_path = PathBuf::from(format!(".config/themes/{}.toml", name));
    if local_path.exists()
        && let Ok(content) = fs::read_to_string(&local_path)
        && let Ok(theme) = toml::from_str::<ThemeConfig>(&content)
    {
        return Some(theme);
    }

    // 3. Fallback to embedded built-in themes
    if let Some(content) = get_builtin_theme(name)
        && let Ok(theme) = toml::from_str::<ThemeConfig>(content)
    {
        return Some(theme);
    }

    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_all_builtin_themes_load_cleanly() {
        for &name in BUILTIN_THEME_NAMES {
            assert!(
                load_theme(name).is_some(),
                "builtin theme '{}' should load cleanly",
                name
            );
        }
        assert!(load_theme("nonexistent_theme_xyz").is_none());
    }
}
