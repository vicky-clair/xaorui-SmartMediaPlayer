# SmartMediaPlayer — 独立代码质量审查报告（EGM Phase 10）

- **治理阶段**：Phase 10 — Independent Code Quality Review（Goldfish 协议，**零业务源码修改**）
- **审查日期**：2026-12-20
- **代码基线**：`main@a572e7d` + Phase 8 全量里程碑 `M0`–`M4`（`TASK-001`–`020`）
- **独立审查编组（3 名新鲜上下文、严格只读子代理）**：
  1. `Backend Security & Correctness Auditor`（`egm-codebase-details`）：全量 12 个 Rust Crate（26 `.rs` + 4 SQLx 迁移）及 `extensions/fframes-studio/`（2 `.rs`）
  2. `Frontend & API Contract Auditor`（`egm-design`）：全量 `apps/web/`（20 `.ts`/`.tsx` + `index.css` + 4 测试文件）与 `docs/api/openapi.yaml` 逐项契约核对
  3. `Supply Chain & Simplicity Auditor`（`egm-zoom-out`）：Docker/Compose/CI 工具链对齐、依赖与开源许可合规、架构极简度与可运维性

---

## 1. 执行摘要与严重度分布

经去重合并 3 名独立审查者的源码级发现，共识别 **33 项规范代码质量发现（`CQR-001`–`CQR-033`）**：

| 严重度 | 数量 | 条目编号 | 判定结论 |
| :--- | :---: | :--- | :--- |
| **`Critical`** | **1** | `CQR-001` | **阻断发布**：Samba `smbclient -c` 仍允许 `;` 与通配符进入命令参数，存在 OS 命令注入与通配符误删风险 |
| **`High`** | **10** | `CQR-002`–`CQR-011` | **强烈建议发布前修复**：含 `proxy_hls_file` 内部转码路径穿越、`SMP_ADMIN_TOKEN` 无限爆破预言机、重定向/DNS 生产回环 SSRF、Windows 分数缩放 `422` 播放失败、Plex PIN 表单 `required` 阻断保存、WebDAV/Samba 错误框渲染重复表单、浅色主题解锁/恢复按钮隐形、`RwLockReadGuard` 跨 60s 网络 `.await`、并发信号量与探测超时缺口、无 GPU 宿主机 `/dev/dri` 硬挂载失败 |
| **`Medium`** | **13** | `CQR-012`–`CQR-024` | 建议按优先级在修复轮或下一版本处理 |
| **`Low`** | **9** | `CQR-025`–`CQR-033` | 工程优化、死代码与文档/体验微调 |

> **正向核验结论**：5 大媒体源适配器（`emby`/`jellyfin`/`plex`/`webdav`/`samba`）完全隔离、前端零厂商 API 泄漏；`fframes` 与核心播放完全解耦；`SecretVault` AES-256-GCM + 启动 1 行验密 + `0o600` 原子建档落地正确；`FileManager` 软链逃逸与根目录删除防护通过实测；`TranscoderClient` 状态码透传与 `rust-toolchain.toml` (`1.91.1`) 对齐；`apps/web/src/**` 中 `any`/`@ts-ignore`/`@ts-expect-error` 为 `0`；`npm audit` 漏洞为 `0`。

---

## 2. 15 维度代码质量评估矩阵

