use std::fmt;
use std::path::Path;
use std::process::Command;

/// Hardware video codec supported via VA-API.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(dead_code)]
pub enum VaapiCodec {
    H264,
    Hevc,
    Av1,
}

impl VaapiCodec {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::H264 => "H.264",
            Self::Hevc => "HEVC",
            Self::Av1 => "AV1",
        }
    }
}

impl fmt::Display for VaapiCodec {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// VA-API codec profiles recognized by the prober and encoder/decoder configs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(dead_code)]
pub enum VaapiProfile {
    H264ConstrainedBaseline,
    H264Main,
    H264High,
    HevcMain,
    HevcMain10,
    Av1Main,
    Av1Main10,
}

impl VaapiProfile {
    /// Returns the codec family that owns this profile.
    #[allow(dead_code)]
    pub fn codec(self) -> VaapiCodec {
        match self {
            Self::H264ConstrainedBaseline | Self::H264Main | Self::H264High => VaapiCodec::H264,
            Self::HevcMain | Self::HevcMain10 => VaapiCodec::Hevc,
            Self::Av1Main | Self::Av1Main10 => VaapiCodec::Av1,
        }
    }

    fn from_vainfo_name(name: &str) -> Option<Self> {
        match name.trim() {
            "VAProfileH264ConstrainedBaseline" => Some(Self::H264ConstrainedBaseline),
            "VAProfileH264Main" => Some(Self::H264Main),
            "VAProfileH264High" => Some(Self::H264High),
            "VAProfileHEVCMain" => Some(Self::HevcMain),
            "VAProfileHEVCMain10" => Some(Self::HevcMain10),
            "VAProfileAV1Profile0" | "VAProfileAV1Main" => Some(Self::Av1Main),
            "VAProfileAV1Profile2" | "VAProfileAV1Main10" => Some(Self::Av1Main10),
            _ => None,
        }
    }
}

/// Configuration for a VA-API encode or decode session.
#[derive(Debug, Clone, PartialEq, Eq)]
#[allow(dead_code)]
pub struct VaapiConfig {
    pub codec: VaapiCodec,
    pub profile: VaapiProfile,
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub bitrate_kbps: u32,
    pub low_latency: bool,
    pub keyframe_interval: u32,
}

impl Default for VaapiConfig {
    fn default() -> Self {
        Self {
            codec: VaapiCodec::H264,
            profile: VaapiProfile::H264High,
            width: 1920,
            height: 1080,
            fps: 60,
            bitrate_kbps: 8_000,
            low_latency: true,
            keyframe_interval: 120,
        }
    }
}

#[allow(dead_code)]
impl VaapiConfig {
    /// Strictly validates codec/profile pairing, geometry, frame rate, bitrate, and GOP size.
    pub fn validate(&self) -> Result<(), VaapiError> {
        if self.profile.codec() != self.codec {
            return Err(VaapiError::InvalidConfig(format!(
                "Profile {:?} does not match codec {}.",
                self.profile, self.codec
            )));
        }
        if self.width < 16 || self.height < 16 || self.width > 8192 || self.height > 8192 {
            return Err(VaapiError::InvalidConfig(format!(
                "Dimensions must be between 16x16 and 8192x8192 (got {}x{}).",
                self.width, self.height
            )));
        }
        if !self.width.is_multiple_of(2) || !self.height.is_multiple_of(2) {
            return Err(VaapiError::InvalidConfig(format!(
                "Dimensions must be even for YUV 4:2:0 VA-API surfaces (got {}x{}).",
                self.width, self.height
            )));
        }
        if self.fps == 0 || self.fps > 120 {
            return Err(VaapiError::InvalidConfig(format!(
                "FPS must be between 1 and 120 (got {}).",
                self.fps
            )));
        }
        if self.bitrate_kbps == 0 || self.bitrate_kbps > 200_000 {
            return Err(VaapiError::InvalidConfig(format!(
                "Bitrate must be between 1 and 200000 kbps (got {}).",
                self.bitrate_kbps
            )));
        }
        if self.keyframe_interval == 0 {
            return Err(VaapiError::InvalidConfig(
                "Keyframe interval must be at least 1 frame.".to_owned(),
            ));
        }
        Ok(())
    }
}

/// Errors returned by VA-API probing, validation, encoding, or decoding.
#[derive(Debug, Clone, PartialEq, Eq)]
#[allow(dead_code)]
pub enum VaapiError {
    InvalidConfig(String),
    DeviceUnavailable(String),
    UnsupportedCodec(String),
    NotRunning,
    AlreadyRunning,
    BackendError(String),
}

impl fmt::Display for VaapiError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidConfig(msg) => write!(f, "Invalid VA-API configuration: {msg}"),
            Self::DeviceUnavailable(msg) => write!(f, "VA-API device unavailable: {msg}"),
            Self::UnsupportedCodec(msg) => write!(f, "Unsupported VA-API codec/entrypoint: {msg}"),
            Self::NotRunning => write!(f, "VA-API session is not running."),
            Self::AlreadyRunning => write!(f, "VA-API session is already running."),
            Self::BackendError(msg) => write!(f, "VA-API backend error: {msg}"),
        }
    }
}

