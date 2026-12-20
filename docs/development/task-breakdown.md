# SmartMediaPlayer — 细粒度任务拆解清单（Task Breakdown）

- **治理阶段**：Phase 6 — Development Roadmap & Task Breakdown
- **日期**：2026-12-15
- **粒度规则**：每项任务分配全局唯一 `TASK-ID`，严格控制在 **1–3 个模块** 内，明确列出目标文件、前置依赖、核心变更要点与真实可执行验收命令；未批准的可选优化项严格隔离在 `TASK-OPT-*`。

---

## Milestone `M0` — P0 基线安全止血（`TASK-001` – `TASK-005`）

### `TASK-001` — 外挂字幕脱离 FFmpeg `argv` 凭据透传、stderr 脱敏与撤除转码器 `smp-lan`
- **关联项**：`GFR-002`、`ADR-0005`（增补）、`ADR-0006 §1`
- **前置依赖**：无
- **涉及模块（3）**：`crates/server`、`crates/transcoder`、`docker`（+ `docs/api/openapi.yaml`）
- **目标文件**：
  - `crates/server/src/routes.rs`（`serve_session_subtitle` 约 `L1851-1887`）
  - `crates/transcoder/src/manager.rs`（`start_job` / `extract_subtitle_vtt` 约 `L194,778-824`）
  - `docker-compose.yml`（`smart-media-transcoder.networks` 约 `L70-72`）
  - `docs/api/openapi.yaml`（`/internal/sessions/{session_id}/raw` 约 `L333-340`）
- **实施要点**：
  1. `serve_session_subtitle` 拉取到非 `WEBVTT` 外挂字幕正文后，写入共享 `state.transcode_dir/subtitles/src-<uuid>.<ext>`，仅将受控本地文件路径传入 `extract_subtitle_vtt`（完成后删除源临时文件），不再传递上游 `sub_res.url` 与 `sub_res.headers`。
  2. `TranscodeManager::start_job` 与 `extract_subtitle_vtt` 校验输入源仅允许为内部桥接源（`SMP_SELF_URL` / `http://smart-media-player:8080`）或 `transcode_dir/subtitles/` 路径；`extract_subtitle_vtt` 错误信息统一经 `redact_text_secrets` 脱敏。
  3. 从 `docker-compose.yml` 移除 `smart-media-transcoder` 的 `- smp-lan` 挂载；同步更新 `openapi.yaml` 桥接鉴权说明（`X-Bridge-Token` / `X-Internal-Token`）。
- **验收命令**：
  - `cargo test -p smp-transcoder -p smp-server`（新增单测验证 `extract_subtitle_vtt` 拒绝外部上游 URL 且 stderr 脱敏）

---

### `TASK-002` — `FileManager` 符号链接沙箱逃逸与删根绕过修复
- **关联项**：`GFR-004`、`ADR-0006 §1`
- **前置依赖**：无
- **涉及模块（1）**：`crates/server`
- **目标文件**：`crates/server/src/file_manager.rs`（`resolve_existing`、`list_dir`、`search_dir`、`rename`、`move_entry`、`delete_entry`）
- **实施要点**：
  1. `list_dir` 与 `search_dir` 先调用 `tokio::fs::symlink_metadata`，拒绝跟随指向 `canon_root` 外部的符号链接（内部目录遍历防环）。
  2. `delete_entry`、`rename`、`move_entry` 改为规范化**父目录**并校验 `canon_parent.starts_with(&canon_root)`，校验单层末段文件名且**不跟随末尾符号链接**；强制拒绝 `target_abs == canon_root`（以及规范化后等于 `canon_root`）；删除符号链接时仅调用 `remove_file` 解除链接本身。
  3. 编写单元测试：越界软链搜索拦截、指向根目录软链删除/重命名/移动被拒（且根目录完好）、普通软链删除仅删链接不删目标。
- **验收命令**：
  - `cargo test -p smp-server file_manager`

---

### `TASK-003` — `proxy_media_image` 同源 XSS/OOM 修复、`redact_text_secrets` 多头脱敏与 URL SSRF 加固
- **关联项**：`GFR-010`、`ADR-0006 §1`
- **前置依赖**：无
- **涉及模块（2）**：`crates/core`、`crates/server`
- **目标文件**：
  - `crates/core/src/security.rs`（`validate_server_url`、`redact_text_secrets`）
  - `crates/server/src/routes.rs`（`proxy_media_image` 约 `L931-979`）
