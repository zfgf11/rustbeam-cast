use std::path::PathBuf;

use qrcode::{Color, QrCode};
use rustbeam::{DeviceIdentity, PairingUri, PinCode, PROTOCOL_VERSION};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ClientTheme {
    pub dark_mode: bool,
    pub accent_rgb: [u8; 3],
    pub corner_radius: f32,
    pub compact_mode: bool,
}

impl Default for ClientTheme {
    fn default() -> Self {
        Self {
            dark_mode: true,
            accent_rgb: [224, 79, 38],
            corner_radius: 8.0,
            compact_mode: false,
        }
    }
}

impl ClientTheme {
    pub fn to_toml(&self) -> Result<String, toml::ser::Error> {
        toml::to_string(self)
    }

    pub fn from_toml(s: &str) -> Result<Self, toml::de::Error> {
        toml::from_str(s)
    }

    pub fn load_from_default_path() -> Self {
        let Some(home) = std::env::var_os("HOME") else {
            return Self::default();
        };
        let path = PathBuf::from(home).join(".config/vectorbeam/theme.toml");
        std::fs::read_to_string(path)
            .ok()
            .and_then(|contents| Self::from_toml(&contents).ok())
            .unwrap_or_default()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QrMatrix {
    pub size: usize,
    pub modules: Vec<bool>,
}

impl QrMatrix {
    pub fn generate(data: &str) -> Result<Self, qrcode::types::QrError> {
        let code = QrCode::new(data.as_bytes())?;
        let size = code.width();
        let mut modules = Vec::with_capacity(size * size);
        for y in 0..size {
            for x in 0..size {
                modules.push(code[(x, y)] == Color::Dark);
            }
        }
        Ok(Self { size, modules })
    }
}

pub struct PairingSession {
    pub uri_string: String,
    pub pin: PinCode,
    pub qr: QrMatrix,
}

impl PairingSession {
    pub fn generate(host: &str, port: u16, receiver_id: &str) -> Result<Self, String> {
        let pin = PinCode::generate();
        let identity = DeviceIdentity::generate();
        let uri = PairingUri {
            version: PROTOCOL_VERSION,
            host: host.to_owned(),
            port,
            receiver_id: receiver_id.to_owned(),
            pin: pin.clone(),
            pubkey: identity.public_key_bytes(),
        };
        let uri_string = uri.encode();
        let qr = QrMatrix::generate(&uri_string).map_err(|e| e.to_string())?;
        Ok(Self {
            uri_string,
            pin,
            qr,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn theme_round_trip() {
        let theme = ClientTheme {
            dark_mode: false,
            accent_rgb: [108, 92, 231],
            corner_radius: 10.0,
            compact_mode: true,
        };
        let encoded = theme.to_toml().unwrap();
        assert_eq!(ClientTheme::from_toml(&encoded).unwrap(), theme);
    }

    #[test]
    fn default_theme_uses_rusty_red_accent() {
        let theme = ClientTheme::default();
        assert!(theme.dark_mode);
        assert_eq!(theme.accent_rgb, [224, 79, 38]);
    }

    #[test]
    fn pairing_session_generates_qr() {
        let session = PairingSession::generate("127.0.0.1", 4242, "linux-desktop").unwrap();
        assert!(session.uri_string.starts_with("vb://pair?"));
        assert!(session.qr.size > 0);
    }
}