| # | 审查维度 | 评级 | 核心证据与主要发现 |
| :-: | :--- | :---: | :--- |
| 1 | **正确性与边界条件** | 需修复 | `capabilities.ts:134-135` 浮点分辨率致 `422`（`CQR-005`）、`ServersPanel.tsx:400,426-464` 双重 UI 缺陷（`CQR-006`/`007`）、`max_transcode_height` 被默认 `client_caps` 覆盖（`CQR-015`）、烧录字幕 `-ss` 偏移错位（`CQR-016`）、`vtt.ts:12` Tab 切分缺陷（`CQR-019`） |
| 2 | **安全与访问控制** | **阻断** | `CQR-001`（Samba `-c` 注入 `Critical`）、`CQR-002`（`proxy_hls_file` 路径穿越）、`CQR-003`（`SMP_ADMIN_TOKEN` 头爆破）、`CQR-004`（重定向/DNS/Samba 生产回环 SSRF）、`CQR-012`（上游 ID 路径穿越）、`CQR-013`（直连流缺 `nosniff`/CSP） |
| 3 | **并发与锁安全** | 需修复 | `routes.rs:1767-1778` 在 `sessions.read().await` 持锁期间跨 60s 网络调用 `transcoder.get_job`（`CQR-009`）；`render_temp_intro` 绕过 `render_semaphore`（`CQR-010`）；客户端断连会话创建可能残留并发槽（`CQR-018`） |
| 4 | **子进程与资源生命周期** | 需修复 | `smp-hardware` `ffmpeg` 探测缺少超时与 `.kill_on_drop(true)`（`CQR-010`）；两服务均缺少 `SIGTERM`/`SIGINT` 优雅停机致 `docker stop` 不触发 `Drop`（`CQR-022`） |
| 5 | **错误处理与状态码保真** | 良好 | `TranscoderClient` 已忠实映射 `400/403/404/409`；残余 `files_stream_entry`/`fframes_serve_clip` 重复手写 Range 解析错把 `bytes=-N` 当 `0-N`（`CQR-017`）与 `ServersPanel`/`SettingsPanel` 未捕获 Promise 异常（`CQR-020`） |
| 6 | **存储、迁移与数据一致性** | 良好 | `0001`–`0004` 迁移与 `verify_vault_key` 结构正确；小缺陷：`transcode_jobs` 只写不删无裁剪、`delete_server` 遗留孤儿 `playback_history`、Windows 路径建议用 `SqliteConnectOptions::filename`（`CQR-028`） |
| 7 | **API 契约与 OpenAPI 对齐** | 需完善 | 45/45 路由 100% 匹配，无幽灵路由；但 `openapi.yaml` 缺 Cookie 鉴权方案、`subtitles`/`audio_tracks` 字段、部分路径/查询参数与 `409`/`429`/`503` 状态码，且 `GET /media` 未强制 `limit <= 200`（`CQR-021`） |
| 8 | **前端可靠性与体验韧性** | 需修复 | `AdminUnlockModal`/`ErrorBoundary` 引用未定义 `.smp-accent-bg` 致浅色主题按钮隐形（`CQR-008`）；`App.tsx:266` 中断加载更多会永久锁死 `loadingMore`（`CQR-014`）；`FileManagerPanel`/`MediaDetailModal` 未传 `AbortSignal`、`VideoPlayer.tsx` 监听抖动与 Loop/HUD/字幕加载状态边界问题（`CQR-014`） |
| 9 | **浏览器兼容与媒体管线** | 需修复 | `capabilities.ts` fMP4 MSE 门控逻辑已验证，但分数缩放浮点 `max_width`/`max_height` 触发 `422`（`CQR-005`）；`VideoPlayer.tsx` `effectiveTime` 依赖致每 250ms 重绑 `keydown`（`CQR-014`） |
| 10 | **架构边界与模块隔离** | 优良 | 5 适配器严格隔离、零厂商泄漏、`fframes` 隔离良好；仅 `smp-server` 为 4 个 DTO 直接依赖整个 `smp-transcoder` crate（`CQR-024`） |
| 11 | **可维护性、复杂度与类型安全** | 中等 | `tsconfig` 全严格且 0 `any`；但前端无 ESLint、`VideoPlayer.tsx`（2,234 行）与 `App.tsx`（1,662 行）仍单体庞大（已登记 `KI-002`），存在少量重复代码与未用导出（`CQR-029`/`030`/`031`） |
| 12 | **构建、CI 与容器供应链** | 需修复 | `docker-compose.yml` 无条件挂载 `/dev/dri` 且硬编码 `LIBVA_DRIVER_NAME=iHD`（`CQR-011`）；Dockerfile Rust 缺 `--locked` 且硬编码 `rsproxy.cn`、`SMP_ALLOW_LOOPBACK_UPSTREAM` 未透传、`.dockerignore` 漏 `media/` 与 `.env.*`（`CQR-023`） |
| 13 | **依赖与开源许可合规** | 需完善 | `npm audit` 0 漏洞；但 `docs/THIRD-PARTY-LICENSES.md` 仍标 `1.90.0+` 与 `oven/bun` 且漏 `libx264-164`（GPLv2+），7 个 Rust manifest 与 `package.json` 含少量未用直接依赖（`CQR-024`/`032`） |
| 14 | **可观测性与日志卫生** | 需修复 | `routes.rs:1244,2125` 与多适配器将原始 `reqwest::Error`（含上游内网 URL）透出/未脱敏记录（`CQR-022`）；`redact_text_secrets` 漏 `cookie:`/`set-cookie:`，播放创建日志漏能力摘要与失败日志（`CQR-033`） |
| 15 | **测试覆盖与验证纪律** | 中等 | 后端 53 项 + 前端 11 项全绿；但精确盘点显示后端 12 个 `.rs` 文件零测试、前端 15/19 运行时文件（含全部 12 个 React 组件）零测试，导致 `ServersPanel`/`AdminUnlockModal` 的 UI 缺陷未被单测拦截（见第 4 节） |

