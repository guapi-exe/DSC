use crate::model::*;
use serde::Deserialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{net::IpAddr, time::Duration};

pub fn device_url(address: &str) -> Result<url::Url> {
    let input = if address.contains("://") {
        address.to_string()
    } else {
        format!("http://{address}")
    };
    let authority = input
        .split("://")
        .nth(1)
        .unwrap_or("")
        .split('/')
        .next()
        .unwrap_or("");
    if authority.rsplit_once(':').is_some_and(|(_, port)| {
        !port.is_empty() && port.bytes().all(|b| b.is_ascii_digit()) && port != "17832"
    }) {
        return Err("设备 HTTP v1 固定端口 17832".into());
    }
    let mut url = url::Url::parse(&input).map_err(|_| "设备地址无效".to_string())?;
    if !["http", "https"].contains(&url.scheme())
        || !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
        || url.path() != "/"
    {
        return Err("设备地址只能包含 LAN 主机和端口".into());
    }
    let host = url
        .host_str()
        .ok_or("缺少设备主机")?
        .trim_matches(['[', ']']);
    let allowed = match host.parse::<IpAddr>() {
        Ok(IpAddr::V4(ip)) => ip.is_private() || ip.is_loopback() || ip.is_link_local(),
        Ok(IpAddr::V6(ip)) => {
            ip.is_loopback() || ip.is_unique_local() || ip.is_unicast_link_local()
        }
        Err(_) => host == "localhost" || host.ends_with(".local"),
    };
    if !allowed {
        return Err("设备配对仅允许局域网地址、localhost 或 .local 主机".into());
    }
    if url.port().is_some_and(|p| p != 17832) {
        return Err("设备 HTTP v1 固定端口 17832".into());
    }
    url.set_port(Some(17832))
        .map_err(|_| "设备端口无效".to_string())?;
    Ok(url)
}
pub fn token_name(address: &str) -> String {
    format!("device-{:x}", Sha256::digest(address.as_bytes()))
}
fn client() -> Result<reqwest::Client> {
    reqwest::Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(Duration::from_secs(3))
        .timeout(Duration::from_secs(10))
        .build()
        .map_err(|_| "无法初始化网络客户端".into())
}
pub async fn json_response(mut response: reqwest::Response, limit: usize) -> Result<Value> {
    let status = response.status();
    if !status.is_success() {
        return Err(format!("服务返回 HTTP {}", status.as_u16()));
    }
    if response.content_length().is_some_and(|n| n > limit as u64) {
        return Err("服务响应过大".into());
    }
    let mut data = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|_| "服务响应中断".to_string())?
    {
        if data.len() + chunk.len() > limit {
            return Err("服务响应过大".into());
        }
        data.extend_from_slice(&chunk);
    }
    serde_json::from_slice(&data).map_err(|_| "服务返回无效 JSON".into())
}
pub(crate) async fn request(
    base: &url::Url,
    token: &str,
    method: reqwest::Method,
    path: &str,
    body: Option<Value>,
) -> Result<Value> {
    let endpoint = base
        .join(path)
        .map_err(|_| "设备接口路径无效".to_string())?;
    let mut request = client()?.request(method, endpoint).bearer_auth(token);
    if let Some(body) = body {
        request = request.json(&body);
    }
    let response = request
        .send()
        .await
        .map_err(|_| "无法连接设备；检查地址、配对码和局域网".to_string())?;
    json_response(response, 2 * 1024 * 1024).await
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Health {
    ok: bool,
    runtime_version: String,
    device_id: String,
    capabilities: Vec<String>,
    width: u32,
    height: u32,
    firmware_version: Option<String>,
}
pub async fn connect(address: &str, token: &str) -> Result<DeviceInfo> {
    if token.is_empty() || token.len() > 2048 || token.contains(['\r', '\n', '\0']) {
        return Err("请输入有效的设备配对码".into());
    }
    let base = device_url(address)?;
    let value = request(&base, token, reqwest::Method::GET, "/v1/health", None).await?;
    let health: Health = serde_json::from_value(value)
        .map_err(|_| "目标不是兼容的 DSC 桌面屏（T113 HTTP v1）".to_string())?;
    if !health.ok
        || health.device_id.len() > 128
        || health.runtime_version.len() > 128
        || health.capabilities.len() > 64
        || !(64..=2048).contains(&health.width)
        || !(64..=2048).contains(&health.height)
    {
        return Err("设备健康状态无效".into());
    }
    // /health may be public: authenticate against state before accepting a pairing code.
    let _ = request(&base, token, reqwest::Method::GET, "/v1/state", None).await?;
    Ok(DeviceInfo {
        id: health.device_id,
        name: "DSC 桌面屏".into(),
        address: base.as_str().trim_end_matches('/').into(),
        connected: true,
        firmware_version: health.firmware_version,
        runtime_version: Some(health.runtime_version),
        width: health.width,
        height: health.height,
        last_seen_at: Some(now()),
        capabilities: health.capabilities,
    })
}
pub async fn sync(state: &AppState, token: &str) -> Result<()> {
    if state.demo_mode || state.data.demo == Some(true) {
        return Err("演示模式不能同步到真实设备".into());
    }
    if !state.device.connected {
        return Err("设备未连接，修改尚未同步".into());
    }
    if state.settings.idle_policy != crate::display::IdlePolicy::default()
        && !state.device.capabilities.iter().any(|c| c == "display.idle-policy")
    {
        return Err("请先升级实体屏再同步定时屏保或关闭背光设置".into());
    }
    if state.settings.idle_clock.enabled
        && !state
            .device
            .capabilities
            .iter()
            .any(|c| c == "display.idle-clock")
    {
        return Err("设备固件不支持待机时钟，请先升级0.2；未写入卡片或设置".into());
    }
    let base = device_url(&state.device.address)?;
    if state.settings.mode != "cards" {
        let expected = format!("mode.{}", state.settings.mode);
        if !state.device.capabilities.contains(&expected) {
            return Err(format!(
                "设备未配置 {} 副屏接入；卡片模式可继续独立运行",
                state.settings.mode
            ));
        }
    }
    let remote_cards = request(&base, token, reqwest::Method::GET, "/v1/cards", None).await?;
    let installed = remote_cards.as_array().ok_or("设备卡片列表无效")?;
    // Older firmware has no source-hash endpoint. Keep its bundled programs
    // when their settings already match, even if the desktop ships newer Lua.
    for card in &state.cards {
        if card.builtin {
            let Some(remote) = installed.iter().find(|c| c["manifest"]["id"] == card.manifest.id) else {
                continue;
            };
            if remote["settings"] == json!(card.settings) && remote["enabled"] == card.enabled {
                continue;
            }
            if remote["manifest"] != json!(card.manifest) {
                return Err(format!("请升级设备后再修改内置卡片 {}", card.manifest.id));
            }
        }
        let source = card
            .source
            .as_ref()
            .ok_or_else(|| format!("卡片 {} 缺少源码", card.manifest.id))?;
        request(&base,token,reqwest::Method::PUT,&format!("/v1/cards/{}",card.manifest.id),Some(json!({"manifest":card.manifest,"source":source,"settings":card.settings,"enabled":card.enabled}))).await?;
    }
    request(
        &base,
        token,
        reqwest::Method::PUT,
        "/v1/data",
        Some(serde_json::to_value(&state.data).map_err(|_| "数据编码失败".to_string())?),
    )
    .await?;
    request(
        &base,
        token,
        reqwest::Method::PUT,
        "/v1/settings",
        Some({
            let mut settings = serde_json::to_value(&state.settings).map_err(|_| "设置编码失败".to_string())?;
            crate::store::filter_card_refs(settings.as_object_mut().ok_or("设置编码失败")?, &state.cards, |id| {
                installed.iter().any(|c| c["manifest"]["id"] == id)
                    || state.cards.iter().any(|c| !c.builtin && c.manifest.id == id)
            });
            if !state.device.capabilities.iter().any(|c| c == "display.idle-policy") {
                if let Some(map) = settings.as_object_mut() { map.remove("idlePolicy"); }
            }
            settings
        }),
    )
    .await?;
    Ok(())
}
/// Board runtime retains its own microphone/system/provider-owned fields on this endpoint.
pub async fn sync_data(state: &AppState, token: &str) -> Result<()> {
    if state.demo_mode || state.data.demo == Some(true) {
        return Err("演示模式不能同步到真实设备".into());
    }
    if !state.device.connected {
        return Err("设备未连接".into());
    }
    request(
        &device_url(&state.device.address)?,
        token,
        reqwest::Method::PUT,
        "/v1/data",
        Some(serde_json::to_value(&state.data).map_err(|_| "数据编码失败".to_string())?),
    )
    .await?;
    Ok(())
}
pub async fn sync_stock_secret(state: &AppState, token: &str, key: &str) -> Result<()> {
    if state.demo_mode || !state.device.connected {
        return Err("请先退出演示模式并连接设备".into());
    }
    request(
        &device_url(&state.device.address)?,
        token,
        reqwest::Method::PUT,
        "/v1/integrations/alphavantage",
        Some(json!({"apiKey":key,"symbols":state.integrations.stock_symbols})),
    )
    .await?;
    Ok(())
}
pub async fn remove_card(state: &AppState, token: &str, id: &str) -> Result<()> {
    match request(
        &device_url(&state.device.address)?,
        token,
        reqwest::Method::DELETE,
        &format!("/v1/cards/{id}"),
        None,
    )
    .await
    {
        Ok(_) => Ok(()),
        Err(error) if error == "服务返回 HTTP 404" => Ok(()), // Retried tombstones are idempotent.
        Err(error) => Err(error),
    }
}
pub async fn stock(symbol: &str, key: &str, previous: Option<&StockQuote>) -> Result<StockQuote> {
    let response = client()?
        .get("https://www.alphavantage.co/query")
        .query(&[
            ("function", "GLOBAL_QUOTE"),
            ("symbol", symbol),
            ("apikey", key),
        ])
        .send()
        .await
        .map_err(|_| "股票服务连接失败".to_string())?;
    // Never include reqwest's error URL: its query contains the API key.
    let value = json_response(response, 128 * 1024).await?;
    if value.get("Note").is_some() || value.get("Information").is_some() {
        return Err("股票服务限流或需要升级权限；保留上次报价".into());
    }
    let quote = value
        .get("Global Quote")
        .and_then(Value::as_object)
        .ok_or("股票服务未返回报价")?;
    let price = quote
        .get("05. price")
        .and_then(Value::as_str)
        .and_then(|s| s.parse::<f64>().ok())
        .filter(|v| v.is_finite() && *v >= 0.)
        .ok_or("报价无效或代码不受支持")?;
    let change = quote
        .get("10. change percent")
        .and_then(Value::as_str)
        .and_then(|s| s.trim_end_matches('%').parse::<f64>().ok())
        .filter(|v| v.is_finite());
    let date = quote
        .get("07. latest trading day")
        .and_then(Value::as_str)
        .filter(|s| chrono::NaiveDate::parse_from_str(s, "%Y-%m-%d").is_ok())
        .map(str::to_string);
    let mut history = previous.map(|s| s.history.clone()).unwrap_or_default();
    if previous.is_none_or(|s| s.updated_at != date || s.price != Some(price)) {
        history.push(price);
    }
    if history.len() > 60 {
        history.drain(..history.len() - 60);
    }
    Ok(StockQuote {
        symbol: symbol.into(),
        name: symbol.into(),
        currency: String::new(),
        price: Some(price),
        change_percent: change,
        history,
        updated_at: date,
        freshness: "current".into(),
    })
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn http_redirect_is_not_followed_with_pairing_token() {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let server = std::thread::spawn(move || {
            let (mut socket, _) = listener.accept().unwrap();
            socket
                .set_read_timeout(Some(Duration::from_secs(3)))
                .unwrap();
            let mut request = vec![0u8; 4096];
            let read = socket.read(&mut request).unwrap();
            let received = String::from_utf8_lossy(&request[..read]).to_lowercase();
            assert!(received.contains("authorization: bearer test-pairing-token"));
            socket.write_all(b"HTTP/1.1 302 Found\r\nLocation: https://example.com/\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{}").unwrap();
        });
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let base = url::Url::parse(&format!("http://{address}")).unwrap();
        let result = runtime.block_on(request(
            &base,
            "test-pairing-token",
            reqwest::Method::GET,
            "/v1/health",
            None,
        ));
        assert!(result.unwrap_err().contains("302"));
        server.join().unwrap();
    }
    #[test]
    fn paired_tokens_only_go_to_lan_endpoints() {
        assert!(device_url("192.168.1.20").is_ok());
        assert!(device_url("127.0.0.1:17832").is_ok());
        for address in [
            "https://example.com",
            "http://user:pass@192.168.1.1",
            "http://192.168.1.1/path",
            "http://192.168.1.1:80",
            "file:///tmp/x",
        ] {
            assert!(device_url(address).is_err(), "{address}");
        }
    }
}
