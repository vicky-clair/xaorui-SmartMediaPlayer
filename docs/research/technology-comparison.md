# SmartMediaPlayer 关键技术方案对比（EGM Phase 2）

> **治理模式**：EGM Mode B — **Phase 2** · 原则：每项关键决策至少对比 **≥ 2 个备选方案**，不引入未经批准的重型依赖。

---

## TD-001：按 IP 独立限流实现（`REQ-SEC-008`）

| 维度 | 方案 A：基于现有 `RateLimiter` 扩展 `HashMap<IpAddr, VecDeque<Instant>>`（推荐） | 方案 B：引入 `tower_governor` 中间件 crate |
| :--- | :--- | :--- |
| **新增依赖 / 许可** | **0 新增依赖** | 新增 `tower_governor` + `governor`（MIT） |
| **路由差异化配额** | 原生支持按端点组设置不同阈值（认证/删除/上传/播放各自独立限流器） | 多配额需嵌套多层 `GovernorLayer` 且错误格式需适配 `ErrorResponse` |
| **内存与性能** | 家庭局域网并发 IP < 50，惰性驱逐 + 1,024 桶上限，内存 < 64 KB | 工业级 GCRA 算法，高并发万级 IP 优势明显，但本项目场景过重 |
| **测试兼容性** | 可优雅处理无 `SocketAddr` 的 `oneshot` 单元测试 | 依赖 `SmartIpKeyExtractor`，`oneshot` 单测常需额外 mock peer addr |
| **结论** | **推荐方案 A**：零新依赖、与既有 `ErrorResponse` 与测试无缝融合 | 备选（仅未来面向公网高并发时考虑） |

---

## TD-002：防 DNS 重绑定 SSRF 校验（`REQ-SEC-010`）

| 维度 | 方案 A：`reqwest::dns::Resolve` 自定义 `SafeDnsResolver`（推荐） | 方案 B：请求前先手动 `lookup_host` 校验，再交默认 reqwest 发请求 |
| :--- | :--- | :--- |
| **防 TOCTOU DNS 重绑定** | **彻底防护**：校验通过的 IP 列表直接交给 `reqwest` 建连，无二次解析窗口 | **存在竞态窗口**：校验与真正建连之间 DNS TTL=0 可切换解析至 `169.254.169.254` |
| **重定向链路覆盖** | 自动覆盖 `reqwest` 重定向后的每一跳域名解析 | 需在重定向回调内重复手写同步/异步 DNS 解析 |
| **新增依赖** | **0 新增依赖**（复用 `reqwest 0.12` 与 `tokio::net::lookup_host`） | 0 新增依赖 |
| **结论** | **推荐方案 A**：一次解析、绑定建连、天然覆盖重定向链 | 不推荐（无法根治重绑定） |

---

## TD-003：主密钥指纹持久化位置（`REQ-SEC-009`）

| 维度 | 方案 A：SQLite 迁移新增 `app_meta(key TEXT PRIMARY KEY, value TEXT)` 表（推荐） | 方案 B：将指纹写入独立文件 `config/secret.key.sha256` |
| :--- | :--- | :--- |
| **抗目录分离丢失能力** | **极强**：指纹与密文同在 `data/smart_media_player.db` 中；即使 `./config` 被误删重建，启动立即比对出密钥失配 | **较弱**：若整个 `./config` 目录被清空重建，密钥与指纹会同时丢失无法察觉 |
| **扩展性** | 后续可复用存放 schema/应用元数据 | 每次需新增散落配置文件 |
| **迁移成本** | 仅新增 1 个幂等 SQLx 迁移 `0004_app_meta.sql`（~5 行 SQL） | 无需迁移 |
| **结论** | **推荐方案 A**：指纹必须和密文绑定在同一持久化边界（SQLite）才真正有效 | 不推荐 |

---

## TD-004：Plex PIN 令牌后端托管存储（`OQ-005` / `REQ-SEC-006`）

| 维度 | 方案 A：`AppState` 内存短时 TTL 映射（15 分钟自动过期 + 一次性消费）（推荐） | 方案 B：写入 SQLite 临时表加密持久化 |
| :--- | :--- | :--- |
| **生命周期语义** | Plex PIN 本身仅几分钟有效；容器重启后用户重新扫码即可，不留冗余脏数据 | 需新增表迁移与定时清理任务 |
| **安全性** | 令牌仅驻留内存并在 `POST /servers` 时立即 `remove()` 消费，永不触达浏览器 | 同样安全但落盘生命周期过长 |
| **复杂度** | ~40 行代码，零迁移 | 需新增迁移与 CRUD |
| **结论** | **推荐方案 A**：贴合 OAuth PIN 短生命周期语义 | 过度设计 |

