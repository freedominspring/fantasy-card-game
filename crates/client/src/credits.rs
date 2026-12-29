//! Data-driven Credits screen loader (`data/credits.json`) and URL launcher.

use crate::layout::DeviceFormFactor;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CreditEntry {
    pub name: String,
    pub role: String,
    pub url: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CreditSection {
    pub heading: String,
    pub entries: Vec<CreditEntry>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CreditsData {
    pub studio_line: String,
    pub website_display: String,
    pub website_url: String,
    pub license_line: String,
    pub sections: Vec<CreditSection>,
}

impl CreditsData {
    /// Load credit strings from `data/credits.json` (single editable data file).
    pub fn load_default() -> Self {
        let raw = include_str!("../../../data/credits.json");
        serde_json::from_str(raw).expect("data/credits.json must be valid JSON")
    }
}

/// On Windows and Android handhelds, open `url` in the system browser.
/// On Android TV, do not launch a browser (just show the URL text).
pub fn open_credits_url(url: &str, form_factor: DeviceFormFactor) -> bool {
    if form_factor == DeviceFormFactor::AndroidTv || url.is_empty() {
        return false;
    }
    #[cfg(target_os = "windows")]
    {
        std::process::Command::new("cmd")
            .args(["/C", "start", "", url])
            .spawn()
            .is_ok()
    }
    #[cfg(target_os = "android")]
    {
        std::process::Command::new("am")
            .args(["start", "-a", "android.intent.action.VIEW", "-d", url])
            .spawn()
            .is_ok()
    }
    #[cfg(not(any(target_os = "windows", target_os = "android")))]
    {
        std::process::Command::new("xdg-open")
            .arg(url)
            .spawn()
            .is_ok()
    }
}
