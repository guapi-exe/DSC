/** DSC extension package v1. Documents are data; device cards retain the Lua sandbox. */
import type { DashboardBoard } from './workspace';
import type { CardManifest, CardScene } from './types';

export type ExtensionKind = 'desktop.page' | 'device.card';
export interface ExtensionPackageBase {
  schemaVersion: 1;
  id: string;
  name: string;
  version: string;
  description: string;
  icon?: string;
}
export type SidebarAnchor = 'overview' | 'cards' | 'streaming' | 'usage' | 'clock' | 'music' | 'notes' | 'printers' | 'device-status' | 'settings';
export interface SidebarEntry {
  after: SidebarAnchor;
  label: string;
  icon: 'LayoutDashboard' | 'Printer3D' | 'Activity' | 'ChartColumn' | 'Clock3' | 'Music' | 'StickyNote' | 'Monitor' | 'Grid2X2' | 'Network' | 'Gamepad2' | 'Blocks' | 'CircuitBoard' | 'Workflow';
  order?: number;
  shortcuts?: SidebarAnchor[];
}
export interface DesktopPageExtension extends ExtensionPackageBase {
  kind: 'desktop.page';
  sidebar?: SidebarEntry;
  page: DashboardBoard;
}
export interface DeviceCardExtension extends ExtensionPackageBase {
  kind: 'device.card';
  card: { manifest: CardManifest; source: string; modules?: Record<string, string> };
}
export type ExtensionPackage = DesktopPageExtension | DeviceCardExtension;
export interface InstalledExtension {
  package: ExtensionPackage;
  enabled: boolean;
  createdAt: string;
  updatedAt: string;
  origin: 'desktop' | 'mcp';
}
export interface ExtensionWorkspace {
  schemaVersion: 1;
  revision: number;
  extensions: InstalledExtension[];
}
export interface ExtensionHistoryEntry {
  snapshotId: string;
  capturedAt: string;
  name: string;
  version: string;
  kind: ExtensionKind;
  origin: 'desktop' | 'mcp';
  updatedAt: string;
}
/** Newest first; bounded to eight snapshots per package and the shared 8 MiB quota. */
export interface ExtensionHistory {
  id: string;
  revision: number;
  snapshots: ExtensionHistoryEntry[];
}
export interface ExtensionValidation {
  ok: boolean;
  errors: string[];
  warnings: string[];
  requiredCapabilities: string[];
}
export interface ExtensionPreview {
  ok: boolean;
  kind: ExtensionKind;
  validation: ExtensionValidation;
  sample: true;
  page?: DashboardBoard;
  scene?: CardScene;
  svg?: string;
}
export interface ExtensionCapability {
  id: string;
  label: string;
  target: 'desktop' | 'device';
  description: string;
}
export interface ExtensionCapabilities {
  schemaVersion: 1;
  packageKinds: ExtensionKind[];
  capabilities: ExtensionCapability[];
  limits: { maxPackages: number; maxPackageBytes: number; maxWorkspaceBytes: number };
}
export interface McpConnectionInfo {
  name: 'DSC';
  transport: 'stdio';
  protocolVersion: string;
  executable: string;
  args: string[];
  clientConfig: { mcpServers: { dsc: {
    command: string;
    args: string[];
    env?: { DSC_DATA_DIR?: string; T113_DESK_TEST_MODE?: string };
  } } };
}

/** Tauri commands. All writes carry the workspace revision returned by the last read. */
export interface ExtensionCommands {
  export_extension: { args: { id: string; path: string; expectedRevision: number }; result: void };
  get_extension_template: { args: { kind: ExtensionKind; id: string; name: string }; result: ExtensionPackage };
  get_extension_history: { args: { id: string }; result: ExtensionHistory };
  restore_extension: { args: { id: string; snapshotId: string; expectedRevision: number }; result: ExtensionWorkspace };
  get_extension_stamp: { args: {}; result: string };
  get_extension_workspace: { args: {}; result: ExtensionWorkspace };
  get_extension_capabilities: { args: {}; result: ExtensionCapabilities };
  validate_extension: { args: { extension: ExtensionPackage }; result: ExtensionValidation };
  preview_extension: { args: { extension: ExtensionPackage; theme?: 'light' | 'dark'; width?: number; height?: number }; result: ExtensionPreview };
  save_extension: { args: { extension: ExtensionPackage; expectedRevision: number }; result: ExtensionWorkspace };
  set_extension_enabled: { args: { id: string; enabled: boolean; expectedRevision: number }; result: ExtensionWorkspace };
  remove_extension: { args: { id: string; expectedRevision: number }; result: ExtensionWorkspace };
  get_mcp_connection_info: { args: {}; result: McpConnectionInfo };
}

// Device packages are authored and previewed by this registry. Installing into the local
// device-card library uses save_custom_card; deployment uses the existing explicit sync flow.
// Marking an extension enabled does not imply that a disconnected device has received it.
