//! Platform-specific configuration behind small `#[cfg(...)]` gates.
//!
//! Keeps 99% of the codebase shared across Windows and Android while cleanly
//! isolating storage paths, LAN discovery backends, and packaging metadata.

use crate::layout::DeviceFormFactor;

/// LAN discovery mechanism available on the current OS.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LanDiscoveryBackend {
    /// Windows / Linux / macOS: mDNS (DNS-SD) + UDP broadcast + manual IP/QR.
    MdnsAndUdpBroadcast,
    /// Android phones & TV: Android NSD (DNS-SD) + UDP broadcast + Wi-Fi Direct fallback.
    AndroidNsdAndWifiDirect,
}

/// Platform-specific local save directory for collections, decks, and trade ledgers.
/// Both Windows and Android read and write the exact same JSON/SQLite save format.
#[cfg(target_os = "windows")]
pub fn default_save_dir() -> String {
    std::env::var("APPDATA")
        .map(|base| format!("{}\\FantasyCardGame", base))
        .unwrap_or_else(|_| ".\\saves".to_string())
}

#[cfg(target_os = "android")]
pub fn default_save_dir() -> String {
    #[cfg(feature = "gui")]
    if let Some(dir) = bevy::window::ANDROID_APP
        .get()
        .and_then(|app| app.internal_data_path())
    {
        return dir.join("saves").to_string_lossy().into_owned();
    }
    "/data/data/com.melodiumhouse.fantasycardgame/files/saves".to_string()
}

#[cfg(not(any(target_os = "windows", target_os = "android")))]
pub fn default_save_dir() -> String {
    std::env::var("XDG_DATA_HOME")
        .map(|base| format!("{}/fantasy-card-game", base))
        .unwrap_or_else(|_| "./saves".to_string())
}

/// LAN discovery backend for the current target OS.
#[cfg(target_os = "android")]
pub fn lan_discovery_backend() -> LanDiscoveryBackend {
    LanDiscoveryBackend::AndroidNsdAndWifiDirect
}

#[cfg(not(target_os = "android"))]
pub fn lan_discovery_backend() -> LanDiscoveryBackend {
    LanDiscoveryBackend::MdnsAndUdpBroadcast
}

/// Default form factor for the current target OS.
#[cfg(target_os = "android")]
pub fn default_form_factor() -> DeviceFormFactor {
    DeviceFormFactor::Handheld
}

#[cfg(not(target_os = "android"))]
pub fn default_form_factor() -> DeviceFormFactor {
    DeviceFormFactor::DesktopWindow
}
