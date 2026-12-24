//! Single-instance hand-off over a Unix domain socket (standard/full).
//!
//! A launch first tries to bind a listening socket at the path from
//! [`crate::paths::AppPaths::instance_socket`]. If the bind succeeds it is the
//! primary instance and [`InstanceServer::start`] serves incoming launches on
//! a background thread. If the socket is already in use it connects to the
//! primary, forwards its command-line arguments as one newline-terminated JSON
//! request (`{"args":["..."]}`), waits for the `{"ok":true}` acknowledgement
//! and reports [`Acquire::Forwarded`] so the caller can exit.
//!
//! Robustness details:
//!
//! - A stale socket file (a crashed primary) is detected by a refused connect,
//!   removed, and the bind is retried.
//! - Concurrent launches race on the bind; exactly one becomes primary. The
//!   losers connect and forward (retrying if the path is being replaced).
//! - Requests are capped at [`MAX_MESSAGE_BYTES`](self) bytes and the server
//!   never blocks longer than the short I/O timeout on a misbehaving client.
//! - Dropping [`ServerHandle`] stops the thread and removes the socket file.
//!
//! This module is Unix-only. Other platforms get a small stub whose
//! [`SingleInstance::acquire`] reports [`InstanceError::UnsupportedPlatform`];
//! callers treat that like any other start-up warning and run without
//! hand-off (Windows is experimental and out of scope for this template).

use std::{
    error::Error,
    fmt, io,
    path::{Path, PathBuf},
};

/// Largest request or response line accepted on the socket, in bytes.
pub const MAX_MESSAGE_BYTES: usize = 64 * 1024;

#[cfg(unix)]
use std::{
    fs,
    io::{BufRead as _, BufReader, Read as _, Write as _},
    os::unix::net::{UnixListener, UnixStream},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread::{self, JoinHandle},
    time::Duration,
};

#[cfg(unix)]
const IO_TIMEOUT: Duration = Duration::from_secs(2);
#[cfg(unix)]
const IDLE_POLL_INTERVAL: Duration = Duration::from_millis(5);
#[cfg(unix)]
const CONNECT_ATTEMPTS: usize = 3;
#[cfg(unix)]
const CONNECT_RETRY_DELAY: Duration = Duration::from_millis(10);
#[cfg(unix)]
const MAX_ACQUIRE_ATTEMPTS: usize = 5;

/// Error while acquiring, serving or forwarding to the single-instance socket.
#[derive(Debug)]
pub enum InstanceError {
    /// The socket's parent directory could not be created.
    CreateDir {
        /// Directory that could not be created.
        path: PathBuf,
        /// Underlying error.
        source: io::Error,
    },
    /// The listening socket could not be bound.
    Bind {
        /// Socket path.
        path: PathBuf,
        /// Underlying error.
        source: io::Error,
    },
    /// Connecting to an existing instance failed.
    Connect {
        /// Socket path.
        path: PathBuf,
        /// Underlying error.
        source: io::Error,
    },
    /// An I/O operation failed while serving or talking to an instance.
    Io {
        /// Operation that failed.
        op: &'static str,
        /// Socket path.
        path: PathBuf,
        /// Underlying error.
        source: io::Error,
    },
    /// The peer sent an invalid message or rejected the forwarded arguments.
    Protocol {
        /// Socket path.
        path: PathBuf,
        /// What went wrong.
        message: String,
    },
    /// Another launch kept taking the socket; gave up after a few retries.
    Contended {
        /// Socket path.
        path: PathBuf,
    },
    /// The background listener thread could not be spawned.
    Spawn {
        /// Socket path.
        path: PathBuf,
        /// Underlying error.
        source: io::Error,
    },
    /// Single-instance hand-off is only implemented for Unix sockets.
    UnsupportedPlatform,
}

