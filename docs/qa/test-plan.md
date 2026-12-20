# SmartMediaPlayer — 质量保障测试计划（EGM Phase 9）

- **治理阶段**：Phase 9 — Quality Assurance
- **基线版本**：`main@a572e7d` + Phase 8 全量里程碑 `M0`–`M4`（`TASK-001`–`TASK-020`）
- **文档日期**：2026-12-20
- **测试原则**：
  1. **非破坏性优先**：所有自动化测试均在隔离临时目录、内存 SQLite（`sqlite::memory:`）与本地 Mock 服务器中运行，严禁直接触碰远端生产主机（`192.168.9.165`）或真实媒体库。
  2. **真实状态诚实记录**：所有测试项严格标注 `Passed` / `Failed` / `Blocked` / `Not Run`，严禁将未执行或受环境阻塞的用例虚报为 `Passed`。
  3. **负向路径与最坏边界必测**：覆盖越界符号链接、根目录删除、XSS 载荷、多头凭据脱敏、IPv4-mapped/末尾点 SSRF、DNS 重绑定、并发超限 `409 Conflict`、跨会话取消 `403`、密钥失配启动阻断及前端 `AbortError`/`401` 解锁流。

---

## 1. 测试分层与范围

| 测试层级 | 覆盖目标 | 执行方式 | 破坏性 | 依赖环境 |
| :--- | :--- | :--- | :---: | :--- |
| **L1：静态门禁与构建完整性** | Rust 格式/Lint、TS 严格类型检查（含未用局部变量/参数）、Vite 生产构建产物、`npm audit`、敏感文件未跟踪 | 本地自动化 CLI | 无 | 本地 Rust `1.91.1` + Node/npm |
| **L2：后端单元测试（12 crate）** | 核心安全原语（HMAC/AES-256-GCM/SSRF/脱敏/令牌门禁）、决策引擎、硬件挑选、5 大适配器、SQLite 迁移与验密、FFmpeg 参数构造与桥接校验、`FileManager` 沙箱、路由安全与限流 | `cargo test --workspace --all-targets` | 无（全隔离） | 本地 Rust 工具链 |
| **L3：前端单元测试（Vitest）** | `vtt.ts` 字幕解析与时间偏移、`capabilities.ts` fMP4 MSE 探测门控、`api.ts` `AbortSignal`/`credentials`/401 回调、`theme.ts` 主题持久化 | `CI=true npm --prefix apps/web test` | 无（`happy-dom`） | 本地 Node + `apps/web/node_modules` |
| **L4：端到端 Mock 集成测试** | 真实 Axum 路由 + Mock Emby + Mock Transcoder + 真实 `TcpListener`（`ConnectInfo`）：直通与外挂字幕、Remux/Transcode `decode_mode`、运行期回退刷新、`409` 并发超限、取消归属（`400`/`403`/`200`）、CORS、`HttpOnly` Cookie 流媒体鉴权、SSRF、`429` 限流 | `cargo test -p smp-server --test integration_playback` | 无（全本地环回） | 本地 Rust 工具链 |
| **L5：远端 Linux Docker / 硬件 / 实机样本验证** | Docker Compose 双容器冷构建与健康检查、Intel VAAPI `/dev/dri/renderD128` 实机转码、GitHub Actions 远端 CI、PGS 图形字幕/WebM/AV1 实机浏览器样本 | 需用户显式批准部署/推送后在目标环境执行 | **涉及远端或外部平台** | Linux Docker + Intel GPU + GitHub Runner |

---

## 2. 需求与审查项可追溯矩阵（QA Traceability）

