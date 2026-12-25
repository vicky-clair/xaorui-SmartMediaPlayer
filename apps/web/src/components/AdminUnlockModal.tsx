/**
 * 可选管理口令解锁弹窗（GFR-003 / ADR-0006 §1）：
 * 仅在服务端配置了 `SMP_ADMIN_TOKEN` 且接口返回 401 时触发，
 * 登录成功后由后端下发 `HttpOnly; SameSite=Strict` 会话 Cookie。
 */
import React, { useEffect, useState } from 'react';
import { Loader2, Lock } from 'lucide-react';
import { api } from '../lib/api';
import type { Locale } from '../lib/i18n';

interface Props {
  locale: Locale;
  onUnlocked: () => void;
}

const LABELS: Record<
  Locale,
  {
    title: string;
    desc: string;
    placeholder: string;
    submit: string;
    verifying: string;
    invalid: string;
  }
> = {
  zh: {
    title: '需要管理访问口令',
    desc: '当前服务已启用 SMP_ADMIN_TOKEN 保护，请输入访问口令以继续浏览与播放。',
    placeholder: '请输入 SMP_ADMIN_TOKEN',
    submit: '验证并解锁',
    verifying: '验证中...',
    invalid: '口令无效或验证失败，请重试',
  },
  en: {
    title: 'Admin Access Required',
    desc: 'This server has SMP_ADMIN_TOKEN enabled. Enter the token to sign in with an HttpOnly session cookie.',
    placeholder: 'Enter SMP_ADMIN_TOKEN',
    submit: 'Unlock',
    verifying: 'Verifying...',
    invalid: 'Invalid token or authentication failed',
  },
  ja: {
    title: '管理トークン認証が必要です',
    desc: 'このサーバーは SMP_ADMIN_TOKEN で保護されています。トークンを入力して続行してください。',
    placeholder: 'SMP_ADMIN_TOKEN を入力',
    submit: '認証して解除',
    verifying: '認証中...',
    invalid: 'トークンが無効です。もう一度お試しください',
  },
};

export const AdminUnlockModal: React.FC<Props> = ({ locale, onUnlocked }) => {
  const [token, setToken] = useState('');
  const [submitting, setSubmitting] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const copy = LABELS[locale];

  useEffect(() => {
    const prevOverflow = document.body.style.overflow;
    document.body.style.overflow = 'hidden';
    return () => {
      document.body.style.overflow = prevOverflow;
    };
  }, []);

  const handleSubmit = async (e: React.FormEvent) => {
    e.preventDefault();
    const trimmed = token.trim();
    if (!trimmed || submitting) return;
    setSubmitting(true);
    setError(null);
    try {
      await api.loginAdmin(trimmed);
      setToken('');
      onUnlocked();
    } catch (err) {
      setError(err instanceof Error ? err.message : copy.invalid);
    } finally {
      setSubmitting(false);
    }
  };

  return (
    <div
      className="fixed inset-0 z-[70] flex items-center justify-center bg-black/75 p-4 backdrop-blur-sm"
      role="dialog"
      aria-modal="true"
      aria-labelledby="smp-admin-unlock-title"
    >
      <form
        onSubmit={handleSubmit}
        className="w-full max-w-md rounded-2xl border p-6 shadow-2xl smp-surface"
      >
        <div className="mb-3 flex items-center gap-2.5">
          <div className="flex h-9 w-9 items-center justify-center rounded-xl bg-amber-500/15 text-amber-400">
            <Lock className="h-5 w-5" aria-hidden="true" />
          </div>
          <h2 id="smp-admin-unlock-title" className="text-base font-semibold smp-text-strong">
            {copy.title}
          </h2>
        </div>
        <p className="mb-4 text-xs leading-relaxed smp-muted">{copy.desc}</p>
        <input
          type="password"
          autoFocus
          autoComplete="current-password"
          aria-label={copy.placeholder}
          value={token}
          onChange={(e) => setToken(e.target.value)}
          placeholder={copy.placeholder}
          className="smp-input mb-3 w-full rounded-xl border px-3.5 py-2.5 text-sm"
        />
        {error && (
          <p role="alert" className="mb-3 text-xs text-rose-400">
            {error}
          </p>
        )}
        <button
          type="submit"
          disabled={!token.trim() || submitting}
          className="smp-btn-primary flex w-full items-center justify-center gap-2 rounded-xl px-4 py-2.5 text-sm font-medium transition disabled:opacity-50"
        >
          {submitting && <Loader2 className="h-4 w-4 animate-spin" />}
          {submitting ? copy.verifying : copy.submit}
        </button>
      </form>
    </div>
  );
};
