# SmartMediaPlayer 项目知识地图（EGM Phase 0 Sitemap）

> **治理模式**：EGM Mode B（13 阶段完整治理）— **Phase 0（只读盘点与知识地图初始化）**  
> **盘点基线**：Git `main` @ `a572e7d`（`git tag` 为空；无 CI 配置；本次盘点**零源码改动**）  
> **盘点日期**：2026-12-14  
> **事实原则**：本文档所有模块职责、行号、测试数与“已实现 / 部分实现 / 未实现”状态均经源码实核，不盲信既有文档声明。

---

## 1. 仓库全景与目录契约导航

| 路径 | 角色 | 目录契约 | 代码/文件规模（实核） |
| :--- | :--- | :--- | :--- |
| `/` | 仓库根：Rust Workspace、Docker Compose、工程规范 | [README.md](../README.md)、[AGENTS.md](../AGENTS.md) | 83 个 Git 追踪文件 |
| `crates/` | Rust 后端模块化单体（12 个 workspace crate） | [crates/README.md](../crates/README.md) | 26 个 `.rs` 文件 / 16,605 行 / 37 个测试函数 |
| `apps/web/` | React 19 + TypeScript + Shaka Player SPA 前端 | [apps/web/README.md](../apps/web/README.md) | 18 个 `.ts`/`.tsx` 文件 / 10,293 行 / **0 个测试文件** |
| `docker/` | 双容器多阶段构建定义与部署拓扑 | [docker/README.md](../docker/README.md) | `app.Dockerfile`、`transcoder.Dockerfile`、`docker-compose.yml` |
| `config/` | 默认配置样例（**注意：当前运行时未解析 TOML**） | 见下方第 5 节 | `config/default.toml`（仅作参考文档） |
| `extensions/fframes-studio/` | 可选独立视频生成扩展（与核心播放严格隔离） | [extensions/fframes-studio/README.md](../extensions/fframes-studio/README.md) | 2 个 `.rs` 文件 / 552 行 / 0 个测试 |
| `docs/` | 架构文档、ADR、OpenAPI、兼容矩阵、审计报告、许可清单 | [docs/README.md](./README.md) | 15 份文档（含本 `SITEMAP.md`） |

---

## 2. 后端 Rust Workspace 地图（`crates/`）

### 2.1 依赖层次与边界

```mermaid
flowchart TD
    server["smp-server (Axum Gateway :8080)"]
    transcoder["smp-transcoder (Worker :8081)"]
    playback["smp-playback (Decision Engine)"]
    storage["smp-storage (SQLite + SQLx)"]
    hardware["smp-hardware (VAAPI/QSV/NVENC Probe)"]
    adapters["smp-adapters (MediaServerAdapter Trait)"]
    emby["smp-emby"]
    jellyfin["smp-jellyfin"]
    plex["smp-plex"]
    webdav["smp-webdav"]
    samba["smp-samba"]
    core["smp-core (Models, Errors, AES-GCM, SSRF)"]

    server --> playback
    server --> storage
    server --> adapters
    server --> emby & jellyfin & plex & webdav & samba
    server --> core
    server -. "HTTP smp-internal + X-Internal-Token / X-Bridge-Token" .-> transcoder
    transcoder --> hardware
    transcoder --> core
    emby & jellyfin & plex & webdav & samba --> adapters --> core
    playback & storage & hardware --> core
```

### 2.2 Crate 清单与实核测试分布

