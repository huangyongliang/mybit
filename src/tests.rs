use std::{net::Ipv4Addr, path::Path, sync::Arc, time::Duration};

use anyhow::{Context, Result, ensure};
use librqbit::{CreateTorrentOptions, ListenerMode, ListenerOptions, Session, SessionOptions};
use tokio::{
    fs,
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
    time::{sleep, timeout},
};

use crate::{
    engine::session_options,
    import::{self, Preview, Source},
    settings::Settings,
};

fn local_listener(mode: ListenerMode) -> ListenerOptions {
    ListenerOptions {
        listen_addr: (Ipv4Addr::LOCALHOST, 0).into(),
        ipv4_only: true,
        mode,
        ..Default::default()
    }
}

fn local_options(state: &Path, settings: &Settings) -> SessionOptions {
    SessionOptions {
        listen: Some(local_listener(ListenerMode::TcpAndUtp)),
        dht: None,
        ipv4_only: true,
        disable_local_service_discovery: true,
        ..session_options(state, settings)
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn imports_transfers_and_resumes_on_loopback() -> Result<()> {
    let sandbox = tempfile::tempdir()?;
    let seed_folder = sandbox.path().join("seed");
    let source = seed_folder.join("MyBit sample");
    fs::create_dir_all(&source).await?;
    let payload = (0..3 * 1024 * 1024)
        .map(|n| (n % 251) as u8)
        .collect::<Vec<_>>();
    fs::write(source.join("selected.bin"), &payload).await?;
    fs::write(source.join("skipped.bin"), vec![0x55; 128 * 1024]).await?;
    let seed = Session::new_with_opts(
        seed_folder,
        SessionOptions {
            listen: Some(local_listener(ListenerMode::TcpOnly)),
            dht: None,
            disable_trackers: true,
            disable_local_service_discovery: true,
            ipv4_only: true,
            ..Default::default()
        },
    )
    .await?;
    let seed_port = seed.listen_addr().context("missing seed listener")?.port();
    let tracker = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await?;
    let tracker_url = format!("http://{}/announce", tracker.local_addr()?);
    let tracker_task = tokio::spawn(run_tracker(tracker, seed_port));
    let (torrent, seed_handle) = seed
        .create_and_serve_torrent(
            &source,
            CreateTorrentOptions {
                trackers: vec![tracker_url],
                piece_length: Some(64 * 1024),
                ..Default::default()
            },
        )
        .await
        .map_err(|error| anyhow::anyhow!("{error:?}"))?;
    timeout(Duration::from_secs(10), seed_handle.wait_until_completed()).await??;

    let state = sandbox.path().join("state");
    let mut settings = Settings {
        download_dir: sandbox.path().join("downloads"),
        download_limit: 128,
        upload_limit: 0,
    };
    let download = Session::new_with_opts(
        settings.download_dir.clone(),
        local_options(&state, &settings),
    )
    .await?;
    let torrent_path = sandbox.path().join("sample.torrent");
    fs::write(&torrent_path, torrent.as_bytes()?).await?;
    let Preview::Files(from_file) =
        import::prepare(&download, Source::Torrent(torrent_path)).await?
    else {
        anyhow::bail!("file preview did not return files");
    };
    let magnet = torrent.as_magnet().to_string();
    let Preview::Files(from_magnet) = timeout(
        Duration::from_secs(20),
        import::prepare(&download, Source::Magnet(magnet.clone())),
    )
    .await??
    else {
        anyhow::bail!("magnet preview did not return files");
    };
    assert_eq!(from_file.name, from_magnet.name);
    assert_eq!(from_file.files.len(), 2);
    assert_eq!(from_magnet.files.len(), 2);
    let selection = from_magnet
        .files
        .iter()
        .find(|file| file.path.ends_with("selected.bin"))
        .context("selected file missing from preview")?
        .index;
    let started = import::start(
        &download,
        &from_magnet,
        &settings.download_dir,
        vec![selection],
    )
    .await?;
    assert!(!started.existing);
    assert!(
        matches!(import::prepare(&download, Source::Magnet(magnet)).await?,
        Preview::Existing(id) if id == started.id)
    );
    let active = download
        .get(started.id.into())
        .context("download was not registered")?;
    timeout(Duration::from_secs(15), async {
        while active.stats().progress_bytes == 0 {
            sleep(Duration::from_millis(100)).await;
        }
    })
    .await
    .context("no bytes transferred on loopback")?;
    download.pause(&active).await?;
    let partial = active.stats().progress_bytes;
    assert!(partial > 0 && partial < payload.len() as u64);
    let folder = active.output_folder().to_owned();
    download.stop().await;
    drop(active);
    drop(download);

    settings.download_limit = 0;
    let restored = Session::new_with_opts(
        settings.download_dir.clone(),
        local_options(&state, &settings),
    )
    .await?;
    let active = restored
        .get(started.id.into())
        .context("task missing after restart")?;
    assert!(active.is_paused());
    timeout(Duration::from_secs(10), active.wait_until_initialized()).await??;
    assert_eq!(active.stats().progress_bytes, partial);
    assert_eq!(active.only_files(), Some(vec![selection]));
    restored.unpause(&active).await?;
    timeout(Duration::from_secs(15), active.wait_until_completed()).await??;
    let output = folder.join("selected.bin");
    assert_eq!(fs::read(&output).await?, payload);
    let skipped = folder.join("skipped.bin");
    // Files aligned to piece boundaries can leave an empty placeholder only.
    if skipped.exists() {
        assert_eq!(fs::metadata(skipped).await?.len(), 0);
    }
    let skipped_index = from_magnet
        .files
        .iter()
        .find(|file| file.path.ends_with("skipped.bin"))
        .context("skipped file missing from preview")?
        .index;
    assert_eq!(active.stats().file_progress[skipped_index], 0);
    restored.delete(started.id.into(), false).await?;
    assert!(output.is_file());
    restored.stop().await;
    drop(active);
    drop(restored);

    let reopened = Session::new_with_opts(
        settings.download_dir.clone(),
        local_options(&state, &settings),
    )
    .await?;
    assert!(reopened.get(started.id.into()).is_none());
    reopened.stop().await;
    seed.stop().await;
    tracker_task.abort();
    Ok(())
}

async fn run_tracker(listener: TcpListener, seed_port: u16) -> Result<()> {
    let [hi, lo] = seed_port.to_be_bytes();
    let mut body = b"d8:intervali1e5:peers6:".to_vec();
    body.extend_from_slice(&[127, 0, 0, 1, hi, lo, b'e']);
    let mut response = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    ).into_bytes();
    response.extend_from_slice(&body);
    let response = Arc::<[u8]>::from(response);
    loop {
        let (mut stream, _) = listener.accept().await?;
        let response = response.clone();
        tokio::spawn(async move {
            let mut request = Vec::new();
            let mut buffer = [0; 1024];
            while !request.ends_with(b"\r\n\r\n") {
                let read = stream.read(&mut buffer).await?;
                ensure!(read > 0 && request.len() < 8192, "invalid tracker request");
                request.extend_from_slice(&buffer[..read]);
            }
            stream.write_all(&response).await?;
            Ok::<_, anyhow::Error>(())
        });
    }
}
