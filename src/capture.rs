use std::fmt;
use std::path::Path;

/// Available screen capture backend kinds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CaptureBackendKind {
    PortalPipeWire,
    Stub,
}

impl CaptureBackendKind {
    /// Short human-readable label for UI display and diagnostics.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::PortalPipeWire => "xdg-desktop-portal / PipeWire",
            Self::Stub => "Stub (Non-Wayland)",
        }
    }
}

impl fmt::Display for CaptureBackendKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Cursor handling mode requested from `org.freedesktop.portal.ScreenCast`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[allow(dead_code)]
pub enum PortalCursorMode {
    Hidden,
    #[default]
    Embedded,
    Metadata,
}

/// Source type requested from `org.freedesktop.portal.ScreenCast`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[allow(dead_code)]
pub enum PortalSourceType {
    Monitor,
    Window,
    #[default]
    MonitorOrWindow,
}

/// Extended configuration for the XDG Desktop Portal + PipeWire backend.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[allow(dead_code)]
pub struct PortalPipeWireConfig {
    pub capture: CaptureConfig,
    pub cursor_mode: PortalCursorMode,
    pub source_type: PortalSourceType,
    pub restore_token: Option<String>,
}

#[allow(dead_code)]
impl PortalPipeWireConfig {
    /// Validates both base capture settings and portal-specific fields.
    pub fn validate(&self) -> Result<(), CaptureError> {
        self.capture.validate()?;
        if let Some(token) = &self.restore_token {
            if token.trim().is_empty() {
                return Err(CaptureError::InvalidConfig(
                    "Portal restore token must not be empty or whitespace.".to_owned(),
                ));
            }
        }
        Ok(())
    }
}

/// Result of probing the host for Wayland, PipeWire, and `xdg-desktop-portal` readiness.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PortalPipeWireProbe {
    pub backend: CaptureBackendKind,
    pub wayland_display: bool,
    pub xdg_session_wayland: bool,
    pub pipewire_socket: bool,
    pub portal_binary: bool,
}

impl PortalPipeWireProbe {
    /// Builds a probe result from already-inspected environment facts.
    pub fn from_env(
        wayland_display: Option<&str>,
        xdg_session_type: Option<&str>,
        pipewire_socket: bool,
        portal_binary: bool,
    ) -> Self {
        let has_wayland_display = wayland_display.is_some_and(|v| !v.trim().is_empty());
        let is_wayland_session =
            xdg_session_type.is_some_and(|v| v.trim().eq_ignore_ascii_case("wayland"));
        let ready = (has_wayland_display || is_wayland_session) && pipewire_socket && portal_binary;
        Self {
            backend: if ready {
                CaptureBackendKind::PortalPipeWire
            } else {
                CaptureBackendKind::Stub
            },
            wayland_display: has_wayland_display,
            xdg_session_wayland: is_wayland_session,
            pipewire_socket,
            portal_binary,
        }
    }

    /// Returns `true` when a Wayland session is detected.
    pub fn is_wayland_session(&self) -> bool {
        self.wayland_display || self.xdg_session_wayland
    }

    /// Returns `true` when Wayland, PipeWire socket, and `xdg-desktop-portal` are all available.
    pub fn is_ready(&self) -> bool {
        self.is_wayland_session() && self.pipewire_socket && self.portal_binary
    }

    /// Short status summary suitable for UI or log output.
    pub fn summary(&self) -> String {
        if self.is_ready() {
            "Portal + PipeWire ready".to_owned()
        } else {
            let mut missing = Vec::new();
            if !self.is_wayland_session() {
                missing.push("Wayland session");
            }
            if !self.pipewire_socket {
                missing.push("PipeWire socket");
            }
            if !self.portal_binary {
                missing.push("xdg-desktop-portal");
            }
            format!("Unavailable (missing: {})", missing.join(", "))
        }
    }
}

