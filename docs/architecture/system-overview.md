# SmartMediaPlayer 系统架构总览

## 定位与目标

SmartMediaPlayer 是一款独立自托管的局域网 Web 媒体播放器，用于统一连接并播放现有 **Emby、Jellyfin、Plex、WebDAV、Samba (SMB2/SMB3)** 媒体源的内容，并按 [ADR-0002](../adr/0002-jellyfin-and-file-management.md)、[ADR-0003](../adr/0003-webdav-samba-and-library-views.md)、[ADR-0004](../adr/0004-search-seek-stability-and-studio-upload.md) 与 [ADR-0005](../adr/0005-lan-security-and-cors-policy.md) 提供受限沙箱文件夹管理、范围联动多词搜索、多维排序/详细列表视图、可选短视频渲染导出工坊与局域网安全边界隔离。

> **EGM Phase 5 演进说明**：已实施基线见 `ADR-0001`–`0005`（运行于 `main@a572e7d`）；下一阶段基线安全止血、纵深加固、进程可靠性与质量门禁设计已于 Phase 5 经独立审查收敛并正式锁定于 **`Accepted (Pending Phase 8 Implementation)`** 的 [ADR-0006](../adr/0006-security-hardening-and-env-config.md) 与 [ADR-0007](../adr/0007-observability-hdr-policy-and-quality-gates.md)（尚未进入源码修改阶段）。

---

## 架构形态：模块化单体 + 内部转码子系统

```text
+--------------------------------------------------+
| 浏览器客户端 (Windows 11 Edge / Chrome / 现代浏览器) |
| React 19 + TypeScript + Tailwind + Shaka Player  |
| - 原生 <video> 直通 / MSE HLS（串行生命周期防竞态）|
| - 鼠标/触屏进度条拖拽 + 4 种播放结束行为 + 上/下一集|
| - WebVTT 全量/精简字幕渲染 + ±0.25s 偏移 + 字号调节 |
| - 范围联动多词搜索（当前目录/当前服务器/全部）+ 分页 |
| - 首页轮播 / 6 套配色 / 中英日三语 / 影院工坊上传    |
+------------------------+-------------------------+
                         | HTTP (局域网，默认 18085，/api/v1/*)
                         v
+--------------------------------------------------+
| smart-media-player (Rust + Axum 非 root 容器)     |
| - smp-core       统一领域模型、AES-256-GCM、SSRF  |
| - smp-adapters   通用适配器契约、多词分词、直连策略 |
| - smp-emby       Emby 独立 REST 适配器            |
| - smp-jellyfin   Jellyfin 独立 REST 适配器        |
| - smp-plex       Plex PIN / Token 独立适配器      |
| - smp-webdav     WebDAV (RFC 4918) 独立适配器     |
| - smp-samba      Samba (SMB2/3) 无特权适配器      |
| - smp-playback   可观测三级播放决策引擎            |
| - smp-storage    SQLite + SQLx 版本化迁移         |
| - file_manager   受限路径沙箱文件管理与递归搜索     |
| - fframes_ext    可选影院片头 / 上传渲染导出桥接    |
| - 并发多源聚合 + 条目/硬件/目录分层内存 TTL 缓存   |
+-----------+-------------------------+------------+
            |                         | Docker 私有内部网 (smp-internal)
            | 局域网直连（禁用代理）    | + X-Internal-Token 鉴权
            v                         v
+-----------------------+  +----------------------------------------+
| Emby / Jellyfin /     |  | smart-media-transcoder (Rust + FFmpeg) |
| Plex / WebDAV / Samba |  | - smp-hardware: /dev/dri & GPU 单帧探测 |
+-----------------------+  | - 全链路 Intel VAAPI + 两级软解回退     |
                           | - 并发/超时/取消自动清理 & 孤儿目录清扫  |
                           | - 2s HLS / fMP4 切片 & WebVTT 字幕提取  |
                           | - 工坊上传短视频转码与片头拼接渲染       |
                           +----------------------------------------+
```

---

## 核心模块职责边界

