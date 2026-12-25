# SmartMediaPlayer — 项目治理与基线状态总览（PROJECT-STATUS）

- **更新日期**：2026-12-25
- **治理模式**：EGM Mode B（13 阶段全流程工程治理）+ `ui-ux-pro-max` 设计系统与无障碍审查
- **当前代码基线**：**`v0.2.0+`**（Phase 8 `M0`–`M4` + `v0.2.0` 独立审查 `CQR-001`–`CQR-024` 闭环修复 + `ADR-0008` + 群晖 Jellyfin 85k 大库优化 + 文件夹原貌视图与直达分页 + 零开销高级搜索体验 + 启动自动归档遗留 `running` 审计记录 + 6 套主题 WCAG 2.1 AA 无障碍与 UI/UX 全面打磨；Rust `fmt`/`clippy -D warnings`/`test --locked` **54 passed**；Web `lint`/Vitest **18 passed**/`build`/`npm audit 0` 全绿）
- **当前治理阶段**：**EGM Mode B 全 13 阶段闭环 + `v0.2.0` 正式 `GO` 生产稳定运行**

---

## 1. EGM 13 阶段进度追踪

| 阶段 | 名称 | 状态 | 核心产物 |
| :---: | :--- | :---: | :--- |
| **Phase 0** | 知识地图与现状只读盘点 | **已完成（已批复）** | [docs/SITEMAP.md](./docs/SITEMAP.md)、[crates/README.md](./crates/README.md)、[apps/web/README.md](./apps/web/README.md)、[docker/README.md](./docker/README.md)、[docs/README.md](./docs/README.md) |
| **Phase 1** | 正式需求与未决问题收敛 | **已完成（已批复）** | [requirements-analysis.md](./docs/requirements/requirements-analysis.md)、[feature-list.md](./docs/requirements/feature-list.md)、[open-questions.md](./docs/requirements/open-questions.md)（`OQ-001`–`010` 全批复） |
| **Phase 2** | 技术调研、选型对比与风险 | **已完成（已批复）** | [technology-research.md](./docs/research/technology-research.md)、[technology-comparison.md](./docs/research/technology-comparison.md)、[technical-risks.md](./docs/research/technical-risks.md) |
| **Phase 3** | 正式技术架构与 ADR 提案 | **已完成（已批复）** | [ADR-0006](./docs/adr/0006-security-hardening-and-env-config.md)、[ADR-0007](./docs/adr/0007-observability-hdr-policy-and-quality-gates.md)、5 份 `docs/architecture/*.md` |
| **Phase 4** | 独立 Goldfish 架构审查 | **已完成（已批复）** | [goldfish-architecture-review.md](./docs/audits/goldfish-architecture-review.md)（4 隔离只读子代理，46 原始项 → 19 规范项） |
| **Phase 5** | 审查决议与架构基线收敛 | **已完成（已批复）** | [review-resolution.md](./docs/audits/review-resolution.md)、[PROJECT-STATUS.md](./PROJECT-STATUS.md)、已收敛的 `ADR-0005/0006/0007` 与架构文档 |
| **Phase 6** | 开发路线图与任务拆解 | **已完成（已批复）** | [milestones.md](./docs/development/milestones.md)、[development-roadmap.md](./docs/development/development-roadmap.md)、[task-breakdown.md](./docs/development/task-breakdown.md)（`M0`–`M4` / `TASK-001`–`020` + 隔离 `TASK-OPT-001`–`003`） |
| **Phase 7** | Agent 工程规范对齐 | **已完成（已批复）** | [AGENTS.md](./AGENTS.md)（25 节完整对齐：保留全部领域/安全准则 + 修订 §11 + 新增 §23–25 EGM 角色、红线与里程碑交接模板） |
| **Phase 8** | 受控里程碑实施（`M0`→`M4`） | **已完成（已批复）** | `M0`–`M4` (`TASK-001`–`020`) 全部实施并验证（`53` Rust 测试 + `11` Vitest 测试 + 全套 CI 等价检查通过） |
| **Phase 9** | 质量保障与实测验证 | **已完成（已批复）** | [test-plan.md](./docs/qa/test-plan.md)、[test-report.md](./docs/qa/test-report.md)、[known-issues.md](./docs/qa/known-issues.md)（L1–L4 共 71 项全通过、0 高危/阻断缺陷、L5 4 项诚实标 `Not Run`） |
| **Phase 10** | 独立代码质量审查 | **已完成（已批复暂不改码）** | [code-quality-report.md](./docs/audits/code-quality-report.md)（3 名独立只读 Goldfish 子代理，15 维度审查 + 精确文件/符号覆盖盘点；检出 **1 `Critical` / 10 `High` / 13 `Medium` / 9 `Low`**） |
| **Phase 11** | 发布就绪与交付清单 | **已完成（`v0.2.0` 转 `GO`）** | [release-checklist.md](./docs/release/release-checklist.md)（13 项全过，正式 **`GO`**）、[release-notes.md](./docs/release/release-notes.md)、[deployment-guide.md](./docs/release/deployment-guide.md) |
| **Phase 12** | 架构与文档漂移核查 | **已完成（零改码）** | [architecture-drift-report.md](./docs/audits/architecture-drift-report.md)（五分法核查：4 `Approved Change` / 5 `Unapproved Drift` / 8 `Documentation Drift` / 12 `Implementation Gap` / 3 `Unverified`） |
| **Phase 13** | 下一版本迭代规划 | **已完成** | [next-version-requirements.md](./docs/requirements/next-version-requirements.md)、[next-version-plan.md](./docs/development/next-version-plan.md)（拆分为 `v0.2.0` 缺陷闭环转 `GO`、`v0.3.0` 增强与 3 项 RFC 提案） |

