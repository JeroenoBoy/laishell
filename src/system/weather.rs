//! Live weather fetching (Open-Meteo + IP/city geocoding), astronomical sun/moon calculation,
//! preview overrides, and weather-to-wallpaper rule matching.
//!
//! Uses `curl` (matching [`crate::system::wallhaven`]) so LaiShell stays dependency-light, and
//! caches both geolocation and forecasts under `~/.cache/laishell/weather/` so startup is instant
//! and offline lighting still tracks real sun/moon altitude.

use crate::config::{cache_dir, RuntimeState, WeatherWallpaperConfig};
use crate::system::wallpaper::WallpaperEntry;
use chrono::{Datelike, Local, TimeZone, Timelike, Utc};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{OnceLock, RwLock};
use std::time::{SystemTime, UNIX_EPOCH};

const DEFAULT_LAT: f64 = 52.3676;
const DEFAULT_LON: f64 = 4.9041;

/// High-level weather condition bucket used by both the pixel-art renderer and auto-switch rules.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WeatherCondition {
    Clear,
    PartlyCloudy,
    Cloudy,
    Fog,
    Drizzle,
    Rain,
    HeavyRain,
    Sleet,
    Snow,
    Thunderstorm,
}

impl WeatherCondition {
    /// Maps a WMO weather interpretation code (Open-Meteo) into a [`WeatherCondition`].
    pub fn from_wmo(code: u8) -> Self {
        match code {
            0 => Self::Clear,
            1 | 2 => Self::PartlyCloudy,
            3 => Self::Cloudy,
            45 | 48 => Self::Fog,
            51 | 53 | 55 => Self::Drizzle,
            56 | 57 | 66 | 67 => Self::Sleet,
            61 | 63 | 80 | 81 => Self::Rain,
            65 | 82 => Self::HeavyRain,
            71 | 73 | 75 | 77 | 85 | 86 => Self::Snow,
            95 | 96 | 99 => Self::Thunderstorm,
            _ => Self::Cloudy,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Clear => "Clear",
            Self::PartlyCloudy => "Partly Cloudy",
            Self::Cloudy => "Overcast",
            Self::Fog => "Fog",
            Self::Drizzle => "Drizzle",
            Self::Rain => "Rain",
            Self::HeavyRain => "Heavy Rain",
            Self::Sleet => "Sleet",
            Self::Snow => "Snow",
            Self::Thunderstorm => "Thunderstorm",
        }
    }

    /// Coarse rule bucket key used in `wallpaper.weather.rules`.
    pub fn bucket(self) -> &'static str {
        match self {
            Self::Clear => "clear",
            Self::PartlyCloudy => "partly_cloudy",
            Self::Cloudy => "cloudy",
            Self::Fog => "fog",
            Self::Drizzle | Self::Rain | Self::HeavyRain => "rain",
            Self::Sleet | Self::Snow => "snow",
            Self::Thunderstorm => "storm",
        }
    }

    /// Secondary finer rule key (e.g. `drizzle`, `heavy_rain`, `sleet`) checked before `bucket()`.
    pub fn fine_key(self) -> Option<&'static str> {
        match self {
            Self::Drizzle => Some("drizzle"),
            Self::HeavyRain => Some("heavy_rain"),
            Self::Sleet => Some("sleet"),
            Self::Thunderstorm => Some("thunderstorm"),
            _ => None,
        }
    }

    /// Nerd Font weather glyph appropriate for the condition and day/night state.
    pub fn icon(self, is_day: bool) -> &'static str {
        match (self, is_day) {
            (Self::Clear, true) => "󰖙",
            (Self::Clear, false) => "󰖔",
            (Self::PartlyCloudy, true) => "󰖕",
            (Self::PartlyCloudy, false) => "󰼱",
            (Self::Cloudy, _) => "󰖐",
            (Self::Fog, _) => "󰖑",
            (Self::Drizzle, _) => "󰖗",
            (Self::Rain, _) => "󰖗",
            (Self::HeavyRain, _) => "󰖖",
            (Self::Sleet, _) => "󰙿",
            (Self::Snow, _) => "󰖘",
            (Self::Thunderstorm, _) => "󰖓",
        }
    }

    pub fn rain_intensity(self) -> f32 {
        match self {
            Self::Drizzle => 0.35,
            Self::Rain => 0.72,
            Self::Sleet => 0.55,
            Self::HeavyRain => 1.0,
            Self::Thunderstorm => 0.95,
            _ => 0.0,
        }
    }

    pub fn snow_intensity(self) -> f32 {
        match self {
            Self::Snow => 0.9,
            Self::Sleet => 0.45,
            _ => 0.0,
        }
    }

    pub fn fog_density(self) -> f32 {
        match self {
            Self::Fog => 0.85,
            Self::Drizzle => 0.2,
            Self::Rain | Self::HeavyRain => 0.25,
            Self::Snow => 0.2,
            _ => 0.0,
        }
    }

    pub fn has_lightning(self) -> bool {
        matches!(self, Self::Thunderstorm)
    }

    pub fn default_cloud_cover(self) -> u8 {
        match self {
            Self::Clear => 5,
            Self::PartlyCloudy => 42,
            Self::Cloudy => 86,
            Self::Fog => 78,
            Self::Drizzle => 82,
            Self::Rain => 90,
            Self::HeavyRain => 96,
            Self::Sleet => 90,
            Self::Snow => 88,
            Self::Thunderstorm => 98,
        }
    }
}

/// Time-of-day solar phase.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TimePhase {
    Night,
    Dawn,
    Day,
    Dusk,
}

impl TimePhase {
    pub fn key(self) -> &'static str {
        match self {
            Self::Night => "night",
            Self::Dawn => "dawn",
            Self::Day => "day",
            Self::Dusk => "dusk",
        }
    }

    pub fn day_or_night(self) -> &'static str {
        match self {
            Self::Night => "night",
            Self::Dawn | Self::Day | Self::Dusk => "day",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Night => "Night",
            Self::Dawn => "Dawn",
            Self::Day => "Day",
            Self::Dusk => "Dusk",
        }
    }
}

