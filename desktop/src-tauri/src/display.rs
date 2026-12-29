use crate::model::{CardScene, DeviceSettings, Result};
use chrono::{DateTime, Timelike, Utc};
use serde::{Deserialize, Serialize};
use serde_json::json;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
pub struct IdleClockSettings {
    pub enabled: bool,
    pub idle_seconds: u32,
    pub style: String,
    pub hour_format: String,
    pub show_seconds: bool,
    pub show_date: bool,
    pub brightness: u32,
    pub position_drift: bool,
    pub fade_seconds: u32,
}
impl Default for IdleClockSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            idle_seconds: 300,
            style: "digital".into(),
            hour_format: "24h".into(),
            show_seconds: false,
            show_date: true,
            brightness: 8,
            position_drift: true,
            fade_seconds: 2,
        }
    }
}
/// Local wall-clock interval [start, end); start > end wraps midnight.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
pub struct IdlePolicy {
    pub scheduled: bool,
    pub start_minute: u16,
    pub end_minute: u16,
    pub action: String,
}
impl Default for IdlePolicy {
    fn default() -> Self {
        Self { scheduled: false, start_minute: 23 * 60, end_minute: 7 * 60, action: "clock".into() }
    }
}
impl IdlePolicy {
    pub fn validate(&self) -> Result<()> {
        if self.start_minute >= 1440 || self.end_minute >= 1440 || self.start_minute == self.end_minute {
            return Err("屏保开始和唤醒时间须为一天内的两个不同时刻".into());
        }
        if !matches!(self.action.as_str(), "clock" | "off") {
            return Err("未知屏保方式".into());
        }
        Ok(())
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DisplayRuntimeState {
    pub state: String,
    pub reason: String,
    pub effective_brightness: f64,
    pub target_brightness: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub brightness_cap: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit_reason: Option<String>,
    pub idle_seconds: f64,
    #[serde(default)]
    pub idle_phase: Option<String>,
    #[serde(default)]
    pub can_standby: bool,
    pub warning: Option<String>,
}
pub fn validate(idle: &IdleClockSettings) -> Result<()> {
    if !(15..=86400).contains(&idle.idle_seconds)
        || !["digital", "minimal"].contains(&idle.style.as_str())
        || !["24h", "12h"].contains(&idle.hour_format.as_str())
        || !(1..=30).contains(&idle.brightness)
        || idle.fade_seconds > 10
    {
        return Err("待机时钟设置超出范围".into());
    }
    Ok(())
}
pub fn preview(
    settings: &DeviceSettings,
    width: u32,
    height: u32,
    at: Option<&str>,
) -> Result<CardScene> {
    validate(&settings.idle_clock)?;
    if !(64..=2048).contains(&width) || !(64..=2048).contains(&height) {
        return Err("预览尺寸须为64–2048像素".into());
    }
    let t = match at {
        Some(t) => DateTime::parse_from_rfc3339(t)
            .map_err(|_| "预览时间须为ISO8601".to_string())?
            .with_timezone(&Utc),
        None => Utc::now(),
    };
    let tz = settings
        .time_zone
        .parse::<chrono_tz::Tz>()
        .map_err(|_| "未知时区".to_string())?;
    let local = crate::zones::local(t, tz);
    let c = &settings.idle_clock;
    let format = match (c.hour_format.as_str(), c.show_seconds) {
        ("12h", true) => "%I:%M:%S",
        ("12h", false) => "%I:%M",
        (_, true) => "%H:%M:%S",
        _ => "%H:%M",
    };
    let minimal = c.style == "minimal";
    let scale = (width as f64 / 1024.).min(height as f64 / 768.);
    let size = (((if minimal { 104. } else { 128. }) * scale).round() as i32).clamp(24, 256);
    let offsets = [
        (-1, -1),
        (0, -1),
        (1, -1),
        (1, 0),
        (1, 1),
        (0, 1),
        (-1, 1),
        (-1, 0),
    ];
    let phase = (t.timestamp().div_euclid(60).rem_euclid(8)) as usize;
    let (dx, dy) = if c.position_drift {
        let step = (6. * scale).round() as i32;
        (step * offsets[phase].0, step * offsets[phase].1)
    } else {
        (0, 0)
    };
    let top = height as i32 / 2 - (size as f64 * 0.85) as i32 + dy;
    let mut nodes = vec![
        json!({"id":"idle-time","type":"text","x":width as i32/10+dx,"y":top,"width":width*8/10,"height":size*2,"text":local.format(format).to_string(),"fontSize":size,"color":if minimal{"#B6B6B6"}else{"#E8E8E8"},"align":"center"}),
    ];
    if c.hour_format == "12h" {
        nodes.push(json!({"id":"idle-period","type":"text","x":width as i32/10+dx,"y":top+size*7/5,"width":width*8/10,"height":(44.*scale)as i32,"text":if local.hour()<12{"AM"}else{"PM"},"fontSize":(18.*scale)as i32,"color":"#858585","align":"center"}));
    }
    if c.show_date {
        nodes.push(json!({"id":"idle-date","type":"text","x":width as i32/10+dx,"y":top+size*9/5,"width":width*8/10,"height":(56.*scale)as i32,"text":local.format("%Y.%m.%d").to_string(),"fontSize":(24.*scale)as i32,"color":"#787878","align":"center"}));
    }
    let scene: CardScene = serde_json::from_value(
        json!({"width":width,"height":height,"background":"#000000","nodes":nodes}),
    )
    .map_err(|_| "无法构造待机预览".to_string())?;
    crate::lua::validate_scene(&scene)?;
    Ok(scene)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn old_settings_migrate() {
        let mut json = serde_json::to_value(DeviceSettings::default()).unwrap();
        json.as_object_mut().unwrap().remove("idleClock");
        json.as_object_mut().unwrap().remove("idlePolicy");
        let s: DeviceSettings = serde_json::from_value(json).unwrap();
        assert!(!s.idle_clock.enabled);
        assert_eq!(s.idle_clock.idle_seconds, 300);
        assert_eq!(s.idle_clock.fade_seconds, 2);
        assert_eq!(s.idle_policy, IdlePolicy::default());
    }
    #[test]
    fn nightly_policy_round_trip() {
        let mut p: IdlePolicy = serde_json::from_value(json!({"scheduled":true,"action":"off"})).unwrap();
        assert_eq!(json!(p),json!({"scheduled":true,"startMinute":1380,"endMinute":420,"action":"off"}));
        assert!(p.validate().is_ok());
        p.end_minute = 1380;
        assert!(p.validate().is_err());
        p.end_minute = 1440;
        assert!(p.validate().is_err());
        p.end_minute = 0;
        p.action = "suspend".into();
        assert!(p.validate().is_err());
    }
    #[test]
    fn preview_uses_zone_and_never_changes_state() {
        let mut s = DeviceSettings::default();
        s.time_zone = "Asia/Tokyo".into();
        s.idle_clock.show_seconds = true;
        let scene = preview(&s, 2048, 1536, Some("2026-12-01T23:01:02Z")).unwrap();
        assert_eq!(scene.nodes[0].text.as_deref(), Some("08:01:02"));
        assert_eq!(scene.background, "#000000");
        assert!(scene.nodes[0].font_size.unwrap() <= 256.);
        assert!(!s.idle_clock.enabled);
        s.theme = "light".into();
        assert_eq!(preview(&s, 2048, 1536, None).unwrap().background, "#000000");
        s.idle_clock.fade_seconds = 11;
        assert!(preview(&s, 800, 480, None).is_err());
    }
}
