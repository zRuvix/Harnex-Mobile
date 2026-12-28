//! Reads server-sent events out of a stream of bytes, wherever it was cut.

#[derive(Default)]
pub struct Lines {
    rest: Vec<u8>,
    data: String,
}

impl Lines {
    /// Takes the next bytes and gives back the data of every event that is complete now.
    pub fn take(&mut self, bytes: &[u8]) -> Vec<String> {
        self.rest.extend_from_slice(bytes);
        let mut out = vec![];
        let mut from = 0;
        while let Some(end) = self.rest[from..].iter().position(|byte| *byte == b'\n') {
            let line = String::from_utf8_lossy(&self.rest[from..from + end]);
            let line = line.trim_end_matches('\r');
            from += end + 1;
            if line.is_empty() {
                if !self.data.is_empty() {
                    out.push(std::mem::take(&mut self.data));
                }
            } else if let Some(data) = line.strip_prefix("data:") {
                if !self.data.is_empty() {
                    self.data.push('\n');
                }
                self.data.push_str(data.strip_prefix(' ').unwrap_or(data));
            }
        }
        self.rest.drain(..from);
        out
    }

    /// Some servers do not end the last event.
    pub fn end(&mut self) -> Option<String> {
        self.take(b"\n\n").into_iter().next()
    }
}
