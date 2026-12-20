# ADR-0006：基线安全止血、纵深防护、进程可靠性与单一环境变量配置源

- **状态**：`Accepted & Implemented (M0 + M1 Verified)`（已于 Phase 8 `M0`/`M1` 全部实施并通过本地回归验证）
- **日期**：2026-12-15
- **修订关系**：Amends [ADR-0005](./0005-lan-security-and-cors-policy.md)（补齐外挂字幕隔离、`SMP_ADMIN_TOKEN` 会话 Cookie 与转码器网络隔离）
- **关联需求与决议**：`REQ-SEC-006`–`010`、`REQ-F-014`；`OQ-002=B`、`OQ-005=A`、`OQ-006=A`、`OQ-007=A`；[review-resolution.md](../audits/review-resolution.md)（`GFR-002`–`005`、`GFR-008`–`013`、`GFR-019`）

## 背景（Context）

Phase 0 盘点与 Phase 4 独立 Goldfish 审查确认，除原有 5 项纵深安全与配置收敛需求外，既有代码基线还存在若干必须优先止血的 Critical / High 缺陷：
1. **外挂字幕凭据泄漏与转码器网络暴露（`GFR-002`）**：`routes.rs:1869-1878` 仍将原始上游字幕 URL 与认证头透传进 FFmpeg `-headers` `argv` 且 stderr 未脱敏；`docker-compose.yml:70-72` 仍把 `smart-media-transcoder` 接入 `smp-lan`。
2. **`SMP_ADMIN_TOKEN` 鉴权双向破洞（`GFR-003`）**：开启令牌后 `GET /files/stream` 等可预测路径仍免鉴权，而前端 SPA 未携带令牌会导致全站 401 瘫痪。
3. **`FileManager` 软链逃逸与删根绕过（`GFR-004`）**：`search_dir` 跟随软链越狱；`delete_entry`/`rename`/`move_entry` 仅校验 `rel.is_empty()` 且对已 canonicalize 路径调用 `symlink_metadata`，删除指向 `/app/media` 的软链将执行 `remove_dir_all("/app/media")`。
4. **图片代理 XSS/OOM 与日志脱敏缺陷（`GFR-010`）**：`proxy_media_image` 透传 `image/svg+xml`/`text/html` 且无体积上限；`redact_text_secrets` 从索引 0 重搜导致第 2 个及以上同类头漏脱敏，且漏掉 `X-MediaBrowser-Token`/`X-Admin-Token`。
5. **纵深加固与进程可靠性缺口（`GFR-005`、`008`、`009`、`011`、`012`、`013`）**：限流缺 `ConnectInfo` 与正确 XFF 解析、DNS 重绑定、弱 `SMP_INTERNAL_TOKEN` 占位值、Samba/主密钥 `umask` 竞态、Plex PIN 令牌经浏览器中转、多处子进程缺 `.kill_on_drop(true)`/超时/并发信号量，以及未解析的 `config/default.toml`。

## 决策（Decision — Accepted, Pending Phase 8 Implementation）

### 1. P0 基线安全止血（Phase 8 `M0`）
- **外挂字幕零上游凭据传递 + 转码器物理隔离（`GFR-002`）**：
  - `serve_session_subtitle`（`crates/server/src/routes.rs:1851-1887`）已拉取外挂字幕正文后，不再把上游 `sub_res.url` 与 `sub_res.headers` 传给 `transcoder.extract_subtitle_vtt`，改为写入共享 `state.transcode_dir/subtitles/src-<uuid>.<ext>` 临时文件并由转码器仅读取受控本地路径（转码完成后立即清理临时源文件）。
  - `TranscodeManager::start_job` / `extract_subtitle_vtt` 限制输入源仅为 `SMP_SELF_URL` 内部桥接源或 `transcode_dir/subtitles/` 受控文件；`extract_subtitle_vtt` 报错 stderr 调用 `redact_text_secrets`。
  - 从 `docker-compose.yml:70-72` 移除 `smart-media-transcoder` 的 `- smp-lan` 挂载，仅保留 `smp-internal`（`internal: true`）。
