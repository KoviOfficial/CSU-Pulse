mod engine;
pub use engine::{Notice, Temporary};
mod portal;
use anyhow::{ensure, Result};
use chrono::{DateTime, FixedOffset, NaiveDate, Timelike, Utc};
pub use portal::{AuthError, Portal, Vault};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::time::Duration;
use url::Url;

pub fn now() -> DateTime<FixedOffset> {
    Utc::now().with_timezone(&FixedOffset::east_opt(28800).unwrap())
}
#[derive(Serialize, Deserialize, Clone)]
#[serde(default)]
pub struct Profile {
    pub username: String,
    pub lon: f64,
    pub lat: f64,
    pub place_name: String,
    pub scatter_radius_m: f64,
    pub hour: u32,
    pub minute: u32,
    pub until_date: String,
    pub desktop_alert: bool,
    pub alert_on_success: bool,
    #[serde(skip_serializing)]
    pub webhook_url: String,
    pub webhook_driver: String,
}
impl Default for Profile {
    fn default() -> Self {
        Self {
            username: String::new(),
            lon: 112.9362,
            lat: 28.1615,
            place_name: "潇湘校区（参考点）".into(),
            scatter_radius_m: 15.,
            hour: 20,
            minute: 0,
            until_date: "2027-06-30".into(),
            desktop_alert: true,
            alert_on_success: true,
            webhook_url: String::new(),
            webhook_driver: "auto".into(),
        }
    }
}
#[derive(Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Journal {
    pub account: String,
    pub completed_day: String,
    pub paused_day: String,
    pub summary: String,
    pub last_run_at: String,
    pub last_ok_at: String,
    pub last_err: String,
    pub attempts_day: String,
    pub attempts: u32,
    pub retired: bool,
}
#[derive(Debug, PartialEq)]
pub enum Decision {
    Retire,
    Skip(&'static str),
    Run,
}
impl Profile {
    pub fn validate(&self) -> Result<()> {
        ensure!(
            self.lon.abs() <= 180. && self.lat.abs() <= 90. && (self.lon != 0. || self.lat != 0.),
            "经纬度无效"
        );
        ensure!(
            (0.0..=200.).contains(&self.scatter_radius_m),
            "微调范围应在 0 到 200 米之间"
        );
        ensure!(self.hour < 24 && self.minute < 60, "时间无效");
        ensure!(
            self.until_date.is_empty()
                || self
                    .until_date
                    .parse::<NaiveDate>()
                    .is_ok_and(|d| d.to_string() == self.until_date),
            "停止日期无效"
        );
        ensure!(
            self.webhook_url.is_empty()
                || Url::parse(&self.webhook_url)
                    .is_ok_and(|u| matches!(u.scheme(), "http" | "https") && u.has_host()),
            "Webhook 地址无效"
        );
        Ok(())
    }
    pub fn expired(&self, day: &str) -> bool {
        !self.until_date.is_empty() && day > self.until_date.as_str()
    }
    pub fn start(&self) -> u32 {
        self.hour * 60 + self.minute
    }
    pub fn slots(&self) -> impl Iterator<Item = u32> {
        (self.start()..=1435.max(self.start())).step_by(5)
    }
    pub fn decide(&self, j: &Journal, t: DateTime<FixedOffset>) -> Decision {
        let day = t.date_naive().to_string();
        if self.expired(&day) {
            Decision::Retire
        } else if j.completed_day == day {
            Decision::Skip("今日已完成")
        } else if j.paused_day == day {
            Decision::Skip("今日已暂停")
        } else if t.hour() * 60 + t.minute() < self.start() {
            Decision::Skip("未到设定时间")
        } else {
            Decision::Run
        }
    }
    pub fn coordinates(&self) -> (f64, f64) {
        let r = self.scatter_radius_m * rand::random::<f64>().sqrt() / 111320.;
        let a = rand::random::<f64>() * std::f64::consts::TAU;
        let round = |v: f64| (v * 1e6).round() / 1e6;
        (
            round(self.lon + r * a.sin() / self.lat.to_radians().cos().max(0.01)),
            round(self.lat + r * a.cos()),
        )
    }

