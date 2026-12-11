#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Activity {
    pub client_id: String,
    pub details: String,
    pub state: String,
    pub large_image: String,
    pub large_text: String,
    pub small_image: Option<String>,
    pub small_text: Option<String>,
    pub start_timestamp: Option<u64>,
}

#[cfg(windows)]
mod platform {
    use super::Activity;
    use serde_json::{Value, json};
    use std::fs::File;
    use std::io::{self, Read, Write};
    use std::sync::OnceLock;
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::sync::mpsc::{self, Sender};
    use std::thread;

    static UPDATES: OnceLock<Sender<Option<Activity>>> = OnceLock::new();

    pub fn set_activity(activity: Option<Activity>) {
        let sender = UPDATES.get_or_init(|| {
            let (tx, rx) = mpsc::channel();
            let _ = thread::Builder::new()
                .name("fed-discord-rpc".to_string())
                .spawn(move || run_worker(rx));
            tx
        });
        let _ = sender.send(activity);
    }

    fn run_worker(rx: mpsc::Receiver<Option<Activity>>) {
        let mut connected_id = None::<String>;
        let mut pipe = None::<File>;
        let mut last_activity = None::<Option<Activity>>;

        while let Ok(activity) = rx.recv() {
            if last_activity.as_ref() == Some(&activity)
                && (activity.is_none() || pipe.is_some())
            {
                continue;
            }

            if let Some(next) = activity.as_ref()
                && connected_id.as_deref() != Some(next.client_id.as_str())
            {
                if let Some(pipe) = pipe.as_mut() {
                    let _ = send_activity(pipe, None);
                }
                pipe = connect(&next.client_id).ok();
                connected_id = pipe.as_ref().map(|_| next.client_id.clone());
            }

            if activity.is_none() {
                let failed = pipe
                    .as_mut()
                    .is_some_and(|connection| send_activity(connection, None).is_err());
                if failed {
                    pipe = None;
                    connected_id = None;
                }
                last_activity = Some(None);
                continue;
            }

            let Some(next) = activity.as_ref() else {
                continue;
            };
            let Some(connection) = pipe.as_mut() else {
                last_activity = None;
                continue;
            };
            if send_activity(connection, Some(next)).is_ok() {
                last_activity = Some(activity);
            } else {
                pipe = None;
                connected_id = None;
                last_activity = None;
            }
        }

        if let Some(pipe) = pipe.as_mut() {
            let _ = send_activity(pipe, None);
        }
    }

    fn connect(client_id: &str) -> io::Result<File> {
        let mut last_error = None;
        for index in 0..10 {
            let pipe_name = format!(r"\\?\pipe\discord-ipc-{index}");
            let opened = std::fs::OpenOptions::new()
                .read(true)
                .write(true)
                .open(pipe_name);
            let mut pipe = match opened {
                Ok(pipe) => pipe,
                Err(error) => {
                    last_error = Some(error);
                    continue;
                }
            };

            let hello = json!({"v": 1, "client_id": client_id});
            if write_frame(&mut pipe, 0, &hello).is_ok()
                && read_frame(&mut pipe).is_ok()
            {
                return Ok(pipe);
            }
        }
        Err(last_error.unwrap_or_else(|| {
            io::Error::new(io::ErrorKind::NotFound, "Discord RPC pipe is unavailable")
        }))
    }

    fn send_activity(pipe: &mut File, activity: Option<&Activity>) -> io::Result<()> {
        static NONCE: AtomicU64 = AtomicU64::new(1);

        let activity_value = activity.map(|activity| {
            let mut assets = json!({
                "large_image": activity.large_image,
                "large_text": activity.large_text,
            });
            if let Some(small_image) = &activity.small_image {
                assets["small_image"] = json!(small_image);
            }
            if let Some(small_text) = &activity.small_text {
                assets["small_text"] = json!(small_text);
            }
            let mut value = json!({
                "details": activity.details,
                "state": activity.state,
                "assets": assets,
            });
            if let Some(start) = activity.start_timestamp {
                value["timestamps"] = json!({"start": start});
            }
            value
        });
        let payload = json!({
            "cmd": "SET_ACTIVITY",
            "args": {
                "pid": std::process::id(),
                "activity": activity_value,
            },
            "nonce": format!("fed-{}", NONCE.fetch_add(1, Ordering::Relaxed)),
        });
        write_frame(pipe, 1, &payload)?;
        let (_, response) = read_frame(pipe)?;
        if response.get("evt").and_then(Value::as_str) == Some("ERROR") {
            return Err(io::Error::other(response.to_string()));
        }
        Ok(())
    }

    fn write_frame(pipe: &mut File, opcode: u32, payload: &Value) -> io::Result<()> {
        let bytes = serde_json::to_vec(payload)
            .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
        let length = u32::try_from(bytes.len())
            .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "RPC frame is too large"))?;
        let mut frame = Vec::with_capacity(8 + bytes.len());
        frame.extend_from_slice(&opcode.to_le_bytes());
        frame.extend_from_slice(&length.to_le_bytes());
        frame.extend_from_slice(&bytes);
        pipe.write_all(&frame)?;
        pipe.flush()
    }

    fn read_frame(pipe: &mut File) -> io::Result<(u32, Value)> {
        let mut header = [0u8; 8];
        pipe.read_exact(&mut header)?;
        let opcode = u32::from_le_bytes(header[..4].try_into().expect("four-byte opcode"));
        let length = u32::from_le_bytes(header[4..].try_into().expect("four-byte length"));
        if length > 1_048_576 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "Discord RPC response exceeded the frame limit",
            ));
        }
        let mut bytes = vec![0u8; length as usize];
        pipe.read_exact(&mut bytes)?;
        let value = serde_json::from_slice(&bytes)
            .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
        Ok((opcode, value))
    }
}

#[cfg(windows)]
pub use platform::set_activity;

#[cfg(not(windows))]
pub fn set_activity(_activity: Option<Activity>) {}