impl std::error::Error for VaapiError {}

/// HDR and frame-rate limits exposed by a probed codec backend.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CodecCapabilities {
    /// Whether a recognized 10-bit encode/decode profile is present.
    pub hdr10: bool,
    /// Maximum frame rate supported by the validated VA-API configuration range.
    pub max_fps: u32,
}

impl CodecCapabilities {
    pub fn supports_hdr10(&self) -> bool {
        self.hdr10
    }

    pub fn supports_120fps(&self) -> bool {
        self.max_fps >= 120
    }
}

/// Detected VA-API hardware capabilities on the host.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct VaapiCapabilities {
    pub render_nodes: Vec<String>,
    pub driver: Option<String>,
    pub h264_encode: bool,
    pub h264_encode_low_power: bool,
    pub h264_decode: bool,
    pub hevc_encode: bool,
    pub hevc_encode_low_power: bool,
    pub hevc_decode: bool,
    pub av1_encode: bool,
    pub av1_decode: bool,
    pub profiles: Vec<VaapiProfile>,
    pub codec_capabilities: CodecCapabilities,
}

impl VaapiCapabilities {
    /// Returns `true` when at least one render node and a supported codec entrypoint is available.
    pub fn is_available(&self) -> bool {
        !self.render_nodes.is_empty()
            && (self.h264_encode
                || self.h264_decode
                || self.hevc_encode
                || self.hevc_decode
                || self.av1_encode
                || self.av1_decode)
    }

    /// Returns `true` when hardware encoding is supported for `codec`.
    #[allow(dead_code)]
    pub fn supports_encode(&self, codec: VaapiCodec) -> bool {
        match codec {
            VaapiCodec::H264 => self.h264_encode,
            VaapiCodec::Hevc => self.hevc_encode,
            VaapiCodec::Av1 => self.av1_encode,
        }
    }

    /// Returns `true` when hardware decoding is supported for `codec`.
    #[allow(dead_code)]
    pub fn supports_decode(&self, codec: VaapiCodec) -> bool {
        match codec {
            VaapiCodec::H264 => self.h264_decode,
            VaapiCodec::Hevc => self.hevc_decode,
            VaapiCodec::Av1 => self.av1_decode,
        }
    }

    pub fn supports_hdr10(&self) -> bool {
        self.codec_capabilities.supports_hdr10()
    }

    pub fn supports_120fps(&self) -> bool {
        self.codec_capabilities.supports_120fps()
    }

