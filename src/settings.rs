use std::{
    fs::{self, File},
    io::Write,
    num::NonZeroU32,
    path::{Path, PathBuf},
};

use anyhow::{Context, Result, ensure};
use librqbit::limits::LimitsConfig;
use serde::{Deserialize, Serialize};
use tempfile::NamedTempFile;

pub const MIN_LIMIT: u32 = 16;
// The rate limiter accounts for each byte at nanosecond resolution.
pub const MAX_LIMIT: u32 = 1_000_000_000 / 1024;

#[derive(Clone, Serialize, Deserialize)]
pub struct Settings {
    pub download_dir: PathBuf,
    pub download_limit: u32,
    pub upload_limit: u32,
}

impl Settings {
    pub fn load(state_dir: &Path) -> Result<Self> {
        let path = state_dir.join("settings.json");
        let settings = match fs::read(path) {
            Ok(data) => serde_json::from_slice(&data).context("无法读取设置")?,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => Self {
                download_dir: dirs::download_dir()
                    .or_else(dirs::home_dir)
                    .unwrap_or_else(|| state_dir.to_path_buf())
                    .join("MyBit"),
                download_limit: 0,
                upload_limit: 0,
            },
            Err(err) => return Err(err).context("无法读取设置文件"),
        };
        settings.validate()?;
        Ok(settings)
    }

    pub fn save(&self, state_dir: &Path) -> Result<()> {
        self.validate()?;
        let mut pending = NamedTempFile::new_in(state_dir).context("无法创建设置文件")?;
        serde_json::to_writer_pretty(&mut pending, self)?;
        pending.write_all(b"\n")?;
        pending.as_file().sync_all()?;
        pending
            .persist(state_dir.join("settings.json"))
            .context("无法保存设置")?;
        Ok(())
    }

    fn validate(&self) -> Result<()> {
        ensure!(
            self.download_dir.is_absolute() && self.download_dir.to_str().is_some(),
            "请选择有效的下载目录"
        );
        for limit in [self.download_limit, self.upload_limit] {
            ensure!(
                limit == 0 || (MIN_LIMIT..=MAX_LIMIT).contains(&limit),
                "限速应为 0，或 {MIN_LIMIT} 至 {MAX_LIMIT} KiB/s"
            );
        }
        Ok(())
    }

    pub fn limits(&self) -> LimitsConfig {
        LimitsConfig {
            download_bps: NonZeroU32::new(self.download_limit * 1024),
            upload_bps: NonZeroU32::new(self.upload_limit * 1024),
        }
    }
}

pub fn state_dir() -> Result<PathBuf> {
    Ok(dirs::data_local_dir()
        .context("无法找到系统应用数据目录")?
        .join("MyBit"))
}

pub fn lock_session(state_dir: &Path) -> Result<File> {
    fs::create_dir_all(state_dir).context("无法创建应用数据目录")?;
    let file = File::options()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(state_dir.join("session.lock"))
        .context("无法打开会话锁")?;
    file.try_lock()
        .context("无法锁定会话，请检查 MyBit 是否已打开")?;
    Ok(file)
}
