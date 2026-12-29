use anyhow::{Context, Result, ensure};
use chrono::{NaiveDate, NaiveDateTime, NaiveTime, Timelike};
use serde::{Deserialize, Serialize};
use std::{fs, path::Path};

macro_rules! settings {
    ($($name:ident:$ty:ty=$default:expr),* $(,)?) => {
        #[derive(Clone,Serialize,Deserialize,Debug)]
        #[serde(default)]
        pub struct Settings { $(pub $name:$ty,)* }
        impl Default for Settings {
            fn default()->Self { Self {$($name:$default,)*} }
        }
    };
}
settings! {
    clock:String="default".into(), voice_pack:String=String::new(),
    volume:u8=50, tick_volume:u8=20, voice_volume:u8=75, alarm_volume:u8=85,
    ambient_enabled:bool=false, tick_muted:bool=false, minute_tick:bool=false,
    chime_hourly:bool=true, chime_half_hour:bool=false, chime_quarter_hour:bool=false,
    chime_style:String="classic".into(),hour_count_chimes:bool=false,
    quiet_hours_enabled:bool=false, quiet_start:String="22:00".into(),quiet_end:String="07:00".into(),
    alarm_enabled:bool=false,alarm_time:String="07:00".into(),alarm_sound_enabled:bool=true,
    alarm_spoken_text:String="Time to get up".into(),time_format:String="12h".into(),
    play_startup_sound:bool=true,start_minimized:bool=false,start_with_windows:bool=false,
    minimize_to_tray:bool=false,announce_on_focus:bool=false,
    global_hotkeys_enabled:bool=false,speak_time_hotkey:String="Ctrl+Alt+T".into(),
    speech_rate:u16=150,announcement_style:String="simple".into(),
    audio_device_name:String=String::new(),system_voice:String=String::new(),
    reading_interval:u32=0,debug_logging:bool=false,
}

