use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

pub const DEFAULT_SETTINGS_PATH: &str = "stateforge_settings.json";

pub fn default_config_dir() -> PathBuf {
    #[cfg(target_os = "macos")]
    if let Ok(home) = std::env::var("HOME") {
        return PathBuf::from(home)
            .join("Library")
            .join("Application Support")
            .join("stateforge");
    }

    #[cfg(target_os = "windows")]
    {
        if let Ok(appdata) = std::env::var("APPDATA") {
            if !appdata.trim().is_empty() {
                return PathBuf::from(appdata).join("stateforge");
            }
        }
        if let Ok(profile) = std::env::var("USERPROFILE") {
            if !profile.trim().is_empty() {
                return PathBuf::from(profile).join(".stateforge");
            }
        }
    }

    #[cfg(all(not(target_os = "macos"), not(target_os = "windows")))]
    {
        if let Ok(xdg) = std::env::var("XDG_CONFIG_HOME") {
            if !xdg.trim().is_empty() {
                return PathBuf::from(xdg).join("stateforge");
            }
        }
        if let Ok(home) = std::env::var("HOME") {
            if !home.trim().is_empty() {
                return PathBuf::from(home).join(".config").join("stateforge");
            }
        }
    }

    PathBuf::from(".stateforge")
}

pub fn default_settings_path() -> PathBuf {
    let dir = default_config_dir();
    if dir == Path::new(".stateforge") {
        PathBuf::from(DEFAULT_SETTINGS_PATH)
    } else {
        dir.join("settings.json")
    }
}

