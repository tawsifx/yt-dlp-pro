use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use aes::Aes128;
use cbc::cipher::block_padding::Pkcs7;
use cbc::cipher::{BlockModeEncrypt, KeyIvInit};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

use ytdlp_net::downloader::{
    DashDownloader, DownloadOptions, FileDownloader, HlsDownloader, HttpDownloader,
};
use ytdlp_net::networking::{NetError, Request, RequestDirector, ReqwestHandler};

type Aes128CbcEnc = cbc::Encryptor<Aes128>;

async fn read_http_request(
    stream: &mut TcpStream,
) -> (String, String, HashMap<String, String>, Vec<u8>) {
    let mut buf = Vec::new();
    let mut tmp = [0u8; 4096];
    let header_end;
    loop {
        let n = stream.read(&mut tmp).await.unwrap_or(0);
        if n == 0 {
            header_end = buf.len();
            break;
        }
        buf.extend_from_slice(&tmp[..n]);
        if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            header_end = pos + 4;
            break;
        }
    }

    let header_str = String::from_utf8_lossy(&buf[..header_end]);
    let mut lines = header_str.lines();
    let req_line = lines.next().unwrap_or("");
    let mut parts = req_line.split_whitespace();
    let method = parts.next().unwrap_or("").to_string();
    let path = parts.next().unwrap_or("/").to_string();

    let mut headers = HashMap::new();
    for line in lines {
        if let Some((k, v)) = line.split_once(':') {
            headers.insert(k.trim().to_ascii_lowercase(), v.trim().to_string());
        }
    }

    let content_len = headers
        .get("content-length")
        .and_then(|v| v.parse::<usize>().ok())
        .unwrap_or(0);
    let mut body = buf[header_end..].to_vec();
    while body.len() < content_len {
        let n = stream.read(&mut tmp).await.unwrap_or(0);
        if n == 0 {
            break;
        }
        body.extend_from_slice(&tmp[..n]);
    }
    body.truncate(content_len);
    (method, path, headers, body)
}

async fn write_http_response(
    stream: &mut TcpStream,
    status: &str,
    extra_headers: &[(&str, &str)],
    body: &[u8],
) {
    let mut resp = format!(
        "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n",
        body.len()
    );
    for (k, v) in extra_headers {
        resp.push_str(&format!("{k}: {v}\r\n"));
    }
    resp.push_str("\r\n");
    let _ = stream.write_all(resp.as_bytes()).await;
    let _ = stream.write_all(body).await;
    let _ = stream.flush().await;
}

fn build_director() -> Arc<RequestDirector> {
    let mut director = RequestDirector::new();
    director.add_handler(Arc::new(ReqwestHandler::default()));
    Arc::new(director)
}

#[tokio::test]
async fn loopback_non_2xx_preserves_status_and_body() {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let addr = listener.local_addr().expect("addr");

    tokio::spawn(async move {
        if let Ok((mut sock, _)) = listener.accept().await {
            let _ = read_http_request(&mut sock).await;
            write_http_response(
                &mut sock,
                "403 Forbidden",
                &[("X-Reason", "blocked")],
                b"access denied payload",
            )
            .await;
        }
    });

    let director = build_director();
    let req = Request::get(format!("http://{addr}/secret")).expect("req");
    let err = director.send(&req).await;
    match err {
        Err(NetError::HttpError {
            status,
            headers,
            body,
            redirect_loop,
            ..
        }) => {
            assert_eq!(status, 403);
            assert!(!redirect_loop);
            assert_eq!(
                headers.get("x-reason").and_then(|v| v.to_str().ok()),
                Some("blocked")
            );
            assert_eq!(&body[..], b"access denied payload");
        }
        Ok(_) => panic!("expected HttpError, got Ok(Response)"),
        Err(e) => panic!("expected HttpError, got {e:?}"),
    }
}

