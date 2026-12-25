# SmartMediaPlayer

独立自托管的现代化局域网 Web 媒体播放器，采用 **Rust 1.91 (Axum / Tokio / SQLx) + React 19 (TypeScript / Tailwind CSS v4 / Shaka Player) + FFmpeg + Docker Compose** 构建。

无需替换或改动你现有的媒体服务器与原始影片文件，即可在一个清爽流畅的浏览器影院界面中统一连接 **Emby、Jellyfin、Plex、WebDAV、Samba (SMB2/SMB3)** 网络共享以及 **本地挂载媒体目录**。系统遵循「**优先原画直通 → 其次无损封装 → 仅在必要时硬件/软件转码**」的三级播放策略，低内存占用（待机双容器合计 < 10 MB）、高格式兼容、无 GPU 亦可开箱即用。

---

## 目录

- [核心特性](#核心特性)
- [系统架构](#系统架构)
- [快速部署（Docker Compose）](#快速部署docker-compose)
  - [无 GPU 纯 CPU 模式（默认）](#无-gpu-纯-cpu-模式默认)
  - [Intel / AMD VAAPI 核显硬件加速模式（可选）](#intel--amd-vaapi-核显硬件加速模式可选)
  - [国内镜像源构建加速](#国内镜像源构建加速)
- [详细使用指南](#详细使用指南)
  - [1. 添加媒体源（含 SMB / WebDAV 填写示例）](#1-添加媒体源含-smb--webdav-填写示例)
  - [2. 媒体库浏览、文件夹原貌视图与直达分页](#2-媒体库浏览文件夹原貌视图与直达分页)
  - [3. 高级零开销搜索语法与快捷筛选](#3-高级零开销搜索语法与快捷筛选)
  - [4. 播放器操作、拖拽定位、结束行为与字幕设置](#4-播放器操作拖拽定位结束行为与字幕设置)
  - [5. 双模式文件管理（服务端目录 & 本地挂载目录）](#5-双模式文件管理服务端目录--本地挂载目录)
  - [6. 影院工坊（上传本地短视频渲染导出 & 同步测试片）](#6-影院工坊上传本地短视频渲染导出--同步测试片)
- [重要注意事项与常见问题排查](#重要注意事项与常见问题排查)
- [播放器与界面快捷键一览](#播放器与界面快捷键一览)
- [本地开发与测试](#本地开发与测试)
- [项目文档索引](#项目文档索引)
- [开源许可](#开源许可)

---

## 核心特性

### 1. 五大媒体源统一接入（严格隔离、零凭据泄漏）
- **Emby**：支持用户名密码与 API Key 登录，完整支持媒体库/文件夹原貌浏览、多词与高级语法搜索、音轨/字幕提取、元数据修改、授权删除、扫库与观看进度同步。
- **Jellyfin**：独立 `smp-jellyfin` 适配器，兼容 Jellyfin 10.8–10.10+ REST API；针对群晖等 NAS 的 **8 万+ 超大媒体库**做了专项优化（非文件夹大列表免全表 `COUNT(*)` 改用 `limit+1` 探针、`Semaphore(2)` 上游并发保护、60 秒媒体库列表缓存与轻量字段查询）。
- **Plex**：支持现代 **Plex PIN OAuth 网页授权登录**（后端托管令牌，不暴露给浏览器）与局域网 `X-Plex-Token`，支持文件夹浏览与时间线进度同步。
- **WebDAV**：纯 Rust 独立适配器，兼容 Alist / OpenList、Nextcloud、群晖/威联通/飞牛 WebDAV，支持匿名或 Basic Auth、自动发现同目录外挂字幕（`.vtt`/`.srt`/`.ass`）、改名与删除。
- **Samba (SMB2/SMB3)**：无特权独立适配器（容器内通过 `smbclient` 与原子 `0600` 进程级临时凭据文件实现，无需 `CAP_SYS_ADMIN` 特权挂载），原生 `-D` 目录定位，严格拦截 `;` 命令注入与通配符删除，支持中文/空格目录、原画直通、外挂字幕读取与内网桥接转码。
- **零凭据泄漏与可选管理保护**：所有账号密码与 Token 均以 **AES-256-GCM** 加密存入 SQLite（启动自动验密防密钥失配）；音视频流、字幕与海报全部经后端无凭据代理；支持通过 `SMP_ADMIN_TOKEN` 开启 `HttpOnly; SameSite=Strict` 会话 Cookie 保护与前端三语解锁弹窗。

### 2. 智能三级播放引擎与全链路硬件加速
- **Direct Play（原画直通）**：浏览器原生支持封装与编码时，后端直接 HTTP 206 Byte-Range 转发原始流，零 CPU 损耗。
- **Remux（无损封装）**：容器（MKV/FLV/TS 等）或音频（AC3/DTS/TrueHD/Opus/FLAC）不兼容但视频编码浏览器可硬解时，FFmpeg 执行 `-c:v copy`（HEVC/AV1/VP9 自动封装 fMP4 + `hvc1`），仅转换音频为 AAC 48kHz，低延迟快速起播。
- **Transcode（全链路硬件加速 + 两级自动回退 + `DecodeMode` 可观测）**：
  - Linux 端支持 **Intel VAAPI（全链路硬解 + `scale_vaapi` 核显缩放 + 无 HuC 固件可用的 CQP 码控）/ Intel QSV / AMD VAAPI / NVIDIA NVENC**；
  - 启动时单帧实测验证硬件可用性；运行异常时自动按「全链路 VAAPI → 混合 VAAPI → `libx264` 软编」平滑回退，并在诊断 HUD 实时展示 `decode_mode`（`remux_copy` / `full_hw` / `hybrid_cpu_decode` / `software`）与回退标记，绝不静默造假；
  - **临时缓存与审计记录自洁**：停止或切换播放后等待 FFmpeg 退出即自动清理分片目录；转码容器重启自动清扫孤儿 UUID 目录；主服务重启时自动将上次意外中断遗留的 `preparing/running` 审计记录幂等归档为 `expired`。

### 3. 文件夹原貌视图、完整分页与零开销高级搜索
- **文件夹原貌视图（`folder_mode`）**：一键切换「文件夹原貌 / 智能媒体视图」；在原貌模式下完整保留磁盘原始目录树，不再遗漏 Emby/Jellyfin 未刮削的视频文件。
- **任意页码直达分页**：支持每页 **60 / 120 / 200** 条切换、上一页/下一页、输入任意页码直达跳转与追加「加载更多」，8 万+ 大库也能顺滑翻看全部文件。
- **零硬件开销高级搜索**：
  - 支持 **多词空格 AND 匹配**（如 `1982 荣耀`）、**`-排除词`**（如 `荣耀 -预告`）、**`ext:<格式>` 后缀筛选**（如 `荣耀 ext:mkv` / `ext:flv`）与 **简繁中文互通**（搜繁体 `榮耀` 可直接命中简体 `荣耀`）；
  - 支持 **`当前目录`** / **`当前服务器`** / **`全部媒体源`** 三档范围联动；
  - 前端提供 **最近 10 条本地搜索历史**、安全关键词 `<mark>` 高亮、一键 **「打开所在目录」** 与可折叠的 **「筛选」** 快捷条（日常浏览保持清爽不臃肿）。

### 4. 影院级播放器与 WCAG 2.1 AA 级多主题界面
- **丝滑进度条拖拽**：支持鼠标按住拖拽、触屏滑动与点击定位；串行化 Shaka Player 生命周期，彻底解决切流与拖拽触发的 `Shaka 3015` 报错。
- **4 种播放结束行为 + 上/下一个**：支持 **自动下一个（5 秒倒计时浮层）**、**重新播放本片**、**回到原界面**、**停留在结束页** 四种持久化模式，底部控制栏提供上一个、下一个与重播按钮。
- **字幕完整显示与实时同步**：自动剥离上游 WebVTT 的 UTF-8 BOM 并还原 ASS `\N`/`\h` 换行空格；默认 **全部显示**（不截断弹幕/双语多行字幕），并可切换 **精简（≤4行）**、**±0.25s 时间偏移** 与 **字号大小**。
- **6 套 WCAG 2.1 AA 高对比度主题 + 三语界面 + 无障碍支持**：午夜影院、纯粹黑夜 OLED、深林翡翠、暮色紫绒、晴空霜白、暖纸焦糖 6 套配色全部通过 WCAG 2.1 AA（≥ 4.5:1）对比度核验，支持中/英/日三语、全站统一键盘焦点环（`:focus-visible`）、弹窗 `Esc` 关闭、海报加载骨架屏、移动端一键搜索与操作系统「减少动画（`prefers-reduced-motion`）」适配。

### 5. 双模式文件管理与影院工坊
- **双模式文件管理**：支持服务端媒体库目录浏览/改名/删档/扫库，以及受限沙箱本地挂载目录的新建、重命名、移动、即点即播、二次确认永久删除、**纯前端即时筛选（全部/视频/字幕）与排序（名称/大小/修改时间）**；两者均支持 **`仅当前层` / `含子目录`** 递归搜索。
- **影院工坊（可选 `fframes` 扩展）**：支持上传电脑本地短视频（≤ 200MB）经服务端加速渲染导出快启 MP4（可选裁剪起止时间、缩放 480p/720p/1080p 与自动拼接 6 秒影院片头），生成直链下载，并在工坊列表中在线播放或删除；也支持生成 10 秒音画/字幕同步校准测试片。

---

## 系统架构

```text
浏览器 (Windows 11 Edge / Chrome / 手机与平板现代浏览器)
  React 19 + TypeScript + Tailwind CSS v4 + Shaka Player (Native <video> / MSE)
          │ HTTP (仅暴露应用端口，默认 18085)
          ▼
smart-media-player (Rust 1.91 + Axum 非 root 容器，内置 smbclient)
  ├── smp-core       统一领域模型、AES-256-GCM 密文保险箱、SSRF / DNS 校验
  ├── smp-adapters   通用适配器契约、多词/-排除/ext:/简繁搜索、防代理局域网直连
  ├── smp-emby / smp-jellyfin / smp-plex / smp-webdav / smp-samba
  ├── smp-playback   可观测三级播放决策引擎（Direct Play / Remux / Transcode）
  ├── smp-storage    SQLite WAL + SQLx 版本化迁移 + 启动遗留任务自动归档
  ├── file_manager   受限路径沙箱本地媒体管理与防软链逃逸保护
  └── fframes_ext    可选影院工坊（短视频上传渲染 / 片头 / 同步校准）
          │ Docker 私有内部网络 (smp-internal) + X-Internal-Token + 单会话 X-Bridge-Token
          ▼
smart-media-transcoder (Rust 1.91 + FFmpeg + 开源 VAAPI/Mesa 驱动，不对外暴露端口)
  ├── smp-hardware   /dev/dri 与 GPU 运行时单帧编码实测
  └── manager        全链路 VAAPI、两级软解回退、自动缓存清理与本地字幕提取
```

---

## 快速部署（Docker Compose）

### 环境要求
- Linux 宿主机（推荐 Debian 12+/Ubuntu 22.04+），已安装 **Docker Engine 24+** 与 **Docker Compose v2+**
- 硬件加速（可选）：宿主机存在 `/dev/dri/renderD128`（Intel/AMD 核显）；无 GPU 机器直接用默认配置即可纯 CPU 运行

### 第一步：克隆仓库并准备 `.env`

```bash
git clone https://github.com/vicky-clair/xaorui-SmartMediaPlayer.git
cd xaorui-SmartMediaPlayer

cp .env.example .env
chmod 600 .env
```

### 第二步：编辑 `.env`（重点配置项）

```dotenv
# 1. Web 访问端口（请确认宿主机未被占用）
SMP_HTTP_PORT=18085

# 2. 【必填】主服务与转码服务内部通信密钥（≥16位强随机值，禁止使用占位符，否则拒绝启动）
#    生成命令：openssl rand -hex 32
SMP_INTERNAL_TOKEN=请替换为强随机密钥

# 3. SQLite 凭据加密主密钥（留空则首次启动自动生成于 ./config/secret.key，权限 0600）
SMP_MASTER_KEY=

# 4. 可选管理访问口令（留空=受信任局域网免登录；填写后开启 HttpOnly Cookie 登录解锁）
SMP_ADMIN_TOKEN=

# 5. 容器运行 UID/GID（如需读写宿主机现有媒体目录，请与目标目录属主一致）
SMP_UID=1000
SMP_GID=1000

# 6. 核显 DRM 组 ID（仅启用 VAAPI 覆盖文件时需要；运行 `getent group video render` 查看）
VIDEO_GID=44
RENDER_GID=992
LIBVA_DRIVER_NAME=iHD

# 7. 受限本地文件管理器挂载目录（强烈建议仅挂载专门的视频目录，切勿挂载 /）
SMP_MEDIA_DIR=./media
SMP_MEDIA_ROOTS=/app/media

# 8. 转码并发与画质上限
SMP_MAX_CONCURRENT_JOBS=2
SMP_MAX_OUTPUT_HEIGHT=2160
SMP_MAX_VIDEO_BITRATE_KBPS=25000
RUST_LOG=info
```

### 第三步：创建持久化目录并构建启动

```bash
mkdir -p data config cache/transcode logs media extensions-runtime
```

#### 无 GPU 纯 CPU 模式（默认）

```bash
# 建议顺序构建两镜像，避免首次冷构建并发解包 Cargo 缓存
docker compose build smart-media-transcoder
docker compose build smart-media-player
docker compose up -d
```

#### Intel / AMD VAAPI 核显硬件加速模式（可选）

若宿主机配有 `/dev/dri` 核显（如 Intel N5095A / N100 等），叠加 `docker-compose.vaapi.yml` 即可启用硬件加速（无需修改基础 `docker-compose.yml`）：

```bash
docker compose -f docker-compose.yml -f docker-compose.vaapi.yml build smart-media-transcoder
docker compose -f docker-compose.yml -f docker-compose.vaapi.yml build smart-media-player
docker compose -f docker-compose.yml -f docker-compose.vaapi.yml up -d
```

#### 国内镜像源构建加速

如果服务器访问 `crates.io` 较慢，构建时可附加 `--build-arg CARGO_MIRROR=rsproxy-sparse`：

```bash
docker compose -f docker-compose.yml -f docker-compose.vaapi.yml build \
  --build-arg CARGO_MIRROR=rsproxy-sparse smart-media-player
```

> Dockerfile 已启用 BuildKit Cargo 缓存挂载，首次编译完成后，后续拉取更新的增量构建通常仅需 1–2 分钟。

### 第四步：验证健康状态

```bash
docker compose ps
curl -fsS http://127.0.0.1:${SMP_HTTP_PORT:-18085}/api/v1/health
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

> **Windows 共享路径转换提示**：如果 Windows 资源管理器里访问的是 `\\192.168.9.101\视频`，请将反斜杠 `\` 改为正斜杠 `/` 并加上协议头，填写为 **`smb://192.168.9.101/视频`**（不要把账号密码拼进 URL）。

### 2. 媒体库浏览、文件夹原貌视图与直达分页

- **文件夹原貌 vs. 智能视图**：媒体库右上角提供「**文件夹原貌**」开关。开启后按原始目录树逐级展示（`Recursive=false`），可完整看到媒体库内**所有未刮削的视频文件与子文件夹**；关闭后展示刮削聚合视图。
- **服务器与目录分层切换**：第一排按服务器分组（`全部媒体源` / 各已连服务器），第二排展示该服务器的媒体库或顶层目录（超过 10 个默认折叠），点击文件夹可层层进入并通过面包屑返回。
- **完整分页与直达跳转**：页面底部支持每页 `60 / 120 / 200` 条切换、`上一页 / 下一页`、输入任意页码直达跳转，以及「加载更多」追加浏览。
- **排序与三套视图**：支持按修改时间、添加日期、名称、年份、时长、评分正/倒序切换，并在 **海报网格 / 紧凑墙 / 详细列表** 间自由切换（本地自动记住偏好）。

### 3. 高级零开销搜索语法与快捷筛选

所有增强语法均在轻量内存过滤层完成，**不启后台扫盘进程、不增加 NAS 硬件负担**：

| 搜索示例 | 效果说明 |
|---|---|
| `1982 荣耀` | 空格分隔多关键词 **AND** 匹配（同时检索标题、剧集名与文件路径） |
| `荣耀 -预告 -1982` | **`-排除词`**，剔除包含指定关键词的条目 |
| `荣耀 ext:mkv` 或 `ext:flv` | **`ext:<后缀>`**，按文件扩展名或封装格式精确筛选 |
| `榮耀`（繁体搜简体） | **简繁中文互通**，输入繁体可直接命中简体命名影片（反之亦然） |

- **快捷交互**：
  - 点击搜索框自动展开 **最近 10 条搜索历史**（纯本地 `localStorage`，支持单条删除或清空）；
  - 点击右侧 **「筛选」** 按钮可一键展开/折叠 `全部 / 仅视频 / 仅文件夹` 与 `MP4 / MKV / AVI / RMVB / FLV` 格式快捷标签；
  - 搜索框旁支持 **`当前目录`** / **`当前服务器`** / **`全部媒体源`** 三档范围切换；
  - 搜索结果卡片/列表自动高亮命中关键词，并支持一键点击 **「打开所在目录」** 直达文件所在文件夹。

### 4. 播放器操作、拖拽定位、结束行为与字幕设置

- **进度条拖拽**：鼠标按住拖动或触屏滑动即可预览目标时间，松手即跳转（原画直通瞬间跳转；HLS 已缓冲区间内瞬间跳转，超出已转码区间时自动保留当前清晰度/音轨/字幕从目标时间无缝切流）。
- **清晰度切换**：底部清晰度按钮可切换 `自动`、`原画封装 (无损)`、`1080p`、`720p`、`480p`。
- **播放结束动作**（右下角 **设置 ⚙ → 播放结束动作**）：支持 **自动下一个（5 秒倒计时）**、**重新播放**、**回到原界面**、**停留在结束页**。
- **字幕设置**（底部 **CC 图标**）：切换多条外挂/内封字幕；默认 **全部显示**，可切换 **精简（≤4行）**、**±0.25s 偏移微调** 与 **字号大小**。
- **播放诊断 HUD**：按键盘 `I` 或点击右上角「诊断」按钮，实时查看策略、硬件加速状态、`decode_mode`、浏览器硬解支持、字幕模式与 Session ID。

### 5. 双模式文件管理（服务端目录 & 本地挂载目录）

进入「**文件管理**」页可在顶部切换两种模式：
- **媒体库文件夹 (API)**：按目录结构浏览 Emby / Jellyfin / Plex / WebDAV / Samba，支持改名/编辑元数据、授权删除、扫库以及 **`仅当前层` / `含子目录`** 递归搜索。
- **本地挂载目录**：管理宿主机挂载到 `/app/media` 的受限沙箱目录，支持 **全部 / 视频 / 字幕** 即时过滤、**名称 / 大小 / 修改时间** 排序、新建文件夹、重命名、移动、递归搜索、点击即播（自动加载同目录 `.vtt` 字幕）及二次确认永久删除。

### 6. 影院工坊（上传本地短视频渲染导出 & 同步测试片）

进入「**影院工坊**」页：
- **上传本地短视频渲染**：支持拖入电脑内短视频（MP4 / MOV / MKV / WebM / FLV / TS，上限 **200 MB**），可选标题、输出分辨率（480p / 720p / 1080p）、起止裁剪秒数及拼接 6 秒影院片头，服务端加速渲染生成快启 MP4 并提供一键下载、复制直链、在线播放与删除。
- **片头与同步校准测试片**：若挂载了可选 `fframes` 扩展，还可定制开场片头或生成 10 秒帧级音画/WebVTT 字幕同步校准片。

---

## 重要注意事项与常见问题排查

### 1. 数据与加密密钥备份（极其重要）
- `./data/smart_media_player.db` 中保存的媒体源凭据全部由 `./config/secret.key`（或 `.env` 的 `SMP_MASTER_KEY`）进行 AES-256-GCM 加密。
- **升级或迁移主机前，请务必同时备份 `./data/smart_media_player.db` 与 `./config/secret.key`**（如果只留了数据库而丢了 `secret.key`，已保存的服务器凭据将无法解密，且启动验密会自动拦截防止覆盖）。
- **严禁将 `.env` 或 `config/secret.key` 提交到 Git 仓库**。

### 2. 宿主机挂载目录权限
若通过 `SMP_MEDIA_DIR` 挂载宿主机已有目录（例如 `/media/usb/视频文件`），请先运行 `stat /你的媒体目录` 查看属主 `Uid / Gid`：
- 在 `.env` 中将 `SMP_UID`、`SMP_GID` 调整为与目标目录一致，并执行：
  ```bash
  sudo chown -R ${SMP_UID}:${SMP_GID} ./data ./config ./cache ./logs
  chmod -R a+rX ./extensions-runtime
  docker compose up -d --force-recreate
  ```
- 若仅需只读浏览播放、禁止界面修改或删除磁盘文件，请在 `docker-compose.yml` 中将该挂载项改为 `:ro`（`${SMP_MEDIA_DIR:-./media}:/app/media:ro`）。

### 3. 安全边界提醒
- **永久删除不可撤销**：本地文件管理删除会弹出完整路径并要求二次确认（后端校验 `confirm: true`），确认后将**永久删除宿主机磁盘文件或目录**。
- **禁止挂载整盘或系统根目录**：`SMP_MEDIA_DIR` 切勿设为 `/` 或重要系统目录。
- **局域网与公网访问**：默认面向受信任局域网运行；若需远程访问，请前置 HTTPS 反向代理、在 `.env` 开启 `SMP_ADMIN_TOKEN` 与 `SMP_TRUST_PROXY=true`，或通过 Tailscale / WireGuard 等私网访问。
- **禁止暴露转码端口**：`smart-media-transcoder` 的 `8081` 端口仅存在于 Docker 内部网络 `smp-internal`，切勿发布到宿主机。

### 4. 硬件加速与常见报错排查
- **Intel 核显未识别 VAAPI**：检查宿主机 `ls -l /dev/dri/renderD128` 与 `getent group video render`，确认启动时叠加了 `-f docker-compose.vaapi.yml` 且 `.env` 的 `VIDEO_GID` / `RENDER_GID` 与宿主机完全一致，然后在页面「设置 → 重新探测硬件」验证。
- **群晖等大库偶发超时**：如果 NAS 硬盘休眠唤醒或后台扫库时响应慢，建议在媒体库开启「文件夹原貌」或按名称排序浏览，并在群晖端将定时扫库错开观影时段。
- **升级后浏览器未看到新界面**：在浏览器按 **`Ctrl+F5`** 强制清除静态缓存刷新。
- **Windows 本地开发运行 `cargo test` 触发杀毒软件误报**：本机编译的 `target\debug\deps\*.exe` 为未签名临时测试程序，可能触发卡巴斯基等杀软启发式误报（如 `VHO:Trojan.Win32.Convagent.gen`），**不影响任何源码与远端服务**。建议仅将本机编译输出目录 `C:\...\SmartMediaPlayer\target` 加入杀软排除项，并在测试结束后执行 `cargo clean` 清理。

---

## 播放器与界面快捷键一览

| 快捷键 | 功能 | 快捷键 | 功能 |
|---|---|---|---|
| `Space` / `K` | 播放 / 暂停 | `T` | 切换影院模式 |
| `←` / `→` | 后退 / 前进 10 秒 | `W` | 切换网页全屏 |
| `↑` / `↓` | 音量 ±10% | `F` / 双击画面 | 切换系统全屏 |
| `M` | 静音切换 | `L` | 单集循环开关 |
| `C` | 字幕开关 | `I` | 切换播放诊断 HUD |
| `Esc` | 关闭任意弹窗 / 弹层 / 退出播放器 | `Tab` | 全站键盘焦点导航（清晰焦点环） |

---

## 本地开发与测试

### 工具链基线
- **Rust**：`1.91.1`（锁定于 [`rust-toolchain.toml`](rust-toolchain.toml)，Edition 2021）
- **Node.js**：`22.x`（CI 与 Docker Stage 1 统一使用 `node:22-bookworm-slim` + `npm ci`）
- **FFmpeg / smbclient**：Debian `bookworm` 官方开源包（不含 `nonfree` 组件）

### 常用校验命令

```bash
# Rust 格式检查、Clippy 零告警静态分析、全工作区单元与集成测试（54 项）
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace --all-targets --locked

# 前端类型检查（含未使用变量审计）、Vitest 单元测试（18 项）与生产构建
npm --prefix apps/web ci
npm --prefix apps/web run lint
CI=true npm --prefix apps/web test -- --reporter=verbose
npm --prefix apps/web run build
```

---

## 项目文档索引

- **治理与状态**：[PROJECT-STATUS.md](PROJECT-STATUS.md) · [项目知识地图 (SITEMAP)](docs/SITEMAP.md) · [AI 工程开发规范 (AGENTS.md)](AGENTS.md)
- **部署与发布**：[部署、升级与冒烟指南](docs/release/deployment-guide.md) · [版本发布说明](docs/release/release-notes.md) · [发布准出清单](docs/release/release-checklist.md)
- **核心架构文档**：
  - [系统架构总览](docs/architecture/system-overview.md)
  - [播放管线、跳转稳定性与字幕架构](docs/architecture/playback-pipeline.md)
  - [媒体服务器与网络共享适配器架构](docs/architecture/media-server-adapters.md)
  - [硬件加速与两级软解回退架构](docs/architecture/hardware-acceleration.md)
  - [Docker Compose 部署与权限说明](docs/architecture/docker-deployment.md)
- **接口与兼容基线**：
  - [OpenAPI 3.1 完整接口规范](docs/api/openapi.yaml)
  - [实测播放与媒体源兼容性矩阵](docs/compatibility/playback-matrix.md)
- **架构决策记录（ADR）**：
  - [ADR-0001](docs/adr/0001-initial-architecture.md) · [ADR-0002](docs/adr/0002-jellyfin-and-file-management.md) · [ADR-0003](docs/adr/0003-webdav-samba-and-library-views.md) · [ADR-0004](docs/adr/0004-search-seek-stability-and-studio-upload.md) · [ADR-0005](docs/adr/0005-lan-security-and-cors-policy.md) · [ADR-0006](docs/adr/0006-security-hardening-and-env-config.md) · [ADR-0007](docs/adr/0007-observability-hdr-policy-and-quality-gates.md) · [ADR-0008](docs/adr/0008-dto-decoupling-and-optional-gpu-compose.md)
- **许可与扩展**：[第三方依赖与许可证清单](docs/THIRD-PARTY-LICENSES.md) · [可选 fframes 影院工坊扩展说明](extensions/fframes-studio/README.md)

---

## 开源许可

本项目业务代码采用 **MIT License**；容器内运行的 FFmpeg、`smbclient` 与驱动组件遵循各自开源许可，详见 [docs/THIRD-PARTY-LICENSES.md](docs/THIRD-PARTY-LICENSES.md)。