---

## 2. 锁定架构基线（ADR 状态总表）

| ADR | 主题 | 状态 | 代码落地情况 |
| :--- | :--- | :--- | :--- |
| [ADR-0001](./docs/adr/0001-initial-architecture.md) | 初始模块化单体与独立转码子系统 | `Accepted` | 已实施（`main@a572e7d`） |
| [ADR-0002](./docs/adr/0002-jellyfin-and-file-management.md) | Jellyfin 独立适配器与本地文件沙箱 | `Accepted` | 已实施（`main@a572e7d`；软链加固见 `ADR-0006`） |
| [ADR-0003](./docs/adr/0003-webdav-samba-and-library-views.md) | WebDAV / Samba 无特权适配与多视图 | `Accepted` | 已实施（`main@a572e7d`） |
| [ADR-0004](./docs/adr/0004-search-seek-stability-and-studio-upload.md) | 范围联动多词搜索、跳转稳定性与工坊上传 | `Accepted` | 已实施（`main@a572e7d`） |
| [ADR-0005](./docs/adr/0005-lan-security-and-cors-policy.md) | 局域网安全边界、CORS 与转码凭据隔离 | `Accepted (Amended by ADR-0006)` | 全部实施（含 `M0` 闭环的外挂字幕零凭据隔离与 `SMP_ADMIN_TOKEN` 会话 Cookie） |
| [ADR-0006](./docs/adr/0006-security-hardening-and-env-config.md) | 基线安全止血、纵深防护、进程可靠性与单一 env 配置 | **`Accepted & Verified (M0 + M1)`** | 全部 7 节（`M0` + `M1`）已实施并通过 `cargo test`（47 passed）与 Web 构建验证 |
| [ADR-0007](./docs/adr/0007-observability-hdr-policy-and-quality-gates.md) | 转码可观测性、状态码透传、HDR 直通策略与质量门禁 | **`Accepted & Verified (M2–M4)`** | 全部 5 节（`M2` + `M3` + `M4`）已实施并通过 `cargo fmt/clippy/test`（53 passed）与 Web `lint/test/build`（13 passed）验证 |
| [ADR-0008](./docs/adr/0008-dto-decoupling-and-optional-gpu-compose.md) | 网关与转码器 DTO 解耦及可选 GPU Compose 覆盖拓扑 | **`Accepted & Verified (v0.2.0)`** | 4 个 DTO 上移 `smp-core` 移除 `smp-server -> smp-transcoder` 依赖；拆出 `docker-compose.vaapi.yml` |

---

## 3. Phase 4 审查项闭环状态（共 19 项）

- **`Verified`（17 项，`M0`–`M4` 全部实现并实测通过）**：`GFR-001`–`015`、`GFR-018`、`GFR-019`。
- **`Resolved`（1 项，纯文档漂移已修正）**：`GFR-017`。
- **`Accepted`（0 项）**：Phase 8 所有已批准审查项已全部闭环。
- **`Deferred`（1 项，顺延至 Phase 13）**：`GFR-016`（网关 `fetch_job_file` 改 `bytes_stream()`、`TranscodeManager` `last_accessed` 改 `AtomicI64`、`FileManager` 迁移至 `tokio::fs`/`spawn_blocking`）。

---

## 4. 生产部署与近期迭代记录（`v0.2.0` 后实机演进）

1. **`v0.2.0` 正式发布与远端实测闭环**：已完成 `CQR-001`–`CQR-024` 全量修复、发布标签 `v0.2.0`，并在 `192.168.9.165`（Intel N5095A VAAPI）持续稳定运行验证（零崩溃、零 OOM、VAAPI 硬解零软回退）。
2. **大库浏览、搜索与运维体验升级（2026-12-22 – 2026-12-25）**：
   - 新增「文件夹原貌视图（`folder_mode`）」、每页 60/120/200 与任意页码直达分页、分批多词搜索；
   - 新增零开销搜索语法（`-排除词`、`ext:<格式>`、简繁中文互通与上游繁转简自动回退）、搜索历史、安全高亮（`HighlightText`）、一键打开所在目录与本地文件即时筛选/排序；
   - 新增 `Storage::expire_stale_transcode_jobs()` 在 `smp-server` 启动时自动归档上次重启遗留的 `preparing/running` 审计记录为 `expired`；
   - 基于 `ui-ux-pro-max` 完成全前端 UI/UX 审查与三批次打磨（6 套主题 WCAG 2.1 AA 全达标、统一键盘焦点环与手型指针、弹窗 `Esc` 关闭与滚动锁定、消除重复搜索框与可折叠筛选条、海报骨架屏与播放器主题色统一）。
3. **下一阶段可选规划**：详见 [next-version-plan.md](./docs/development/next-version-plan.md)（`v0.3.0` 延后项如 `GFR-016` 流式分片/无锁心跳、超大前端文件按需温和拆分、PWA 桌面安装等）。
