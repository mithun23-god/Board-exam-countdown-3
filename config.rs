use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Subject {
    pub name: String,
    pub date: String,
    pub time: String,
}

// Same file and same keys as the PowerShell version, so your old settings carry over.
#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase", default)]
pub struct Config {
    pub ver: u32,
    pub subjects: Vec<Subject>,
    pub aim: i32,
    pub exam_hours: f64,
    pub scale: f64,
    pub locked: bool,
    pub topmost: bool,
    pub left: Option<f64>,
    pub top: Option<f64>,
    pub title: String,
    pub font: String,
    pub tint: String,
    pub tint_opacity: f64,
    pub text: String,
    pub digits: String,
    pub accent: String,
    pub edge: String,
    pub radius: f64,
    pub shine: f64,
    pub shadow: bool,
    pub widget_opacity: f64,
    pub dot_shape: String,
    pub show_unlit: bool,
    pub show_seconds: bool,
    pub show_list: bool,
    pub show_aim: bool,
}

fn subj(name: &str, date: &str) -> Subject {
    Subject { name: name.to_string(), date: date.to_string(), time: "10:30".to_string() }
}

impl Default for Config {
    fn default() -> Self {
        Config {
            ver: 3,
            subjects: vec![
                subj("Mathematics", "2027-02-17"),
                subj("Science", "2027-02-22"),
                subj("AI", "2027-02-24"),
                subj("English", "2027-02-26"),
                subj("Tamil", "2027-03-04"),
                subj("Social Science", "2027-03-08"),
            ],
            aim: 400,
            exam_hours: 3.0,
            scale: 1.0,
            locked: false,
            topmost: false,
            left: None,
            top: None,
            title: "BOARD EXAMS 2027".to_string(),
            font: "Consolas".to_string(),
            tint: "#1C1C20".to_string(),
            tint_opacity: 0.45,
            text: "#FFFFFF".to_string(),
            digits: "#FFFFFF".to_string(),
            accent: "#FF2B2B".to_string(),
            edge: "#FFFFFF".to_string(),
            radius: 32.0,
            shine: 1.0,
            shadow: true,
            widget_opacity: 1.0,
            dot_shape: "Round".to_string(),
            show_unlit: true,
            show_seconds: true,
            show_list: true,
            show_aim: true,
        }
    }
}

pub fn dir() -> PathBuf {
    let base = std::env::var("APPDATA").unwrap_or_else(|_| ".".to_string());
    PathBuf::from(base).join("BoardExamCountdown")
}

pub fn path() -> PathBuf {
    dir().join("config.json")
}

pub fn exists() -> bool {
    path().exists()
}

pub fn load() -> Option<Config> {
    let text = std::fs::read_to_string(path()).ok()?;
    let text = text.trim_start_matches('\u{feff}');
    let mut c: Config = serde_json::from_str(text).ok()?;
    c.aim = c.aim.clamp(0, 500);
    c.scale = c.scale.clamp(0.5, 3.0);
    if c.subjects.is_empty() {
        c.subjects = Config::default().subjects;
    }
    Some(c)
}

pub fn save(c: &Config) {
    let _ = std::fs::create_dir_all(dir());
    if let Ok(s) = serde_json::to_string_pretty(c) {
        let _ = std::fs::write(path(), s);
    }
}

pub fn hex_rgb(s: &str) -> [u8; 3] {
    let t = s.trim().trim_start_matches('#');
    if t.len() == 6 {
        if let Ok(v) = u32::from_str_radix(t, 16) {
            return [(v >> 16) as u8, (v >> 8) as u8, v as u8];
        }
    }
    [255, 255, 255]
}

// name, tint, glass opacity, text, accent  (same presets as before)
pub const PRESETS: [(&str, &str, f64, &str, &str); 7] = [
    ("Nothing Glass", "#1C1C20", 0.45, "#FFFFFF", "#FF2B2B"),
    ("Liquid Glass", "#FFFFFF", 0.18, "#FFFFFF", "#FF3B30"),
    ("Nothing Light", "#F2F2F2", 0.62, "#111111", "#FF2B2B"),
    ("Ocean", "#0A2540", 0.50, "#EAF6FF", "#38BDF8"),
    ("Mint", "#062B22", 0.50, "#E8FFF5", "#34D399"),
    ("Amber", "#1A1205", 0.50, "#FFF4DC", "#FBBF24"),
    ("Violet", "#1B1030", 0.50, "#F3EAFF", "#A78BFA"),
];
