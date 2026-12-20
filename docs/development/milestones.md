# SmartMediaPlayer — 里程碑定义（Milestones）

- **治理阶段**：Phase 6 — Development Roadmap & Task Breakdown
- **日期**：2026-12-15
- **输入基线**：[ADR-0005](../adr/0005-lan-security-and-cors-policy.md)、[ADR-0006](../adr/0006-security-hardening-and-env-config.md)、[ADR-0007](../adr/0007-observability-hdr-policy-and-quality-gates.md)、[review-resolution.md](../audits/review-resolution.md)
- **执行原则（EGM Phase 8 门禁）**：每个里程碑独立可编译、独立可测、独立审批——**完成一个里程碑并通过全部验收命令后必须暂停等待用户确认，严禁跨里程碑连跑**。

---

## 里程碑总览

| 里程碑 | 名称 | 核心目标 | 闭环审查项 / 需求 | 包含任务 | 门禁验收基准 |
| :---: | :--- | :--- | :--- | :--- | :--- |
| **`M0`** | **P0 基线安全止血** | 消除 Phase 4 新发现的 4 项高危既有安全漏洞（外挂字幕 argv 泄密 + 转码器 `smp-lan`、文件管理软链逃逸/删根、图片代理 XSS/OOM 与多头脱敏、`SMP_ADMIN_TOKEN` Cookie 鉴权闭环） | `GFR-002`、`GFR-003`、`GFR-004`、`GFR-010` | `TASK-001` – `TASK-005` | `cargo test --workspace` 全通过、`npm run build` 通过、新增软链/脱敏/Cookie/字幕零凭据回归测试全绿 |
| **`M1`** | **纵深安全、进程可靠性与单一配置源** | 落地按 IP 限流、双栈安全 DNS 防重绑定、单点 fail-closed 内部令牌、1 行 AES-GCM 验密与原子 `0o600`、Plex PIN 后端托管、全量子进程 `.kill_on_drop(true)`/并发信号量、移除 `config/default.toml` | `GFR-005`、`GFR-008`、`GFR-009`、`GFR-011`、`GFR-012`、`GFR-013`、`GFR-019`(`.env`) | `TASK-006` – `TASK-011` | `cargo test --workspace --all-targets` 全通过（含 `TcpListener` 限流与 DNS 双栈单测）、`npm run build` 通过、`config/default.toml` 已清除 |
| **`M2`** | **转码可观测性、状态码透传与模型收敛** | 修复 `TranscoderClient` 状态码吞并（`400/403/404/409`）、移除死枚举（`HdrRequiresToneMappingOrTranscode` / `Queued`）、落地 `DecodeMode` + `0004_transcode_decode_mode.sql` + 播放器 HUD 实时同步与 OpenAPI 补全 | `GFR-001`、`GFR-006`、`GFR-007`、`GFR-019`(OpenAPI) | `TASK-012` – `TASK-015` | `cargo test --workspace --all-targets` 全通过（含新迁移单测）、`npm run build` 通过、`openapi.yaml` 同步完成 |
| **`M3`** | **前端工程化、fMP4 MSE 探测与测试基线** | 引入 `Vitest` + `happy-dom`、开启 `noUnusedLocals/Parameters`、落地 fMP4 `MediaSource.isTypeSupported`、单一 `AbortController` 与三语 `ErrorBoundary` | `GFR-014`(Vitest)、`GFR-015`、`GFR-018` | `TASK-016` – `TASK-018` | `npm run lint`（零未使用警告）、`CI=true npm test`（4 个核心测试套件全绿）、`npm run build` 通过 |
| **`M4`** | **CI 门禁、Docker 运行时统一与集成测试** | 统一 `docker/app.Dockerfile` 与 CI 为 Node 22 + `npm ci`、新增 `rust-toolchain.toml` 与 `.github/workflows/ci.yml`、补齐 Mock Transcoder 端到端集成测试 | `GFR-014`(Docker/CI)、`ADR-0007 §5` | `TASK-019` – `TASK-020` | `cargo fmt --all -- --check`、`cargo clippy --workspace --all-targets -- -D warnings`、`cargo test --workspace --all-targets`、`CI=true npm test` 与 `npm run build` 全部通过 |

---

## 各里程碑完成定义（Exit Criteria）

### `M0` — P0 基线安全止血
1. 外挂非 VTT 字幕转换完全经共享临时文件本地处理，FFmpeg `argv` 零上游 URL/认证头，`extract_subtitle_vtt` stderr 经过 `redact_text_secrets`，`docker-compose.yml` 中 `smart-media-transcoder` 仅保留 `smp-internal`。
2. `FileManager` 的 `list_dir`/`search_dir` 不再跟随越界符号链接，`delete_entry`/`rename`/`move_entry` 无法通过指向根目录的软链绕过保护删除 `/app/media`，且删除软链只解链不穿透。
3. `proxy_media_image` 强制图片白名单 + 10 MB 分块上限 + `nosniff` + `CSP sandbox`；`redact_text_secrets` 正确脱敏同一文本内多个同类头（含 `X-MediaBrowser-Token`、`X-Admin-Token`）；`validate_server_url` 剥离末尾 `.` 并阻止生产自 SSRF。
4. 配置 `SMP_ADMIN_TOKEN` 时，`GET /files/stream`、`/media/.../image`、`/extensions/fframes/{clips,assets}/*` 不再裸奔；前端遇 401 弹出解锁框调用 `POST /api/v1/auth/login` 获取 `HttpOnly; SameSite=Strict` Cookie 后可完整浏览与播放（未配置 `SMP_ADMIN_TOKEN` 时保持零配置局域网免登录体验）。