fn detect_pipewire_socket() -> bool {
    let runtime_dir =
        std::env::var_os("PIPEWIRE_RUNTIME_DIR").or_else(|| std::env::var_os("XDG_RUNTIME_DIR"));
    if let Some(dir) = runtime_dir {
        let socket_name =
            std::env::var("PIPEWIRE_REMOTE").unwrap_or_else(|_| "pipewire-0".to_owned());
        if Path::new(&dir).join(socket_name).exists() {
            return true;
        }
    }
    false
}

fn detect_portal_binary() -> bool {
    const KNOWN_PATHS: &[&str] = &[
        "/usr/libexec/xdg-desktop-portal",
        "/usr/lib/xdg-desktop-portal",
        "/usr/bin/xdg-desktop-portal",
    ];
    if KNOWN_PATHS.iter().any(|p| Path::new(p).exists()) {
        return true;
    }
    if let Some(path_var) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&path_var) {
            if dir.join("xdg-desktop-portal").exists() {
                return true;
            }
        }
    }
    false
}

/// Probes the current environment for Wayland / PipeWire / `xdg-desktop-portal` support.
pub fn probe_portal_pipewire() -> PortalPipeWireProbe {
    let wayland_display = std::env::var("WAYLAND_DISPLAY").ok();
    let xdg_session_type = std::env::var("XDG_SESSION_TYPE").ok();
    PortalPipeWireProbe::from_env(
        wayland_display.as_deref(),
        xdg_session_type.as_deref(),
        detect_pipewire_socket(),
        detect_portal_binary(),
    )
}

/// Lifecycle state for [`PortalPipeWireCapturer`].
#[derive(Debug, Clone, PartialEq, Eq)]
#[allow(dead_code)]
pub enum PortalPipeWireState {
    Idle,
    Negotiating,
    Streaming { node_id: u32 },
    Stopped,
    Error(String),
}

/// Capturer facade for `org.freedesktop.portal.ScreenCast` + PipeWire sessions.
#[derive(Debug)]
#[allow(dead_code)]
pub struct PortalPipeWireCapturer {
    portal_config: PortalPipeWireConfig,
    state: PortalPipeWireState,
    probe: PortalPipeWireProbe,
}

#[allow(dead_code)]
impl PortalPipeWireCapturer {
    /// Creates a new capturer by probing the current host environment.
    pub fn new(config: PortalPipeWireConfig) -> Self {
        Self::with_probe(config, probe_portal_pipewire())
    }

    /// Creates a new capturer with an explicit probe result (useful for tests).
    pub fn with_probe(config: PortalPipeWireConfig, probe: PortalPipeWireProbe) -> Self {
        Self {
            portal_config: config,
            state: PortalPipeWireState::Idle,
            probe,
        }
    }

    /// Returns the current lifecycle state.
    pub fn state(&self) -> &PortalPipeWireState {
        &self.state
    }

    /// Returns the active portal configuration.
    pub fn portal_config(&self) -> &PortalPipeWireConfig {
        &self.portal_config
    }

    /// Returns the current restore token, if configured.
    pub fn restore_token(&self) -> Option<&str> {
        self.portal_config.restore_token.as_deref()
    }

    /// Returns the host environment probe used by this capturer.
    pub fn probe(&self) -> &PortalPipeWireProbe {
        &self.probe
    }
}

