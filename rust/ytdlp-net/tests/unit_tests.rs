use std::path::Path;
use std::sync::Arc;

use async_trait::async_trait;
use bytes::Bytes;
use http::HeaderMap;

use ytdlp_net::downloader::dash::{expand_dash_template, parse_iso8601_duration, parse_mpd};
use ytdlp_net::downloader::hls::{M3u8Playlist, decrypt_aes128_cbc, parse_m3u8};
use ytdlp_net::downloader::http::parse_content_range;
use ytdlp_net::networking::{
    CookieJar, HttpMethod, NetError, Request, RequestDirector, RequestHandler, Response,
};
use ytdlp_net::postprocessor::ffmpeg::{
    AudioCodec, FFmpegPostProcessor, MergeStream, parse_ffmpeg_version_line,
};
use ytdlp_net::postprocessor::xattr_pp::{format_apple_where_froms_plist, hyphenate_date};
use ytdlp_net::postprocessor::{MediaInfo, PostProcessor, XAttrPostProcessor};

#[test]
fn netscape_cookies_parse_match_and_roundtrip() {
    let raw = "\
# Netscape HTTP Cookie File
#HttpOnly_.example.com\tTRUE\t/api\tFALSE\t0\tsess\tabc123
sub.example.com\tFALSE\t/\tTRUE\t4102444800\tpref\tdark
";
    let mut jar = CookieJar::new();
    assert!(jar.load_from_str(raw).is_ok());
    assert_eq!(jar.len(), 2);

    // HTTP request to sub.example.com/api/v1 should match sess (httponly, subdomain, /api)
    // but NOT pref (secure=TRUE).
    let hdr_http = jar
        .get_cookie_header("http://sub.example.com/api/v1")
        .ok()
        .flatten();
    assert_eq!(hdr_http.as_deref(), Some("sess=abc123"));

    // HTTPS request to sub.example.com/api/v1 should match both.
    let hdr_https = jar
        .get_cookie_header("https://sub.example.com/api/v1")
        .ok()
        .flatten();
    assert_eq!(hdr_https.as_deref(), Some("sess=abc123; pref=dark"));

    // Save with ignore_discard=true (keeps session cookie with expires=0) and reload.
    let saved = jar.save_to_string(true, true);
    assert!(saved.contains("#HttpOnly_.example.com\tTRUE\t/api\tFALSE\t0\tsess\tabc123"));
    let mut jar2 = CookieJar::new();
    assert!(jar2.load_from_str(&saved).is_ok());
    assert_eq!(jar2.len(), 2);
}

