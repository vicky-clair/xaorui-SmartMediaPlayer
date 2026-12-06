# SmartMediaPlayer

独立自托管的现代化局域网 Web 媒体播放器，采用 **Rust (Axum) + React (TypeScript / Tailwind CSS / Shaka Player) + FFmpeg + Docker Compose** 构建。

它可同时连接你现有的 **Emby、Jellyfin、Plex** 媒体服务器以及 **WebDAV、Samba (SMB2/SMB3)** 网络共享，并支持受限路径沙箱的 **本地挂载媒体目录管理与即点即播**。遵循「优先原画直通 → 其次无损封装 → 仅在必要时硬件/软件转码」的播放策略，兼具流畅度、低资源占用与清晰清爽的现代影院界面。

---

## 核心特性

### 1. 多媒体服务器统一接入（严格隔离适配器）
- **Emby**：支持用户名密码登录与 API Key，完整支持媒体库/文件夹浏览、字幕提取、元数据修改、授权删除、扫库与播放进度同步。
- **Jellyfin**：独立 `smp-jellyfin` 适配器（ADR-0002），支持账号密码与 API Key，兼容 Jellyfin 10.8–10.10+ REST API。
- **Plex**：支持现代 **Plex PIN OAuth 网页授权登录** 与直接 `X-Plex-Token` 接入，支持时间线进度同步与文件夹模式。
- **WebDAV**（ADR-0003）：纯 Rust 独立 `smp-webdav` 适配器，兼容 Alist、Nextcloud、群晖/威联通/飞牛 WebDAV，支持匿名或 Basic Auth、递归/文件夹浏览、自动识别同目录外挂字幕（`.vtt`/`.srt`/`.ass`）、重命名、删除与 HTTP 206 原画直通/转码。
- **Samba (SMB2/SMB3)**（ADR-0003）：独立 `smp-samba` 无特权适配器（无需 `CAP_SYS_ADMIN`），支持 `smb://主机[:端口]/共享名[/子目录]`、账号密码/域或访客模式、0600 进程级临时凭据文件、目录浏览/改名/删除、外挂字幕自动转换，以及内网 `X-Internal-Token` 桥接转码。
- **零凭据泄漏**：所有媒体服务器密码/令牌使用 **AES-256-GCM** 加密存入 SQLite；视频流、海报与字幕全部由后端代理解析转发，浏览器端绝不接触原始厂商 Token。

### 2. 智能三级播放引擎与硬件加速
- **Direct Play（原画直通）**：浏览器原生支持封装与音视频编码时，后端直接 HTTP 206 Byte-Range 代理原始流，零转码损耗。
- **Remux（无损封装）**：如 MKV/TS 封装或 AC3/DTS 音频浏览器不支持但视频编码兼容时，FFmpeg 执行 `-c:v copy`（HEVC 自动启用 fMP4 + `hvc1` 标签），仅重编码音频并输出低延迟 HLS，视频画质 100% 无损。
- **Transcode（硬件加速转码 + 自动软解回退）**：支持 Linux **Intel VAAPI（含无 HuC 固件设备的 CQP 模式）/ Intel QSV / AMD VAAPI / NVIDIA NVENC**，启动时单帧实测验证硬件可用性；若硬件不可用或运行失败，自动回退至 `libx264` 并明确上报状态。
- **多字幕精准同步**：自动将内封/外挂 SRT、ASS/SSA、WebVTT 转为标准化 WebVTT；播放器内支持实时 **±0.25s 时间偏移微调** 与 **字号调节**；图形字幕（PGS/VobSub）自动触发烧录。