/// Real astronomical sun & moon state used to light the pixel-art sky and water.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SolarState {
    pub sun_altitude_deg: f32,
    /// Horizontal sky position `0.0` (left/east) .. `0.5` (meridian) .. `1.0` (right/west).
    pub sun_azimuth_norm: f32,
    /// `0.0` = new moon, `0.5` = full moon, `1.0` = new moon.
    pub moon_phase: f32,
    pub moon_altitude_deg: f32,
    /// `0.0` deep night -> `1.0` bright midday.
    pub daylight: f32,
    /// `0.0` .. `1.0` warm golden-hour / twilight peak near sunrise and sunset.
    pub twilight: f32,
    pub phase: TimePhase,
    pub is_day: bool,
}

impl SolarState {
    /// Computes solar elevation, azimuth, twilight factor, and lunar phase for `(lat, lon, unix_ts)`.
    pub fn compute(lat: f64, lon: f64, unix_ts: i64) -> Self {
        let dt = Utc
            .timestamp_opt(unix_ts, 0)
            .single()
            .unwrap_or_else(Utc::now);
        let day_of_year = dt.ordinal() as f64;
        let utc_hours = dt.hour() as f64 + dt.minute() as f64 / 60.0 + dt.second() as f64 / 3600.0;

        // Fractional year in radians (NOAA solar approximation)
        let gamma = 2.0 * std::f64::consts::PI / 365.0 * (day_of_year - 1.0 + (utc_hours - 12.0) / 24.0);

        let eqtime = 229.18
            * (0.000075
                + 0.001868 * gamma.cos()
                - 0.032077 * gamma.sin()
                - 0.014615 * (2.0 * gamma).cos()
                - 0.040849 * (2.0 * gamma).sin());

        let decl = 0.006918
            - 0.399912 * gamma.cos()
            + 0.070257 * gamma.sin()
            - 0.006758 * (2.0 * gamma).cos()
            + 0.000907 * (2.0 * gamma).sin()
            - 0.002697 * (3.0 * gamma).cos()
            + 0.00148 * (3.0 * gamma).sin();

        // True solar time in minutes (0..1440)
        let mut tst = utc_hours * 60.0 + eqtime + 4.0 * lon;
        tst = tst.rem_euclid(1440.0);
        let ha_deg = tst / 4.0 - 180.0; // negative in morning, positive in afternoon
        let ha = ha_deg.to_radians();
        let lat_rad = lat.clamp(-89.5, 89.5).to_radians();

        let sin_alt = (lat_rad.sin() * decl.sin() + lat_rad.cos() * decl.cos() * ha.cos())
            .clamp(-1.0, 1.0);
        let sun_altitude_deg = sin_alt.asin().to_degrees() as f32;
        let sun_azimuth_norm = ((ha_deg + 105.0) / 210.0).clamp(0.05, 0.95) as f32;

        // Synodic lunar phase relative to known new moon (2000-01-06 18:14 UTC = 947182440)
        const NEW_MOON_REF: f64 = 947_182_440.0;
        const SYNODIC_MONTH: f64 = 29.530_588_853 * 86_400.0;
        let moon_phase = (((unix_ts as f64 - NEW_MOON_REF) / SYNODIC_MONTH).rem_euclid(1.0)) as f32;

        // Approximate moon elevation (opposite-ish to sun around full moon, shifts with phase)
        let moon_ha = (ha_deg - moon_phase as f64 * 360.0).to_radians();
        let moon_sin = (lat_rad.sin() * (-decl * 0.6).sin()
            + lat_rad.cos() * (-decl * 0.6).cos() * moon_ha.cos())
        .clamp(-1.0, 1.0);
        let moon_altitude_deg = moon_sin.asin().to_degrees() as f32;

        Self::from_angles(sun_altitude_deg, sun_azimuth_norm, ha_deg < 0.0, moon_phase, moon_altitude_deg)
    }