impl fmt::Display for InstanceError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::CreateDir { path, source } => write!(
                formatter,
                "single-instance: could not create socket directory {}: {source}",
                path.display()
            ),
            Self::Bind { path, source } => write!(
                formatter,
                "single-instance: could not bind socket {}: {source}",
                path.display()
            ),
            Self::Connect { path, source } => write!(
                formatter,
                "single-instance: could not connect to {}: {source}",
                path.display()
            ),
            Self::Io { op, path, source } => write!(
                formatter,
                "single-instance: {op} failed for {}: {source}",
                path.display()
            ),
            Self::Protocol { path, message } => write!(
                formatter,
                "single-instance: protocol error on {}: {message}",
                path.display()
            ),
            Self::Contended { path } => write!(
                formatter,
                "single-instance: socket {} stayed contended",
                path.display()
            ),
            Self::Spawn { path, source } => write!(
                formatter,
                "single-instance: could not start listener for {}: {source}",
                path.display()
            ),
            Self::UnsupportedPlatform => {
                write!(
                    formatter,
                    "single-instance: hand-off is only supported on Unix"
                )
            }
        }
    }
}

impl Error for InstanceError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::CreateDir { source, .. }
            | Self::Bind { source, .. }
            | Self::Connect { source, .. }
            | Self::Io { source, .. }
            | Self::Spawn { source, .. } => Some(source),
            Self::Protocol { .. } | Self::Contended { .. } | Self::UnsupportedPlatform => None,
        }
    }
}

#[cfg(unix)]
mod unix {
    use super::*;
    use serde::{Deserialize, Serialize};

    /// Outcome of [`SingleInstance::acquire`].
    #[derive(Debug)]
    pub enum Acquire {
        /// No other instance was running; this process owns the socket.
        Primary(InstanceServer),
        /// Another instance received the arguments; exit without a window.
        Forwarded,
    }

    /// Owns a bound listening socket until [`InstanceServer::start`] hands it
    /// to a background thread. Dropping the value before `start` removes the
    /// socket file.
    #[derive(Debug)]
    pub struct InstanceServer {
        listener: UnixListener,
        path: PathBuf,
        cleanup: SocketCleanup,
    }

    /// Removes the socket file on drop while still armed.
    #[derive(Debug)]
    struct SocketCleanup {
        path: PathBuf,
        armed: bool,
    }

    impl SocketCleanup {
        fn disarm(&mut self) {
            self.armed = false;
        }
    }

    impl Drop for SocketCleanup {
        fn drop(&mut self) {
            if self.armed {
                let _ = fs::remove_file(&self.path);
            }
        }
    }

