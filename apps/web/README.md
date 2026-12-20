# `apps/web/` — React + TypeScript + Shaka Player 前端契约

> 所属知识地图：[docs/SITEMAP.md](../../docs/SITEMAP.md) · 当前版本：`v0.2.0`

## 1. 目录职责

本目录为 SmartMediaPlayer 的独立浏览器 SPA 前端（React 19 + TypeScript 5.8 + Tailwind CSS 4 + Vite 6 + Shaka Player 4.14.9），构建产物 `dist/` 由后端 `smp-server` 静态托管（同源访问 `/api/v1/*`）。

## 2. 子目录与核心模块

- `src/lib/`：基础设施与无状态工具
  - `api.ts`：唯一后端 HTTP 调用入口（严格只调用 `/api/v1/*`，**零厂商专有路径**）
  - `capabilities.ts`：浏览器容器/编解码/MSE/HDR 能力探测
  - `vtt.ts`：WebVTT 解析与 ASS `\N`/`\h` 换行空格规范化
  - `theme.ts` / `i18n.ts`：6 套主题与中/英/日三语字典
- `src/components/`：UI 与影院交互组件
  - `VideoPlayer.tsx`（2,197 行）：原生 `<video>` + Shaka Player MSE 串行生命周期、HLS 拖拽定位、暂停保活与断流自恢复、字幕/音轨/画质/结束行为控制
  - `FileManagerPanel.tsx`（1,268 行）：本地挂载目录与远端媒体源双模式文件管理
  - `StudioPanel.tsx`（766 行）：200MB 本地短视频上传渲染与可选 fframes 片头工坊
  - `ServersPanel.tsx`、`SettingsPanel.tsx`、`AdminUnlockModal.tsx`、`ErrorBoundary.tsx`、`HomeHeroCarousel.tsx`、`MediaCard.tsx`、`MediaListRow.tsx`、`MediaDetailModal.tsx`、`ThemeLangControls.tsx`
- `src/App.tsx`（1,613 行）：应用主状态、侧边栏媒体源分组导航、范围联动多词搜索与播放队列
- `src/types.ts`（294 行）：与后端 `smp-core` 对齐的厂商无关 TS 领域类型

## 3. 边界红线

1. **零厂商耦合**：不得直接请求 Emby / Jellyfin / Plex / WebDAV / Samba 原始接口，也不得解析厂商私有字段。
2. **零凭据留存**：浏览器仅持有临时播放会话路径（`/api/v1/playback/sessions/{id}/...`），不得持久化上游媒体服务器令牌。
3. **严格 TypeScript**：保持 `strict: true`、零 `any`、零 `@ts-ignore`。

## 4. 构建与检查命令

```bash
npm ci               # Node 22 + 锁定 package-lock.json（CI 与 Docker 统一）
npm run lint         # tsc --noEmit（已启用 strict / noUnusedLocals / noUnusedParameters）
CI=true npm test     # Vitest + happy-dom 单元测试（4 文件 / 13 用例）
npm run build        # tsc -b && vite build
```

## 5. 后续优化方向（`v0.3.0`）
- 已落地 `vitest` + `happy-dom`、`ErrorBoundary`、单 `AbortController` 请求取消与 `noUnusedLocals/Parameters` 严格检查；
- 下一版本计划拆分 `VideoPlayer.tsx` / `App.tsx`、引入 ESLint 与 React 组件级测试（见 `docs/development/next-version-plan.md`）。