- **实施要点**：
  1. `proxy_media_image` 仅放行 `image/jpeg`、`image/png`、`image/webp`、`image/gif`、`image/avif`（拒绝 `image/svg+xml`、`text/html` 等），流式分块读取并强制上限 `10 MB`，附加 `X-Content-Type-Options: nosniff` 与 `Content-Security-Policy: default-src 'none'; sandbox`。
  2. 重写 `redact_text_secrets` 头脱敏循环：使用递进游标 offset + 大小写不敏感头名匹配，新增 `X-MediaBrowser-Token:` 与 `X-Admin-Token:`，确保同一文本多个同类认证头全部脱敏。
  3. `validate_server_url` 剥离主机名末尾 `.`（拦截 `metadata.google.internal.`）；生产模式默认拦截回环与内部服务目标（`#[cfg(test)]` 或 `SMP_ALLOW_LOOPBACK_UPSTREAM=1` 放行）。
- **验收命令**：
  - `cargo test -p smp-core security`
  - `cargo test -p smp-server`

---

### `TASK-004` — 后端 `SMP_ADMIN_TOKEN` 会话 Cookie 闭环与越权免鉴权豁免撤除
- **关联项**：`GFR-003`、`ADR-0005`（增补）、`ADR-0006 §1`
- **前置依赖**：`TASK-003`
- **涉及模块（1）**：`crates/server`
- **目标文件**：
  - `crates/server/src/state.rs`（HMAC 会话 Cookie 签发/验签辅助）
  - `crates/server/src/routes.rs`（`optional_admin_auth`、新增 `POST /api/v1/auth/login`、`GET /api/v1/auth/status`）
  - `docs/api/openapi.yaml`（新增 `/auth/login`、`/auth/status`）
- **实施要点**：
  1. 新增 `POST /api/v1/auth/login`（常量时间校验 `SMP_ADMIN_TOKEN`，成功返回 `Set-Cookie: smp_admin_session=<hmac_token>; HttpOnly; SameSite=Strict; Path=/api/v1`）与 `GET /api/v1/auth/status`（返回 `{ auth_required, authenticated }`）。
  2. `optional_admin_auth` 同时接受有效 `smp_admin_session` Cookie、`X-Admin-Token` 与 `Authorization: Bearer`。
  3. 撤除 `GET /files/stream`、`/media/.../image`、`/extensions/fframes/clips/*`、`/extensions/fframes/assets/*` 的无条件免鉴权豁免；仅保留 `/health`、`/auth/login`、`/auth/status`、`/internal/*` 及 `/playback/sessions/{uuid}/...`。
- **验收命令**：
  - `cargo test -p smp-server`（含单测验证开启 `SMP_ADMIN_TOKEN` 时未登录访问 `/files/stream` 返回 401，登录后携带 Cookie 返回 200）

---

### `TASK-005` — 前端 `SMP_ADMIN_TOKEN` 401 解锁弹窗与会话登录集成
- **关联项**：`GFR-003`、`ADR-0006 §1`
- **前置依赖**：`TASK-004`
- **涉及模块（1）**：`apps/web`
- **目标文件**：
  - `apps/web/src/lib/api.ts`（确保 `credentials: 'same-origin'`、暴露 `loginAdmin` / `getAuthStatus`、识别 401 回调触发）
  - `apps/web/src/components/AdminUnlockModal.tsx`（新建极简口令输入弹窗）
  - `apps/web/src/App.tsx`、`apps/web/src/lib/i18n.ts`（接入 401 弹窗与三语文案）
- **实施要点**：
  1. 当后端未配置 `SMP_ADMIN_TOKEN` 时前端行为 100% 不变（零弹窗、零额外拦截）。
  2. 当任意 API 返回 401 时弹出 `AdminUnlockModal`，提交口令调用 `POST /api/v1/auth/login` 获取 `HttpOnly` Cookie 后自动刷新页面/重试请求；同源 `<video>`/`<img>` 自动携带 Cookie。
- **验收命令**：
  - `npm --prefix apps/web run lint && npm --prefix apps/web run build`

---

## Milestone `M1` — 纵深安全、进程可靠性与单一配置源（`TASK-006` – `TASK-011`）