#[tokio::test]
async fn loopback_redirects_and_loop_detection() {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let addr = listener.local_addr().expect("addr");

    tokio::spawn(async move {
        loop {
            let Ok((mut sock, _)) = listener.accept().await else {
                break;
            };
            let (method, path, headers, body) = read_http_request(&mut sock).await;
            match path.as_str() {
                "/r302" => {
                    write_http_response(
                        &mut sock,
                        "302 Found",
                        &[("Location", "/final302"), ("Set-Cookie", "hop=yes; Path=/")],
                        b"",
                    )
                    .await;
                }
                "/final302" => {
                    let cookie = headers.get("cookie").cloned().unwrap_or_default();
                    let payload = format!("{method}:{cookie}:{}", String::from_utf8_lossy(&body));
                    write_http_response(&mut sock, "200 OK", &[], payload.as_bytes()).await;
                }
                "/r307" => {
                    write_http_response(
                        &mut sock,
                        "307 Temporary Redirect",
                        &[("Location", "/final307")],
                        b"",
                    )
                    .await;
                }
                "/final307" => {
                    let auth = headers.get("authorization").cloned().unwrap_or_default();
                    let payload = format!("{method}:{auth}:{}", String::from_utf8_lossy(&body));
                    write_http_response(&mut sock, "200 OK", &[], payload.as_bytes()).await;
                }
                "/loop_a" => {
                    write_http_response(&mut sock, "302 Found", &[("Location", "/loop_b")], b"")
                        .await;
                }
                "/loop_b" => {
                    write_http_response(&mut sock, "302 Found", &[("Location", "/loop_a")], b"")
                        .await;
                }
                _ => write_http_response(&mut sock, "404 Not Found", &[], b"").await,
            }
        }
    });

    let director = build_director();

    // 302 POST -> GET, preserves Set-Cookie across hops.
    let req302 = Request::post(format!("http://{addr}/r302"), "ignored-body").expect("req");
    let resp302 = director.send(&req302).await.expect("302 ok");
    assert_eq!(resp302.text().await.expect("text"), "GET:hop=yes:");

    // 307 POST -> POST, preserves Authorization + body.
    let req307 = Request::post(format!("http://{addr}/r307"), "keep-me")
        .expect("req")
        .with_header("Authorization", "Bearer tok")
        .expect("hdr");
    let resp307 = director.send(&req307).await.expect("307 ok");
    assert_eq!(
        resp307.text().await.expect("text"),
        "POST:Bearer tok:keep-me"
    );

    // Loop detection.
    let req_loop = Request::get(format!("http://{addr}/loop_a")).expect("req");
    let loop_err = director.send(&req_loop).await;
    assert!(matches!(
        loop_err,
        Err(NetError::HttpError {
            redirect_loop: true,
            ..
        })
    ));
}

#[tokio::test]
async fn loopback_resumable_http_download() {
    let full_data: Vec<u8> = (0..1024u32).map(|i| (i % 251) as u8).collect();
    let full_clone = full_data.clone();

    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let addr = listener.local_addr().expect("addr");

    tokio::spawn(async move {
        if let Ok((mut sock, _)) = listener.accept().await {
            let (_m, _p, headers, _b) = read_http_request(&mut sock).await;
            if let Some(range) = headers.get("range")
                && let Some(start_s) = range
                    .strip_prefix("bytes=")
                    .and_then(|r| r.strip_suffix('-'))
                && let Ok(start) = start_s.parse::<usize>()
            {
                let total = full_clone.len();
                let end = total - 1;
                let cr = format!("bytes {start}-{end}/{total}");
                write_http_response(
                    &mut sock,
                    "206 Partial Content",
                    &[("Content-Range", &cr)],
                    &full_clone[start..],
                )
                .await;
                return;
            }
            write_http_response(&mut sock, "200 OK", &[], &full_clone).await;
        }
    });

    let dir = tempfile::tempdir().expect("tempdir");
    let dest = dir.path().join("video.bin");
    let part = dir.path().join("video.bin.part");
    std::fs::write(&part, &full_data[..300]).expect("write partial");

    let dl = HttpDownloader::new(build_director());
    let progress_hits = Arc::new(AtomicUsize::new(0));
    let hits_cb = Arc::clone(&progress_hits);
    let cb = Arc::new(move |_info: &ytdlp_net::downloader::ProgressInfo| {
        hits_cb.fetch_add(1, Ordering::SeqCst);
    });

    let res = dl
        .download(
            &format!("http://{addr}/video.bin"),
            &dest,
            &DownloadOptions::default(),
            Some(cb),
        )
        .await
        .expect("download ok");

    assert_eq!(res.resumed_from, 300);
    assert_eq!(res.bytes_written, 1024);
    assert!(!part.exists());
    assert_eq!(std::fs::read(&dest).expect("read dest"), full_data);
    assert!(progress_hits.load(Ordering::SeqCst) >= 1);
}

