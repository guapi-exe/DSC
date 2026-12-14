use super::types::*;
use crate::model::Result;
use serde_json::{json, Value};
use std::time::Duration;

pub struct Http {
    client: reqwest::Client,
    base: url::Url,
    key: Option<String>,
    v2: bool,
}
impl Http {
    pub async fn new(p: &PrinterProfile, key: Option<String>) -> Result<Self> {
        let base = endpoint(p)?;
        let hosts = addresses(&base).await?;
        let client = reqwest::Client::builder()
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .connect_timeout(Duration::from_secs(3))
            .timeout(Duration::from_secs(7))
            .resolve_to_addrs(base.host_str().ok_or("缺少主机")?, &hosts)
            .build()
            .map_err(|_| "网络客户端初始化失败".to_string())?;
        Ok(Self {
            client,
            base,
            key,
            v2: false,
        })
    }
    async fn request(&self, path: &str, body: Option<Value>) -> Result<Value> {
        let url = self
            .base
            .join(path)
            .map_err(|_| "接口路径无效".to_string())?;
        let mut r = if body.is_some() {
            self.client.post(url)
        } else {
            self.client.get(url)
        };
        if let Some(key) = &self.key {
            r = r.header("X-Api-Key", key);
        }
        if self.v2 {
            r = r.header("X-OctoPrint-Api-Version", "2.0.0");
        }
        if let Some(body) = body {
            r = r.json(&body);
        }
        let mut reply = r
            .send()
            .await
            .map_err(|_| "打印机连接超时或不可用".to_string())?;
        let code = reply.status().as_u16();
        if !(200..300).contains(&code) {
            return Err(match code {
                401 | 403 => format!("打印机拒绝认证或权限不足（HTTP {code}）"),
                409 => "打印机当前状态不允许该操作（HTTP 409）".into(),
                _ => format!("打印机API返回HTTP {code}"),
            });
        }
        if code == 204 {
            return Ok(Value::Null);
        }
        if reply.content_length().is_some_and(|n| n > 1024 * 1024) {
            return Err("打印机响应超过1MiB".into());
        }
        let mut bytes = Vec::new();
        while let Some(chunk) = reply
            .chunk()
            .await
            .map_err(|_| "打印机响应中断".to_string())?
        {
            if bytes.len() + chunk.len() > 1024 * 1024 {
                return Err("打印机响应超过1MiB".into());
            }
            bytes.extend_from_slice(&chunk);
        }
        if bytes.is_empty() {
            return Ok(Value::Null);
        }
        let v: Value =
            serde_json::from_slice(&bytes).map_err(|_| "打印机返回无效JSON".to_string())?;
        if v.get("error").is_some_and(|e| e.is_object()) {
            return Err("打印机API拒绝请求".into());
        }
        Ok(v)
    }
    pub async fn status(&mut self, p: &PrinterProfile) -> Result<PrinterSnapshot> {
        if p.kind == PrinterKind::Moonraker {
            let v = self
                .request(
                    "printer/objects/query?webhooks&virtual_sdcard&print_stats&extruder&heater_bed",
                    None,
                )
                .await?;
            parse_moon(p, &v)
        } else {
            let version = self.request("api/version", None).await?;
            let server = version["server"].as_str().ok_or("OctoPrint版本响应无效")?;
            self.v2 = server
                .split('.')
                .next()
                .and_then(|n| n.parse::<u32>().ok())
                .is_some_and(|n| n >= 2);
            let job = self.request("api/job", None).await?;
            let printer = self.request("api/printer", None).await?;
            let mut snapshot = parse_octo(p, &job, &printer)?;
            snapshot.firmware = Some(format!(
                "OctoPrint {}",
                server.chars().take(64).collect::<String>()
            ));
            Ok(snapshot)
        }
    }
    pub async fn control(&mut self, p: &PrinterProfile, a: &PrinterAction) -> Result<()> {
        match p.kind {
            PrinterKind::Moonraker => {
                let path = match a {
                    PrinterAction::Pause => "printer/print/pause",
                    PrinterAction::Resume => "printer/print/resume",
                    PrinterAction::Cancel => "printer/print/cancel",
                    _ => return Err("Moonraker通用API未提供安全灯控能力".into()),
                };
                let r = self.request(path, Some(json!({}))).await?;
                if r.get("result").is_some_and(|v| v != "ok") {
                    return Err("Moonraker未接受控制请求".into());
                }
            }
            PrinterKind::Octoprint => {
                let body = match a {
                    PrinterAction::Pause => json!({"command":"pause","action":"pause"}),
                    PrinterAction::Resume => json!({"command":"pause","action":"resume"}),
                    PrinterAction::Cancel => json!({"command":"cancel"}),
                    _ => return Err("OctoPrint通用API无灯控支持".into()),
                };
                self.request("api/job", Some(body)).await?;
            }
            _ => return Err("适配器不匹配".into()),
        }
        Ok(())
    }
    pub async fn files(&mut self, p: &PrinterProfile) -> Result<PrinterFiles> {
        let v = if p.kind == PrinterKind::Moonraker {
            self.request("server/files/list?root=gcodes", None).await?
        } else {
            let version = self.request("api/version", None).await?;
            self.v2 = version["server"]
                .as_str()
                .and_then(|s| s.split('.').next())
                .and_then(|s| s.parse::<u32>().ok())
                .is_some_and(|n| n >= 2);
            self.request("api/files?recursive=true", None).await?
        };
        parse_files(p, &v)
    }
}
fn temp(v: &Value, actual: &str, target: &str) -> PrinterTemperature {
    PrinterTemperature {
        actual: num(&v[actual]).filter(|n| (-50.0..=1000.).contains(n)),
        target: nonnegative(&v[target]).filter(|n| *n <= 1000.),
    }
}
pub fn parse_moon(p: &PrinterProfile, v: &Value) -> Result<PrinterSnapshot> {
    let status = &v["result"]["status"];
    if !status.is_object() || status.as_object().is_some_and(|s| s.is_empty()) {
        return Err("Moonraker未返回Klipper状态".into());
    }
    let mut s = PrinterSnapshot::empty(&p.id);
    let ps = &status["print_stats"];
    let raw = ps["state"].as_str().unwrap_or("unknown");
    s.state = match raw {
        "standby" | "cancelled" => "idle",
        "printing" => "printing",
        "paused" => "paused",
        "complete" => "complete",
        "error" => "error",
        _ => "unknown",
    }
    .into();
    if status["webhooks"]["state"]
        .as_str()
        .is_some_and(|st| st != "ready")
    {
        s.state = "error".into();
        s.message = "Klipper未就绪".into();
    } else {
        s.message = "Moonraker本地状态".into();
    }
    s.job_name = text(&ps["filename"]);
    s.progress = nonnegative(&status["virtual_sdcard"]["progress"])
        .filter(|p| *p <= 1.)
        .map(|p| p * 100.);
    s.elapsed_seconds = nonnegative(&ps["print_duration"]);
    s.nozzle = temp(&status["extruder"], "temperature", "target");
    s.bed = temp(&status["heater_bed"], "temperature", "target");
    s.chamber = temp(&status["heater_generic chamber"], "temperature", "target");
    s.current_layer = ps["info"]["current_layer"].as_u64();
    s.total_layers = ps["info"]["total_layer"].as_u64();
    s.fresh();
    capabilities(p, &mut s, None);
    Ok(s)
}
pub fn parse_octo(p: &PrinterProfile, job: &Value, printer: &Value) -> Result<PrinterSnapshot> {
    let raw = job["state"]
        .as_str()
        .or_else(|| printer["state"]["text"].as_str())
        .ok_or("OctoPrint缺少状态字段")?;
    let flags = &printer["state"]["flags"];
    let mut s = PrinterSnapshot::empty(&p.id);
    s.state = if flags["error"] == true {
        "error"
    } else if flags["paused"] == true {
        "paused"
    } else if flags["printing"] == true {
        "printing"
    } else {
        match raw.to_ascii_lowercase().as_str() {
            "printing" => "printing",
            "paused" => "paused",
            "operational" | "ready" => "idle",
            "offline" | "offline after error" => "offline",
            "error" => "error",
            _ => "unknown",
        }
    }
    .into();
    s.message = if s.state == "unknown" {
        "OctoPrint正在过渡状态"
    } else {
        "OctoPrint本地状态"
    }
    .into();
    s.job_name = text(&job["job"]["file"]["display"]).or_else(|| text(&job["job"]["file"]["name"]));
    s.progress = nonnegative(&job["progress"]["completion"]).filter(|v| *v <= 100.);
    s.elapsed_seconds = nonnegative(&job["progress"]["printTime"]);
    s.remaining_seconds = nonnegative(&job["progress"]["printTimeLeft"]);
    let temperatures = printer.get("temperature").unwrap_or(&Value::Null);
    s.nozzle = temp(&temperatures["tool0"], "actual", "target");
    s.bed = temp(&temperatures["bed"], "actual", "target");
    s.chamber = temp(&temperatures["chamber"], "actual", "target");
    s.fresh();
    if s.state == "offline" {
        s.connection = "offline".into();
        s.stale = true;
    }
    capabilities(p, &mut s, None);
    Ok(s)
}
pub fn parse_files(p: &PrinterProfile, v: &Value) -> Result<PrinterFiles> {
    let mut out = vec![];
    if p.kind == PrinterKind::Moonraker {
        let list = v
            .get("result")
            .unwrap_or(v)
            .as_array()
            .ok_or("文件列表无效")?;
        for file in list.iter().take(1000) {
            add_file(&mut out, file, "", true);
        }
    } else {
        fn visit(v: &Value, prefix: &str, depth: usize, out: &mut Vec<PrinterFile>) {
            if depth > 12 || out.len() >= 1000 {
                return;
            }
            if let Some(list) = v.as_array() {
                for file in list {
                    if out.len() >= 1000 {
                        break;
                    }
                    if file["type"] == "folder" {
                        visit(&file["children"], prefix, depth + 1, out);
                    } else {
                        add_file(out, file, prefix, false);
                    }
                }
            }
        }
        if v["files"].is_array() {
            visit(&v["files"], "", 0, &mut out);
        } else if let Some(stores) = v.as_object() {
            for (name, storage) in stores {
                visit(&storage["files"], name, 0, &mut out);
            }
        } else {
            return Err("文件列表无效".into());
        }
    }
    Ok(PrinterFiles {
        supported: true,
        message: "只读文件列表；最多1000项，不提供远程启动或G-code执行".into(),
        files: out,
    })
}
fn add_file(out: &mut Vec<PrinterFile>, v: &Value, prefix: &str, moon: bool) {
    let Some(path) = text(&v["path"]).or_else(|| text(&v["name"])) else {
        return;
    };
    let name = text(&v["name"]).unwrap_or_else(|| path.rsplit('/').next().unwrap_or(&path).into());
    let modified = nonnegative(&v[if moon { "modified" } else { "date" }])
        .and_then(|t| chrono::DateTime::from_timestamp(t as i64, 0))
        .map(|t| t.to_rfc3339());
    out.push(PrinterFile {
        name,
        path: if prefix.is_empty() {
            path
        } else {
            format!("{prefix}/{path}")
        },
        size_bytes: v["size"].as_u64(),
        modified_at: modified,
    });
}
