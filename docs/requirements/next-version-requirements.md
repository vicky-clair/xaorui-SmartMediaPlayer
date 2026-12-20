# SmartMediaPlayer — 下一版本迭代需求清单（EGM Phase 13）

- **治理阶段**：Phase 13 — Next-Version Iteration Planning
- **规划日期**：2026-12-20
- **规划输入**：[code-quality-report.md](../audits/code-quality-report.md)（`CQR-001`–`CQR-033`）、[architecture-drift-report.md](../audits/architecture-drift-report.md)、[known-issues.md](../qa/known-issues.md)（`KI-001`–`KI-007`）、[task-breakdown.md](../development/task-breakdown.md)（隔离可选任务 `TASK-OPT-001`–`003`）及 `192.168.9.165` 实机部署冷构建实测反馈
- **分类红线**：严格区分为 **(1) 缺陷修复与安全闭环（Bug Fixes）**、**(2) 工程与体验增强（Enhancements）**、**(3) 需立项新 ADR 的架构演进提案（RFC Architecture Change Proposals）**。

---

## 1. 缺陷修复与安全闭环（Bug Fixes — 面向 `v0.2.0` 转 `GO` 发布）

> 本组全部需求旨在清零 Phase 10 检出的 `1 Critical + 10 High` 及核心 `Medium` 缺陷，使发布检查表从 **`NO-GO` 转为正式 `GO`**。

| 需求 ID | 优先级 | 关联来源 | 需求描述与验收标准 |
| :--- | :---: | :--- | :--- |
| `NVR-BUG-001` | **P0 (`Critical`)** | `CQR-001` | **根治 Samba `smbclient -c` 命令注入与通配符删除**：在 `sanitize_smb_rel_path`、`update_media_item`、`validate_smb_url` 强拒 `;`、`\r`、`\n`、`\0`、`"`，并在 `delete_media_item` 强拒 `*`/`?`；补全单元测试。 |
| `NVR-BUG-002` | **P0 (`High`)** | `CQR-002`、`CQR-003`、`CQR-004`、`CQR-012`、`CQR-013` | **安全纵深补洞套装**：(a) `proxy_hls_file` 与 `fetch_job_file` 校验单段白名单防转码路径穿越；(b) `optional_admin_auth` 与 `/auth/status` 对失败头令牌施加按 IP 限流；(c) 将 `allow_loopback` 与内部主机黑名单透传至 `SafeDnsResolver`、重定向策略与 Samba 校验；(d) Emby/Jellyfin/Plex 校验 `external_item_id`/`library_id`/`parent_id` 防上游路径穿越；(e) `proxy_http_upstream_stream` 增 `nosniff`、CSP 并拒接 HTML/SVG。 |
| `NVR-BUG-003` | **P0 (`High`)** | `CQR-005`、`CQR-006`、`CQR-007`、`CQR-008` | **前端实机可用性热修套装**：(a) `capabilities.ts` `max_width`/`max_height` 包 `Math.round()` 消除分数缩放 `422`；(b) `ServersPanel.tsx` 将 `X-Plex-Token` 改为 `required={!plexPin?.authorized}` 并删除 L426-464 错误框重复表单，更新 `i18n.ts` 文案；(c) `AdminUnlockModal` 与 `ErrorBoundary` 改用真实 `.smp-btn-primary`/`.smp-muted`/`.smp-input` 恢复浅色主题可见性。 |
| `NVR-BUG-004` | **P0 (`High`)** | `CQR-009`、`CQR-010`、`CQR-018` | **后端并发锁与子进程稳定性修复**：(a) `get_playback_session` 释放 `sessions.read().await` 后再跨网络调用 `get_job`；(b) `FframesExtension::render_temp_intro` 复用 `render_semaphore`；(c) `smp-hardware` `ffmpeg` 探测增 `.kill_on_drop(true)` + 10s 超时，`/hardware/refresh` 加限流/单飞锁；(d) `create_playback_session` 增断连 Drop Guard 回收并发槽与 `burn-*.vtt`。 |
| `NVR-BUG-005` | **P1 (`Medium`)** | `CQR-014`、`CQR-019`、`CQR-020` | **前端异步生命周期与健壮性修复**：(a) `App.tsx` 中断追加加载时重置 `loadingMore = false`；(b) `FileManagerPanel`/`MediaDetailModal` 接入 `AbortController`；(c) `VideoPlayer` 移除 `restartSession` 对 `effectiveTime` 依赖消除 250ms 监听抖动、修复 `subLoading` 卡死与 Loop/`endBehavior` 失步；(d) `vtt.ts` 改 `.split(/\s+/)[0]` 支持 Tab 定位；(e) `ServersPanel`/`SettingsPanel` 补 `try/catch`、`stopPlayback` 补 `credentials: 'same-origin'` 与 `encodeURIComponent`。 |
| `NVR-BUG-006` | **P1 (`Medium`)** | `CQR-015`、`CQR-016`、`CQR-017`、`CQR-022` | **播放决策、字幕同步与服务韧性修复**：(a) `effective_max_height` 取 `client_caps` 与 `settings.max_transcode_height` 较小值；(b) 文本字幕硬烧录与前置 `-ss` 联用时保 PTS 同步；(c) `files_stream_entry`/`fframes_serve_clip` 复用 `parse_byte_range` 修复后缀 Range；(d) 两服务端接入 `SIGTERM`/`SIGINT` 优雅停机；(e) 统一脱敏上游 `reqwest::Error` 并补充 `cookie:`/`set-cookie:` 脱敏与播放日志能力摘要（`CQR-033`）。 |
| `NVR-BUG-007` | **P1 (`Medium`)** | `CQR-021`、`CQR-023`、`CQR-024`、`DRIFT-DD-01..08` | **构建配置、OpenAPI 与文档漂移收敛**：(a) Dockerfile 加 `--locked`、支持可选 `CARGO_REGISTRIES_CRATES_IO_REPLACE_WITH` / 镜像源加速（解决实机冷构建 `static.crates.io` 超时 1h+ 痛点）、`.dockerignore` 补 `media/`/`extensions-runtime/`/`.env.*`、`docker-compose.yml` 透传 `SMP_ALLOW_LOOPBACK_UPSTREAM`；(b) 补全 `openapi.yaml` Cookie 安全方案/参数/状态码、`GET /media` 截断 `limit <= 200`；(c) 同步 `THIRD-PARTY-LICENSES.md`、`README.md` 与 4 份目录 `README.md`。 |