### `M1` — 纵深安全、进程可靠性与单一配置源
1. `SMP_INTERNAL_TOKEN` 在 `smp-server` 与 `smp-transcoder` 的 `main.rs` 单点强校验（含拦截 `replace-with-strong-random-token`），`config/default.toml` 移除，`.env.example` 与 `docker-compose.yml` 补全并透传全部运行时环境变量。
2. `Storage::connect` 通过 1 行 AES-256-GCM 试解密校验主密钥一致性（空库不误锁）；`config/secret.key`（含 0 字节报错与 `#[cfg(unix)]`）与 Samba `TempAuthFile` 均为原子 `0o600`。
3. `axum::serve` 启用 `into_make_service_with_connect_info::<SocketAddr>()`，限流返回 `429` + `Retry-After`，`SMP_TRUST_PROXY=true` 取 XFF 最右合法 IP，**不限流 `POST /playback/sessions`**。
4. `SafeDnsResolver`（云元数据 fail-all、双栈过滤 `fe80::`）接入 `build_safe_http_client`，Samba 预解析并传 `-I <ip>`。
5. Plex PIN 托管绑定 `(pin_id, client_id)`，`POST /servers/test` 支持非破坏性 peek，`POST /servers` 认证落库后 consume，前后端与 OpenAPI 同步。
6. 所有 `tokio::process::Command` 均设 `.kill_on_drop(true)` 与超时；Studio(1)/字幕(2) 加 `Semaphore`；Studio 服务端超时预算 `<= 280s`；`_uploads/` 具 Drop Guard；VTT 原子 rename；`cleanup_expired_jobs` 等待 `done_rx`；会话淘汰同步取消转码并清理 `burn-*.vtt` + `subtitles/` TTL。

### `M2` — 转码可观测性、状态码透传与模型收敛
1. `TranscoderClient` 忠实透传 `400/403/404/409` 至对应 `AppError`，不再吞成 `502`。
2. 移除未使用的 `DecisionReason::HdrRequiresToneMappingOrTranscode` 与 `TranscodeStatus::Queued`（修正 `storage/src/lib.rs:222` 兜底为 `"preparing"`）。
3. `0004_transcode_decode_mode.sql` 成功迁移，`TranscodeJob` 与 `PlaybackSession` 暴露 `decode_mode` 与 `fallback_used`，前端诊断面板与设置页实时展示，`docs/api/openapi.yaml` 同步更新。

### `M3` — 前端工程化、fMP4 MSE 探测与测试基线
1. `capabilities.ts` 使用显式 fMP4 `mseMime` 校验 `hevc`/`av1`/`vp9`（不误伤原生 WebM DirectPlay）并提供 `resetCapabilitiesCache()`。
2. `api.ts` 与 `App.tsx` 使用单一 `AbortController` 取消旧请求；`ErrorBoundary` 包裹关键视图并支持 `zh`/`en`/`ja` 三语。
3. `Vitest` + `happy-dom` 落地且 `CI=true npm test`、`npm run lint`（含 `noUnusedLocals/Parameters`）、`npm run build` 全绿。

### `M4` — CI 门禁、Docker 运行时统一与集成测试
1. `docker/app.Dockerfile` Stage 1 切换为 `node:22-bookworm-slim` + `npm ci`，与 `.github/workflows/ci.yml` 100% 共享 `package-lock.json`；新增 `rust-toolchain.toml`。
2. `crates/server/tests/integration_playback.rs` 覆盖 Mock Transcoder 全链路（Remux、Transcode + 两级回退与 `decode_mode`、`409 Conflict`、取消归属 `400/403/200`、CORS、SSRF、Cookie 鉴权与真实 `TcpListener` 限流）。
3. 全仓本地模拟 CI 全部命令一次全绿，准备进入 Phase 9 QA。

---

## 明确排除出 Phase 8 的隔离可选项（`TASK-OPT-*`）

以下事项在 Phase 5 决议中明确标记为 `Deferred` 或顺延至 Phase 13，**严禁在 `M0`–`M4` 期间顺带改动**：
- `TASK-OPT-001`（`GFR-016` Deferred）：`fetch_job_file` 流式转发、`last_accessed` `AtomicI64`、`FileManager` `tokio::fs`/`spawn_blocking`。
- `TASK-OPT-002`：拆分 `VideoPlayer.tsx`（2,197 行）与 `App.tsx`（1,613 行）。
- `TASK-OPT-003`：基于硬件/OpenCL 的 HDR→SDR 服务端色调映射（需独立 ADR 与实机压测）。
