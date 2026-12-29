//! Local Lua modules are compiled into one text chunk, including for legacy screens.
//! No native require, package searchers, filesystem reads or extra VM budgets.
use crate::{
    model::Result,
    store::{validate_source, MAX_SOURCE},
};
use std::collections::BTreeMap;

pub type Modules = BTreeMap<String, String>;
pub const MAX_MODULES: usize = 32;
const LOADER: &str = include_str!("../../../protocol/card-loader.lua");
const END: &str = "\nend)\n";
const ENTRY: &str = "register = nil\n-- card.lua\n";

pub fn valid_name(name: &str) -> bool {
    if name.is_empty() || name.len() > 80 || name.split('.').count() > 6 {
        return false;
    }
    name.split('.').all(|part| {
        let mut chars = part.bytes();
        matches!(chars.next(), Some(b'a'..=b'z' | b'_'))
            && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'_')
            && !matches!(part, "con" | "prn" | "aux" | "nul")
            && !(part.len() == 4
                && (part.starts_with("com") || part.starts_with("lpt"))
                && matches!(part.as_bytes()[3], b'1'..=b'9'))
    })
}
pub fn module_path(name: &str) -> String {
    format!("modules/{}.lua", name.replace('.', "/"))
}
pub fn module_name(path: &str) -> Option<String> {
    let name = path
        .strip_prefix("modules/")?
        .strip_suffix(".lua")?
        .replace('/', ".");
    (valid_name(&name) && module_path(&name) == path).then_some(name)
}

fn normalized(text: &str) -> String {
    text.replace("\r\n", "\n")
}

pub fn bundle(entry: &str, modules: &Modules) -> Result<String> {
    validate_source(entry)?;
    if modules.is_empty() {
        return Ok(entry.to_owned());
    }
    if modules.len() > MAX_MODULES {
        return Err("每张卡片最多 32 个 Lua 模块".into());
    }
    let mut chunk = normalized(LOADER).trim_end().to_string();
    chunk.push('\n');
    for (name, source) in modules {
        if !valid_name(name) {
            return Err(format!("无效的卡片模块名：{name}"));
        }
        validate_source(source).map_err(|e| format!("{}: {e}", module_path(name)))?;
        if source.trim().is_empty() {
            return Err(format!("{} 不能为空", module_path(name)));
        }
        let text = normalized(source);
        chunk.push_str(&format!(
            "register(\"{name}\", function(...) -- {}\n",
            text.len()
        ));
        chunk.push_str(&text);
        chunk.push_str(END);
        if chunk.len() + entry.len() > MAX_SOURCE {
            return Err("Lua 模块合并后超过 128 KiB".into());
        }
    }
    chunk.push_str(ENTRY);
    chunk.push_str(&normalized(entry));
    validate_source(&chunk)?;
    Ok(chunk)
}

// Frame by byte length so strings, comments, Unicode and nested functions round-trip.
// Treat edited or unknown formats as an ordinary script; never discard user code.
pub fn split(script: &str) -> (String, Modules) {
    fn parse(script: &str) -> Option<(&str, Modules)> {
        let mut rest = script
            .strip_prefix(normalized(LOADER).trim_end())?
            .strip_prefix('\n')?;
        let mut modules = Modules::new();
        while let Some(header) = rest.strip_prefix("register(\"") {
            let (name, header) = header.split_once("\", function(...) -- ")?;
            let (size, data) = header.split_once('\n')?;
            let size: usize = size.parse().ok()?;
            if modules.len() >= MAX_MODULES || !valid_name(name) || modules.contains_key(name) {
                return None;
            }
            modules.insert(name.into(), data.get(..size)?.into());
            rest = data.get(size..)?.strip_prefix(END)?;
        }
        let entry = rest.strip_prefix(ENTRY)?;
        (bundle(entry, &modules).ok()? == script).then_some((entry, modules))
    }
    // Git on Windows may have checked out a generated chunk with CRLF. Its
    // module lengths always describe UTF-8 with LF, not the checkout bytes.
    if script.starts_with("-- DSC local modules v1.") {
        let lf;
        let text = if script.contains("\r\n") {
            lf = normalized(script);
            lf.as_str()
        } else { script };
        if let Some((entry, modules)) = parse(text) {
            return (entry.to_owned(), modules);
        }
    }
    (script.to_owned(), Modules::new())
}