impl Settings {
    // The wxPython config accepted numbers stored as strings, short times
    // and out-of-range slider values. Salvage fields independently.
    fn migrate(raw: &mut serde_json::Value, defaults: &serde_json::Value) {
        use serde_json::Value;
        let Some(map) = raw.as_object_mut() else {
            return;
        };
        for (key, value) in map.iter_mut() {
            let Some(default) = defaults.get(key) else {
                continue;
            };
            match key.as_str() {
                "volume" | "speech_rate" => {
                    let (min, max) = if key == "volume" { (0, 100) } else { (50, 300) };
                    let number = value
                        .as_i64()
                        .or_else(|| value.as_str()?.trim().parse().ok());
                    *value = number
                        .map(|n| Value::from(n.clamp(min, max)))
                        .unwrap_or_else(|| default.clone());
                }
                "alarm_time" | "quiet_start" | "quiet_end" => {
                    *value = value
                        .as_str()
                        .and_then(|v| NaiveTime::parse_from_str(v.trim(), "%H:%M").ok())
                        .map(|v| Value::String(v.format("%H:%M").to_string()))
                        .unwrap_or_else(|| default.clone());
                }
                "time_format" if !matches!(value.as_str(), Some("12h" | "24h")) => {
                    *value = default.clone()
                }
                "chime_style" if !matches!(value.as_str(), Some("classic" | "grandfather")) => {
                    *value = default.clone()
                }
                "announcement_style"
                    if !matches!(value.as_str(), Some("simple" | "natural" | "precise")) =>
                {
                    *value = default.clone()
                }
                _ if std::mem::discriminant(value) != std::mem::discriminant(default) => {
                    *value = default.clone()
                }
                _ => {}
            }
        }
        // Legacy zero muted chimes, while spoken alarms remained audible.
        if let Some(volume) = map.get("volume").filter(|v| v.as_u64() != Some(0)).cloned() {
            map.insert("alarm_volume".into(), volume);
        }
    }
    pub fn load(path: &Path) -> Result<Self> {
        ensure!(
            fs::metadata(path)?.len() < 1024 * 1024,
            "Settings file too large"
        );
        let defaults = serde_json::to_value(Self::default())?;
        let bytes = fs::read(path)?;
        let mut raw: serde_json::Value =
            serde_json::from_slice(bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(&bytes))?;
        ensure!(
            raw.as_object()
                .is_some_and(|o| o.keys().any(|k| { defaults.get(k).is_some() })),
            "No AccessiClock settings found"
        );
        if raw.get("alarm_volume").is_none() && raw.get("ambient_enabled").is_none() {
            Self::migrate(&mut raw, &defaults);
        }
        let s: Self = serde_json::from_value(raw)?;
        s.validate()?;
        Ok(s)
    }
    pub fn validate(&self) -> Result<()> {
        for (label, time) in [
            ("Quiet hours start", &self.quiet_start),
            ("Quiet hours end", &self.quiet_end),
            ("Alarm", &self.alarm_time),
        ] {
            ensure!(
                time.len() == 5 && NaiveTime::parse_from_str(time, "%H:%M").is_ok(),
                "{label} must use HH:MM (00:00 to 23:59)"
            );
        }
        ensure!(
            [
                self.volume,
                self.voice_volume,
                self.tick_volume,
                self.alarm_volume
            ]
            .into_iter()
            .all(|v| v <= 100),
            "Volumes must be 0 to 100"
        );
        ensure!(
            (50..=300).contains(&self.speech_rate),
            "Rate must be 50 to 300"
        );
        ensure!(
            matches!(self.reading_interval, 0 | 1 | 5 | 10 | 15 | 30 | 60),
            "Invalid reading interval"
        );
        ensure!(
            matches!(self.time_format.as_str(), "12h" | "24h")
                && matches!(
                    self.announcement_style.as_str(),
                    "simple" | "precise" | "natural"
                )
                && matches!(self.chime_style.as_str(), "classic" | "grandfather"),
            "Unknown clock format or style"
        );
        ensure!(
            !self.alarm_enabled
                || self.alarm_sound_enabled
                || !self.alarm_spoken_text.trim().is_empty(),
            "Enable an alarm sound or enter alarm text"
        );
        ensure!(
            !serde_json::to_string(self)?.contains("\\u0000"),
            "Invalid null character"
        );
        Ok(())
    }
    pub fn save(&self, path: &Path) -> Result<()> {
        self.validate()?;
        let dir = path.parent().context("Missing settings folder")?;
        fs::create_dir_all(dir)?;
        let file = tempfile::NamedTempFile::new_in(dir)?;
        serde_json::to_writer_pretty(&file, self)?;
        file.as_file().sync_all()?;
        file.persist(path)?;
        Ok(())
    }
    pub fn spoken(&self, t: NaiveDateTime) -> String {
        let h24 = self.time_format == "24h";
        let simple = t
            .format(if h24 { "%H:%M" } else { "%-I:%M %p" })
            .to_string();
        match self.announcement_style.as_str() {
            "precise" => format!("The time is {simple}"),
            "simple" if !h24 && t.minute() == 0 => t.format("%-I %p").to_string(),
            "natural" if !h24 => match t.minute() {
                0 => t.format("%-I o'clock %p").to_string(),
                15 => t.format("quarter past %-I %p").to_string(),
                30 => t.format("half past %-I %p").to_string(),
                45 => (t + chrono::Duration::minutes(15))
                    .format("quarter to %-I %p")
                    .to_string(),
                _ => simple,
            },
            _ => simple,
        }
    }
    pub fn quiet(&self, t: NaiveDateTime) -> bool {
        let now = t.format("%H:%M").to_string();
        self.quiet_hours_enabled
            && if self.quiet_start > self.quiet_end {
                now >= self.quiet_start || now < self.quiet_end
            } else {
                now >= self.quiet_start && now < self.quiet_end
            }
    }
}
#[derive(Default)]
pub struct Scheduler {
    minute: Option<(NaiveDate, u32, u32)>,
    alarm: Option<(NaiveDate, u32, u32)>,
    second: Option<i64>,
}
#[derive(Default, Debug, PartialEq)]
pub struct Events {
    pub chimes: Vec<&'static str>,
    pub ambient: Option<&'static str>,
    pub alarm: bool,
    pub read: bool,
}
impl Scheduler {
    pub fn poll(&mut self, s: &Settings, t: NaiveDateTime) -> Events {
        let mut out = Events::default();
        let (h, m) = (t.hour(), t.minute());
        let key = (t.date(), h, m);
        if s.alarm_enabled
            && self.alarm != Some(key)
            && s.alarm_time == t.format("%H:%M").to_string()
        {
            out.alarm = true;
            self.alarm = Some(key);
        }
        let quiet = s.quiet(t);
        let sec = t.and_utc().timestamp();
        if self.second.replace(sec) != Some(sec)
            && !quiet
            && s.ambient_enabled
            && !s.tick_muted
            && s.tick_volume > 0
        {
            out.ambient = Some(if t.second().is_multiple_of(2) {
                "ambient_tick"
            } else {
                "ambient_tock"
            });
        }
        if self.minute.replace(key) == Some(key) || quiet {
            return out;
        }
        out.read = s.reading_interval > 0 && m.is_multiple_of(s.reading_interval);
        if s.minute_tick {
            out.chimes.push("tick")
        }
        let (clip, n) = match m {
            0 if s.chime_hourly => ("hour", if s.hour_count_chimes { t.hour12().1 } else { 1 }),
            30 if s.chime_half_hour => ("half_hour", 1),
            0 | 15 | 30 | 45 if s.chime_quarter_hour => (
                "quarter_hour",
                if s.chime_style == "grandfather" {
                    if m == 0 { 4 } else { m / 15 }
                } else {
                    1
                },
            ),
            _ => return out,
        };
        out.chimes.extend(std::iter::repeat_n(clip, n as usize));
        out
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn at(h: u32, m: u32) -> NaiveDateTime {
        NaiveDate::from_ymd_opt(2026, 12, 31)
            .unwrap()
            .and_hms_opt(h, m, 0)
            .unwrap()
    }
    #[test]
    fn boundary() {
        let s = Settings {
            announcement_style: "natural".into(),
            ..Default::default()
        };
        for (hour, text) in [
            (11, "quarter to 12 PM"),
            (23, "quarter to 12 AM"),
            (14, "quarter to 3 PM"),
        ] {
            assert_eq!(s.spoken(at(hour, 45)), text)
        }
    }
    #[test]
    fn alarm_survives_quiet_and_repeats_next_date() {
        let s = Settings {
            quiet_hours_enabled: true,
            alarm_enabled: true,
            alarm_time: "23:00".into(),
            ambient_enabled: true,
            reading_interval: 15,
            ..Default::default()
        };
        let mut q = Scheduler::default();
        let t = at(23, 0);
        assert_eq!(
            q.poll(&s, t),
            Events {
                alarm: true,
                ..Default::default()
            }
        );
        assert_eq!(q.poll(&s, t), Events::default());
        assert!(q.poll(&s, t + chrono::Duration::days(1)).alarm);
        assert!(s.quiet(at(22, 0)) && s.quiet(at(6, 59)) && !s.quiet(at(7, 0)));
    }
    #[test]
    fn independent_ticks() {
        let mut s = Settings {
            ambient_enabled: true,
            minute_tick: true,
            chime_quarter_hour: true,
            chime_style: "grandfather".into(),
            ..Default::default()
        };
        let mut q = Scheduler::default();
        let t = at(11, 45);
        let e = q.poll(&s, t);
        assert_eq!(
            e.chimes,
            ["tick", "quarter_hour", "quarter_hour", "quarter_hour"]
        );
        assert_eq!(e.ambient, Some("ambient_tick"));
        assert_eq!(
            q.poll(&s, t + chrono::Duration::seconds(1)).ambient,
            Some("ambient_tock")
        );
        s.tick_muted = true;
        assert_eq!(
            q.poll(&s, at(11, 46)),
            Events {
                chimes: vec!["tick"],
                ..Default::default()
            }
        );
    }
    #[test]
    fn atomic_settings() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.json");
        let mut s = Settings::default();
        s.save(&path).unwrap();
        s.quiet_start = "25:00".into();
        assert!(s.save(&path).is_err());
        assert_eq!(Settings::load(&path).unwrap().quiet_start, "22:00");
    }
    #[test]
    fn measured_intervals_and_hour_counts() {
        let mut s = Settings {
            chime_half_hour: true,
            chime_quarter_hour: true,
            hour_count_chimes: true,
            chime_style: "grandfather".into(),
            reading_interval: 15,
            ..Default::default()
        };
        let mut q = Scheduler::default();
        for h in [0, 12, 23] {
            let t = at(h, 0);
            let e = q.poll(&s, t);
            assert!(e.read);
            assert_eq!(e.chimes, vec!["hour"; if h == 23 { 11 } else { 12 }]);
            assert_eq!(q.poll(&s, t), Events::default());
            assert_eq!(q.poll(&s, at(h, 30)).chimes, ["half_hour"]);
        }
        s.chime_hourly = false;
        s.chime_half_hour = false;
        assert_eq!(q.poll(&s, at(1, 0)).chimes, ["quarter_hour"; 4]);
        assert_eq!(q.poll(&s, at(1, 30)).chimes, ["quarter_hour"; 2]);
        assert_eq!(q.poll(&s, at(1, 31)), Events::default());
    }
    #[test]
    fn daytime_and_equal_quiet_bounds() {
        let mut s = Settings {
            quiet_hours_enabled: true,
            quiet_start: "09:00".into(),
            quiet_end: "17:00".into(),
            ..Default::default()
        };
        assert!(!s.quiet(at(8, 59)));
        assert!(s.quiet(at(9, 0)));
        assert!(!s.quiet(at(17, 0)));
        s.quiet_end = s.quiet_start.clone();
        assert!(!s.quiet(at(9, 0)));
    }
    #[test]
    fn legacy_import_validates_types_and_ranges() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("config.json");
        fs::write(
            &path,
            r#"{"volume":82,"alarm_time":"05:01","chime_style":"grandfather","future":true}"#,
        )?;
        let imported = Settings::load(&path)?;
        assert_eq!(imported.volume, 82);
        assert!(!imported.ambient_enabled);
        assert_eq!(imported.alarm_time, "05:01");
        for json in [
            r#"{"volume":101,"alarm_volume":85}"#,
            r#"{"quiet_end":"25:01","alarm_volume":85}"#,
            r#"{"alarm_time":3,"alarm_volume":85}"#,
            r#"{"unrelated":false}"#,
            "broken",
        ] {
            fs::write(&path, json)?;
            assert!(Settings::load(&path).is_err())
        }
        Ok(())
    }
    #[test]
    fn alarm_can_move_on_the_same_date() {
        let mut s = Settings {
            alarm_enabled: true,
            ..Default::default()
        };
        let mut scheduler = Scheduler::default();
        assert!(scheduler.poll(&s, at(7, 0)).alarm);
        assert!(!scheduler.poll(&s, at(7, 0)).alarm);
        s.alarm_time = "14:00".into();
        assert!(scheduler.poll(&s, at(14, 0)).alarm);
        assert!(!scheduler.poll(&s, at(14, 0)).alarm);
    }
    #[test]
    fn migrate_bom_short_time_and_shared_alarm_volume() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("config.json");
        fs::write(
            &path,
            "\u{feff}{\"volume\":150,\"alarm_time\":\"7:5\",\"clock\":\"digital\",\"chime_style\":\"unknown\"}",
        )?;
        let s = Settings::load(&path)?;
        assert_eq!((s.volume, s.alarm_volume), (100, 100));
        assert_eq!(s.alarm_time, "07:05");
        assert_eq!(s.clock, "digital");
        assert_eq!(s.chime_style, "classic");
        fs::write(&path, r#"{"volume":"17"}"#)?;
        assert_eq!(Settings::load(&path)?.alarm_volume, 17);
        Ok(())
    }
    #[test]
    fn legacy_mute_keeps_alarm_but_native_mute_is_explicit() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("config.json");
        fs::write(
            &path,
            r#"{"volume":0,"alarm_enabled":true,"alarm_sound_enabled":false,"alarm_spoken_text":"Breakfast"}"#,
        )?;
        let mut s = Settings::load(&path)?;
        assert_eq!((s.volume, s.alarm_volume), (0, 85));
        assert_eq!(s.alarm_spoken_text, "Breakfast");
        assert!(Scheduler::default().poll(&s, at(7, 0)).alarm);
        s.alarm_volume = 0;
        s.save(&path)?;
        assert_eq!(Settings::load(&path)?.alarm_volume, 0);
        Ok(())
    }
}
