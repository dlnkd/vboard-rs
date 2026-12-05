//! ~/.config/vboard-rs/config: simple `key = value` lines.

use std::fs;
use std::path::PathBuf;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ThemeChoice {
    Dark,
    Light,
    /// Follow the desktop's light/dark preference.
    System,
}

impl ThemeChoice {
    pub const ALL: [ThemeChoice; 3] = [ThemeChoice::Dark, ThemeChoice::Light, ThemeChoice::System];

    pub fn name(self) -> &'static str {
        match self {
            ThemeChoice::Dark => "dark",
            ThemeChoice::Light => "light",
            ThemeChoice::System => "system",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|t| t.name() == value)
    }
}

#[derive(Clone, Debug)]
pub struct Config {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    pub opacity: f32,
    pub suggestions: bool,
    pub function_row: bool,
    pub theme: ThemeChoice,
    pub start_visible: bool,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            x: 45,
            y: 45,
            width: 936,
            height: 343,
            opacity: 0.88,
            suggestions: true,
            function_row: false,
            theme: ThemeChoice::Dark,
            // Shown on first run; after that, it starts as it was left.
            start_visible: true,
        }
    }
}

/// KDE's double-click interval ([KDE] DoubleClickInterval in kdeglobals), 400 ms by default.
pub fn double_click_interval() -> std::time::Duration {
    let ms = fs::read_to_string(config_dir().parent().unwrap_or(&config_dir()).join("kdeglobals"))
        .ok()
        .and_then(|text| {
            let mut in_kde = false;
            text.lines().find_map(|line| {
                let line = line.trim();
                if line.starts_with('[') {
                    in_kde = line == "[KDE]";
                    return None;
                }
                let (key, value) = line.split_once('=')?;
                (in_kde && key.trim() == "DoubleClickInterval").then(|| value.trim().parse::<u64>().ok()).flatten()
            })
        })
        .unwrap_or(400);
    std::time::Duration::from_millis(ms.clamp(150, 1500))
}

pub fn config_dir() -> PathBuf {
    std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".config"))
        .join("vboard-rs")
}

pub fn data_dir() -> PathBuf {
    std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".local/share"))
        .join("vboard-rs")
}

/// Write via a temporary file and rename, so a crash or kill mid-write never
/// leaves a truncated file behind.
pub fn write_atomic(path: &std::path::Path, text: &str) -> std::io::Result<()> {
    let tmp = path.with_extension("tmp");
    fs::write(&tmp, text)?;
    fs::rename(&tmp, path)
}

impl Config {
    fn path() -> PathBuf {
        config_dir().join("config")
    }

    pub fn load() -> Self {
        let mut config = Config::default();
        let Ok(text) = fs::read_to_string(Self::path()) else {
            return config;
        };
        for line in text.lines() {
            let Some((key, value)) = line.split_once('=') else { continue };
            let value = value.trim();
            match key.trim() {
                "x" => config.x = value.parse().unwrap_or(config.x),
                "y" => config.y = value.parse().unwrap_or(config.y),
                "width" => config.width = value.parse().unwrap_or(config.width),
                "height" => config.height = value.parse().unwrap_or(config.height),
                "opacity" => config.opacity = value.parse::<f32>().unwrap_or(config.opacity).clamp(0.3, 1.0),
                "suggestions" => config.suggestions = value == "true",
                "function_row" => config.function_row = value == "true",
                "theme" => config.theme = ThemeChoice::parse(value).unwrap_or(config.theme),
                "start_visible" => config.start_visible = value == "true",
                _ => {}
            }
        }
        config
    }

    pub fn save(&self) {
        let _ = fs::create_dir_all(config_dir());
        let text = format!(
            "x = {}\ny = {}\nwidth = {}\nheight = {}\nopacity = {}\nsuggestions = {}\nfunction_row = {}\ntheme = {}\nstart_visible = {}\n",
            self.x, self.y, self.width, self.height, self.opacity, self.suggestions, self.function_row, self.theme.name(), self.start_visible
        );
        if let Err(err) = write_atomic(&Self::path(), &text) {
            eprintln!("vboard: could not save config: {err}");
        }
    }
}