    pub fn from_angles(
        sun_altitude_deg: f32,
        sun_azimuth_norm: f32,
        is_morning: bool,
        moon_phase: f32,
        moon_altitude_deg: f32,
    ) -> Self {
        let daylight = ((sun_altitude_deg + 12.0) / 28.0).clamp(0.0, 1.0);
        // Smooth bell curve peaking around sun altitude 0°..+3°
        let dist = (sun_altitude_deg - 1.5) / 10.5;
        let twilight = (-dist * dist).exp().clamp(0.0, 1.0);

        let phase = if sun_altitude_deg < -6.0 {
            TimePhase::Night
        } else if sun_altitude_deg < 10.0 {
            if is_morning {
                TimePhase::Dawn
            } else {
                TimePhase::Dusk
            }
        } else {
            TimePhase::Day
        };

        Self {
            sun_altitude_deg,
            sun_azimuth_norm,
            moon_phase,
            moon_altitude_deg,
            daylight,
            twilight,
            phase,
            is_day: sun_altitude_deg > -2.0,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CurrentWeather {
    pub temp_c: f32,
    pub apparent_temp_c: f32,
    pub humidity: u8,
    pub wind_kmh: f32,
    pub wind_dir_deg: f32,
    pub cloud_cover: u8,
    pub precip_mm: f32,
    pub condition: WeatherCondition,
    pub is_day: bool,
    pub wmo_code: u8,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HourlyPoint {
    pub timestamp: i64,
    pub hour_label: String,
    pub temp_c: f32,
    pub condition: WeatherCondition,
    pub precip_mm: f32,
    pub wind_kmh: f32,
    pub cloud_cover: u8,
    pub is_day: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WeatherSnapshot {
    pub location_name: String,
    pub lat: f64,
    pub lon: f64,
    pub fetched_at: i64,
    pub current: CurrentWeather,
    pub hourly: Vec<HourlyPoint>,
    pub sunrise_label: Option<String>,
    pub sunset_label: Option<String>,
}

/// Built-in mood/weather presets for instant previewing on the desktop wallpaper and popover.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum WeatherPreset {
    ClearDay,
    GoldenSunset,
    StarryNight,
    Overcast,
    FoggyDawn,
    RainyDay,
    Thunderstorm,
    SnowyNight,
    FrozenWinter,
}

impl WeatherPreset {
    pub const ALL: &'static [Self] = &[
        Self::ClearDay,
        Self::GoldenSunset,
        Self::StarryNight,
        Self::Overcast,
        Self::FoggyDawn,
        Self::RainyDay,
        Self::Thunderstorm,
        Self::SnowyNight,
        Self::FrozenWinter,
    ];

    pub fn id(self) -> &'static str {
        match self {
            Self::ClearDay => "clear",
            Self::GoldenSunset => "sunset",
            Self::StarryNight => "night",
            Self::Overcast => "cloudy",
            Self::FoggyDawn => "fog",
            Self::RainyDay => "rain",
            Self::Thunderstorm => "storm",
            Self::SnowyNight => "snow",
            Self::FrozenWinter => "freeze",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::ClearDay => "Clear Day",
            Self::GoldenSunset => "Golden Sunset",
            Self::StarryNight => "Starry Night",
            Self::Overcast => "Overcast",
            Self::FoggyDawn => "Foggy Dawn",
            Self::RainyDay => "Rainy Day",
            Self::Thunderstorm => "Thunderstorm",
            Self::SnowyNight => "Snowy Night",
            Self::FrozenWinter => "Frozen Fjord",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "clear" | "sunny" | "day" => Some(Self::ClearDay),
            "sunset" | "dusk" | "golden" => Some(Self::GoldenSunset),
            "night" | "stars" | "starry" => Some(Self::StarryNight),
            "cloudy" | "overcast" | "clouds" => Some(Self::Overcast),
            "fog" | "mist" | "dawn" => Some(Self::FoggyDawn),
            "rain" | "rainy" | "drizzle" => Some(Self::RainyDay),
            "storm" | "thunder" | "thunderstorm" => Some(Self::Thunderstorm),
            "snow" | "snowy" => Some(Self::SnowyNight),
            "freeze" | "frozen" | "ice" | "winter" => Some(Self::FrozenWinter),
            _ => None,
        }
    }

    pub fn condition(self) -> WeatherCondition {
        match self {
            Self::ClearDay | Self::StarryNight => WeatherCondition::Clear,
            Self::GoldenSunset | Self::FrozenWinter => WeatherCondition::PartlyCloudy,
            Self::Overcast => WeatherCondition::Cloudy,
            Self::FoggyDawn => WeatherCondition::Fog,
            Self::RainyDay => WeatherCondition::Rain,
            Self::Thunderstorm => WeatherCondition::Thunderstorm,
            Self::SnowyNight => WeatherCondition::Snow,
        }
    }

    pub fn temp_c(self) -> f32 {
        match self {
            Self::ClearDay => 21.0,
            Self::GoldenSunset => 16.0,
            Self::StarryNight => 15.0,
            Self::Overcast => 10.0,
            Self::FoggyDawn => 5.0,
            Self::RainyDay => 9.0,
            Self::Thunderstorm => 14.0,
            Self::SnowyNight => -2.0,
            Self::FrozenWinter => -8.0,
        }
    }

    pub fn solar(self) -> SolarState {
        match self {
            Self::ClearDay => SolarState::from_angles(46.0, 0.44, true, 0.25, -30.0),
            Self::GoldenSunset => SolarState::from_angles(2.0, 0.78, false, 0.35, 10.0),
            Self::StarryNight => SolarState::from_angles(-32.0, 0.12, false, 0.52, 42.0),
            Self::Overcast => SolarState::from_angles(32.0, 0.52, false, 0.4, -20.0),
            Self::FoggyDawn => SolarState::from_angles(3.0, 0.22, true, 0.65, 14.0),
            Self::RainyDay => SolarState::from_angles(24.0, 0.56, false, 0.3, -15.0),
            Self::Thunderstorm => SolarState::from_angles(-18.0, 0.85, false, 0.48, 22.0),
            Self::SnowyNight => SolarState::from_angles(-22.0, 0.15, false, 0.55, 38.0),
            Self::FrozenWinter => SolarState::from_angles(4.5, 0.72, false, 0.45, 25.0),
        }
    }

    pub fn wind_kmh(self) -> f32 {
        match self {
            Self::ClearDay => 8.0,
            Self::GoldenSunset => 10.0,
            Self::StarryNight => 5.0,
            Self::Overcast => 16.0,
            Self::FoggyDawn => 4.0,
            Self::RainyDay => 24.0,
            Self::Thunderstorm => 44.0,
            Self::SnowyNight => 14.0,
            Self::FrozenWinter => 9.0,
        }
    }
}

/// Interactive preview override (either an hour from the forecast strip or a mood preset).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WeatherPreview {
    Hour(usize),
    Preset(WeatherPreset),
}

/// Complete resolved weather + solar state consumed by both the renderer and rule matcher.
#[derive(Debug, Clone)]
pub struct EffectiveWeather {
    pub location_name: String,
    pub lat: f64,
    pub lon: f64,
    pub timestamp: i64,
    pub temp_c: f32,
    pub apparent_temp_c: f32,
    pub humidity: u8,
    pub wind_kmh: f32,
    pub cloud_cover: u8,
    pub precip_mm: f32,
    pub condition: WeatherCondition,
    pub solar: SolarState,
    pub is_preview: bool,
    pub preview_label: Option<String>,
    pub festive_lights: bool,
    pub has_live_data: bool,
}

impl EffectiveWeather {
    pub fn icon(&self) -> &'static str {
        self.condition.icon(self.solar.is_day)
    }

    /// True when water should freeze over (≤ −4 °C, matching the pixel-weather brief).
    pub fn is_frozen(&self) -> bool {
        self.temp_c <= -4.0
    }

