// Optional per-process loopback PTT. No config file or token logging.
use std::{
    io::{self, Read, Write},
    net::{Ipv4Addr, SocketAddr, TcpStream},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, TryRecvError},
        Arc,
    },
    thread,
    time::{Duration, Instant},
};

const LIMIT: Duration = Duration::from_millis(1500);
pub fn drain_limit(bridge_enabled: bool) -> Duration {
    Duration::from_millis(if bridge_enabled { 1800 } else { 550 })
}
const MAX_REPLY: usize = 64;
const CANCEL: &[u8] = b"CANCEL\n";
const END: &[u8] = b"END\n";

pub enum Mode {
    Disabled,
    Invalid,
    Enabled(Config),
}

impl Mode {
    pub fn from_env() -> Self {
        Self::parse(
            std::env::var_os("SAYHAND_RUSTMOTE_KEY"),
            std::env::var_os("SAYHAND_RUSTMOTE_PORT"),
        )
    }

    fn parse(key: Option<std::ffi::OsString>, port: Option<std::ffi::OsString>) -> Self {
        if key.is_none() && port.is_none() {
            return Self::Disabled;
        }
        let (Some(key), Some(port)) = (key, port) else {
            return Self::Invalid;
        };
        let (Ok(key), Ok(port)) = (key.into_string(), port.into_string()) else {
            return Self::Invalid;
        };
        let Ok(port) = port.parse::<u16>() else {
            return Self::Invalid;
        };
        if port == 0
            || key.len() != 64
            || !key
                .bytes()
                .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
        {
            return Self::Invalid;
        }
        Self::Enabled(Config { key, port })
    }
}

#[derive(Clone)]
pub struct Config {
    key: String,
    port: u16,
}

pub struct Pending {
    rx: Receiver<io::Result<Ticket>>,
    canceled: Arc<AtomicBool>,
    deadline: Instant,
}
impl Drop for Pending {
    fn drop(&mut self) {
        self.canceled.store(true, Ordering::Release);
    }
}

impl Pending {
    pub fn start(config: &Config) -> io::Result<Self> {
        let config = config.clone();
        let (tx, rx) = mpsc::sync_channel(1);
        let deadline = Instant::now() + LIMIT;
        let canceled = Arc::new(AtomicBool::new(false));
        let worker_cancel = Arc::clone(&canceled);
        // Bluetooth notifications and audio never wait on a network timeout.
        thread::Builder::new()
            .name("sayhand-ptt".into())
            .spawn(move || {
                // If the consumer was canceled, dropping the unsent Ticket cancels the peer.
                let _ = tx.send(connect_until(&config, deadline, &worker_cancel));
            })?;
        Ok(Self {
            rx,
            canceled,
            deadline,
        })
    }

    pub fn poll(&self) -> Option<io::Result<Ticket>> {
        if Instant::now() >= self.deadline {
            return Some(Err(io::Error::new(io::ErrorKind::TimedOut, "PTT deadline")));
        }
        match self.rx.try_recv() {
            Ok(r) => Some(r),
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => Some(Err(io::Error::other("PTT worker ended"))),
        }
    }
}

fn remaining(until: Instant) -> io::Result<Duration> {
    let d = until.saturating_duration_since(Instant::now());
    if d.is_zero() {
        Err(io::Error::new(io::ErrorKind::TimedOut, "PTT deadline"))
    } else {
        Ok(d)
    }
}

#[cfg(test)]
fn connect(config: &Config, limit: Duration) -> io::Result<Ticket> {
    connect_until(config, Instant::now() + limit, &AtomicBool::new(false))
}

