import type { McpConnectionInfo } from './extensions';

/** DSC's local catalog. Enabling a skill does not edit another AI client's settings. */
export interface AiSkillValidation {
  ok: boolean;
  errors: string[];
  warnings: string[];
}
export interface AiSkillEntry {
  id: string;
  name: string;
  description: string;
  /** Explicitly selected local directory; never synced to a device. */
  path: string;
  enabled: boolean;
  updatedAt: string;
  validation: AiSkillValidation;
}
export interface AiSkillFile { path: string; content: string }
export interface AiSkillTemplate { name: string; files: AiSkillFile[] }
export interface AiSkillDocument { entry: AiSkillEntry; content: string; sha256: string }
export interface AiIntegrationWorkspace {
  schemaVersion: 1;
  revision: number;
  mcp: McpConnectionInfo;
  skills: AiSkillEntry[];
  template: AiSkillTemplate;
}
export interface AiExportResult { path: string; files: string[] }
export interface AiIntegrationCommands {
  get_ai_integration_workspace: { args: {}; result: AiIntegrationWorkspace };
  validate_ai_skill: { args: { path: string }; result: AiSkillValidation };
  import_ai_skill: { args: { path: string; expectedRevision: number }; result: AiIntegrationWorkspace };
  read_ai_skill: { args: { id: string }; result: AiSkillDocument };
  save_ai_skill: { args: { id: string; content: string; expectedSha256: string; expectedRevision: number }; result: AiIntegrationWorkspace };
  set_ai_skill_enabled: { args: { id: string; enabled: boolean; expectedRevision: number }; result: AiIntegrationWorkspace };
  remove_ai_skill: { args: { id: string; expectedRevision: number }; result: AiIntegrationWorkspace };
  export_ai_skill_template: { args: { parentPath: string }; result: AiExportResult };
  export_ai_mcp_config: { args: { path: string }; result: AiExportResult };
}
