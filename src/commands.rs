use super::*;
impl Store {
    fn alert(&self, p: &Profile, title: &str, msg: &str, ok: bool) -> Result<()> {
        ensure!(!self.isolated, "隔离模式禁止发送通知");
        let title = format!("CSU Pulse 平安打卡 · {title}");
        let local = if p.desktop_alert {
            os::notify(&title, msg)
        } else {
            Ok(())
        };
        p.webhook(&title, msg, ok)?;
        local
    }
    fn notify(&self, p: &Profile, title: &str, msg: &str, ok: bool) {
        if let Err(e) = self.alert(p, title, msg, ok) {
            self.log(&format!("通知失败 {e}"))
        }
    }
}
#[derive(serde::Deserialize, Clone, Copy, PartialEq, Debug)]
#[serde(rename_all = "lowercase")]
pub enum Operation {
    Snapshot,
    Info,
    Profile,
    Verify,
    Punch,
    Auto,
    #[serde(rename = "schedule/arm")]
    Arm,
    #[serde(rename = "schedule/disarm")]
    Disarm,
    #[serde(rename = "vault/clear")]
    Clear,
    #[serde(rename = "alerts/test")]
    TestAlerts,
}

fn webhook(input: &Value, requested: &str, previous: &str) -> String {
    if input["clear_webhook"] == true {
        String::new()
    } else if !requested.is_empty() {
        requested.trim().into()
    } else {
        previous.into()
    }
}
fn update_credentials(
    old: &Vault,
    user: &str,
    password: &str,
    url: String,
    switched: bool,
) -> Result<Vault> {
    ensure!(password.is_empty() || !user.is_empty(), "请填写学号");
    let mut v = if switched || !password.is_empty() {
        Vault {
            username: user.into(),
            password: password.into(),
            ..Default::default()
        }
    } else {
        old.clone()
    };
    v.webhook_url = url;
    Ok(v)
}
impl Store {
    fn snapshot(&self, p: &Profile, j: &Journal, day: &str) -> Result<Value> {
        let mut v = self.vault()?;
        v.invalidate_unbound();
        let status = self.status(p);
        let text = fs::read_to_string(self.dir.join("pulse.log")).unwrap_or_default();
        let mut logs: Vec<_> = text.lines().rev().take(70).collect();
        logs.reverse();
        Ok(json!({
           "ok":true,"version":env!("CARGO_PKG_VERSION"),"today":day,"expired":p.expired(day),
           "profile":p,"journal":j,
           "schedule":{"status":status,"armed":status.exists(),"pending":self.pending(),"target":os::TASK},
           "vault_backend":os::BACKEND,"has_password":!v.password.is_empty(),"has_token":v.valid(),
           "has_cookie":!v.cas_cookie.is_empty(),"has_webhook":!v.webhook_url.is_empty(),
           "logs":logs,"isolated":self.isolated
        }))
    }
    fn profile(&self, p: &Profile, mut j: Journal, input: Value) -> Result<Value> {
        let mut next: Profile = serde_json::from_value(input["profile"].clone())?;
        next.username = next.username.trim().into();
        let old = self.vault()?;
        let password = input["password"].as_str().unwrap_or_default();
        let switched = next.username != p.username
            || (!old.username.is_empty() && old.username != next.username);
        next.webhook_url = webhook(
            &input,
            &next.webhook_url,
            if switched { "" } else { &old.webhook_url },
        );
        next.validate()?;
        let v = update_credentials(
            &old,
            &next.username,
            password,
            std::mem::take(&mut next.webhook_url),
            switched,
        )?;
        let changed = p.start() != next.start() || p.until_date != next.until_date;
        let status = self.status(p);
        ensure!(
            !changed || status != Status::Unknown,
            "无法读取系统任务，请稍后重试。定时设置未保存"
        );
        let sync = status.refresh(changed, self.pending()) && input["arming"] != true;
        if sync {
            atomic(&self.dir.join("schedule.pending"), b"1")?
        }
        if old != v {
            self.save(&v)?
        }
        if switched {
            j = Journal {
                account: next.username.clone(),
                ..Default::default()
            }
        }
        if p.until_date != next.until_date {
            j.retired = false
        }
        self.write("journal.json", &j)?;
        self.write("profile.json", &next)?;
        if sync {
            self.arm(&next)
                .context("配置已保存，系统任务待同步。请点击重新同步")?
        }
        self.log("配置已保存");
        Ok(message("配置已保存"))
    }
    fn test_alerts(&self, input: &Value) -> Result<Value> {
        let mut temp: Profile = if input.is_null() {
            self.read("profile.json")?
        } else {
            serde_json::from_value(input.clone())?
        };
        let previous = if input.is_null() && !temp.webhook_url.is_empty() {
            temp.webhook_url.clone()
        } else {
            self.vault()?.webhook_url
        };
        temp.webhook_url = webhook(input, &temp.webhook_url, &previous);
        temp.validate()?;
        ensure!(
            temp.desktop_alert || !temp.webhook_url.is_empty(),
            "请启用通知渠道"
        );
        self.alert(&temp, "通知测试", &stamp(), true)?;
        Ok(message("测试通知已发送"))
    }
    pub(crate) fn run(&self, op: Operation, input: Value) -> Result<Value> {
        if op == Operation::TestAlerts {
            return self.test_alerts(&input);
        }
        let _guard = self.lock()?;
        if op == Operation::Disarm {
            ensure!(!self.isolated, "隔离模式禁止修改任务");
            os::disarm()?;
            self.clear_pending()?;
            return Ok(message("已停用定时任务"));
        }
        if op == Operation::Clear {
            ensure!(!self.isolated, "隔离模式禁止修改凭据");
            match self.vault() {
                Ok(v) if !v.webhook_url.is_empty() => self.save(&Vault {
                    webhook_url: v.webhook_url,
                    ..Default::default()
                })?,
                _ => os::clear(&self.dir)?,
            }
            self.log("已清除账号凭据");
            return Ok(message("已清除密码与会话"));
        }
        let mut p: Profile = self.read("profile.json")?;
        let time = now();
        let day = time.date_naive().to_string();
        let mut j = self.journal(&p.username)?;
        if op == Operation::Auto {
            p.validate()?;
            match p.decide(&j, time) {
                Decision::Skip(msg) => return Ok(message(msg)),
                Decision::Retire => {
                    let first = !j.retired;
                    j.retired = true;
                    j.summary = "停止日期已过，计划已结束".into();
                    j.last_run_at = stamp();
                    self.write("journal.json", &j)?;
                    self.log(&j.summary);
                    if !self.isolated {
                        if first {
                            if let Ok(v) = self.vault() {
                                if p.webhook_url.is_empty() {
                                    p.webhook_url = v.webhook_url
                                }
                            }
                            self.notify(&p, "计划已结束", &j.summary, true)
                        }
                        self.clear_pending()?;
                        os::disarm()?
                    }
                    return Ok(message(&j.summary));
                }
                Decision::Run => {}
            }
        }
        self.migrate(&mut p)?;
        match op {
            Operation::Snapshot | Operation::Info => return self.snapshot(&p, &j, &day),
            Operation::Profile => return self.profile(&p, j, input),
            _ => {}
        }
        p.validate()?;
        let mut v = self.vault()?;
        if v.username == p.username || v.username.is_empty() {
            p.webhook_url.clone_from(&v.webhook_url)
        }
        if p.username.is_empty() || v.username != p.username || !v.configured() {
            if op == Operation::Auto {
                let failure = Err(pulse_core::AuthError("请重新保存匹配的账号密码".into()).into());
                j.record(&day, stamp(), true, false, &failure);
                self.write("journal.json", &j)?;
                self.notify(&p, "需要处理", "凭据缺失或不匹配，今日已暂停", false);
            }
            bail!("请保存匹配的账号密码")
        }
        let trace = |s: &str| self.log(s);
        match op {
            Operation::Verify => {
                ensure!(v.configured(), "请先填写学号密码");
                v.session_user.clear();
                v.invalidate_unbound();
                Portal::new(&mut v, &trace)?.refresh()?;
                self.save(&v)?;
                j.paused_day.clear();
                j.last_err.clear();
                j.summary = "验证登录成功".into()
            }
            Operation::Arm => {
                ensure!(v.configured(), "请先保存凭据");
                ensure!(!p.expired(&day), "停止日期已过");
                self.arm(&p)?;
                j.retired = false;
                j.summary = "已同步系统定时任务".into()
            }
            Operation::Punch | Operation::Auto => {
                let auto = op == Operation::Auto;
                let old = v.clone();
                let result = Portal::new(&mut v, &trace)
                    .and_then(|mut client| client.punch(p.coordinates()));
                if old != v {
                    if let Err(e) = self.save(&v) {
                        self.log(&format!("保存会话失败 {e}"))
                    }
                }
                let notice = j.record(&day, stamp(), auto, p.alert_on_success, &result);
                self.write("journal.json", &j)?;
                if let Some(n) = notice {
                    let (title, body) = n.content();
                    self.notify(&p, title, body, n == Notice::Success)
                }
                result?;
                self.log(&j.summary);
                return Ok(message(&j.summary));
            }
            _ => bail!("不可用的操作"),
        }
        self.write("journal.json", &j)?;
        self.log(&j.summary);
        Ok(message(&j.summary))
    }
}
fn message(text: &str) -> Value {
    json!({"ok":true,"message":text})
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn account_change_discards_session() -> Result<()> {
        let old = Vault {
            username: "A".into(),
            token: "t".into(),
            cas_cookie: "cookie".into(),
            password: "old".into(),
            session_user: "A".into(),
            ..Default::default()
        };
        let v = update_credentials(&old, "B", "", "".into(), true)?;
        assert!(!v.configured() && v.cas_cookie.is_empty() && v.token.is_empty());
        let mut legacy = old;
        legacy.session_user.clear();
        legacy.invalidate_unbound();
        assert!(legacy.token.is_empty() && legacy.cas_cookie.is_empty() && legacy.configured());
        Ok(())
    }
    #[test]
    fn notification_test_does_not_save() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let store = Store {
            dir: temp.path().into(),
            isolated: true,
        };
        store.write("journal.json", &json!({"paused_day":"today"}))?;
        let before = fs::read(store.dir.join("journal.json"))?;
        assert!(store
            .run(
                Operation::TestAlerts,
                json!({"desktop_alert":true,"webhook_url":"https://example.invalid/test"})
            )
            .is_err());
        assert_eq!(before, fs::read(store.dir.join("journal.json"))?);
        assert!(!store.dir.join("profile.json").exists());
        store.run(Operation::Profile, json!({"profile":{"minute":20}}))?;
        assert_eq!(store.read::<Journal>("journal.json")?.paused_day, "today");
        Ok(())
    }
    #[test]
    fn damaged_journal_is_preserved() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let store = Store {
            dir: temp.path().into(),
            isolated: true,
        };
        fs::write(temp.path().join("journal.json"), "{")?;
        let snap = store.run(Operation::Snapshot, Value::Null)?;
        assert_eq!(snap["journal"]["completed_day"], "");
        assert!(fs::read_dir(temp.path())?.flatten().any(|e| e
            .file_name()
            .to_string_lossy()
            .starts_with("journal.corrupt-")
            && fs::read(e.path()).unwrap() == b"{"));
        assert!(store.read::<Journal>("journal.json").is_ok());
        Ok(())
    }
}