impl WaylandCapturer for PortalPipeWireCapturer {
    fn backend_name(&self) -> &'static str {
        "Wayland / PipeWire (XDG Portal)"
    }

    fn backend_kind(&self) -> CaptureBackendKind {
        CaptureBackendKind::PortalPipeWire
    }

    fn is_supported(&self) -> bool {
        self.probe.is_ready()
    }

    fn is_running(&self) -> bool {
        matches!(self.state, PortalPipeWireState::Streaming { .. })
    }

    fn start(&mut self, config: CaptureConfig) -> Result<(), CaptureError> {
        if self.is_running() {
            return Err(CaptureError::AlreadyRunning);
        }
        config.validate()?;
        let mut next_cfg = self.portal_config.clone();
        next_cfg.capture = config;
        next_cfg.validate()?;

        self.state = PortalPipeWireState::Negotiating;
        if !self.probe.is_wayland_session() {
            let msg = "Wayland session not detected (WAYLAND_DISPLAY / XDG_SESSION_TYPE=wayland)."
                .to_owned();
            self.state = PortalPipeWireState::Error(msg.clone());
            return Err(CaptureError::UnsupportedPlatform(msg));
        }
        if !self.probe.portal_binary {
            let msg = "xdg-desktop-portal binary not found on host.".to_owned();
            self.state = PortalPipeWireState::Error(msg.clone());
            return Err(CaptureError::PortalUnavailable(msg));
        }
        if !self.probe.pipewire_socket {
            let msg =
                "PipeWire socket not found in XDG_RUNTIME_DIR / PIPEWIRE_RUNTIME_DIR.".to_owned();
            self.state = PortalPipeWireState::Error(msg.clone());
            return Err(CaptureError::StreamError(msg));
        }

        self.portal_config = next_cfg;
        let msg = if cfg!(target_os = "linux") {
            "Portal/PipeWire D-Bus negotiation succeeded probe, but active libpipewire stream consumer is not connected."
        } else {
            "xdg-desktop-portal / PipeWire capture is only supported on Linux Wayland hosts."
        };
        self.state = PortalPipeWireState::Error(msg.to_owned());
        Err(if cfg!(target_os = "linux") {
            CaptureError::StreamError(msg.to_owned())
        } else {
            CaptureError::UnsupportedPlatform(msg.to_owned())
        })
    }

    fn stop(&mut self) -> Result<(), CaptureError> {
        if !self.is_running() {
            return Err(CaptureError::NotRunning);
        }
        self.state = PortalPipeWireState::Stopped;
        Ok(())
    }

    fn next_frame(&mut self) -> Result<Option<CapturedFrame>, CaptureError> {
        if !self.is_running() {
            return Err(CaptureError::NotRunning);
        }
        Ok(None)
    }
}

/// Configuration for a Wayland / PipeWire screen capture session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CaptureConfig {
    /// Target capture width in pixels.
    pub width: u32,
    /// Target capture height in pixels.
    pub height: u32,
    /// Target frame rate in frames per second.
    pub fps: u32,
    /// Whether the mouse cursor should be included in captured frames.
    pub include_cursor: bool,
    /// Whether to request a virtual/extended display source when supported.
    pub extend_display: bool,
}

impl Default for CaptureConfig {
    fn default() -> Self {
        Self {
            width: 1920,
            height: 1080,
            fps: 60,
            include_cursor: true,
            extend_display: false,
        }
    }
}

impl CaptureConfig {
    /// Validates capture dimensions and frame rate.
    pub fn validate(&self) -> Result<(), CaptureError> {
        if self.width == 0 || self.height == 0 {
            return Err(CaptureError::InvalidConfig(
                "Capture width and height must be greater than zero.".to_owned(),
            ));
        }
        if self.fps == 0 || self.fps > 240 {
            return Err(CaptureError::InvalidConfig(format!(
                "Capture FPS must be between 1 and 240 (got {}).",
                self.fps
            )));
        }
        Ok(())
    }
}

/// A single captured video frame ready for encoding or transport.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CapturedFrame {
    pub width: u32,
    pub height: u32,
    pub timestamp_us: u64,
    pub keyframe: bool,
    pub data: Vec<u8>,
}

/// Errors produced by screen capture backends.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub enum CaptureError {
    InvalidConfig(String),
    UnsupportedPlatform(String),
    PortalUnavailable(String),
    PermissionDenied(String),
    StreamError(String),
    NotRunning,
    AlreadyRunning,
}

impl fmt::Display for CaptureError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidConfig(msg) => write!(f, "Invalid capture configuration: {msg}"),
            Self::UnsupportedPlatform(msg) => write!(f, "Unsupported platform: {msg}"),
            Self::PortalUnavailable(msg) => write!(f, "XDG ScreenCast portal unavailable: {msg}"),
            Self::PermissionDenied(msg) => write!(f, "Screen capture permission denied: {msg}"),
            Self::StreamError(msg) => write!(f, "PipeWire stream error: {msg}"),
            Self::NotRunning => write!(f, "Screen capture is not running."),
            Self::AlreadyRunning => write!(f, "Screen capture is already running."),
        }
    }
}

