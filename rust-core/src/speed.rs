use std::fs;
use std::path::Path;

pub const MIN_RATE: f32 = 0.25;
pub const MAX_RATE: f32 = 16.0;
pub const DEFAULT_RATE: f32 = 1.0;

pub const CMD_INCREASE_SMALL: i32 = 0; // +.25
pub const CMD_DECREASE_SMALL: i32 = 1; // -.25
pub const CMD_INCREASE_LARGE: i32 = 2; // +1
pub const CMD_DECREASE_LARGE: i32 = 3; // -1
pub const CMD_INCREASE_BY_TWO: i32 = 4; // +2X
pub const CMD_DECREASE_BY_TWO: i32 = 5; // -2X
pub const CMD_TOGGLE_AD_BOOST: i32 = 6;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SpeedState {
    pub user_rate: f32,
    pub ad_boost_enabled: bool,
    pub ad_detected: bool,
}

impl Default for SpeedState {
    fn default() -> Self {
        Self {
            user_rate: DEFAULT_RATE,
            ad_boost_enabled: true,
            ad_detected: false,
        }
    }
}

pub fn clamp_rate(rate: f32) -> f32 {
    if !rate.is_finite() {
        return DEFAULT_RATE;
    }
    let rounded = (rate / 0.25).round() * 0.25;
    rounded.clamp(MIN_RATE, MAX_RATE)
}

impl SpeedState {
    pub fn effective_rate(&self) -> f32 {
        if self.ad_detected && self.ad_boost_enabled {
            MAX_RATE
        } else {
            self.user_rate
        }
    }

    pub fn set_rate(&mut self, rate: f32) -> f32 {
        self.user_rate = clamp_rate(rate);
        self.user_rate
    }

    pub fn dispatch(&mut self, cmd: i32) -> f32 {
        match cmd {
            CMD_INCREASE_SMALL => self.set_rate(self.user_rate + 0.25),
            CMD_DECREASE_SMALL => self.set_rate(self.user_rate - 0.25),
            CMD_INCREASE_LARGE => {
                let next = ((self.user_rate as i32) as f32) + 1.0;
                self.set_rate(next)
            }
            CMD_DECREASE_LARGE => {
                let mut f = (self.user_rate as i32) as f32;
                if (f - self.user_rate).abs() < 0.001 {
                    f -= 1.0;
                }
                if f < 1.0 {
                    f = 1.0;
                }
                self.set_rate(f)
            }
            CMD_INCREASE_BY_TWO => {
                let next = (((self.user_rate / 2.0) as i32) as f32) * 2.0 + 2.0;
                self.set_rate(next)
            }
            CMD_DECREASE_BY_TWO => {
                let next = if self.user_rate <= 2.0 {
                    self.user_rate
                } else {
                    let mut f = (((self.user_rate / 2.0) as i32) as f32) * 2.0;
                    if (f - self.user_rate).abs() < 0.001 {
                        f -= 2.0;
                    }
                    f
                };
                self.set_rate(next)
            }
            CMD_TOGGLE_AD_BOOST => {
                self.ad_boost_enabled = !self.ad_boost_enabled;
                self.user_rate
            }
            _ => self.user_rate,
        }
    }

    pub fn snapshot_config(&self) -> (f32, bool) {
        (self.user_rate, self.ad_boost_enabled)
    }

    pub fn load_config(&mut self, path: &str) {
        self.user_rate = DEFAULT_RATE;
        self.ad_boost_enabled = true;
        if let Some((rate, ad_boost)) = read_config_file(path) {
            self.user_rate = rate;
            self.ad_boost_enabled = ad_boost;
        }
    }

    pub fn save_config(&self, path: &str) {
        write_config_atomic(path, self.user_rate, self.ad_boost_enabled);
    }
}

pub fn read_config_file(path: &str) -> Option<(f32, bool)> {
    let content = fs::read_to_string(path).ok()?;
    let mut rate = DEFAULT_RATE;
    let mut ad_boost = true;
    for line in content.lines() {
        if let Some(val) = line.strip_prefix("rate=") {
            if let Ok(parsed) = val.trim().parse::<f32>() {
                rate = clamp_rate(parsed);
            }
        } else if let Some(val) = line.strip_prefix("ad_boost=") {
            let v = val.trim();
            ad_boost = v == "1" || v.eq_ignore_ascii_case("true");
        }
    }
    Some((rate, ad_boost))
}

pub fn write_config_atomic(path: &str, user_rate: f32, ad_boost_enabled: bool) {
    if path.is_empty() {
        return;
    }
    let ad_val = if ad_boost_enabled { "1" } else { "0" };
    let data = format!("rate={:.2}\nad_boost={}\n", clamp_rate(user_rate), ad_val);
    let tmp_path = format!("{}.tmp", path);
    if fs::write(&tmp_path, data).is_ok() {
        if fs::rename(&tmp_path, path).is_err() {
            let _ = fs::remove_file(&tmp_path);
            let _ = fs::write(Path::new(path), format!("rate={:.2}\nad_boost={}\n", clamp_rate(user_rate), ad_val));
        }
    }
}