### `TASK-006` — `SMP_INTERNAL_TOKEN` 单点 Fail-Closed、删除 `config/default.toml` 与配置基线补全
- **关联项**：`GFR-008`、`GFR-019`、`ADR-0006 §4, §7`
- **前置依赖**：`M0` 通过
- **涉及模块（3）**：`crates/core`、`crates/server`、`crates/transcoder`（+ `.env.example`、`docker-compose.yml`、`docker/app.Dockerfile`、删除 `config/default.toml`）
- **目标文件**：
  - `crates/core/src/security.rs`、`crates/core/src/lib.rs`（新增 `validate_internal_token`）
  - `crates/server/src/main.rs`、`crates/server/src/state.rs`（移除 `state.rs:116-117` 重复读 env，由 `main.rs` 注入已校验 token）
  - `crates/transcoder/src/main.rs`
  - `.env.example`、`docker-compose.yml`、`docker/app.Dockerfile`、删除 `config/default.toml`
- **实施要点**：
  1. `validate_internal_token(raw, allow_dev)`：`.trim()` 后拒绝缺失、`< 16` 字符或忽略大小写命中 `["change-me-in-env-file", "smp-dev-internal-token", "replace-with-strong-random-token"]`；当 `SMP_ALLOW_DEV_TOKEN` 为 `1`/`true` 时告警放行。
  2. 仅在两个二进制的 `main.rs` 调用校验，保持 `AppState::new` / 现有单元测试零全局 env 竞争。
  3. 删除 `config/default.toml` 及 `docker/app.Dockerfile:46` 对应 `COPY`；补齐 `.env.example` 全量变量（`SMP_UID`/`SMP_GID`/`SMP_ADMIN_TOKEN`/`SMP_ALLOWED_ORIGINS`/`SMP_TRUST_PROXY`/`SMP_SELF_URL` 及注释 `# SMP_ALLOW_DEV_TOKEN=1`），并在 `docker-compose.yml` 透传新变量、移除 `:-change-me-in-env-file`。
- **验收命令**：
  - `cargo test --workspace`（含 `validate_internal_token` 边界单测）

---

### `TASK-007` — 1 行 AES-256-GCM 启动验密与 `secret.key` / Samba `TempAuthFile` 原子 `0o600`
- **关联项**：`GFR-013`、`ADR-0006 §4`
- **前置依赖**：`TASK-006`
- **涉及模块（3）**：`crates/storage`、`crates/server`、`crates/samba`
- **目标文件**：
  - `crates/storage/src/lib.rs`（`Storage::connect` 末尾执行 `verify_vault_key()`）
  - `crates/server/src/main.rs`（`load_or_create_master_key`：`#[cfg(unix)]` 原子 `create_new(true).mode(0o600)` + 0 字节文件显式报错）
  - `crates/samba/src/lib.rs`（`TempAuthFile::create` 约 `L57-85` 改用原子 `create_new(true).mode(0o600)`）
- **实施要点**：
  1. `Storage::verify_vault_key()` 查询 `SELECT encrypted_token FROM media_servers ORDER BY created_at ASC LIMIT 1`；若存在记录则用 `self.vault.decrypt` 试解密，失败立即返回带恢复指引的 `AppError::Storage`；0 行空库直接通过（不建 `app_meta` 表）。
  2. `load_or_create_master_key` 检测 0 字节文件直接报错；新建密钥及 Samba 临时凭据文件在 Unix 均使用 `OpenOptions::new().write(true).create_new(true).mode(0o600)`，非 Unix 平台用 `#[cfg(not(unix))]` 保持 Windows 测试可编译。
- **验收命令**：
  - `cargo test -p smp-storage -p smp-server -p smp-samba`（含密钥错配阻断与 0 行空库通过单测）

---

### `TASK-008` — 按 IP 独立滑动窗口限流、`with_connect_info` 与 `429`/`Retry-After` 契约
- **关联项**：`GFR-005`、`ADR-0006 §2`
- **前置依赖**：`TASK-004`、`TASK-006`
- **涉及模块（2）**：`crates/core`、`crates/server`
- **目标文件**：
  - `crates/core/src/error.rs`（如需统一 `RATE_LIMITED` 辅助）
  - `crates/server/src/main.rs`（`L67` 改用 `router.into_make_service_with_connect_info::<SocketAddr>()`）
  - `crates/server/src/state.rs`、`crates/server/src/routes.rs`（3 组按 IP 限流器与 `extract_client_ip`）