---

## 3. 全量规范发现明细（`CQR-001`–`CQR-033`）

### 3.1 `Critical`（1 项 — 发布阻断）

- **`CQR-001` [Critical] `SambaAdapter` `smbclient -c` OS 命令注入与通配符删除**
  - **位置**：`crates/samba/src/lib.rs:219-221,311-312,842-860,869-885,895-918`、`crates/core/src/security.rs:270-335`
  - **事实**：Debian `smbclient -c` 即使在双引号内部也按 `;` 拆分命令，且内置 `! <cmd>` 调用 `/bin/sh -c` 执行本地命令。当前 `sanitize_smb_rel_path`、`update_media_item` 与 `validate_smb_url` 未拒绝 `;`（及 `*`/`?`），`delete_media_item` 直接将 URL 解码后的 `external_item_id` 拼入 `del "{full_sub}"` / `deltree "{full_sub}"`（如 `b64("x;!id")` 可任意执行命令，`b64("*")` 触发通配符删除），`update_media_item` 与 `open_file_stream` 存在同类风险。
  - **最小修复**：在 `sanitize_smb_rel_path`、`update_media_item`、`validate_smb_url` 中显式拒绝 `;`、`\r`、`\n`、`\0`、`"`，并在 `delete_media_item` 拒绝 `*`/`?`；补单元测试覆盖。

### 3.2 `High`（10 项 — 强烈建议发布前修复）

