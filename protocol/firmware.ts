/** Local firmware repository and signed catalogue contract. No implicit cloud service. */
export type FirmwareKind = 'device-runtime' | 'system-image';
export interface FirmwareFile { path: string; bytes: number; sha256: string }
export interface FirmwareManifest {
  schemaVersion: 1 | null;
  kind: FirmwareKind | null;
  targetModel: 't113-s3' | null;
  version: string | null;
  payloadMode: 'full' | 'delta' | null;
  baseVersion: string | null;
  archiveSha256: string;
  files: FirmwareFile[];
}
export interface FirmwarePackage {
  id: string; // Lowercase SHA256 of exact archive/image bytes.
  version: string | null;
  targetModel: string | null;
  kind: FirmwareKind;
  payloadMode: 'full' | 'delta' | 'legacy';
  baseVersion: string | null;
  archiveName: string;
  archiveBytes: number;
  unpackedBytes: number;
  fileCount: number;
  importedAt: string | null;
  integrity: 'verified'; // All bytes checked, not a publisher authenticity claim.
  authenticity: 'unsigned-local' | 'signed-catalog';
  encryptedCore?: boolean;
  installMode: 'staged-runtime' | 'export-only';
  warnings: string[];
}
export interface FirmwareSourceConfig {
  url: string | null; // HTTPS catalogue envelope. Null explicitly disables updates.
  publicKeyHex: string | null; // 32-byte Ed25519 public key, 64 hex characters.
  channel: string; // Default stable. Changes reset the local catalogue checkpoint.
}
export interface FirmwareRelease {
  releaseNotes?: string; rollback?: boolean;
  id: string; version: string; targetModel: 't113-s3'; kind: FirmwareKind;
  payloadMode: 'full' | 'delta'; baseVersion: string | null;
  archiveUrl: string; manifestUrl: string;
  archiveSha256: string; manifestSha256: string; archiveBytes: number;
}
export interface FirmwareCloudCheck {
  status: 'unconfigured' | 'not-checked' | 'verified' | 'stale' | 'error';
  checkedAt: string | null;
  issuedAt: string | null;
  expiresAt: string | null;
  catalogueSha256: string | null;
  releases: FirmwareRelease[];
  warning: string | null;
}
export interface FirmwareWorkspace {
  officialSources: FirmwareSourceConfig[]; // Native trust anchors, including both DSC hosts.
  updateId: string | null; // Pseudonymous identifier for the selected real screen.
  packages: FirmwarePackage[];
  source: FirmwareSourceConfig;
  cloud: FirmwareCloudCheck;
}
export interface FirmwareCapacity {
  supported: boolean;
  requiredBytes: number;
  availableBytes: number;
  reason: string | null;
}
export interface FirmwareExport { archivePath: string; manifestPath: string }

/** Rust host functions (Tauri registration belongs to the application layer):
 * get_firmware_workspace(root) -> FirmwareWorkspace
 * inspect_firmware_package(archivePath, manifestPath?) -> FirmwarePackage
 * import_firmware_package(root, archivePath, manifestPath?) -> FirmwarePackage
 * export_firmware_package(root, id, destination) -> FirmwareExport
 * save_firmware_source(root, config) -> FirmwareWorkspace
 * check_firmware_cloud(root) -> FirmwareCloudCheck
 * verified_archive(root,id) -> (FirmwarePackage, localArchivePath, FirmwareManifest)
 * evaluate_capacity(package, actualFreeBytes, actualRollbackBytes, installedVersion?) -> FirmwareCapacity
 *
 * A staged-runtime result is package eligibility only. Device capability, current
 * version, free space, staging, activation, health check and rollback must all be
 * checked by the updater. System images and legacy packages remain export-only.
 * Cloud checks verify catalogue metadata only; they never download or install.
 */


/** Device application updater, independent of boot Flash and whole-system images. */
export interface DeviceFirmwareCapabilities {
  available: boolean;
  reason: string | null;
  model: string | null;
  installedVersion: string | null;
  availableBytes: number;
  rollbackBytes: number;
  slotsSupported: boolean; // False for first version: no Flash A/B claim.
  rollbackSupported: boolean;
  persistent: boolean;
  protectedCore?: boolean | null;
  provisioned?: boolean | null;
  coreStorage?: string | null;
  storageKind: string | null; // volatile for a tmpfs/ramfs application root.
  requiredBytes: number | null; // Populated when packageId was supplied.
}
export interface FirmwareJob {
  jobId: string;
  packageId: string;
  targetDeviceId: string;
  targetAddress: string;
  state: 'queued' | 'verifying' | 'staging' | 'uploading' | 'verifying-device'
    | 'ready' | 'activating' | 'complete' | 'rolled-back' | 'failed'
    | 'unknown' | 'interrupted' | 'superseded';
  progress: number; // 0..100; ready=100 is staged, not activated.
  bytesSent: number;
  totalBytes: number;
  version: string | null;
  createdAt: string;
  updatedAt: string;
  message: string;
  activationRequested: boolean; // Durable one-shot latch; no automatic reactivation.
}
/** Tauri command names and JSON arguments:
 * get_firmware_workspace({})
 * inspect_firmware_package({archivePath, manifestPath?})
 * import_firmware_package({archivePath, manifestPath?})
 * export_firmware_package({packageId, destination})
 * save_firmware_source({config})
 * check_firmware_cloud({betaCode?}) // transient; never include a grant in the URL or saved settings.
 * download_firmware({releaseId, catalogueSha256, betaCode?})
 * get_device_firmware_status({packageId?}) -> DeviceFirmwareCapabilities
 * stage_device_firmware({packageId}) -> FirmwareJob immediately, upload runs in background
 * get_device_firmware_job({jobId}) -> FirmwareJob
 * activate_device_firmware({jobId}) -> FirmwareJob; only this requests a restart
 *
 * Device transfer: GET /v1/firmware; POST /v1/firmware/stage,
 * /chunk, /finish, /job, /activate. All authenticated with the paired token.
 * chunk contains {jobId,path,offset,data:hex}; <=8192 decoded bytes, response
 * must acknowledge {jobId,path,nextOffset}. Host never retries an ambiguous
 * activation request, only polls its job. Unknown results remain unknown.
 * First version accepts <=8MiB, <=64 nonempty files, delta only, and exact baseVersion
 * (same-version redeployment is supported). Allowed paths are bin/t113-desk
 * and cards/<valid-card-id>/{card.lua,manifest.json}. All others are rejected.
 */
