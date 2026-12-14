import { useEffect, useState } from 'react';
import { listen } from '@tauri-apps/api/event';
import { command, desktopRuntime } from './bridge';

export type UpdateStatus = {
  current: string; full: boolean; version: string | null; checkedAt: number | null;
  phase: 'idle' | 'checking' | 'downloading' | 'verifying' | 'installing';
  received: number; total: number; via: string | null;
  ready: boolean; canInstall: boolean; error: string | null;
};

// A tray-only launch may have checked before the webview existed.
export function useDesktopUpdate() {
  const [status, setStatus] = useState<UpdateStatus | null>(null);
  useEffect(() => {
    if (!desktopRuntime) return;
    let active = true, received = false;
    const pending = listen<UpdateStatus>('desktop-update', ({payload}) => {
      if (active) { received = true; setStatus(payload); }
    }).catch(() => undefined);
    void pending.then(async () => {
      const initial = await command<UpdateStatus>('desktop_update_status');
      if (active && !received) setStatus(initial);
    }).catch(() => undefined);
    return () => { active = false; void pending.then(stop => stop?.()); };
  }, []);
  return status;
}