    /// True when chimneys should emit cozy smoke (≤ 6 °C).
    pub fn has_chimney_smoke(&self) -> bool {
        self.temp_c <= 6.0
    }
}

#[derive(Default)]
struct Store {
    snapshot: Option<WeatherSnapshot>,
    last_error: Option<String>,
    preview: Option<WeatherPreview>,
}

static STORE: OnceLock<RwLock<Store>> = OnceLock::new();
static GENERATION: AtomicU64 = AtomicU64::new(1);
static FETCHING: AtomicBool = AtomicBool::new(false);

fn store() -> &'static RwLock<Store> {
    STORE.get_or_init(|| RwLock::new(Store::default()))
}

fn bump_generation() {
    GENERATION.fetch_add(1, Ordering::SeqCst);
}

pub fn generation() -> u64 {
    GENERATION.load(Ordering::SeqCst)
}

pub fn is_fetching() -> bool {
    FETCHING.load(Ordering::SeqCst)
}

pub fn current_snapshot() -> Option<WeatherSnapshot> {
    store().read().ok().and_then(|s| s.snapshot.clone())
}

pub fn last_error() -> Option<String> {
    store().read().ok().and_then(|s| s.last_error.clone())
}

pub fn current_preview() -> Option<WeatherPreview> {
    store().read().ok().and_then(|s| s.preview)
}

pub fn set_preview(preview: Option<WeatherPreview>) {
    if let Ok(mut s) = store().write() {
        if s.preview != preview {
            s.preview = preview;
            drop(s);
            bump_generation();
        }
    }
}

/// Effective auto-switch flag (`RuntimeState` override beats `config.yaml`).
pub fn effective_auto_switch(cfg: &WeatherWallpaperConfig, state: &RuntimeState) -> bool {
    state.weather_auto_switch.unwrap_or(cfg.auto_switch)
}

/// Checks if the local date falls in the festive holiday window (Dec 20 – Jan 4).
fn is_festive_date(unix_ts: i64) -> bool {
    let dt = Local
        .timestamp_opt(unix_ts, 0)
        .single()
        .unwrap_or_else(Local::now);
    (dt.month() == 12 && dt.day() >= 20) || (dt.month() == 1 && dt.day() <= 4)
}

fn now_unix() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// Returns the active weather + astronomical state (respecting any active preview override).
pub fn effective_weather(cfg: &WeatherWallpaperConfig) -> EffectiveWeather {
    let (snapshot, preview) = store()
        .read()
        .map(|s| (s.snapshot.clone(), s.preview))
        .unwrap_or((None, None));

    let now = now_unix();
    let (fallback_lat, fallback_lon) = (
        cfg.latitude.unwrap_or(DEFAULT_LAT),
        cfg.longitude.unwrap_or(DEFAULT_LON),
    );
    let fallback_name = cfg
        .location
        .clone()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| "Local Sky".to_string());

    if let Some(WeatherPreview::Preset(preset)) = preview {
        let cond = preset.condition();
        return EffectiveWeather {
            location_name: snapshot
                .as_ref()
                .map(|s| s.location_name.clone())
                .unwrap_or(fallback_name),
            lat: snapshot.as_ref().map_or(fallback_lat, |s| s.lat),
            lon: snapshot.as_ref().map_or(fallback_lon, |s| s.lon),
            timestamp: now,
            temp_c: preset.temp_c(),
            apparent_temp_c: preset.temp_c() - 1.0,
            humidity: if cond.rain_intensity() > 0.0 || cond == WeatherCondition::Fog {
                88
            } else {
                55
            },
            wind_kmh: preset.wind_kmh(),
            cloud_cover: cond.default_cloud_cover(),
            precip_mm: if cond.rain_intensity() > 0.0 { 3.5 } else { 0.0 },
            condition: cond,
            solar: preset.solar(),
            is_preview: true,
            preview_label: Some(preset.label().to_string()),
            festive_lights: matches!(preset, WeatherPreset::SnowyNight | WeatherPreset::FrozenWinter)
                || is_festive_date(now),
            has_live_data: snapshot.is_some(),
        };
    }

    if let Some(snap) = snapshot {
        if let Some(WeatherPreview::Hour(idx)) = preview {
            if let Some(pt) = snap.hourly.get(idx) {
                let solar = SolarState::compute(snap.lat, snap.lon, pt.timestamp);
                return EffectiveWeather {
                    location_name: snap.location_name,
                    lat: snap.lat,
                    lon: snap.lon,
                    timestamp: pt.timestamp,
                    temp_c: pt.temp_c,
                    apparent_temp_c: pt.temp_c,
                    humidity: snap.current.humidity,
                    wind_kmh: pt.wind_kmh,
                    cloud_cover: pt.cloud_cover,
                    precip_mm: pt.precip_mm,
                    condition: pt.condition,
                    solar,
                    is_preview: true,
                    preview_label: Some(format!("{} forecast", pt.hour_label)),
                    festive_lights: is_festive_date(pt.timestamp),
                    has_live_data: true,
                };
            }
        }

        let solar = SolarState::compute(snap.lat, snap.lon, now);
        return EffectiveWeather {
            location_name: snap.location_name,
            lat: snap.lat,
            lon: snap.lon,
            timestamp: now,
            temp_c: snap.current.temp_c,
            apparent_temp_c: snap.current.apparent_temp_c,
            humidity: snap.current.humidity,
            wind_kmh: snap.current.wind_kmh,
            cloud_cover: snap.current.cloud_cover,
            precip_mm: snap.current.precip_mm,
            condition: snap.current.condition,
            solar,
            is_preview: false,
            preview_label: None,
            festive_lights: is_festive_date(now),
            has_live_data: true,
        };
    }

    // Offline / pre-fetch fallback: real astronomical lighting with mild clear sky
    let solar = SolarState::compute(fallback_lat, fallback_lon, now);
    EffectiveWeather {
        location_name: fallback_name,
        lat: fallback_lat,
        lon: fallback_lon,
        timestamp: now,
        temp_c: 12.0,
        apparent_temp_c: 12.0,
        humidity: 60,
        wind_kmh: 9.0,
        cloud_cover: 22,
        precip_mm: 0.0,
        condition: WeatherCondition::PartlyCloudy,
        solar,
        is_preview: false,
        preview_label: None,
        festive_lights: is_festive_date(now),
        has_live_data: false,
    }
}

