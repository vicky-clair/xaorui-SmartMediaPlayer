import { describe, it, expect, beforeEach, afterEach, vi } from 'vitest';
import { api, isAbortError, setUnauthorizedHandler } from './api';

describe('api client', () => {
  beforeEach(() => {
    setUnauthorizedHandler(null);
  });

  afterEach(() => {
    vi.restoreAllMocks();
    setUnauthorizedHandler(null);
  });

  it('forwards AbortSignal and credentials: same-origin on listMedia', async () => {
    const fetchMock = vi.spyOn(globalThis, 'fetch').mockResolvedValue(
      new Response(JSON.stringify({ items: [], total_count: 0 }), {
        status: 200,
        headers: { 'Content-Type': 'application/json' },
      }),
    );

    const ctrl = new AbortController();
    const res = await api.listMedia({ search: 'demo', signal: ctrl.signal });
    expect(res.total_count).toBe(0);
    expect(fetchMock).toHaveBeenCalledTimes(1);
    const [, init] = fetchMock.mock.calls[0];
    expect(init?.credentials).toBe('same-origin');
    expect(init?.signal).toBe(ctrl.signal);
  });

  it('triggers unauthorizedHandler on 401 except for /api/v1/auth/login', async () => {
    const handler = vi.fn();
    setUnauthorizedHandler(handler);

    vi.spyOn(globalThis, 'fetch').mockResolvedValueOnce(
      new Response(JSON.stringify({ message: 'admin required' }), { status: 401 }),
    );
    await expect(api.listServers()).rejects.toThrow('admin required');
    expect(handler).toHaveBeenCalledTimes(1);

    vi.spyOn(globalThis, 'fetch').mockResolvedValueOnce(
      new Response(JSON.stringify({ message: 'invalid token' }), { status: 401 }),
    );
    await expect(api.loginAdmin('bad')).rejects.toThrow('invalid token');
    expect(handler).toHaveBeenCalledTimes(1);
  });

  it('identifies AbortError accurately', () => {
    const abortErr = new DOMException('Aborted', 'AbortError');
    expect(isAbortError(abortErr)).toBe(true);
    expect(isAbortError(new Error('network down'))).toBe(false);
    expect(isAbortError(null)).toBe(false);
  });
});
