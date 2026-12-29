import type { UpdateStatus } from './desktopUpdate';
import { createContext, useContext, useEffect, useRef } from 'react';
import type { AppState, DeviceSettings, InstalledCard } from './types';
import type {DeviceSettingsPatch} from './deviceDraft';

export type Page = 'music' | 'notes' | 'clock' | 'device-status' | 'overview' | 'cards' | 'services' | 'printers' | 'screensaver' | 'data' | 'studio' | 'workshop' | 'settings' | 'dashboard' | 'usage' | 'application' | 'console' | 'firmware' | 'ai-integration' | 'extensions' | 'streaming' | `extension:${string}`;
export type PanelDirection = 0|90|180|270;
export type OrientationPatch = {automatic?:boolean;landscapeOnly?:boolean;secondary?:boolean;locked?:PanelDirection};
export type PanelOrientation = {automatic:boolean;landscapeOnly?:boolean;secondary:boolean;locked:PanelDirection;degrees:PanelDirection;available:boolean};
export interface DeskContextValue {
  softwareUpdate: UpdateStatus | null;
  orientation:PanelOrientation|null;
  orientationDirty:boolean;
  applyOrientation:()=>Promise<void>;
  editOrientation:(patch:OrientationPatch)=>void;
  app: AppState;
  busy: boolean;
  guardNavigation: (go:()=>void)=>void;
  holdNavigation: ()=>()=>void;
  registerDirty: (key:symbol,dirty:boolean)=>void;
  update: (command: string, args: Record<string, unknown>, message?: string) => Promise<AppState | undefined>;
  saveSettings: (patch: Partial<DeviceSettings>, message?: string) => Promise<AppState | undefined>;
  deviceSettings: DeviceSettings;
  editDeviceSettings: (patch: DeviceSettingsPatch) => void;
  pendingDeviceSync: boolean;
  syncDevice: () => Promise<void>;
  notify: (message: string, kind?: 'success' | 'error' | 'info') => void;
  navigate: (page: Page) => void;
  configureCard: (card: InstalledCard) => void;
  editStudio: (card?:InstalledCard)=>void;
  editCard: (card?: InstalledCard) => void;
  importCard: () => Promise<void>;
  exportCard: (id: string) => Promise<void>;
  connect: () => void;
  connectDirect?: () => void;
}

export const DeskContext = createContext<DeskContextValue | null>(null);
export function useDesk() {
  const ctx = useContext(DeskContext);
  if (!ctx) throw new Error('DeskContext is required');
  return ctx;
}

export function useDirtyGuard(dirty:boolean,resource?:unknown){
  const {registerDirty}=useDesk();
  const key=useRef(Symbol());
  useEffect(()=>{const token=key.current;registerDirty(token,dirty);return()=>registerDirty(token,false);},[dirty,registerDirty,resource]);
}
