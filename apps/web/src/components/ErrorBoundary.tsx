/**
 * 通用 React ErrorBoundary（GFR-018 / ADR-0007 §4）：
 * 捕获播放器、文件管理、影院工坊与主视图子树的运行期渲染异常，避免整页白屏，支持中/英/日三语恢复。
 */
import React from 'react';
import { AlertTriangle, RotateCcw } from 'lucide-react';
import type { Locale } from '../lib/i18n';

interface ErrorBoundaryProps {
  locale: Locale;
  title?: string;
  retryLabel?: string;
  overlay?: boolean;
  onReset?: () => void;
  children: React.ReactNode;
}

interface ErrorBoundaryState {
  hasError: boolean;
  message: string;
}

const COPY: Record<Locale, { title: string; desc: string; retry: string }> = {
  zh: {
    title: '当前视图遇到意外错误',
    desc: '组件渲染发生异常，点击下方按钮即可恢复，不会影响其他功能或媒体库数据。',
    retry: '重新加载视图',
  },
  en: {
    title: 'Something went wrong in this view',
    desc: 'A rendering error occurred in this panel. Click below to recover safely.',
    retry: 'Reload View',
  },
  ja: {
    title: 'このビューで予期しないエラーが発生しました',
    desc: '画面の描画中にエラーが発生しました。下のボタンから安全に復旧できます。',
    retry: '再読み込み',
  },
};

export class ErrorBoundary extends React.Component<ErrorBoundaryProps, ErrorBoundaryState> {
  constructor(props: ErrorBoundaryProps) {
    super(props);
    this.state = { hasError: false, message: '' };
  }

  static getDerivedStateFromError(error: Error): ErrorBoundaryState {
    return {
      hasError: true,
      message: error?.message || 'Unexpected UI error',
    };
  }

  componentDidCatch(error: Error, info: React.ErrorInfo) {
    console.error('[ErrorBoundary] caught render error:', error, info.componentStack);
  }

  private handleReset = () => {
    this.setState({ hasError: false, message: '' });
    this.props.onReset?.();
  };

  render() {
    if (!this.state.hasError) {
      return this.props.children;
    }

    const copy = COPY[this.props.locale] ?? COPY.zh;
    const card = (
      <div className="mx-auto my-8 max-w-lg rounded-2xl border p-6 text-center shadow-lg smp-surface">
        <div className="mx-auto mb-3 flex h-11 w-11 items-center justify-center rounded-full bg-rose-500/15 text-rose-400">
          <AlertTriangle className="h-5 w-5" />
        </div>
        <h3 className="text-base font-semibold smp-text-strong">
          {this.props.title ?? copy.title}
        </h3>
        <p className="mt-2 text-xs leading-relaxed smp-muted">{copy.desc}</p>
        {this.state.message && (
          <p className="mt-2 rounded-lg bg-black/20 px-3 py-1.5 font-mono text-[11px] text-rose-300">
            {this.state.message}
          </p>
        )}
        <button
          type="button"
          onClick={this.handleReset}
          className="smp-btn-primary mt-4 inline-flex items-center gap-2 rounded-xl px-4 py-2 text-xs font-medium transition"
        >
          <RotateCcw className="h-3.5 w-3.5" />
          {this.props.retryLabel ?? copy.retry}
        </button>
      </div>
    );
    if (this.props.overlay) {
      return (
        <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/75 p-4 backdrop-blur-sm">
          {card}
        </div>
      );
    }
    return card;
  }
}
