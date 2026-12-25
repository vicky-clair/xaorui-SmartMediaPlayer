# `apps/web/` — React + TypeScript + Shaka Player 前端契约

> 所属知识地图：[docs/SITEMAP.md](../../docs/SITEMAP.md) · 当前版本：`v0.2.0+`

## 1. 目录职责

本目录为 SmartMediaPlayer 的独立浏览器 SPA 前端（React 19 + TypeScript 5.8 + Tailwind CSS v4 + Vite 6 + Shaka Player 4.14.9），构建产物 `dist/` 由后端 `smp-server` 静态托管（同源访问 `/api/v1/*`）。

## 2. 子目录与核心模块

- `src/lib/`：基础设施与无状态工具
  - `api.ts`：唯一后端 HTTP 调用入口（严格只调用 `/api/v1/*`，**零厂商专有路径**）
  - `capabilities.ts`：浏览器容器/编解码/fMP4 MSE/HDR 能力探测（整数像素取整防分数缩放 `422`）
  - `search.ts`：搜索正向词提取、安全高亮切分、最近 10 条 `localStorage` 搜索历史、`ext:` 快捷标签与父目录定位工具
  - `vtt.ts`：WebVTT 解析与 ASS `\N`/`\h` 换行空格规范化
  - `theme.ts` / `i18n.ts`：6 套 WCAG 2.1 AA 对比度达标主题与中/英/日三语字典
- `src/components/`：UI 与影院交互组件
  - `VideoPlayer.tsx`：原生 `<video>` + Shaka Player MSE 串行生命周期、HLS 拖拽定位、暂停保活与断流自恢复、字幕/音轨/画质/结束行为控制与主题色统一弹出菜单
  - `FileManagerPanel.tsx`：本地挂载目录（含即时筛选/排序/递归搜索）与远端媒体源双模式文件管理，弹窗均支持 `Esc` 关闭与滚动锁定
  - `StudioPanel.tsx`：200MB 本地短视频上传渲染与可选 fframes 片头工坊
  - `HighlightText.tsx`：复用的纯 React 安全 `<mark>` 关键词高亮组件（零 `dangerouslySetInnerHTML`）
  - `ServersPanel.tsx`、`SettingsPanel.tsx`、`AdminUnlockModal.tsx`、`ErrorBoundary.tsx`、`HomeHeroCarousel.tsx`、`MediaCard.tsx`、`MediaListRow.tsx`、`MediaDetailModal.tsx`、`ThemeLangControls.tsx`
- `src/App.tsx`：应用主状态、媒体源分组导航、文件夹原貌视图、直达分页、可折叠筛选条、海报骨架屏与播放队列
- `src/types.ts`：与后端 `smp-core` 对齐的厂商无关 TS 领域类型

## 3. 设计与无障碍基线（`ui-ux-pro-max` 审查对齐）

1. **零厂商耦合与零凭据留存**：仅调用 `/api/v1/*`，不得持久化上游媒体服务器令牌。
2. **严格 TypeScript**：保持 `strict: true`、`noUnusedLocals: true`、`noUnusedParameters: true`、零 `any`。
3. **WCAG 2.1 AA & 键盘无障碍**：6 套主题所有文字/次级提示/按钮对比度 ≥ 4.5:1；全局 `:focus-visible` 焦点环、`scroll-padding-top`、`prefers-reduced-motion` 适配；弹窗统一支持 `role="dialog" aria-modal="true"`、`Esc` 关闭与背景滚动锁定。

## 4. 构建与检查命令

```bash
npm ci               # Node 22 + 锁定 package-lock.json（CI 与 Docker 统一）
npm run lint         # tsc --noEmit（strict + noUnusedLocals + noUnusedParameters）
CI=true npm test     # Vitest + happy-dom 单元测试（5 文件 / 18 用例）
npm run build        # tsc -b && vite build
```
