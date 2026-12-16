//! Minimal bounded MQTT 3.1.1 client over pinned TLS. No credentials are sent by probe().
use super::types::*;
use crate::model::Result;
use rustls::{
    client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier},
    pki_types::{CertificateDer, ServerName, UnixTime},
    ClientConfig, ClientConnection, DigitallySignedStruct, SignatureScheme, StreamOwned,
};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    io::{Read, Write},
    net::{SocketAddr, TcpStream},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    time::{Duration, Instant},
};
const LIMIT: usize = 512 * 1024;
// Some Bambu firmware sends X.509 v1. webpki's handshake verifier insists on
// v3 even though it only needs SubjectPublicKeyInfo for this operation. Build
// a parsing-only v3 view of a strictly bounded v1 certificate. Never use this
// view for the fingerprint, certificate identity, or certificate-chain checks.
// The public key and signed TLS handshake bytes remain unchanged, and webpki
// still performs the actual cryptographic handshake-signature verification.
fn der_item<'a>(input: &mut &'a [u8], tag: u8) -> Option<&'a [u8]> {
    if input.first().copied()? != tag {
        return None;
    }
    let first = *input.get(1)?;
    let mut header = 2;
    let length = if first < 128 {
        first as usize
    } else {
        let n = (first & 127) as usize;
        if n == 0 || n > 3 || *input.get(2)? == 0 {
            return None;
        }
        let mut length = 0usize;
        for byte in input.get(2..2 + n)? {
            length = (length << 8) | *byte as usize;
        }
        if length < 128 {
            return None;
        }
        header += n;
        length
    };
    let value = input.get(header..header.checked_add(length)?)?;
    *input = input.get(header + length..)?;
    Some(value)
}
fn der_sequence(value: &[u8]) -> Vec<u8> {
    let mut out = vec![0x30];
    if value.len() < 128 {
        out.push(value.len() as u8);
    } else {
        let bytes = value.len().to_be_bytes();
        let start = bytes.iter().position(|b| *b != 0).unwrap();
        out.push(0x80 | (bytes.len() - start) as u8);
        out.extend_from_slice(&bytes[start..]);
    }
    out.extend_from_slice(value);
    out
}
fn legacy_signature_view(cert: &CertificateDer<'_>) -> Option<CertificateDer<'static>> {
    if cert.len() > 64 * 1024 {
        return None;
    }
    let mut outer = cert.as_ref();
    let mut content = der_item(&mut outer, 0x30)?;
    if !outer.is_empty() {
        return None;
    }
    let tbs = der_item(&mut content, 0x30)?;
    let suffix = content;
    der_item(&mut content, 0x30)?;
    der_item(&mut content, 0x03)?;
    if !content.is_empty() {
        return None;
    }
    let mut fields = tbs;
    // A missing version is the DER encoding of v1. Do not rewrite any explicit
    // version or certificates with v2 unique IDs / v3 extensions.
    der_item(&mut fields, 0x02)?;
    for _ in 0..5 {
        der_item(&mut fields, 0x30)?;
    }
    if !fields.is_empty() {
        return None;
    }
    let mut versioned = vec![0xa0, 3, 2, 1, 2];
    versioned.extend_from_slice(tbs);
    let mut content = der_sequence(&versioned);
    content.extend_from_slice(suffix);
    Some(CertificateDer::from(der_sequence(&content)))
}
#[derive(Debug)]
struct PinVerifier {
    pin: Option<String>,
    seen: Arc<Mutex<Option<String>>>,
    algorithms: rustls::crypto::WebPkiSupportedAlgorithms,
}
impl ServerCertVerifier for PinVerifier {
    fn verify_server_cert(
        &self,
        cert: &CertificateDer<'_>,
        _: &[CertificateDer<'_>],
        _: &ServerName<'_>,
        _: &[u8],
        _: UnixTime,
    ) -> std::result::Result<ServerCertVerified, rustls::Error> {
        let fingerprint = format!("{:x}", Sha256::digest(cert.as_ref()));
        if let Ok(mut seen) = self.seen.lock() {
            *seen = Some(fingerprint.clone());
        }
        if self.pin.as_ref().is_some_and(|p| p != &fingerprint) {
            return Err(rustls::Error::General(
                "certificate fingerprint changed".into(),
            ));
        }
        Ok(ServerCertVerified::assertion())
    }
    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> std::result::Result<HandshakeSignatureValid, rustls::Error> {
        let view = legacy_signature_view(cert);
        rustls::crypto::verify_tls12_signature(
            message,
            view.as_ref().unwrap_or(cert),
            dss,
            &self.algorithms,
        )
    }
    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> std::result::Result<HandshakeSignatureValid, rustls::Error> {
        let view = legacy_signature_view(cert);
        rustls::crypto::verify_tls13_signature(
            message,
            view.as_ref().unwrap_or(cert),
            dss,
            &self.algorithms,
        )
    }
    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.algorithms.supported_schemes()
    }
}
#[derive(Debug)]
struct DeadlineSocket {
    socket: TcpStream,
    deadline: Instant,
}
impl DeadlineSocket {
    fn remaining(&self) -> std::io::Result<Duration> {
        let duration = self.deadline.saturating_duration_since(Instant::now());
        if duration.is_zero() {
            Err(std::io::Error::new(
                std::io::ErrorKind::TimedOut,
                "operation deadline",
            ))
        } else {
            Ok(duration.min(Duration::from_secs(3)))
        }
    }
}
impl Read for DeadlineSocket {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        self.socket.set_read_timeout(Some(self.remaining()?))?;
        self.socket.read(buf)
    }
}
impl Write for DeadlineSocket {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.socket.set_write_timeout(Some(self.remaining()?))?;
        self.socket.write(buf)
    }
    fn flush(&mut self) -> std::io::Result<()> {
        self.socket.flush()
    }
}
type Tls = StreamOwned<ClientConnection, DeadlineSocket>;
struct DeadlineIo<'a, T> {
    io: &'a mut T,
    deadline: Instant,
}
impl<T: Read> Read for DeadlineIo<'_, T> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        if Instant::now() >= self.deadline {
            return Err(std::io::Error::new(
                std::io::ErrorKind::TimedOut,
                "operation deadline",
            ));
        }
        self.io.read(buf)
    }
}
impl<T: Write> Write for DeadlineIo<'_, T> {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        if Instant::now() >= self.deadline {
            return Err(std::io::Error::new(
                std::io::ErrorKind::TimedOut,
                "operation deadline",
            ));
        }
        self.io.write(buf)
    }
    fn flush(&mut self) -> std::io::Result<()> {
        self.io.flush()
    }
}
fn tls(host: &str, addr: SocketAddr, pin: Option<String>) -> Result<(Tls, String)> {
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let seen = Arc::new(Mutex::new(None));
    let verifier = PinVerifier {
        pin,
        seen: seen.clone(),
        algorithms: provider.signature_verification_algorithms,
    };
    let config = ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .map_err(|_| "TLS版本配置错误".to_string())?
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(verifier))
        .with_no_client_auth();
    let name = ServerName::try_from(host.to_owned()).map_err(|_| "TLS主机名无效".to_string())?;
    let mut conn =
        ClientConnection::new(Arc::new(config), name).map_err(|_| "TLS初始化失败".to_string())?;
    let socket = TcpStream::connect_timeout(&addr, Duration::from_secs(3))
        .map_err(|_| "打印机MQTT端口无法连接".to_string())?;
    let mut socket = DeadlineSocket {
        socket,
        deadline: Instant::now() + Duration::from_secs(8),
    };
    let start = Instant::now();
    while conn.is_handshaking() {
        if start.elapsed() > Duration::from_secs(8) {
            return Err("TLS握手超时".into());
        }
        conn.complete_io(&mut DeadlineIo {
            io: &mut socket,
            deadline: start + Duration::from_secs(8),
        })
        .map_err(|_error| {
            #[cfg(test)]
            eprintln!("TLS diagnostic: {_error:?}");
            "TLS握手或证书指纹验证失败；未发送凭据".to_string()
        })?;
    }
    let fingerprint = seen
        .lock()
        .map_err(|_| "证书读取失败")?
        .clone()
        .ok_or("服务未提供证书")?;
    socket.deadline = Instant::now() + Duration::from_secs(10);
    Ok((StreamOwned::new(conn, socket), fingerprint))
}
pub async fn probe(address: String) -> Result<PrinterCertificate> {
    let p = PrinterProfile {
        id: String::new(),
        name: "probe".into(),
        kind: PrinterKind::Bambu,
        address,
        serial: String::new(),
        enabled: false,
        allow_control: false,
        developer_mode: false,
        poll_interval_seconds: 30,
        certificate_fingerprint: String::new(),
    };
    let url = endpoint(&p)?;
    let addr = addresses(&url).await?[0];
    let host = url
        .host_str()
        .ok_or("缺少主机")?
        .trim_matches(['[', ']'])
        .to_string();
    let address = url.to_string().trim_end_matches('/').to_string();
    let fingerprint = tauri::async_runtime::spawn_blocking(move || {
        let (mut stream, fingerprint) = tls(&host, addr, None)?;
        stream.conn.send_close_notify();
        let _ = stream.flush();
        Ok::<_, String>(fingerprint)
    })
    .await
    .map_err(|_| "证书探测任务失败".to_string())??;
    Ok(PrinterCertificate{address,fingerprint,subject:String::new(),message:"已识别打印机证书，连接时自动保存；后续连接匹配此证书。".into()})
}
pub(super) fn utf8(out: &mut Vec<u8>, text: &str) -> Result<()> {
    if text.len() > 65535 {
        return Err("MQTT字符串过长".into());
    }
    out.extend_from_slice(&(text.len() as u16).to_be_bytes());
    out.extend_from_slice(text.as_bytes());
    Ok(())
}
pub(super) fn packet(stream: &mut impl Write, header: u8, body: &[u8]) -> Result<()> {
    if body.len() > LIMIT {
        return Err("MQTT消息过大".into());
    }
    let mut bytes = vec![header];
    let mut remaining = body.len();
    loop {
        let mut b = (remaining % 128) as u8;
        remaining /= 128;
        if remaining > 0 {
            b |= 128;
        }
        bytes.push(b);
        if remaining == 0 {
            break;
        }
    }
    bytes.extend_from_slice(body);
    stream
        .write_all(&bytes)
        .and_then(|_| stream.flush())
        .map_err(|_| "MQTT消息传输中断".into())
}
fn read_packet(stream: &mut impl Read) -> Result<(u8, Vec<u8>)> {
    let mut b = [0u8; 1];
    stream
        .read_exact(&mut b)
        .map_err(|_| "MQTT等待消息超时或连接中断".to_string())?;
    let header = b[0];
    let mut length = 0usize;
    let mut multiplier = 1;
    for i in 0..4 {
        stream
            .read_exact(&mut b)
            .map_err(|_| "MQTT包头中断".to_string())?;
        length += (b[0] & 127) as usize * multiplier;
        if length > LIMIT {
            return Err("MQTT响应超过512KiB".into());
        }
        if b[0] & 128 == 0 {
            let mut body = vec![0; length];
            stream
                .read_exact(&mut body)
                .map_err(|_| "MQTT响应截断".to_string())?;
            return Ok((header, body));
        }
        if i == 3 {
            return Err("MQTT长度字段无效".into());
        }
        multiplier *= 128;
    }
    Err("MQTT无效包".into())
}
struct Session {
    stream: Tls,
    serial: String,
    raw: Value,
    deadline: Instant,
}
impl Session {
    fn connect(
        host: &str,
        addr: SocketAddr,
        p: &PrinterProfile,
        secret: &str,
        raw: Value,
    ) -> Result<Self> {
        if p.certificate_fingerprint.is_empty() {
            return Err("Bambu证书未配对".into());
        }
        let (stream, _) = tls(host, addr, Some(p.certificate_fingerprint.clone()))?;
        let mut this = Self {
            stream,
            serial: p.serial.clone(),
            raw,
            deadline: Instant::now() + Duration::from_secs(10),
        };
        let mut body = vec![];
        utf8(&mut body, "MQTT")?;
        body.extend([4, 0xC2, 0, 30]);
        utf8(
            &mut body,
            &format!("t113-{}", crate::model::now().replace(':', "")),
        )?;
        utf8(&mut body, "bblp")?;
        utf8(&mut body, secret)?;
        packet(&mut this.stream, 0x10, &body)?;
        let (h, ack) = this.next()?;
        if h != 0x20 || ack.len() != 2 || ack[1] != 0 {
            return Err("Bambu拒绝MQTT认证；检查访问码与LAN/Developer Mode".into());
        }
        let mut sub = vec![0, 1];
        utf8(&mut sub, &format!("device/{}/report", p.serial))?;
        sub.push(0);
        packet(&mut this.stream, 0x82, &sub)?;
        let mut accepted = false;
        for _ in 0..16 {
            let (h, b) = this.next()?;
            if h == 0x90 && b.len() >= 3 && b[..2] == [0, 1] {
                if b[2] == 0x80 {
                    return Err("Bambu拒绝状态订阅".into());
                }
                accepted = true;
                break;
            }
            this.ingest(h, &b)?;
        }
        if !accepted {
            return Err("Bambu订阅未确认".into());
        }
        Ok(this)
    }
    fn next(&mut self) -> Result<(u8, Vec<u8>)> {
        let remaining = self.deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return Err("MQTT状态等待超时".into());
        }
        self.stream.sock.deadline = self.deadline;
        read_packet(&mut DeadlineIo {
            io: &mut self.stream,
            deadline: self.deadline,
        })
    }
    fn publish(&mut self, payload: &Value, id: Option<u16>) -> Result<()> {
        let mut body = vec![];
        utf8(&mut body, &format!("device/{}/request", self.serial))?;
        if let Some(id) = id {
            body.extend(id.to_be_bytes());
        }
        body.extend(serde_json::to_vec(payload).map_err(|_| "MQTT编码失败".to_string())?);
        packet(
            &mut self.stream,
            if id.is_some() { 0x32 } else { 0x30 },
            &body,
        )
    }
    fn ingest(&mut self, h: u8, body: &[u8]) -> Result<Option<Value>> {
        if h >> 4 != 3 {
            return Ok(None);
        }
        if body.len() < 2 {
            return Err("MQTT publish截断".into());
        }
        let n = u16::from_be_bytes([body[0], body[1]]) as usize;
        if body.len() < 2 + n {
            return Err("MQTT主题截断".into());
        }
        let topic = std::str::from_utf8(&body[2..2 + n]).map_err(|_| "MQTT主题无效".to_string())?;
        let qos = (h >> 1) & 3;
        let mut pos = 2 + n;
        if qos == 1 {
            if body.len() < pos + 2 {
                return Err("MQTT消息ID截断".into());
            }
            packet(&mut self.stream, 0x40, &body[pos..pos + 2])?;
            pos += 2;
        } else if qos > 1 {
            return Err("不支持的MQTT QoS".into());
        }
        if topic != format!("device/{}/report", self.serial) {
            return Ok(None);
        }
        let v: Value =
            serde_json::from_slice(&body[pos..]).map_err(|_| "Bambu报告JSON无效".to_string())?;
        if let Some(print) = v.get("print").filter(|p| p.is_object()) {
            if print["command"] == "push_status"
                || print.get("gcode_state").is_some()
                || print.get("fun").is_some()
                || print.get("flag3").is_some()
            {
                if print["msg"] == 0 {
                    self.raw = Value::Null;
                }
                merge(&mut self.raw, print);
            }
        }
        Ok(Some(v))
    }
    fn status(&mut self, p: &PrinterProfile) -> Result<PrinterSnapshot> {
        self.publish(
            &json!({"pushing":{"sequence_id":"0","command":"pushall"}}),
            None,
        )?;
        for _ in 0..64 {
            let (h, b) = self.next()?;
            if let Some(v) = self.ingest(h, &b)? {
                if v["print"].get("gcode_state").is_some() {
                    return Ok(parse(p, &self.raw));
                }
            }
        }
        Err("Bambu未返回实际打印状态".into())
    }
    fn command(
        &mut self,
        p: &PrinterProfile,
        a: &PrinterAction,
        confirmed: bool,
        cancelled: Option<&AtomicBool>,
    ) -> Result<PrinterCommandResult> {
        let mut s = self.status(p)?;
        authorize(p, &s, a, confirmed)?;
        if cancelled.is_some_and(|c| c.load(Ordering::Acquire)) {
            return Err("配置已更新，未发送物理控制".into());
        }
        self.deadline = Instant::now() + Duration::from_secs(8);
        let sequence = format!("{}", chrono::Utc::now().timestamp_micros());
        let payload = command_payload(a, &sequence);
        self.publish(&payload, Some(2))?;
        let mut puback = false;
        let mut device_ack = false;
        for _ in 0..64 {
            let (h, b) = match self.next() {
                Ok(p) => p,
                Err(_) => break,
            };
            if h == 0x40 && b == [0, 2] {
                puback = true;
                continue;
            }
            if let Some(v) = self.ingest(h, &b)? {
                let section = if matches!(a, PrinterAction::LightOn | PrinterAction::LightOff) {
                    "system"
                } else {
                    "print"
                };
                let reply = &v[section];
                if reply["sequence_id"].as_str() == Some(&sequence)
                    && reply["command"] == payload[section]["command"]
                {
                    if let Some(result) = reply["result"].as_str() {
                        if !["success", "ok"].contains(&result.to_ascii_lowercase().as_str()) {
                            return Ok(PrinterCommandResult {
                                accepted: false,
                                confirmed: false,
                                message: "打印机拒绝命令；检查屏幕和Developer Mode，未绕过认证"
                                    .into(),
                                snapshot: s,
                            });
                        }
                        device_ack = true;
                    }
                }
                let has_observation =
                    if matches!(a, PrinterAction::LightOn | PrinterAction::LightOff) {
                        v["print"].get("lights_report").is_some()
                    } else {
                        v["print"].get("gcode_state").is_some()
                    };
                if has_observation {
                    s = parse(p, &self.raw);
                    if observed(a, &s) {
                        return Ok(PrinterCommandResult {
                            accepted: true,
                            confirmed: true,
                            message: "收到命令后的打印机状态，已确认目标状态".into(),
                            snapshot: s,
                        });
                    }
                }
            }
        }
        s.capabilities.clear();
        Ok(PrinterCommandResult {
            accepted: puback || device_ack,
            confirmed: false,
            message: if puback || device_ack {
                "命令已被传输端接受，尚未由打印机状态确认；请查看打印机"
            } else {
                "消息已写入连接但未收到确认，结果未知；请勿自动重试"
            }
            .into(),
            snapshot: s,
        })
    }
}
impl Drop for Session {
    fn drop(&mut self) {
        let _ = packet(&mut self.stream, 0xE0, &[]);
    }
}
pub async fn poll(
    p: PrinterProfile,
    key: String,
    raw: Value,
    action: Option<(PrinterAction, bool)>,
    cancelled: Option<Arc<AtomicBool>>,
) -> Result<(PrinterSnapshot, Value, Option<PrinterCommandResult>)> {
    let url = endpoint(&p)?;
    let addr = addresses(&url).await?[0];
    let host = url
        .host_str()
        .ok_or("缺少主机")?
        .trim_matches(['[', ']'])
        .to_string();
    tauri::async_runtime::spawn_blocking(move || {
        let mut session = Session::connect(&host, addr, &p, &key, raw)?;
        if let Some((a, confirmed)) = action {
            let result = session.command(&p, &a, confirmed, cancelled.as_deref())?;
            Ok((result.snapshot.clone(), session.raw.clone(), Some(result)))
        } else {
            let snapshot = session.status(&p)?;
            Ok((snapshot, session.raw.clone(), None))
        }
    })
    .await
    .map_err(|_| "MQTT任务失败".to_string())?
}
pub fn command_payload(a: &PrinterAction, seq: &str) -> Value {
    match a {
        PrinterAction::LightOn | PrinterAction::LightOff => {
            json!({"system":{"sequence_id":seq,"command":"ledctrl","led_node":"chamber_light","led_mode":if *a==PrinterAction::LightOn{"on"}else{"off"},"led_on_time":500,"led_off_time":500,"loop_times":0,"interval_time":0}})
        }
        _ => {
            json!({"print":{"sequence_id":seq,"command":match a{PrinterAction::Pause=>"pause",PrinterAction::Resume=>"resume",_=>"stop"},"param":""}})
        }
    }
}
pub fn parse(p: &PrinterProfile, raw: &Value) -> PrinterSnapshot {
    let mut s = PrinterSnapshot::empty(&p.id);
    s.state = match raw["gcode_state"].as_str().unwrap_or("") {
        "IDLE" => "idle",
        "RUNNING" => "printing",
        "PAUSE" => "paused",
        "FINISH" => "complete",
        "FAILED" => "error",
        _ => "unknown",
    }
    .into();
    s.message = "Bambu LAN状态；固件与机型可能限制字段".into();
    s.job_name = text(&raw["subtask_name"]).or_else(|| text(&raw["gcode_file"]));
    s.progress = nonnegative(&raw["mc_percent"]).filter(|v| *v <= 100.);
    s.remaining_seconds = nonnegative(&raw["mc_remaining_time"]).map(|n| n * 60.);
    s.nozzle = PrinterTemperature {
        actual: num(&raw["nozzle_temper"]),
        target: nonnegative(&raw["nozzle_target_temper"]),
    };
    s.bed = PrinterTemperature {
        actual: num(&raw["bed_temper"]),
        target: nonnegative(&raw["bed_target_temper"]),
    };
    s.chamber = PrinterTemperature {
        actual: num(&raw["chamber_temper"]),
        target: None,
    };
    s.current_layer = raw["layer_num"].as_u64();
    s.total_layers = raw["total_layer_num"].as_u64();
    s.light_on = raw["lights_report"]
        .as_array()
        .and_then(|list| list.iter().find(|v| v["node"] == "chamber_light"))
        .and_then(|l| match l["mode"].as_str() {
            Some("on") => Some(true),
            Some("off") => Some(false),
            _ => None,
        });
    let (control_access, developer_mode) = control_access(raw);
    s.control_access = control_access.into();
    s.fresh();
    capabilities(p, &mut s, developer_mode);
    s
}

