# SmartMediaPlayer

独立自托管的现代化局域网 Web 媒体播放器，采用 **Rust (Axum) + React 19 (TypeScript / Tailwind CSS / Shaka Player) + FFmpeg + Docker Compose** 构建。

无需替换或改动你现有的媒体服务器和原始影片文件，即可在一个清爽流畅的浏览器影院界面中统一连接 **Emby、Jellyfin、Plex、WebDAV、Samba (SMB2/SMB3)** 网络共享以及 **本地挂载媒体目录**。系统遵循「**优先原画直通 → 其次无损封装 → 仅在必要时硬件/软件转码**」的三级播放策略，低占用、高兼容、开箱即用。

---

## 目录

- [核心特性](#核心特性)
- [系统架构](#系统架构)
- [快速部署（Docker Compose）](#快速部署docker-compose)
- [详细使用指南](#详细使用指南)
  - [1. 添加媒体源（含 SMB / WebDAV 填写示例）](#1-添加媒体源含-smb--webdav-填写示例)
  - [2. 媒体库浏览、分层目录与范围联动搜索](#2-媒体库浏览分层目录与范围联动搜索)
  - [3. 播放器操作、拖拽定位、结束行为与字幕设置](#3-播放器操作拖拽定位结束行为与字幕设置)
  - [4. 双模式文件管理（服务端目录 & 本地挂载目录）](#4-双模式文件管理服务端目录--本地挂载目录)
  - [5. 影院工坊（上传本地短视频渲染导出 & 同步测试片）](#5-影院工坊上传本地短视频渲染导出--同步测试片)
- [重要注意事项与常见问题排查](#重要注意事项与常见问题排查)
- [播放器快捷键一览](#播放器快捷键一览)
- [本地开发与测试](#本地开发与测试)
- [项目文档索引](#项目文档索引)
- [开源许可](#开源许可)

---

## 核心特性

### 1. 五大媒体源统一接入（严格隔离、零凭据泄漏）
- **Emby**：支持用户名密码与 API Key 登录，完整支持库/目录浏览、多词搜索、音轨/字幕提取、元数据修改、授权删除、扫库与观看进度同步。
- **Jellyfin**：独立 `smp-jellyfin` 适配器，兼容 Jellyfin 10.8–10.10+ REST API。
- **Plex**：支持现代 **Plex PIN OAuth 网页授权登录** 与局域网 `X-Plex-Token`，支持时间线进度同步。
- **WebDAV**：纯 Rust 独立适配器，兼容 Alist / OpenList、Nextcloud、群晖/威联通/飞牛 WebDAV，支持匿名或 Basic Auth、自动发现同目录外挂字幕（`.vtt`/`.srt`/`.ass`）、改名与删除。
- **Samba (SMB2/SMB3)**：无特权独立适配器（容器内通过 `smbclient` 与原子 `0600` 进程级临时凭据文件实现，无需 `CAP_SYS_ADMIN` 特权挂载），原生 `-D` 目录定位，严格拦截 `;` 命令注入与通配符删除，支持中文/空格目录、原画直通、外挂字幕读取与内网桥接转码。
- **零凭据泄漏与可选管理保护**：所有账号密码与 Token 均以 **AES-256-GCM** 加密存入 SQLite（启动自动验密防密钥失配）；音视频流、字幕与海报全部经后端无凭据代理；支持通过 `SMP_ADMIN_TOKEN` 开启 `HttpOnly; SameSite=Strict` 会话 Cookie 保护与前端解锁弹窗。

### 2. 智能三级播放引擎与全链路硬件加速
- **Direct Play（原画直通）**：浏览器原生支持封装与编码时，后端直接 HTTP 206 Byte-Range 转发原始流，零 CPU 损耗。
- **Remux（无损封装）**：容器（MKV/FLV/TS 等）或音频（AC3/DTS/TrueHD）不兼容但视频编码浏览器可硬解时，FFmpeg 执行 `-c:v copy`（HEVC/AV1/VP9 自动封装 fMP4 + `hvc1`），仅转换音频为 AAC 48kHz，2 秒低延迟切片快速起播。
- **Transcode（全链路硬件加速 + 两级自动回退 + `DecodeMode` 可观测）**：
  - Linux 端支持 **Intel VAAPI（全链路硬解 + `scale_vaapi` 核显缩放 + 无 HuC 固件可用的 CQP 码控）/ Intel QSV / AMD VAAPI / NVIDIA NVENC**；配备 `/dev/dri` 核显时使用 `docker compose -f docker-compose.yml -f docker-compose.vaapi.yml up -d` 按需启用，无 GPU 宿主机直接 `docker compose up -d` 即可纯 CPU 运行；
  - 启动时单帧实测验证硬件可用性；运行异常时自动按「全链路 VAAPI → 混合 VAAPI → `libx264` 软编」平滑回退，并在诊断 HUD 实时展示 `decode_mode`（`remux_copy` / `full_hw` / `hybrid_cpu_decode` / `software`）与回退标记，绝不静默造假；
  - **临时缓存自动回收**：停止或切换播放 400ms 后自动清理临时分片目录，且转码服务重启时自动清扫历史孤儿缓存目录。

### 3. 人性化媒体库导航与精准多词搜索
- **服务器 → 媒体库/目录分层导航 + 面包屑**：多台服务器清晰分组展示，避免 Samba 数十个子目录混杂拥挤。
- **范围联动多词搜索**：支持空格分隔多关键词（如 `1982 招新`）联合匹配标题与文件路径；支持 **`当前目录`** / **`当前服务器`** / **`全部媒体源`** 一键切换范围，搜索结果标注来源服务器与父文件夹名，底部支持 **加载更多** 完整翻页（不再截断在 60 条）。
- **多维排序与三套视图**：支持按 **修改时间 / 添加日期 / 名称 / 发行年份 / 时长 / 评分** 正/倒序排序；提供 **海报网格**、**紧凑墙** 与 **详细列表** 三种持久化布局。

### 4. 影院级自适应播放器与完整字幕体验
- **丝滑进度条拖拽**：支持鼠标按住拖拽、触屏滑动与点击定位；串行化 Shaka Player 生命周期，彻底解决切流与拖拽触发的 `Shaka 3015` 报错。
- **4 种播放结束行为 + 上/下一个**：支持 **自动下一个（5 秒倒计时浮层）**、**重新播放本片**、**回到原界面**、**停留在结束页** 四种持久化模式，底部控制栏提供上一个、下一个与重播按钮。
- **字幕完整显示与实时同步**：自动剥离上游 WebVTT 的 UTF-8 BOM 并还原 ASS `\N`/`\h` 换行空格；默认 **全部显示**（不截断弹幕/双语多行字幕），并可在字幕菜单切换 **精简（≤4行）**、**±0.25s 时间偏移** 与 **字号大小**。
- **丰富观影控件**：影院模式 (`T`)、网页全屏 (`W`)、系统全屏 (`F`)、画中画、画面比例、单集循环 (`L`)、水平镜像、亮度/对比度/饱和度微调、单帧 PNG 截图、0.5x–2x 倍速、实时播放诊断 HUD (`I`)。
- **6 套配色主题 + 中/英/日三语**：午夜蓝、纯黑 OLED、深林翠绿、丝绒紫夜、霜白浅色、暖纸陶土 6 套配色与三语界面即时切换。

### 5. 双模式文件管理与影院工坊
- **双模式文件管理**：支持服务端媒体库目录浏览/改名/删档/扫库，以及受限沙箱本地挂载目录的新建、重命名、移动、即点即播与二次确认永久删除；两者均支持 **`仅当前层` / `含子目录`** 递归搜索。
- **影院工坊（可选 `fframes` 扩展）**：支持上传电脑本地短视频（≤ 200MB）经服务端硬件加速渲染导出 MP4（可选裁剪起止时间、缩放 480p/720p/1080p 与自动拼接 6 秒影院片头），生成直链下载，并在工坊列表中在线播放或删除；也支持生成 10 秒音画/字幕同步校准测试片。

---

## 系统架构

```text
浏览器 (Windows 11 Edge / Chrome / 手机与平板现代浏览器)
  React 19 + TypeScript + Tailwind CSS + Shaka Player (Native <video> / MSE)
          │ HTTP (仅暴露应用端口，默认 18085)
          ▼
smart-media-player (Rust + Axum 非 root 容器，内置 smbclient)
  ├── smp-core       统一领域模型、AES-256-GCM 密文保险箱、SSRF 校验
  ├── smp-adapters   通用适配器契约、多词分词权重匹配、禁代理局域网直连
  ├── smp-emby / smp-jellyfin / smp-plex / smp-webdav / smp-samba
  ├── smp-playback   可观测三级播放决策引擎
  ├── smp-storage    SQLite + SQLx 版本化迁移
  ├── file_manager   受限路径沙箱本地媒体管理与递归搜索
  └── fframes_ext    可选影院工坊（短视频上传渲染 / 片头 / 同步校准）
          │ Docker 私有内部网络 (smp-internal) + X-Internal-Token
          ▼
smart-media-transcoder (Rust + FFmpeg + 开源 VAAPI/Mesa 驱动，不对外暴露端口)
  ├── smp-hardware   /dev/dri 与 GPU 运行时单帧编码实测
  └── manager        全链路 VAAPI、两级软解回退、自动缓存清理与字幕提取
```

---

## 快速部署（Docker Compose）

### 环境要求
- Linux 宿主机（推荐 Debian 12+/Ubuntu 22.04+），已安装 **Docker Engine 24+** 与 **Docker Compose v2+**
- 硬件加速（可选）：宿主机存在 `/dev/dri/renderD128`（Intel/AMD 核显）；无 GPU 机器亦可纯 CPU 正常运行

### 第一步：克隆仓库并准备 `.env`

```bash
git clone https://github.com/vicky-clair/xaorui-SmartMediaPlayer.git
cd xaorui-SmartMediaPlayer

cp .env.example .env
chmod 600 .env
```

### 第二步：按需编辑 `.env`

```dotenv
# 1. Web 访问端口（请先确认宿主机该端口未被占用）
SMP_HTTP_PORT=18085

# 2. 主服务与转码服务内部通信密钥（务必替换为 32 位以上随机字符串）
SMP_INTERNAL_TOKEN=请替换为强随机密钥

# 3. SQLite 凭据加密主密钥（留空则首次启动自动生成于 ./config/secret.key）
SMP_MASTER_KEY=

# 4. 容器运行 UID/GID（如需读写宿主机现有媒体目录，请与目标目录属主一致）
SMP_UID=1000
SMP_GID=1000

# 5. 核显 DRM 组 ID（在宿主机运行 `getent group video render` 查看并填入）
VIDEO_GID=44
RENDER_GID=992
LIBVA_DRIVER_NAME=iHD

# 6. 受限本地文件管理器挂载目录（强烈建议仅挂载专门的视频目录，切勿挂载 /）
SMP_MEDIA_DIR=./media
SMP_MEDIA_ROOTS=/app/media

# 7. 转码并发与画质上限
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

> 提示：首次编译 Rust 后端约需数分钟，Dockerfile 已内置 BuildKit Cargo 缓存挂载，后续拉取更新重新构建仅需约 1 分钟。

检查健康状态：

```bash
docker compose ps
curl -fsS http://127.0.0.1:18085/api/v1/health
```

看到 `{"database":true,"status":"ok","transcoder":true,"version":"0.1.0"}` 后，浏览器打开 `http://<服务器IP>:18085` 即可使用。

---

## 详细使用指南

### 1. 添加媒体源（含 SMB / WebDAV 填写示例）

点击顶部导航栏「**服务器**」，选择对应类型，建议先点击「**测试连接**」验证通过后再保存：

| 媒体源类型 | 地址填写格式示例 | 认证方式说明 |
|---|---|---|
| **Emby** | `http://192.168.1.100:8096` | 用户名 + 密码，或后台生成的 API Key |
| **Jellyfin** | `http://192.168.1.100:8096` | 用户名 + 密码，或后台生成的 API Key |
| **Plex** | `http://192.168.1.100:32400` | 推荐「Plex PIN 授权登录」，也可直接填 `X-Plex-Token` |
| **WebDAV** | `http://192.168.1.100:5244/dav/Movies` | Basic Auth 账号密码（匿名共享可留空） |
| **Samba (SMB)** | `smb://192.168.9.101/视频` 或 `smb://192.168.9.101:445/视频/子目录` | 账号 + 密码 + 可选 Domain/Workgroup（访客共享可留空） |

> **Windows 共享路径转换提示**：如果在 Windows 资源管理器里访问的是 `\\192.168.9.101\视频`，请将反斜杠 `\` 改为正斜杠 `/` 并加上协议头，填写为 **`smb://192.168.9.101/视频`**（不要保留 `\\`，也不要把账号密码拼进 URL 里）。

### 2. 媒体库浏览、分层目录与范围联动搜索

- **服务器与目录分层切换**：在「**媒体库**」页面中，第一排按服务器分组（`全部媒体源` / 各已连服务器），第二排展示该服务器的媒体库或顶层目录（超过 10 个默认折叠，点击「展开全部」查看），点击任意文件夹可层层进入并通过面包屑快速返回。
- **范围联动搜索**：
  - 搜索框支持**空格分隔多关键词**（如 `1982 招新`、`2025 科幻`），同时匹配影片标题与文件路径。
  - 搜索框右侧可一键切换 **`当前目录`** / **`当前服务器`** / **`全部媒体源`**；在某目录搜不到时，点击提示按钮即可一键扩大到全源搜索。
  - 搜索结果卡片会自动标出**来源服务器**与**所在父文件夹**；若命中条目超过 60 条，滚动到底部点击 **「加载更多」** 即可完整翻看。
- **排序与布局**：支持按修改时间、添加日期、名称、年份、时长、评分正/倒序切换，并可在 **海报网格 / 紧凑墙 / 详细列表** 三种视图间切换（自动记忆偏好）。

### 3. 播放器操作、拖拽定位、结束行为与字幕设置

- **进度条拖拽**：鼠标按住拖动或触屏滑动即可预览目标时间，松手即跳转（原画直通瞬间跳转；HLS 已缓冲区间内瞬间跳转，超出已转码区间时自动保留当前清晰度/音轨/字幕从目标时间无缝切流）。
- **清晰度切换**：点击底部清晰度按钮可切换 `自动`、`原画封装 (无损)`、`1080p`、`720p`、`480p`。
- **播放结束动作**（右下角 **设置 ⚙ → 播放结束动作**）：
  - **自动下一个**（默认）：播完弹出 5 秒倒计时自动播放同列表下一个视频；
  - **重新播放**：单文件循环重播；
  - **回到原界面**：播完自动关闭播放器返回列表；
  - **停留在结束页**：停留结束卡片手动操作。
- **字幕设置**（底部 **CC 图标**）：
  - 支持切换多条外挂/内封字幕；
  - **字幕显示模式**：默认 **全部显示**（适合直播弹幕、多行双语字幕），可切换为 **精简（≤4行）**；
  - 支持 **±0.25s 时间偏移微调** 与 **字号大小调节**。
- **播放诊断 HUD**：按键盘 `I` 或点击右上角「诊断」按钮，可实时查看当前策略（Direct Play / Remux / Transcode）、硬件加速状态、浏览器硬解支持、字幕模式与 Session ID。

### 4. 双模式文件管理（服务端目录 & 本地挂载目录）

进入「**文件管理**」页可在顶部切换两种模式：
- **媒体库文件夹 (API)**：按目录结构浏览 Emby / Jellyfin / Plex / WebDAV / Samba，支持改名/编辑元数据、授权删除、扫库以及 **`仅当前层` / `含子目录`** 搜索。
- **本地挂载目录**：直接管理宿主机挂载到 `/app/media` 的视频目录，支持新建文件夹、重命名、移动、**`仅当前层` / `含子目录`** 递归搜索、点击即播（自动加载同目录 `.vtt` 字幕并支持连续播放）及二次确认永久删除。

### 5. 影院工坊（上传本地短视频渲染导出 & 同步测试片）

进入「**影院工坊**」页：
- **上传本地短视频渲染**：点击或拖入电脑内短视频（支持 MP4 / MOV / MKV / WebM / FLV / TS，上限 **200 MB**），可选填标题、输出分辨率（480p / 720p / 1080p）、截取起止秒数以及是否拼接 6 秒影院片头，点击「上传并渲染导出」即可由服务器加速生成快启 MP4，生成后可**一键下载、复制下载链接、在线播放或删除**。
- **影院片头与同步校准测试片**：若挂载了可选 `fframes` 扩展，还可定制影院开场片头或生成 10 秒帧级音画/WebVTT 字幕同步测试片，方便校准电视/音响/蓝牙耳机延迟。

---

## 重要注意事项与常见问题排查

### 1. 宿主机挂载目录权限（最常见部署问题）
如果要将宿主机已有硬盘目录（例如 `/media/usb/视频文件`）通过 `SMP_MEDIA_DIR` 挂载进容器，请先运行 `stat /你的媒体目录` 查看属主 `Uid / Gid`：
- 若目录属主为 `emby`（例如 `997:984`），需在 `.env` 中设置 `SMP_UID=997`、`SMP_GID=984`，并执行：
  ```bash
  sudo chown -R 997:984 ./data ./config ./cache ./logs
  chmod -R a+rX ./extensions-runtime
  docker compose up -d --force-recreate
  ```
- 若只允许浏览和播放、禁止界面修改或删除磁盘文件，请将 `docker-compose.yml` 挂载项改为只读 `:ro`（`${SMP_MEDIA_DIR:-./media}:/app/media:ro`）。

### 2. 安全与数据保护（务必阅读）
- **永久删除不可撤销**：本地文件管理删除会弹出完整路径并要求二次确认（后端强制校验 `confirm: true`），确认后将**永久删除宿主机磁盘文件或整个目录**，请谨慎操作！
- **禁止挂载整盘或系统根目录**：`SMP_MEDIA_DIR` 严禁设为 `/` 或包含重要个人备份的目录。
- **仅限受信任局域网**：默认不带公网多用户鉴权，切勿直接将 `18085` 端口映射到公网；如需远程访问，请前置 HTTPS 反向代理并开启认证，或使用 Tailscale / WireGuard 组网。
- **禁止暴露转码端口**：`smart-media-transcoder` 的 `8081` 端口仅在内部网络 `smp-internal` 中通信，请勿手动暴露到宿主机。
- **密钥备份**：`./data/smart_media_player.db` 里的媒体源凭据由 `./config/secret.key`（或 `.env` 的 `SMP_MASTER_KEY`）加密保护，迁移时请一并备份，且**切勿将 `.env` 或 `secret.key` 提交到 Git**。

### 3. 无 GPU 机器与硬件加速排查
- **无 GPU 服务器**：注释掉 `docker-compose.yml` 中 `smart-media-transcoder` 下的 `devices: - /dev/dri:/dev/dri`，重启后将以纯软件模式稳定运行（原画直通与无损封装几乎不消耗 CPU）。
- **Intel 核显检测不到 VAAPI**：请检查宿主机 `ls -l /dev/dri/renderD128` 与 `getent group video render`，确认 `.env` 中 `VIDEO_GID` 和 `RENDER_GID` 与宿主机完全一致，之后进入页面「设置 → 重新探测硬件」验证。

### 4. 浏览器升级后未看到新界面
- 更新镜像后如界面仍是旧版本，请在浏览器按 **`Ctrl+F5`** 强制清除静态缓存刷新。

---

## 播放器快捷键一览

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

### 工具链基线
- **Rust**：`1.90.0+`（Edition 2021）
- **Node.js / Bun**：Node `20+` / `24+`（Docker 前端构建阶段使用 `oven/bun:1.4.4-debian`）
- **FFmpeg / smbclient**：Debian `bookworm` 官方开源包（不含 `nonfree` 组件）

### 常用校验命令

```bash
# Rust 格式检查、Clippy 零告警静态分析、全工作区单元与集成测试
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace

# 前端类型检查（含未使用变量审计）与生产构建
cd apps/web
npm ci
npm run lint
npx tsc --noEmit --noUnusedLocals --noUnusedParameters
npm run build
```

---

## 项目文档索引

- [系统架构总览](docs/architecture/system-overview.md)
- [播放管线、跳转稳定性与字幕架构](docs/architecture/playback-pipeline.md)
- [媒体服务器与网络共享适配器架构](docs/architecture/media-server-adapters.md)
- [硬件加速与两级软解回退架构](docs/architecture/hardware-acceleration.md)
- [Docker Compose 部署与权限说明](docs/architecture/docker-deployment.md)
- [OpenAPI 3.1 完整接口规范](docs/api/openapi.yaml)
- [实测播放与媒体源兼容性矩阵](docs/compatibility/playback-matrix.md)
- 架构决策记录：[ADR-0001](docs/adr/0001-initial-architecture.md) · [ADR-0002](docs/adr/0002-jellyfin-and-file-management.md) · [ADR-0003](docs/adr/0003-webdav-samba-and-library-views.md) · [ADR-0004](docs/adr/0004-search-seek-stability-and-studio-upload.md)
- [第三方依赖与许可证清单](docs/THIRD-PARTY-LICENSES.md)
- [可选 fframes 影院工坊扩展说明](extensions/fframes-studio/README.md)

---

## 开源许可

本项目业务代码采用 **MIT License**；容器内运行的 FFmpeg、`smbclient` 与驱动组件遵循各自开源许可，详见 [docs/THIRD-PARTY-LICENSES.md](docs/THIRD-PARTY-LICENSES.md)。
