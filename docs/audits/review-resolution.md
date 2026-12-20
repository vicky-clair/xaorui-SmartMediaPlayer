# SmartMediaPlayer — EGM Phase 5 架构审查决议与基线收敛记录

- **治理阶段**：Phase 5 — Resolution & Baseline Convergence（仅更新治理与架构文档，**零源码/配置/锁文件修改**）
- **决议日期**：2026-12-15
- **输入来源**：[goldfish-architecture-review.md](./goldfish-architecture-review.md)（`GFR-001`–`GFR-019`，归并自 4 名隔离 Goldfish 审查者的 46 条原始发现）及用户在 Phase 4 审批门禁中批准的 8 组推荐方案
- **状态口径红线（EGM 规范）**：
  - `Resolved`：**仅**用于纯文档漂移且已在本阶段完成修改与核验的条目；
  - `Accepted`：设计方案已收敛锁定并写入 ADR，但**代码/迁移/Dockerfile/CI 尚未实施**（计划在 Phase 8 对应里程碑落地并验证）；
  - `Deferred`：经权衡确认不阻塞当前安全/正确性/门禁目标，明确顺延至 Phase 13 下一版本迭代；
  - `Rejected` / `Needs Investigation`：本轮为 `0` 条。

---

## 1. 决议统计总览

| 状态 | 数量 | 条目编号 |
| :--- | :---: | :--- |
| **`Verified`**（代码与回归测试已在 Phase 8 落地并实测通过） | **17** | `GFR-001`–`015`、`GFR-018`、`GFR-019`（`M0`–`M4` 全部闭环） |
| **`Resolved`**（纯文档漂移，Phase 5 已闭环） | **1** | `GFR-017` |
| **`Accepted`**（设计已锁定，待 Phase 8 实施） | **0** | — |
| **`Deferred`**（顺延至 Phase 13 下一版本） | **1** | `GFR-016` |
| **`Rejected`** | **0** | — |
| **`Needs Investigation`** | **0** | — |

---

## 2. 8 组用户批准的架构权衡决策（锁定基线）

| # | 审查项 | 已批准方案 | 锁定设计要点 |
| :-: | :--- | :---: | :--- |
| 1 | `GFR-001` | **方案 A** | 裁剪 `AppSettings.force_hdr_tonemap` 空开关并删除未使用的 `DecisionReason::HdrRequiresToneMappingOrTranscode`；明确 HDR 直通/fMP4 无损封装由客户端浏览器与 OS GPU 负责色调映射 |
| 2 | `GFR-005` | **方案 A** | `main.rs:67` 改用 `into_make_service_with_connect_info::<SocketAddr>()` 并补真实 `TcpListener` 测试；`SMP_TRUST_PROXY=true` 时取 `X-Forwarded-For` **最右**有效 IP（回退 `X-Real-IP`）；返回 `429` + `Retry-After`；满 1,024 桶先清理过期再淘汰最旧桶；**取消对 `POST /playback/sessions` 限流**以防误杀正常 HLS 拖动 |
| 3 | `GFR-007` | **方案 A** | 新增 `0004_transcode_decode_mode.sql` 为 `transcode_jobs` 增加 `decode_mode TEXT NOT NULL DEFAULT 'software'` 并清理历史 `'queued'`；`DecodeMode` 默认 `Software`；修复 `storage/src/lib.rs:222` 兜底为 `"preparing"`；在 `PlaybackSession` 暴露 `decode_mode` 与 `fallback_used` 并在 `VideoPlayer.tsx` 诊断面板打开时刷新；`ADR-0007` 补 `Amends: AGENTS.md §11` |
| 4 | `GFR-008` | **方案 A** | 保留 `SMP_INTERNAL_TOKEN` 启动 fail-closed，黑名单纳入 `replace-with-strong-random-token`（`.trim()` + 忽略大小写）；仅在两个 `main.rs` 校验并注入 `AppState`（移除 `state.rs:116-117` 重复读 env，保持 `cargo test` 稳定）；`docker-compose.yml` 透传 `SMP_ALLOW_DEV_TOKEN`/`SMP_TRUST_PROXY`/`SMP_SELF_URL` |
| 5 | `GFR-011` | **方案 A** | 导出 `pub fn is_blocked_metadata_ip`，`crates/adapters` 添加 `tokio` 依赖并实现 `SafeDnsResolver`（云元数据地址严格 fail-all，双栈/mDNS 过滤 `fe80::` 避免误杀局域网 NAS，仅过滤后为空才拒绝）；`crates/samba` 在拉起 `smbclient` 前做同规则 DNS 预解析并固定 `-I <ip>` |
| 6 | `GFR-012` | **方案 A** | `POST /servers/plex/pin` 与 `GET /servers/plex/pin/{pin_id}` 统一返回脱敏 `PlexPinStatusDto`（绝不下发 `auth_token`）；`pending_plex_pins` 强制绑定 `(pin_id, client_id)` 并限最大重试次数；`POST /servers/test` 支持非破坏性 peek `plex_pin_id`；`POST /servers` 仅在 `authenticate + upsert_server` 成功后 consume；纳入认证限流组 |
| 7 | `GFR-013` | **方案 A** | **放弃新建 `app_meta` 表与迁移**；改为在 `Storage::connect` 启动期对 `media_servers` 已有首条密文执行 AES-256-GCM 试解密（失败阻断启动并提示恢复密钥，0 行空库不误锁）；`config/secret.key`（加 `#[cfg(unix)]` + 0 字节文件显式报错）与 `crates/samba/src/lib.rs:75-83` `TempAuthFile::create` 同步改用原子 `OpenOptions::create_new(true).mode(0o600)` |
| 8 | `GFR-014` | **方案 A** | 将 `docker/app.Dockerfile` Stage 1 统一改为 `node:22-bookworm-slim` + `npm ci`，与 GitHub Actions CI 100% 共享 `apps/web/package-lock.json`；配置 `vitest.config.ts` (`environment: 'happy-dom'`)、显式 Vitest import 与 `tsconfig.json` `noUnusedLocals`/`noUnusedParameters` |