- **`SMP_ADMIN_TOKEN` 会话 Cookie 与免鉴权收紧（`GFR-003`）**：
  - 新增 `POST /api/v1/auth/login`（常量时间校验 `SMP_ADMIN_TOKEN`，通过后签发 HMAC-SHA256 签名且带 `HttpOnly; SameSite=Strict; Path=/api/v1` 的会话 Cookie）与 `GET /api/v1/auth/status`；`optional_admin_auth` 同时接受该 Cookie、`X-Admin-Token` 或 `Authorization: Bearer`。
  - 前端 `apps/web` 遇 401 时弹出极简管理口令解锁弹窗（调用 `/api/v1/auth/login` 后自动重试，零修改正常局域网免配置体验）。
  - 撤除 `optional_admin_auth` 对 `GET /files/stream`、`/media/.../image`、`/extensions/fframes/clips/*`、`/extensions/fframes/assets/*` 的免鉴权豁免（同源 `<video>`/`<img>` 自动携带会话 Cookie；仅保留 `/health`、`/auth/login`、`/auth/status`、自带独立认证的 `/internal/*` 及不可预测 UUIDv4 的 `/playback/sessions/{uuid}/...`）。
- **`FileManager` 软链沙箱与删根保护加固（`GFR-004`）**：
  - `list_dir` 与 `search_dir` 使用 `tokio::fs::symlink_metadata` 识别符号链接，默认禁止跨出 `canon_root` 跟随（并对允许的内部路径记录 `(dev, ino)` 防环）。
  - `delete_entry`、`rename`、`move_entry` 改为规范化**父目录**并校验 `canon_parent.starts_with(&canon_root)`，拼接单层末段名称且不跟随末尾软链，显式强制 `target_abs != canon_root`（以及规范化目标不等于 `canon_root`）；删除软链时仅解除链接本身（`remove_file`）绝不穿透删除目标目录。
- **图片代理 XSS/OOM 与多头脱敏修复（`GFR-010`）**：
  - `proxy_media_image` 严格校验响应 `Content-Type` 白名单（`image/jpeg`、`image/png`、`image/webp`、`image/gif`、`image/avif`，显式拒绝 `image/svg+xml` 与 `text/html`）、分块读取限制最大 `10 MB`，附加 `X-Content-Type-Options: nosniff` 与 `Content-Security-Policy: default-src 'none'; sandbox`。
  - 修复 `redact_text_secrets` 使用递进游标 offset 与大小写不敏感头名匹配，补充 `X-MediaBrowser-Token` 与 `X-Admin-Token`。
  - `validate_server_url` 剥离主机名末尾 `.`（阻断 `metadata.google.internal.`）；生产默认禁止访问 `SMP_TRANSCODER_URL`/`SMP_SELF_URL` 及回环地址（`#[cfg(test)]` 或显式 `SMP_ALLOW_LOOPBACK_UPSTREAM=1` 除外）。

### 2. 按 IP 独立滑动窗口限流（`GFR-005`，Phase 8 `M1`）
- `crates/server/src/main.rs:67` 改用 `axum::serve(listener, router.into_make_service_with_connect_info::<SocketAddr>())`（并补真实 `TcpListener` 集成测试）；Handler 提取 `Option<ConnectInfo<SocketAddr>>`（`oneshot` 单测回退 `127.0.0.1`）。
- 仅当 `SMP_TRUST_PROXY` 为 `true`/`1`（忽略大小写）时，从 `X-Forwarded-For` 取**最右**非空合法 IP（剔除端口与 IPv6 方括号，失效时回退 `X-Real-IP`，再回退 `ConnectInfo`），杜绝客户端伪造首跳绕过。
- 桶上限 `1,024`：超限时先清理所有空/过期桶，若仍 `>= 1024` 则淘汰最近访问最旧的桶（LRU）。
- 触发限流统一返回 HTTP **`429 Too Many Requests`** + **`Retry-After: <secs>`** 头 + JSON `{"code":"RATE_LIMITED","message":"..."}`。
- 精确路由分组（**明确不对 `POST /playback/sessions` 限流**，避免误杀单用户 HLS 拖动与切音轨，转码并发由 `SMP_MAX_CONCURRENT_JOBS` 原子硬控）：
  - `auth_rate_limiter`（`20/60s`）：`POST /auth/login`、`POST /servers`、`POST /servers/test`、`POST /servers/plex/pin`、`DELETE /servers/{server_id}`；
  - `file_write_rate_limiter`（`30/60s`）：`POST /files/mkdir`、`POST /files/rename`、`POST /files/move`、`DELETE /files/entry`、`PATCH /media/{server_id}/{external_id}`、`DELETE /media/{server_id}/{external_id}`、`DELETE /extensions/fframes/clips/{filename}`；
  - `studio_render_rate_limiter`（`6/60s`）：`POST /extensions/fframes/render`、`POST /extensions/fframes/render-upload`。

