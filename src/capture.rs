use std::fmt;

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

    use super::{CaptureConfig, CaptureError, CapturedFrame, WaylandCapturer};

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
}