---

## 3. 全量 19 条审查项逐项决议表

| 编号 | 级别 | 决议状态 | 落地文档 / 规范更新 | 规划实施里程碑（Phase 8） | 验证方式 |
| :--- | :---: | :---: | :--- | :---: | :--- |
| `GFR-001` | Critical | **`Verified`** | 更新 `ADR-0007 §2`、`playback-pipeline.md`；代码已于 `M2` (`TASK-013`) 落地 | `M2`（已完成） | 移除 `DecisionReason::HdrRequiresToneMappingOrTranscode` 死枚举；`hdr10_hevc_prefers_passthrough_direct_play_or_remux` 实测通过 |
| `GFR-002` | Critical | **`Verified`** | 更新 `ADR-0005`/`0006`、`openapi.yaml`；代码已于 `M0` (`TASK-001`) 落地 | `M0`（已完成） | `routes.rs` 外挂字幕改走 `subtitles/src-<uuid>.*` 本地临时文件；`manager.rs` 强校验桥接路径/头并脱敏 stderr；`docker-compose.yml` 移除转码器 `smp-lan`；`transcoder_bridge_validator_blocks_upstream_urls_and_credentials` 通过 |
| `GFR-003` | Critical | **`Verified`** | 更新 `ADR-0005`/`0006`、`openapi.yaml`；代码已于 `M0` (`TASK-004`/`005`) 落地 | `M0`（已完成） | 新增 `/auth/{status,login,logout}` 与 `HttpOnly; SameSite=Strict` HMAC Cookie + 前端 `AdminUnlockModal`；撤除 `/files/stream`、`/media/.../image`、`/extensions/fframes/{clips,assets}/*` 免鉴权豁免；`cors_blocks_evil_origin_cancel_requires_session_and_optional_admin_auth_works` 通过 |
| `GFR-004` | Critical | **`Verified`** | 更新 `ADR-0006 §1`；代码已于 `M0` (`TASK-002`) 落地 | `M0`（已完成） | `file_manager.rs` `list_dir`/`search_dir` 禁止越界软链跟随，`delete_entry`/`rename`/`move_entry` 规范化父目录并强拒指向根目录的软链；`symlink_escape_and_root_wipe_protection` 实测（本机 `SYMLINK_SUPPORTED=true`）通过 |
| `GFR-005` | Critical | **`Verified`** | 更新 `ADR-0006 §2`；代码已于 `M1` (`TASK-008`) 落地 | `M1`（已完成） | `main.rs` 启用 `into_make_service_with_connect_info`；`RateLimiter` 按 IP 1,024 桶 LRU + `Retry-After`；`extract_client_ip` 取 XFF 最右；不限流 `POST /playback/sessions`；`per_ip_rate_limiter_xff_rightmost_and_tcp_connect_info_work` 通过 |
| `GFR-006` | Critical | **`Verified`** | 更新 `ADR-0007 §3`；代码已于 `M2` (`TASK-012`) 落地 | `M2`（已完成） | `transcoder_client.rs` 新增 `map_transcoder_http_error` 忠实透传 `400/403/404/409`；`maps_actionable_transcoder_statuses_faithfully` 通过 |
| `GFR-007` | Critical | **`Verified`** | 更新 `ADR-0007 §1,§3`、`hardware-acceleration.md`、`openapi.yaml`；代码已于 `M2` (`TASK-013`/`014`/`015`) 落地 | `M2`（已完成） | 新增 `0004_transcode_decode_mode.sql` 与 `DecodeMode`；移除 `TranscodeStatus::Queued` 并修 `storage/src/lib.rs` 为 `"preparing"`；`PlaybackSession` 暴露 `decode_mode`/`fallback_used` 并在 `VideoPlayer.tsx`/`SettingsPanel.tsx` 实时刷新展示；`migration_0004_persists_decode_mode_on_transcode_jobs` 与 `compute_decode_mode_covers_all_four_variants` 全通过 |
| `GFR-008` | Critical | **`Verified`** | 更新 `ADR-0006 §4,§7`；代码已于 `M1` (`TASK-006`) 落地 | `M1`（已完成） | `validate_internal_token` 拦截 `replace-with-strong-random-token` 等占位值；`main.rs` 单点注入 `AppState::with_config`；删除 `config/default.toml` 并补齐 `.env.example`/`docker-compose.yml`；`validate_internal_token_enforces_fail_closed_and_placeholders` 通过 |
| `GFR-009` | High | **`Verified`** | 更新 `ADR-0006 §6`；代码已于 `M1` (`TASK-011`) 落地 | `M1`（已完成） | 全量 `Command` 启用 `.kill_on_drop(true)` + 显式超时；Studio(1)/字幕(2) `Semaphore`；Studio 服务端预算 275s < 315s + `TempFileDropGuard` + 启动扫 `_uploads/`；VTT 原子 `rename`；`cleanup_expired_jobs` 等 `done_rx` + 24h 清理 `subtitles/`；会话淘汰异步取消转码与删 `burn-*.vtt` |
| `GFR-010` | High | **`Verified`** | 更新 `ADR-0006 §1`；代码已于 `M0` (`TASK-003`) 落地 | `M0`（已完成） | `proxy_media_image` 白名单 + 10 MB 限流 + `nosniff` + `CSP sandbox`；`redact_text_secrets` 游标递进多头/大小写不敏感脱敏；`validate_upstream_server_url` 阻断末尾点与生产自 SSRF；`image_proxy_blocks_svg_xss_and_sets_nosniff_on_valid_png`、`redact_text_secrets_masks_multiple_occurrences_and_jellyfin_admin_headers`、`validate_url_allows_lan_blocks_metadata` 全通过 |
| `GFR-011` | High | **`Verified`** | 更新 `ADR-0006 §3`；代码已于 `M1` (`TASK-009`) 落地 | `M1`（已完成） | 导出 `is_blocked_metadata_ip`/`is_cloud_metadata_or_unspecified_ip`/`is_ipv6_link_local`；`crates/adapters` 接入 `SafeDnsResolver`；`crates/samba` 预解析并传 `-I <ip>`；`filter_resolved_addrs_handles_dual_stack_and_blocks_metadata` 通过 |
| `GFR-012` | High | **`Verified`** | 更新 `ADR-0006 §5`、`openapi.yaml`；代码已于 `M1` (`TASK-010`) 落地 | `M1`（已完成） | `POST/GET /servers/plex/pin*` 统一脱敏 DTO；`pending_plex_pins` 绑定 `(pin_id, client_id)` + 5 次重试上限；`POST /servers/test` 非破坏性 peek；`POST /servers` 保存后 consume；前端 `ServersPanel`/`api.ts` 同步；`plex_pin_escrow_hides_token_enforces_client_id_and_peeks_on_test` 通过 |
| `GFR-013` | High | **`Verified`** | 更新 `ADR-0006 §4`；代码已于 `M1` (`TASK-007`) 落地 | `M1`（已完成） | `Storage::verify_vault_key()` 1 行 AES-256-GCM 验密；`secret.key`（含 0 字节拒启与 `#[cfg(unix)]`）与 Samba `TempAuthFile` 原子 `0o600`；`verify_vault_key_blocks_mismatch_and_allows_empty_db` 通过 |
| `GFR-014` | Medium | **`Verified`** | 更新 `ADR-0007 §4,§5`、`docker-deployment.md:8`；代码与配置已于 `M3`/`M4` (`TASK-018`/`019`/`020`) 全部落地 | `M3` / `M4`（已完成） | `docker/app.Dockerfile` Stage 1 切为 `node:22-bookworm-slim` + `npm ci`；新增 `rust-toolchain.toml`（`1.91.1`，与两份 Dockerfile 及 CI 一致）与 `.github/workflows/ci.yml`；本地全量 CI 等价检查（`cargo fmt --check`、`clippy -D warnings`、53 项 Rust 测试、Web `lint`/`CI=true test` 11 项/`build`）全绿（注：Linux Docker 实际镜像构建与 GitHub Actions 远端 Runner 待部署/推送阶段验证） |
| `GFR-015` | Medium | **`Verified`** | `hardware-acceleration.md:6` 已修正；代码已于 `M3` (`TASK-016`/`018`) 落地 | `M3`（已完成） | `capabilities.ts` 增加显式 fMP4 `mseMime` 映射、`supports_mse` 门控与 `resetCapabilitiesCache()`；`capabilities.test.ts` 通过 |
| `GFR-016` | Medium | **`Deferred`** | 登记至 `PROJECT-STATUS.md` 后续版本待办（Phase 13） | Phase 13 | 1–2 人家庭局域网 2 秒分片内存开销与锁竞争可控；延后改造 `fetch_job_file` 流式转发、`AtomicI64` 与 `FileManager` `spawn_blocking` 以聚焦高危安全与稳定性 |
| `GFR-017` | Medium | **`Resolved`** | 已在 Phase 5 直接修正 `docs/architecture/playback-pipeline.md:6,45` | —（已完成） | 核验 `playback-pipeline.md` 第 6 行与第 45 行已与 `crates/transcoder/src/manager.rs:687-692`（5s `watch`）和 `crates/playback/src/lib.rs` 完全一致 |
| `GFR-018` | Low | **`Verified`** | 更新 `ADR-0007 §4`；代码已于 `M3` (`TASK-017`/`018`) 落地 | `M3`（已完成） | `api.ts` 4 个查询方法透传 `signal?` + `isAbortError`；`App.tsx` 单一 `AbortController`；新建三语 `ErrorBoundary.tsx` 包裹关键视图；`api.test.ts` 与全量 `lint`/`test`/`build` 通过 |
| `GFR-019` | Low | **`Verified`** | `SITEMAP.md`、`.env.example`、`docker-compose.yml` 与 `openapi.yaml` 已全部闭环 | `M1`/`M2`（已完成） | `.env.example` 全量 `SMP_*` 变量已在 `M1` 补全；`openapi.yaml` 已在 `M2` 补齐 `TranscodeJob.{target,pid,decode_mode}`、`PlaybackSession.{decode_mode,fallback_used}` 并移除 `queued` |

