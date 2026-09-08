import { vi, it, expect } from 'vitest';
import { act, renderHook, waitFor } from '@testing-library/react';
import { useHistoryPage } from '../lib/useHistoryPage';
import { backend } from '../lib/backend';
import type { HistoryBatch, Monitor } from '../types';
vi.mock('../lib/backend', () => ({backend:{listHistoryPage: vi.fn()}}));
const revision: Monitor[] = [];
const batch = (id:string): HistoryBatch => ({points:[{id, monitorId:id, capturedAt:new Date().toISOString(),status:'healthy'}],nextCursor:null});
it('discards an old monitor response after switching monitors', async () => {
  let resolveOld!: (v:HistoryBatch)=>void;
  vi.mocked(backend.listHistoryPage).mockReturnValueOnce(new Promise(resolve=>{resolveOld=resolve;})).mockResolvedValueOnce(batch('new'));
  const {result,rerender}=renderHook(({id})=>useHistoryPage(id,undefined,revision),{initialProps:{id:'old'}});
  rerender({id:'new'});
  await waitFor(()=>expect(result.current.points[0]?.id).toBe('new'));
  await act(async()=>resolveOld(batch('old')));
  expect(result.current.points[0]?.id).toBe('new');
});
it('loads older pages without duplicates and stops when the cursor is absent', async () => {
  const first={...batch('first'),nextCursor:{capturedAt:'2026-01-01T00:00:00Z',id:'first'}};
  vi.mocked(backend.listHistoryPage).mockResolvedValueOnce(first).mockResolvedValueOnce({...batch('second'),points:[...first.points,...batch('second').points]});
  const {result}=renderHook(()=>useHistoryPage('m',undefined,revision));
  await waitFor(()=>expect(result.current.hasMore).toBe(true));
  await act(async()=>result.current.loadMore());
  expect(result.current.points.map(p=>p.id)).toEqual(['first','second']);
  expect(result.current.hasMore).toBe(false);
});