---

## 2. 工程与体验增强（Enhancements — 面向 `v0.3.0`）

| 需求 ID | 优先级 | 关联来源 | 需求描述与验收标准 |
| :--- | :---: | :--- | :--- |
| `NVR-ENH-001` | **P2** | `GFR-016`、`TASK-OPT-001`、`KI-001` | **高并发 I/O 与锁优化**：`TranscoderClient::fetch_job_file` 改用 `bytes_stream()` 零拷贝流式转发、`TranscodeManager` 心跳 `last_accessed` 改 `AtomicI64` 免写锁、`FileManager` 文件系统遍历迁至 `tokio::task::spawn_blocking`。 |
| `NVR-ENH-002` | **P2** | `TASK-OPT-002`、`KI-002`、`CQR-031` | **前端组件拆分与测试护城河**：拆分 `VideoPlayer.tsx`（2,234 行）与 `App.tsx`（1,662 行）为自定义 Hooks 与子组件；接入 ESLint + `eslint-plugin-react-hooks`；为 `ServersPanel`、`AdminUnlockModal`、`ErrorBoundary`、`VideoPlayer` 补齐组件级自动化测试；支持 Shaka Player 动态懒加载优化 chunk 体量（`KI-004`）。 |
| `NVR-ENH-003` | **P2** | `TASK-OPT-003`、`KI-003`、`DRIFT-UV-02` | **兼容性矩阵与多语言收口**：补测 PGS 图形字幕、WebM (VP9+Opus)、AV1 真实样本并更新 `playback-matrix.md`；清理 `VideoPlayer`/`StudioPanel`/`api.ts` 硬编码文案与死键 `theaterQuickBar`、替换个人 IP 占位符 `192.168.9.165`（`CQR-029`）、清理 7 个 Rust manifest 与 `package.json` 未用直接依赖（`CQR-032`）。 |
| `NVR-ENH-004` | **P3** | `CQR-028` | **SQLite 历史裁剪与边界校验**：为 `transcode_jobs` 增加过期记录定时裁剪、`delete_server` 级联清理 `playback_history`、校验 `max_transcode_height > 0` 与外挂字幕大小上限。 |

---

## 3. 架构变更提案（RFC Architecture Change Proposals — 须先立项 ADR 再编码）

| RFC ID | 提议主题 | 触发原因 | 关键权衡与前置审批要求 |
| :--- | :--- | :--- | :--- |
| **`RFC-001`** | **网关/转码器 DTO 解耦与可选 GPU Compose 拆分**（建议 `ADR-0008`） | `CQR-011`（无 GPU 宿主机 `/dev/dri` 启动失败 + 硬编码 `iHD`）与 `CQR-024`（`smp-server` 为 4 个 DTO 依赖整个 `smp-transcoder` crate） | 将 4 个内部 HTTP DTO 上移至 `smp-core` 彻底解耦编译依赖；将 `/dev/dri` 与 `group_add` 移入 `docker-compose.vaapi.yml`（或 Compose profiles），`LIBVA_DRIVER_NAME` 默认留空由 `libva` 自动识别 Intel/AMD，需确认现有部署脚本兼容性。 |
| **`RFC-002`** | **可吊销服务端管理员会话与登出 UI**（建议 `ADR-0009`） | `CQR-025` / `CQR-026`（当前无状态 7 天 HMAC Cookie 在 `/auth/logout` 后无法服务端吊销，反代 HTTPS 下缺 `; Secure` 且 UI 无登出入口） | 在 SQLite 新增 `admin_sessions` 表支持单端/全端立即吊销，或在保持无状态前提下缩短 TTL + 密钥轮换；评估复杂度与家庭局域网收益比。 |
| **`RFC-003`** | **实测验证的硬件 HDR→SDR 色调映射管线**（建议 `ADR-0010`） | `ADR-0007 §2` 明确在无滤镜前暂不开放 `force_hdr_tonemap`，但非 HDR 旧显示器仍有部分用户诉求 | 须先在 Intel N5095A 实机基准测试 `tonemap_vaapi` / OpenCL 1080p 与 4K 帧率及功耗；仅当实测 ≥ 30fps 且降级路径清晰时，方成套引入滤镜链、开关与 `DecisionReason`。 |