    fn driver(&self) -> &str {
        if !matches!(self.webhook_driver.as_str(), "auto" | "") {
            return &self.webhook_driver;
        }
        if let Ok(url) = Url::parse(&self.webhook_url) {
            let h = url.host_str().unwrap_or_default();
            for (domain, driver) in [
                ("api.day.app", "bark"),
                ("feishu.cn", "feishu"),
                ("larksuite.com", "feishu"),
                ("dingtalk.com", "dingtalk"),
                ("qyapi.weixin.qq.com", "wecom"),
                ("sctapi.ftqq.com", "serverchan"),
            ] {
                if h == domain || h.ends_with(&format!(".{domain}")) {
                    return driver;
                }
            }
        }
        "json"
    }
    pub fn webhook(&self, title: &str, body: &str, ok: bool) -> Result<()> {
        if self.webhook_url.is_empty() {
            return Ok(());
        }
        let req = reqwest::blocking::Client::builder()
            .timeout(Duration::from_secs(12))
            .redirect(reqwest::redirect::Policy::none())
            .build()?
            .post(&self.webhook_url);
        let text = format!("{title}\n{body}");
        let kind = self.driver();
        let req = match kind {
            "bark" => req.json(&json!({"title":title,"body":body,"group":"CSU Pulse"})),
            "feishu" => req.json(&json!({"msg_type":"text","content":{"text":text}})),
            "dingtalk" | "wecom" => req.json(&json!({"msgtype":"text","text":{"content":text}})),
            "serverchan" => req.form(&[("title", title), ("desp", body)]),
            _ => req.json(&json!({"title":title,"body":body,"ok":ok,"time":now().to_rfc3339()})),
        };
        let res = req.send().map_err(|e| e.without_url())?;
        ensure!(res.status().is_success(), "Webhook HTTP {}", res.status());
        if matches!(kind, "feishu" | "wecom" | "dingtalk" | "serverchan") {
            let v: serde_json::Value = serde_json::from_reader(std::io::Read::take(res, 8192))?;
            for field in ["code", "StatusCode", "errcode"] {
                if let Some(code) = v.get(field) {
                    ensure!(code == 0 || code == "0", "通知服务返回错误 {code}")
                }
            }
        }
        Ok(())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn decisions() {
        let p = Profile::default();
        let mut j = Journal::default();
        let t = |s: &str| DateTime::parse_from_rfc3339(s).unwrap();
        assert_eq!(p.slots().count(), 48);
        assert_eq!(p.slots().last(), Some(1435));
        assert_eq!(p.decide(&j, t("2027-06-30T20:00:00+08:00")), Decision::Run);
        assert!(matches!(
            p.decide(&j, t("2027-06-30T19:59:00+08:00")),
            Decision::Skip(_)
        ));
        j.completed_day = "2027-06-30".into();
        assert!(matches!(
            p.decide(&j, t("2027-06-30T23:55:00+08:00")),
            Decision::Skip(_)
        ));
        assert_eq!(
            p.decide(&j, t("2027-07-01T00:00:00+08:00")),
            Decision::Retire
        )
    }
    #[test]
    fn legacy_profile() -> Result<()> {
        let p: Profile = serde_json::from_str(r#"{"lon":112.5,"minute":45,"username":"fixture"}"#)?;
        p.validate()?;
        assert_eq!(p.start(), 1245);
        for _ in 0..100 {
            let (x, y) = p.coordinates();
            assert!(((x - p.lon) * p.lat.to_radians().cos()).hypot(y - p.lat) * 111320.0 < 15.2)
        }
        assert!(Profile { hour: 24, ..p }.validate().is_err());
        Ok(())
    }
    #[test]
    fn notifications() {
        for (host, want) in [
            ("open.feishu.cn", "feishu"),
            ("api.day.app", "bark"),
            ("oapi.dingtalk.com", "dingtalk"),
            ("qyapi.weixin.qq.com", "wecom"),
            ("sctapi.ftqq.com", "serverchan"),
            ("api.day.app.example.org", "json"),
        ] {
            assert_eq!(
                Profile {
                    webhook_url: format!("https://{host}/"),
                    ..Default::default()
                }
                .driver(),
                want
            )
        }
    }
}
