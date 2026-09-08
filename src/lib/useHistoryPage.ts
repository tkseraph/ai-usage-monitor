import { useCallback, useEffect, useRef, useState } from 'react';
import { backend } from './backend';
import type { HistoryBatch, Monitor } from '../types';

/** Loads only the selected monitor. Generation checks discard stale responses
 * after selection/range changes, refresh, clear, or unmount. */
export function useHistoryPage(monitorId: string | undefined, since: string | undefined, revision: Monitor[], enabled = true) {
  const [data, setData] = useState<HistoryBatch & { key: string }>({ points: [], nextCursor: null, key: '' });
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState('');
  const [retry, setRetry] = useState(0);
  const generation = useRef(0);
  const busy = useRef(false);
  const key = JSON.stringify([monitorId, since]);
  useEffect(() => {
    const current = ++generation.current;
    setData({points: [], nextCursor: null, key});
    setError('');
    busy.current = false;
    if (!enabled || !monitorId) { setLoading(false); return; }
    busy.current = true;
    setLoading(true);
    void backend.listHistoryPage(monitorId, since).then(batch => {
      if (generation.current === current) setData({...batch, key});
    }).catch(() => {
      if (generation.current === current) setError('无法读取历史 / Could not load history');
    }).finally(() => {
      if (generation.current === current) { busy.current = false; setLoading(false); }
    });
    return () => { generation.current++; };
  }, [monitorId, since, key, revision, retry, enabled]);

  const loadMore = useCallback(async () => {
    if (!enabled || !monitorId || !data.nextCursor || data.key !== key || busy.current) return;
    const current = generation.current;
    busy.current = true;
    setLoading(true);
    setError('');
    try {
      const batch = await backend.listHistoryPage(monitorId, since, data.nextCursor);
      if (generation.current !== current) return;
      setData(previous => ({...batch, key, points: [...new Map([...previous.points, ...batch.points].map(p => [p.id, p])).values()]}));
    } catch {
      if (generation.current === current) setError('无法读取更多历史 / Could not load more history');
    } finally {
      if (generation.current === current) {busy.current = false; setLoading(false);}
    }
  }, [monitorId, since, data, key, enabled]);

  return { points: data.key === key ? data.points : [], hasMore: data.key === key && data.nextCursor !== null, loading, error, loadMore, retry: () => setRetry(v => v + 1) };
}