---

## 4. Phase 5 里程碑预览（供 Phase 6 细化）

为保持 Phase 8 每个里程碑范围清晰、独立可测，决议已按风险优先级自然聚合成 5 个里程碑（将在 Phase 6 输出正式 `milestones.md`、`development-roadmap.md`、`task-breakdown.md`）：
- **`M0`（P0 基线安全止血）**：`GFR-002`、`GFR-003`、`GFR-004`、`GFR-010`（外挂字幕脱离 argv + 移除 transcoder `smp-lan`、`SMP_ADMIN_TOKEN` Cookie/解锁弹窗与越权豁免收紧、`FileManager` 软链逃逸/删根修复、`proxy_media_image` XSS/OOM 与 `redact_text_secrets` 多头修复）
- **`M1`（纵深安全、进程可靠性与配置收敛）**：`GFR-005`、`GFR-008`、`GFR-009`、`GFR-011`、`GFR-012`、`GFR-013`、`GFR-019`（`ConnectInfo` 限流、fail-closed 令牌 + 删除 `config/default.toml` + `.env.example` 补齐、子进程 `kill_on_drop`/超时/信号量、双栈安全 `SafeDnsResolver` + Samba 预解析、安全 Plex PIN 托管、1 行 GCM 验密 + 原子 `0o600`）
- **`M2`（转码可观测性、状态码透传与模型收敛）**：`GFR-001`、`GFR-006`、`GFR-007`（裁剪 `HdrRequiresToneMappingOrTranscode`、`TranscoderClient` 状态码透传、`0004_transcode_decode_mode.sql` + `DecodeMode` + `PlaybackSession` HUD 同步 + 移除 `Queued` + OpenAPI 同步）
- **`M3`（前端工程化与测试基线）**：`GFR-014`（Vitest/`tsconfig`）、`GFR-015`（`capabilities.ts` fMP4 MSE 探测）、`GFR-018`（单 `AbortController` + `ErrorBoundary`）
- **`M4`（CI 门禁、Docker 运行时统一与集成测试）**：`GFR-014`（`docker/app.Dockerfile` 统一 Node 22 + `npm ci` + `.github/workflows/ci.yml` + `rust-toolchain.toml`）+ Mock Transcoder 后端集成测试补齐