- **实施要点**：
  1. `RateLimiter` 升级为 `HashMap<IpAddr, VecDeque<Instant>>`（1,024 桶上限 + 过期清理 + 最旧桶 LRU 淘汰），超限返回 `Err(retry_after_secs)` 并响应 `429` + `Retry-After` 头 + JSON `RATE_LIMITED`。
  2. `extract_client_ip`：`SMP_TRUST_PROXY=true|1` 时取 `X-Forwarded-For` **最右**合法 IP（回退 `X-Real-IP` → `Option<ConnectInfo<SocketAddr>>` → `127.0.0.1`）；关闭时忽略所有代理头。
  3. 仅挂载于 `auth`（`20/60s`）、`file_write`（`30/60s`）、`studio_render`（`6/60s`）路由组，**明确不对 `POST /playback/sessions` 限流**。
  4. 新增 `TcpListener` 真实连接集成测试与 XFF 伪造首跳单元测试。
- **验收命令**：
  - `cargo test -p smp-server`

---

### `TASK-009` — 双栈安全 `SafeDnsResolver` 与 Samba DNS 预解析
- **关联项**：`GFR-011`、`ADR-0006 §3`
- **前置依赖**：`TASK-003`
- **涉及模块（3）**：`crates/core`、`crates/adapters`、`crates/samba`
- **目标文件**：
  - `crates/core/src/security.rs`、`crates/core/src/lib.rs`（公开 `is_blocked_metadata_ip` 与链接本地识别函数）
  - `crates/adapters/Cargo.toml`（加 `tokio.workspace = true`）、`crates/adapters/src/lib.rs`（`SafeDnsResolver` 挂载至 `build_safe_http_client`）
  - `crates/samba/src/lib.rs`（执行 `smbclient` 前预解析并传 `-I <ip>`）
- **实施要点**：
  1. `SafeDnsResolver`：去末尾 `.` 拦截 `metadata` / `metadata.google.internal`；IP 字面量直通检查；主机名 `lookup_host((host, 0))`：云元数据/未指定地址严格 fail-all，双栈多记录自动过滤 `fe80::/10`（仅过滤后为空才拒绝）。
  2. `SambaAdapter` 解析 SMB 主机名复用同一过滤逻辑并向 `smbclient` 传递 `-I <ip>`，封堵 `smbclient` DNS 重绑定。
- **验收命令**：
  - `cargo test -p smp-core -p smp-adapters -p smp-samba`

---

### `TASK-010` — Plex PIN `(pin_id, client_id)` 后端短时托管与前端"测试连接"兼容
- **关联项**：`GFR-012`、`ADR-0006 §5`
- **前置依赖**：`TASK-008`
- **涉及模块（3）**：`crates/server`、`apps/web`、`docs/api`
- **目标文件**：
  - `crates/server/src/state.rs`、`crates/server/src/routes.rs`（`pending_plex_pins`、`POST/GET /servers/plex/pin*`、`POST /servers/test`、`POST /servers`）
  - `apps/web/src/lib/api.ts`、`apps/web/src/components/ServersPanel.tsx`、`apps/web/src/types.ts`
  - `docs/api/openapi.yaml`
- **实施要点**：
  1. `POST/GET /servers/plex/pin*` 统一返回脱敏 `PlexPinPublicResponse { id, code, auth_url, client_id, authorized }`，严禁下发 `auth_token`。
  2. `pending_plex_pins`（15m TTL、64 上限）绑定 `(pin_id, client_id)` 且单 PIN 最多 5 次尝试；`POST /servers/test` 支持 `plex_pin_id` + `client_id` 非破坏性 peek；`POST /servers` 在 `authenticate + upsert_server` 均成功后 consume；明确 `404`/`400`/`403` 错误码。
  3. 前端 `ServersPanel.tsx` 改存 `plexPinId` 与 `clientId`，支持先"测试连接"再"保存"，保留手工粘贴 `access_token` 兼容路径。
- **验收命令**：
  - `cargo test -p smp-server`
  - `npm --prefix apps/web run lint && npm --prefix apps/web run build`

---