### 3. 主流影院级播放器体验
- **三种视窗模式**：支持 **影院模式 (`T`)**、**网页全屏 (`W`)**、**系统全屏 (`F`)** 与 **画中画 (`PiP`)** 一键切换。
- **主流播放设置**：画面比例（自适应 / 铺满裁剪 / 拉伸填满）、单集循环 (`L`)、水平镜像翻转、亮度/对比度/饱和度微调与一键重置、单帧 PNG 截图、倍速（0.5x–2x）、实时播放诊断 HUD (`I`) 与 OSD 操作浮层提示。
- **全分辨率自适应**：适配 360px 手机、平板、笔记本到 2K/4K 宽屏，所有按钮与胶囊标签防折行防挤压。
- **媒体库多维排序与多布局视图（ADR-0003）**：
  - 支持按 **修改时间 / 添加日期 / 名称 / 发行年份 / 时长 / 评分** 进行 **正序 (`asc`) / 倒序 (`desc`)** 排序（跨 Emby / Jellyfin / Plex / WebDAV / Samba 及多源合并视图统一生效）；
  - 提供 **海报网格**、**紧凑墙** 与 **详细列表** 三种视图切换并持久化：详细列表左侧展示 16:9 缩略图与时长角标，右侧展示标题、时长、修改/添加时间、年份、评分、分辨率/编码/封装/文件大小、简介或路径与一键播放按钮。
- **首页沉浸式轮播 + 6 套背景色 + 中/英/日三语**：
  - 首页自动轮播继续观看、精选影片、影院工坊片源与本地目录入口；
  - 顶栏提供 6 套斜拼双色主题（午夜蓝、纯黑 OLED、深林翠绿、丝绒紫夜、霜白浅色、暖纸陶土）与 `中文 / English / 日本語` 即时切换并持久化。

### 4. 双模式文件夹与媒体文件管理（ADR-0002）
- **媒体库文件夹模式 (API)**：按文件夹层级浏览 Emby / Jellyfin / Plex / WebDAV / Samba，支持在线编辑元数据或重命名、二次确认授权删除以及一键刷新扫库。
- **本地挂载目录模式**：显式挂载指定媒体目录（容器内 `/app/media`），支持面包屑导航、搜索筛选、新建文件夹、重命名、移动到目标目录、HTTP 206 流式即点即播（自动匹配同目录 `.vtt` 字幕）与**二次确认永久删除**。

### 5. 可选 `fframes` 影院工坊扩展
- 完全隔离在 [`extensions/fframes-studio`](extensions/fframes-studio/) 中（不强耦合核心播放链路），可选生成自定义 **1080p 私人影院片头** 与 **10 秒帧级音画 / WebVTT 字幕同步校准测试片**。

---

## 系统架构

```text
浏览器 (Edge / Chrome / 现代浏览器)
  React + TypeScript + Tailwind CSS + Shaka Player (Native <video> / MSE)
          │ HTTP (仅暴露应用端口，默认 18085)
          ▼
smart-media-player (Rust + Axum 轻量非 root 容器)
  ├── smp-core       统一领域模型、AES-256-GCM 密文保险箱、SSRF 校验
  ├── smp-emby / smp-jellyfin / smp-plex / smp-webdav / smp-samba  严格隔离的媒体源适配器
  ├── smp-playback   可观测播放决策引擎 (Direct Play / Remux / Transcode)
  ├── smp-storage    SQLite + SQLx 版本化迁移
  ├── file_manager   受限路径沙箱本地媒体文件管理器
  └── fframes_ext    可选影院片头与同步校准扩展接口
          │ Docker 私有内部网络 (smp-internal) + X-Internal-Token
          ▼
smart-media-transcoder (Rust + FFmpeg + VAAPI/Mesa 驱动，不对外暴露端口)
  ├── smp-hardware   /dev/dri 与 GPU 运行时单帧探测
  └── manager        FFmpeg 进程托管、并发限制、超时取消、自动软解回退、字幕提取
```

详细架构与接口文档见 [`docs/`](docs/) 目录。

---

## 快速部署（Docker Compose）

### 环境要求
- Linux 宿主机（推荐 Debian 12+/Ubuntu 22.04+），已安装 **Docker Engine 24+** 与 **Docker Compose v2+**
- 若需 Intel/AMD 核显硬解：宿主机存在 `/dev/dri/renderD128` 渲染节点；无 GPU 亦可纯 CPU 正常运行

### 第一步：克隆仓库并准备环境变量