fn parse_fun(value: &Value) -> Option<u64> {
    match value {
        Value::String(value) if !value.trim().is_empty() => {
            let value = value.trim();
            let hex = value.strip_prefix("0x").or_else(|| value.strip_prefix("0X")).unwrap_or(value);
            hex.bytes().all(|b| b.is_ascii_hexdigit()).then(|| u64::from_str_radix(hex, 16).ok()).flatten()
        }
        Value::Number(value) => value.as_u64(),
        _ => None,
    }
}

fn parse_flag3(value: &Value) -> Option<u64> {
    match value {
        Value::Number(value) => value.as_u64(),
        Value::String(value) if !value.trim().is_empty() => {
            let value = value.trim();
            if let Some(hex) = value.strip_prefix("0x").or_else(|| value.strip_prefix("0X")) {
                u64::from_str_radix(hex, 16).ok()
            } else {
                value.parse().ok()
            }
        }
        _ => None,
    }
}

fn control_access(raw: &Value) -> (&'static str, Option<bool>) {
    let fun = raw.get("fun");
    let empty_fun = fun.is_none_or(|value| value.is_null() || value.as_str().is_some_and(|s| s.trim().is_empty()));
    if let Some(flags) = fun.and_then(parse_fun) {
        return if flags & 0x20000000 != 0 {
            ("signed-required", Some(false))
        } else {
            ("available", Some(true))
        };
    }
    if !empty_fun {
        return ("unknown", None);
    }

    // Newer A1-family firmware may omit `fun` and report authorization mode
    // in flag3 bit 16. Keep this latched value through partial MQTT snapshots.
    match raw.get("flag3").and_then(parse_flag3) {
        Some(flags) if flags & 0x10000 != 0 => ("signed-required", Some(false)),
        Some(_) => ("available", Some(true)),
        None => ("unknown", None),
    }
}