fn connect_until(config: &Config, deadline: Instant, canceled: &AtomicBool) -> io::Result<Ticket> {
    if canceled.load(Ordering::Acquire) {
        return Err(io::Error::other("PTT canceled"));
    }
    let addr = SocketAddr::from((Ipv4Addr::LOCALHOST, config.port));
    let mut stream = TcpStream::connect_timeout(&addr, remaining(deadline)?)?;
    if canceled.load(Ordering::Acquire) {
        return Err(io::Error::other("PTT canceled"));
    }
    stream.set_nodelay(true)?;
    stream.set_write_timeout(Some(remaining(deadline)?))?;
    stream.write_all(format!("SAYHAND_PTT/1 {} BEGIN\n", config.key).as_bytes())?;
    // Byte-by-byte with a single absolute deadline; no unbounded read_line.
    let mut line = Vec::new();
    while line.len() < MAX_REPLY {
        if canceled.load(Ordering::Acquire) {
            return Err(io::Error::other("PTT canceled"));
        }
        stream.set_read_timeout(Some(remaining(deadline)?.min(Duration::from_millis(25))))?;
        let mut b = [0];
        match stream.read(&mut b) {
            Ok(1) => (),
            Ok(_) => return Err(io::Error::other("PTT disconnected")),
            Err(e)
                if matches!(
                    e.kind(),
                    io::ErrorKind::TimedOut
                        | io::ErrorKind::WouldBlock
                        | io::ErrorKind::Interrupted
                ) =>
            {
                continue
            }
            Err(e) => return Err(e),
        }
        if b[0] == b'\n' {
            let hwnd = parse_ready(&line)
                .ok_or_else(|| io::Error::other("SayHand did not grant focus"))?;
            stream.set_nonblocking(true)?;
            return Ok(Ticket {
                stream,
                hwnd,
                completed: false,
            });
        }
        line.push(b[0]);
    }
    Err(io::Error::other("Invalid PTT reply"))
}

fn parse_ready(line: &[u8]) -> Option<usize> {
    let s = std::str::from_utf8(line).ok()?.strip_prefix("READY ")?;
    if s.is_empty() || !s.bytes().all(|c| c.is_ascii_digit()) {
        return None;
    }
    s.parse::<usize>().ok().filter(|n| *n != 0)
}

pub struct Ticket {
    stream: TcpStream,
    hwnd: usize,
    completed: bool,
}

impl Ticket {
    pub fn hwnd(&self) -> usize {
        self.hwnd
    }

    pub fn alive(&self) -> bool {
        // Only READY is legal until END. EOF, error or unsolicited data cancels.
        let mut b = [0];
        matches!(self.stream.peek(&mut b), Err(e) if e.kind() == io::ErrorKind::WouldBlock)
    }

    pub fn finish(mut self, released: bool, focused: bool, drained: bool) -> bool {
        // Nonblocking short write; a partial/failed line is fail-closed at peer.
        if released
            && focused
            && drained
            && self.alive()
            && self.stream.write(END).is_ok_and(|n| n == END.len())
        {
            self.completed = true;
            true
        } else {
            false
        }
    }
}

impl Drop for Ticket {
    fn drop(&mut self) {
        if !self.completed {
            let _ = self.stream.write(CANCEL);
        }
        // EOF is also cancellation unless a complete END was received.
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        io::{BufRead, BufReader},
        net::TcpListener,
    };

    fn listener() -> (TcpListener, Config) {
        let l = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let c = Config {
            key: "a".repeat(64),
            port: l.local_addr().unwrap().port(),
        };
        (l, c)
    }

    fn begin(l: TcpListener) -> TcpStream {
        let (s, _) = l.accept().unwrap();
        s.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
        let mut line = String::new();
        BufReader::new(&s).read_line(&mut line).unwrap();
        assert_eq!(line, format!("SAYHAND_PTT/1 {} BEGIN\n", "a".repeat(64)));
        s
    }

    #[test]
    fn disabled_and_invalid() {
        assert!(matches!(Mode::parse(None, None), Mode::Disabled));
        assert_eq!(drain_limit(false), Duration::from_millis(550));
        assert_eq!(drain_limit(true), Duration::from_millis(1800));
        #[cfg(unix)]
        {
            use std::os::unix::ffi::OsStringExt;
            assert!(matches!(
                Mode::parse(
                    Some(std::ffi::OsString::from_vec(vec![255])),
                    Some("18770".into())
                ),
                Mode::Invalid
            ));
        }
        assert!(matches!(
            Mode::parse(None, Some("bad".into())),
            Mode::Invalid
        ));
        assert!(matches!(
            Mode::parse(Some("a".repeat(64).into()), None),
            Mode::Invalid
        ));
        for (key, port) in [
            ("A".repeat(64), "42"),
            ("a".repeat(64), "0"),
            ("a".repeat(63), "1"),
            ("a".repeat(64), "65536"),
        ] {
            assert!(matches!(
                Mode::parse(Some(key.into()), Some(port.into())),
                Mode::Invalid
            ));
        }
        assert!(matches!(
            Mode::parse(Some("a".repeat(64).into()), Some("18770".into())),
            Mode::Enabled(_)
        ));
        assert_eq!(parse_ready(b"READY 12"), Some(12));
        for r in [
            b"READY 0".as_slice(),
            b"READY +1",
            b"READY 1 garbage",
            b"BUSY",
            b"REJECT",
        ] {
            assert_eq!(parse_ready(r), None);
        }
    }

