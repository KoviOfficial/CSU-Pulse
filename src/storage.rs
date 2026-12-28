use super::*;
pub(crate) struct Store {
    pub(crate) dir: PathBuf,
    pub(crate) isolated: bool,
}
impl Store {
    pub(crate) fn open() -> Result<Self> {
        let custom = std::env::var_os("CSU_PULSE_HOME").filter(|v| !v.is_empty());
        let isolated = custom.is_some();
        let dir = match custom {
            Some(v) => PathBuf::from(v),
            None => os::home()?,
        };
        if !dir.is_dir() {
            fs::create_dir_all(&dir)?;
        }
        Ok(Self { dir, isolated })
    }
    pub(crate) fn lock(&self) -> Result<fs::File> {
        // Keep a stable inode. The kernel releases this lock even on process termination.
        let file = fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(self.dir.join("pulse-rs.lock"))?;
        file.try_lock().context("另一个操作正在执行，请稍后重试")?;
        Ok(file)
    }
    pub(crate) fn journal(&self, account: &str) -> Result<Journal> {
        let mut j: Journal = match self.read("journal.json") {
            Ok(j) => j,
            Err(e) if e.is::<serde_json::Error>() => {
                let path = self.dir.join("journal.json");
                let mut backup = tempfile::Builder::new()
                    .prefix("journal.corrupt-")
                    .suffix(".json")
                    .tempfile_in(&self.dir)?;
                backup.write_all(&fs::read(path)?)?;
                backup.as_file().sync_all()?;
                backup.keep()?;
                self.log("状态文件损坏，已备份。下次执行将先查询学校记录");
                let reset = Journal {
                    account: account.into(),
                    ..Default::default()
                };
                self.write("journal.json", &reset)?;
                reset
            }
            Err(e) => return Err(e),
        };
        if !j.account.is_empty() && j.account != account {
            j = Journal::default()
        }
        j.account = account.into();
        Ok(j)
    }
    pub(crate) fn migrate(&self, p: &mut Profile) -> Result<()> {
        if self.isolated || p.webhook_url.is_empty() {
            return Ok(());
        }
        let mut v = self.vault()?;
        v.webhook_url = std::mem::take(&mut p.webhook_url);
        self.save(&v)?;
        // Both steps are atomic and repeating the same migration is safe.
        self.write("profile.json", p)
    }
    pub(crate) fn read<T: Default + DeserializeOwned>(&self, name: &str) -> Result<T> {
        let path = self.dir.join(name);
        match fs::read(path) {
            Ok(data) => serde_json::from_slice(&data).with_context(|| format!("{name} 格式错误")),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(T::default()),
            Err(e) => Err(e.into()),
        }
    }
    pub(crate) fn write(&self, name: &str, value: &impl Serialize) -> Result<()> {
        atomic(&self.dir.join(name), &serde_json::to_vec_pretty(value)?)
    }
    pub(crate) fn log(&self, msg: &str) {
        let path = self.dir.join("pulse.log");
        if path.metadata().is_ok_and(|m| m.len() > 524288) {
            let _ = fs::rename(&path, self.dir.join("pulse.log.prev"));
        }
        if let Ok(mut f) = fs::OpenOptions::new().create(true).append(true).open(path) {
            let _ = writeln!(f, "{} {}", stamp(), msg.replace(['\n', '\r'], " "));
        }
    }
    pub(crate) fn vault(&self) -> Result<Vault> {
        if self.isolated {
            Ok(Vault::default())
        } else {
            os::load(&self.dir)
        }
    }
    pub(crate) fn save(&self, v: &Vault) -> Result<()> {
        ensure!(!self.isolated, "隔离模式禁止写入真实凭据");
        os::save(&self.dir, v)
    }
}