#[cfg(test)]
mod protocol_tests {
    use super::*;
    use rustls::pki_types::PrivatePkcs8KeyDer;
    use rustls::{ServerConfig, ServerConnection};
    use std::net::TcpListener;
    fn as_v1(cert: &CertificateDer<'_>) -> CertificateDer<'static> {
        let mut outer = cert.as_ref();
        let mut content = der_item(&mut outer, 0x30).unwrap();
        let mut tbs = der_item(&mut content, 0x30).unwrap();
        let suffix = content;
        der_item(&mut tbs, 0xa0).unwrap();
        let start = tbs;
        der_item(&mut tbs, 0x02).unwrap();
        for _ in 0..5 {
            der_item(&mut tbs, 0x30).unwrap();
        }
        let mut body = der_sequence(&start[..start.len() - tbs.len()]);
        body.extend_from_slice(suffix);
        CertificateDer::from(der_sequence(&body))
    }
    #[test]
    fn legacy_v1_tls_still_checks_handshake_signature_and_original_pin() {
        for version in [&rustls::version::TLS12, &rustls::version::TLS13] {
            for mode in ["valid", "wrong-key", "wrong-pin"] {
                let cert = rcgen::generate_simple_self_signed(vec!["localhost".into()]).unwrap();
                let other = rcgen::generate_simple_self_signed(vec!["localhost".into()]).unwrap();
                let der = as_v1(cert.cert.der());
                let pin = format!("{:x}", Sha256::digest(der.as_ref()));
                assert!(legacy_signature_view(&der).is_some());
                let key = if mode == "wrong-key" {
                    other.key_pair.serialize_der()
                } else {
                    cert.key_pair.serialize_der()
                };
                let key = rustls::crypto::ring::sign::any_supported_type(
                    &PrivatePkcs8KeyDer::from(key).into(),
                )
                .unwrap();
                let certified = rustls::sign::CertifiedKey::new(vec![der], key);
                let resolver = rustls::sign::SingleCertAndKey::from(certified);
                let config = ServerConfig::builder_with_provider(Arc::new(
                    rustls::crypto::ring::default_provider(),
                ))
                .with_protocol_versions(&[version])
                .unwrap()
                .with_no_client_auth()
                .with_cert_resolver(Arc::new(resolver));
                let listener = TcpListener::bind("127.0.0.1:0").unwrap();
                let addr = listener.local_addr().unwrap();
                let server = std::thread::spawn(move || {
                    let (mut socket, _) = listener.accept().unwrap();
                    socket
                        .set_read_timeout(Some(Duration::from_secs(3)))
                        .unwrap();
                    let mut conn = ServerConnection::new(Arc::new(config)).unwrap();
                    while conn.is_handshaking() {
                        if conn.complete_io(&mut socket).is_err() {
                            break;
                        }
                    }
                });
                let expected = if mode == "wrong-pin" {
                    "00".repeat(32)
                } else {
                    pin.clone()
                };
                let result = tls("localhost", addr, Some(expected));
                if mode == "valid" {
                    assert_eq!(result.unwrap().1, pin);
                } else {
                    assert!(result.is_err(), "{mode} accepted");
                }
                server.join().unwrap();
            }
        }
    }
    #[test]
    fn legacy_view_rejects_malformed_or_non_v1_certificates() {
        for bytes in [
            &[0x30, 0x80, 0, 0][..],
            &[0x30, 0x81, 0x01, 0][..],
            &[0x30, 0x84, 0xff, 0xff, 0xff, 0xff][..],
        ] {
            assert!(legacy_signature_view(&CertificateDer::from(bytes)).is_none());
        }
        let cert = rcgen::generate_simple_self_signed(vec!["localhost".into()]).unwrap();
        assert!(legacy_signature_view(cert.cert.der()).is_none());
        let v1 = as_v1(cert.cert.der());
        for n in 0..v1.len() {
            assert!(legacy_signature_view(&CertificateDer::from(&v1[..n])).is_none());
        }
        let view = legacy_signature_view(&v1).unwrap();
        assert_ne!(Sha256::digest(v1.as_ref()), Sha256::digest(view.as_ref()));
    }
    fn profile(pin: String) -> PrinterProfile {
        PrinterProfile {
            id: "printer-test".into(),
            name: "MQTT fixture".into(),
            kind: PrinterKind::Bambu,
            address: "127.0.0.1".into(),
            serial: "TESTSERIAL001".into(),
            enabled: true,
            allow_control: true,
            developer_mode: true,
            poll_interval_seconds: 5,
            certificate_fingerprint: pin,
        }
    }
    fn mock_certificate() -> (Arc<ServerConfig>, String) {
        let cert = rcgen::generate_simple_self_signed(vec!["localhost".into()]).unwrap();
        let der = cert.cert.der().clone();
        let pin = format!("{:x}", Sha256::digest(der.as_ref()));
        let config =
            ServerConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider()))
                .with_safe_default_protocol_versions()
                .unwrap()
                .with_no_client_auth()
                .with_single_cert(
                    vec![der],
                    PrivatePkcs8KeyDer::from(cert.key_pair.serialize_der()).into(),
                )
                .unwrap();
        (Arc::new(config), pin)
    }
    fn accept_mock(listener: &TcpListener, config: Arc<ServerConfig>) -> StreamOwned<ServerConnection, TcpStream> {
        let (socket, _) = listener.accept().unwrap();
        socket.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
        socket.set_write_timeout(Some(Duration::from_secs(3))).unwrap();
        StreamOwned::new(ServerConnection::new(config).unwrap(), socket)
    }
    fn mock(
        handler: impl FnOnce(StreamOwned<ServerConnection, TcpStream>) + Send + 'static,
    ) -> (SocketAddr, String, std::thread::JoinHandle<()>) {
        let (config, pin) = mock_certificate();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let thread = std::thread::spawn(move || handler(accept_mock(&listener, config)));
        (address, pin, thread)
    }
    fn report(stream: &mut impl Write, value: Value) {
        let mut body = vec![];
        utf8(&mut body, "device/TESTSERIAL001/report").unwrap();
        body.extend(serde_json::to_vec(&value).unwrap());
        packet(stream, 0x30, &body).unwrap();
    }
    fn bootstrap(stream: &mut impl ReadWrite) {
        let (h, b) = read_packet(stream).unwrap();
        assert_eq!(h, 0x10);
        assert!(b.windows(4).any(|w| w == b"bblp"));
        assert!(b.windows(11).any(|w| w == b"test-secret"));
        packet(stream, 0x20, &[0, 0]).unwrap();
        let (h, b) = read_packet(stream).unwrap();
        assert_eq!(h, 0x82);
        assert!(String::from_utf8_lossy(&b).contains("device/TESTSERIAL001/report"));
        packet(stream, 0x90, &[0, 1, 0]).unwrap();
        let (h, b) = read_packet(stream).unwrap();
        assert_eq!(h, 0x30);
        assert!(String::from_utf8_lossy(&b).contains("pushall"));
        report(
            stream,
            json!({"print":{"command":"push_status","gcode_state":"RUNNING","fun":"0","mc_percent":20,"nozzle_temper":201,"lights_report":[{"node":"chamber_light","mode":"off"}]}}),
        );
    }
    trait ReadWrite: Read + Write {}
    impl<T: Read + Write> ReadWrite for T {}
    #[test]
    fn first_connection_persists_pin_before_credentials_and_rejects_replacement() {
        use super::super::{PrinterManager, SecretVault};

        #[derive(Default)]
        struct Vault(Mutex<Option<String>>);
        impl SecretVault for Vault {
            fn get(&self, _: &str) -> Result<Option<String>> {
                Ok(self.0.lock().unwrap().clone())
            }
            fn set(&self, _: &str, value: &str) -> Result<()> {
                *self.0.lock().unwrap() = Some(value.into());
                Ok(())
            }
        }

        let listener = TcpListener::bind("127.0.0.1:8883").unwrap();
        let (config, pin) = mock_certificate();
        let (replacement, _) = mock_certificate();
        let config_dir = tempfile::tempdir().unwrap();
        let settings_file = config_dir.path().join("printers.json");
        let expected_pin = pin.clone();
        let server = std::thread::spawn(move || {
            let mut probe = accept_mock(&listener, config.clone());
            let mut byte = [0];
            assert!(probe.read(&mut byte).unwrap_or(0) == 0);
            drop(probe);
            let mut paired = accept_mock(&listener, config);
            // Confirm the manager's durable pin exists when it sends MQTT CONNECT.
            let (header, body) = read_packet(&mut paired).unwrap();
            assert_eq!(header, 0x10);
            assert!(body.windows(11).any(|w| w == b"test-secret"));
            let disk: Value = serde_json::from_slice(&std::fs::read(settings_file).unwrap()).unwrap();
            assert_eq!(disk["printers"][0]["profile"]["certificateFingerprint"], expected_pin);
            packet(&mut paired, 0x20, &[0, 0]).unwrap();
            assert_eq!(read_packet(&mut paired).unwrap().0, 0x82);
            packet(&mut paired, 0x90, &[0, 1, 0]).unwrap();
            assert_eq!(read_packet(&mut paired).unwrap().0, 0x30);
            report(&mut paired, json!({"print":{"command":"push_status","gcode_state":"RUNNING","mc_percent":20}}));
            drop(paired);
            let mut wrong = accept_mock(&listener, replacement);
            assert!(wrong.read(&mut byte).unwrap_or(0) == 0);
        });
        let runtime = tokio::runtime::Runtime::new().unwrap();
        runtime.block_on(async {
            let vault = Arc::new(Vault::default());
            let manager = PrinterManager::with_vault(config_dir.path(), vault.clone()).unwrap();
            let requested = profile("ff".repeat(32));
            let saved = manager.save(requested, Some("test-secret".into())).await.unwrap();
            assert!(saved.printers[0].profile.certificate_fingerprint.is_empty());
            let paired = manager.refresh(Some("printer-test")).await.unwrap();
            assert_eq!(paired.printers[0].status.connection, "online");
            assert_eq!(paired.printers[0].profile.certificate_fingerprint, pin);
            drop(manager);
            let reopened = PrinterManager::with_vault(config_dir.path(), vault).unwrap();
            let rejected = reopened.refresh(Some("printer-test")).await.unwrap();
            assert_eq!(rejected.printers[0].status.connection, "unconfigured");
            assert!(rejected.printers[0].status.stale);
            assert!(rejected.printers[0].status.message.contains("证书"));
            assert_eq!(rejected.printers[0].profile.certificate_fingerprint, pin);
        });
        server.join().unwrap();
    }
    #[test]
    fn real_tls_mqtt_frames_and_puback_not_completion() {
        let (address, pin, thread) = mock(|mut stream| {
            bootstrap(&mut stream);
            let (h, b) = read_packet(&mut stream).unwrap();
            assert_eq!(h, 0x32);
            let payload = String::from_utf8_lossy(&b);
            assert!(payload.contains("\"command\":\"pause\""));
            assert!(!payload.contains("gcode_line"));
            packet(&mut stream, 0x40, &[0, 2]).unwrap();
        });
        let p = profile(pin);
        let mut session =
            Session::connect("localhost", address, &p, "test-secret", json!({})).unwrap();
        let r = session
            .command(&p, &PrinterAction::Pause, false, None)
            .unwrap();
        assert!(r.accepted);
        assert!(!r.confirmed);
        assert_eq!(r.snapshot.state, "printing");
        thread.join().unwrap();
    }
    #[test]
    fn post_command_status_confirms_and_partial_reports_merge() {
        let (address, pin, thread) = mock(|mut stream| {
            bootstrap(&mut stream);
            let (_, _) = read_packet(&mut stream).unwrap();
            packet(&mut stream, 0x40, &[0, 2]).unwrap();
            report(
                &mut stream,
                json!({"print":{"command":"push_status","mc_percent":21}}),
            );
            report(
                &mut stream,
                json!({"print":{"command":"push_status","gcode_state":"PAUSE"}}),
            );
            let _ = read_packet(&mut stream);
        });
        let p = profile(pin);
        let mut session =
            Session::connect("localhost", address, &p, "test-secret", json!({})).unwrap();
        let r = session
            .command(&p, &PrinterAction::Pause, false, None)
            .unwrap();
        assert!(r.accepted && r.confirmed);
        assert_eq!(r.snapshot.progress, Some(21.));
        assert_eq!(r.snapshot.nozzle.actual, Some(201.));
        drop(session);
        thread.join().unwrap();
    }
    #[test]
    fn pin_mismatch_prevents_credentials_and_probe_sends_no_mqtt() {
        let (address, _pin, thread) = mock(|mut stream| {
            let mut bytes = [0u8; 4096];
            assert!(stream.read(&mut bytes).is_err());
        });
        assert!(tls("localhost", address, Some("00".repeat(32)))
            .unwrap_err()
            .contains("未发送凭据"));
        thread.join().unwrap();
        let (address, pin, thread) = mock(|mut stream| {
            let mut bytes = [0u8; 4096];
            let count = stream.read(&mut bytes).unwrap_or(0);
            assert_eq!(count, 0);
        });
        let (mut stream, seen) = tls("localhost", address, None).unwrap();
        assert_eq!(seen, pin);
        stream.conn.send_close_notify();
        let _ = stream.flush();
        drop(stream);
        thread.join().unwrap();
    }
    #[test]
    fn slow_drip_and_oversized_wire_packets_are_bounded() {
        struct Slow(usize);
        impl Read for Slow {
            fn read(&mut self, b: &mut [u8]) -> std::io::Result<usize> {
                std::thread::sleep(Duration::from_millis(20));
                let bytes = [0x30, 10, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
                if self.0 >= bytes.len() {
                    return Ok(0);
                }
                b[0] = bytes[self.0];
                self.0 += 1;
                Ok(1)
            }
        }
        let mut slow = Slow(0);
        let deadline = Instant::now() + Duration::from_millis(70);
        assert!(read_packet(&mut DeadlineIo {
            io: &mut slow,
            deadline,
        })
        .is_err());
        // At 20 ms per byte at most four reads can start before the deadline.
        // A busy runner may resume a sleeping thread well past that deadline.
        assert!(Instant::now() >= deadline);
        assert!(slow.0 <= 4, "read {} bytes past the budget", slow.0);
        assert!(read_packet(&mut std::io::Cursor::new(vec![
            0x30, 0xff, 0xff, 0xff, 0x7f
        ]))
        .is_err());
    }
}

#[cfg(test)]
#[test]
#[ignore = "explicitly opted-in TLS-only LAN diagnostic; never sends MQTT"]
fn diagnostic_lan_tls_only() {
    let host = std::env::var("DSC_TLS_DIAGNOSTIC_HOST").expect("explicit host required");
    let ip: std::net::Ipv4Addr = host.parse().unwrap();
    assert!(ip.is_private());
    let (mut stream, fingerprint) = tls(&host, (ip, 8883).into(), None).unwrap();
    println!("TLS handshake verified; certificate SHA256={fingerprint}");
    stream.conn.send_close_notify();
    let _ = stream.flush();
}