    #[test]
    fn ready_then_end_only() {
        let (l, c) = listener();
        let server = thread::spawn(move || {
            let mut s = begin(l);
            s.write_all(b"READY 123\n").unwrap();
            let mut rest = String::new();
            s.read_to_string(&mut rest).unwrap();
            assert_eq!(rest, "END\n");
        });
        let t = connect(&c, LIMIT).unwrap();
        assert_eq!(t.hwnd(), 123);
        assert!(t.alive());
        assert!(t.finish(true, true, true));
        server.join().unwrap();
    }

    #[test]
    fn drop_cancels() {
        let (l, c) = listener();
        let server = thread::spawn(move || {
            let mut s = begin(l);
            s.write_all(b"READY 123\n").unwrap();
            let mut rest = String::new();
            s.read_to_string(&mut rest).unwrap();
            assert_eq!(rest, "CANCEL\n");
        });
        drop(connect(&c, LIMIT).unwrap());
        server.join().unwrap();
    }

    #[test]
    fn release_before_ready_cancels() {
        let (l, c) = listener();
        let (seen, started) = mpsc::channel();
        let server = thread::spawn(move || {
            let mut s = begin(l);
            seen.send(()).unwrap();
            let mut rest = String::new();
            s.read_to_string(&mut rest).unwrap();
            assert!(rest.is_empty() || rest == "CANCEL\n");
        });
        let pending = Pending::start(&c).unwrap();
        started.recv_timeout(Duration::from_secs(2)).unwrap();
        drop(pending);
        server.join().unwrap();
    }

    #[test]
    fn release_focus_and_drain_are_all_required() {
        for (released, focused, drained) in [
            (false, true, true),
            (true, false, true),
            (true, true, false),
        ] {
            let (l, c) = listener();
            let server = thread::spawn(move || {
                let mut s = begin(l);
                s.write_all(b"READY 123\n").unwrap();
                let mut rest = String::new();
                s.read_to_string(&mut rest).unwrap();
                assert_eq!(rest, "CANCEL\n");
            });
            assert!(!connect(&c, LIMIT)
                .unwrap()
                .finish(released, focused, drained));
            server.join().unwrap();
        }
    }

    #[test]
    fn disconnect_is_not_a_commit() {
        let (l, c) = listener();
        let server = thread::spawn(move || {
            let mut s = begin(l);
            s.write_all(b"READY 123\n").unwrap();
        });
        let t = connect(&c, LIMIT).unwrap();
        server.join().unwrap();
        let deadline = Instant::now() + Duration::from_secs(1);
        while t.alive() && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(5));
        }
        assert!(!t.alive());
        assert!(!t.finish(true, true, true));
    }

    #[test]
    fn busy_and_deadline() {
        let (l, c) = listener();
        let server = thread::spawn(move || {
            let mut s = begin(l);
            s.write_all(b"BUSY\n").unwrap();
        });
        assert!(connect(&c, LIMIT).is_err());
        server.join().unwrap();
        let (l, c) = listener();
        let server = thread::spawn(move || {
            let mut s = begin(l);
            s.write_all(b"R").unwrap();
            thread::sleep(Duration::from_millis(160));
        });
        let start = Instant::now();
        assert!(connect(&c, Duration::from_millis(70)).is_err());
        assert!(start.elapsed() < Duration::from_millis(150));
        server.join().unwrap();
    }
}
