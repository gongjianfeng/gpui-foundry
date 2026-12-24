//! Integration tests for the Unix-socket single-instance protocol.
//!
//! Every test uses its own temporary directory, so stale sockets and in-flight
//! hand-offs never collide with other tests or with a running app.

#![allow(clippy::unwrap_used)]

use std::{
    io::{Read as _, Write as _},
    os::unix::net::{UnixListener, UnixStream},
    path::{Path, PathBuf},
    sync::{
        Arc, Barrier, Condvar, Mutex,
        atomic::{AtomicU64, Ordering},
        mpsc,
    },
    thread,
    time::Duration,
};

use app_core::single_instance::{Acquire, ServerHandle, SingleInstance};
use serde_json::Value;

const WAIT: Duration = Duration::from_secs(5);

/// Temporary directory with a short path, so the socket fits `SUN_LEN`.
struct ShortDir {
    path: PathBuf,
}

impl ShortDir {
    fn new(tag: &str) -> Self {
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let seq = COUNTER.fetch_add(1, Ordering::Relaxed);
        let path = PathBuf::from("/tmp").join(format!("g13-{tag}-{}-{seq}", std::process::id()));
        std::fs::create_dir_all(&path).unwrap();
        Self { path }
    }

    fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for ShortDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.path);
    }
}

fn start_primary(path: &Path, args: &[String]) -> (ServerHandle, mpsc::Receiver<Vec<String>>) {
    let server = match SingleInstance::acquire(path, args).unwrap() {
        Acquire::Primary(server) => server,
        Acquire::Forwarded => panic!("expected the first launch to become primary"),
    };
    let (messages, received) = mpsc::channel();
    let handle = server
        .start(move |message| {
            messages.send(message).unwrap();
        })
        .unwrap();
    (handle, received)
}

fn forward(path: &Path, args: &[String]) -> Acquire {
    SingleInstance::acquire(path, args).unwrap()
}

#[test]
fn second_launch_forwards_args_and_primary_receives_them() {
    let dir = ShortDir::new("si-forward");
    let socket = dir.path().join("instance.sock");
    let (handle, received) = start_primary(&socket, &["app://note/1".to_owned()]);
    assert!(socket.exists(), "primary creates the socket file");

    let forwarded = forward(&socket, &["app://note/2".to_owned(), "--flag".to_owned()]);
    assert!(matches!(forwarded, Acquire::Forwarded));
    assert_eq!(
        received.recv_timeout(WAIT).unwrap(),
        vec!["app://note/2".to_owned(), "--flag".to_owned()]
    );

    // The primary keeps serving later launches.
    assert!(matches!(
        forward(&socket, &["app://new?title=Hi".to_owned()]),
        Acquire::Forwarded
    ));
    assert_eq!(
        received.recv_timeout(WAIT).unwrap(),
        vec!["app://new?title=Hi".to_owned()]
    );

    drop(handle);
    assert!(!socket.exists(), "the primary removes its socket on drop");
    let (again, _) = start_primary(&socket, &[]);
    drop(again);
}

#[test]
fn stale_socket_file_is_reclaimed_by_the_next_launch() {
    let dir = ShortDir::new("si-stale");
    let socket = dir.path().join("instance.sock");
    {
        let _stale = UnixListener::bind(&socket).unwrap();
    } // dropping the listener leaves the socket file behind
    assert!(socket.exists(), "stale socket file survives");

    let (handle, received) = start_primary(&socket, &[]);
    assert!(matches!(
        forward(&socket, &["app://note/7".to_owned()]),
        Acquire::Forwarded
    ));
    assert_eq!(
        received.recv_timeout(WAIT).unwrap(),
        vec!["app://note/7".to_owned()]
    );
    drop(handle);
}