| 模块路径 | 职责说明 |
|---|---|
| `crates/core` | 厂商无关领域实体、统一错误码、AES-256-GCM 凭据密文保险箱、SSRF HTTP/SMB URL 校验与日志脱敏 |
| `crates/adapters` | `MediaServerAdapter` 契约、多关键词分词与 CJK 权重匹配、统一排序及禁代理（`.no_proxy()`）防 SSRF HTTP 客户端 |
| `crates/emby` | Emby 独立适配器：账号密码/API Key 认证、库/目录浏览、多词递归搜索、`EnableTotalRecordCount`、流/字幕/图片解析、编辑/删除、进度回传 |
| `crates/jellyfin` | Jellyfin 独立适配器：`MediaBrowser` 鉴权、库/目录浏览、多词递归搜索、流/字幕/图片解析、编辑/删除、进度回传 |
| `crates/plex` | Plex 独立适配器：PIN OAuth + `X-Plex-Token`、库/目录浏览、多词搜索、时间线回传、编辑/删除 |
| `crates/webdav` | WebDAV 独立适配器：`PROPFIND` 浏览、60s 目录缓存、BFS 边扫边搜（含目录）、外挂字幕发现、`MOVE`/`DELETE` 与 HTTP 206 流代理 |
| `crates/samba` | Samba SMB2/3 无特权适配器：`0600` 临时凭据守卫、`-D` 安全目录定位（免疫 `;` 字符）、180s 目录缓存、BFS 边扫边搜、内网桥接转码 |
| `crates/playback` | 纯函数式播放决策引擎（Direct Play → Remux → Transcode），输出可读解释与机器可读原因码 |
| `crates/hardware` | Linux `/dev/dri` 与 NVIDIA 节点扫描及单帧 FFmpeg 硬件编码实测验证 |
| `crates/storage` | SQLite + SQLx 持久化与版本化迁移（`0001`、`0002`、`0003`） |
| `crates/transcoder` | 受控 FFmpeg 参数构造器、全链路 VAAPI 与两级回退、取消自动清理与启动孤儿清扫、字幕提取、工坊短视频渲染 |
| `crates/server` | Axum `/api/v1/*` 网关（36 路由）、严格 CORS 白名单、可选 `SMP_ADMIN_TOKEN`、全媒体源单会话 `X-Bridge-Token` 桥接、并发多源聚合（`JoinSet` + 独立超时）、无凭据代理、本地沙箱文件管理与递归搜索、SPA 托管 |
| `apps/web` | React 19 + TypeScript + Tailwind CSS + Shaka Player 全响应式三语前端 |
| `extensions/fframes-studio` | 完全隔离的可选 `fframes` 影院片头与音画同步校准工具 |

---

## 目标架构增量（`Accepted` — `ADR-0006` / `ADR-0007`，代码待 Phase 8 实现）

- **P0 基线安全止血 + 纵深防护与进程可靠性（`ADR-0006`，`M0`/`M1`）**：外挂字幕脱离 FFmpeg `argv` 凭据透传并移除转码器 `smp-lan`、`SMP_ADMIN_TOKEN` `HttpOnly; SameSite=Strict` 会话 Cookie + 前端 401 解锁弹窗并撤除 `/files/stream` 等越权免鉴权、`FileManager` 软链逃逸/删根保护修复、`proxy_media_image` XSS/OOM 与 `redact_text_secrets` 多头脱敏修复、按 IP 滑动窗口限流（`with_connect_info` + XFF 最右 + `429/Retry-After`，不限流 `/playback/sessions`）、双栈安全 `SafeDnsResolver` + Samba 预解析、`SMP_INTERNAL_TOKEN` 单点 fail-closed、1 行 AES-256-GCM 启动验密 + 原子 `0600`（`secret.key` & Samba `TempAuthFile`）、Plex PIN `(pin_id, client_id)` 后端托管、全量子进程 `.kill_on_drop(true)`/超时/并发信号量、移除 `config/default.toml` 并补齐 `.env.example` / `docker-compose.yml`。
- **可观测性、状态码透传与质量门禁（`ADR-0007`，`M2`/`M3`/`M4`）**：`DecodeMode` + SQLite `0004_transcode_decode_mode.sql` + `PlaybackSession` HUD 同步、裁剪空 HDR 开关与死枚举 `HdrRequiresToneMappingOrTranscode`、修复 `TranscoderClient` 状态码透传（`400/403/404/409`）、精简未使用的 `Queued` 状态、前端 `Vitest` + `ErrorBoundary` + 单 `AbortController` + fMP4 `MediaSource.isTypeSupported`、`docker/app.Dockerfile` 与 CI 统一 Node 22 + `npm ci`、`rust-toolchain.toml` 与 Mock Transcoder 集成测试。
- **不适用项（N/A）说明**：本项目不引入微服务注册中心、独立 Redis/PostgreSQL 外部数据库或公网多租户 OAuth 体系（遵循 `AGENTS.md §2, §3.1` 局域网模块化单体与 SQLite 边界）。