```bash
git clone https://github.com/vicky-clair/xaorui-SmartMediaPlayer.git
cd xaorui-SmartMediaPlayer

cp .env.example .env
chmod 600 .env
```

### 第二步：编辑 `.env` 配置

```dotenv
# 1. Web 访问端口（请先确认宿主机该端口未被占用）
SMP_HTTP_PORT=18085

# 2. 主服务与转码服务内部通信密钥（务必改为 32 位以上随机字符串）
SMP_INTERNAL_TOKEN=请替换为强随机密钥

# 3. SQLite 凭据加密主密钥（留空则自动生成持久化在 ./config/secret.key）
SMP_MASTER_KEY=

# 4. 容器运行 UID/GID（如需读写宿主机现有媒体目录，请与媒体目录属主一致）
SMP_UID=1000
SMP_GID=1000

# 5. 硬件加速 DRM 组 ID（在宿主机执行 `getent group video render` 查询）
VIDEO_GID=44
RENDER_GID=992
LIBVA_DRIVER_NAME=iHD

# 6. 本地文件管理器挂载目录（强烈建议仅挂载专门的视频目录，切勿挂载 /）
SMP_MEDIA_DIR=./media
SMP_MEDIA_ROOTS=/app/media

# 7. 转码资源限制
SMP_MAX_CONCURRENT_JOBS=2
SMP_MAX_OUTPUT_HEIGHT=2160
SMP_MAX_VIDEO_BITRATE_KBPS=25000
RUST_LOG=info
```

### 第三步：创建持久化目录并启动

```bash
mkdir -p data config cache/transcode logs media extensions-runtime
docker compose up -d --build
```

查看运行状态与健康检查：

```bash
docker compose ps
curl -fsS http://127.0.0.1:18085/api/v1/health
```

看到 `{"database":true,"status":"ok","transcoder":true,"version":"0.1.0"}` 后，浏览器打开 `http://<服务器IP>:18085` 即可使用。

---

## 使用说明与重要注意事项

### 1. 连接媒体源（Emby / Jellyfin / Plex / WebDAV / Samba）
- 打开顶部「**服务器**」页，选择对应类型（`EMBY` / `JELLYFIN` / `PLEX` / `WebDAV` / `Samba (SMB)`）：
  - **Emby / Jellyfin**：填写局域网地址（如 `http://192.168.1.100:8096`），可使用用户名密码或 API Key 登录，建议先点「测试连接」再保存。
  - **Plex**：推荐点击「使用 Plex PIN 授权登录」，在弹出页确认后点「检查授权状态」自动填入令牌，也可直接粘贴局域网 `X-Plex-Token`。
  - **WebDAV**：填写 WebDAV 目录地址（如 `http://192.168.1.100:5244/dav/Movies`），支持 Alist、Nextcloud 与各类 NAS WebDAV；若开启匿名访问可留空用户名密码。
  - **Samba (SMB)**：填写 `smb://主机IP/共享名` 或 `smb://主机IP/共享名/子目录`（默认端口 445，可写 `smb://host:445/share`），支持账号密码、可选 Workgroup/Domain 或访客共享。

### 2. 挂载宿主机现有影片目录时的权限说明（重要！）
- 如果你要把宿主机上已有的硬盘/媒体目录（例如 `/media/usb/视频文件`）通过 `SMP_MEDIA_DIR` 挂载进来，请先用 `stat /你的媒体目录` 查看目录属主 `Uid / Gid`：
  - 若该目录属主为 `emby`（例如 `uid=997, gid=984`）且权限为 `0755`，需要同步在 `.env` 中设置 `SMP_UID=997`、`SMP_GID=984`，并执行：
    ```bash
    sudo chown -R 997:984 ./data ./config ./cache ./logs
    chmod -R a+rX ./extensions-runtime
    docker compose up -d --force-recreate
    ```
  - 若只想**只读浏览和播放**而不允许修改/删除磁盘文件，可在 `docker-compose.yml` 中将挂载改为 `:ro`（如 `${SMP_MEDIA_DIR:-./media}:/app/media:ro`）。

