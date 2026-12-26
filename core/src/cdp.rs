//! Chrome DevTools Protocol over a private pipe (no open port, so no other program can drive the browser).
use anyhow::{Context, Result, anyhow, bail};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::sync::{broadcast, mpsc, oneshot};

/// What is said where a page has closed.
pub const GONE: &str = "that tab was closed";

type Reply = oneshot::Sender<Result<Value>>;
type Pending = Arc<Mutex<HashMap<u64, (Option<String>, Reply)>>>;

pub struct Cdp {
    tx: mpsc::UnboundedSender<Vec<u8>>,
    next: AtomicU64,
    pending: Pending,
    pub events: broadcast::Sender<Arc<Value>>,
    child: tokio::sync::Mutex<tokio::process::Child>,
    pub pid: u32,
}

pub struct Launch {
    pub exe: PathBuf,
    pub profile: PathBuf,
    pub headless: bool,
    pub url: String,
    pub size: (u32, u32),
}

/// First browser found, own Chromium builds last. `DIVE_BROWSER` wins.
pub fn find_browser() -> Result<PathBuf> {
    if let Ok(p) = std::env::var("DIVE_BROWSER") {
        return Ok(p.into());
    }
    let path = std::env::var("PATH").unwrap_or_default();
    for name in ["google-chrome", "google-chrome-stable", "chromium", "chromium-browser", "brave-browser", "microsoft-edge"] {
        for dir in path.split(':') {
            let p = PathBuf::from(dir).join(name);
            if p.exists() {
                return Ok(p);
            }
        }
    }
    bail!("no Chrome, Chromium, Brave or Edge found; set DIVE_BROWSER")
}

fn pipe() -> Result<(OwnedFd, OwnedFd)> {
    let mut fds = [0i32; 2];
    // SAFETY: fds is a valid two-element buffer; the returned descriptors are owned right away.
    if unsafe { libc::pipe2(fds.as_mut_ptr(), libc::O_CLOEXEC) } != 0 {
        return Err(std::io::Error::last_os_error().into());
    }
    Ok(unsafe { (OwnedFd::from_raw_fd(fds[0]), OwnedFd::from_raw_fd(fds[1])) })
}

impl Cdp {
    pub fn launch(l: &Launch) -> Result<Arc<Cdp>> {
        std::fs::create_dir_all(&l.profile)?;
        let (child_in, our_out) = pipe()?;
        let (our_in, child_out) = pipe()?;
        let (r, w) = (child_in.as_raw_fd(), child_out.as_raw_fd());
        let mut cmd = tokio::process::Command::new(&l.exe);
        // Set by any Electron app we were started from; Chrome would take that app's name for its windows.
        cmd.env_remove("CHROME_DESKTOP");
        cmd.arg("--remote-debugging-pipe")
            .arg(format!("--user-data-dir={}", l.profile.display()))
            .args([
                "--no-first-run",
                "--no-default-browser-check",
                "--disable-features=Translate,MediaRouter",
                "--disable-background-timer-throttling",
                "--disable-renderer-backgrounding",
                "--disable-backgrounding-occluded-windows",
                // A window that is covered may draw only once a second, and a page that loads would wait for that.
                "--disable-gpu-vsync",
                "--force-renderer-accessibility=basic",
                "--autoplay-policy=no-user-gesture-required",
            ]);
        if l.headless {
            cmd.arg("--headless=new").arg(format!("--window-size={},{}", l.size.0, l.size.1));
        } else if std::env::var_os("DISPLAY").is_some_and(|d| !d.is_empty()) {
            // Under XWayland the page knows its real screen position, which Wayland hides.
            cmd.arg("--ozone-platform=x11");
        }
        cmd.arg(&l.url);
        cmd.stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(if std::env::var_os("DIVE_DEBUG").is_some() { std::process::Stdio::inherit() } else { std::process::Stdio::null() })
            .kill_on_drop(true);
        // SAFETY: only async-signal-safe calls between fork and exec. The descriptors are first moved out of the way so
        // that neither dup2 can overwrite the other's source.
        unsafe {
            cmd.pre_exec(move || {
                let r2 = libc::fcntl(r, libc::F_DUPFD_CLOEXEC, 10);
                let w2 = libc::fcntl(w, libc::F_DUPFD_CLOEXEC, 10);
                if r2 < 0 || w2 < 0 || libc::dup2(r2, 3) < 0 || libc::dup2(w2, 4) < 0 {
                    return Err(std::io::Error::last_os_error());
                }
                Ok(())
            });
        }
        let child = cmd.spawn().with_context(|| format!("starting {}", l.exe.display()))?;
        drop((child_in, child_out));

        let (tx, mut rx) = mpsc::unbounded_channel::<Vec<u8>>();
        let pending: Pending = Default::default();
        let (events, _) = broadcast::channel(1024);
        let mut out = tokio::net::unix::pipe::Sender::from_owned_fd_unchecked(nonblock(our_out)?)?;
        tokio::spawn(async move {
            while let Some(buf) = rx.recv().await {
                if out.write_all(&buf).await.is_err() {
                    break;
                }
            }
        });
        let input = tokio::net::unix::pipe::Receiver::from_owned_fd_unchecked(nonblock(our_in)?)?;
        let (p2, ev) = (pending.clone(), events.clone());
        tokio::spawn(async move {
            let mut r = BufReader::with_capacity(1 << 16, input);
            let mut buf = Vec::new();
            loop {
                buf.clear();
                match r.read_until(0, &mut buf).await {
                    Ok(n) if n > 0 => {}
                    _ => break,
                }
                buf.pop();
                let Ok(mut m) = serde_json::from_slice::<Value>(&buf) else { continue };
                if let Some(id) = m["id"].as_u64() {
                    if let Some((_, tx)) = p2.lock().unwrap().remove(&id) {
                        let _ = tx.send(match m.get("error") {
                            // It closed just before.
                            Some(e) if e["message"] == "Session with given id not found." => Err(anyhow!(GONE)),
                            Some(e) => Err(anyhow!("{}", e["message"].as_str().unwrap_or("browser error"))),
                            None => Ok(m["result"].take()),
                        });
                    }
                } else {
                    // Nothing sent to a closed tab is ever answered.
                    if m["method"] == "Target.detachedFromTarget" {
                        let gone = m["params"]["sessionId"].as_str();
                        for (_, (_, tx)) in p2.lock().unwrap().extract_if(|_, (s, _)| s.as_deref() == gone) {
                            let _ = tx.send(Err(anyhow!(GONE)));
                        }
                    }
                    let _ = ev.send(Arc::new(m));
                }
            }
            for (_, (_, tx)) in p2.lock().unwrap().drain() {
                let _ = tx.send(Err(anyhow!("the browser closed")));
            }
            let _ = ev.send(Arc::new(json!({"method": "Dive.closed"})));
        });
        Ok(Arc::new(Cdp { tx, next: AtomicU64::new(1), pending, events, pid: child.id().unwrap_or(0), child: child.into() }))
    }