impl std::error::Error for CaptureError {}

/// Cross-platform abstraction for Wayland / PipeWire screen capture.
pub trait WaylandCapturer: Send {
    /// Human-readable name of the active capture backend.
    fn backend_name(&self) -> &'static str;

    /// Kind of capture backend implemented by this capturer.
    #[allow(dead_code)]
    fn backend_kind(&self) -> CaptureBackendKind;

    /// Returns `true` when this backend can capture real frames on the current host.
    fn is_supported(&self) -> bool;

    /// Returns `true` while a capture session is active.
    fn is_running(&self) -> bool;

    /// Starts capturing frames using `config`.
    fn start(&mut self, config: CaptureConfig) -> Result<(), CaptureError>;

    /// Stops the active capture session.
    fn stop(&mut self) -> Result<(), CaptureError>;

    /// Polls for the next captured frame without blocking indefinitely.
    fn next_frame(&mut self) -> Result<Option<CapturedFrame>, CaptureError>;
}

/// Cross-platform stub capturer used on non-Linux hosts and in unit tests.
#[derive(Debug, Default)]
#[allow(dead_code)]
pub struct StubWaylandCapturer {
    running: bool,
    config: Option<CaptureConfig>,
}

#[allow(dead_code)]
impl StubWaylandCapturer {
    /// Creates a new idle stub capturer.
    pub fn new() -> Self {
        Self::default()
    }

    /// Returns the configuration from the most recent `start` call, if any.
    #[cfg(test)]
    pub fn active_config(&self) -> Option<&CaptureConfig> {
        self.config.as_ref()
    }
}

impl WaylandCapturer for StubWaylandCapturer {
    fn backend_name(&self) -> &'static str {
        "Stub (Non-Wayland)"
    }

    fn backend_kind(&self) -> CaptureBackendKind {
        CaptureBackendKind::Stub
    }

    fn is_supported(&self) -> bool {
        false
    }

    fn is_running(&self) -> bool {
        self.running
    }

    fn start(&mut self, config: CaptureConfig) -> Result<(), CaptureError> {
        if self.running {
            return Err(CaptureError::AlreadyRunning);
        }
        config.validate()?;
        self.config = Some(config);
        self.running = true;
        Ok(())
    }

    fn stop(&mut self) -> Result<(), CaptureError> {
        if !self.running {
            return Err(CaptureError::NotRunning);
        }
        self.running = false;
        self.config = None;
        Ok(())
    }

    fn next_frame(&mut self) -> Result<Option<CapturedFrame>, CaptureError> {
        if !self.running {
            return Err(CaptureError::NotRunning);
        }
        Ok(None)
    }
}

/// Creates the platform-appropriate [`WaylandCapturer`] implementation.
pub fn create_capturer() -> Box<dyn WaylandCapturer> {
    #[cfg(target_os = "linux")]
    {
        Box::new(linux::LinuxWaylandCapturer::new())
    }
    #[cfg(not(target_os = "linux"))]
    {
        Box::new(StubWaylandCapturer::new())
    }
}

#[cfg(target_os = "linux")]
mod linux {
    use std::os::fd::OwnedFd;

    use ashpd::desktop::screencast::{
        CursorMode, Screencast, SelectSourcesOptions, SourceType, StartCastOptions,
    };
    use ashpd::desktop::{PersistMode, Session};

    use super::{
        CaptureBackendKind, CaptureConfig, CaptureError, CapturedFrame, WaylandCapturer,
    };

    struct PortalSessionState {
        _runtime: tokio::runtime::Runtime,
        _session: Session<Screencast>,
        pipewire_fd: OwnedFd,
        node_id: u32,
        dimensions: Option<(i32, i32)>,
    }

    /// Linux Wayland screen capturer backed by `org.freedesktop.portal.ScreenCast`
    /// and a PipeWire stream scaffold.
    pub struct LinuxWaylandCapturer {
        config: Option<CaptureConfig>,
        portal: Option<PortalSessionState>,
    }