/// Keep native line diagnostics useful after modules are folded into a single chunk.
/// Unrecognized formats (including ordinary user scripts) are never rewritten.
pub fn locate_error(script: &str, error: String) -> String {
    const MARK: &str = "[string \"card.lua\"]:";
    if !script.starts_with("-- DSC local modules v1.") || !error.contains(MARK) { return error; }
    let (entry, modules) = split(script);
    if modules.is_empty() { return error; }
    let lines = |s: &str| s.bytes().filter(|b| *b == b'\n').count();
    let mut line = lines(normalized(LOADER).trim_end()) + 2;
    let mut ranges = Vec::new();
    for (name, text) in &modules {
        let start = line + 1; // registration header
        let end = start + lines(text);
        ranges.push((start, end, module_path(name)));
        line = end + 2; // newline plus end)
    }
    line += lines(ENTRY);
    ranges.push((line, line + lines(&entry), "card.lua".to_owned()));
    let mut chunks = error.split(MARK);
    let mut out = chunks.next().unwrap_or_default().to_string();
    for chunk in chunks {
        let count = chunk.bytes().take_while(u8::is_ascii_digit).count();
        if let Ok(n) = chunk[..count].parse::<usize>() {
            if let Some((first, _, path)) = ranges.iter().find(|(first,last,_)| *first<=n && n<=*last) {
                out.push_str(&format!("{}:{}{}", path, n-first+1, &chunk[count..]));
                continue;
            }
        }
        out.push_str(MARK);
        out.push_str(chunk);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{lua, package};
    use serde_json::json;

    #[test]
    fn traceback_identifies_the_original_file_and_line() {
        let modules = Modules::from([
            ("data".into(), "-- 测试\r\nreturn 1\r\n".into()),
            ("ui.detail".into(), "return function()\n  error('broken')\nend".into()),
        ]);
        let chunk = bundle("local f=require('ui.detail')\nreturn {render=function()\n  f()\nend}", &modules).unwrap();
        let error = lua::render(&chunk, json!({}), None).err().unwrap();
        assert!(error.contains("modules/ui/detail.lua:2:"), "{error}");
        assert!(error.contains("card.lua:3:"), "{error}");
    }
    #[test]
    fn modules_are_local_cached_and_round_trip_to_real_files() {
        let files = Modules::from([
            (
                "view.title".into(),
                "-- 中文注释\nlocal n=require('counter')\nreturn function() return n() end".into(),
            ),
            (
                "counter".into(),
                "local n=0;return function() n=n+1;return n end -- trailing comment".into(),
            ),
        ]);
        let entry = r##"local show=require('view.title')
local increment=require('counter')
return {render=function(ctx)
  assert(_G.require==nil and io==nil and package==nil and load==nil)
  assert(increment()==1 and show()==2)
  return {width=320,height=180,background="#ffffff",nodes={{id="num",type="text",x=1,y=1,width=100,height=40,fontSize=22,color="#000000",text=tostring(show())}}}
end}"##;
        let chunk = bundle(entry, &files).unwrap();
        assert_eq!(split(&chunk), (entry.to_owned(), files.clone()));
        assert_eq!(split(&chunk.replace('\n', "\r\n")), (entry.to_owned(), files.clone()));
        let plain = "-- ordinary source\r\nreturn {}\r\n";
        assert_eq!(split(plain), (plain.to_owned(), Modules::new()));
        for _ in 0..2 {
            let (scene, _) = lua::render(&chunk, json!({"width":320,"height":180}), None).unwrap();
            assert_eq!(scene.nodes[0].text.as_deref(), Some("3"));
        }
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("test.t113card.zip");
        let manifest =
            serde_json::from_str(include_str!("../../../cards/clock/manifest.json")).unwrap();
        package::export(&path, &manifest, &chunk).unwrap();
        assert_eq!(package::import(&path).unwrap().1, chunk);
        let mut zip = zip::ZipArchive::new(std::fs::File::open(&path).unwrap()).unwrap();
        assert!(zip.by_name("modules/view/title.lua").is_ok());
        assert!(zip.by_name("modules/counter.lua").is_ok());
    }
    #[test]
    fn bad_names_cycles_bytecode_and_budget_are_rejected() {
        for key in [
            "../x",
            "a..b",
            "net/api",
            "NUL",
            "view.aux",
            "a.b.c.d.e.f.g",
            "\\x",
            "lib\"",
            "",
            "com1",
        ] {
            assert!(!valid_name(key));
        }
        assert!(module_name("modules/foo.bar.lua").is_none());
        assert!(module_name("modules/../../x.lua").is_none());
        for (body, reason) in [
            ("return require('me')", "Circular"),
            ("return require('os')", "not found"),
            ("while true do end", "预算"),
        ] {
            let chunk = bundle(
                "return require('me')",
                &Modules::from([("me".into(), body.into())]),
            )
            .unwrap();
            let err = lua::render(&chunk, json!({}), None).unwrap_err();
            assert!(err.contains(reason), "{err}");
        }
        for text in ["\u{1b}Lua".to_string(), "a".repeat(MAX_SOURCE), "\0".into()] {
            assert!(bundle("return {}", &Modules::from([("me".into(), text)])).is_err());
        }
        assert!(bundle(
            "return {}",
            &(0..33)
                .map(|i| (format!("m{i}"), "return 1".into()))
                .collect()
        )
        .is_err());
        let malformed = format!(
            "{}\nregister(\"a\", function(...) -- 1\n中文",
            normalized(LOADER).trim_end()
        );
        assert_eq!(split(&malformed).0, malformed);
    }
}