| Crate | 路径 | 职责摘要 | 源码行数 | 测试函数数 |
| :--- | :--- | :--- | ---: | ---: |
| `smp-core` | `crates/core/src/` | 16 个厂商无关领域模型、统一 `AppError`/`ErrorResponse`、AES-256-GCM `SecretVault`、SSRF 校验（含 IPv4-mapped IPv6）、URL/文本脱敏 | 1,025 | 4 |
| `smp-adapters` | `crates/adapters/src/` | `MediaServerAdapter` trait（18 个方法，4 个带默认实现）、多词搜索分词/排序、文件名编码推断、防 SSRF 重定向 HTTP 客户端、上游错误友好脱敏 | 532 | 2 |
| `smp-emby` | `crates/emby/src/` | Emby 独立适配器（账密/API Key、轻量化列表查询、流/字幕/图片解析、进度回传、元数据编辑删除） | 1,220 | 1 |
| `smp-jellyfin` | `crates/jellyfin/src/` | Jellyfin 独立适配器（ADR-0002；轻量化列表查询、45s 超时、文件夹浏览、编辑删除） | 1,310 | 1 |
| `smp-plex` | `crates/plex/src/` | Plex 独立适配器（PIN OAuth + Token、时间线同步、文件夹浏览、编辑删除） | 1,261 | 1 |
| `smp-webdav` | `crates/webdav/src/` | WebDAV 独立适配器（ADR-0003；PROPFIND XML 解析、BFS 搜索、外挂字幕、MOVE/DELETE） | 1,253 | 1 |
| `smp-samba` | `crates/samba/src/` | Samba SMB2/3 独立适配器（无特权 `smbclient -D`、0600 临时凭据文件、BFS 搜索、流式转发） | 1,137 | 3 |
| `smp-playback` | `crates/playback/src/` | 三级播放决策引擎（Direct Play / Remux / Transcode）、H.264/HEVC/AV1 Profile 与色深门控、老旧容器策略、HLS 音频安全拷贝判定 | 786 | 9 |
| `smp-hardware` | `crates/hardware/src/` | Linux `/dev/dri` 与 NVIDIA 扫描、FFmpeg 单帧编码实测校验（仅推荐 `verified: true`） | 374 | 2 |
| `smp-storage` | `crates/storage/src/` | SQLite WAL + 3 个 SQLx 迁移、服务器加密存储、设置/转码作业/播放历史表 | 489 | 1 |
| `smp-transcoder` | `crates/transcoder/src/` | FFmpeg 参数安全构造（Remux / 全 VAAPI / 混合 VAAPI / QSV / NVENC / libx264 / libass & overlay 烧录）、原子并发控制、回退与清理、内部 HTTP API | 2,356 | 6 |
| `smp-server` | `crates/server/src/` | Axum `/api/v1/*`（36 路由）、严格 CORS 白名单、可选 `SMP_ADMIN_TOKEN`、单会话随机 `X-Bridge-Token` 桥接、受限沙箱文件管理、可选 fframes 桥接、静态 SPA 托管 | 4,862 | 6（含 1 集成） |

> **零测试的 Rust 可执行源文件**（实核，不估算百分比）：`crates/core/src/error.rs`、`crates/core/src/models.rs`、`crates/server/src/fframes_ext.rs`、`crates/server/src/main.rs`、`crates/server/src/state.rs`、`crates/server/src/transcoder_client.rs`、`crates/transcoder/src/api.rs`、`crates/transcoder/src/main.rs`、`extensions/fframes-studio/src/{lib,main}.rs`。

---

## 3. 前端 SPA 地图（`apps/web/src/`）

| 模块 / 文件 | 行数 | 职责 |
| :--- | ---: | :--- |
| `App.tsx` | 1,613 | 应用主状态容器、侧边栏媒体源/媒体库导航、范围联动多词搜索、视图切换、播放队列编排 |
| `components/VideoPlayer.tsx` | 2,197 | 影院播放器（原生 `<video>` + Shaka Player MSE 串行生命周期、HLS 拖拽跳转、暂停保活与断流自恢复、字幕全量/偏移/字号、4 种结束行为） |
| `components/FileManagerPanel.tsx` | 1,268 | 双模式文件管理（挂载本地目录 CRUD + 上游服务器文件编辑/删除） |
| `components/StudioPanel.tsx` | 766 | 影院工坊（200MB 本地短视频上传渲染 + 可选 fframes 片头拼接导出） |
| `components/ServersPanel.tsx` | 491 | 5 类媒体源新增/测试/删除与 Plex PIN 引导 |
| `components/HomeHeroCarousel.tsx` | 403 | 首页焦点轮播与推荐条 |
| `components/SettingsPanel.tsx` | 350 | 播放偏好、服务端硬件报告刷新、活跃转码任务取消（携带 `session_id`） |
| `components/MediaListRow.tsx` / `MediaDetailModal.tsx` / `MediaCard.tsx` / `ThemeLangControls.tsx` | 751 | 列表/详情/网格视图组件与主题语言切换器 |
| `lib/api.ts` | 331 | 统一 `/api/v1/*` HTTP 客户端（零厂商专有路径） |
| `lib/capabilities.ts` | 116 | 浏览器容器/编解码/MSE/HDR 能力探测 |
| `lib/i18n.ts` | 1,505 | 中/英/日三语字典与本地持久化 |
| `lib/theme.ts` / `lib/vtt.ts` / `types.ts` | 489 | 6 套主题 Token、WebVTT 解析与 ASS `\N`/`\h` 规范化、与后端对齐的 TS 类型定义 |