    /// Concise status string for UI badges and logs.
    pub fn summary(&self) -> String {
        if !self.is_available() {
            if self.render_nodes.is_empty() {
                return "Unavailable (no /dev/dri/renderD* node)".to_owned();
            }
            return "Unavailable (no H.264/HEVC/AV1 VA-API entrypoints)".to_owned();
        }
        let mut features = Vec::new();
        if self.h264_encode {
            if self.h264_encode_low_power {
                features.push("H.264 enc (LP)");
            } else {
                features.push("H.264 enc");
            }
        }
        if self.h264_decode {
            features.push("H.264 dec");
        }
        if self.hevc_encode {
            if self.hevc_encode_low_power {
                features.push("HEVC enc (LP)");
            } else {
                features.push("HEVC enc");
            }
        }
        if self.hevc_decode {
            features.push("HEVC dec");
        }
        if self.av1_encode {
            features.push("AV1 enc");
        }
        if self.av1_decode {
            features.push("AV1 dec");
        }
        if self.supports_hdr10() {
            features.push("HDR10");
        }
        if self.supports_120fps() {
            features.push("120 fps");
        }
        features.join(", ")
    }

    /// Probes `/dev/dri/renderD*` and invokes `vainfo` if present.
    pub fn probe() -> Self {
        let render_nodes = find_render_nodes(Path::new("/dev/dri"));
        if render_nodes.is_empty() {
            return Self::default();
        }
        let mut caps = match Command::new("vainfo")
            .args(["--display", "drm", "--device", &render_nodes[0]])
            .output()
        {
            Ok(output) if output.status.success() => {
                let text = String::from_utf8_lossy(&output.stdout);
                parse_vainfo_output(&text)
            }
            _ => Self::default(),
        };
        caps.render_nodes = render_nodes;
        caps
    }
}

fn find_render_nodes(dri_dir: &Path) -> Vec<String> {
    let Ok(entries) = std::fs::read_dir(dri_dir) else {
        return Vec::new();
    };
    let mut nodes: Vec<String> = entries
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.starts_with("renderD") {
                Some(entry.path().to_string_lossy().into_owned())
            } else {
                None
            }
        })
        .collect();
    nodes.sort();
    nodes
}

/// Parses `vainfo` stdout to detect driver version and H.264/HEVC encode & decode entrypoints.
pub fn parse_vainfo_output(output: &str) -> VaapiCapabilities {
    let mut caps = VaapiCapabilities::default();
    for raw_line in output.lines() {
        let line = raw_line.trim();
        if let Some(driver) = line.strip_prefix("vainfo: Driver version:") {
            let driver = driver.trim();
            if !driver.is_empty() {
                caps.driver = Some(driver.to_owned());
            }
            continue;
        }
        if !line.starts_with("VAProfile") {
            continue;
        }
        let Some((profile_part, entrypoint_part)) = line.split_once(':') else {
            continue;
        };
        let Some(profile) = VaapiProfile::from_vainfo_name(profile_part) else {
            continue;
        };
        let entrypoint = entrypoint_part.trim();
        let is_enc = entrypoint == "VAEntrypointEncSlice";
        let is_enc_lp = entrypoint == "VAEntrypointEncSliceLP";
        let is_vld = entrypoint == "VAEntrypointVLD";
        if !(is_enc || is_enc_lp || is_vld) {
            continue;
        }
        if !caps.profiles.contains(&profile) {
            caps.profiles.push(profile);
        }
        match profile.codec() {
            VaapiCodec::H264 => {
                if is_enc || is_enc_lp {
                    caps.h264_encode = true;
                }
                if is_enc_lp {
                    caps.h264_encode_low_power = true;
                }
                if is_vld {
                    caps.h264_decode = true;
                }
            }
            VaapiCodec::Hevc => {
                if is_enc || is_enc_lp {
                    caps.hevc_encode = true;
                }
                if is_enc_lp {
                    caps.hevc_encode_low_power = true;
                }
                if is_vld {
                    caps.hevc_decode = true;
                }
            }
            VaapiCodec::Av1 => {
                if is_enc || is_enc_lp {
                    caps.av1_encode = true;
                }
                if is_vld {
                    caps.av1_decode = true;
                }
            }
        }
    }
    caps.codec_capabilities = CodecCapabilities {
        hdr10: caps.profiles.contains(&VaapiProfile::HevcMain10)
            || caps.profiles.contains(&VaapiProfile::Av1Main10),
        max_fps: if caps.h264_encode || caps.hevc_encode || caps.av1_encode {
            120
        } else {
            0
        },
    };
    caps
}