    impl LinuxWaylandCapturer {
        pub fn new() -> Self {
            Self {
                config: None,
                portal: None,
            }
        }

        fn open_portal_session(config: &CaptureConfig) -> Result<PortalSessionState, CaptureError> {
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .map_err(|err| {
                    CaptureError::PortalUnavailable(format!(
                        "Failed to create tokio runtime for portal D-Bus calls: {err}"
                    ))
                })?;

            let (session, pipewire_fd, node_id, dimensions) = runtime.block_on(async {
                let proxy = Screencast::new().await.map_err(|err| {
                    CaptureError::PortalUnavailable(format!(
                        "Failed to connect to org.freedesktop.portal.ScreenCast: {err}"
                    ))
                })?;

                let session = proxy
                    .create_session(Default::default())
                    .await
                    .map_err(|err| {
                        CaptureError::PortalUnavailable(format!(
                            "Failed to create ScreenCast portal session: {err}"
                        ))
                    })?;

                let sources = if config.extend_display {
                    SourceType::MONITOR | SourceType::VIRTUAL
                } else {
                    SourceType::MONITOR | SourceType::WINDOW
                };
                let cursor_mode = if config.include_cursor {
                    CursorMode::EMBEDDED
                } else {
                    CursorMode::HIDDEN
                };

                proxy
                    .select_sources(
                        &session,
                        SelectSourcesOptions::default()
                            .set_cursor_mode(cursor_mode)
                            .set_sources(sources)
                            .set_multiple(false)
                            .set_persist_mode(PersistMode::DoNot),
                    )
                    .await
                    .map_err(|err| {
                        CaptureError::PortalUnavailable(format!(
                            "Failed to select ScreenCast sources: {err}"
                        ))
                    })?;

                let response = proxy
                    .start(&session, None, StartCastOptions::default())
                    .await
                    .map_err(|err| {
                        CaptureError::PermissionDenied(format!(
                            "ScreenCast portal start failed or was cancelled: {err}"
                        ))
                    })?
                    .response()
                    .map_err(|err| {
                        CaptureError::PermissionDenied(format!(
                            "ScreenCast portal returned an error response: {err}"
                        ))
                    })?;

                let stream = response.streams().first().ok_or_else(|| {
                    CaptureError::StreamError(
                        "ScreenCast portal returned no PipeWire streams.".to_owned(),
                    )
                })?;

                let node_id = stream.pipe_wire_node_id();
                let dimensions = stream.size();

                let pipewire_fd = proxy
                    .open_pipe_wire_remote(&session, Default::default())
                    .await
                    .map_err(|err| {
                        CaptureError::StreamError(format!(
                            "Failed to open PipeWire remote FD: {err}"
                        ))
                    })?;

                Ok((session, pipewire_fd, node_id, dimensions))
            })?;

            Ok(PortalSessionState {
                _runtime: runtime,
                _session: session,
                pipewire_fd,
                node_id,
                dimensions,
            })
        }
    }

    impl WaylandCapturer for LinuxWaylandCapturer {
        fn backend_name(&self) -> &'static str {
            "Wayland / PipeWire (XDG Portal)"
        }

        fn backend_kind(&self) -> CaptureBackendKind {
            CaptureBackendKind::PortalPipeWire
        }

        fn is_supported(&self) -> bool {
            std::env::var_os("WAYLAND_DISPLAY").is_some()
                || std::env::var("XDG_SESSION_TYPE")
                    .is_ok_and(|value| value.eq_ignore_ascii_case("wayland"))
        }

        fn is_running(&self) -> bool {
            self.portal.is_some()
        }

        fn start(&mut self, config: CaptureConfig) -> Result<(), CaptureError> {
            if self.portal.is_some() {
                return Err(CaptureError::AlreadyRunning);
            }
            config.validate()?;
            if !self.is_supported() {
                return Err(CaptureError::UnsupportedPlatform(
                    "Wayland session not detected (WAYLAND_DISPLAY / XDG_SESSION_TYPE=wayland)."
                        .to_owned(),
                ));
            }
            let portal_state = Self::open_portal_session(&config)?;
            let _ = (
                &portal_state.pipewire_fd,
                portal_state.node_id,
                portal_state.dimensions,
            );
            self.portal = Some(portal_state);
            self.config = Some(config);
            Ok(())
        }

