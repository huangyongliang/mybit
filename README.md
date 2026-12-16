# MyBit

MyBit 是用 Rust 开发的中文 BitTorrent 下载管理器。双击下载的 exe 即可启动。[下载 Windows x64 版](https://github.com/huangyongliang/mybit/releases/latest/download/MyBit-windows-x64.exe)

## 使用

1. 点击 **添加种子** 选择一个 .torrent 文件，也可以把种子拖入窗口。点击 **磁力链接** 可粘贴磁链或 v1 信息哈希。
2. 确认文件列表和保存目录，勾选需要的文件，点击 **开始下载**。默认位置是 Windows 下载文件夹里的 MyBit，每个任务使用独立的子目录。未勾选的文件可能出现空占位，跨文件的共享分片也可能写入相邻文件的部分数据。
3. 选中任务可暂停、继续、打开目录或查看文件进度。移除任务后仍可从保存目录访问已下载的数据。

**偏好设置** 可修改新任务的默认目录，以及全局上传和下载限速。填 0 代表不限速。任务和进度保存在 `%LOCALAPPDATA%\MyBit`，下次启动会恢复会话。下载完成的任务会继续做种，点击 **暂停** 可停止该任务的传输。

兼容 BitTorrent v1 和含 v1 信息的混合种子。MyBit 使用经过分片校验的异步传输，支持 DHT、Tracker、TCP 和 uTP。实际传输速度取决于可用节点和网络条件。磁力链接在获取到元数据后会显示文件列表。[librqbit 文档](https://docs.rs/librqbit/9.1.0/librqbit/)

## 构建和验证

使用 Windows 上的稳定版 Rust 工具链构建。此版本使用 Rust 1.100.1 验证，发布版位于 `target\release\mybit.exe`。

```powershell
cargo build --release --locked
cargo test --release --locked
```

如果使用本工作区的项目内 GNU 工具链，可在当前 PowerShell 进程中加载它。

```powershell
$toolRoot = (Resolve-Path .build-tools).Path
$env:RUSTUP_HOME = Join-Path $toolRoot 'rustup'
$env:CARGO_HOME = Join-Path $toolRoot 'cargo'
$env:Path = "$env:CARGO_HOME\bin;$toolRoot\mingw64\bin;$env:Path"
cargo build --release --locked
cargo test --release --locked
```

端到端测试使用本机 Tracker 和做种节点，覆盖种子预览、磁链元数据获取、真实分片传输、选择性下载、重启续传和任务移除。测试文件由程序生成。

## 开源许可

MyBit 源码采用 MIT 许可证。[许可证全文](LICENSE)