    impl InstanceServer {
        /// Serves forwarded messages on a background thread.
        ///
        /// `on_message` runs for every valid request, after which the primary
        /// acknowledges the sender. Keep the returned [`ServerHandle`] alive
        /// for as long as the application runs; dropping it stops the thread
        /// and removes the socket file.
        ///
        /// # Errors
        ///
        /// Returns [`InstanceError::Io`] when the listener cannot be set
        /// non-blocking, and [`InstanceError::Spawn`] when the listener thread
        /// cannot be created (the socket file is removed in both cases).
        pub fn start<F>(self, mut on_message: F) -> Result<ServerHandle, InstanceError>
        where
            F: FnMut(Vec<String>) + Send + 'static,
        {
            let Self {
                listener,
                path,
                mut cleanup,
            } = self;
            if let Err(source) = listener.set_nonblocking(true) {
                // `cleanup` is still armed, so dropping it removes the socket.
                return Err(InstanceError::Io {
                    op: "set nonblocking",
                    path,
                    source,
                });
            }
            let thread_path = path.clone();
            let shutdown = Arc::new(AtomicBool::new(false));
            let thread_shutdown = Arc::clone(&shutdown);
            let thread = thread::Builder::new()
                .name("single-instance".to_owned())
                .spawn(move || {
                    while !thread_shutdown.load(Ordering::Acquire) {
                        match listener.accept() {
                            Ok((stream, _)) => handle_connection(&stream, &mut on_message),
                            Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                                thread::sleep(IDLE_POLL_INTERVAL);
                            }
                            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
                            Err(_) => break,
                        }
                    }
                })
                .map_err(|source| {
                    // The armed cleanup removes the socket file when it drops.
                    InstanceError::Spawn {
                        path: thread_path,
                        source,
                    }
                })?;
            cleanup.disarm();
            Ok(ServerHandle {
                shutdown,
                thread: Some(thread),
                path,
            })
        }
    }

    /// Keeps the listener thread alive; dropping it stops the thread and
    /// removes the socket file.
    #[derive(Debug)]
    pub struct ServerHandle {
        shutdown: Arc<AtomicBool>,
        thread: Option<JoinHandle<()>>,
        path: PathBuf,
    }

    impl ServerHandle {
        /// Returns the socket path this handle is serving.
        #[must_use]
        pub fn path(&self) -> &Path {
            &self.path
        }
    }

    impl Drop for ServerHandle {
        fn drop(&mut self) {
            self.shutdown.store(true, Ordering::Release);
            if let Some(thread) = self.thread.take() {
                let _ = thread.join();
            }
            let _ = fs::remove_file(&self.path);
        }
    }

    /// Entry point for acquiring the single-instance socket.
    pub struct SingleInstance;

    impl SingleInstance {
        /// Tries to become the primary instance at `path`, forwarding `args`
        /// to the existing primary when the socket is already taken.
        ///
        /// The first call on a fresh path binds the socket and returns
        /// [`Acquire::Primary`]. Later calls connect, send `args`, wait for the
        /// primary's acknowledgement and return [`Acquire::Forwarded`]. A stale
        /// socket file left by a crashed primary is removed and reclaimed.
        ///
        /// # Errors
        ///
        /// Returns [`InstanceError`] when the socket directory cannot be
        /// created, the socket cannot be bound, or an existing instance cannot
        /// be reached or rejects the request.
        pub fn acquire(path: &Path, args: &[String]) -> Result<Acquire, InstanceError> {
            if let Some(parent) = path
                .parent()
                .filter(|parent| !parent.as_os_str().is_empty())
            {
                fs::create_dir_all(parent).map_err(|source| InstanceError::CreateDir {
                    path: parent.to_path_buf(),
                    source,
                })?;
            }
            for _ in 0..MAX_ACQUIRE_ATTEMPTS {
                match UnixListener::bind(path) {
                    Ok(listener) => {
                        return Ok(Acquire::Primary(InstanceServer {
                            listener,
                            path: path.to_path_buf(),
                            cleanup: SocketCleanup {
                                path: path.to_path_buf(),
                                armed: true,
                            },
                        }));
                    }
                    Err(error)
                        if matches!(
                            error.kind(),
                            io::ErrorKind::AddrInUse | io::ErrorKind::AlreadyExists
                        ) =>
                    {
                        match forward_with_retry(path, args) {
                            Ok(()) => return Ok(Acquire::Forwarded),
                            Err(ForwardFailure::Connect(source))
                                if matches!(
                                    source.kind(),
                                    io::ErrorKind::ConnectionRefused | io::ErrorKind::NotFound
                                ) =>
                            {
                                // Stale socket file from a crashed primary.
                                match fs::remove_file(path) {
                                    Ok(()) => {}
                                    Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                                    Err(source) => {
                                        return Err(InstanceError::Io {
                                            op: "remove stale socket",
                                            path: path.to_path_buf(),
                                            source,
                                        });
                                    }
                                }
                            }
                            Err(failure) => {
                                return Err(failure.into_instance_error(path));
                            }
                        }
                    }
                    Err(source) => {
                        return Err(InstanceError::Bind {
                            path: path.to_path_buf(),
                            source,
                        });
                    }
                }
            }
            Err(InstanceError::Contended {
                path: path.to_path_buf(),
            })
        }
    }

    #[derive(Debug, Serialize, Deserialize)]
    struct Request {
        args: Vec<String>,
    }

    #[derive(Debug, Serialize, Deserialize)]
    struct Response {
        ok: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        error: Option<String>,
    }

    enum ReadError {
        Io(io::Error),
        Protocol(String),
    }

    enum ForwardFailure {
        Connect(io::Error),
        Exchange { op: &'static str, source: io::Error },
        Protocol(String),
    }

    impl ForwardFailure {
        fn into_instance_error(self, path: &Path) -> InstanceError {
            match self {
                Self::Connect(source) => InstanceError::Connect {
                    path: path.to_path_buf(),
                    source,
                },
                Self::Exchange { op, source } => InstanceError::Io {
                    op,
                    path: path.to_path_buf(),
                    source,
                },
                Self::Protocol(message) => InstanceError::Protocol {
                    path: path.to_path_buf(),
                    message,
                },
            }
        }
    }

    /// Internal encoding/decoding failure. The public [`InstanceError`] adds
    /// the socket path at the outermost boundary.
    #[derive(Debug)]
    enum MessageError {
        Encode(serde_json::Error),
        Decode(String),
    }

    impl fmt::Display for MessageError {
        fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
            match self {
                Self::Encode(error) => write!(formatter, "could not encode request: {error}"),
                Self::Decode(message) => formatter.write_str(message),
            }
        }
    }

    fn encode_request(args: &[String]) -> Result<String, MessageError> {
        serde_json::to_string(&Request {
            args: args.to_vec(),
        })
        .map_err(MessageError::Encode)
    }

    /// Decodes one newline-terminated request line.
    ///
    /// The [`MAX_MESSAGE_BYTES`] bound is enforced where the line is read
    /// (`read_line` + `line_to_str`), so it is not repeated here.
    fn decode_request(line: &str) -> Result<Vec<String>, MessageError> {
        let trimmed = line.trim_end_matches(['\r', '\n']);
        if trimmed.is_empty() {
            return Err(MessageError::Decode("empty request".to_owned()));
        }
        serde_json::from_str::<Request>(trimmed)
            .map(|request| request.args)
            .map_err(|error| MessageError::Decode(format!("invalid request JSON: {error}")))
    }

    fn read_line(stream: &UnixStream) -> io::Result<Vec<u8>> {
        let mut reader = BufReader::new(stream);
        let mut buffer = Vec::new();
        reader
            .by_ref()
            .take((MAX_MESSAGE_BYTES + 1) as u64)
            .read_until(b'\n', &mut buffer)?;
        Ok(buffer)
    }

    fn line_to_str(bytes: &[u8]) -> Result<&str, ReadError> {
        if bytes.is_empty() {
            return Err(ReadError::Protocol(
                "peer closed before sending a line".to_owned(),
            ));
        }
        if bytes.len() > MAX_MESSAGE_BYTES {
            return Err(ReadError::Protocol(format!(
                "message exceeds {MAX_MESSAGE_BYTES} bytes"
            )));
        }
        if !bytes.ends_with(b"\n") {
            return Err(ReadError::Protocol(
                "message is missing its newline terminator".to_owned(),
            ));
        }
        std::str::from_utf8(bytes)
            .map_err(|_| ReadError::Protocol("message is not valid UTF-8".to_owned()))
    }

    fn read_request(stream: &UnixStream) -> Result<Vec<String>, ReadError> {
        let bytes = read_line(stream).map_err(ReadError::Io)?;
        let line = line_to_str(&bytes)?;
        decode_request(line).map_err(|error| ReadError::Protocol(error.to_string()))
    }

    fn read_response(stream: &UnixStream) -> Result<Response, ReadError> {
        let bytes = read_line(stream).map_err(ReadError::Io)?;
        let line = line_to_str(&bytes)?;
        serde_json::from_str::<Response>(line.trim_end_matches(['\r', '\n']))
            .map_err(|error| ReadError::Protocol(format!("invalid response JSON: {error}")))
    }

    fn write_line(stream: &UnixStream, line: &str) -> io::Result<()> {
        let mut writer = stream;
        writer.write_all(line.as_bytes())?;
        writer.write_all(b"\n")?;
        writer.flush()
    }

    fn write_response(stream: &UnixStream, response: &Response) -> io::Result<()> {
        let line = serde_json::to_string(response).map_err(io::Error::other)?;
        write_line(stream, &line)
    }

    fn handle_connection<F: FnMut(Vec<String>)>(stream: &UnixStream, on_message: &mut F) {
        // Some platforms make accepted sockets inherit the listener's
        // non-blocking flag; always talk to clients in blocking mode with
        // short timeouts.
        let _ = stream.set_nonblocking(false);
        let _ = stream.set_read_timeout(Some(IO_TIMEOUT));
        let _ = stream.set_write_timeout(Some(IO_TIMEOUT));
        let response = match read_request(stream) {
            Ok(args) => {
                on_message(args);
                Response {
                    ok: true,
                    error: None,
                }
            }
            Err(ReadError::Io(_)) => return,
            Err(ReadError::Protocol(message)) => Response {
                ok: false,
                error: Some(message),
            },
        };
        let _ = write_response(stream, &response);
    }

    fn forward(path: &Path, args: &[String]) -> Result<(), ForwardFailure> {
        let stream = UnixStream::connect(path).map_err(ForwardFailure::Connect)?;
        stream
            .set_read_timeout(Some(IO_TIMEOUT))
            .map_err(|source| ForwardFailure::Exchange {
                op: "set read timeout",
                source,
            })?;
        stream
            .set_write_timeout(Some(IO_TIMEOUT))
            .map_err(|source| ForwardFailure::Exchange {
                op: "set write timeout",
                source,
            })?;
        let request =
            encode_request(args).map_err(|error| ForwardFailure::Protocol(error.to_string()))?;
        write_line(&stream, &request).map_err(|source| ForwardFailure::Exchange {
            op: "write request",
            source,
        })?;
        match read_response(&stream) {
            Ok(response) if response.ok => Ok(()),
            Ok(response) => {
                Err(ForwardFailure::Protocol(response.error.unwrap_or_else(
                    || "existing instance rejected the request".to_owned(),
                )))
            }
            Err(ReadError::Io(source)) => Err(ForwardFailure::Exchange {
                op: "read response",
                source,
            }),
            Err(ReadError::Protocol(message)) => Err(ForwardFailure::Protocol(message)),
        }
    }

    /// Retries a refused connect a couple of times: a peer that just called
    /// `bind` may not have reached `listen` yet, and must not be mistaken for
    /// a stale socket file.
    fn forward_with_retry(path: &Path, args: &[String]) -> Result<(), ForwardFailure> {
        let mut attempt = 1;
        loop {
            match forward(path, args) {
                Ok(()) => return Ok(()),
                Err(ForwardFailure::Connect(source))
                    if attempt < CONNECT_ATTEMPTS
                        && matches!(
                            source.kind(),
                            io::ErrorKind::ConnectionRefused | io::ErrorKind::NotFound
                        ) =>
                {
                    attempt += 1;
                    thread::sleep(CONNECT_RETRY_DELAY);
                }
                Err(error) => return Err(error),
            }
        }
    }

    #[cfg(test)]
    #[allow(clippy::unwrap_used)]
    mod tests {
        use super::*;

        #[test]
        fn request_round_trips_urls_and_arguments() {
            let args = vec![
                "app://note/42".to_owned(),
                "--flag".to_owned(),
                "app://new?title=Hello%20World&body=a+b".to_owned(),
            ];
            let encoded = encode_request(&args).unwrap();
            assert!(encoded.starts_with('{'));
            assert_eq!(decode_request(&encoded).unwrap(), args);
        }

        #[test]
        fn decode_rejects_invalid_messages() {
            assert!(matches!(
                decode_request("not json\n"),
                Err(MessageError::Decode(_))
            ));
            assert!(matches!(
                decode_request("{\"other\":[]}\n"),
                Err(MessageError::Decode(_))
            ));
            assert!(matches!(
                decode_request("\n"),
                Err(MessageError::Decode(_))
            ));
            assert!(
                decode_request("{\"args\":[]}").is_ok(),
                "the trimmed line does not need a trailing newline"
            );
        }

        #[test]
        fn message_errors_carry_a_usable_description() {
            let error = decode_request("not json\n").unwrap_err();
            assert!(error.to_string().contains("invalid request JSON"));
            let empty = decode_request("\n").unwrap_err();
            assert_eq!(empty.to_string(), "empty request");
        }

        #[test]
        fn line_checks_require_a_newline_and_size_bound() {
            assert!(matches!(line_to_str(b""), Err(ReadError::Protocol(_))));
            assert!(matches!(
                line_to_str(b"{\"args\":[]}"),
                Err(ReadError::Protocol(_))
            ));
            assert!(line_to_str(b"{\"args\":[]}\n").is_ok());
            let oversized = vec![b'x'; MAX_MESSAGE_BYTES + 1];
            assert!(matches!(
                line_to_str(&oversized),
                Err(ReadError::Protocol(_))
            ));
        }

        #[test]
        fn responses_round_trip() {
            let ok = Response {
                ok: true,
                error: None,
            };
            assert_eq!(write_json(&ok), "{\"ok\":true}");
            let failed = Response {
                ok: false,
                error: Some("bad".to_owned()),
            };
            let decoded: Response = serde_json::from_str(&write_json(&failed)).unwrap();
            assert!(!decoded.ok);
            assert_eq!(decoded.error.as_deref(), Some("bad"));
        }

        fn write_json(response: &Response) -> String {
            serde_json::to_string(response).unwrap()
        }
    }
}