#[test]
fn netscape_cookies_rejects_json() {
    let mut jar = CookieJar::new();
    let err = jar.load_from_str(r#"[{"name": "a"}]"#);
    assert!(matches!(err, Err(NetError::CookieError(_))));
}

#[test]
fn redirect_method_semantics_match_ytdlp() {
    assert_eq!(HttpMethod::Post.redirect_method(301), HttpMethod::Get);
    assert_eq!(HttpMethod::Post.redirect_method(302), HttpMethod::Get);
    assert_eq!(HttpMethod::Put.redirect_method(302), HttpMethod::Put);
    assert_eq!(HttpMethod::Post.redirect_method(303), HttpMethod::Get);
    assert_eq!(HttpMethod::Head.redirect_method(303), HttpMethod::Head);
    assert_eq!(HttpMethod::Post.redirect_method(307), HttpMethod::Post);
    assert_eq!(HttpMethod::Post.redirect_method(308), HttpMethod::Post);
}

struct MockHandler {
    name: &'static str,
    supported_scheme: &'static str,
    body: &'static str,
}

#[async_trait]
impl RequestHandler for MockHandler {
    fn rh_name(&self) -> &str {
        self.name
    }

    fn validate(&self, request: &Request) -> Result<(), NetError> {
        if request.url.starts_with(self.supported_scheme) {
            Ok(())
        } else {
            Err(NetError::UnsupportedRequest(format!(
                "scheme not {}",
                self.supported_scheme
            )))
        }
    }

    async fn send(&self, request: &Request) -> Result<Response, NetError> {
        Ok(Response::from_bytes(
            request.url.clone(),
            200,
            "OK".to_string(),
            HeaderMap::new(),
            Bytes::from_static(self.body.as_bytes()),
        ))
    }
}

#[tokio::test]
async fn request_director_preference_and_fallback() {
    let mut director = RequestDirector::new();
    director.add_handler(Arc::new(MockHandler {
        name: "low",
        supported_scheme: "http://",
        body: "from-low",
    }));
    director.add_handler(Arc::new(MockHandler {
        name: "high",
        supported_scheme: "http://",
        body: "from-high",
    }));
    director.add_preference(Arc::new(|h, _| if h.rh_name() == "high" { 100 } else { 0 }));

    let req = Request::get("http://example.com/test").expect("valid url");
    let resp = director.send(&req).await.expect("ok");
    let text = resp.text().await.expect("text");
    assert_eq!(text, "from-high");

    let ftp_req = Request::get("ftp://example.com/file").expect("valid url");
    let err = director.send(&ftp_req).await;
    assert!(matches!(err, Err(NetError::NoSupportingHandlers(_))));
}

#[test]
fn parse_content_range_variants() {
    assert_eq!(
        parse_content_range("bytes 100-199/500"),
        Some((100, 199, Some(500)))
    );
    assert_eq!(parse_content_range("bytes 0-9/*"), Some((0, 9, None)));
    assert_eq!(parse_content_range("invalid"), None);
}

#[test]
fn parse_m3u8_media_and_drm_detection() {
    let media = "\
#EXTM3U
#EXT-X-MEDIA-SEQUENCE:5
#EXT-X-MAP:URI=\"init.mp4\",BYTERANGE=\"100@0\"
#EXT-X-KEY:METHOD=AES-128,URI=\"key.bin\"
#EXTINF:4.0,
#EXT-X-BYTERANGE:200@100
seg0.ts
#EXTINF:4.0,
seg1.ts
";
    let parsed = parse_m3u8(media, "https://cdn.example.com/hls/playlist.m3u8").expect("parsed");
    match parsed {
        M3u8Playlist::Media {
            media_sequence,
            init_segment,
            segments,
        } => {
            assert_eq!(media_sequence, 5);
            assert_eq!(
                init_segment,
                Some((
                    "https://cdn.example.com/hls/init.mp4".to_string(),
                    Some((0, 100))
                ))
            );
            assert_eq!(segments.len(), 2);
            assert_eq!(segments[0].sequence, 5);
            assert_eq!(segments[0].byte_range, Some((100, 200)));
            assert_eq!(segments[1].sequence, 6);
            assert_eq!(segments[1].url, "https://cdn.example.com/hls/seg1.ts");
        }
        M3u8Playlist::Master { .. } => panic!("expected media playlist"),
    }

    let drm = "#EXTM3U\n#EXT-X-KEY:METHOD=SAMPLE-AES,URI=\"skd://key\"\n#EXTINF:2,\nseg.ts\n";
    assert!(parse_m3u8(drm, "https://cdn.example.com/p.m3u8").is_err());
}

#[test]
fn aes128_cbc_decrypt_rejects_bad_padding() {
    let key = [0x11u8; 16];
    let iv = [0x22u8; 16];
    let bad_len = vec![0u8; 15];
    assert!(decrypt_aes128_cbc(&bad_len, &key, &iv).is_err());
}

#[test]
fn dash_mpd_timeline_and_template_expansion() {
    assert_eq!(
        expand_dash_template(
            "chunk-$RepresentationID$-$Number%04d$-$Time$.m4s",
            "v1",
            7,
            140
        ),
        "chunk-v1-0007-140.m4s"
    );
    assert_eq!(parse_iso8601_duration("PT1M30.5S"), Some(90.5));

    let mpd = r#"<?xml version="1.0" encoding="utf-8"?>
<MPD type="static" mediaPresentationDuration="PT6S">
  <Period>
    <AdaptationSet mimeType="video/mp4">
      <SegmentTemplate initialization="init-$RepresentationID$.mp4" media="seg-$RepresentationID$-$Number$.m4s" startNumber="1" timescale="1000">
        <SegmentTimeline>
          <S t="0" d="2000" r="2"/>
        </SegmentTimeline>
      </SegmentTemplate>
      <Representation id="hd" bandwidth="1500000"/>
    </AdaptationSet>
  </Period>
</MPD>"#;
    let reps = parse_mpd(mpd, "https://cdn.example.com/dash/manifest.mpd").expect("parsed");
    assert_eq!(reps.len(), 1);
    assert_eq!(reps[0].id, "hd");
    assert_eq!(
        reps[0].init_segment.as_ref().map(|s| s.url.as_str()),
        Some("https://cdn.example.com/dash/init-hd.mp4")
    );
    assert_eq!(reps[0].segments.len(), 3);
    assert_eq!(
        reps[0].segments[2].url,
        "https://cdn.example.com/dash/seg-hd-3.m4s"
    );
}

#[test]
fn ffmpeg_arg_generation_and_version_parsing() {
    assert_eq!(
        parse_ffmpeg_version_line("ffmpeg version 7:6.1.1-3ubuntu5 Copyright (c)"),
        Some("6.1.1".to_string())
    );
    assert_eq!(
        parse_ffmpeg_version_line("ffmpeg version n7.1 Copyright (c)"),
        Some("7.1".to_string())
    );

    let ff = FFmpegPostProcessor::with_paths(
        Some(Path::new("/usr/bin/ffmpeg").to_path_buf()),
        Some(Path::new("/usr/bin/ffprobe").to_path_buf()),
        Some("7.1".to_string()),
    );

    let remux = ff.build_remux_args(Path::new("-dash:file.mkv"), Path::new("out.mp4"), "mp4");
    assert!(remux.contains(&"file:-dash:file.mkv".to_string()));
    assert!(remux.contains(&"mov_text".to_string()));
    assert!(remux.contains(&"+faststart".to_string()));
    assert!(remux.ends_with(&["file:out.mp4".to_string()]));

    let merge = ff.build_merge_args(
        &[
            MergeStream {
                filepath: Path::new("video.mp4").to_path_buf(),
                has_audio: false,
                has_video: true,
                is_m3u8_aac: false,
            },
            MergeStream {
                filepath: Path::new("audio.m4a").to_path_buf(),
                has_audio: true,
                has_video: false,
                is_m3u8_aac: true,
            },
        ],
        Path::new("merged.mp4"),
    );
    assert!(merge.contains(&"0:v:0".to_string()));
    assert!(merge.contains(&"1:a:0".to_string()));
    assert!(merge.contains(&"aac_adtstoasc".to_string()));

    let audio = ff.build_extract_audio_args(
        Path::new("in.webm"),
        Path::new("out.mp3"),
        AudioCodec::Mp3,
        Some(5.0),
    );
    assert!(audio.contains(&"-vn".to_string()));
    assert!(audio.contains(&"libmp3lame".to_string()));
    assert!(audio.contains(&"-q:a".to_string()));
}

#[test]
fn xattr_formatting_and_unix_write() {
    assert_eq!(hyphenate_date("20261127"), "2026-11-27");
    assert_eq!(hyphenate_date("2026-11-27"), "2026-11-27");
    let plist = format_apple_where_froms_plist("https://example.com/watch?v=1&a=2");
    assert!(plist.contains("<string>https://example.com/watch?v=1&amp;a=2</string>"));

    #[cfg(unix)]
    {
        let tmp = tempfile::NamedTempFile::new().expect("temp file");
        let pp = XAttrPostProcessor::new();
        let mut info = MediaInfo {
            filepath: tmp.path().to_path_buf(),
            ext: "mp4".to_string(),
            title: Some("Sample Title".to_string()),
            upload_date: Some("20261127".to_string()),
            webpage_url: Some("https://example.com/v".to_string()),
            ..Default::default()
        };
        pp.run(&mut info).expect("xattr write");
        let val = xattr::get(tmp.path(), "user.dublincore.title")
            .expect("xattr read")
            .expect("value present");
        assert_eq!(val, b"Sample Title");
    }
}
