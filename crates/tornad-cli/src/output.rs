use indicatif::{MultiProgress, ProgressBar};
use std::io::{IsTerminal, Write};
use std::{cell::RefCell, collections::BTreeMap};
use tornad_client::Event;

pub(crate) fn result(value: &impl serde::Serialize, human: &str, json: bool) -> anyhow::Result<()> {
    let mut out = std::io::stdout().lock();
    if json {
        serde_json::to_writer(&mut out, &serde_json::json!({"v":1,"data":value}))?;
        writeln!(out)?;
    } else {
        write!(out, "{human}")?;
    }
    Ok(())
}
pub(crate) struct Progress {
    json: bool,
    progress: MultiProgress,
    bars: RefCell<BTreeMap<String, ProgressBar>>,
}
impl Progress {
    pub fn new(json: bool) -> Self {
        Self {
            json,
            progress: MultiProgress::new(),
            bars: RefCell::default(),
        }
    }
    pub fn event(&self, event: Event) {
        if self.json {
            if let Ok(line) = serde_json::to_string(&serde_json::json!({"v":1,"event":event})) {
                let _ = writeln!(std::io::stderr().lock(), "{line}");
            }
            return;
        }
        match event {
            Event::Started { name, size } => {
                let bar = if std::io::stderr().is_terminal() {
                    self.progress.add(ProgressBar::new(size))
                } else {
                    ProgressBar::hidden()
                };
                bar.set_message(name.clone());
                self.bars.borrow_mut().insert(name, bar);
            }
            Event::Progress { name, bytes } => {
                if let Some(bar) = self.bars.borrow().get(&name) {
                    bar.set_position(bytes);
                }
            }
            Event::Finished { name } => {
                if let Some(bar) = self.bars.borrow_mut().remove(&name) {
                    bar.finish_and_clear();
                }
            }
            Event::Cached { .. } => {}
            Event::Published {
                id, url, created, ..
            } => {
                let verb = if created {
                    "Published"
                } else {
                    "Already published"
                };
                let _ = writeln!(
                    std::io::stderr().lock(),
                    "{verb}: {url}\nContent id: tornad:{id}"
                );
            }
            Event::Serving { id, address } => {
                let _ = writeln!(std::io::stdout().lock(), "{id}\n{address}");
            }
            Event::Synced { source, seq } => {
                let _ = writeln!(std::io::stderr().lock(), "Synced {source} (sequence {seq})");
            }
            Event::Warning { message } => {
                let _ = writeln!(std::io::stderr().lock(), "Warning: {message}");
            }
        }
    }
}
impl Drop for Progress {
    fn drop(&mut self) {
        let _ = self.progress.clear();
    }
}