---

## 4. 真实实现 vs. 部分实现 / 未实现盘点（Phase 0 诚实核验）

### 4.1 已真实落地并经代码/测试验证的核心能力
- **厂商隔离与统一领域模型**：5 大适配器独立封装，前端 0 处厂商私有 API，领域模型覆盖 `AGENTS.md §6` 全部 16 个概念。
- **三级播放与非 MP4 专项优化**：Direct Play / Remux（MPEG-TS & fMP4 `hvc1` + 安全 AAC 转换）/ Transcode（全 VAAPI → 混合 VAAPI → `libx264` 两级回退），含 H.264 4:4:4/10-bit 与 HEVC/AV1 4:4:4/12-bit 门控（保留 HEVC Main 10）、老旧容器强制转码、Samba 非 MP4 顺序桥接免尾部空读。
- **字幕双轨硬烧录**：文本字幕（外挂/内封）提取缓存走 `libass subtitles=`，内封图形字幕走 `[0:v:0][0:s:N]overlay`，条件不满足显式报错拒绝，消除静默丢字幕。
- **安全基线（经 `74e4607` 补强，Phase 4 复核残余缺口已排入 Phase 8 `M0`/`M1`）**：AES-256-GCM `v1:` 加密落库、SSRF 拦截（含 IPv4-mapped/compatible IPv6）、主视频流统一内网桥接 + 256-bit 单会话 `X-Bridge-Token`、严格 CORS 白名单、可选 `SMP_ADMIN_TOKEN`、转码取消 `session_id` 强制校验、并发上限单锁原子化、FFmpeg `stderr` 脱敏、转码 8081 端口不对外发布。（注：Phase 4 独立审查新检出的外挂字幕 argv 凭据透传、`SMP_ADMIN_TOKEN` Cookie/豁免缺口、`FileManager` 软链逃逸/删根与图片代理 XSS 已登记于 [review-resolution.md](./audits/review-resolution.md) 与 [ADR-0006](./adr/0006-security-hardening-and-env-config.md)。）

### 4.2 实核为「部分实现 / 未实现 / 仅文档占位」的缺口

| # | 项目 | 实核状态 | 源码证据 | 建议归属阶段 |
| :---: | :--- | :--- | :--- | :--- |
| 1 | **`config/default.toml` 运行时加载** | **未实现（仅文档/镜像占位）** | `crates/server/src/main.rs` 与 `crates/transcoder/src/main.rs` 仅读 `std::env::var`，全仓零 TOML 解析引用 | Phase 1 / Phase 6 |
| 2 | **HDR / 帧率决策维度** | **仅模型定义，决策未读取** | `VideoStream.{is_hdr,frame_rate}`、`PlaybackCapabilities.supports_hdr`、`DecisionReason::HdrRequiresToneMappingOrTranscode` 在 `crates/playback/src/lib.rs` 中未被评估 | Phase 1 / Phase 3 |
| 3 | **转码作业 `Queued` 排队状态** | **仅枚举定义，未实现队列** | `crates/transcoder/src/manager.rs:start_job` 超并发时直接返回 `409 Conflict` | Phase 1 / Phase 6 |
| 4 | **`TranscodeJob` 解码模式可观测字段** | **未实现** | `TranscodeJob` 无 `decode_mode` 字段，API 层无法区分全链路 VAAPI 与混合 VAAPI | Phase 3 / Phase 6 |
| 5 | **Plex PIN 令牌完全后端托管** | **部分实现** | `GET /api/v1/servers/plex/pin/{pin_id}` 仍向前端返回 `auth_token` 由前端回传创建服务器 | Phase 1 / Phase 6 |
| 6 | **默认 `SMP_INTERNAL_TOKEN` 拒绝启动** | **未实现（仅 `warn!`）** | `crates/server/src/main.rs:32-35`、`crates/transcoder/src/main.rs:22-25` 缺省回退至 `smp-dev-internal-token` | Phase 1 / Phase 6 |
| 7 | **按 IP 独立限流与写操作限流覆盖** | **部分实现** | `crates/server/src/state.rs:38-69,147` 为全局单一 `20/60s` 桶，仅覆盖 `/servers/test` 与 `POST /servers` | Phase 3 / Phase 6 |
| 8 | **前端自动化测试、ErrorBoundary、AbortController** | **未实现** | `apps/web/package.json` 无测试框架，全前端 `0` 测试文件；`tsconfig.json` 中 `noUnusedLocals/Parameters` 为 `false` | Phase 6 / Phase 9 |
| 9 | **CI 门禁、版本标签、`rust-toolchain.toml`** | **未实现** | 仓库无 `.github/`、`git tag` 为空、无 `rust-toolchain.toml`（仅 Dockerfile 内固定 `1.90.0`） | Phase 6 / Phase 11 |
| 10 | **后端集成测试覆盖与兼容矩阵待测项** | **部分实现** | 仅 1 个集成测试（Emby Direct Play）；兼容矩阵中 PGS 实片、WebM、AV1 明确标记待实测 | Phase 9 |