#[test]
fn concurrent_launches_elect_one_primary_and_forward_the_rest() {
    let dir = ShortDir::new("si-concurrent");
    let socket = Arc::new(dir.path().join("instance.sock"));
    let launch_count = 8;
    let start_line = Arc::new(Barrier::new(launch_count));
    let forwarded_done = Arc::new((Mutex::new(0usize), Condvar::new()));
    let (messages, received) = mpsc::channel();
    let roles = Arc::new(Mutex::new(Vec::new()));

    let threads: Vec<_> = (0..launch_count)
        .map(|index| {
            let socket = Arc::clone(&socket);
            let start_line = Arc::clone(&start_line);
            let forwarded_done = Arc::clone(&forwarded_done);
            let messages = messages.clone();
            let roles = Arc::clone(&roles);
            thread::spawn(move || {
                let args = vec![format!("launch-{index}")];
                start_line.wait();
                match SingleInstance::acquire(&socket, &args).unwrap() {
                    Acquire::Primary(server) => {
                        let handle = server
                            .start(move |message| {
                                messages.send(message).unwrap();
                            })
                            .unwrap();
                        roles.lock().unwrap().push((index, true));
                        let (done, wake) = &*forwarded_done;
                        let guard = done.lock().unwrap();
                        let (guard, timed_out) = wake
                            .wait_timeout_while(guard, WAIT, |done| *done < launch_count - 1)
                            .unwrap();
                        drop(guard);
                        assert!(
                            !timed_out.timed_out(),
                            "not every forwarded launch finished"
                        );
                        drop(handle);
                    }
                    Acquire::Forwarded => {
                        roles.lock().unwrap().push((index, false));
                        let (done, wake) = &*forwarded_done;
                        *done.lock().unwrap() += 1;
                        wake.notify_all();
                    }
                }
            })
        })
        .collect();
    for thread in threads {
        thread.join().unwrap();
    }

    let roles = roles.lock().unwrap().clone();
    let primaries: Vec<_> = roles.iter().filter(|(_, primary)| *primary).collect();
    assert_eq!(primaries.len(), 1, "exactly one launch wins the socket");

    let primary = primaries[0].0;
    let mut forwarded: Vec<String> = roles
        .iter()
        .filter(|(index, _)| *index != primary)
        .map(|(index, _)| format!("launch-{index}"))
        .collect();
    forwarded.sort();
    let mut received_messages: Vec<Vec<String>> = received.try_iter().collect();
    received_messages.sort();
    let expected: Vec<Vec<String>> = forwarded.into_iter().map(|arg| vec![arg]).collect();
    assert_eq!(received_messages, expected);
}

#[test]
fn malformed_requests_are_rejected_without_killing_the_listener() {
    let dir = ShortDir::new("si-malformed");
    let socket = dir.path().join("instance.sock");
    let (handle, received) = start_primary(&socket, &[]);

    let mut stream = UnixStream::connect(&socket).unwrap();
    stream.write_all(b"not json\n").unwrap();
    let mut reply = String::new();
    stream.read_to_string(&mut reply).unwrap();
    let reply: Value = serde_json::from_str(reply.trim()).unwrap();
    assert_eq!(reply["ok"], false);
    assert!(reply["error"].as_str().is_some());

    // A request without the required `args` field is rejected too.
    let mut stream = UnixStream::connect(&socket).unwrap();
    stream.write_all(b"{\"other\":[]}\n").unwrap();
    let mut reply = String::new();
    stream.read_to_string(&mut reply).unwrap();
    let reply: Value = serde_json::from_str(reply.trim()).unwrap();
    assert_eq!(reply["ok"], false);

    // The listener keeps serving valid launches afterwards.
    assert!(matches!(
        forward(&socket, &["app://note/9".to_owned()]),
        Acquire::Forwarded
    ));
    assert_eq!(
        received.recv_timeout(WAIT).unwrap(),
        vec!["app://note/9".to_owned()]
    );
    drop(handle);
}

#[test]
fn socket_paths_that_cannot_be_created_report_an_error() {
    let dir = ShortDir::new("si-error");
    let blocker = dir.path().join("blocker");
    std::fs::write(&blocker, b"not a directory").unwrap();
    let socket = blocker.join("instance.sock");

    let Err(error) = SingleInstance::acquire(&socket, &[]) else {
        panic!("expected the bind to fail under a regular file");
    };
    let message = error.to_string();
    assert!(
        message.contains("single-instance") || message.contains("socket"),
        "unexpected error message: {message}"
    );
}
