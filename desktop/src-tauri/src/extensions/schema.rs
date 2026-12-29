use super::{DeviceCard, ExtensionKind, ExtensionPackage};
use crate::{
    dashboard,
    model::{CardManifest, Result},
};
use serde_json::{json, Value};
fn object(properties: Value, required: &[&str]) -> Value {
    json!({"type":"object","additionalProperties":false,"properties":properties,"required":required})
}
fn text(max: usize) -> Value {
    json!({"type":"string","maxLength":max})
}
fn optional_text(max: usize) -> Value {
    json!({"type":["string","null"],"maxLength":max})
}
pub fn package_schema() -> Value {
    let date = json!({"type":["string","null"],"pattern":"^\\d{4}-\\d{2}-\\d{2}$"});
    let filter = object(
        json!({"from":date,"to":date,"tools":{"type":"array","items":text(160),"maxItems":16},"providers":{"type":"array","items":text(160),"maxItems":16},"models":{"type":"array","items":text(160),"maxItems":64},"granularity":{"enum":["day","hour"]}}),
        &["from", "to", "providers", "models", "granularity"],
    );
    let metrics = [
        "requests",
        "inputTokens",
        "outputTokens",
        "cacheReadTokens",
        "cacheWriteTokens",
        "totalTokens",
        "costUsd",
        "cpuPercent",
        "memoryUsedMb",
        "memoryTotalMb",
        "temperatureC",
        "uptimeSeconds",
        "rms",
        "peak",
    ];
    let binding = object(
        json!({"source":{"enum":["usage","device","audio","clock","text"]},"metric":{"enum":metrics},"tool":optional_text(160),"provider":optional_text(160),"model":optional_text(160),"from":date,"to":date}),
        &["source"],
    );
    let layout = object(
        json!({"x":{"type":"integer","minimum":0,"maximum":11},"y":{"type":"integer","minimum":0,"maximum":199},"w":{"type":"integer","minimum":1,"maximum":12},"h":{"type":"integer","minimum":1,"maximum":12}}),
        &["x", "y", "w", "h"],
    );
    let options = object(
        json!({"style":{"enum":["line","bar"]},"groupBy":{"enum":["model","provider","tool"]},"rows":{"type":"integer","minimum":1,"maximum":50},"text":text(4096),"showSeconds":{"type":"boolean"},"format":{"enum":["auto","number","tokens","usd","percent"]},"color":{"type":"string","pattern":"^#[0-9a-fA-F]{6}$"}}),
        &[],
    );
    let widget = object(
        json!({"id":{"type":"string","minLength":1,"maxLength":64,"pattern":"^[A-Za-z0-9_-]+$"},"kind":{"enum":["metric","trend","table","breakdown","text","clock","audio"]},"title":text(80),"layout":layout,"binding":binding,"options":options}),
        &["id", "kind", "title", "layout", "binding", "options"],
    );
    let board = object(
        json!({"id":{"type":"string","minLength":1,"maxLength":64,"pattern":"^[A-Za-z0-9_-]+$"},"name":{"type":"string","minLength":1,"maxLength":64},"description":text(240),"columns":{"const":12},"filter":filter,"widgets":{"type":"array","items":widget,"maxItems":32}}),
        &["id", "name", "description", "columns", "filter", "widgets"],
    );
    let setting = object(
        json!({"key":{"type":"string","minLength":1,"maxLength":64,"pattern":"^[A-Za-z0-9_-]+$"},"label":text(80),"type":{"enum":["string","number","boolean","select"]},"default":{},"options":{"type":"array","items":text(1024),"maxItems":64},"min":{"type":"number"},"max":{"type":"number"}}),
        &["key", "label", "type"],
    );
    let manifest = object(
        json!({"schemaVersion":{"const":1},"id":{"type":"string","pattern":"^[a-z][a-z0-9-]{1,47}$"},"name":{"type":"string","minLength":1,"maxLength":48},"version":text(32),"description":text(512),"author":text(80),"category":{"enum":["utility","ai","finance","audio","custom"]},"icon":text(32),"accent":{"type":"string","pattern":"^#[0-9a-fA-F]{6}$"},"entry":{"const":"card.lua"},"refreshMs":{"type":"integer","minimum":33,"maximum":86400000},"surfaces":{"type":"array","maxItems":2,"uniqueItems":true,"items":{"enum":["preview","detail"]}},"permissions":{"type":"array","uniqueItems":true,"items":{"enum":["clock","ai.usage","conversations.summary","stocks.quote","audio.level","system.info","storage.state"]}},"settings":{"type":"array","items":setting,"maxItems":32}}),
        &[
            "schemaVersion",
            "id",
            "name",
            "version",
            "description",
            "author",
            "category",
            "icon",
            "accent",
            "entry",
            "refreshMs",
            "permissions",
            "settings",
        ],
    );
    let base = json!({"schemaVersion":{"const":1},"id":{"type":"string","pattern":"^[a-z][a-z0-9-]{1,47}$"},"name":{"type":"string","minLength":1,"maxLength":64},"version":{"type":"string","minLength":1,"maxLength":32},"description":text(512),"icon":{"type":"string","pattern":"^[A-Za-z0-9-]{1,40}$"}});
    let mut page = base.clone();
    page["kind"] = json!({"const":"desktop.page"});
    page["page"] = board;
    page["sidebar"] = super::sidebar_schema();
    let mut card = base;
    card["kind"] = json!({"const":"device.card"});
    card["card"] = object(
        json!({"manifest":manifest,"source":{"type":"string","minLength":1,"maxLength":131072,"description":"UTF-8 card.lua. Only local require('views.detail'); 128 KiB total including generated loader."},"modules":{"type":"object","maxProperties":32,"propertyNames":{"maxLength":80,"pattern":"^[a-z_][a-z0-9_]*(\\.[a-z_][a-z0-9_]*){0,5}$"},"additionalProperties":{"type":"string","minLength":1,"maxLength":131072}}}),
        &["manifest", "source"],
    );
    json!({"$schema":"https://json-schema.org/draft/2020-12/schema","title":"DSC Extension Package v1","description":"Data-only desktop page or sandboxed Lua card. Total serialized package is limited to 512 KiB. Desktop widget rectangles cannot overlap; x+w<=12 and y+h<=200. Metric/source/kind combinations are validated by DSC. Saved packages are disabled initially; install/sync is explicit.","oneOf":[object(page,&["schemaVersion","id","name","version","description","kind","page"]),object(card,&["schemaVersion","id","name","version","description","kind","card"])]})
}
pub fn template(kind: ExtensionKind, id: &str, name: &str) -> Result<ExtensionPackage> {
    let mut extension = ExtensionPackage {
        schema_version: 1,
        id: id.into(),
        name: name.into(),
        version: "1.0.0".into(),
        description: "可自定义的 DSC 扩展".into(),
        icon: Some("PanelsTopLeft".into()),
        kind: kind.clone(),
        sidebar: None,
        page: None,
        card: None,
    };
    match kind {
        ExtensionKind::DesktopPage => {
            let page:dashboard::Board=serde_json::from_value(json!({"id":id,"name":name,"description":"使用本地数据的可自定义页面","columns":12,"filter":{"from":null,"to":null,"tools":[],"providers":[],"models":[],"granularity":"day"},"widgets":[{"id":"usage-total","kind":"metric","title":"AI 用量","layout":{"x":0,"y":0,"w":6,"h":3},"binding":{"source":"usage","metric":"totalTokens"},"options":{"format":"tokens"}},{"id":"local-clock","kind":"clock","title":"本地时间","layout":{"x":6,"y":0,"w":6,"h":3},"binding":{"source":"clock"},"options":{"showSeconds":false}}]})).map_err(|_|"无法构建页面模板")?;
            extension.page = Some(page);
        }
        ExtensionKind::DeviceCard => {
            let manifest = CardManifest {
                schema_version: 1,
                id: id.into(),
                name: name.chars().take(48).collect(),
                version: "1.0.0".into(),
                description: "在 DSC 沙箱中运行的设备卡片".into(),
                author: "DSC SDK".into(),
                category: "custom".into(),
                icon: "PanelsTopLeft".into(),
                accent: "#84A9DD".into(),
                entry: "card.lua".into(),
                refresh_ms: 1000,
                permissions: vec!["clock".into()],
                settings: vec![crate::model::CardSetting {
                    key: "dscDensity".into(),
                    label: "信息密度".into(),
                    kind: "select".into(),
                    default: Some(json!("detailed")),
                    options: Some(vec!["compact".into(), "standard".into(), "detailed".into()]),
                    min: None,
                    max: None,
                }],
                surfaces: vec!["preview".into(), "detail".into()],
            };
            let source = r##"return {
  render = function(ctx)
    local w,h = ctx.width,ctx.height
    local small = ctx.surface == "preview" or (not ctx.surface and not ctx.focused)
    local mode = (ctx.settings or {}).dscDensity or "detailed"
    local full = mode ~= "compact" and mode ~= "standard"
    local light = ctx.theme == "light"
    local fg,sub = light and "#202124" or "#F4F4F5", light and "#575C61" or "#B5B9C0"
    local now = ctx.now or ""
    local hh,mm = tonumber(now:sub(12,13)),tonumber(now:sub(15,16))
    local elapsed = hh and mm and hh>=0 and hh<24 and mm>=0 and mm<60 and (hh*60+mm)
    local scale = math.min(w/450,h/240)
    local pad = 22*scale
    local nodes = {}
    local function label(id,y,text,size,color)
      nodes[#nodes+1]={id=id,type="text",x=pad,y=y*h,width=w-2*pad,height=1.4*size*scale,
        text=text,fontSize=size*scale,color=color,align="center"}
    end
    label("heading",.06,small and "本地时间" or "今日进度",18,sub)
    label("time",mode=="compact" and .30 or .21,elapsed and now:sub(12,16) or "—",64,fg)
    if mode~="compact" then label("date",.585,elapsed and now:sub(1,10) or "等待校时",18,sub) end
    if elapsed and (full or not small) then
      local top = (not small and full) and .765 or .81
      nodes[#nodes+1]={id="day",type="progress",x=pad,y=top*h,width=w-2*pad,height=6*scale,
        radius=3*scale,value=elapsed/1440,color=light and "#167861" or "#67D8BE",
        background=light and "#D9DCE0" or "#414246"}
      if not small and full then
        label("remaining",.84,string.format("距明天还有 %d 小时 %02d 分",math.floor((1440-elapsed)/60),(1440-elapsed)%60),16,sub)
      end
    end
    return {width=w,height=h,background=light and "#FFFFFF" or "#232325",nodes=nodes}
  end
}
"##;
            extension.card = Some(DeviceCard {
                manifest,
                source: source.into(),
                modules: Default::default(),
            });
        }
    }
    let validation = super::validate_extension(&extension);
    if !validation.ok {
        return Err(validation.errors.join("；"));
    }
    Ok(extension)
}
