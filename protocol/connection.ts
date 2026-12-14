export interface DeviceCandidate { id:string; name:string; address:string; paired:boolean; runtimeVersion?:string; model?:string }
export interface KnownDevice { id:string; name:string; address:string; lastSeenAt?:string|null; connected:boolean }
export interface ConnectionWorkspace { known:KnownDevice[]; autoReconnect:boolean; discoveryEnabled:boolean }
export interface PairingChallenge { challengeId:string; expiresAt:string; deviceId:string; codeLength:number }
export interface DeviceConsoleStatus { available:boolean; reason?:string|null; transport:'lan'|'usb'; host?:string|null; tmuxAvailable:boolean; sessions:string[] }
export interface DeviceTerminalSession { sessionId:string; mode:'tmux'; name:string }
export interface DeviceTerminalOutput { data:string; encoding:'base64'; cursor:number; closed:boolean; truncated?:boolean }
