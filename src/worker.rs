use crate::scan::{self, Counts, Node, Progress};
use serde::{Deserialize, Serialize};
use std::io::{self, BufReader, BufWriter, Read, Write};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::{mpsc, Arc};
use std::time::{Duration, Instant};

#[derive(Serialize, Deserialize)]
enum Event {
    Progress(Counts),
    Finished(Result<(Node, Counts), String>),
}

pub struct Job {
    child: Child,
    events: mpsc::Receiver<Event>,
    counts: Counts,
    started: Instant,
}

impl Job {
    pub fn start(target: &Path, is_root: bool) -> io::Result<Self> {
        let mut child = Command::new(std::env::current_exe()?)
            .arg("--scan-worker")
            .arg(target)
            .arg(if is_root { "root" } else { "subtree" })
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()?;
        let pipe = child.stdout.take().expect("канал результатов сканирования");
        let (send, events) = mpsc::channel();
        let started = Instant::now();
        let job = Self {
            child,
            events,
            counts: Counts::default(),
            started,
        };
        std::thread::Builder::new()
            .stack_size(16 << 20)
            .spawn(move || {
                let mut pipe = BufReader::new(pipe);
                loop {
                    let event: Event = match bincode::deserialize_from(&mut pipe) {
                        Ok(event) => event,
                        Err(e) => Event::Finished(Err(format!(
                            "Процесс сканирования завершился без результата. {e}"
                        ))),
                    };
                    let finished = matches!(event, Event::Finished(_));
                    if send.send(event).is_err() || finished {
                        break;
                    }
                }
            })?;
        Ok(job)
    }

    pub fn poll(&mut self) -> Option<Result<(Node, Counts), String>> {
        loop {
            match self.events.try_recv() {
                Ok(Event::Progress(counts)) => self.counts = counts,
                Ok(Event::Finished(result)) => return Some(result),
                Err(mpsc::TryRecvError::Empty) => return None,
                Err(mpsc::TryRecvError::Disconnected) => {
                    return Some(Err("Связь с процессом сканирования потеряна.".into()));
                }
            }
        }
    }

    pub fn progress(&self) -> (&Counts, Duration) {
        (&self.counts, self.started.elapsed())
    }
}

impl Drop for Job {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

pub fn run(path: &Path, is_root: bool) -> bincode::Result<()> {
    // При закрытии окна или аварии родителя Windows закрывает входной канал.
    std::thread::spawn(|| {
        let _ = io::stdin().read(&mut [0]);
        std::process::exit(0);
    });

    let progress = Arc::new(Progress::default());
    let reporter = Arc::clone(&progress);
    let (stop, wait) = mpsc::channel();
    let reporting = std::thread::spawn(move || {
        while let Err(mpsc::RecvTimeoutError::Timeout) =
            wait.recv_timeout(Duration::from_millis(150))
        {
            let mut pipe = io::stdout().lock();
            if bincode::serialize_into(&mut pipe, &Event::Progress(reporter.counts())).is_err()
                || pipe.flush().is_err()
            {
                break;
            }
        }
    });
    let name = if is_root {
        path.as_os_str().to_os_string()
    } else {
        path.file_name().unwrap_or(path.as_os_str()).to_os_string()
    };
    let result = scan::scan(path, name, &progress)
        .map(|node| (node, progress.counts()))
        .map_err(|e| format!("Не удалось прочитать папку «{}». {e}", path.display()));
    let _ = stop.send(());
    let _ = reporting.join();
    let mut pipe = BufWriter::new(io::stdout().lock());
    bincode::serialize_into(&mut pipe, &Event::Finished(result))?;
    pipe.flush()?;
    Ok(())
}
