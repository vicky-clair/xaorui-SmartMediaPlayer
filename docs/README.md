# `docs/` — 架构、治理、API 与审计文档契约

> 入口总览：[docs/SITEMAP.md](./SITEMAP.md) · 工程红线：[AGENTS.md](../AGENTS.md)

## 1. 目录结构与维护责任

| 子目录 / 文件 | 职责与内容 | 更新触发条件 |
| :--- | :--- | :--- |
| [SITEMAP.md](./SITEMAP.md) | **EGM Phase 0 项目知识地图**：全仓目录、依赖拓扑、测试分布与真实/未实现盘点 | 新增/拆分 crate、前端重大重构或阶段里程碑演进时 |
| `architecture/` | 系统总览、播放管线、媒体源适配器、硬件加速、Docker 部署（5 份） | 模块边界、播放策略或部署拓扑变更时 |
| `adr/` | 架构决策记录（`0001`–`0008`）：Context / Decision / Trade-offs | 任何重大架构、安全边界或技术选型变化前必须新增/更新 ADR |
| [api/openapi.yaml](./api/openapi.yaml) | `/api/v1/*` 45 路由契约与 `components/schemas`、`securitySchemes` | 新增/修改 HTTP 端点、请求参数或响应字段时 |
| [compatibility/playback-matrix.md](./compatibility/playback-matrix.md) | 真实部署环境媒体格式兼容性实测矩阵 | 仅在真实容器/浏览器验证通过后方可标注 `PASS` |
| [THIRD-PARTY-LICENSES.md](./THIRD-PARTY-LICENSES.md) | 工具链、FFmpeg 开源声明与核心前后端第三方许可证清单 | 新增/替换核心依赖或 FFmpeg 构建组件时 |
| `audits/` | 独立审计报告与复审勘误闭环记录（如 `2026-12-08-development-audit.md`） | 审计文档保留历史基线，后续核验与修正以附录或新报告留痕 |

## 2. EGM Mode B 治理文档目录索引（Phase 0 – Phase 13 已全量归档）

- **Phase 1**：`docs/requirements/{requirements-analysis,feature-list,open-questions}.md`
- **Phase 2**：`docs/research/{technology-research,technology-comparison,technical-risks}.md`
- **Phase 4 / 5 / 10 / 12**：`docs/audits/{goldfish-architecture-review,review-resolution,code-quality-report,architecture-drift-report}.md`
- **Phase 6 / 13**：`docs/development/{milestones,development-roadmap,task-breakdown,next-version-plan}.md`
- **Phase 9**：`docs/qa/{test-plan,test-report,known-issues}.md`
- **Phase 11**：`docs/release/{release-checklist,release-notes,deployment-guide}.md`
