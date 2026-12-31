//! A specification printed as a command's answer.

use super::Out;

impl Out {
    /// A specification as its `spec show` printed it: its text as it is,
    /// or, with `--json`, the JSON it holds as the command's answer, never
    /// a block another program would have to unwrap.
    pub fn document(&mut self, shown: &str) -> anyhow::Result<()> {
        match self.is_json() {
            true => self.reply(&serde_json::from_str::<serde_json::Value>(shown)?),
            false => self.data(shown.as_bytes()),
        }
        Ok(())
    }
}
