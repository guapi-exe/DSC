/** Device-only companion. No PC overlay; credentials are write-only. */
export interface CompanionConfig {
  agentEnabled: boolean;
  deviceTools: boolean;
  memoryTools: boolean;
  maxRounds: number;
  name: string;
  enabled: boolean;
  position: 'bottom-left' | 'bottom-right' | 'top-left' | 'top-right';
  size: number;
  animation: boolean;
  showOnScreensaver: boolean;
  bubble: boolean;
  personality: string;
  memory: string;
  screenContext: boolean;
}
export interface CompanionAgentStatus {
  runtime:'cortico-native'; location:'device'; phase:string; round:number; maxRounds:number;
  toolCalls:number; queued:number; memoryEntries:number; memoryRevision:number;
  memoryAvailable:boolean; contextBytes:number; lastTool:string|null;
}
export interface CompanionMemory {
  schemaVersion:1; revision:number; entries:{key:string;value:string}[]; available:boolean; error:string|null;
}
export interface CompanionMessage { role: 'user' | 'assistant'; content: string; at: string }
export interface CompanionWorkspace {
  schemaVersion: 1;
  revision: number;
  config: CompanionConfig;
  status: {
    agent?: CompanionAgentStatus;
    state: 'idle' | 'thinking' | 'happy' | 'error';
    task: 'idle' | 'running' | 'done' | 'error' | 'cancelled';
    requestId: string | null;
    available: boolean;
    overlayAvailable: boolean;
    keyConfigured: boolean;
    error: string | null;
    bubble: string;
  };
  history: CompanionMessage[];
}
/** All endpoints require the existing device bearer token. All successes return workspace. */
export interface CompanionHttp {
  'GET /v1/companion/memory': {args:{}; result:CompanionMemory};
  'DELETE /v1/companion/memory': {args:{}; result:CompanionMemory};
  'GET /v1/companion': { args: {}; result: CompanionWorkspace };
  'PUT /v1/companion': { args: { config: CompanionConfig; expectedRevision: number }; result: CompanionWorkspace };
  'POST /v1/companion/message': { args: { text: string; expectedRevision: number }; result: CompanionWorkspace };
  'POST /v1/companion/cancel': { args: {}; result: CompanionWorkspace };
  'DELETE /v1/companion/history': { args: {}; result: CompanionWorkspace };
  'PUT /v1/companion/credential': { args: { apiKey: string }; result: CompanionWorkspace };
}
