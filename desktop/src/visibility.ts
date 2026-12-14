import { useSyncExternalStore } from 'react';
import { listen } from '@tauri-apps/api/event';
import { isTauri } from '@tauri-apps/api/core';

let nativeVisible = true;
const subscribers = new Set<() => void>();
function notify() { subscribers.forEach(listener => listener()); }
if (isTauri()) {
  void listen<boolean>('t113-visibility', event => {
    nativeVisible = event.payload;
    notify();
  }).catch(() => { /* Document visibility remains available. */ });
}
function subscribe(listener: () => void) {
  subscribers.add(listener);
  document.addEventListener('visibilitychange', listener);
  return () => {
    subscribers.delete(listener);
    document.removeEventListener('visibilitychange', listener);
  };
}
export function useWindowVisible() {
  return useSyncExternalStore(subscribe, () => nativeVisible && !document.hidden);
}