### `TASK-011` — 全量子进程 `.kill_on_drop(true)`、超时、并发信号量与目录/会话清理
- **关联项**：`GFR-009`、`ADR-0006 §6`
- **前置依赖**：`TASK-001`、`TASK-007`
- **涉及模块（3）**：`crates/transcoder`、`crates/server`、`crates/samba`
- **目标文件**：
  - `crates/transcoder/src/manager.rs`（`extract_subtitle_vtt`、`render_studio_clip`、`cleanup_expired_jobs`、`run_ffmpeg_with_timeout`、`probe_local_video`）
  - `crates/server/src/fframes_ext.rs`、`crates/server/src/routes.rs`、`crates/server/src/transcoder_client.rs`
  - `crates/samba/src/lib.rs`（`run_smb_cmd_in_dir`）
- **实施要点**：
  1. 全仓所有 `tokio::process::Command` 统一加 `.kill_on_drop(true)` 与显式超时（含 `fframes_ext.rs:233,260,369`）。
  2. 增加 `Semaphore`：`render_studio_clip` / `fframes_render` 并发上限 `1`，`extract_subtitle_vtt` 并发上限 `2`；Studio 服务端总超时预算收敛至 `<= 280s`（小于客户端 `315s`）；`fframes_ext` 改用 UUID 文件名；`_uploads/` 临时上传文件加 RAII Drop Guard + 启动清扫。
  3. `extract_subtitle_vtt` 改写同目录临时文件 + 原子 `rename`；`cleanup_expired_jobs` 等待 `done_rx`（5s 超时）再删目录；`routes.rs` 淘汰空闲会话时异步取消关联转码任务并清理 `burn-{session_id}.vtt`；为 `subtitles/` 增加 TTL 定时清理。
- **验收命令**：
  - `cargo test --workspace`

---

## Milestone `M2` — 转码可观测性、状态码透传与模型收敛（`TASK-012` – `TASK-015`）

### `TASK-012` — `TranscoderClient` 状态码精确透传（`400/403/404/409`）
- **关联项**：`GFR-006`、`ADR-0007 §3`
- **前置依赖**：`M1` 通过
- **涉及模块（1）**：`crates/server`
- **目标文件**：`crates/server/src/transcoder_client.rs`
- **实施要点**：
  1. 提取统一上游错误映射函数 `map_transcoder_error(status, body)`：尝试解析 `ErrorResponse.message`（回退原正文），精确映射 `400 -> BadRequest`、`403 -> Forbidden`、`404 -> NotFound`、`409 -> Conflict`，仅传输层故障或 `5xx` 映射 `AppError::Transcoder`（`502`）。
  2. 覆盖 `start_job`、`cancel_job`、`get_job`、`fetch_job_file`、`extract_subtitle_vtt`、`render_studio_clip`，并编写状态码透传单元测试。
- **验收命令**：
  - `cargo test -p smp-server transcoder_client`

---

### `TASK-013` — 裁剪死枚举 `HdrRequiresToneMappingOrTranscode` 与 `TranscodeStatus::Queued`
- **关联项**：`GFR-001`、`GFR-007`、`ADR-0007 §2, §3`
- **前置依赖**：`TASK-012`
- **涉及模块（3）**：`crates/core`、`crates/playback`、`crates/transcoder`
- **目标文件**：
  - `crates/core/src/models.rs`（移除 `DecisionReason::HdrRequiresToneMappingOrTranscode` 与 `TranscodeStatus::Queued`）
  - `crates/playback/src/lib.rs`（清理任何残余引用并补 HDR 直通策略测试）
  - `crates/transcoder/src/manager.rs`（移除 `L277,675,757` 处 `Queued` 匹配分支）
- **验收命令**：
  - `cargo test -p smp-core -p smp-playback -p smp-transcoder`

---

### `TASK-014` — 后端 `DecodeMode`、`0004_transcode_decode_mode.sql`、`PlaybackSession` 同步与 OpenAPI 补全
- **关联项**：`GFR-007`、`GFR-019`、`ADR-0007 §1`
- **前置依赖**：`TASK-013`
- **涉及模块（3）**：`crates/core` + `crates/storage`、`crates/transcoder`、`crates/server`（+ `docs/api/openapi.yaml`）
- **目标文件**：
  - `crates/core/src/models.rs`（新增 `DecodeMode`，扩展 `TranscodeJob` 与 `PlaybackSession` 的 `decode_mode` / `fallback_used`）
  - `crates/storage/migrations/0004_transcode_decode_mode.sql`（新建）、`crates/storage/src/lib.rs`（持久化 `decode_mode`、修正 `L222` `"queued"` → `"preparing"`）
  - `crates/transcoder/src/manager.rs`（全 VAAPI / 混合 VAAPI / Remux / 软编各阶段赋值 `decode_mode`）
  - `crates/server/src/routes.rs`（`create_playback_session`、`get_playback_session` 实时同步 `active_acceleration`/`decode_mode`/`fallback_used`）
  - `docs/api/openapi.yaml`（移除 `queued`，补齐 `TranscodeJob.{target,pid,decode_mode}` 与 `PlaybackSession.{decode_mode,fallback_used}`）