---

## 5. 运行时配置与持久化边界

- **有效运行时配置来源**：全部通过环境变量注入（详见 `.env.example` 与 `docker-compose.yml`）：
  - 主服务：`SMP_BIND_ADDR`、`SMP_DATA_DIR`、`SMP_CONFIG_DIR`、`SMP_STATIC_DIR`、`SMP_TRANSCODER_URL`、`SMP_TRANSCODE_DIR`、`SMP_INTERNAL_TOKEN`、`SMP_MASTER_KEY`、`SMP_ADMIN_TOKEN`、`SMP_ALLOWED_ORIGINS`、`SMP_SELF_URL`、`SMP_MEDIA_ROOTS`、`SMP_FFRAMES_*`
  - 转码服务：`SMP_TRANSCODER_BIND`、`SMP_TRANSCODE_DIR`、`SMP_INTERNAL_TOKEN`、`SMP_MAX_CONCURRENT_JOBS`、`SMP_MAX_OUTPUT_HEIGHT`、`SMP_MAX_VIDEO_BITRATE_KBPS`、`LIBVA_DRIVER_NAME`
- **持久化目录**：`./data`（SQLite DB）、`./config`（`secret.key` 0600）、`./cache/transcode`（HLS 临时分片 + `subtitles/` + `fframes/`）、`./logs`、`./media`（受限本地文件管理根目录）。

---

## 6. 既有治理文档索引

- 工程与 AI 规则：[AGENTS.md](../AGENTS.md)
- 架构文档：[system-overview.md](./architecture/system-overview.md)、[playback-pipeline.md](./architecture/playback-pipeline.md)、[media-server-adapters.md](./architecture/media-server-adapters.md)、[hardware-acceleration.md](./architecture/hardware-acceleration.md)、[docker-deployment.md](./architecture/docker-deployment.md)
- 架构决策记录（ADR）：[ADR-0001](./adr/0001-initial-architecture.md)、[ADR-0002](./adr/0002-jellyfin-and-file-management.md)、[ADR-0003](./adr/0003-webdav-samba-and-library-views.md)、[ADR-0004](./adr/0004-search-seek-stability-and-studio-upload.md)、[ADR-0005](./adr/0005-lan-security-and-cors-policy.md)、[ADR-0006](./adr/0006-security-hardening-and-env-config.md)、[ADR-0007](./adr/0007-observability-hdr-policy-and-quality-gates.md)
- 审查与决议基线：[2026-12-08 审计](./audits/2026-12-08-development-audit.md)、[Phase 4 Goldfish 架构审查](./audits/goldfish-architecture-review.md)、[Phase 5 审查决议](./audits/review-resolution.md)
- API 与兼容基线：[docs/api/openapi.yaml](./api/openapi.yaml)、[docs/compatibility/playback-matrix.md](./compatibility/playback-matrix.md)、[docs/THIRD-PARTY-LICENSES.md](./THIRD-PARTY-LICENSES.md)
- 历史审计与复审勘误：[docs/audits/2026-12-08-development-audit.md](./audits/2026-12-08-development-audit.md)

---

## 7. Phase 0 准出状态（等待确认）

- ✅ 已完成全仓库只读盘点、代码级真实/未实现核验、知识地图（`docs/SITEMAP.md`）与核心目录契约（`crates/`、`apps/web/`、`docker/`、`docs/` 的 `README.md`）。
- ✅ 严守红线：**未修改任何业务源码、依赖配置或锁文件**。
- ⏸️ **门禁暂停**：等待用户审阅 Phase 0 盘点结果并确认是否进入 **Phase 1（需求分析：`docs/requirements/{requirements-analysis,feature-list,open-questions}.md`）**。