| 编号 | 模块与精确位置 | 缺陷与影响 | 最小修复建议 |
| :--- | :--- | :--- | :--- |
| **`CQR-002`** | `crates/server/src/routes.rs:181-185,2248-2267`、`transcoder_client.rs:219-231` | `proxy_hls_file` 免管理员鉴权，且未校验 `{filename}` 即拼入 `/internal/jobs/{job_id}/files/{filename}` 并附带 `X-Internal-Token`；请求 `..%2F..%2F..%2Fjobs` 或跨作业路径可绕过鉴权读取转码器内部接口或他人分片 | 在 `proxy_hls_file` 与 `fetch_job_file` 均强制校验单段白名单（非空、无 `..`/`/`/`\`、仅 `[A-Za-z0-9._-]`） |
| **`CQR-003`** | `crates/server/src/routes.rs:172-214,221-232,275-282` | `optional_admin_auth` 与 `GET /api/v1/auth/status` 直接校验 `X-Admin-Token`/`Bearer` 且无限流，构成 `SMP_ADMIN_TOKEN` 无限爆破预言机 | 对携带无效头令牌的请求触发按 IP `auth_rate_limiter`，且 `/auth/status` 仅校验 Cookie 或对失败头鉴权计入限流 |
| **`CQR-004`** | `crates/adapters/src/lib.rs:479-545`、`crates/core/src/security.rs:294-309`、`crates/server/src/routes.rs:424-447` | 重定向策略调用 `validate_server_url` 未阻断生产回环/内部主机；`SafeDnsResolver` 在 `allow_loopback_upstream=false` 时未拦截 DNS 解析出的 `127.0.0.0/8`/`::1`；Samba 校验漏回环/动态内部主机与末尾点清理 | 将 `allow_loopback` 与内部主机黑名单传入 `SafeDnsResolver` 与重定向策略；`validate_smb_url` 去末尾点并在 `validate_endpoint_for_type` 统一执行生产回环校验 |
| **`CQR-005`** | `apps/web/src/lib/capabilities.ts:134-135` vs `crates/core/src/models.rs:281-282` | `max_width`/`max_height` 乘以 `devicePixelRatio` 未取整，Windows 11 浏览器 110%/133% 缩放时发出浮点数（如 `1188.0000000000002`），被 Rust `Option<u32>` 拒绝报 **`HTTP 422`** 致无法起播 | 两处包一层 `Math.round(...)`，补 `devicePixelRatio = 1.1` 单测 |
| **`CQR-006`** | `apps/web/src/components/ServersPanel.tsx:397-409` | `M1` 将 Plex PIN 令牌托管至后端后 `plexToken` 保持空字符串，但 `<input>` 仍保留 `required` 属性，导致所有 Plex PIN 授权用户在点击“保存服务器”时被 HTML5 校验拦截 | 改为 `required={!plexPin?.authorized}`，并同步更新 `i18n.ts` 过时提示文案 |
| **`CQR-007`** | `apps/web/src/components/ServersPanel.tsx:416-468` | 错误提示条 `{statusMsg && ...}` 失败分支中存在复制粘贴错误（L426-464），WebDAV/Samba 失败时在红框内渲染出第二套用户名/密码/域名输入框而非 `<AlertCircle />` | 删除 L426-464 重复表单分支 |
| **`CQR-008`** | `apps/web/src/components/AdminUnlockModal.tsx:88,95,100`、`ErrorBoundary.tsx:81` vs `index.css:134-198` | 使用了 `index.css` 中不存在的 `.smp-accent-bg`/`.smp-text-muted`/`.smp-border`，导致解锁按钮和崩溃恢复按钮在 `frost`/`warm` 浅色主题下白底白字完全隐形 | 替换为真实定义的 `.smp-btn-primary`、`.smp-muted`、`.smp-input` |
| **`CQR-009`** | `crates/server/src/routes.rs:1767-1778` | `get_playback_session` 在持有 `state.sessions.read().await` 读锁期间跨 60s 网络调用 `state.transcoder.get_job`，因 Tokio `RwLock` 写优先，转码器慢响应会全局卡死所有会话写入 | 窄作用域 clone `active.session` 后立即释放读锁，再调用 `get_job` |
| **`CQR-010`** | `crates/server/src/fframes_ext.rs:206-214,367-420`、`crates/hardware/src/lib.rs:298-315`、`routes.rs:2550-2561` | `render_temp_intro` 未获取 `render_semaphore` 绕过单并发保护；`smp-hardware` 的 `ffmpeg` 探测无超时且无 `.kill_on_drop(true)`（驱动卡死会阻塞启动与健康检查）；`/hardware/refresh` 无限流 | `render_temp_intro` 复用 `render_semaphore`；`smp-hardware` 统一加 `kill_on_drop(true)` + 10s 超时；`/hardware/refresh` 加限流或单飞锁 |
| **`CQR-011`** | `docker-compose.yml:62,67-68`、`docker/transcoder.Dockerfile:32,48`、`.env.example:31` | 无条件挂载 `/dev/dri:/dev/dri` 导致无 GPU Linux 宿主机 `docker compose up` 直接失败（违背 `AGENTS.md §10,§14`）；硬编码 `LIBVA_DRIVER_NAME=iHD` 破坏 AMD `mesa-va-drivers` 自动探测 | 将 `/dev/dri` 与 `group_add` 移至可选 `docker-compose.vaapi.yml`（或明确注释默认关闭），默认留空 `LIBVA_DRIVER_NAME` 由 `libva` 自动识别 |

### 3.3 `Medium`（13 项）

- **`CQR-012`**：`crates/{emby,jellyfin,plex}/src/lib.rs` 未校验 `external_item_id`/`library_id`/`parent_id`（允许 `..`/`/`/`?`/`#` 造成上游已鉴权路径穿越）。
- **`CQR-013`**：`routes.rs:2212-2235` `proxy_http_upstream_stream` 透传上游 `Content-Type` 缺少 `X-Content-Type-Options: nosniff` 与 HTML/SVG 拒接（同源 XSS 风险）。
- **`CQR-014`**：前端异步生命周期缺陷簇：`App.tsx:260-269,339-349` 中断追加加载后永久锁死 `loadingMore = true`；`FileManagerPanel.tsx:136-199` 与 `MediaDetailModal.tsx:38-62` 未传 `AbortSignal` 存在慢请求乱序覆盖；`VideoPlayer.tsx` 中 `restartSession` 依赖 `effectiveTime` 致 `keydown` 每 250ms 重绑、HUD 单次拉取错过延迟回退、`subLoading` 取消时卡死、Loop 与 `endBehavior='replay'` 失步。
- **`CQR-015`**：`crates/playback/src/lib.rs:187-190` `effective_max_height` 优先取非空 `client_caps.max_height`，导致 `settings.max_transcode_height` 永远不生效。
- **`CQR-016`**：`crates/transcoder/src/ffmpeg_args.rs:146-153,233-240` 文本字幕硬烧录与前置 `-ss` 联用时重置帧 PTS 为 0，导致跳转/续播时烧录字幕从 `00:00:00` 错位显示。
- **`CQR-017`**：`routes.rs:1374-1398,3013-3043` `files_stream_entry` 与 `fframes_serve_clip` 重复手写 Range 解析，错将后缀范围 `bytes=-500` 当 `0-500` 返回且非法 Range 不返回 `416`（应复用已测 `parse_byte_range`）。
- **`CQR-018`**：`routes.rs:1563-1688` 创建播放会话等待 `start_job` 期间若客户端断连，Axum 丢弃 Future 致已启动的转码并发槽与 `burn-*.vtt` 临时文件泄漏。
- **`CQR-019`**：`apps/web/src/lib/vtt.ts:12` 仅按空格切分时间戳未按 `/\s+/` 切分，含 Tab 定位属性的 WebVTT 字幕 `end` 变 `0` 静默消失。
- **`CQR-020`**：`ServersPanel.tsx:154` 与 `SettingsPanel.tsx:55,69,79` 四个异步操作无 `try/catch`（未捕获 Promise 拒绝且零错误提示）；`api.ts:276-282` `stopPlayback` 未传 `credentials: 'same-origin'` 且未编码 `sessionId`。
- **`CQR-021`**：`docs/api/openapi.yaml` 缺 Cookie 安全方案、`PlaybackSession.{subtitles,audio_tracks}`、`PlaybackDecision.selected_*_stream_index`、部分路径/查询参数及 `409`/`429`/`503` 响应；`GET /media` 未按文档截断 `limit <= 200`；`apps/web/src/types.ts` `TranscodeJob.status` 被 `| string` 弱化。
- **`CQR-022`**：两服务端 `main.rs` 均缺 `SIGTERM`/`SIGINT` 优雅停机（`docker stop` 不触发 `kill_on_drop`）；`routes.rs:1244,2125` 与多适配器透出或未脱敏记录含内网 URL 的原始 `reqwest::Error`。
- **`CQR-023`**：Dockerfile Rust 构建缺 `--locked`、用 `Cargo.lock*` 通配且硬编码第三方 `rsproxy.cn` 引导脚本；`SMP_ALLOW_LOOPBACK_UPSTREAM` 未经 `docker-compose.yml`/`.env.example` 透传；`.dockerignore` 漏 `media/`、`extensions-runtime/`、`.env.*`。
- **`CQR-024`**：`docs/THIRD-PARTY-LICENSES.md` 仍标 `1.90.0+` 与 `oven/bun` 且漏记 `libx264-164`（GPLv2+）等运行时包；`smp-server` 为 4 个 DTO 直接依赖整个 `smp-transcoder` crate。

