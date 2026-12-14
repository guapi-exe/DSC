use crate::{ai_integration as ai,app_settings::SettingsManager,model::Result};
use std::path::Path;
use tauri::State;

#[tauri::command]
pub fn get_ai_integration_workspace(settings:State<'_,SettingsManager>)->Result<ai::AiIntegrationWorkspace>{ai::get_ai_integration_workspace(&settings.data_dir)}
#[tauri::command]
pub fn validate_ai_skill(path:String)->Result<ai::AiSkillValidation>{ai::validate_ai_skill(Path::new(&path))}
#[tauri::command]
pub fn import_ai_skill(settings:State<'_,SettingsManager>,path:String,expected_revision:u64)->Result<ai::AiIntegrationWorkspace>{ai::import_ai_skill(&settings.data_dir,Path::new(&path),expected_revision)}
#[tauri::command]
pub fn read_ai_skill(settings:State<'_,SettingsManager>,id:String)->Result<ai::AiSkillDocument>{ai::read_ai_skill(&settings.data_dir,&id)}
#[tauri::command]
pub fn save_ai_skill(settings:State<'_,SettingsManager>,id:String,content:String,expected_sha256:String,expected_revision:u64)->Result<ai::AiIntegrationWorkspace>{ai::save_ai_skill(&settings.data_dir,&id,&content,&expected_sha256,expected_revision)}
#[tauri::command]
pub fn set_ai_skill_enabled(settings:State<'_,SettingsManager>,id:String,enabled:bool,expected_revision:u64)->Result<ai::AiIntegrationWorkspace>{ai::set_ai_skill_enabled(&settings.data_dir,&id,enabled,expected_revision)}
#[tauri::command]
pub fn remove_ai_skill(settings:State<'_,SettingsManager>,id:String,expected_revision:u64)->Result<ai::AiIntegrationWorkspace>{ai::remove_ai_skill(&settings.data_dir,&id,expected_revision)}
#[tauri::command]
pub fn export_ai_skill_template(parent_path:String)->Result<ai::AiExportResult>{ai::export_ai_skill_template(Path::new(&parent_path))}
#[tauri::command]
pub fn export_ai_mcp_config(path:String)->Result<ai::AiExportResult>{ai::export_ai_mcp_config(Path::new(&path))}