- **验收命令**：
  - `cargo test --workspace`（含 `0004` 迁移与 `upsert_transcode_job` 单元测试）

---

### `TASK-015` — 前端 `decode_mode` / `fallback_used` 类型定义与播放器 HUD / 设置页实时展示
- **关联项**：`GFR-007`、`ADR-0007 §1`
- **前置依赖**：`TASK-014`
- **涉及模块（1）**：`apps/web`
- **目标文件**：
  - `apps/web/src/types.ts`（`DecodeMode`、`TranscodeJob.decode_mode`、`PlaybackSession.{decode_mode,fallback_used}`，移除 `'queued'`）
  - `apps/web/src/lib/api.ts`（新增 `getPlaybackSession(sessionId)`）
  - `apps/web/src/components/VideoPlayer.tsx`（诊断面板打开时刷新会话并展示 `decode_mode` 与 `fallback_used`）
  - `apps/web/src/components/SettingsPanel.tsx`、`apps/web/src/lib/i18n.ts`（转码任务列表展示 `decode_mode` 与三语文案）
- **验收命令**：
  - `npm --prefix apps/web run lint && npm --prefix apps/web run build`

---

## Milestone `M3` — 前端工程化、fMP4 MSE 探测与测试基线（`TASK-016` – `TASK-018`）

### `TASK-016` — `capabilities.ts` fMP4 `mseMime` 精确探测与 `resetCapabilitiesCache()`
- **关联项**：`GFR-015`、`ADR-0007 §4`
- **前置依赖**：`M2` 通过
- **涉及模块（1）**：`apps/web`
- **目标文件**：`apps/web/src/lib/capabilities.ts`
- **实施要点**：
  1. 在 `VIDEO_PROBES` 为 `hevc`/`av1`/`vp9` 显式配置 fMP4 `mseMime`；当 `supports_mse === true` 时，`hevc`/`av1` 要求 `supported && MediaSource.isTypeSupported(mseMime)`，`vp9` 要求 `supported && (MediaSource.isTypeSupported(mseMime) || MediaSource.isTypeSupported(probe.mime))`。
  2. 导出 `resetCapabilitiesCache()` 供单元测试隔离运行。
- **验收命令**：
  - `npm --prefix apps/web run lint && npm --prefix apps/web run build`

---

### `TASK-017` — 单一 `AbortController` 请求取消守卫与三语 `ErrorBoundary`
- **关联项**：`GFR-018`、`ADR-0007 §4`
- **前置依赖**：`TASK-015`
- **涉及模块（1）**：`apps/web`
- **目标文件**：
  - `apps/web/src/lib/api.ts`（为 `listLibraries`/`listMedia`/`listFiles`/`getMediaDetail` 透传 `signal?: AbortSignal`，导出 `isAbortError`）
  - `apps/web/src/components/ErrorBoundary.tsx`（新建，支持 `title?`/`retryLabel?`/`onReset?`）
  - `apps/web/src/App.tsx`、`apps/web/src/lib/i18n.ts`（使用单一 `AbortController` 取消旧请求并在 `then`/`catch`/`finally` 检查 `ctrl.signal.aborted`，去除多余计数状态；用 `ErrorBoundary` 包裹播放器、文件管理、工坊与主视图）
- **验收命令**：
  - `npm --prefix apps/web run lint && npm --prefix apps/web run build`

---

### `TASK-018` — 引入 `Vitest` + `happy-dom`、开启 `noUnusedLocals/Parameters` 并编写 4 大核心库单元测试
- **关联项**：`GFR-014`、`GFR-015`、`GFR-018`、`ADR-0007 §4`
- **前置依赖**：`TASK-016`、`TASK-017`
- **涉及模块（1）**：`apps/web`
- **目标文件**：
  - `apps/web/package.json`、`apps/web/package-lock.json`（仅在 `devDependencies` 添加 `vitest`、`happy-dom`，添加 `"test": "vitest run"`）
  - `apps/web/vitest.config.ts`（新建，`environment: 'happy-dom'`）、`apps/web/tsconfig.json`（开启 `noUnusedLocals: true`、`noUnusedParameters: true`）
  - `apps/web/src/lib/{vtt,capabilities,api,theme}.test.ts`（新建，显式 `import { describe, it, expect, vi } from 'vitest'`）
