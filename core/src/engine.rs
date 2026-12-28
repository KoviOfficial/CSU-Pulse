use crate::{AuthError, Journal};
use anyhow::Result;

#[derive(Debug, thiserror::Error)]
pub enum Temporary {
    #[error("打卡批次暂未就绪")]
    Batch,
    #[error("服务暂不可用（HTTP {0}）")]
    Service(u16),
    #[error("服务返回异常，稍后重试")]
    Response,
    #[error("当前暂不可打卡")]
    Window,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Notice {
    Success,
    Action,
    Retry,
}

impl Notice {
    // Never forward server-provided messages or local diagnostic text to third parties.
    pub fn content(self) -> (&'static str, &'static str) {
        match self {
            Self::Success => ("已完成", "今日已完成或免打卡"),
            Self::Action => ("需要处理", "今日已暂停，请打开应用检查账号和登录状态"),
            Self::Retry => ("暂未成功", "本次未确认成功，后续执行将先查询记录"),
        }
    }
}
impl Journal {
    pub fn record(
        &mut self,
        day: &str,
        stamp: String,
        auto: bool,
        alert_success: bool,
        result: &Result<String>,
    ) -> Option<Notice> {
        self.last_run_at = stamp;
        if self.attempts_day != day {
            self.attempts_day = day.into();
            self.attempts = 0
        }
        match result {
            Ok(msg) => {
                self.completed_day = day.into();
                self.last_ok_at.clone_from(&self.last_run_at);
                self.attempts = 0;
                self.summary.clone_from(msg);
                self.paused_day.clear();
                self.last_err.clear();
                (auto && alert_success).then_some(Notice::Success)
            }
            Err(e) => {
                self.last_err = e.to_string();
                self.summary.clone_from(&self.last_err);
                if !auto {
                    return None;
                }
                self.attempts = self.attempts.saturating_add(1);
                if e.is::<AuthError>() {
                    self.paused_day = day.into();
                    Some(Notice::Action)
                } else {
                    matches!(self.attempts, 1 | 6).then_some(Notice::Retry)
                }
            }
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn transient_then_success() {
        let mut j = Journal::default();
        for i in 1..=6 {
            let result = Err(Temporary::Service(503).into());
            assert_eq!(
                j.record("day", "time".into(), true, true, &result),
                matches!(i, 1 | 6).then_some(Notice::Retry)
            );
            assert!(j.paused_day.is_empty());
        }
        assert_eq!(
            j.record("day", "time".into(), true, true, &Ok("done".into())),
            Some(Notice::Success)
        );
        assert_eq!(j.completed_day, "day");
        assert_eq!(j.attempts, 0);
    }
    #[test]
    fn only_auto_auth_pauses() {
        let mut j = Journal::default();
        let result = Err(AuthError("private".into()).into());
        assert_eq!(j.record("day", "time".into(), false, true, &result), None);
        assert!(j.paused_day.is_empty());
        assert_eq!(
            j.record("day", "time".into(), true, true, &result),
            Some(Notice::Action)
        );
        assert_eq!(j.paused_day, "day");
        assert!(!Notice::Action.content().1.contains("private"));
    }
}
