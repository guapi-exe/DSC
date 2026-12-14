/** LAN printer management v0.2. Credentials never appear in these response types. */
export type PrinterKind = 'bambu' | 'moonraker' | 'octoprint';
export type PrinterAction = 'pause' | 'resume' | 'cancel' | 'lightOn' | 'lightOff';
export interface PrinterProfile {
  id: string;
  name: string;
  kind: PrinterKind;
  address: string; // LAN host/IP (Bambu), or http(s) base URL (others)
  serial: string; // Bambu serial, empty for other adapters
  enabled: boolean;
  allowControl: boolean; // false by default; API also enforces this, not just the UI
  developerMode: boolean; // explicit user confirmation for applicable Bambu firmware
  pollIntervalSeconds: number; // 5..300
  certificateFingerprint: string; // SHA256 cert pin, Bambu only; empty until paired
}
export interface PrinterTemperature { actual: number | null; target: number | null }
/** The embedded status service provides these fields when reported by the device. */
export interface PrinterSpool {
  empty?: boolean;
  active?: boolean;
  color?: string; // #RRGGBB
  material?: string;
  remaining?: number; // percent, including a measured zero
}
export interface PrinterAms {
  id: number;
  humidity?: number; // 1..5, never a percentage
  humidityPercent?: number;
  slots: PrinterSpool[];
}
export interface PrinterSnapshot {
  id: string;
  connection: 'unconfigured' | 'connecting' | 'online' | 'offline' | 'error';
  state: 'unknown' | 'idle' | 'printing' | 'paused' | 'complete' | 'error' | 'offline';
  message: string;
  jobName: string | null;
  progress: number | null; // 0..100; unknown is null, not 0
  elapsedSeconds: number | null;
  remainingSeconds: number | null;
  nozzle: PrinterTemperature;
  bed: PrinterTemperature;
  chamber: PrinterTemperature;
  currentLayer: number | null;
  totalLayers: number | null;
  lightOn: boolean | null;
  ams?: PrinterAms[];
  issue?: string;
  taskId?: number;
  subtaskId?: number;
  plateIndex?: number;
  localTask?: boolean;
  startEpoch?: number;
  filamentGrams?: number;
  filamentMm?: number;
  controlAccess?: 'unknown' | 'available' | 'restricted' | 'signed-required';
  updatedAt: string | null; // last successful actual status payload
  lastAttemptAt: string | null;
  stale: boolean;
  capabilities: PrinterAction[];
  firmware: string | null;
}
export interface PrinterRecord { profile: PrinterProfile; status: PrinterSnapshot; secretConfigured: boolean }
export interface PrinterEvent {
  id: string; printerId: string; at: string;
  action: string; outcome: 'success' | 'sent' | 'rejected' | 'error'; message: string;
}
export interface PrinterWorkspace { printers: PrinterRecord[]; events: PrinterEvent[] }
export interface PrinterFile { name: string; path: string; sizeBytes: number | null; modifiedAt: string | null }
export interface PrinterFiles { supported: boolean; message: string; files: PrinterFile[] }
export interface PrinterCommandResult {
  accepted: boolean; confirmed: boolean; message: string;
  snapshot: PrinterSnapshot;
}
export interface PrinterCertificate {
  address: string; fingerprint: string; subject: string;
  message: string;
}

/* Tauri commands (responses camelCase):
 * get_printer_workspace() -> PrinterWorkspace
 * save_printer({profile:PrinterProfile,secret?:string}) -> PrinterWorkspace
 *   New blank id generates a local id. Omitted secret preserves existing credentials on the same identity.
 *   An empty secret clears credentials. The backend owns the Bambu certificate fingerprint.
 * remove_printer({id}) -> PrinterWorkspace
 * refresh_printers({id?:string}) -> PrinterWorkspace
 * probe_printer_certificate({address:string}) -> PrinterCertificate
 *   TLS-only diagnostic. Normal Bambu connections automatically persist the first fingerprint before MQTT authentication.
 * printer_command({id,action:PrinterAction,confirmed?:boolean}) -> PrinterCommandResult
 *   cancel requires confirmed=true; all require allowControl and applicable current capability.
 * get_printer_files({id}) -> PrinterFiles (read-only; unsupported never fabricates files)
 * Automatic polling only for saved enabled profiles; no automatic subnet scanning.
 * Bambu uses verified TLS pin, access code and serial topic. Developer mode/firmware limitations
 * are shown; unsupported access is not bypassed. Publish is 'sent', not proof of completion.
 * All physical control stays user-triggered. Test fixtures are isolated, labeled and never default.
 */

