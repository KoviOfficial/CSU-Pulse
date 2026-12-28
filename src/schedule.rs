use super::*;
#[derive(Serialize, Debug, PartialEq, Clone, Copy)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Ready,
    Missing,
    Disabled,
    Mismatch,
    Unknown,
}
impl Status {
    pub fn exists(self) -> bool {
        matches!(self, Self::Ready | Self::Disabled | Self::Mismatch)
    }
    pub fn refresh(self, changed: bool, pending: bool) -> bool {
        matches!(self, Self::Ready | Self::Mismatch)
            && (changed || pending || self == Self::Mismatch)
    }
}
impl Store {
    pub(crate) fn destination(&self) -> PathBuf {
        self.dir.join("runtime-rs").join(if cfg!(windows) {
            "csu-pulse.exe"
        } else {
            "csu-pulse"
        })
    }
    pub(crate) fn status(&self, p: &Profile) -> Status {
        if self.isolated {
            return Status::Missing;
        }
        let path = self.destination();
        let status = os::inspect(p, &path).unwrap_or(Status::Unknown);
        if status == Status::Ready
            && (!path.is_file()
                || self.pending()
                || fs::read_to_string(self.dir.join("agent.version")).unwrap_or_default()
                    != env!("CARGO_PKG_VERSION"))
        {
            Status::Mismatch
        } else {
            status
        }
    }
    pub(crate) fn pending(&self) -> bool {
        self.dir.join("schedule.pending").exists()
    }
    pub(crate) fn clear_pending(&self) -> Result<()> {
        let path = self.dir.join("schedule.pending");
        if path.try_exists()? {
            fs::remove_file(path)?
        }
        Ok(())
    }
    pub(crate) fn arm(&self, p: &Profile) -> Result<()> {
        ensure!(!self.isolated, "隔离模式禁止注册系统任务");
        atomic(&self.dir.join("schedule.pending"), b"1")?;
        let dest = self.destination();
        let dir = dest.parent().context("任务目录不可用")?;
        fs::create_dir_all(dir)?;
        let exe = std::env::current_exe()?;
        if exe != dest {
            let tmp = tempfile::NamedTempFile::new_in(dir)?.into_temp_path();
            fs::copy(exe, &tmp)?;
            tmp.persist(&dest)?;
        }
        os::arm(p, &dest)?;
        ensure!(
            os::inspect(p, &dest)? == Status::Ready,
            "系统计划与配置不一致，请重新同步"
        );
        atomic(
            &self.dir.join("agent.version"),
            env!("CARGO_PKG_VERSION").as_bytes(),
        )?;
        self.clear_pending()
    }
}
#[test]
fn retry_even_without_time_change() {
    assert!(Status::Mismatch.refresh(false, false));
    assert!(Status::Ready.refresh(false, true));
    assert!(!Status::Disabled.refresh(true, true));
    assert!(!Status::Unknown.refresh(true, true));
    assert!(!Status::Missing.refresh(true, false));
}