| 用例组 ID | 关联需求 / 审查项 | 核心验收断言 | 测试层级 |
| :--- | :--- | :--- | :---: |
| `QA-SEC-01` | `REQ-SEC-001`、`GFR-002`、`GFR-010` | 外挂字幕零凭据转本地临时文件；转码器拒接上游 URL/鉴权头；`redact_text_secrets` 游标递进遮蔽多头（含 `X-MediaBrowser-Token`/`X-Admin-Token`） | L2 / L4 |
| `QA-SEC-02` | `REQ-SEC-004`、`GFR-003` | `SMP_ADMIN_TOKEN` 启用时，`/files/stream`、`/media/.../image`、`/extensions/fframes/*` 未登录返回 `401`；`POST /auth/login` 下发 `HttpOnly; SameSite=Strict` Cookie 后放行；恶意 `Origin` CORS 拦截 | L2 / L3 / L4 |
| `QA-SEC-03` | `REQ-F-012`、`GFR-004` | `FileManager` 遍历不跟随越界软链；删除/重命名/移动规范化父目录并拒绝指向根目录的软链；删除软链仅 `unlink` 不删目标 | L2 |
| `QA-SEC-04` | `REQ-SEC-002/010`、`GFR-010/011` | 阻断 `file://`、userinfo、云元数据 IP/域名（含末尾点与 `[::ffff:169.254.169.254]`）、生产回环自 SSRF；`SafeDnsResolver` 云元数据 fail-all 且双栈过滤 `fe80::`；`proxy_media_image` 拦截 SVG/HTML 并设 `nosniff` + `CSP sandbox` | L2 / L4 |
| `QA-SEC-05` | `REQ-SEC-006/007/008/009`、`GFR-005/008/012/013` | `SMP_INTERNAL_TOKEN` 生产拒空/短/占位值；`Storage::verify_vault_key` 1 行 AES-256-GCM 验密阻断密钥失配；`secret.key` 与 Samba 凭据原子 `0o600`；真实 `ConnectInfo` 按 IP 限流返回 `429` + `Retry-After`；Plex PIN 托管零令牌下发且绑定 `(pin_id, client_id)` | L2 / L4 |
| `QA-PB-01` | `REQ-F-005/006/015`、`GFR-001` | Direct Play / Remux / Transcode 三级决策正确；HDR10 HEVC 直通/无损封装优先；高 Profile H.264/HEVC 与老旧容器强制转码；无死枚举 `HdrRequiresToneMappingOrTranscode` | L2 |
| `QA-PB-02` | `REQ-F-007/016`、`REQ-OPS-002`、`GFR-006/007/019` | `DecodeMode`（`remux_copy`/`full_hw`/`hybrid_cpu_decode`/`software`）计算、SQLite `0004` 迁移与运行期回退 HUD 同步正确；`TranscoderClient` 精确透传 `400/403/404/409`；移除 `TranscodeStatus::Queued` | L2 / L4 |
| `QA-ADP-01` | `REQ-F-001..004` | Emby、Jellyfin、Plex、WebDAV、Samba 5 个适配器契约测试、多词 AND 搜索、SMB 路径遍历拦截与列表解析通过 | L2 |
| `QA-WEB-01` | `REQ-OPS-003/006`、`GFR-014/015/018` | `capabilities.ts` fMP4 MSE 门控（不误伤 WebM VP9）；`api.ts` 透传 `AbortSignal` 与 `same-origin`；`vtt.ts` BOM/ASS 解析与偏移；`theme.ts` 6 主题持久化；`tsc --noEmit`（含 `noUnusedLocals/Parameters`）零错误；Vite 生产构建无异常 | L1 / L3 |
| `QA-OPS-01` | `REQ-OPS-001/004/005`、`GFR-009/014` | `rust-toolchain.toml`（`1.91.1`）、`.github/workflows/ci.yml`、两份 Dockerfile（Node 22 + Rust `1.91.1`）对齐；`npm audit` 零漏洞；无敏感文件纳入 Git 跟踪 | L1 / L5 |

---

## 3. 退出准则（Phase 9 Gate Criteria）

- 所有非破坏性自动化层级（L1–L4）**100% 执行并全部 `Passed`**（0 Failed）；
- 生产及开发依赖安全审计无未披露高危漏洞；
- 所有因环境隔离或权限红线未运行的 L5 项均清晰标记为 `Not Run` / `Blocked` 并记录根因与后续验证入口；
- 所有遗留缺陷、延后项与限制均完整登记至 [known-issues.md](./known-issues.md)。
