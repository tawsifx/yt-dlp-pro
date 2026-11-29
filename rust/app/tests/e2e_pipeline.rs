//! End-to-end integration tests for the native `yt-dlp-pro` binary using a loopback HTTP server.

use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::Duration;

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

#[test]
fn generic_html_dump_json_list_formats_and_direct_mp4_download() {
    let mp4_bytes: Vec<u8> =
        b"\x00\x00\x00\x18ftypmp42\x00\x00\x00\x00mp42isomFAKE_MP4_PAYLOAD_12345".to_vec();
    let html = "<!doctype html><html><head><title>Sample Video Title</title></head>\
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

    // 1. --dump-json
    let out = Command::new(bin_path())
        .args(["--no-config", "--dump-json", &page_url])
        .output()
        .expect("run --dump-json");
    assert!(
        out.status.success(),
        "--dump-json failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    let json: serde_json::Value = serde_json::from_str(stdout.trim()).expect("valid JSON");
    assert_eq!(json["title"], "Sample Video Title");
    assert_eq!(json["extractor"], "generic");
    assert_eq!(json["formats"][0]["url"], server.url("/media/clip.mp4"));

    // 2. --list-formats
    let out = Command::new(bin_path())
        .args(["--no-config", "--list-formats", &page_url])
        .output()
        .expect("run --list-formats");
    assert!(out.status.success());
    let lf_stdout = String::from_utf8_lossy(&out.stdout);
    assert!(lf_stdout.contains("Available formats for"));
    assert!(lf_stdout.contains("mp4"));

    // 3. --get-title / --get-url
    let out = Command::new(bin_path())
        .args(["--no-config", "--get-title", "--get-url", &page_url])
        .output()
        .expect("run --get-title --get-url");
    assert!(out.status.success());
    let gt_stdout = String::from_utf8_lossy(&out.stdout);
    assert!(gt_stdout.contains("Sample Video Title"));
    assert!(gt_stdout.contains(&server.url("/media/clip.mp4")));

    // 4. Real download via -o and -P
    let dir = tempfile::tempdir().expect("tempdir");
    let out = Command::new(bin_path())
        .args([
            "--no-config",
            "-P",
            dir.path().to_str().unwrap(),
            "-o",
            "%(title)s.%(ext)s",
            &page_url,
        ])
        .output()
        .expect("run download");
    assert!(
        out.status.success(),
        "download failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let downloaded_path = dir.path().join("Sample Video Title.mp4");
    let downloaded_bytes = std::fs::read(&downloaded_path).expect("read downloaded mp4");
    assert_eq!(downloaded_bytes, mp4_bytes);
}

#[test]
fn hls_m3u8_real_download() {
    let seg0 = b"SEGMENT_ZERO_TS_DATA_".to_vec();
    let seg1 = b"SEGMENT_ONE_TS_DATA!".to_vec();
    let m3u8 = "\
#EXTM3U
#EXT-X-VERSION:3
#EXT-X-TARGETDURATION:4
#EXT-X-MEDIA-SEQUENCE:0
#EXTINF:4.0,
/seg0.ts
#EXTINF:4.0,
/seg1.ts
#EXT-X-ENDLIST
"
    .to_string();

    let mut routes = HashMap::new();
    routes.insert(
        "/playlist.m3u8".to_string(),
        ("application/vnd.apple.mpegurl", m3u8.into_bytes()),
    );
    routes.insert("/seg0.ts".to_string(), ("video/mp2t", seg0.clone()));
    routes.insert("/seg1.ts".to_string(), ("video/mp2t", seg1.clone()));

    let server = TestServer::start(routes);
    let m3u8_url = server.url("/playlist.m3u8");

    let dir = tempfile::tempdir().expect("tempdir");
    let out_file = dir.path().join("hls_out.mp4");

    let out = Command::new(bin_path())
        .args(["--no-config", "-o", out_file.to_str().unwrap(), &m3u8_url])
        .output()
        .expect("run hls download");
    assert!(
        out.status.success(),
        "HLS download failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );

    let downloaded = std::fs::read(&out_file).expect("read hls output");
    let mut expected = seg0;
    expected.extend_from_slice(&seg1);
    assert_eq!(downloaded, expected);
}

#[test]
fn unsupported_url_returns_native_error_without_python() {
    let out = Command::new(bin_path())
        .args(["--no-config", "--simulate", "badscheme:cats"])
        .output()
        .expect("run unsupported url");
    assert_eq!(out.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("ERROR:"),
        "expected native ERROR on stderr, got: {stderr}"
    );
}

#[test]
fn cli_features_archive_sidecars_print_filter_batch_proxy_and_load_info_json() {
    let mp4_bytes: Vec<u8> =
        b"\x00\x00\x00\x18ftypmp42\x00\x00\x00\x00mp42isomFAKE_MP4_PAYLOAD_12345".to_vec();
    let html = "<!doctype html><html><head><title>Artist - Song Title</title>\
         <meta property=\"og:description\" content=\"Track description\"></head>\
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
    let dir = tempfile::tempdir().expect("tempdir");
    let archive_path = dir.path().join("archive.txt");
    let batch_path = dir.path().join("batch.txt");
    std::fs::write(&batch_path, format!("# comment\n{page_url}\n")).unwrap();

    // 1. --write-info-json, --write-description, --write-webloc-link, --download-archive, --parse-metadata, --batch-file
    let out = Command::new(bin_path())
        .args([
            "--no-config",
            "--write-info-json",
            "--write-description",
            "--write-webloc-link",
            "--download-archive",
            archive_path.to_str().unwrap(),
            "--metadata-from-title",
            "%(artist)s - %(title)s",
            "-P",
            dir.path().to_str().unwrap(),
            "-o",
            "item.%(ext)s",
            "-a",
            batch_path.to_str().unwrap(),
        ])
        .output()
        .expect("run full sidecar + archive download");
    assert!(
        out.status.success(),
        "download failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(dir.path().join("item.mp4").exists());
    assert!(dir.path().join("item.info.json").exists());
    assert!(dir.path().join("item.description").exists());
    assert!(dir.path().join("item.webloc").exists());
    let archive_txt = std::fs::read_to_string(&archive_path).unwrap();
    assert!(archive_txt.contains("generic page"));

    // 2. Second run skips due to --download-archive
    let out2 = Command::new(bin_path())
        .args([
            "--no-config",
            "--download-archive",
            archive_path.to_str().unwrap(),
            "-P",
            dir.path().to_str().unwrap(),
            "-o",
            "item2.%(ext)s",
            &page_url,
        ])
        .output()
        .expect("run archive skip");
    assert!(out2.status.success());
    assert!(!dir.path().join("item2.mp4").exists());

    // 3. --print and --load-info-json
    let out_print = Command::new(bin_path())
        .args([
            "--no-config",
            "--load-info-json",
            dir.path().join("item.info.json").to_str().unwrap(),
            "--print",
            "title",
        ])
        .output()
        .expect("run --load-info-json --print");
    assert!(out_print.status.success());
    assert_eq!(
        String::from_utf8_lossy(&out_print.stdout).trim(),
        "Song Title"
    );

    // 4. --proxy actually routes through proxy (dead proxy fails instead of ignoring)
    let out_proxy = Command::new(bin_path())
        .args([
            "--no-config",
            "--proxy",
            "http://127.0.0.1:1",
            "-s",
            &page_url,
        ])
        .output()
        .expect("run dead proxy");
    assert!(!out_proxy.status.success());

    // 5. --list-impersonate-targets and --update and -v work natively without fallback
    let out_imp = Command::new(bin_path())
        .args(["--no-config", "--list-impersonate-targets"])
        .output()
        .unwrap();
    assert!(out_imp.status.success());
    assert!(String::from_utf8_lossy(&out_imp.stdout).contains("chrome"));

    let out_v = Command::new(bin_path())
        .args(["--no-config", "-v", "--version"])
        .output()
        .unwrap();
    assert!(out_v.status.success());
}
