use super::{failure, Session, MAX_REQUEST_BYTES, MAX_RESULT_BYTES};
use serde_json::Value;
use std::{
    io::{BufRead, Write},
    path::Path,
};
enum Frame {
    Message(Vec<u8>),
    Eof,
    Oversized,
    Incomplete,
}
fn frame(reader: &mut impl BufRead) -> std::io::Result<Frame> {
    let mut line = Vec::new();
    loop {
        let chunk = reader.fill_buf()?;
        if chunk.is_empty() {
            return Ok(if line.is_empty() {
                Frame::Eof
            } else {
                Frame::Incomplete
            });
        }
        let n = chunk
            .iter()
            .position(|b| *b == b'\n')
            .map(|i| i + 1)
            .unwrap_or(chunk.len());
        if line.len() + n > MAX_REQUEST_BYTES {
            return Ok(Frame::Oversized);
        }
        let complete = chunk[n - 1] == b'\n';
        line.extend_from_slice(&chunk[..n]);
        reader.consume(n);
        if complete {
            return Ok(Frame::Message(line));
        }
    }
}
pub fn serve(root: &Path, mut reader: impl BufRead, mut writer: impl Write) -> Result<(), String> {
    let mut session = Session::new(root);
    loop {
        let (response, stop) = match frame(&mut reader).map_err(|_| "MCP stdin read failed")? {
            Frame::Eof => break,
            Frame::Oversized => (
                Some(failure(
                    Value::Null,
                    -32600,
                    "MCP request exceeds 1 MiB; connection closed",
                )),
                true,
            ),
            Frame::Incomplete => (
                Some(failure(
                    Value::Null,
                    -32700,
                    "Incomplete newline-delimited JSON-RPC frame",
                )),
                true,
            ),
            Frame::Message(bytes) => {
                if bytes.iter().all(u8::is_ascii_whitespace) {
                    continue;
                }
                match serde_json::from_slice::<Value>(&bytes) {
                    Ok(value) => (session.handle(value), false),
                    Err(_) => (
                        Some(failure(
                            Value::Null,
                            -32700,
                            "Invalid UTF-8 JSON-RPC message",
                        )),
                        false,
                    ),
                }
            }
        };
        if let Some(response) = response {
            let mut bytes =
                serde_json::to_vec(&response).map_err(|_| "MCP result encoding failed")?;
            if bytes.len() > MAX_RESULT_BYTES {
                bytes = serde_json::to_vec(&failure(
                    response.get("id").cloned().unwrap_or(Value::Null),
                    -32603,
                    "MCP result exceeds 2 MiB; reduce preview size or package content",
                ))
                .map_err(|_| "MCP error encoding failed")?;
            }
            bytes.push(b'\n');
            if let Err(e) = writer.write_all(&bytes).and_then(|_| writer.flush()) {
                if e.kind() == std::io::ErrorKind::BrokenPipe {
                    return Ok(());
                }
                return Err("MCP stdout write failed".into());
            }
        }
        if stop {
            break;
        }
    }
    Ok(())
}
