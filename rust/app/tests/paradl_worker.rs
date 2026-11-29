//! Integration tests for `yt-dlp-pro --paradl-worker` (`paradl-media/1` protocol).

use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::Duration;

use serde_json::{Value, json};
use tempfile::TempDir;

struct TestServer {
    addr: std::net::SocketAddr,
    stop: Arc<AtomicBool>,
    handle: Option<thread::JoinHandle<()>>,
}

impl TestServer {
    fn start(routes: HashMap<String, (&'static str, Vec<u8>)>) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback");
        listener.set_nonblocking(true).expect("set nonblocking");
        let addr = listener.local_addr().expect("local addr");
        let stop = Arc::new(AtomicBool::new(false));
        let stop_bg = Arc::clone(&stop);

        let handle = thread::spawn(move || {
            while !stop_bg.load(Ordering::Relaxed) {
                match listener.accept() {
                    Ok((mut stream, _)) => {
                        let _ = stream.set_nonblocking(false);
                        let mut buf = [0u8; 4096];
                        let n = stream.read(&mut buf).unwrap_or(0);
                        let req = String::from_utf8_lossy(&buf[..n]);
                        let first_line = req.lines().next().unwrap_or("");
                        let mut parts = first_line.split_whitespace();
                        let method = parts.next().unwrap_or("GET");
                        let path = parts.next().unwrap_or("/");

                        if let Some((ct, body)) = routes.get(path) {
                            let header = format!(
                                "HTTP/1.1 200 OK\r\nContent-Type: {ct}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                                body.len()
                            );
                            let _ = stream.write_all(header.as_bytes());
                            if method != "HEAD" {
                                let _ = stream.write_all(body);
                            }
                        } else {
                            let resp = "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
                            let _ = stream.write_all(resp.as_bytes());
                        }
                        let _ = stream.flush();
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(5));
                    }
                    Err(_) => break,
                }
            }
        });

        Self {
            addr,
            stop,
            handle: Some(handle),
        }
    }

    fn url(&self, path: &str) -> String {
        format!("http://{}{}", self.addr, path)
    }
}

impl Drop for TestServer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

fn bin_path() -> &'static str {
    env!("CARGO_BIN_EXE_yt-dlp-pro")
}

fn run_worker(req: &Value) -> (i32, Vec<Value>) {
    let mut child = Command::new(bin_path())
        .arg("--paradl-worker")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn yt-dlp-pro --paradl-worker");

    {
        let stdin = child.stdin.as_mut().expect("stdin");
        let line = serde_json::to_string(req).expect("serialize request");
        writeln!(stdin, "{line}").expect("write request");
    }

    let output = child.wait_with_output().expect("wait_with_output");
    let code = output.status.code().unwrap_or(-1);
    let stdout = String::from_utf8_lossy(&output.stdout);
    let frames: Vec<Value> = stdout
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| serde_json::from_str(l).expect("every stdout line must be valid JSON"))
        .collect();
    (code, frames)
}

#[test]
fn claims_routing_and_versions_caps() {
    let tmp = TempDir::new().expect("tempdir");
    let out_dir = tmp.path().to_string_lossy().into_owned();

    let cases = [
        ("https://www.youtube.com/watch?v=dQw4w9WgXcQ", true),
        ("ytsearch1:never gonna give you up", true),
        ("https://vimeo.com/123456", true),
        ("https://www.twitch.tv/videos/1234567890", true),
        (
            "https://www.pornhub.com/view_video.php?viewkey=ph123456",
            false,
        ),
        ("https://example.com/file.zip", false),
        ("https://example.com/file.bin", false),
        ("https://example.com/video", false),
    ];

    for (idx, (target, expected_claims)) in cases.iter().enumerate() {
        let req = json!({
            "protocol": "paradl-media/1",
            "request_id": format!("req-claims-{idx}"),
            "op": "claims",
            "target": target,
            "out_dir": out_dir,
            "options": {}
        });
        let (code, frames) = run_worker(&req);
        assert_eq!(code, 0, "claims failed for {target}");
        assert_eq!(frames.len(), 1);
        let frame = &frames[0];
        assert_eq!(frame["protocol"], "paradl-media/1");
        assert_eq!(frame["request_id"], format!("req-claims-{idx}"));
        assert_eq!(frame["frame"], "result");
        assert_eq!(frame["ok"], true);
        assert_eq!(frame["data"]["claims"], *expected_claims, "target={target}");
        assert_eq!(frame["versions"]["worker_version"], "1.0.0-rs");
        assert_eq!(frame["versions"]["yt_dlp_version"], "2026.11.23-rs");
        assert_eq!(frame["versions"]["mutagen_version"], "lofty-rs");
        assert!(frame["versions"]["ffmpeg_version"].is_string());
        let caps = frame["caps"].as_array().expect("caps array");
        assert!(caps.iter().any(|c| c == "rust"));
        assert!(caps.iter().any(|c| c == "lofty"));
    }
}

