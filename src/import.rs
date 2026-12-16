use std::{
    collections::HashSet,
    net::SocketAddr,
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

use anyhow::{Context, Result, bail, ensure};
use bytes::Bytes;
use librqbit::{AddTorrent, AddTorrentOptions, AddTorrentResponse, Magnet, Session, dht::Id20};
use tokio::io::AsyncReadExt;

const MAX_TORRENT_BYTES: u64 = 64 * 1024 * 1024;
const METADATA_TIMEOUT: Duration = Duration::from_secs(90);

pub enum Source {
    Torrent(PathBuf),
    Magnet(String),
}

pub struct ImportFile {
    pub index: usize,
    pub path: String,
    pub size: u64,
    pub checked: bool,
}

pub struct Prepared {
    pub name: String,
    pub files: Vec<ImportFile>,
    hash: Id20,
    bytes: Bytes,
    peers: Vec<SocketAddr>,
}

pub enum Preview {
    Files(Prepared),
    Existing(usize),
}

#[derive(Clone, Copy)]
pub struct Started {
    pub id: usize,
    pub existing: bool,
}

pub async fn prepare(session: &Arc<Session>, source: Source) -> Result<Preview> {
    let add = match source {
        Source::Torrent(path) => {
            let mut data = Vec::new();
            tokio::fs::File::open(&path)
                .await
                .with_context(|| format!("无法打开 {}", path.display()))?
                .take(MAX_TORRENT_BYTES + 1)
                .read_to_end(&mut data)
                .await
                .context("无法读取种子文件")?;
            ensure!(
                data.len() as u64 <= MAX_TORRENT_BYTES,
                "种子文件超过 64 MiB"
            );
            AddTorrent::from_bytes(data)
        }
        Source::Magnet(text) => {
            let text = text.trim();
            ensure!(text.len() <= 65_536, "磁力链接过长");
            let magnet = Magnet::parse(text).context("请输入有效的磁力链接或 v1 信息哈希")?;
            let hash = magnet
                .as_id20()
                .context("磁力链接需要包含 BitTorrent v1 信息哈希")?;
            if let Some(existing) = session.get(hash.into()) {
                return Ok(Preview::Existing(existing.id()));
            }
            let url = match text.split_once(':') {
                Some((_, rest)) => format!("magnet:{rest}"),
                None => hash.as_string(),
            };
            AddTorrent::from_url(url)
        }
    };
    let response = tokio::time::timeout(
        METADATA_TIMEOUT,
        session.add_torrent(
            add,
            Some(AddTorrentOptions {
                list_only: true,
                output_folder: Some(String::new()),
                ..Default::default()
            }),
        ),
    )
    .await
    .context("90 秒内未取得种子信息，可能暂时没有可连接的节点")?
    .context("无法读取种子信息")?;

    let AddTorrentResponse::ListOnly(preview) = response else {
        bail!("下载引擎未返回文件列表");
    };
    if let Some(existing) = session.get(preview.info_hash.into()) {
        return Ok(Preview::Existing(existing.id()));
    }

    let only_files = preview
        .only_files
        .map(|ids| ids.into_iter().collect::<HashSet<_>>());
    let mut files = Vec::new();
    let mut path_keys = Vec::new();
    for (index, file) in preview.info.iter_file_details().enumerate() {
        let attrs = file.attrs();
        if attrs.padding {
            continue;
        }
        ensure!(!attrs.symlink, "该种子包含符号链接");
        let mut key = Vec::new();
        for part in file.filename.iter_components() {
            ensure!(
                valid_component(&part),
                "种子中有 Windows 无法保存的文件名：{part}"
            );
            key.push(part.to_uppercase());
        }
        path_keys.push(key);
        files.push(ImportFile {
            index,
            path: file.filename.to_string(),
            size: file.len,
            checked: only_files.as_ref().is_none_or(|ids| ids.contains(&index)),
        });
    }
    ensure!(!files.is_empty(), "种子内没有可下载的文件");
    path_keys.sort_unstable();
    ensure!(
        path_keys
            .windows(2)
            .all(|paths| !paths[1].starts_with(&paths[0])),
        "种子内的文件路径在 Windows 上冲突"
    );
    let name = preview
        .info
        .name()
        .filter(|name| !name.trim().is_empty())
        .map(|name| name.into_owned())
        .unwrap_or_else(|| files[0].path.clone());
    let peers = if preview.info.info().private {
        Vec::new()
    } else {
        preview.seen_peers
    };
    Ok(Preview::Files(Prepared {
        name,
        files,
        hash: preview.info_hash,
        bytes: preview.torrent_bytes,
        peers,
    }))
}

pub async fn start(
    session: &Arc<Session>,
    prepared: &Prepared,
    destination: &Path,
    selected: Vec<usize>,
) -> Result<Started> {
    if let Some(existing) = session.get(prepared.hash.into()) {
        return Ok(Started {
            id: existing.id(),
            existing: true,
        });
    }
    ensure!(!selected.is_empty(), "请至少选择一个文件");
    ensure!(
        destination.is_absolute() && destination.to_str().is_some(),
        "请选择有效的下载目录"
    );
    let dir = reserve_folder(destination, &prepared.name, &prepared.hash.as_string()[..8]).await?;
    let output_folder = dir.to_str().context("下载目录的名称无法读取")?.to_owned();
    let added = session
        .add_torrent(
            AddTorrent::from_bytes(prepared.bytes.clone()),
            Some(AddTorrentOptions {
                output_folder: Some(output_folder),
                only_files: (selected.len() != prepared.files.len()).then_some(selected),
                initial_peers: Some(prepared.peers.clone()),
                ..Default::default()
            }),
        )
        .await;
    if !matches!(added, Ok(AddTorrentResponse::Added(..)))
        && session
            .get(prepared.hash.into())
            .is_none_or(|handle| handle.output_folder() != dir)
    {
        // Only release an empty directory reserved for this attempt.
        let _ = tokio::fs::remove_dir(&dir).await;
    }
    match added.context("无法开始下载")? {
        AddTorrentResponse::Added(id, _) => Ok(Started {
            id,
            existing: false,
        }),
        AddTorrentResponse::AlreadyManaged(id, _) => Ok(Started { id, existing: true }),
        AddTorrentResponse::ListOnly(_) => bail!("下载引擎未创建任务"),
    }
}

async fn reserve_folder(base: &Path, name: &str, hash: &str) -> Result<PathBuf> {
    tokio::fs::create_dir_all(base)
        .await
        .context("无法创建下载目录")?;
    let mut title: String = name
        .trim()
        .chars()
        .map(|character| {
            if valid_character(character) {
                character
            } else {
                '_'
            }
        })
        .take(60)
        .collect();
    title.truncate(title.trim_end_matches([' ', '.']).len());
    if title.is_empty() || title == "." || title == ".." {
        title = "BT 下载".to_owned();
    }
    if reserved_name(&title) {
        title.insert(0, '_');
    }
    for attempt in 1..=1000 {
        let folder_name = if attempt == 1 {
            format!("{title} [{hash}]")
        } else {
            format!("{title} [{hash}] ({attempt})")
        };
        let folder = base.join(folder_name);
        match tokio::fs::create_dir(&folder).await {
            Ok(()) => return Ok(folder),
            Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(err) => return Err(err).with_context(|| format!("无法创建 {}", folder.display())),
        }
    }
    bail!("下载目录下有过多重名文件夹");
}

fn valid_component(name: &str) -> bool {
    !name.is_empty()
        && !name.ends_with([' ', '.'])
        && name.encode_utf16().count() <= 255
        && name.chars().all(valid_character)
        && !reserved_name(name)
}

fn valid_character(character: char) -> bool {
    !character.is_control()
        && !matches!(
            character,
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*'
        )
}

fn reserved_name(name: &str) -> bool {
    let stem = name
        .split('.')
        .next()
        .unwrap_or_default()
        .trim_end()
        .to_ascii_uppercase();
    matches!(
        stem.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
    ) || stem
        .strip_prefix("COM")
        .or_else(|| stem.strip_prefix("LPT"))
        .is_some_and(|suffix| {
            matches!(
                suffix,
                "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
            )
        })
}