### 3. 双栈安全 `SafeDnsResolver` 与 Samba DNS 预解析（`GFR-011`，Phase 8 `M1`）
- 在 `crates/core/src/security.rs` 与 `crates/core/src/lib.rs` 导出 `pub fn is_blocked_metadata_ip(ip: IpAddr) -> bool`（并区分云元数据/未指定地址 vs IPv6 链路本地 `fe80::/10`）。
- 在 `crates/adapters/Cargo.toml` 添加 `tokio.workspace = true`，在 `crates/adapters` 实现 `SafeDnsResolver`（`reqwest::dns::Resolve`）：
  - 剥离末尾 `.` 并拦截 `metadata` / `metadata.google.internal`；IP 字面量直通检查；主机名调用 `tokio::net::lookup_host((host, 0))`；
  - **云元数据地址（`169.254.0.0/16`、`100.100.100.200`、`fd00:ec2::/32`、`0.0.0.0/8`、`::` 及 IPv4-mapped/compatible 变体）坚持严格 fail-all**（任意记录命中即拒连）；
  - **兼容家庭双栈/mDNS**：若多记录同时包含合法局域网地址与 `fe80::/10`，自动过滤 `fe80::/10` 并仅返回剩余合法地址（仅当过滤后为空时拒绝）；允许 RFC1918 私网，生产按策略拦截回环（`#[cfg(test)]` 或 `SMP_ALLOW_LOOPBACK_UPSTREAM=1` 允许）。
- `crates/samba/src/lib.rs` 在拉起 `smbclient` 前执行同规则主机名预解析，并通过 `-I <ip>` 固定连接已校验 IP。

### 4. `SMP_INTERNAL_TOKEN` 单点 Fail-Closed、1 行 AES-GCM 验密与原子 `0o600`（`GFR-008`、`GFR-013`，Phase 8 `M1`）
- 在 `smp_core::security` 新增 `validate_internal_token(raw: Option<&str>, allow_dev: bool) -> AppResult<String>`：`.trim()` 后拒绝缺失、长度 `< 16` 或命中占位黑名单（忽略大小写：`change-me-in-env-file`、`smp-dev-internal-token`、`replace-with-strong-random-token`），除非 `SMP_ALLOW_DEV_TOKEN` 为 `1`/`true`。
- 仅在 `crates/server/src/main.rs` 与 `crates/transcoder/src/main.rs` 调用校验，并将已校验令牌注入 `AppState`（移除 `crates/server/src/state.rs:116-117` 重复读 env，确保 `cargo test` 零全局 env 竞争）。
- **放弃新建 `app_meta` 表与 `0004_app_meta.sql`（`GFR-013` 方案 A）**：改为在 `Storage::connect` 末尾执行 `verify_vault_key()`——若 `media_servers` 存在记录则对首条 `encrypted_token` 执行 AES-256-GCM 试解密，解密失败立即阻断启动并输出恢复 `config/secret.key` / `SMP_MASTER_KEY` 的指引；0 行空库不阻塞启动。
- **原子 `0o600` 文件创建**：`config/secret.key`（0 字节文件直接报错拒绝覆盖，新增时使用 `#[cfg(unix)] OpenOptions::new().write(true).create_new(true).mode(0o600)` 与 `#[cfg(not(unix))] create_new(true)`）及 `crates/samba/src/lib.rs:75-83`（`TempAuthFile::create`）同步改为原子 `0o600` 创建，消除 `/tmp` 明文 SMB 密码 `umask` 竞态窗口。