#[test]
fn protocol_version_mismatch_emits_dependency_error() {
    let tmp = TempDir::new().expect("tempdir");
    let req = json!({
        "protocol": "paradl-media/2",
        "request_id": "req-bad-proto",
        "op": "claims",
        "target": "https://example.com/file.zip",
        "out_dir": tmp.path().to_string_lossy(),
        "options": {}
    });
    let (code, frames) = run_worker(&req);
    assert_eq!(code, 4);
    assert_eq!(frames.len(), 1);
    let frame = &frames[0];
    assert_eq!(frame["protocol"], "paradl-media/1");
    assert_eq!(frame["request_id"], "req-bad-proto");
    assert_eq!(frame["frame"], "error");
    assert_eq!(frame["ok"], false);
    assert_eq!(frame["error"]["kind"], "dependency");
}

#[test]
fn relative_out_dir_emits_usage_error() {
    let req = json!({
        "protocol": "paradl-media/1",
        "request_id": "req-rel-dir",
        "op": "claims",
        "target": "https://www.youtube.com/watch?v=dQw4w9WgXcQ",
        "out_dir": "relative/output/dir",
        "options": {}
    });
    let (code, frames) = run_worker(&req);
    assert_eq!(code, 2);
    assert_eq!(frames.len(), 1);
    let frame = &frames[0];
    assert_eq!(frame["protocol"], "paradl-media/1");
    assert_eq!(frame["request_id"], "req-rel-dir");
    assert_eq!(frame["frame"], "error");
    assert_eq!(frame["ok"], false);
    assert_eq!(frame["error"]["kind"], "usage");
}

#[test]
fn loopback_resolve_download_managed_and_finalize() {
    let mp4_bytes: Vec<u8> =
        b"\x00\x00\x00\x18ftypmp42\x00\x00\x00\x00mp42isomFAKE_MP4_PAYLOAD_12345".to_vec();
    let html = "<!doctype html><html><head><title>Worker Test: Clip</title></head>\
         <body><video src=\"/media/clip.mp4\"></video></body></html>"
        .to_string();

    let mut routes = HashMap::new();
    routes.insert(
        "/page.html".to_string(),
        ("text/html; charset=utf-8", html.into_bytes()),
    );
    routes.insert(
        "/media/clip.mp4".to_string(),
        ("video/mp4", mp4_bytes.clone()),
    );

    let server = TestServer::start(routes);
    let page_url = server.url("/page.html");
    let tmp = TempDir::new().expect("tempdir");
    let out_dir = tmp.path().to_string_lossy().into_owned();

    // 1. resolve
    let resolve_req = json!({
        "protocol": "paradl-media/1.1",
        "request_id": "req-resolve-1",
        "op": "resolve",
        "target": page_url,
        "out_dir": out_dir,
        "options": {
            "audio_only": false,
            "format": null,
            "cookies_from_browser": null
        }
    });
    let (code, frames) = run_worker(&resolve_req);
    assert_eq!(code, 0);
    assert_eq!(frames.len(), 1);
    let res = &frames[0];
    assert_eq!(res["frame"], "result");
    assert_eq!(res["ok"], true);
    assert_eq!(res["data"]["title"], "Worker Test: Clip");
    assert_eq!(res["data"]["webpage_url"], page_url);
    assert!(res["data"]["audio_format_produced"].is_null());
    assert_eq!(res["data"]["paths"], json!([]));
    let resolved_name = res["data"]["filename"].as_str().expect("filename");
    assert!(resolved_name.ends_with(".mp4"), "got {resolved_name}");
    assert!(!resolved_name.contains(':'), "filename should be sanitized");

    // 2. download_managed
    let dl_req = json!({
        "protocol": "paradl-media/1",
        "request_id": "req-dl-1",
        "op": "download_managed",
        "target": page_url,
        "out_dir": out_dir,
        "options": {}
    });
    let (code, frames) = run_worker(&dl_req);
    assert_eq!(code, 0);
    assert!(!frames.is_empty());
    let terminal = frames.last().expect("terminal frame");
    assert_eq!(terminal["protocol"], "paradl-media/1");
    assert_eq!(terminal["request_id"], "req-dl-1");
    assert_eq!(terminal["frame"], "result");
    assert_eq!(terminal["ok"], true);
    for prog in &frames[..frames.len() - 1] {
        assert_eq!(prog["protocol"], "paradl-media/1");
        assert_eq!(prog["request_id"], "req-dl-1");
        assert_eq!(prog["frame"], "progress");
        assert!(prog["downloaded_bytes"].is_u64());
        assert!(prog["speed_bps"].is_u64());
    }
    let paths = terminal["data"]["paths"].as_array().expect("paths");
    assert_eq!(paths.len(), 1);
    let downloaded_path = paths[0].as_str().expect("path string");
    let bytes = std::fs::read(downloaded_path).expect("read downloaded file");
    assert_eq!(bytes, mp4_bytes);

    // 3. finalize
    let fin_req = json!({
        "protocol": "paradl-media/1",
        "request_id": "req-fin-1",
        "op": "finalize",
        "target": downloaded_path,
        "out_dir": out_dir,
        "options": {}
    });
    let (code, frames) = run_worker(&fin_req);
    assert_eq!(code, 0);
    assert_eq!(frames.len(), 1);
    assert_eq!(frames[0]["frame"], "result");
    assert_eq!(frames[0]["ok"], true);
    assert_eq!(frames[0]["data"]["paths"], json!([downloaded_path]));
}