fn weather_cache_dir() -> PathBuf {
    cache_dir().join("weather")
}

fn forecast_cache_path() -> PathBuf {
    weather_cache_dir().join("forecast.json")
}

fn geo_cache_path() -> PathBuf {
    weather_cache_dir().join("geo.json")
}

/// Loads any previously cached forecast from disk immediately (non-blocking, no network).
pub fn load_cached() -> bool {
    let Ok(raw) = fs::read_to_string(forecast_cache_path()) else {
        return false;
    };
    let Ok(snap) = serde_json::from_str::<WeatherSnapshot>(&raw) else {
        return false;
    };
    if let Ok(mut s) = store().write() {
        s.snapshot = Some(snap);
        drop(s);
        bump_generation();
        return true;
    }
    false
}

/// Triggers an asynchronous forecast refresh on a background thread (coalesces duplicate requests).
pub fn refresh_async(cfg: WeatherWallpaperConfig) {
    if !cfg.enabled {
        return;
    }
    if FETCHING.swap(true, Ordering::SeqCst) {
        return;
    }
    std::thread::Builder::new()
        .name("laishell-weather".to_string())
        .spawn(move || {
            let res = refresh_blocking(&cfg);
            FETCHING.store(false, Ordering::SeqCst);
            if let Err(e) = res {
                eprintln!("laishell: weather: {e}");
            }
        })
        .ok();
}

/// Synchronously resolves location & fetches Open-Meteo forecast, updating the shared store & cache.
pub fn refresh_blocking(cfg: &WeatherWallpaperConfig) -> Result<WeatherSnapshot, String> {
    let geo = resolve_location(cfg)?;
    let snap = fetch_open_meteo(&geo)?;
    if let Ok(mut s) = store().write() {
        s.snapshot = Some(snap.clone());
        s.last_error = None;
    }
    let _ = fs::create_dir_all(weather_cache_dir());
    if let Ok(json) = serde_json::to_string_pretty(&snap) {
        let _ = fs::write(forecast_cache_path(), json);
    }
    bump_generation();
    Ok(snap)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct CachedGeo {
    query_key: String,
    name: String,
    lat: f64,
    lon: f64,
    fetched_at: i64,
}

fn curl_json(url: &str) -> Result<Vec<u8>, String> {
    let out = Command::new("curl")
        .args([
            "-sSfL",
            "--max-time",
            "15",
            "-A",
            "laishell/0.1 (weather-wallpaper)",
            url,
        ])
        .output()
        .map_err(|e| format!("curl failed: {e}"))?;
    if out.status.success() {
        Ok(out.stdout)
    } else {
        let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
        Err(if err.is_empty() {
            format!("HTTP request failed for {url}")
        } else {
            err
        })
    }
}

fn encode_query(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                (b as char).to_string()
            }
            b' ' => "+".to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

fn resolve_location(cfg: &WeatherWallpaperConfig) -> Result<CachedGeo, String> {
    if let (Some(lat), Some(lon)) = (cfg.latitude, cfg.longitude) {
        let name = cfg
            .location
            .clone()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| format!("{lat:.2}°, {lon:.2}°"));
        return Ok(CachedGeo {
            query_key: format!("coords:{lat:.4},{lon:.4}"),
            name,
            lat: lat.clamp(-90.0, 90.0),
            lon: lon.clamp(-180.0, 180.0),
            fetched_at: now_unix(),
        });
    }

    let query_key = cfg
        .location
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| format!("city:{}", s.to_ascii_lowercase()))
        .unwrap_or_else(|| "auto:ip".to_string());

    // Reuse cached geolocation for up to 24h when query key matches
    if let Ok(raw) = fs::read_to_string(geo_cache_path()) {
        if let Ok(cached) = serde_json::from_str::<CachedGeo>(&raw) {
            if cached.query_key == query_key && (now_unix() - cached.fetched_at).abs() < 86_400 {
                return Ok(cached);
            }
        }
    }

    let resolved = if let Some(city) = cfg
        .location
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        geocode_city(city, &query_key)?
    } else {
        geolocate_ip(&query_key)?
    };

    let _ = fs::create_dir_all(weather_cache_dir());
    if let Ok(json) = serde_json::to_string_pretty(&resolved) {
        let _ = fs::write(geo_cache_path(), json);
    }
    Ok(resolved)
}

fn geocode_city(city: &str, query_key: &str) -> Result<CachedGeo, String> {
    #[derive(Deserialize)]
    struct GeoResp {
        #[serde(default)]
        results: Vec<GeoHit>,
    }
    #[derive(Deserialize)]
    struct GeoHit {
        name: String,
        #[serde(default)]
        country: Option<String>,
        latitude: f64,
        longitude: f64,
    }
    let url = format!(
        "https://geocoding-api.open-meteo.com/v1/search?name={}&count=1&language=en&format=json",
        encode_query(city)
    );
    let body = curl_json(&url)?;
    let resp: GeoResp = serde_json::from_slice(&body).map_err(|e| e.to_string())?;
    let hit = resp
        .results
        .into_iter()
        .next()
        .ok_or_else(|| format!("Location `{city}` not found"))?;
    let name = match hit.country {
        Some(c) if !c.is_empty() => format!("{}, {c}", hit.name),
        _ => hit.name,
    };
    Ok(CachedGeo {
        query_key: query_key.to_string(),
        name,
        lat: hit.latitude,
        lon: hit.longitude,
        fetched_at: now_unix(),
    })
}