#[cfg(unix)]
pub use unix::{Acquire, InstanceServer, ServerHandle, SingleInstance};

#[cfg(not(unix))]
mod unsupported {
    use super::InstanceError;
    use std::path::Path;

    /// Outcome of [`SingleInstance::acquire`]; non-Unix builds never forward.
    #[derive(Debug)]
    pub enum Acquire {
        /// No other instance was running.
        Primary(InstanceServer),
        /// Another instance received the arguments.
        Forwarded,
    }

    /// Placeholder for platforms without Unix domain sockets.
    #[derive(Debug)]
    pub struct InstanceServer;

    impl InstanceServer {
        /// Always fails with [`InstanceError::UnsupportedPlatform`].
        ///
        /// # Errors
        ///
        /// Always returns [`InstanceError::UnsupportedPlatform`].
        pub fn start<F>(self, _on_message: F) -> Result<ServerHandle, InstanceError>
        where
            F: FnMut(Vec<String>) + Send + 'static,
        {
            Err(InstanceError::UnsupportedPlatform)
        }
    }

    /// Placeholder server handle for platforms without Unix domain sockets.
    #[derive(Debug)]
    pub struct ServerHandle;

    /// Entry point for acquiring the single-instance socket.
    pub struct SingleInstance;

    impl SingleInstance {
        /// Reports that single-instance hand-off is not supported here.
        ///
        /// # Errors
        ///
        /// Always returns [`InstanceError::UnsupportedPlatform`].
        pub fn acquire(_path: &Path, _args: &[String]) -> Result<Acquire, InstanceError> {
            Err(InstanceError::UnsupportedPlatform)
        }
    }
}

#[cfg(not(unix))]
pub use unsupported::{Acquire, InstanceServer, ServerHandle, SingleInstance};