- **验收命令**：
  - `npm --prefix apps/web run lint`
  - `$env:CI='true'; npm --prefix apps/web test`
  - `npm --prefix apps/web run build`

---

## Milestone `M4` — CI 门禁、Docker 运行时统一与集成测试（`TASK-019` – `TASK-020`）

### `TASK-019` — Docker Stage 1 统一 `node:22-bookworm-slim` + `npm ci`、`rust-toolchain.toml` 与 GitHub Actions CI
- **关联项**：`GFR-014`、`ADR-0007 §5`
- **前置依赖**：`M3` 通过（`TASK-018` 已刷新 `package-lock.json`）
- **涉及模块（3）**：`docker`、根目录工具链、`.github/workflows`
- **目标文件**：
  - `docker/app.Dockerfile`（Stage 1 切换为 `node:22-bookworm-slim` + `npm ci && npm run build`）
  - `rust-toolchain.toml`（新建，锁定 `1.90.0` + `rustfmt`/`clippy`）
  - `.github/workflows/ci.yml`（新建，Rust `fmt`/`clippy -D warnings`/`test --workspace --all-targets` + Web Node 22 `npm ci`/`lint`/`CI=true npm test`/`build`）
- **验收命令**：
  - `cargo fmt --all -- --check`
  - `cargo clippy --workspace --all-targets -- -D warnings`
  - `cargo test --workspace --all-targets`
  - `npm --prefix apps/web run lint && ($env:CI='true'; npm --prefix apps/web test) && npm --prefix apps/web run build`

---

### `TASK-020` — 后端 Mock Transcoder 与安全端到端集成测试补齐
- **关联项**：`GFR-005`、`GFR-006`、`GFR-007`、`ADR-0007 §5`
- **前置依赖**：`M0`、`M1`、`M2`、`TASK-019`
- **涉及模块（1）**：`crates/server`
- **目标文件**：`crates/server/tests/integration_playback.rs`
- **实施要点**：
  1. 在既有 Emby Direct Play 集成测试基础上，搭建本地 Mock Transcoder（`axum::serve` 随机端口），覆盖：
     - Remux 与 Transcode 会话创建 + `decode_mode`/`fallback_used` 经 `GET /api/v1/playback/sessions/{id}` 同步返回；
     - 并发超限返回真实 `409 Conflict`（验证不再是 `502`）；
     - 取消转码归属校验：`缺 session_id -> 400`、`错误 session_id -> 403`、`匹配 session_id -> 200`；
     - CORS 白名单预检拦截非法 `Origin`、SSRF 拦截（含末尾点与 IPv4-mapped IPv6）；
     - `SMP_ADMIN_TOKEN` 开启时 `/files/stream` 未登录 `401`、经 `/api/v1/auth/login` Cookie 鉴权后 `200`；
     - 真实 `TcpListener` 验证 `ConnectInfo` 按 IP 独立限流返回 `429` + `Retry-After`。
- **验收命令**：
  - `cargo test --workspace --all-targets`

---

## 隔离的未批准可选任务（`TASK-OPT-*` — 严禁纳入 Phase 8 当前里程碑）

| 任务编号 | 名称 | 来源 | 状态 | 说明 |
| :--- | :--- | :--- | :---: | :--- |
| `TASK-OPT-001` | 网关 `fetch_job_file` 流式转发、`AtomicI64` `last_accessed` 与 `FileManager` `tokio::fs`/`spawn_blocking` | `GFR-016` | `Deferred` | 顺延至 Phase 13 性能优化，当前 1–2 人家庭局域网非阻塞 |
| `TASK-OPT-002` | 拆分 `VideoPlayer.tsx`（2,197 行）与 `App.tsx`（1,613 行）为独立子模块 | `ADR-0007` | `Deferred` | 顺延至 Phase 13，避免与安全/门禁改造耦合增大回归风险 |
| `TASK-OPT-003` | 基于实测硬件/OpenCL 滤镜的 HDR→SDR 服务端色调映射 | `GFR-001` | `Unapproved` | 需单独评估 N5095A 硬件能力并起草独立 ADR |