### 5. Plex PIN 后端短时托管（`GFR-012`，Phase 8 `M1`）
- `POST /api/v1/servers/plex/pin` 与 `GET /api/v1/servers/plex/pin/{pin_id}?client_id=...` 统一返回脱敏 `PlexPinPublicResponse { id, code, auth_url, client_id, authorized }`，绝不向浏览器下发 `auth_token`。
- `AppState::pending_plex_pins`（15 分钟 TTL，上限 64 条，超限清过期后按 `created_at` 淘汰最旧）同时存储 `(pin_id, client_id, auth_token, created_at, attempts)`：
  - `GET` 轮询校验 `pin_id` 存在（否则 `404`）与 `client_id` 一致（否则 `403`）；
  - `POST /api/v1/servers/test` 支持 `plex_pin_id` + `client_id` **非破坏性 peek**（不存在/过期 `404`、未授权 `400`、`client_id` 不匹配 `403`）；
  - `POST /api/v1/servers` 支持 `plex_pin_id` + `client_id`（优先于手工 `access_token`），限制单 PIN 最多 5 次尝试，**仅在 `adapter.authenticate` 与 `storage.upsert_server` 均成功后 consume 移除**。

### 6. 子进程可靠性、并发信号量与磁盘清理（`GFR-009`，Phase 8 `M1`）
- 对 `crates/transcoder/src/manager.rs`、`crates/samba/src/lib.rs`、`crates/server/src/fframes_ext.rs` 中全部 `tokio::process::Command` 统一启用 `.kill_on_drop(true)` 与显式 `tokio::time::timeout`。
- 为 `render_studio_clip` / `fframes_render`（并发上限 `1`）与 `extract_subtitle_vtt`（并发上限 `2`）增加 `tokio::sync::Semaphore`；收敛 Studio 服务端总超时预算至 `<= 280s`（严格小于客户端 `315s`），为 `_uploads/` 临时上传文件加 RAII Drop Guard 与启动期清扫，`fframes_ext::render_clip` 改用 UUID 文件名防同秒碰撞。
- `extract_subtitle_vtt` 改为写同目录唯一临时文件再原子 `rename`；`cleanup_expired_jobs` 等待 `done_rx`（带 5s 超时）后再删目录；`routes.rs` 淘汰空闲会话时同步取消关联转码任务并清理 `burn-{session_id}.vtt`；为 `cache/transcode/subtitles/` 增加周期 TTL 清理。

### 7. 单一环境变量配置源（`GFR-008`、`GFR-019`，Phase 8 `M1`）
- 移除未解析的 `config/default.toml` 及 `docker/app.Dockerfile:46` 对应 `COPY` 指令。
- 在 `.env.example` 与 `docker-compose.yml` 补齐并透传全量运行环境变量（含 `SMP_TRUST_PROXY`、`SMP_ALLOW_DEV_TOKEN`、`SMP_SELF_URL`、`SMP_ADMIN_TOKEN`、`SMP_ALLOWED_ORIGINS`、`SMP_UID`、`SMP_GID`），移除 `docker-compose.yml` 中的 `:-change-me-in-env-file` 默认占位值。

## 权衡与风险（Trade-offs & Risks）

- **优点**：后端零新增重型第三方安全框架；一次性关闭外挂字幕凭据泄漏、转码器网络暴露、文件管理软链删根、图片代理 XSS、子进程孤儿化与 DNS 重绑定等全部高危缺口；用 1 行 AES-256-GCM 验密替代冗余 `app_meta` 表，保持架构简洁。
- **风险与缓解**：
  - 升级后旧 `.env` 若残留占位 `SMP_INTERNAL_TOKEN` 会拒启 → 启动错误直接输出 `openssl rand -hex 32` 命令与 `SMP_ALLOW_DEV_TOKEN=1` 提示（`RISK-002`）。
  - Docker Bridge NAT 下直连局域网客户端可能共用网桥网关 IP → 文档明确说明直连场景与前置反代 `SMP_TRUST_PROXY=true` 行为。
  - `SafeDnsResolver` 过滤双栈 `fe80::` 而对云元数据 fail-all → 避免误伤局域网 `.local`/IPv6 NAS，同时保留云元数据零容忍拦截。