---

## TD-005：前端单元测试框架与 DOM 运行环境（`OQ-009` / `REQ-OPS-003`）

| 维度 | 方案 A：Vitest + `happy-dom`（推荐） | 方案 B：Vitest + `jsdom` | 方案 C：Jest + `ts-jest` |
| :--- | :--- | :--- | :--- |
| **与 Vite 6 / TS 5.8 集成** | 原生复用 `vite.config.ts` 与 ESM，零配置摩擦 | 同左 | 需独立维护 Babel/ts-jest 与 ESM 映射，维护成本高 |
| **启动速度与体积** | 纯 JS、体积小、冷启动快 | 依赖链更重、解析更慢但浏览器 API 仿真更全 | 较慢 |
| **许可证** | MIT + MIT | MIT + MIT | MIT |
| **结论** | **推荐方案 A**：最契合当前 `lib/` 工具与组件轻测需求 | 备选（若后续测复杂 DOM/Shaka 模拟可切换） | 不推荐 |

---

## TD-006：前端请求竞态消除策略（`OQ-009` / `REQ-OPS-003`）

| 维度 | 方案 A：`AbortController` + 请求世代号（`requestEpochRef`）双保险（推荐） | 方案 B：仅用世代号忽略过期响应（不取消网络请求） |
| :--- | :--- | :--- |
| **后端与 NAS 负载** | 快速切换目录或连续输入搜索时立即中止旧 HTTP 连接，减轻群晖 Jellyfin / Samba 压力 | 旧请求仍在后台完整执行并占用上游数据库/SMB 进程 |
| **边界容错** | `AbortError` 静默忽略 + 世代号防止微任务时序乱序覆盖 | 逻辑简单但浪费带宽与 NAS I/O |
| **改动范围** | `api.ts` 增 `signal?: AbortSignal` + `App.tsx` 增 `AbortController` 引用 | 仅 `App.tsx` |
| **结论** | **推荐方案 A**：对 8.5 万条大库与 SMB 递归扫描收益尤为显著 | 仅作降级兜底 |

---

## TD-007：配置真相源收敛（`OQ-002` / `REQ-F-014`）

| 维度 | 方案 A：引入 `toml` crate 解析 `config/default.toml` 并由环境变量覆盖 | 方案 B：移除未解析的 `config/default.toml`，100% 统一为 `.env` + 环境变量（已获批 `OQ-002=B`） |
| :--- | :--- | :--- |
| **配置一致性** | 双源叠加易引发“改了 toml 却被 docker-compose 默认环境变量覆盖”的困惑 | 单一真相源，与 Docker Compose 12-Factor 实践完全一致 |
| **依赖与体积** | 新增 `toml` crate | **零新增依赖**，减少死文件漂移 |
| **结论** | 不采纳 | **已锁定方案 B** |

---

## TD-008：CI 流水线前端包管理器选择（`OQ-010` / `REQ-OPS-004`）

| 维度 | 方案 A：GitHub Actions 使用 `oven-sh/setup-bun`（与 `app.Dockerfile` 保持一致）（推荐） | 方案 B：GitHub Actions 使用 `actions/setup-node` + `npm ci` |
| :--- | :--- | :--- |
| **与生产构建一致性** | **完全一致**：`docker/app.Dockerfile` 已锁定 `oven/bun:1.4.4-debian` | 使用 `package-lock.json` 严格锁定，但运行时与生产镜像不同 |
| **CI 速度** | 极快（安装依赖数秒） | 稍慢但 `npm ci` 生态最稳妥 |
| **Vitest 兼容性** | 若 `bun` 下 Vitest 出现边缘兼容问题，可用 Node 22 运行 `npm ci && CI=true npm test`（**`Unverified`**） | `Node 22 + npm ci` 对 Vitest 支持最成熟 |
| **结论** | **推荐在 CI 中以 Node 22 + `npm ci` 执行 `lint`/`test`/`build`（锁定 `package-lock.json`），并保留 Dockerfile 内 Bun 构建**，兼顾测试稳定性与锁文件校验 | — |