        fn stop(&mut self) -> Result<(), CaptureError> {
            if self.portal.is_none() {
                return Err(CaptureError::NotRunning);
            }
            self.portal = None;
            self.config = None;
            Ok(())
        }

        fn next_frame(&mut self) -> Result<Option<CapturedFrame>, CaptureError> {
            if self.portal.is_none() {
                return Err(CaptureError::NotRunning);
            }
            // PipeWire stream frame dequeue scaffold:
            // `portal.pipewire_fd` and `portal.node_id` are ready to attach to a
            // `pw_stream` consumer loop when libpipewire bindings are enabled.
            Ok(None)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn capture_config_default_is_valid() {
        let config = CaptureConfig::default();
        assert_eq!(config.width, 1920);
        assert_eq!(config.height, 1080);
        assert_eq!(config.fps, 60);
        assert!(config.include_cursor);
        assert!(!config.extend_display);
        assert_eq!(config.validate(), Ok(()));
    }

    #[test]
    fn capture_config_rejects_invalid_dimensions_and_fps() {
        let zero_width = CaptureConfig {
            width: 0,
            ..CaptureConfig::default()
        };
        assert!(matches!(
            zero_width.validate(),
            Err(CaptureError::InvalidConfig(_))
        ));

        let zero_height = CaptureConfig {
            height: 0,
            ..CaptureConfig::default()
        };
        assert!(matches!(
            zero_height.validate(),
            Err(CaptureError::InvalidConfig(_))
        ));

        let zero_fps = CaptureConfig {
            fps: 0,
            ..CaptureConfig::default()
        };
        assert!(matches!(
            zero_fps.validate(),
            Err(CaptureError::InvalidConfig(_))
        ));

        let excessive_fps = CaptureConfig {
            fps: 300,
            ..CaptureConfig::default()
        };
        assert!(matches!(
            excessive_fps.validate(),
            Err(CaptureError::InvalidConfig(_))
        ));
    }

    #[test]
    fn stub_capturer_lifecycle_and_errors() {
        let mut capturer = StubWaylandCapturer::new();
        assert!(!capturer.is_supported());
        assert!(!capturer.is_running());
        assert_eq!(capturer.stop(), Err(CaptureError::NotRunning));
        assert_eq!(capturer.next_frame(), Err(CaptureError::NotRunning));

        let config = CaptureConfig {
            width: 1280,
            height: 720,
            fps: 30,
            include_cursor: false,
            extend_display: true,
        };
        assert_eq!(capturer.start(config.clone()), Ok(()));
        assert!(capturer.is_running());
        assert_eq!(capturer.active_config(), Some(&config));
        assert_eq!(
            capturer.start(CaptureConfig::default()),
            Err(CaptureError::AlreadyRunning)
        );
        assert_eq!(capturer.next_frame(), Ok(None));

        assert_eq!(capturer.stop(), Ok(()));
        assert!(!capturer.is_running());
        assert_eq!(capturer.active_config(), None);
        assert_eq!(capturer.next_frame(), Err(CaptureError::NotRunning));
    }

    #[test]
    fn stub_capturer_rejects_invalid_config() {
        let mut capturer = StubWaylandCapturer::new();
        let invalid = CaptureConfig {
            width: 0,
            ..CaptureConfig::default()
        };
        assert!(matches!(
            capturer.start(invalid),
            Err(CaptureError::InvalidConfig(_))
        ));
        assert!(!capturer.is_running());
    }

    #[test]
    fn create_capturer_returns_backend() {
        let capturer = create_capturer();
        assert!(!capturer.backend_name().is_empty());
        assert!(!capturer.is_running());
    }

    #[test]
    fn portal_pipewire_probe_from_env_matrix() {
        let ready = PortalPipeWireProbe::from_env(Some("wayland-0"), Some("wayland"), true, true);
        assert_eq!(ready.backend, CaptureBackendKind::PortalPipeWire);
        assert!(ready.is_wayland_session());
        assert!(ready.is_ready());
        assert_eq!(ready.summary(), "Portal + PipeWire ready");

        let xdg_only = PortalPipeWireProbe::from_env(None, Some("Wayland"), true, true);
        assert!(xdg_only.is_wayland_session());
        assert!(xdg_only.is_ready());

        let missing_socket =
            PortalPipeWireProbe::from_env(Some("wayland-1"), Some("wayland"), false, true);
        assert_eq!(missing_socket.backend, CaptureBackendKind::Stub);
        assert!(!missing_socket.is_ready());
        assert!(missing_socket.summary().contains("PipeWire socket"));

        let x11 = PortalPipeWireProbe::from_env(None, Some("x11"), true, true);
        assert!(!x11.is_wayland_session());
        assert!(!x11.is_ready());
        assert!(x11.summary().contains("Wayland session"));

        let missing_all = PortalPipeWireProbe::from_env(Some("  "), None, false, false);
        assert!(!missing_all.wayland_display);
        assert!(!missing_all.is_ready());
        assert!(missing_all.summary().contains("xdg-desktop-portal"));
    }

    #[test]
    fn portal_pipewire_config_validation() {
        let mut cfg = PortalPipeWireConfig::default();
        assert_eq!(cfg.cursor_mode, PortalCursorMode::Embedded);
        assert_eq!(cfg.source_type, PortalSourceType::MonitorOrWindow);
        assert_eq!(cfg.validate(), Ok(()));

        cfg.restore_token = Some("   ".to_owned());
        assert!(matches!(
            cfg.validate(),
            Err(CaptureError::InvalidConfig(_))
        ));

        cfg.restore_token = Some("tok_abc123".to_owned());
        assert_eq!(cfg.validate(), Ok(()));
    }

    #[test]
    fn portal_pipewire_capturer_state_machine() {
        let no_wayland = PortalPipeWireProbe::from_env(None, Some("x11"), true, true);
        let mut cap =
            PortalPipeWireCapturer::with_probe(PortalPipeWireConfig::default(), no_wayland);
        assert_eq!(cap.backend_kind(), CaptureBackendKind::PortalPipeWire);
        assert_eq!(cap.state(), &PortalPipeWireState::Idle);
        assert!(!cap.is_supported());
        assert!(!cap.is_running());
        assert_eq!(cap.stop(), Err(CaptureError::NotRunning));
        assert_eq!(cap.next_frame(), Err(CaptureError::NotRunning));
        assert!(matches!(
            cap.start(CaptureConfig::default()),
            Err(CaptureError::UnsupportedPlatform(_))
        ));
        assert!(matches!(cap.state(), PortalPipeWireState::Error(_)));

        let no_portal =
            PortalPipeWireProbe::from_env(Some("wayland-0"), Some("wayland"), true, false);
        let mut cap =
            PortalPipeWireCapturer::with_probe(PortalPipeWireConfig::default(), no_portal);
        assert!(matches!(
            cap.start(CaptureConfig::default()),
            Err(CaptureError::PortalUnavailable(_))
        ));

        let no_pw = PortalPipeWireProbe::from_env(Some("wayland-0"), Some("wayland"), false, true);
        let mut cap = PortalPipeWireCapturer::with_probe(PortalPipeWireConfig::default(), no_pw);
        assert!(matches!(
            cap.start(CaptureConfig::default()),
            Err(CaptureError::StreamError(_))
        ));

        let ready = PortalPipeWireProbe::from_env(Some("wayland-0"), Some("wayland"), true, true);
        let mut cap = PortalPipeWireCapturer::with_probe(
            PortalPipeWireConfig {
                restore_token: Some("restore-1".to_owned()),
                ..PortalPipeWireConfig::default()
            },
            ready,
        );
        assert!(cap.is_supported());
        assert_eq!(cap.restore_token(), Some("restore-1"));
        assert!(cap.start(CaptureConfig::default()).is_err());
        assert!(matches!(cap.state(), PortalPipeWireState::Error(_)));
    }
}