### 3. 安全与删除注意事项（务必阅读）
- **永久删除不可撤销**：本地文件管理器的删除功能会在弹窗中展示完整相对路径并要求二次确认（后端同时强制 `confirm: true`），确认后将**直接永久删除磁盘文件或整个子目录**，请谨慎操作！
- **禁止挂载整盘或系统根目录**：`SMP_MEDIA_DIR` 应严格限定在专门的视频目录，不要挂载 `/` 或包含个人重要备份的父目录。
- **仅限受信任局域网使用**：默认未启用外网反代与多用户登录鉴权，请勿将 `18085` 端口直接暴露到公网；若需公网访问，请务必前置反向代理（Nginx / Caddy / Cloudflare Access / Tailscale 等）并启用强认证与 HTTPS。
- **转码端口保护**：`smart-media-transcoder` 的 `8081` 端口仅存在于内部网络 `smp-internal`，切勿手动发布到宿主机。
- **密钥与数据库备份**：`./data/smart_media_player.db` 内的服务器令牌由 `./config/secret.key`（或 `.env` 中的 `SMP_MASTER_KEY`）加密保护，迁移或备份时请妥善一并保留，且切勿将 `.env` 或 `secret.key` 提交到 Git。

### 4. 无 GPU 机器如何部署
- 如果宿主机没有 `/dev/dri` 设备，请注释掉 `docker-compose.yml` 中 `smart-media-transcoder` 下的 `devices: - /dev/dri:/dev/dri`，系统会自动以纯软件模式（`libx264`）稳定运行；对于浏览器原生支持的 MP4/H.264/AAC 等格式仍将零开销 Direct Play。

### 5. 播放器常用快捷键

| 快捷键 | 功能 | 快捷键 | 功能 |
|---|---|---|---|
| `Space` / `K` | 播放 / 暂停 | `T` | 切换影院模式 |
| `←` / `→` | 后退 / 前进 10 秒 | `W` | 切换网页全屏 |
| `↑` / `↓` | 音量 ±10% | `F` / 双击画面 | 切换系统全屏 |
| `M` | 静音切换 | `L` | 单集循环开关 |
| `C` | 字幕开关 | `I` | 切换播放诊断 HUD |
| `Esc` | 关闭弹层 / 退出播放器 | | |

---

## 本地开发与测试

### 环境版本参考
- Rust: `1.90.0+` (Edition 2021)
- Node.js: `20+` / `24+`（Docker 构建阶段使用 `oven/bun:1.4.4-debian`）
- FFmpeg: Debian 官方 `ffmpeg`（无 `nonfree` 组件）

### 常用校验命令

```bash
# Rust 格式化、静态检查与全工作区单元/集成测试
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace

# 前端类型检查与生产构建
cd apps/web
npm ci
npm run lint
npm run build
```

---

## 项目文档索引

- [系统架构总览](docs/architecture/system-overview.md)
- [播放决策与字幕管线](docs/architecture/playback-pipeline.md)
- [媒体服务器适配器设计（Emby / Jellyfin / Plex / WebDAV / Samba）](docs/architecture/media-server-adapters.md)
- [硬件加速与软解回退架构](docs/architecture/hardware-acceleration.md)
- [Docker Compose 部署说明](docs/architecture/docker-deployment.md)
- [OpenAPI 3.1 接口规范](docs/api/openapi.yaml)
- [实测格式兼容性矩阵](docs/compatibility/playback-matrix.md)
- [架构决策记录 ADR-0001](docs/adr/0001-initial-architecture.md)、[ADR-0002](docs/adr/0002-jellyfin-and-file-management.md) & [ADR-0003](docs/adr/0003-webdav-samba-and-library-views.md)
- [第三方组件与许可证清单](docs/THIRD-PARTY-LICENSES.md)
- [可选 fframes 影院工坊扩展说明](extensions/fframes-studio/README.md)

## 开源许可

本项目业务代码采用 **MIT License**；容器内运行的 FFmpeg 与驱动组件遵循各自开源许可，详见 [docs/THIRD-PARTY-LICENSES.md](docs/THIRD-PARTY-LICENSES.md)。