fn geolocate_ip(query_key: &str) -> Result<CachedGeo, String> {
    #[derive(Deserialize)]
    struct IpWho {
        #[serde(default)]
        success: bool,
        #[serde(default)]
        city: String,
        #[serde(default)]
        country: String,
        #[serde(default)]
        latitude: f64,
        #[serde(default)]
        longitude: f64,
    }
    if let Ok(body) = curl_json("https://ipwho.is/") {
        if let Ok(ip) = serde_json::from_slice::<IpWho>(&body) {
            if ip.success && (ip.latitude != 0.0 || ip.longitude != 0.0) {
                let name = if !ip.city.is_empty() && !ip.country.is_empty() {
                    format!("{}, {}", ip.city, ip.country)
                } else if !ip.city.is_empty() {
                    ip.city
                } else {
                    format!("{:.2}°, {:.2}°", ip.latitude, ip.longitude)
                };
                return Ok(CachedGeo {
                    query_key: query_key.to_string(),
                    name,
                    lat: ip.latitude,
                    lon: ip.longitude,
                    fetched_at: now_unix(),
                });
            }
        }
    }

    #[derive(Deserialize)]
    struct GeoJs {
        #[serde(default)]
        city: String,
        #[serde(default)]
        country: String,
        #[serde(default)]
        latitude: String,
        #[serde(default)]
        longitude: String,
    }
    let body = curl_json("https://get.geojs.io/v1/ip/geo.json")?;
    let gj: GeoJs = serde_json::from_slice(&body).map_err(|e| e.to_string())?;
    let lat: f64 = gj
        .latitude
        .parse()
        .map_err(|_| "IP geolocation returned invalid latitude".to_string())?;
    let lon: f64 = gj
        .longitude
        .parse()
        .map_err(|_| "IP geolocation returned invalid longitude".to_string())?;
    let name = if !gj.city.is_empty() && !gj.country.is_empty() {
        format!("{}, {}", gj.city, gj.country)
    } else if !gj.city.is_empty() {
        gj.city
    } else {
        format!("{lat:.2}°, {lon:.2}°")
    };
    Ok(CachedGeo {
        query_key: query_key.to_string(),
        name,
        lat,
        lon,
        fetched_at: now_unix(),
    })
}

fn fetch_open_meteo(geo: &CachedGeo) -> Result<WeatherSnapshot, String> {
    let url = format!(
        "https://api.open-meteo.com/v1/forecast?latitude={:.4}&longitude={:.4}\
         &current=temperature_2m,relative_humidity_2m,apparent_temperature,is_day,precipitation,weather_code,cloud_cover,wind_speed_10m,wind_direction_10m\
         &hourly=temperature_2m,precipitation,weather_code,cloud_cover,wind_speed_10m,is_day\
         &daily=sunrise,sunset&timeformat=unixtime&forecast_days=2&timezone=auto",
        geo.lat, geo.lon
    );
    let body = curl_json(&url)?;
    parse_open_meteo_response(&body, &geo.name, geo.lat, geo.lon)
}

pub fn parse_open_meteo_response(
    body: &[u8],
    location_name: &str,
    lat: f64,
    lon: f64,
) -> Result<WeatherSnapshot, String> {
    #[derive(Deserialize)]
    struct OmResp {
        current: OmCurrent,
        #[serde(default)]
        hourly: OmHourly,
        #[serde(default)]
        daily: OmDaily,
    }
    #[derive(Deserialize)]
    struct OmCurrent {
        #[serde(default)]
        temperature_2m: f32,
        #[serde(default)]
        relative_humidity_2m: f32,
        #[serde(default)]
        apparent_temperature: f32,
        #[serde(default)]
        is_day: i32,
        #[serde(default)]
        precipitation: f32,
        #[serde(default)]
        weather_code: u8,
        #[serde(default)]
        cloud_cover: f32,
        #[serde(default)]
        wind_speed_10m: f32,
        #[serde(default)]
        wind_direction_10m: f32,
    }
    #[derive(Default, Deserialize)]
    struct OmHourly {
        #[serde(default)]
        time: Vec<i64>,
        #[serde(default)]
        temperature_2m: Vec<f32>,
        #[serde(default)]
        precipitation: Vec<f32>,
        #[serde(default)]
        weather_code: Vec<u8>,
        #[serde(default)]
        cloud_cover: Vec<f32>,
        #[serde(default)]
        wind_speed_10m: Vec<f32>,
        #[serde(default)]
        is_day: Vec<i32>,
    }
    #[derive(Default, Deserialize)]
    struct OmDaily {
        #[serde(default)]
        sunrise: Vec<i64>,
        #[serde(default)]
        sunset: Vec<i64>,
    }

    let r: OmResp = serde_json::from_slice(body).map_err(|e| format!("Invalid forecast JSON: {e}"))?;
    let now = now_unix();

    let format_hhmm = |ts: i64| -> String {
        Local
            .timestamp_opt(ts, 0)
            .single()
            .map(|dt| dt.format("%H:%M").to_string())
            .unwrap_or_else(|| "--:--".to_string())
    };

    // Keep the next 24 hourly slots starting at or just before the current hour.
    let start_idx = r
        .hourly
        .time
        .iter()
        .position(|&ts| ts >= now - 1800)
        .unwrap_or(0);

    let mut hourly = Vec::new();
    for i in start_idx..r.hourly.time.len() {
        if hourly.len() >= 24 {
            break;
        }
        let ts = r.hourly.time[i];
        let wmo = r.hourly.weather_code.get(i).copied().unwrap_or(0);
        hourly.push(HourlyPoint {
            timestamp: ts,
            hour_label: format_hhmm(ts),
            temp_c: r.hourly.temperature_2m.get(i).copied().unwrap_or(r.current.temperature_2m),
            condition: WeatherCondition::from_wmo(wmo),
            precip_mm: r.hourly.precipitation.get(i).copied().unwrap_or(0.0),
            wind_kmh: r.hourly.wind_speed_10m.get(i).copied().unwrap_or(0.0),
            cloud_cover: r
                .hourly
                .cloud_cover
                .get(i)
                .copied()
                .unwrap_or(0.0)
                .clamp(0.0, 100.0) as u8,
            is_day: r.hourly.is_day.get(i).copied().unwrap_or(1) != 0,
        });
    }

    let sunrise_label = r.daily.sunrise.first().copied().map(format_hhmm);
    let sunset_label = r.daily.sunset.first().copied().map(format_hhmm);

    Ok(WeatherSnapshot {
        location_name: location_name.to_string(),
        lat,
        lon,
        fetched_at: now,
        current: CurrentWeather {
            temp_c: r.current.temperature_2m,
            apparent_temp_c: r.current.apparent_temperature,
            humidity: r.current.relative_humidity_2m.clamp(0.0, 100.0) as u8,
            wind_kmh: r.current.wind_speed_10m,
            wind_dir_deg: r.current.wind_direction_10m,
            cloud_cover: r.current.cloud_cover.clamp(0.0, 100.0) as u8,
            precip_mm: r.current.precipitation,
            condition: WeatherCondition::from_wmo(r.current.weather_code),
            is_day: r.current.is_day != 0,
            wmo_code: r.current.weather_code,
        },
        hourly,
        sunrise_label,
        sunset_label,
    })
}