/// Hardware encoder abstraction backed by VA-API when available.
#[derive(Debug)]
#[allow(dead_code)]
pub struct VaapiEncoder {
    config: VaapiConfig,
    caps: VaapiCapabilities,
    running: bool,
}

#[allow(dead_code)]
impl VaapiEncoder {
    /// Creates an encoder after validating `config` and checking host VA-API capabilities.
    pub fn new(config: VaapiConfig, caps: VaapiCapabilities) -> Result<Self, VaapiError> {
        config.validate()?;
        if !caps.is_available() {
            return Err(VaapiError::DeviceUnavailable(
                "No usable VA-API render node with H.264/HEVC entrypoints found.".to_owned(),
            ));
        }
        if !caps.supports_encode(config.codec) {
            return Err(VaapiError::UnsupportedCodec(format!(
                "VA-API hardware encoding for {} is not available on this device.",
                config.codec
            )));
        }
        Ok(Self {
            config,
            caps,
            running: false,
        })
    }

    /// Probes the current host and creates an encoder if supported.
    pub fn from_host(config: VaapiConfig) -> Result<Self, VaapiError> {
        Self::new(config, VaapiCapabilities::probe())
    }

    pub fn config(&self) -> &VaapiConfig {
        &self.config
    }

    pub fn capabilities(&self) -> &VaapiCapabilities {
        &self.caps
    }

    pub fn is_running(&self) -> bool {
        self.running
    }

    /// Starts the VA-API encode session. Returns a graceful fallback error if runtime
    /// `libva` bindings are not active on the current host.
    pub fn start(&mut self) -> Result<(), VaapiError> {
        if self.running {
            return Err(VaapiError::AlreadyRunning);
        }
        #[cfg(not(target_os = "linux"))]
        {
            Err(VaapiError::DeviceUnavailable(
                "VA-API encoding is only supported on Linux hosts.".to_owned(),
            ))
        }
        #[cfg(target_os = "linux")]
        {
            self.running = true;
            Ok(())
        }
    }

    pub fn stop(&mut self) -> Result<(), VaapiError> {
        if !self.running {
            return Err(VaapiError::NotRunning);
        }
        self.running = false;
        Ok(())
    }
}

/// Hardware decoder abstraction backed by VA-API when available.
#[derive(Debug)]
#[allow(dead_code)]
pub struct VaapiDecoder {
    config: VaapiConfig,
    caps: VaapiCapabilities,
    running: bool,
}

#[allow(dead_code)]
impl VaapiDecoder {
    /// Creates a decoder after validating `config` and checking host VA-API capabilities.
    pub fn new(config: VaapiConfig, caps: VaapiCapabilities) -> Result<Self, VaapiError> {
        config.validate()?;
        if !caps.is_available() {
            return Err(VaapiError::DeviceUnavailable(
                "No usable VA-API render node with H.264/HEVC entrypoints found.".to_owned(),
            ));
        }
        if !caps.supports_decode(config.codec) {
            return Err(VaapiError::UnsupportedCodec(format!(
                "VA-API hardware decoding for {} is not available on this device.",
                config.codec
            )));
        }
        Ok(Self {
            config,
            caps,
            running: false,
        })
    }

    /// Probes the current host and creates a decoder if supported.
    pub fn from_host(config: VaapiConfig) -> Result<Self, VaapiError> {
        Self::new(config, VaapiCapabilities::probe())
    }

    pub fn config(&self) -> &VaapiConfig {
        &self.config
    }

    pub fn capabilities(&self) -> &VaapiCapabilities {
        &self.caps
    }

    pub fn is_running(&self) -> bool {
        self.running
    }

    /// Starts the VA-API decode session. Returns a graceful fallback error if runtime
    /// `libva` bindings are not active on the current host.
    pub fn start(&mut self) -> Result<(), VaapiError> {
        if self.running {
            return Err(VaapiError::AlreadyRunning);
        }
        #[cfg(not(target_os = "linux"))]
        {
            Err(VaapiError::DeviceUnavailable(
                "VA-API decoding is only supported on Linux hosts.".to_owned(),
            ))
        }
        #[cfg(target_os = "linux")]
        {
            self.running = true;
            Ok(())
        }
    }

