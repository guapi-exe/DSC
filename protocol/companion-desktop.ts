import type { CompanionConfig, CompanionMemory, CompanionWorkspace } from './companion';

/** Desired settings live on this PC; remote status is only populated by a successful device response. */
export interface CompanionDesktopWorkspace {
  revision: number;
  desired: CompanionConfig;
  credentialConfigured: boolean;
  connected: boolean;
  supported: boolean;
  deviceAddress: string | null;
  remote: CompanionWorkspace | null;
  checkedAt: string | null;
  error: string | null;
}
export interface CompanionDesktopCommands {
  get_companion_memory: {args:{};result:CompanionMemory};
  clear_companion_memory: {args:{};result:CompanionMemory};
  get_companion_workspace: {args:{};result:CompanionDesktopWorkspace};
  save_companion_config: {args:{config:CompanionConfig;expectedRevision:number};result:CompanionDesktopWorkspace};
  set_companion_secret: {args:{secret:string;syncToDevice:boolean};result:CompanionDesktopWorkspace};
  sync_companion_config: {args:{expectedRevision:number;expectedDeviceRevision:number};result:CompanionDesktopWorkspace};
  refresh_companion: {args:{};result:CompanionDesktopWorkspace};
  send_companion_message: {args:{text:string;expectedDeviceRevision:number};result:CompanionDesktopWorkspace};
  cancel_companion_message: {args:{};result:CompanionDesktopWorkspace};
  clear_companion_history: {args:{};result:CompanionDesktopWorkspace};
}