### 3.4 `Low`（9 项）

- **`CQR-025`**：多 `Cookie` HTTP/2 头仅读首条；反代 HTTPS 下缺 `; Secure` 标记；登出未服务端吊销无状态 Cookie。
- **`CQR-026`**：`ErrorBoundary` 缺 `componentDidCatch` 且包裹 `<VideoPlayer>` 时非浮层定位；`AdminUnlockModal` 解锁后未刷新子标签页且 UI 无登出入口；`App.tsx:788` `handleStartPlay` 缺重入保护。
- **`CQR-027`**：`VideoPlayer.tsx` `loadedmetadata` 监听与 `hideTimerRef`/`osdTimerRef` 清理边界、`t.player` 重载依赖；`capabilities.ts` 8-bit HEVC 探测与 10-bit 决策细微差异。
- **`CQR-028`**：外挂字幕读取无字节上限与取消清理守卫；multipart 错吞异常；SMB Range 未核 `copied == start`；播放代理未刷 `last_accessed`；`max_height = 0` 未校验；`fframes_ext` `--title` 连字符参数混淆；SQLite `transcode_jobs` 只写不裁与 `delete_server` 孤儿历史。
- **`CQR-029`**：多处硬编码未走 `i18n.ts`（`VideoPlayer`、`StudioPanel`、`api.ts`）、死键 `theaterQuickBar`、未用导出（`api.health`/`getAuthStatus`/`logoutAdmin`/`listHistory`、`transcode_status_is_terminal`）、`ServersPanel` 占位符含个人局域网 IP `192.168.9.165`。
- **`CQR-030`**：重复实现：`transcoder/src/api.rs:49-59` 重复 `constant_time_eq`、`routes.rs` 字幕提取重复逻辑、`AppState::new` 测试默认 dev-token 构造器可被误用。
- **`CQR-031`**：前端缺 ESLint / `react-hooks` 静态检查，且 `VideoPlayer.tsx`/`App.tsx` 单体偏大（已登记 `KI-002`）。
- **`CQR-032`**：Docker UID `10001` vs `1000` 与 `/app/web` 属主；`app.Dockerfile` 无 FFmpeg 却安装 `libx264-164`；CI 重复硬编码 `toolchain: 1.91.1` 且缺 `--locked`；`.gitignore:13` 遗留 `!/config/default.toml`；7 个 Rust manifest 与 `package.json`（`clsx`/`tailwind-merge`）含未用直接依赖。
- **`CQR-033`**：`create_playback_session` 日志缺少客户端能力摘要与失败分支日志（`AGENTS.md §18`）；`redact_text_secrets` 漏脱敏 `cookie:`/`set-cookie:`。

