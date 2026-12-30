use crate::policy::is_youtube_video_url;

pub const ORIENTATION_UNSPECIFIED: i32 = -1;
pub const ORIENTATION_SENSOR_LANDSCAPE: i32 = 6;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FullscreenMode {
    None,
    CustomView,
    Faux,
}

#[derive(Debug, Clone, Copy)]
pub struct OrientationController {
    mode: FullscreenMode,
    locked: bool,
}

impl Default for OrientationController {
    fn default() -> Self {
        Self {
            mode: FullscreenMode::None,
            locked: false,
        }
    }
}

impl OrientationController {
    pub fn new() -> Self {
        Self::default()
    }

    /// Always reset to unlocked/unspecified on cold launch or new intent.
    pub fn on_create(&mut self) -> i32 {
        self.mode = FullscreenMode::None;
        self.locked = false;
        ORIENTATION_UNSPECIFIED
    }

    pub fn on_new_intent(&mut self) -> i32 {
        self.mode = FullscreenMode::None;
        self.locked = false;
        ORIENTATION_UNSPECIFIED
    }

    pub fn enter_custom_fullscreen(&mut self) -> i32 {
        self.mode = FullscreenMode::CustomView;
        self.locked = true;
        ORIENTATION_SENSOR_LANDSCAPE
    }

    pub fn enter_faux_fullscreen(&mut self) -> i32 {
        self.mode = FullscreenMode::Faux;
        self.locked = true;
        ORIENTATION_SENSOR_LANDSCAPE
    }

    pub fn exit_fullscreen(&mut self) -> i32 {
        self.mode = FullscreenMode::None;
        self.locked = false;
        ORIENTATION_UNSPECIFIED
    }

    /// Called from Activity.onStop(isChangingConfigurations()).
    /// Returns true if the caller must exit fullscreen, leave immersive mode,
    /// and restore ORIENTATION_UNSPECIFIED so relaunching never stays stuck in landscape.
    pub fn on_stop(&mut self, is_changing_configs: bool) -> bool {
        if !is_changing_configs && (self.mode != FullscreenMode::None || self.locked) {
            self.mode = FullscreenMode::None;
            self.locked = false;
            return true;
        }
        false
    }

    /// Returns ORIENTATION_UNSPECIFIED whenever not actively in fullscreen.
    pub fn on_resume(&self) -> i32 {
        if self.mode == FullscreenMode::None {
            ORIENTATION_UNSPECIFIED
        } else {
            ORIENTATION_SENSOR_LANDSCAPE
        }
    }

    /// Called on a full document navigation (`WebViewClient.onPageStarted`).
    /// Because the JS context is destroyed on a full load, both Faux and CustomView
    /// fullscreen states are reset so Rust and JS never desync.
    pub fn on_page_started(&mut self, _url: &str) -> bool {
        if self.mode != FullscreenMode::None || self.locked {
            self.mode = FullscreenMode::None;
            self.locked = false;
            return true;
        }
        false
    }

    /// Called on an SPA history navigation (`WebViewClient.doUpdateVisitedHistory`).
    /// Keeps Faux fullscreen active while moving between YouTube video URLs,
    /// and exits when leaving video pages.
    pub fn on_spa_navigation(&mut self, url: &str) -> bool {
        if self.mode != FullscreenMode::Faux {
            return false;
        }
        if !is_youtube_video_url(url) {
            self.mode = FullscreenMode::None;
            self.locked = false;
            return true;
        }
        false
    }

    pub fn is_fullscreen(&self) -> bool {
        self.mode != FullscreenMode::None
    }

    pub fn is_faux_fullscreen(&self) -> bool {
        self.mode == FullscreenMode::Faux
    }
}