    /// Waits until the browser has let go of its profile, so a new one can use it.
    pub async fn end(&self) {
        let mut c = self.child.lock().await;
        if tokio::time::timeout(Duration::from_secs(3), c.wait()).await.is_err() {
            let _ = c.kill().await;
        }
    }

    /// Queues a command and returns the receiver, so callers can pipeline without waiting.
    pub fn send(&self, session: Option<&str>, method: &str, params: Value) -> oneshot::Receiver<Result<Value>> {
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        let mut m = json!({"id": id, "method": method, "params": params});
        if let Some(s) = session {
            m["sessionId"] = s.into();
        }
        let (tx, rx) = oneshot::channel();
        self.pending.lock().unwrap().insert(id, (session.map(Into::into), tx));
        let mut buf = serde_json::to_vec(&m).expect("json");
        buf.push(0);
        if self.tx.send(buf).is_err()
            && let Some((_, tx)) = self.pending.lock().unwrap().remove(&id)
        {
            let _ = tx.send(Err(anyhow!("the browser closed")));
        }
        rx
    }

    pub async fn call(&self, session: Option<&str>, method: &str, params: Value) -> Result<Value> {
        let (what, t) = (params["expression"].as_str().map(|e| e.chars().take(60).collect::<String>()).unwrap_or_default(), std::time::Instant::now());
        // Also when whoever asked gives up first.
        let _slow = OnDrop(move || {
            if t.elapsed() > Duration::from_millis(300) {
                crate::trace(&format!("slow: {method} {what} {} ms", t.elapsed().as_millis()));
            }
        });
        let rx = self.send(session, method, params);
        tokio::time::timeout(Duration::from_secs(30), rx)
            .await
            .map_err(|_| anyhow!("{method} timed out"))?
            .map_err(|_| anyhow!("the browser closed"))?
    }
}

struct OnDrop<F: FnMut()>(F);

impl<F: FnMut()> Drop for OnDrop<F> {
    fn drop(&mut self) {
        (self.0)()
    }
}

fn nonblock(fd: OwnedFd) -> Result<OwnedFd> {
    // SAFETY: plain fcntl on a descriptor we own.
    unsafe {
        let fl = libc::fcntl(fd.as_raw_fd(), libc::F_GETFL);
        if fl < 0 || libc::fcntl(fd.as_raw_fd(), libc::F_SETFL, fl | libc::O_NONBLOCK) < 0 {
            return Err(std::io::Error::last_os_error().into());
        }
    }
    Ok(fd)
}