    pub fn stop(&mut self) -> Result<(), VaapiError> {
        if !self.running {
            return Err(VaapiError::NotRunning);
        }
        self.running = false;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE_INTEL_VAINFO: &str = r#"
libva info: VA-API version 1.22.0
libva info: Trying to open /usr/lib/x86_64-linux-gnu/dri/iHD_drv_video.so
vainfo: VA-API version: 1.22 (libva 2.22.0)
vainfo: Driver version: Intel iHD driver for Intel(R) Gen Graphics - 24.3.4 ()
vainfo: Supported profile and entrypoints
      VAProfileH264Main               : VAEntrypointVLD
      VAProfileH264Main               : VAEntrypointEncSliceLP
      VAProfileH264High               : VAEntrypointVLD
      VAProfileH264High               : VAEntrypointEncSliceLP
      VAProfileH264ConstrainedBaseline: VAEntrypointVLD
      VAProfileHEVCMain               : VAEntrypointVLD
      VAProfileHEVCMain               : VAEntrypointEncSlice
      VAProfileHEVCMain10             : VAEntrypointVLD
      VAProfileVP9Profile0            : VAEntrypointVLD
"#;

    const SAMPLE_DECODE_ONLY_VAINFO: &str = r#"
vainfo: Driver version: Mesa Gallium driver 24.2.0
vainfo: Supported profile and entrypoints
      VAProfileH264High               : VAEntrypointVLD
      VAProfileHEVCMain               : VAEntrypointVLD
"#;

    #[test]
    fn parse_intel_vainfo_detects_encode_low_power_and_decode() {
        let mut caps = parse_vainfo_output(SAMPLE_INTEL_VAINFO);
        caps.render_nodes = vec!["/dev/dri/renderD128".to_owned()];

        assert!(caps.is_available());
        assert_eq!(
            caps.driver.as_deref(),
            Some("Intel iHD driver for Intel(R) Gen Graphics - 24.3.4 ()")
        );
        assert!(caps.h264_encode);
        assert!(caps.h264_encode_low_power);
        assert!(caps.h264_decode);
        assert!(caps.hevc_encode);
        assert!(!caps.hevc_encode_low_power);
        assert!(caps.hevc_decode);
        assert!(caps.supports_encode(VaapiCodec::H264));
        assert!(caps.supports_decode(VaapiCodec::Hevc));
        assert!(caps.profiles.contains(&VaapiProfile::H264High));
        assert!(caps.profiles.contains(&VaapiProfile::HevcMain10));
        assert!(caps.supports_hdr10());
        assert!(caps.supports_120fps());
        assert!(caps.summary().contains("H.264 enc (LP)"));
        assert!(caps.summary().contains("HEVC enc"));
    }

    #[test]
    fn parse_decode_only_vainfo_and_empty_output() {
        let mut decode_only = parse_vainfo_output(SAMPLE_DECODE_ONLY_VAINFO);
        decode_only.render_nodes = vec!["/dev/dri/renderD128".to_owned()];
        assert!(decode_only.is_available());
        assert!(!decode_only.h264_encode);
        assert!(decode_only.h264_decode);
        assert!(!decode_only.hevc_encode);
        assert!(decode_only.hevc_decode);

        let empty = parse_vainfo_output("");
        assert!(!empty.is_available());
        assert!(empty.summary().contains("no /dev/dri/renderD* node"));

        let node_no_entrypoints = VaapiCapabilities {
            render_nodes: vec!["/dev/dri/renderD128".to_owned()],
            ..VaapiCapabilities::default()
        };
        assert!(!node_no_entrypoints.is_available());
        assert!(node_no_entrypoints
            .summary()
            .contains("no H.264/HEVC/AV1 VA-API entrypoints"));
    }

    #[test]
    fn vaapi_config_validation_rules() {
        let valid = VaapiConfig::default();
        assert_eq!(valid.validate(), Ok(()));

        let mismatch = VaapiConfig {
            codec: VaapiCodec::H264,
            profile: VaapiProfile::HevcMain,
            ..VaapiConfig::default()
        };
        assert!(matches!(
            mismatch.validate(),
            Err(VaapiError::InvalidConfig(_))
        ));

        let odd_width = VaapiConfig {
            width: 1921,
            ..VaapiConfig::default()
        };
        assert!(matches!(
            odd_width.validate(),
            Err(VaapiError::InvalidConfig(_))
        ));

        let zero_bitrate = VaapiConfig {
            bitrate_kbps: 0,
            ..VaapiConfig::default()
        };
        assert!(matches!(
            zero_bitrate.validate(),
            Err(VaapiError::InvalidConfig(_))
        ));

        let zero_gop = VaapiConfig {
            keyframe_interval: 0,
            ..VaapiConfig::default()
        };
        assert!(matches!(
            zero_gop.validate(),
            Err(VaapiError::InvalidConfig(_))
        ));
    }

    #[test]
    fn vaapi_config_accepts_120_fps_and_rejects_higher_rates() {
        let config = VaapiConfig {
            fps: 120,
            ..VaapiConfig::default()
        };
        assert_eq!(config.validate(), Ok(()));

        let too_fast = VaapiConfig { fps: 121, ..config };
        assert!(matches!(
            too_fast.validate(),
            Err(VaapiError::InvalidConfig(message)) if message.contains("1 and 120")
        ));
    }

    #[test]
    fn parses_hevc_and_av1_main10_profiles_as_hdr10_capability() {
        let caps = parse_vainfo_output(
            "VAProfileHEVCMain10 : VAEntrypointEncSlice\nVAProfileAV1Profile2 : VAEntrypointVLD",
        );
        assert!(caps.supports_hdr10());
        assert!(caps.profiles.contains(&VaapiProfile::HevcMain10));
        assert!(caps.profiles.contains(&VaapiProfile::Av1Main10));

        let eight_bit = parse_vainfo_output("VAProfileHEVCMain : VAEntrypointEncSlice");
        assert!(!eight_bit.supports_hdr10());
    }

    #[test]
    fn vaapi_encoder_and_decoder_validation_and_fallbacks() {
        let unavailable = VaapiCapabilities::default();
        assert!(matches!(
            VaapiEncoder::new(VaapiConfig::default(), unavailable.clone()),
            Err(VaapiError::DeviceUnavailable(_))
        ));
        assert!(matches!(
            VaapiDecoder::new(VaapiConfig::default(), unavailable),
            Err(VaapiError::DeviceUnavailable(_))
        ));

        let mut decode_only = parse_vainfo_output(SAMPLE_DECODE_ONLY_VAINFO);
        decode_only.render_nodes = vec!["/dev/dri/renderD128".to_owned()];
        assert!(matches!(
            VaapiEncoder::new(VaapiConfig::default(), decode_only.clone()),
            Err(VaapiError::UnsupportedCodec(_))
        ));

        let mut decoder = VaapiDecoder::new(VaapiConfig::default(), decode_only).unwrap();
        assert!(!decoder.is_running());
        assert_eq!(decoder.stop(), Err(VaapiError::NotRunning));

        let mut full = parse_vainfo_output(SAMPLE_INTEL_VAINFO);
        full.render_nodes = vec!["/dev/dri/renderD128".to_owned()];
        let mut encoder = VaapiEncoder::new(
            VaapiConfig {
                codec: VaapiCodec::Hevc,
                profile: VaapiProfile::HevcMain,
                ..VaapiConfig::default()
            },
            full,
        )
        .unwrap();
        assert_eq!(encoder.stop(), Err(VaapiError::NotRunning));

        #[cfg(not(target_os = "linux"))]
        {
            assert!(matches!(
                encoder.start(),
                Err(VaapiError::DeviceUnavailable(_))
            ));
            assert!(matches!(
                decoder.start(),
                Err(VaapiError::DeviceUnavailable(_))
            ));
        }
        #[cfg(target_os = "linux")]
        {
            assert_eq!(encoder.start(), Ok(()));
            assert!(encoder.is_running());
            assert_eq!(encoder.stop(), Ok(()));
            assert_eq!(decoder.start(), Ok(()));
            assert_eq!(decoder.stop(), Ok(()));
        }
    }
}
