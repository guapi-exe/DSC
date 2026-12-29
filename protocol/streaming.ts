/** Bundled extended-desktop sender. Follows a paired device's video mode;
 * from the paired device. Paths below remain only for legacy preference migration
 * and are never needed in the normal UI. */
export interface StreamingConfig {
  schemaVersion: 1; source: 'extended' | 'mirror'; displayId: string; transmitAudio: boolean; allowInput?: boolean;
  senderPath: string; pythonPath: string; serial: string; address: string;
  transport: 'auto' | 'usb' | 'wifi'; codec: 'auto' | 'ultra'; fps: number;
  profile: 'quality'|'balanced'|'fast'|'original'; autoStart: boolean;
}
export interface StreamingDependency { id: string; driverState?:string; repairable?:boolean; status: 'ready'|'missing'|'unknown'; message: string }
export interface StreamingBoardStatus {
  state: 'unknown'|'reachable'|'unreachable'|'error'; checkedAt: string|null;
  via: 'usb'|'wifi'|null; controlProtocol: 'usb-cli'|'CTL1'|'CTL2'|null;
  mode: 'usb'|'wifi'|null; brightness: number|null;
  profile: 'quality'|'balanced'|'fast'|'original'|null; fpsCap: number|null;
  hud: 'off'|'compact'|'detail'|null; transparency: number|null;
  connected: boolean|null; visible: boolean|null; frames: number|null;
  scanoutValid?:number|null; scanoutFailures?:number|null; scanoutRestores?:number|null; decoderErrors?:number|null; refineCommits?:number|null;
  contentFps: number|null; p95FrameMs: number|null; error: string|null;
}
export interface StreamingWorkspace {
  revision: number; config: StreamingConfig; savedConfig?: StreamingConfig; dependencies: StreamingDependency[];
  detected: { adbPath: string; pairingRoot: string };
  senderProcess: { state: 'stopped'|'running'|'exited'|'error'; owned: boolean;
    pid: number|null; startedAt: string|null; exitCode: number|null; error: string|null; cleanupPending: boolean };
  board: StreamingBoardStatus;
  readiness: {
    state: 'ready'|'setup-required'|'unavailable'|'device-required';
    canStart: boolean; message: string;
    action: null|'connect-device'|'connect-usb'|'enable-display'|'install-display'|'check-usb'|'check-display'|'repair-installation';
    selectedTransport: 'usb'|'wifi'|null;
  };
  panel?:{hz:number|null;fault:boolean|null;errors:number|null;interrupts:number|null;attempts:number|null;recovered:boolean|null}|null;
  supervisor?: { recoveries:number; routeChanges:number; retryInSeconds?:number|null; lastResponseSeconds?:number|null; failures?:number; manuallyStopped?:boolean };
  connection: {
    responses?:number; reconnects?:number; retryCount?:number; lastIssue?:string|null; slowFrames?:number;
    duplicateFrames?:number; decoderWaits?:number; lastFrameAgeMs?:number|null;
    state: 'idle'|'preparing'|'connecting'|'receiving'|'error';
    message: string; transport: 'usb'|'wifi'|null;
    /** Count increases only after a matching receiver acknowledgement. */
    framesAcknowledged: number|null; checkedAt: string|null;
    targetMbps?:number|null; videoMbps?:number|null; ultraActive?:boolean; rgb888Ready?:boolean;
    firstFrameMs?:number|null; frameP95Ms?:number|null; rgb888Displayed?:boolean;
    inputState?: 'disabled'|'connecting'|'active'|'unavailable';
    audioState?: 'off'|'unsupported'|'starting'|'sending'|'unavailable'; audioPackets?: number; audioDropped?: number;
    contentFps?:number;ackP95Ms?:number|null;captureBackend?:string|null;videoWidth?:number|null;videoHeight?:number|null;encoder?:string|null;
  };
  capabilities: { extendedDesktop: boolean; mirror: boolean; sources?: {id:string;label:string;extended?:boolean;autoStart?:boolean;virtual?:boolean}[]|null; input?:boolean;inputMessage?:string|null;rotation?:boolean; videoPetOverlay: false };
}
export type StreamingOption =
  | {option:'transport';value:'usb'|'wifi'}
  | {option:'profile';value:'quality'|'balanced'|'fast'|'original'}
  | {option:'fpsCap';value:30|45|60}
  | {option:'hud';value:'off'|'compact'|'detail'}
  | {option:'transparency';value:30|60|85};
/** All return StreamingWorkspace. Saving only writes local preferences.
 * get_streaming_workspace({config?:StreamingConfig}) — optional draft read-only preflight
 * save_streaming_config({config,expectedRevision})
 * start_streaming({config,expectedRevision}) — saves choices, prepares connection, switches mode, launches
 * stop_streaming() — only our owned child, then restores that device to cards
 * setup_streaming_display() — explicit known driver support setup; never downloads installers
 * refresh_streaming_status() — explicit board access, no periodic polling
 * set_streaming_option({option:StreamingOption,expectedRevision})
 */