/// Ordered candidate keys for matching `wallpaper.weather.rules` or pack folders, from most
/// specific (e.g. `heavy_rain_night`, `rain_dusk`, `rain_night`) down to `default`.
pub fn candidate_rule_keys(w: &EffectiveWeather) -> Vec<String> {
    let bucket = w.condition.bucket();
    let phase = w.solar.phase.key();
    let dn = w.solar.phase.day_or_night();

    let mut keys = Vec::with_capacity(10);
    let mut push = |k: String| {
        if !keys.contains(&k) {
            keys.push(k);
        }
    };

    if w.is_frozen() {
        push(format!("frozen_{dn}"));
        push("frozen".to_string());
    }
    if let Some(fine) = w.condition.fine_key() {
        push(format!("{fine}_{phase}"));
        push(format!("{fine}_{dn}"));
        push(fine.to_string());
    }
    push(format!("{bucket}_{phase}"));
    push(format!("{bucket}_{dn}"));
    push(bucket.to_string());
    push(phase.to_string());
    push(dn.to_string());
    push("default".to_string());
    keys
}

/// Resolves which wallpaper entry should be active for `w` when `auto_switch` is enabled.
///
/// Resolution order:
/// 1. Explicit `wallpaper.weather.rules` entries (matching candidate keys from most specific to
///    `default`). Rule values can match a wallpaper `id`, `name`, `pack` folder, or built-in live
///    scene (`weather:fjord`, `weather:harbor`, `weather:tarn`).
/// 2. Convention-based folder/pack matching in the user's wallpaper collection: e.g. a folder or
///    pack named `clear_day`, `rain`, `snow`, `night`, etc.
/// 3. Falls back to the currently active wallpaper if it's already in a matched pack (avoiding
///    unnecessary flicker between polls).
pub fn resolve_auto_switch_target(
    cfg: &WeatherWallpaperConfig,
    w: &EffectiveWeather,
    library: &[WallpaperEntry],
    current_active: Option<&str>,
) -> Option<(String, String)> {
    let keys = candidate_rule_keys(w);

    // Normalize config rules to lowercase keys once.
    let lower_rules: Vec<(String, &str)> = cfg
        .rules
        .iter()
        .map(|(k, v)| (k.trim().to_ascii_lowercase(), v.trim()))
        .filter(|(k, v)| !k.is_empty() && !v.is_empty())
        .collect();

    for key in &keys {
        if let Some((_, target)) = lower_rules.iter().find(|(k, _)| k == key) {
            if let Some(entry_id) = match_target(target, library, current_active) {
                return Some((entry_id, format!("rule `{key}`")));
            }
        }
    }

    // Convention fallback: a pack or folder in the user's library named after the condition/phase
    // (skipping `default` and built-in live weather scenes so we don't randomly pick unrelated packs).
    for key in keys.iter().filter(|k| k.as_str() != "default") {
        let matches: Vec<&WallpaperEntry> = library
            .iter()
            .filter(|e| e.weather_scene.is_none())
            .filter(|e| {
                e.pack.eq_ignore_ascii_case(key)
                    || e.id
                        .split('/')
                        .any(|seg| seg.eq_ignore_ascii_case(key))
            })
            .collect();
        if !matches.is_empty() {
            let chosen = pick_stable(&matches, current_active);
            return Some((chosen.id.clone(), format!("folder `{key}`")));
        }
    }

    None
}

fn match_target(
    target: &str,
    library: &[WallpaperEntry],
    current_active: Option<&str>,
) -> Option<String> {
    let q = target.trim().to_ascii_lowercase();
    if q.is_empty() {
        return None;
    }

    // 1. Exact ID or name match (including `weather:fjord`, `weather:harbor`, `weather:tarn`).
    if let Some(e) = library
        .iter()
        .find(|w| w.id.to_ascii_lowercase() == q || w.name.to_ascii_lowercase() == q)
    {
        return Some(e.id.clone());
    }

    // 2. Pack / folder match (keeps current wallpaper if it already belongs to this pack).
    let pack_matches: Vec<&WallpaperEntry> = library
        .iter()
        .filter(|w| {
            w.pack.to_ascii_lowercase() == q
                || w.id
                    .to_ascii_lowercase()
                    .starts_with(&format!("{q}/"))
        })
        .collect();
    if !pack_matches.is_empty() {
        return Some(pick_stable(&pack_matches, current_active).id.clone());
    }

    // 3. Substring match on ID or name.
    library
        .iter()
        .find(|w| w.id.to_ascii_lowercase().contains(&q) || w.name.to_ascii_lowercase().contains(&q))
        .map(|w| w.id.clone())
}

