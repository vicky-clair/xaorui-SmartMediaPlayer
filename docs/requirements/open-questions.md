# SmartMediaPlayer 待决问题清单（EGM Phase 1 Open Questions）

> **治理模式**：EGM Mode B — **Phase 1 门禁输入**  
> **说明**：以下 `OQ-001`–`OQ-010` 对应 [requirements-analysis.md](./requirements-analysis.md) 中的 `Proposed` 提案，需在进入 **Phase 2（技术调研）** 或 **Phase 3（架构更新）** 前由用户明确取舍。每题均给出推荐选项（`Recommended`）以便快速批复。

---

| OQ-ID | 关联 REQ | 决策主题 | 可选方案与权衡 | 推荐方案 |
| :--- | :--- | :--- | :--- | :--- |
| `OQ-001` | `REQ-SEC-004` | **家庭局域网鉴权模式** | **A（推荐）**：保持 `SMP_ADMIN_TOKEN` 可选（默认关闭以保持局域网零登录体验，依靠严格 CORS 阻断跨源攻击；前端在未来可选增加令牌输入弹窗）；<br>**B**：默认开启强制登录口令/Cookie 会话覆盖全部接口；<br>**C**：仅对删除/改名/设置写入等破坏性接口要求口令，浏览与播放免登。 | **A**（家庭内网最省心）或 **C**（兼顾防误删） |
| `OQ-002` | `REQ-F-014` | **`config/default.toml` 处理方式** | **A（推荐）**：在 `smp-server` / `smp-transcoder` 启动时真实加载 `default.toml` 并由环境变量覆盖，消除文档漂移；<br>**B**：删除 `config/default.toml` 并明确项目 100% 采用 `.env` + 环境变量配置。 | **B**（Docker 场景 `.env` 单一真相源更简洁，零额外依赖） |
| `OQ-003` | `REQ-F-015` | **HDR 与高帧率决策策略** | **A（推荐）**：在 N5095A 低功耗核显上默认保留 HDR 直通/无损封装（由 Win11/浏览器自行处理），仅在用户设置中显式开启「强制 HDR→SDR 映射」时才触发转码；<br>**B**：当客户端上报 `supports_hdr=false` 时自动强制转码并执行 HDR→SDR 色调映射（N5095A 4K 软映射可能吃满 CPU）。 | **A**（避免 N5095A 4K HDR 变卡顿） |
| `OQ-004` | `REQ-F-016` | **转码超并发行为（`Queued` 枚举）** | **A（推荐）**：保持快速失败返回 `409 Conflict` 并移除未使用的 `TranscodeStatus::Queued` 枚举，前端给出清晰提示；<br>**B**：实现真实的内存 FIFO 等待队列与排队超时机制。 | **A**（家庭 1–2 人并发下简单透明、不挂起请求） |
| `OQ-005` | `REQ-SEC-006` | **Plex PIN 令牌后端托管** | **A（推荐）**：将 Plex PIN 授权得到的 `auth_token` 保存在服务端短时内存表（按 `pin_id` 索引），前端仅传 `pin_id` 创建服务器，彻底避免令牌经过浏览器；<br>**B**：暂缓（当前仅使用 Emby/Jellyfin/Samba）。 | **A**（改动小，安全基线更一致） |
| `OQ-006` | `REQ-SEC-007`, `REQ-SEC-009` | **生产弱口令拒绝启动与主密钥指纹** | **A（推荐）**：启动时校验 `SMP_INTERNAL_TOKEN`（若未设或等于 `change-me-in-env-file`/`smp-dev-internal-token` 且未设 `SMP_ALLOW_DEV_TOKEN=1` 则拒绝启动），并为 `secret.key` 增加 SQLite 指纹校验与原子 `0600` 创建；<br>**B**：仅保持 `warn!` 日志提醒。 | **A**（远端 `.env` 已是随机强令牌，零破坏性） |
| `OQ-007` | `REQ-SEC-008`, `REQ-SEC-010` | **按 IP 限流与 DNS 重绑定防护** | **A（推荐）**：升级为按客户端 IP 独立滑动窗口限流并覆盖删除/上传/渲染接口，同步在 HTTP 客户端增加解析后 IP 校验；<br>**B**：暂保持当前全局认证限流。 | **A**（防御深度更完整） |
| `OQ-008` | `REQ-OPS-002` | **`TranscodeJob.decode_mode` 可观测字段** | **A（推荐）**：新增 `decode_mode`（`full_hw` / `hybrid_cpu_decode` / `software` / `remux_copy`）并在设置页/播放诊断信息展示；<br>**B**：维持现有 `active_acceleration` + `fallback_used`。 | **A**（排查 VAAPI 混合模式极有用） |
| `OQ-009` | `REQ-OPS-003`, `REQ-OPS-006` | **前端工程化补强范围** | **A（推荐）**：引入 Vitest（覆盖 `api.ts`、`vtt.ts`、`capabilities.ts`）、补 `ErrorBoundary`、`AbortController` 切库取消与 `MediaSource.isTypeSupported` 校验，暂不做大规模组件拆分；<br>**B**：同步拆分 `VideoPlayer.tsx`（2,197 行）与 `App.tsx`（1,613 行）为多个子 Hook/模块。 | **A**（风险可控、收益最高；拆分可放后续迭代） |
| `OQ-010` | `REQ-OPS-004`, `REQ-OPS-005` | **CI 门禁、版本标签与集成测试** | **A（推荐）**：新增 GitHub Actions CI（Rust `fmt/clippy/test` + 前端 `lint/build/test`）、添加 `rust-toolchain.toml`（锁定 `1.90.0`）、补齐 Remux/Transcode/取消集成测试，并在您批准后打首个 `v0.1.0` 标签；<br>**B**：仅补集成测试，暂不启用 GitHub Actions。 | **A**（一劳永逸建立防回归护栏） |

---

## 审批结论记录（2026-12-15 用户批复）

- **批复指令**：「全部按推荐方案确认，继续 Phase 2」
- **已锁定决策**：`OQ-001=A`、`OQ-002=B`、`OQ-003=A`、`OQ-004=A`、`OQ-005=A`、`OQ-006=A`、`OQ-007=A`、`OQ-008=A`、`OQ-009=A`、`OQ-010=A`（全部已转为 Phase 2/3/6 正式输入）。
