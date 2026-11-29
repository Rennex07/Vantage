use serde_json::{Value, json};
use std::{
    ffi::OsStr,
    fs,
    io::{self, Write},
    os::unix::net::UnixDatagram,
    path::PathBuf,
};

pub type ModeKey = [i32; 3];
pub const PREVIEW_SECONDS: u64 = 15;

#[derive(Debug, PartialEq, Eq)]
pub enum Request {
    Preview(ModeKey),
    Keep,
    Revert,
}

fn parse(bytes: &[u8]) -> Option<Request> {
    let text = std::str::from_utf8(bytes).ok()?;
    let mut parts = text.split_ascii_whitespace();
    let request = match parts.next()? {
        "preview" => {
            let mut key = [0; 3];
            for value in &mut key {
                *value = parts.next()?.parse().ok()?;
            }
            if key.iter().any(|&value| value <= 0) {
                return None;
            }
            Request::Preview(key)
        }
        "keep" => Request::Keep,
        "revert" => Request::Revert,
        _ => return None,
    };
    parts.next().is_none().then_some(request)
}

fn paths(socket: &OsStr) -> Option<(PathBuf, PathBuf)> {
    let name = socket.to_str()?;
    if !name.starts_with("wayland-")
        || name.len() > 40
        || !name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
    {
        return None;
    }
    let dir = PathBuf::from(std::env::var_os("XDG_RUNTIME_DIR")?);
    if !dir.is_absolute() {
        return None;
    }
    Some((
        dir.join(format!("vantage-{name}-display.sock")),
        dir.join(format!("vantage-{name}-display.json")),
    ))
}

pub struct Server {
    socket: UnixDatagram,
    socket_path: PathBuf,
    status_path: PathBuf,
}

impl Server {
    pub fn new(socket: &OsStr) -> io::Result<Self> {
        let (socket_path, status_path) =
            paths(socket).ok_or_else(|| io::Error::other("No session runtime path"))?;
        // The caller already owns this Wayland socket name.
        let _ = fs::remove_file(&socket_path);
        let _ = fs::remove_file(&status_path);
        let socket = UnixDatagram::bind(&socket_path)?;
        socket.set_nonblocking(true)?;
        Ok(Self {
            socket,
            socket_path,
            status_path,
        })
    }
    pub fn receive(&self) -> Option<Request> {
        let mut bytes = [0u8; 256];
        let count = self.socket.recv(&mut bytes).ok()?;
        if count >= bytes.len() {
            return None;
        }
        parse(&bytes[..count])
    }
    pub fn publish(
        &self,
        modes: &[ModeKey],
        current: ModeKey,
        preview: bool,
        notice: &str,
    ) -> io::Result<()> {
        let mut temp = tempfile::NamedTempFile::new_in(
            self.status_path
                .parent()
                .ok_or_else(|| io::Error::other("Missing runtime dir"))?,
        )?;
        writeln!(
            temp,
            "{}",
            json!({"modes": modes, "current": current, "preview": preview, "notice": notice})
        )?;
        temp.persist(&self.status_path)?;
        Ok(())
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.socket_path);
        let _ = fs::remove_file(&self.status_path);
    }
}

pub fn status() -> Option<Value> {
    let (_, path) = paths(&std::env::var_os("WAYLAND_DISPLAY")?)?;
    let bytes = fs::read(path).ok()?;
    serde_json::from_slice(&bytes).ok()
}

pub fn request(message: &str) -> io::Result<()> {
    let (path, _) = paths(
        &std::env::var_os("WAYLAND_DISPLAY")
            .ok_or_else(|| io::Error::other("Not a native Vantage session"))?,
    )
    .ok_or_else(|| io::Error::other("No session runtime path"))?;
    UnixDatagram::unbound()?.send_to(message.as_bytes(), path)?;
    Ok(())
}

pub fn key(value: &Value) -> Option<ModeKey> {
    let arr = value.as_array()?;
    if arr.len() != 3 {
        return None;
    }
    Some([
        arr[0].as_i64()?.try_into().ok()?,
        arr[1].as_i64()?.try_into().ok()?,
        arr[2].as_i64()?.try_into().ok()?,
    ])
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn commands_require_exact_positive_mode_or_confirmation() {
        assert_eq!(
            parse(b"preview 1920 1080 60000"),
            Some(Request::Preview([1920, 1080, 60000]))
        );
        assert_eq!(parse(b"keep"), Some(Request::Keep));
        assert_eq!(parse(b"revert"), Some(Request::Revert));
        for invalid in [
            b"preview 0 1080 60000".as_slice(),
            b"preview 1 2",
            b"keep 1",
            b"other",
            b"preview 1 2 -3",
        ] {
            assert_eq!(parse(invalid), None);
        }
    }
}
