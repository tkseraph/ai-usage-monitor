import { vi, it, expect } from 'vitest';
import { invoke } from '@tauri-apps/api/core';
import { checkForAppUpdate } from '../lib/updater';
vi.mock('@tauri-apps/api/core',()=>({invoke:vi.fn(async()=>false)}));
vi.mock('@tauri-apps/api/app',()=>({getVersion:vi.fn(async()=>'1.0.0')}));
vi.mock('../lib/backend',()=>({isTauriRuntime:()=>true}));
it('reports a desktop build with no configured signed channel as unavailable', async()=>{
  expect((await checkForAppUpdate()).status).toBe('unavailable');
  expect(invoke).toHaveBeenCalledWith('updater_available');
});