---

## 4. 精确文件 / 符号级测试覆盖盘点（零虚构百分比）

### 4.1 Rust 后端（28 个 `.rs` 文件 / 19,855 行 / 53 个测试函数）

- **已覆盖文件（16 / 28）**：
  - `crates/core/src/security.rs`（7 测：`vault_roundtrip`、`validate_url_allows_lan_blocks_metadata`、`redact_text_secrets_masks_multiple_occurrences_and_jellyfin_admin_headers`、`hmac_sha256_matches_rfc4231_vector_1`、`validate_internal_token_enforces_fail_closed_and_placeholders`、`validate_smb_url_allows_lan_and_blocks_unsafe`、`redact_url_hides_tokens`）
  - `crates/adapters/src/lib.rs`（3 测：`multi_keyword_search_matches_title_and_path`、`filename_codec_inference_handles_legacy_and_anime_mkv`、`filter_resolved_addrs_handles_dual_stack_and_blocks_metadata`）
  - `crates/emby/src/lib.rs`（1 测：`emby_adapter_mock_server_flow`）
  - `crates/jellyfin/src/lib.rs`（1 测：`jellyfin_adapter_mock_server_crud_and_folders`）
  - `crates/plex/src/lib.rs`（1 测：`plex_adapter_mock_server_flow`）
  - `crates/webdav/src/lib.rs`（1 测：`webdav_adapter_mock_propfind_sort_and_subtitles`）
  - `crates/samba/src/lib.rs`（3 测：`parse_smb_ls_handles_spaces_cjk_folders_and_dates`、`parse_smb_ls_handles_zero_size_folder_with_d_and_zero_in_timestamp`、`encode_decode_smb_id_blocks_traversal`）
  - `crates/playback/src/lib.rs`（10 测：直通/Remux/Transcode/PGS/高 Profile/HEVC Main 10/Opus+FLAC/老旧容器/HDR10 直通）
  - `crates/hardware/src/lib.rs`（2 测：`pick_recommended_prefers_verified_hw_over_software`、`pick_recommended_skips_unverified_hw`）
  - `crates/storage/src/lib.rs`（3 测：`storage_migrations_and_encrypted_server_crud`、`verify_vault_key_blocks_mismatch_and_allows_empty_db`、`migration_0004_persists_decode_mode_on_transcode_jobs`）
  - `crates/transcoder/src/ffmpeg_args.rs`（4 测：H.264/HEVC Remux、VAAPI、libass+overlay 烧录）
  - `crates/transcoder/src/manager.rs`（4 测：`studio_path_sanitizers_block_traversal`、`sweep_orphan_dirs_keeps_fframes_and_subtitles`、`transcoder_bridge_validator_blocks_upstream_urls_and_credentials`、`compute_decode_mode_covers_all_four_variants`）
  - `crates/server/src/routes.rs`（7 测：健康/设置/服务器、Range/SRT、内网流令牌、CORS/取消归属/管理员鉴权、图片代理 XSS、按 IP 限流/XFF/TCP ConnectInfo、Plex PIN 托管）
  - `crates/server/src/file_manager.rs`（2 测：`jailed_file_manager_crud_and_security`、`symlink_escape_and_root_wipe_protection`）
  - `crates/server/src/transcoder_client.rs`（1 测：`maps_actionable_transcoder_statuses_faithfully`）
  - `crates/server/tests/integration_playback.rs`（3 测：Emby 直通与字幕、Mock Transcoder 全链路 + `409` + 回退 + 取消归属、真实 TCP 安全闭环）
