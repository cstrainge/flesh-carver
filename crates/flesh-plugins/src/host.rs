//! The side of the app: starts a plugin, tells it what the hand does, and passes on what it
//! asks for. Nothing here ever waits longer than it is told to.

use std::{
    io::{BufRead, BufReader, Write},
    path::{Path, PathBuf},
    process::{Child, ChildStdin, Command, Stdio},
    sync::mpsc::{self, Receiver, RecvTimeoutError, Sender, TryRecvError},
    time::{Duration, Instant},
};

use serde::Deserialize;
use serde_json::{Value, json};

use crate::{
    Manifest,
    engine::{self, HOST_FLAG, Line},
};

/// Where a plugin runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Way {
    /// In a process of its own, so that nothing it does can take the app along.
    Process,
    /// On a thread of the app. Only here to compare.
    Thread,
}

/// How far a plugin is with what it was told last.
#[derive(Clone, Debug, PartialEq)]
pub enum Step {
    /// Still at it. Ask again for the next image.
    Working,
    Done(Value),
    /// It threw something, or is gone. It starts anew the next time.
    Failed(String),
}

#[derive(Deserialize)]
#[serde(tag = "is", rename_all = "lowercase")]
enum Said {
    Ready,
    Ask {
        ask: Value,
    },
    Log {
        text: String,
    },
    Done {
        value: Value,
    },
    Failed {
        why: String,
    },
    /// It ended for good.
    Gone {
        why: String,
    },
}

enum Mouth {
    Pipe(Child, ChildStdin),
    Thread(Sender<String>),
}

struct Running {
    mouth: Mouth,
    ears: Receiver<String>,
}

impl Drop for Running {
    fn drop(&mut self) {
        if let Mouth::Pipe(child, _) = &mut self.mouth {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

pub struct Plugin {
    pub manifest: Manifest,
    main: PathBuf,
    program: PathBuf,
    way: Way,
    running: Option<Running>,
}

impl Plugin {
    /// Reads what a plugin says about itself. It only starts when it is needed. `program` is
    /// what to run for its process, which is this one unless a test says otherwise.
    pub fn open(folder: &Path, program: Option<PathBuf>, way: Way) -> Result<Self, String> {
        let manifest = Manifest::read(folder)?;
        let own = std::env::current_exe().map_err(|error| error.to_string());
        Ok(Self {
            main: folder
                .join(&manifest.main)
                .canonicalize()
                .map_err(|e| e.to_string())?,
            manifest,
            program: program.map_or(own, Ok)?,
            way,
            running: None,
        })
    }

    pub fn is_running(&self) -> bool {
        self.running.is_some()
    }

    fn start(&self) -> Result<Running, String> {
        let (heard, ears) = mpsc::channel();
        let mouth = match self.way {
            Way::Process => {
                let mut command = Command::new(&self.program);
                command.arg(HOST_FLAG).arg(&self.main);
                // It has no business with what else this computer has in its environment.
                command.env_clear();
                #[cfg(windows)]
                if let Some(root) = std::env::var_os("SystemRoot") {
                    command.env("SystemRoot", root);
                }
                command.stdin(Stdio::piped()).stdout(Stdio::piped());
                let mut child = command.spawn().map_err(|error| error.to_string())?;
                let (Some(to), Some(from)) = (child.stdin.take(), child.stdout.take()) else {
                    return Err("it has no pipes".into());
                };
                std::thread::spawn(move || {
                    for line in BufReader::new(from).lines().map_while(Result::ok) {
                        if heard.send(line).is_err() {
                            break;
                        }
                    }
                });
                Mouth::Pipe(child, to)
            }
            Way::Thread => {
                let (to, from) = mpsc::channel();
                let main = self.main.clone();
                std::thread::spawn(move || {
                    let failed = heard.clone();
                    if let Err(why) = engine::run(&main, Line::Threads(from, heard)) {
                        let _ = failed
                            .send(json!({ "is": "gone", "why": engine::fatal(&why) }).to_string());
                    }
                });
                Mouth::Thread(to)
            }
        };
        Ok(Running { mouth, ears })
    }

    /// Starts it ahead of time, so that the first drag does not have to wait for that.
    pub fn warm(&mut self) {
        if self.running.is_none() {
            // What is wrong comes up again when it is needed.
            self.running = self.start().ok();
        }
    }

    /// Tells it something. What it does about that comes with [`go_on`](Self::go_on).
    pub fn tell(&mut self, what: &Value) -> Result<(), String> {
        if self.running.is_none() {
            self.running = Some(self.start()?);
        }
        self.write(what)
    }

    fn write(&mut self, what: &Value) -> Result<(), String> {
        let gone = || "it stopped".to_owned();
        let running = self.running.as_mut().ok_or_else(gone)?;
        match &mut running.mouth {
            Mouth::Pipe(_, to) => {
                let text = format!("{what}\n");
                to.write_all(text.as_bytes()).map_err(|_| gone())
            }
            Mouth::Thread(to) => to.send(what.to_string()).map_err(|_| gone()),
        }
    }

    /// Lets it work for at most this long, and answers what it asks.
    pub fn go_on(
        &mut self,
        most: Duration,
        mut answer: impl FnMut(&Value) -> Result<Value, String>,
    ) -> Step {
        let until = Instant::now() + most;
        loop {
            let Some(running) = &self.running else {
                return Step::Failed("it is not running".into());
            };
            let left = until.saturating_duration_since(Instant::now());
            let said = match hear(&running.ears, left) {
                Ok(said) => said,
                Err(RecvTimeoutError::Timeout) => return Step::Working,
                Err(RecvTimeoutError::Disconnected) => {
                    self.stop();
                    return Step::Failed("it crashed".into());
                }
            };
            match serde_json::from_str(&said) {
                Ok(Said::Ready) => {}
                Ok(Said::Log { text }) => eprintln!("[{}] {text}", self.manifest.id),
                Ok(Said::Done { value }) => return Step::Done(value),
                Ok(Said::Failed { why }) => return Step::Failed(why),
                Ok(Said::Gone { why }) => {
                    self.stop();
                    return Step::Failed(why);
                }
                Ok(Said::Ask { ask }) => {
                    let reply = match answer(&ask) {
                        Ok(value) => json!({ "ok": value }),
                        Err(why) => json!({ "no": why }),
                    };
                    if let Err(why) = self.write(&reply) {
                        self.stop();
                        return Step::Failed(why);
                    }
                }
                Err(_) => eprintln!("[{}] {said}", self.manifest.id),
            }
        }
    }

    /// Ends it at once, whatever it is doing. It starts again when it is needed.
    pub fn stop(&mut self) {
        self.running = None;
    }
}

/// Waits for the next word, for at most this long.
///
/// Whoever sleeps for 4 ms is only woken after 15 to 20 on Windows and on some Macs, which is
/// longer than an image takes. So a short wait stays awake.
fn hear(ears: &Receiver<String>, most: Duration) -> Result<String, RecvTimeoutError> {
    if most > Duration::from_millis(20) {
        return ears.recv_timeout(most);
    }
    let until = Instant::now() + most;
    loop {
        match ears.try_recv() {
            Ok(said) => return Ok(said),
            Err(TryRecvError::Disconnected) => return Err(RecvTimeoutError::Disconnected),
            Err(TryRecvError::Empty) if Instant::now() >= until => {
                return Err(RecvTimeoutError::Timeout);
            }
            Err(TryRecvError::Empty) => std::thread::yield_now(),
        }
    }
}