#[tokio::test]
async fn loopback_hls_aes128_decryption() {
    let key: [u8; 16] = *b"0123456789abcdef";
    let iv: [u8; 16] = [0u8; 16];
    let plain0 = b"segment-zero-plaintext-data-1234";
    let plain1 = b"segment-one-plaintext-data-56789";

    let enc0 = Aes128CbcEnc::new(&key.into(), &iv.into()).encrypt_padded_vec::<Pkcs7>(plain0);
    let enc1 = Aes128CbcEnc::new(&key.into(), &iv.into()).encrypt_padded_vec::<Pkcs7>(plain1);

    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let addr = listener.local_addr().expect("addr");

    let master_m3u8 = "#EXTM3U\n#EXT-X-STREAM-INF:BANDWIDTH=800000\n/media.m3u8\n";
    let media_m3u8 = "\
#EXTM3U
#EXT-X-MEDIA-SEQUENCE:0
#EXT-X-KEY:METHOD=AES-128,URI=\"/key.bin\",IV=0x00000000000000000000000000000000
#EXTINF:4.0,
/seg0.ts
#EXTINF:4.0,
/seg1.ts
#EXT-X-ENDLIST
";

    tokio::spawn(async move {
        loop {
            let Ok((mut sock, _)) = listener.accept().await else {
                break;
            };
            let (_m, path, _h, _b) = read_http_request(&mut sock).await;
            match path.as_str() {
                "/master.m3u8" => {
                    write_http_response(&mut sock, "200 OK", &[], master_m3u8.as_bytes()).await;
                }
                "/media.m3u8" => {
                    write_http_response(&mut sock, "200 OK", &[], media_m3u8.as_bytes()).await;
                }
                "/key.bin" => {
                    write_http_response(&mut sock, "200 OK", &[], &key).await;
                }
                "/seg0.ts" => {
                    write_http_response(&mut sock, "200 OK", &[], &enc0).await;
                }
                "/seg1.ts" => {
                    write_http_response(&mut sock, "200 OK", &[], &enc1).await;
                }
                _ => write_http_response(&mut sock, "404 Not Found", &[], b"").await,
            }
        }
    });

    let dir = tempfile::tempdir().expect("tempdir");
    let dest = dir.path().join("hls_out.ts");
    let dl = HlsDownloader::new(build_director());
    let res = dl
        .download(
            &format!("http://{addr}/master.m3u8"),
            &dest,
            &DownloadOptions::default(),
            None,
        )
        .await
        .expect("hls ok");

    let mut expected = Vec::new();
    expected.extend_from_slice(plain0);
    expected.extend_from_slice(plain1);
    assert_eq!(res.bytes_written as usize, expected.len());
    assert_eq!(std::fs::read(&dest).expect("read"), expected);
}

#[tokio::test]
async fn loopback_dash_mpd_download() {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let addr = listener.local_addr().expect("addr");

    let mpd = r#"<?xml version="1.0" encoding="utf-8"?>
<MPD type="static" mediaPresentationDuration="PT2S">
  <Period>
    <AdaptationSet mimeType="video/mp4">
      <Representation id="1" bandwidth="500000">
        <SegmentTemplate initialization="/init.mp4" media="/seg-$Number%02d$.m4s" startNumber="1" duration="10" timescale="10"/>
      </Representation>
    </AdaptationSet>
  </Period>
</MPD>"#;

    tokio::spawn(async move {
        loop {
            let Ok((mut sock, _)) = listener.accept().await else {
                break;
            };
            let (_m, path, _h, _b) = read_http_request(&mut sock).await;
            match path.as_str() {
                "/manifest.mpd" => {
                    write_http_response(&mut sock, "200 OK", &[], mpd.as_bytes()).await;
                }
                "/init.mp4" => write_http_response(&mut sock, "200 OK", &[], b"INIT").await,
                "/seg-01.m4s" => write_http_response(&mut sock, "200 OK", &[], b"SEG1").await,
                "/seg-02.m4s" => write_http_response(&mut sock, "200 OK", &[], b"SEG2").await,
                _ => write_http_response(&mut sock, "404 Not Found", &[], b"").await,
            }
        }
    });

    let dir = tempfile::tempdir().expect("tempdir");
    let dest = dir.path().join("dash_out.mp4");
    let dl = DashDownloader::new(build_director());
    let res = dl
        .download(
            &format!("http://{addr}/manifest.mpd"),
            &dest,
            &DownloadOptions::default(),
            None,
        )
        .await
        .expect("dash ok");

    assert_eq!(res.bytes_written, 12);
    assert_eq!(std::fs::read(&dest).expect("read"), b"INITSEG1SEG2");
}