pub fn primary_mod_label() -> &'static str {
    if cfg!(target_os = "macos") {
        "Cmd"
    } else {
        "Ctrl"
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum ThemeMode {
    #[default]
    System,
    Dark,
    Light,
    TokyoNight,
    CatppuccinMocha,
    CatppuccinLatte,
    Dracula,
    Nord,
    GruvboxDark,
    SolarizedLight,
}

impl ThemeMode {
    pub const ALL: &'static [ThemeMode] = &[
        ThemeMode::System,
        ThemeMode::Dark,
        ThemeMode::Light,
        ThemeMode::TokyoNight,
        ThemeMode::CatppuccinMocha,
        ThemeMode::CatppuccinLatte,
        ThemeMode::Dracula,
        ThemeMode::Nord,
        ThemeMode::GruvboxDark,
        ThemeMode::SolarizedLight,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            ThemeMode::System => "System",
            ThemeMode::Dark => "Dark",
            ThemeMode::Light => "Light",
            ThemeMode::TokyoNight => "Tokyo Night",
            ThemeMode::CatppuccinMocha => "Catppuccin Mocha",
            ThemeMode::CatppuccinLatte => "Catppuccin Latte",
            ThemeMode::Dracula => "Dracula",
            ThemeMode::Nord => "Nord",
            ThemeMode::GruvboxDark => "Gruvbox Dark",
            ThemeMode::SolarizedLight => "Solarized Light",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum DefaultCodeLang {
    #[default]
    C99,
    Rust,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum KeymapPreset {
    #[default]
    Default,
    MathWorks,
    Custom,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShortcutAction {
    SelectTool,
    AddState,
    AddParallel,
    AddTransition,
    AddDefaultTransition,
    AddJunction,
    AddHistory,
    AddNote,
    FitView,
    StepSim,
    StepBackSim,
    RunSim,
    ResetSim,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct CustomKeymap {
    pub select_tool: String,
    pub add_state: String,
    pub add_parallel: String,
    pub add_transition: String,
    pub add_default_transition: String,
    pub add_junction: String,
    pub add_history: String,
    pub add_note: String,
    pub fit_view: String,
    pub step_sim: String,
    pub step_back_sim: String,
    pub run_sim: String,
    pub reset_sim: String,
    pub space_pan: bool,
    pub right_drag_duplicate: bool,
    pub esc_exits_subchart: bool,
}

impl Default for CustomKeymap {
    fn default() -> Self {
        Self {
            select_tool: "v".to_string(),
            add_state: "s".to_string(),
            add_parallel: "p".to_string(),
            add_transition: "t".to_string(),
            add_default_transition: "d".to_string(),
            add_junction: "j".to_string(),
            add_history: "h".to_string(),
            add_note: "n".to_string(),
            fit_view: "f".to_string(),
            step_sim: "space".to_string(),
            step_back_sim: "shift-f10".to_string(),
            run_sim: "f5".to_string(),
            reset_sim: "shift-primary-t".to_string(),
            space_pan: false,
            right_drag_duplicate: false,
            esc_exits_subchart: false,
        }
    }
}

impl CustomKeymap {
    pub fn mathworks_preset() -> Self {
        Self {
            select_tool: String::new(),
            add_state: String::new(),
            add_parallel: String::new(),
            add_transition: String::new(),
            add_default_transition: String::new(),
            add_junction: String::new(),
            add_history: String::new(),
            add_note: String::new(),
            fit_view: "space".to_string(),
            step_sim: "f10".to_string(),
            step_back_sim: "shift-f10".to_string(),
            run_sim: "primary-t".to_string(),
            reset_sim: "shift-primary-t".to_string(),
            space_pan: true,
            right_drag_duplicate: true,
            esc_exits_subchart: true,
        }
    }

    pub fn get(&self, action: ShortcutAction) -> &str {
        match action {
            ShortcutAction::SelectTool => &self.select_tool,
            ShortcutAction::AddState => &self.add_state,
            ShortcutAction::AddParallel => &self.add_parallel,
            ShortcutAction::AddTransition => &self.add_transition,
            ShortcutAction::AddDefaultTransition => &self.add_default_transition,
            ShortcutAction::AddJunction => &self.add_junction,
            ShortcutAction::AddHistory => &self.add_history,
            ShortcutAction::AddNote => &self.add_note,
            ShortcutAction::FitView => &self.fit_view,
            ShortcutAction::StepSim => &self.step_sim,
            ShortcutAction::StepBackSim => &self.step_back_sim,
            ShortcutAction::RunSim => &self.run_sim,
            ShortcutAction::ResetSim => &self.reset_sim,
        }
    }

    pub fn set(&mut self, action: ShortcutAction, binding: String) {
        let slot = match action {
            ShortcutAction::SelectTool => &mut self.select_tool,
            ShortcutAction::AddState => &mut self.add_state,
            ShortcutAction::AddParallel => &mut self.add_parallel,
            ShortcutAction::AddTransition => &mut self.add_transition,
            ShortcutAction::AddDefaultTransition => &mut self.add_default_transition,
            ShortcutAction::AddJunction => &mut self.add_junction,
            ShortcutAction::AddHistory => &mut self.add_history,
            ShortcutAction::AddNote => &mut self.add_note,
            ShortcutAction::FitView => &mut self.fit_view,
            ShortcutAction::StepSim => &mut self.step_sim,
            ShortcutAction::StepBackSim => &mut self.step_back_sim,
            ShortcutAction::RunSim => &mut self.run_sim,
            ShortcutAction::ResetSim => &mut self.reset_sim,
        };
        *slot = binding;
    }
}

pub fn canonicalize_binding(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    trimmed
        .split('-')
        .map(|part| {
            if cfg!(target_os = "macos") && part == "cmd" {
                "primary"
            } else if cfg!(not(target_os = "macos")) && part == "ctrl" {
                "primary"
            } else {
                part
            }
        })
        .collect::<Vec<_>>()
        .join("-")
}

pub fn display_keystroke(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return "Unbound".to_string();
    }
    trimmed
        .split('-')
        .map(|part| match part {
            "primary" => primary_mod_label().to_string(),
            "cmd" => "Cmd".to_string(),
            "super" => {
                if cfg!(target_os = "windows") {
                    "Win".to_string()
                } else {
                    "Super".to_string()
                }
            }
            "ctrl" => "Ctrl".to_string(),
            "alt" => "Alt".to_string(),
            "shift" => "Shift".to_string(),
            "space" => "Space".to_string(),
            other => {
                let mut chars = other.chars();
                match chars.next() {
                    Some(c) => format!("{}{}", c.to_uppercase(), chars.as_str()),
                    None => String::new(),
                }
            }
        })
        .collect::<Vec<_>>()
        .join("+")
}

fn default_true() -> bool {
    true
}

fn default_auto_snapshot_mins() -> u32 {
    5
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppSettings {
    #[serde(default)]
    pub onboarding_completed: bool,
    pub theme: ThemeMode,
    pub keymap: KeymapPreset,
    pub custom_keymap: CustomKeymap,
    pub show_grid: bool,
    pub grid_size: f32,
    pub snap_to_grid: bool,
    pub show_transition_priorities: bool,
    pub show_state_actions: bool,
    pub animate_active_states: bool,
    #[serde(default = "default_true")]
    pub show_minimap: bool,
    #[serde(default)]
    pub recent_files: Vec<String>,
    pub dt_sec: f64,
    pub max_event_broadcasts: usize,
    pub max_trace_entries: usize,
    pub max_scope_samples: usize,
    #[serde(default = "default_true")]
    pub autosave_enabled: bool,
    #[serde(default = "default_auto_snapshot_mins")]
    pub auto_snapshot_interval_mins: u32,
    pub auto_reset_on_edit: bool,
    pub default_code_lang: DefaultCodeLang,
    pub export_dir: String,
    pub chart_file_path: String,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            onboarding_completed: false,
            theme: ThemeMode::System,
            keymap: KeymapPreset::Default,
            custom_keymap: CustomKeymap::default(),
            show_grid: true,
            grid_size: 20.0,
            snap_to_grid: true,
            show_transition_priorities: true,
            show_state_actions: true,
            animate_active_states: true,
            show_minimap: true,
            recent_files: Vec::new(),
            dt_sec: 0.5,
            max_event_broadcasts: 8,
            max_trace_entries: 500,
            max_scope_samples: 400,
            autosave_enabled: true,
            auto_snapshot_interval_mins: 5,
            auto_reset_on_edit: false,
            default_code_lang: DefaultCodeLang::C99,
            export_dir: "generated".to_string(),
            chart_file_path: "stateforge_chart.sf.json".to_string(),
        }
    }
}

impl AppSettings {
    pub fn load_from(path: impl AsRef<Path>) -> Self {
        match std::fs::read_to_string(path) {
            Ok(raw) => serde_json::from_str(&raw).unwrap_or_default(),
            Err(_) => Self::default(),
        }
    }

    pub fn import_from(path: impl AsRef<Path>) -> Result<Self, String> {
        let raw = std::fs::read_to_string(path).map_err(|e| format!("Read failed: {}", e))?;
        serde_json::from_str::<Self>(&raw).map_err(|e| format!("Invalid settings JSON: {}", e))
    }

    pub fn save_to(&self, path: impl AsRef<Path>) -> Result<(), String> {
        let p = path.as_ref();
        if let Some(parent) = p.parent() {
            if !parent.as_os_str().is_empty() {
                let _ = std::fs::create_dir_all(parent);
            }
        }
        let json = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        std::fs::write(p, json).map_err(|e| e.to_string())
    }

    pub fn load() -> Self {
        let p = default_settings_path();
        if p.exists() {
            Self::load_from(p)
        } else {
            Self::load_from(DEFAULT_SETTINGS_PATH)
        }
    }

    pub fn save(&self) -> Result<(), String> {
        self.save_to(default_settings_path())
    }

    pub fn record_recent_file(&mut self, path: String) {
        if path.trim().is_empty() {
            return;
        }
        self.recent_files.retain(|p| p != &path);
        self.recent_files.insert(0, path);
        self.recent_files.truncate(8);
    }

    pub fn clear_recent_files(&mut self) {
        self.recent_files.clear();
    }

    pub fn effective_space_pan(&self) -> bool {
        match self.keymap {
            KeymapPreset::Default => false,
            KeymapPreset::MathWorks => true,
            KeymapPreset::Custom => self.custom_keymap.space_pan,
        }
    }

    pub fn effective_right_drag_duplicate(&self) -> bool {
        match self.keymap {
            KeymapPreset::Default => false,
            KeymapPreset::MathWorks => true,
            KeymapPreset::Custom => self.custom_keymap.right_drag_duplicate,
        }
    }

    pub fn effective_esc_exits_subchart(&self) -> bool {
        match self.keymap {
            KeymapPreset::Default => false,
            KeymapPreset::MathWorks => true,
            KeymapPreset::Custom => self.custom_keymap.esc_exits_subchart,
        }
    }
}