fn pick_stable<'a>(
    candidates: &[&'a WallpaperEntry],
    current_active: Option<&str>,
) -> &'a WallpaperEntry {
    if let Some(active) = current_active {
        if let Some(existing) = candidates.iter().find(|e| e.id == active) {
            return existing;
        }
    }
    candidates[0]
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;
    use std::path::PathBuf;

    fn fake_entry(id: &str, name: &str, pack: &str) -> WallpaperEntry {
        WallpaperEntry {
            id: id.to_string(),
            name: name.to_string(),
            pack: pack.to_string(),
            static_path: Some(PathBuf::from(format!("/tmp/{name}.png"))),
            video_path: None,
            weather_scene: None,
        }
    }

    #[test]
    fn wmo_codes_map_to_expected_conditions() {
        assert_eq!(WeatherCondition::from_wmo(0), WeatherCondition::Clear);
        assert_eq!(WeatherCondition::from_wmo(2), WeatherCondition::PartlyCloudy);
        assert_eq!(WeatherCondition::from_wmo(3), WeatherCondition::Cloudy);
        assert_eq!(WeatherCondition::from_wmo(45), WeatherCondition::Fog);
        assert_eq!(WeatherCondition::from_wmo(53), WeatherCondition::Drizzle);
        assert_eq!(WeatherCondition::from_wmo(63), WeatherCondition::Rain);
        assert_eq!(WeatherCondition::from_wmo(65), WeatherCondition::HeavyRain);
        assert_eq!(WeatherCondition::from_wmo(73), WeatherCondition::Snow);
        assert_eq!(WeatherCondition::from_wmo(95), WeatherCondition::Thunderstorm);
    }

    #[test]
    fn solar_elevation_distinguishes_noon_and_midnight() {
        // 2026-06-21 12:00 UTC in London (51.5°N, 0°E) -> high summer sun
        let noon = SolarState::compute(51.5, 0.0, 1_782_043_200);
        assert!(noon.sun_altitude_deg > 50.0, "got {}", noon.sun_altitude_deg);
        assert!(noon.is_day);
        assert_eq!(noon.phase, TimePhase::Day);

        // 2026-06-21 00:00 UTC in London -> below horizon
        let midnight = SolarState::compute(51.5, 0.0, 1_782_000_000);
        assert!(midnight.sun_altitude_deg < -10.0, "got {}", midnight.sun_altitude_deg);
        assert!(!midnight.is_day);
        assert_eq!(midnight.phase, TimePhase::Night);
    }

    #[test]
    fn parses_open_meteo_payload() {
        let json = br#"{
            "current": {
                "temperature_2m": 7.4,
                "relative_humidity_2m": 82,
                "apparent_temperature": 5.1,
                "is_day": 1,
                "precipitation": 1.2,
                "weather_code": 61,
                "cloud_cover": 92,
                "wind_speed_10m": 18.5,
                "wind_direction_10m": 240
            },
            "hourly": {
                "time": [4102444800, 4102448400],
                "temperature_2m": [7.4, 6.8],
                "precipitation": [1.2, 0.0],
                "weather_code": [61, 3],
                "cloud_cover": [92, 85],
                "wind_speed_10m": [18.5, 14.0],
                "is_day": [1, 0]
            },
            "daily": {
                "sunrise": [4102473600],
                "sunset": [4102502400]
            }
        }"#;
        let snap = parse_open_meteo_response(json, "Trondheim", 63.43, 10.39).unwrap();
        assert_eq!(snap.location_name, "Trondheim");
        assert_eq!(snap.current.condition, WeatherCondition::Rain);
        assert_eq!(snap.hourly.len(), 2);
        assert_eq!(snap.hourly[1].condition, WeatherCondition::Cloudy);
    }

    #[test]
    fn auto_switch_prefers_specific_rule_then_bucket_then_folder() {
        let mut rules = HashMap::new();
        rules.insert("rain_night".to_string(), "Neon Rain".to_string());
        rules.insert("rain".to_string(), "Rainy Forest".to_string());
        rules.insert("default".to_string(), "Mountain".to_string());
        let cfg = WeatherWallpaperConfig {
            rules,
            ..WeatherWallpaperConfig::default()
        };
        let lib = vec![
            fake_entry("City/Neon Rain", "Neon Rain", "City"),
            fake_entry("Nature/Rainy Forest", "Rainy Forest", "Nature"),
            fake_entry("Nature/Mountain", "Mountain", "Nature"),
            fake_entry("snow/Alps", "Alps", "snow"),
        ];

        // Rain at night matches `rain_night` first
        let mut w = effective_weather(&cfg);
        w.condition = WeatherCondition::Rain;
        w.solar = SolarState::from_angles(-20.0, 0.2, false, 0.5, 30.0);
        let (id, why) = resolve_auto_switch_target(&cfg, &w, &lib, None).unwrap();
        assert_eq!(id, "City/Neon Rain");
        assert!(why.contains("rain_night"));

        // Rain during day falls back to `rain`
        w.solar = SolarState::from_angles(35.0, 0.5, true, 0.5, -20.0);
        let (id, why) = resolve_auto_switch_target(&cfg, &w, &lib, None).unwrap();
        assert_eq!(id, "Nature/Rainy Forest");
        assert!(why.contains("rain"));

        // Snow without a rule falls back to `default` when `default` is configured
        w.condition = WeatherCondition::Snow;
        let (id, _) = resolve_auto_switch_target(&cfg, &w, &lib, None).unwrap();
        assert_eq!(id, "Nature/Mountain");

        // Without `default` rule, convention matches `snow/` folder
        let empty_cfg = WeatherWallpaperConfig::default();
        let (id, why) = resolve_auto_switch_target(&empty_cfg, &w, &lib, None).unwrap();
        assert_eq!(id, "snow/Alps");
        assert!(why.contains("folder `snow`"));
    }
}