/** User-triggered IPv4 LAN advertisements; candidates are not authenticated devices. */
export interface PrinterDiscoveryCandidate {
  id: string; kind: PrinterKind; name: string; address: string;
  serial: string; model: string; source: 'ssdp' | 'mdns';
}
export interface PrinterDiscoveryResult {
  scanId: string; candidates: PrinterDiscoveryCandidate[];
  cancelled: boolean; warnings: string[];
}

export type PrinterAdjustment = 'speed' | 'fanPart' | 'fanAux' | 'fanChamber';
export interface LocalPrinterSnapshot {
  pendingId?: string;
  available: boolean;
  scanning: boolean;
  error: string;
  revision: number;
  printers: Array<{
    profile: Pick<PrinterProfile, 'id' | 'name' | 'kind' | 'address' | 'serial' | 'allowControl'>;
    secretConfigured: boolean;
    status: Omit<PrinterSnapshot, 'id' | 'firmware' | 'lastAttemptAt' | 'elapsedSeconds' | 'capabilities'> & {
      capabilities: Array<PrinterAction | PrinterAdjustment>;
      speed?: 1 | 2 | 3 | 4;
      speedPercent?: number;
      signalDbm?: number;
      /** Normalized percent. An omitted fan is unknown, not stopped. */
      fanPart?: number;
      fanAux?: number;
      fanChamber?: number;
    };
  }>;
  candidates: Array<Pick<PrinterDiscoveryCandidate, 'id' | 'name' | 'kind' | 'address' | 'serial'>>;
}
/** Internal context of the built-in card. Cloud login stays inside the native editor. */
export interface PrinterCardSnapshot extends LocalPrinterSnapshot {
  media?: { id: string; kind: 'camera' | 'cover'; ready: boolean; frame: number; message: string };
  cloud?: {
    available: boolean; loggedIn: boolean; remembered: boolean; global: boolean;
    blocked: boolean; limited: boolean; live: boolean; busy: boolean; message: string;
    devices: Array<{
      profile: LocalPrinterSnapshot['printers'][number]['profile'] & { source: 'cloud' };
      status: LocalPrinterSnapshot['printers'][number]['status'];
    }>;
  };
}
export type LocalPrinterAction =
  | { type: 'scan' | 'manual.open' | 'cloud.open' }
  | { type: 'camera.play' | 'camera.stop'; printerId: string }
  | { type: 'pair.open'; candidateId: string }
  | { type: 'edit.open' | 'refresh' | 'remove'; printerId: string }
  | { type: Exclude<PrinterAction, 'cancel'>; printerId: string }
  | { type: 'cancel'; printerId: string; confirmed: true; jobName?: string }
  | { type: 'speed'; printerId: string; confirmed: true; jobName: string; target: 1 | 2 | 3 | 4 }
  | { type: Exclude<PrinterAdjustment, 'speed'>; printerId: string; confirmed: true; jobName: string; target: 0 | 25 | 50 | 75 | 100 };
// discover_printers({scanId,timeoutMs?:number}) -> PrinterDiscoveryResult
// timeout defaults to 6000 ms, accepted range 1000..15000. One active scan.
// cancel_printer_discovery({scanId}) -> boolean. Cancellation retains partial results.
// scanId: 1..64 ASCII letters, digits, '_' or '-'. Never reuse while pending.