- **零测试文件（12 / 28）**：
  - 逻辑/入口文件（9）：`crates/core/src/{error.rs,models.rs}`、`crates/transcoder/src/{main.rs,api.rs}`、`crates/server/src/{main.rs,state.rs,fframes_ext.rs}`、`extensions/fframes-studio/src/{lib.rs,main.rs}`（注：`state.rs` 部分方法经 `routes.rs` 间接覆盖）
  - 模块重导出文件（3）：`crates/{core,transcoder,server}/src/lib.rs`
- **高价值未测符号**：`TranscodeManager::{start_job, cancel_job, resolve_job_file, extract_subtitle_vtt, render_studio_clip, cleanup_expired_jobs}`、`SambaAdapter::{open_file_stream, update_media_item, delete_media_item}`、`FframesExtension::{render_clip, render_temp_intro}`、`routes::{proxy_hls_file, files_stream_entry, fframes_render_upload}`。

### 4.2 前端 Web（20 个 `.ts`/`.tsx` 源文件，19 个运行时 + 1 个纯类型 / 4 测试文件 / 11 用例）

- **已覆盖运行时文件（4 / 19）**：
  - `apps/web/src/lib/api.ts`（`api.test.ts` 3 测：覆盖 `setUnauthorizedHandler`、`isAbortError`、`listMedia`、`listServers`、`loginAdmin`；其余 34 个 `api.*` 方法未测）
  - `apps/web/src/lib/capabilities.ts`（`capabilities.test.ts` 2 测：覆盖 fMP4 MSE 门控与无 `MediaSource` 回退；`decodingInfo`、`devicePixelRatio` 缩放计算未测）
  - `apps/web/src/lib/theme.ts`（`theme.test.ts` 3 测：覆盖 `THEMES`、`loadSavedTheme`、`applyTheme`）
  - `apps/web/src/lib/vtt.ts`（`vtt.test.ts` 3 测：覆盖 `parseWebVtt`、`activeCuesAt`、`formatTime`；Tab 定位属性未测）
- **零测试运行时文件（15 / 19）**：`main.tsx`、`App.tsx`、`lib/i18n.ts` 及**全部 12 个 React 组件**（`AdminUnlockModal`、`ErrorBoundary`、`FileManagerPanel`、`HomeHeroCarousel`、`MediaCard`、`MediaDetailModal`、`MediaListRow`、`ServersPanel`、`SettingsPanel`、`StudioPanel`、`ThemeLangControls`、`VideoPlayer`）。
- **纯类型文件（1）**：`apps/web/src/types.ts`（仅由 `tsc --noEmit` 静态校验）。

---

## 5. Phase 10 准出与建议决策

鉴于独立审查检出 **1 项 `Critical`（`CQR-001`）** 与 **10 项 `High`（`CQR-002`–`CQR-011`）** 真实可复现缺陷，直接进入 Phase 11 将导致发布门禁判定为 **`NO-GO`**。建议在进入 Phase 11 前，先获用户批准执行一轮聚焦的 **Phase 10.5 安全与高危缺陷闭环修复（覆盖 `CQR-001`–`CQR-011` 及顺手零风险修复的 `CQR-012`/`013`/`014`/`017`/`019`）**，复测全绿后再进入 Phase 11 产出 `GO` 发布就绪包。
