use std::sync::Arc;
use std::thread;

use serde_json::json;
use ytdlp_extractors::format_selector::{FormatSelector, FormatSort, parse_filesize};
use ytdlp_extractors::generic::{GenericIe, parse_iso8601_duration};
use ytdlp_extractors::model::{ExtractionContext, Format, InfoExtractor};
use ytdlp_extractors::youtube::client::InnertubeClient;
use ytdlp_extractors::youtube::ie::{YoutubeIe, extract_video_id, is_valid_video_id};
use ytdlp_extractors::youtube::jsc::{
    EmbeddedJsRuntime, ExternalJsRuntime, JsChallengeDirector, JsChallengeInput,
    JsChallengeRequest, JsChallengeType, JsRuntimeKind, PlayerSource, VENDORED_EJS_CORE_MIN_JS,
    VENDORED_EJS_HASHES, VENDORED_EJS_LIB_MIN_JS, VENDORED_EJS_VERSION, sha3_512_hex,
    verify_sha3_512,
};
use ytdlp_extractors::youtube::player_response::{
    append_pot_param, apply_signature, extract_initial_player_response_from_html, extract_n_param,
    extract_player_js_url, extract_sts_from_html, extract_sts_from_player_js, extract_visitor_data,
    parse_player_response, replace_n_param,
};
use ytdlp_extractors::youtube::pot::{
    ManualPoTokenProvider, MemoryLruCache, PoTokenContext, PoTokenManager, PoTokenRequest,
    PoTokenResponse, PoTokenSpec, build_bgutil_get_pot_request,
};

fn sample_formats() -> Vec<Format> {
    vec![
        Format {
            format_id: "18".into(),
            url: "https://example.com/18.mp4".into(),
            ext: "mp4".into(),
            vcodec: Some("avc1.42001E".into()),
            acodec: Some("mp4a.40.2".into()),
            width: Some(640),
            height: Some(360),
            fps: Some(30.0),
            tbr: Some(500.0),
            filesize: Some(10_000_000),
            protocol: Some("https".into()),
            ..Format::default()
        },
        Format {
            format_id: "137".into(),
            url: "https://example.com/137.mp4".into(),
            ext: "mp4".into(),
            vcodec: Some("avc1.640028".into()),
            acodec: Some("none".into()),
            width: Some(1920),
            height: Some(1080),
            fps: Some(30.0),
            tbr: Some(4000.0),
            vbr: Some(4000.0),
            filesize: Some(80_000_000),
            protocol: Some("https".into()),
            ..Format::default()
        },
        Format {
            format_id: "248".into(),
            url: "https://example.com/248.webm".into(),
            ext: "webm".into(),
            vcodec: Some("vp9".into()),
            acodec: Some("none".into()),
            width: Some(1920),
            height: Some(1080),
            fps: Some(30.0),
            tbr: Some(3200.0),
            vbr: Some(3200.0),
            filesize: Some(60_000_000),
            protocol: Some("https".into()),
            ..Format::default()
        },
        Format {
            format_id: "313".into(),
            url: "https://example.com/313.webm".into(),
            ext: "webm".into(),
            vcodec: Some("vp9".into()),
            acodec: Some("none".into()),
            width: Some(3840),
            height: Some(2160),
            fps: Some(60.0),
            tbr: Some(15000.0),
            vbr: Some(15000.0),
            filesize: Some(300_000_000),
            protocol: Some("https".into()),
            ..Format::default()
        },
        Format {
            format_id: "140".into(),
            url: "https://example.com/140.m4a".into(),
            ext: "m4a".into(),
            vcodec: Some("none".into()),
            acodec: Some("mp4a.40.2".into()),
            abr: Some(128.0),
            tbr: Some(128.0),
            asr: Some(44100),
            filesize: Some(3_000_000),
            protocol: Some("https".into()),
            ..Format::default()
        },
        Format {
            format_id: "251".into(),
            url: "https://example.com/251.webm".into(),
            ext: "webm".into(),
            vcodec: Some("none".into()),
            acodec: Some("opus".into()),
            abr: Some(160.0),
            tbr: Some(160.0),
            asr: Some(48000),
            filesize: Some(3_500_000),
            protocol: Some("https".into()),
            ..Format::default()
        },
    ]
}

// ---------------------------------------------------------------------------
// FormatSelector & FormatSort tests
// ---------------------------------------------------------------------------

#[test]
fn format_selector_bv_plus_ba_or_b() {
    let fmts = sample_formats();
    let sel = FormatSelector::parse("bv*+ba/b").unwrap();
    let picked = sel.select_sorted(&fmts, None, false);
    assert_eq!(picked.len(), 1);
    assert_eq!(picked[0].format_id, "313+251");
    assert_eq!(picked[0].ext, "webm");
    assert_eq!(picked[0].requested_formats.len(), 2);
}

#[test]
fn format_selector_filters_and_fallback() {
    let fmts = sample_formats();
    let sel =
        FormatSelector::parse("bestvideo[ext=mp4][height<=1080]+bestaudio[ext=m4a]/best").unwrap();
    let picked = sel.select_sorted(&fmts, None, false);
    assert_eq!(picked.len(), 1);
    assert_eq!(picked[0].format_id, "137+140");
    assert_eq!(picked[0].ext, "mp4");
}

#[test]
fn format_selector_worst_and_specific_id() {
    let fmts = sample_formats();
    let worst = FormatSelector::parse("worst")
        .unwrap()
        .select_sorted(&fmts, None, false);
    assert_eq!(worst.len(), 1);
    assert_eq!(worst[0].format_id, "18");

    let by_id = FormatSelector::parse("137")
        .unwrap()
        .select_sorted(&fmts, None, false);
    assert_eq!(by_id.len(), 1);
    assert_eq!(by_id[0].format_id, "137");

    let fallback = FormatSelector::parse("999/18")
        .unwrap()
        .select_sorted(&fmts, None, false);
    assert_eq!(fallback.len(), 1);
    assert_eq!(fallback[0].format_id, "18");
}

#[test]
fn format_selector_string_and_size_filters() {
    let fmts = sample_formats();
    let sel = FormatSelector::parse("bv[vcodec^=avc1][filesize<100M]").unwrap();
    let picked = sel.select_sorted(&fmts, None, false);
    assert_eq!(picked.len(), 1);
    assert_eq!(picked[0].format_id, "137");
    assert_eq!(parse_filesize("50MiB"), Some(52_428_800));
}

#[test]
fn format_sort_res_limit_and_plus_size() {
    let fmts = sample_formats();
    let sort_res = FormatSort::parse("res:1080").unwrap();
    let sel = FormatSelector::parse("bv*").unwrap();
    let picked = sel.select_sorted(&fmts, Some(&sort_res), false);
    assert_eq!(picked.len(), 1);
    // 248 (vp9 1080p) beats 137 (avc1 1080p) and both beat 313 (2160p > 1080)
    assert_eq!(picked[0].format_id, "248");

    let sort_size = FormatSort::parse("+size").unwrap();
    let picked_small =
        FormatSelector::parse("bv")
            .unwrap()
            .select_sorted(&fmts, Some(&sort_size), false);
    assert_eq!(picked_small.len(), 1);
    assert_eq!(picked_small[0].format_id, "248");
}

#[test]
fn format_selector_invalid_spec_returns_err() {
    assert!(FormatSelector::parse("").is_err());
    assert!(FormatSelector::parse("best[unclosed").is_err());
    assert!(FormatSort::parse("res:notanumber").is_err());
}

// ---------------------------------------------------------------------------
// GenericIe tests
// ---------------------------------------------------------------------------

#[test]
fn generic_ie_direct_media_by_content_type_and_ext() {
    let ie = GenericIe::new();
    assert_eq!(ie.ie_key(), "Generic");
    assert!(ie.suitable("https://example.com/video.mp4"));
    assert!(!ie.suitable("not a url"));

    let ctx = ExtractionContext::with_content_type("audio/mpeg; charset=utf-8");
    let info = ie.extract("https://example.com/stream", &ctx).unwrap();
    assert!(info.direct);
    assert_eq!(info.formats.len(), 1);
    assert_eq!(info.formats[0].ext, "mp3");
    assert_eq!(info.formats[0].vcodec.as_deref(), Some("none"));

    let info2 = ie
        .extract(
            "https://cdn.example.com/clip.webm",
            &ExtractionContext::default(),
        )
        .unwrap();
    assert!(info2.direct);
    assert_eq!(info2.formats[0].ext, "webm");
}

#[test]
fn generic_ie_html_video_og_twitter_json_ld_and_manifests() {
    let ie = GenericIe::new();
    let html = r#"
    <!doctype html>
    <html>
    <head>
        <title>Sample Page</title>
        <meta property="og:title" content="OG Video Title &amp; More" />
        <meta property="og:description" content="OG desc" />
        <meta property="og:image" content="/thumb.jpg" />
        <meta property="og:video" content="https://cdn.example.com/og.mp4" />
        <meta name="twitter:player:stream" content="https://cdn.example.com/tw.mp4" />
        <script type="application/ld+json">
        {
            "@context": "https://schema.org",
            "@type": "VideoObject",
            "name": "LD Video",
            "duration": "PT1M30S",
            "contentUrl": "/ld/video.mp4"
        }
        </script>
    </head>
    <body>
        <video controls>
            <source src="/media/hd.mp4" type="video/mp4" />
            <source src="/media/hd.webm" type="video/webm" />
        </video>
        <script>
            var hls = "https://cdn.example.com/live/master.m3u8?token=abc";
            var mpd = "https://cdn.example.com/dash/manifest.mpd";
        </script>
    </body>
    </html>
    "#;

    let ctx = ExtractionContext::with_webpage(html);
    let info = ie.extract("https://example.com/watch", &ctx).unwrap();
    assert_eq!(info.title, "OG Video Title & More");
    assert_eq!(info.description.as_deref(), Some("OG desc"));
    assert_eq!(info.duration, Some(90.0));
    assert_eq!(info.thumbnails.len(), 1);
    assert_eq!(info.thumbnails[0].url, "https://example.com/thumb.jpg");

    let urls: Vec<&str> = info.formats.iter().map(|f| f.url.as_str()).collect();
    assert!(urls.contains(&"https://example.com/ld/video.mp4"));
    assert!(urls.contains(&"https://cdn.example.com/og.mp4"));
    assert!(urls.contains(&"https://cdn.example.com/tw.mp4"));
    assert!(urls.contains(&"https://example.com/media/hd.mp4"));
    assert!(urls.contains(&"https://example.com/media/hd.webm"));
    assert!(urls.contains(&"https://cdn.example.com/live/master.m3u8?token=abc"));
    assert!(urls.contains(&"https://cdn.example.com/dash/manifest.mpd"));
    assert_eq!(parse_iso8601_duration("PT1H2M3S"), Some(3723.0));
}

// ---------------------------------------------------------------------------
// YoutubeIe URL matching & InnertubeClient tests
// ---------------------------------------------------------------------------

#[test]
fn youtube_url_matching_and_id_validation() {
    let ie = YoutubeIe::new();
    assert_eq!(ie.ie_key(), "Youtube");

    let cases = [
        (
            "https://www.youtube.com/watch?v=YE7VzlLtp-4&t=1s",
            "YE7VzlLtp-4",
        ),
        ("https://youtu.be/YE7VzlLtp-4?si=xyz", "YE7VzlLtp-4"),
        ("https://www.youtube.com/shorts/dQw4w9WgXcQ", "dQw4w9WgXcQ"),
        ("https://www.youtube.com/embed/dQw4w9WgXcQ", "dQw4w9WgXcQ"),
        ("https://www.youtube.com/live/jfKfPfyJRdk", "jfKfPfyJRdk"),
        (
            "https://music.youtube.com/watch?v=YE7VzlLtp-4",
            "YE7VzlLtp-4",
        ),
        ("YE7VzlLtp-4", "YE7VzlLtp-4"),
    ];
    for (url, expected_id) in cases {
        assert!(ie.suitable(url), "expected suitable for {url}");
        assert_eq!(extract_video_id(url).as_deref(), Some(expected_id));
    }

    assert!(!is_valid_video_id("too_short"));
    assert!(!is_valid_video_id("invalid!char"));
    assert!(!ie.suitable("https://example.com/watch?v=YE7VzlLtp-4"));
    assert!(!ie.suitable("https://www.youtube.com/embed/videoseries"));
}

#[test]
fn innertube_clients_definitions() {
    for client in InnertubeClient::all() {
        let cfg = client.config();
        let ctx = cfg.to_context_json();
        assert_eq!(ctx["client"]["clientName"], cfg.client_name);
        assert_eq!(ctx["client"]["clientVersion"], cfg.client_version);
    }
    assert_eq!(
        InnertubeClient::from_key("android"),
        Some(InnertubeClient::Android)
    );
    assert_eq!(
        InnertubeClient::from_key("android_vr"),
        Some(InnertubeClient::AndroidVr)
    );
    assert_eq!(
        InnertubeClient::from_key("ios_producer"),
        Some(InnertubeClient::IosProducer)
    );
    assert_eq!(InnertubeClient::from_key("tv"), Some(InnertubeClient::Tv));
    assert_eq!(
        InnertubeClient::from_key("mweb"),
        Some(InnertubeClient::Mweb)
    );
}

// ---------------------------------------------------------------------------
// ytInitialPlayerResponse parsing tests
// ---------------------------------------------------------------------------

#[test]
fn parse_yt_initial_player_response_full() {
    let pr = json!({
        "playabilityStatus": { "status": "OK" },
        "videoDetails": {
            "videoId": "YE7VzlLtp-4",
            "title": "Big Buck Bunny",
            "lengthSeconds": "596",
            "keywords": ["animation", "blender"],
            "channelId": "UCSMOQeBJ2RAnuFungnQOxLg",
            "shortDescription": "Open movie",
            "viewCount": "123456",
            "author": "Blender",
            "isLiveContent": false,
            "thumbnail": {
                "thumbnails": [
                    { "url": "https://i.ytimg.com/vi/YE7VzlLtp-4/hqdefault.jpg", "width": 480, "height": 360 }
                ]
            }
        },
        "microformat": {
            "playerMicroformatRenderer": {
                "uploadDate": "2008-11-10",
                "category": "Film & Animation"
            }
        },
        "streamingData": {
            "formats": [
                {
                    "itag": 18,
                    "url": "https://r1.googlevideo.com/videoplayback?itag=18",
                    "mimeType": "video/mp4; codecs=\"avc1.42001E, mp4a.40.2\"",
                    "bitrate": 500000,
                    "width": 640,
                    "height": 360,
                    "fps": 30,
                    "contentLength": "1000000"
                }
            ],
            "adaptiveFormats": [
                {
                    "itag": 137,
                    "signatureCipher": "s=abc&sp=sig&url=https%3A%2F%2Fr1.googlevideo.com%2Fvideoplayback%3Fitag%3D137",
                    "mimeType": "video/mp4; codecs=\"avc1.640028\"",
                    "bitrate": 4000000,
                    "width": 1920,
                    "height": 1080,
                    "fps": 30
                },
                {
                    "itag": 251,
                    "url": "https://r1.googlevideo.com/videoplayback?itag=251",
                    "mimeType": "audio/webm; codecs=\"opus\"",
                    "averageBitrate": 160000,
                    "audioSampleRate": "48000",
                    "audioChannels": 2
                }
            ],
            "hlsManifestUrl": "https://manifest.googlevideo.com/api/manifest/hls_variant/1.m3u8",
            "dashManifestUrl": "https://manifest.googlevideo.com/api/manifest/dash/1.mpd"
        },
        "captions": {
            "playerCaptionsTracklistRenderer": {
                "captionTracks": [
                    {
                        "baseUrl": "https://www.youtube.com/api/timedtext?v=YE7VzlLtp-4&lang=en",
                        "name": { "simpleText": "English" },
                        "languageCode": "en"
                    },
                    {
                        "baseUrl": "https://www.youtube.com/api/timedtext?v=YE7VzlLtp-4&lang=es",
                        "name": { "simpleText": "Spanish (auto-generated)" },
                        "languageCode": "es",
                        "kind": "asr"
                    }
                ]
            }
        },
        "playerOverlays": {
            "playerOverlayRenderer": {
                "decoratedPlayerBarRenderer": {
                    "decoratedPlayerBarRenderer": {
                        "playerBar": {
                            "multiMarkersPlayerBarRenderer": {
                                "markersMap": [
                                    {
                                        "key": "DESCRIPTION_CHAPTERS",
                                        "value": {
                                            "chapters": [
                                                { "chapterRenderer": { "title": { "simpleText": "Intro" }, "timeRangeStartMillis": 0 } },
                                                { "chapterRenderer": { "title": { "simpleText": "Forest" }, "timeRangeStartMillis": 120000 } }
                                            ]
                                        }
                                    }
                                ]
                            }
                        }
                    }
                }
            }
        }
    });

    let html = format!("<html><script>var ytInitialPlayerResponse = {pr};</script></html>");
    let extracted_json = extract_initial_player_response_from_html(&html).unwrap();
    let info = parse_player_response(&extracted_json, None).unwrap();

    assert_eq!(info.id, "YE7VzlLtp-4");
    assert_eq!(info.title, "Big Buck Bunny");
    assert_eq!(info.duration, Some(596.0));
    assert_eq!(info.view_count, Some(123_456));
    assert_eq!(info.upload_date.as_deref(), Some("20081110"));
    assert_eq!(info.formats.len(), 5);
    assert_eq!(info.formats[1].format_id, "137");
    assert_eq!(
        info.formats[1].url,
        "https://r1.googlevideo.com/videoplayback?itag=137"
    );
    assert_eq!(info.formats[2].ext, "webm");
    assert_eq!(info.formats[2].acodec.as_deref(), Some("opus"));
    assert_eq!(info.formats[3].protocol.as_deref(), Some("m3u8_native"));
    assert_eq!(
        info.formats[4].protocol.as_deref(),
        Some("http_dash_segments")
    );
    assert!(info.subtitles.contains_key("en"));
    assert!(info.automatic_captions.contains_key("es"));
    assert_eq!(info.chapters.len(), 2);
    assert_eq!(info.chapters[0].end_time, 120.0);
    assert_eq!(info.chapters[1].end_time, 596.0);
}

#[test]
fn parse_player_response_normalizes_iso_upload_date_and_skips_empty_urls() {
    let pr = json!({
        "playabilityStatus": { "status": "OK" },
        "videoDetails": {
            "videoId": "jNQXAC9IVRw",
            "title": "Me at the zoo"
        },
        "microformat": {
            "playerMicroformatRenderer": {
                "uploadDate": "2005-04-23T20:31:52-07:00"
            }
        },
        "streamingData": {
            "adaptiveFormats": [
                {
                    "itag": 137,
                    "mimeType": "video/mp4; codecs=\"avc1.640028\"",
                    "bitrate": 4000000
                },
                {
                    "itag": 140,
                    "url": "https://r1.googlevideo.com/videoplayback?itag=140",
                    "mimeType": "audio/mp4; codecs=\"mp4a.40.2\"",
                    "averageBitrate": 128000
                }
            ]
        }
    });
    let info = parse_player_response(&pr.to_string(), None).unwrap();
    assert_eq!(info.upload_date.as_deref(), Some("20050423"));
    assert_eq!(info.formats.len(), 1);
    assert_eq!(info.formats[0].format_id, "140");
}

#[test]
fn parse_player_response_error_status() {
    let pr = json!({
        "playabilityStatus": {
            "status": "ERROR",
            "reason": "Video unavailable"
        }
    });
    let err = parse_player_response(&pr.to_string(), Some("YE7VzlLtp-4")).unwrap_err();
    assert!(err.to_string().contains("Video unavailable"));
}

// ---------------------------------------------------------------------------
// pot MemoryLruCache tests
// ---------------------------------------------------------------------------

#[test]
fn pot_memory_lru_cache_eviction_ttl_and_concurrency() {
    let cache = Arc::new(MemoryLruCache::new(2));
    cache.store("k1", "tok1", Some(1000)).unwrap();
    cache.store("k2", "tok2", Some(1000)).unwrap();
    // Access k1 so k2 becomes least-recently-used
    assert_eq!(cache.get_at("k1", 500).unwrap().as_deref(), Some("tok1"));
    // Insert k3 -> evicts k2
    cache.store("k3", "tok3", Some(1000)).unwrap();
    assert_eq!(cache.get_at("k2", 500).unwrap(), None);
    assert_eq!(cache.get_at("k1", 500).unwrap().as_deref(), Some("tok1"));
    assert_eq!(cache.get_at("k3", 500).unwrap().as_deref(), Some("tok3"));

    // Expired at t=1000
    assert_eq!(cache.get_at("k1", 1000).unwrap(), None);
    assert!(cache.delete("k3").unwrap());

    // Thread-safety smoke test
    let handles: Vec<_> = (0..4)
        .map(|i| {
            let c = Arc::clone(&cache);
            thread::spawn(move || {
                c.store(format!("t{i}"), format!("v{i}"), None).unwrap();
                let _ = c.get(&format!("t{i}")).unwrap();
            })
        })
        .collect();
    for h in handles {
        h.join().unwrap();
    }

    let req = PoTokenRequest::new(
        PoTokenContext::Gvs,
        json!({"client": {"clientName": "WEB"}}),
    );
    let resp = PoTokenResponse {
        po_token: "abc".into(),
        expires_at: Some(9999),
    };
    assert_eq!(req.context, PoTokenContext::Gvs);
    assert_eq!(resp.po_token, "abc");
}

// ---------------------------------------------------------------------------
// jsc request/response validation & SHA3-512 tests
// ---------------------------------------------------------------------------

#[test]
fn jsc_validation_hash_and_ipc_parsing() {
    assert_eq!(VENDORED_EJS_VERSION, "0.8.0");
    assert_eq!(VENDORED_EJS_HASHES.len(), 6);

    let data = b"yt-dlp-ejs-test";
    let digest = sha3_512_hex(data);
    assert_eq!(digest.len(), 128);
    assert!(verify_sha3_512(data, &digest).is_ok());
    assert!(verify_sha3_512(data, "deadbeef").is_err());

    let bad_req = JsChallengeRequest {
        challenge_type: JsChallengeType::N,
        input: JsChallengeInput {
            player_url: "".into(),
            challenges: vec!["abc".into()],
        },
        video_id: None,
    };
    assert!(bad_req.validate().is_err());

    let req_n = JsChallengeRequest {
        challenge_type: JsChallengeType::N,
        input: JsChallengeInput {
            player_url: "https://www.youtube.com/s/player/1234/base.js".into(),
            challenges: vec!["n1".into()],
        },
        video_id: Some("YE7VzlLtp-4".into()),
    };
    assert!(req_n.validate().is_ok());

    let rt = ExternalJsRuntime::new(JsRuntimeKind::Deno);
    assert!(rt.build_command_args(None).contains(&"run".to_owned()));

    let payload = ExternalJsRuntime::build_ipc_payload(
        "var lib={};",
        "function jsc(){}",
        "player()",
        std::slice::from_ref(&req_n),
    )
    .unwrap();
    assert!(payload.contains("jsc("));

    let stdout = r#"{"type":"result","responses":[{"type":"result","data":{"n1":"solved_n1"}}]}"#;
    let parsed = ExternalJsRuntime::parse_ipc_output(stdout, &[req_n]).unwrap();
    assert_eq!(parsed.len(), 1);
    assert_eq!(
        parsed[0]
            .response
            .as_ref()
            .unwrap()
            .output
            .results
            .get("n1")
            .map(String::as_str),
        Some("solved_n1")
    );
}

#[test]
fn embedded_boa_solves_player_js_sig_and_n_without_subprocess() {
    // Realistic obfuscated YouTube base.js snippet for both sig (with helper object) and n array.
    let player_js = r#"
        var Xk = {
            rA: function(a) { a.reverse(); },
            sB: function(a, b) { a.splice(0, b); },
            sw: function(a, b) { var c = a[0]; a[0] = a[b % a.length]; a[b % a.length] = c; }
        };
        var ab$c = function(a) {
            a = a.split("");
            Xk.sw(a, 2);
            Xk.rA(a);
            Xk.sB(a, 1);
            return a.join("");
        };
        g.set("alr", "yes");
        c && (c = ab$c(decodeURIComponent(c)));

        var _nIdx = [nTransform];
        function nTransform(a) {
            var arr = a.split("");
            arr.reverse();
            return arr.join("") + "_v2";
        }
        b = a.get("n")) && (b = _nIdx[0](b), a.set("n", b));
    "#;

    let req_sig = JsChallengeRequest {
        challenge_type: JsChallengeType::Sig,
        input: JsChallengeInput {
            player_url: "https://www.youtube.com/s/player/deadbeef/base.js".into(),
            challenges: vec!["abcdef".into()],
        },
        video_id: Some("jNQXAC9IVRw".into()),
    };
    let req_n = JsChallengeRequest {
        challenge_type: JsChallengeType::N,
        input: JsChallengeInput {
            player_url: "https://www.youtube.com/s/player/deadbeef/base.js".into(),
            challenges: vec!["hello".into()],
        },
        video_id: Some("jNQXAC9IVRw".into()),
    };

    let director = JsChallengeDirector::from_runtime_specs(&[]);
    let resps = director.solve(player_js, &[req_sig, req_n]).unwrap();
    assert_eq!(resps.len(), 2);

    // "abcdef" -> swap(0,2) => "cbadef" -> reverse => "fedabc" -> splice(0,1) => "edabc"
    let solved_sig = resps[0]
        .response
        .as_ref()
        .unwrap()
        .output
        .results
        .get("abcdef")
        .map(String::as_str);
    assert_eq!(solved_sig, Some("edabc"));

    // "hello" -> reverse + "_v2" => "olleh_v2"
    let solved_n = resps[1]
        .response
        .as_ref()
        .unwrap()
        .output
        .results
        .get("hello")
        .map(String::as_str);
    assert_eq!(solved_n, Some("olleh_v2"));
}

#[test]
fn embedded_boa_solves_ejs_bundle_in_process() {
    let rt = EmbeddedJsRuntime::new();
    let lib_js = "var lib = { tag: 'boa' };";
    let core_js = r#"
        function jsc(input) {
            return {
                type: 'result',
                responses: input.requests.map(function(req) {
                    var data = {};
                    req.challenges.forEach(function(ch) {
                        data[ch] = ch + ':' + globalThis.tag;
                    });
                    return { type: 'result', data: data };
                })
            };
        }
    "#;
    let req = JsChallengeRequest {
        challenge_type: JsChallengeType::N,
        input: JsChallengeInput {
            player_url: "https://www.youtube.com/s/player/abc/base.js".into(),
            challenges: vec!["n_raw".into()],
        },
        video_id: None,
    };
    let resps = rt.solve_ejs(lib_js, core_js, "", &[req]).unwrap();
    assert_eq!(
        resps[0]
            .response
            .as_ref()
            .unwrap()
            .output
            .results
            .get("n_raw")
            .map(String::as_str),
        Some("n_raw:boa")
    );
}

#[test]
fn player_response_preserves_signature_cipher_and_url_helpers() {
    let pr = json!({
        "playabilityStatus": { "status": "OK" },
        "videoDetails": {
            "videoId": "jNQXAC9IVRw",
            "title": "Me at the zoo"
        },
        "responseContext": {
            "visitorData": "Cgtabcdef"
        },
        "streamingData": {
            "adaptiveFormats": [
                {
                    "itag": 137,
                    "mimeType": "video/mp4; codecs=\"avc1.640028\"",
                    "signatureCipher": "s=RAW_SIG&sp=sig&url=https%3A%2F%2Fr1.googlevideo.com%2Fvideoplayback%3Fitag%3D137%26n%3DOLD_N"
                }
            ]
        }
    });

    let info = parse_player_response(&pr.to_string(), None).unwrap();
    assert_eq!(info.formats.len(), 1);
    let fmt = &info.formats[0];
    assert_eq!(fmt.cipher_s.as_deref(), Some("RAW_SIG"));
    assert_eq!(fmt.cipher_sp.as_deref(), Some("sig"));
    assert_eq!(extract_n_param(&fmt.url).as_deref(), Some("OLD_N"));

    // cipher_s and cipher_sp are skipped during InfoDict JSON serialization
    let serialized = serde_json::to_value(fmt).unwrap();
    assert!(serialized.get("cipher_s").is_none());
    assert!(serialized.get("cipher_sp").is_none());

    let url = apply_signature(&fmt.url, fmt.cipher_sp.as_deref(), "SOLVED_SIG");
    let url = replace_n_param(&url, "NEW_N");
    let url = append_pot_param(&url, "POT_VAL");
    assert!(url.contains("sig=SOLVED_SIG"));
    assert!(url.contains("n=NEW_N"));
    assert!(!url.contains("n=OLD_N"));
    assert!(url.contains("pot=POT_VAL"));

    let html = r#"<html><script>ytcfg.set({"VISITOR_DATA":"Cgt_html_vd","PLAYER_JS_URL":"\/s\/player\/12345\/base.js"});</script></html>"#;
    assert_eq!(
        extract_player_js_url(html).as_deref(),
        Some("https://www.youtube.com/s/player/12345/base.js")
    );
    assert_eq!(extract_visitor_data(html).as_deref(), Some("Cgt_html_vd"));
}

#[test]
fn pot_manual_spec_manager_and_bgutil_payload() {
    let spec = PoTokenSpec::parse("web.gvs+TOK_WEB_GVS").unwrap();
    assert_eq!(spec.context, PoTokenContext::Gvs);
    assert_eq!(spec.clients, vec!["web"]);
    assert_eq!(spec.token, "TOK_WEB_GVS");

    let provider =
        ManualPoTokenProvider::from_args(&["web.gvs+TOK_WEB_GVS,all.player+TOK_ANY_PLAYER".into()]);
    let mut mgr = PoTokenManager::new(16);
    mgr.add_provider(Box::new(provider));

    let mut req_gvs = PoTokenRequest::new(
        PoTokenContext::Gvs,
        json!({"client": {"clientName": "WEB"}}),
    );
    req_gvs.visitor_data = Some("VISITOR_123".into());
    req_gvs.video_id = Some("jNQXAC9IVRw".into());

    let got_gvs = mgr.resolve(&req_gvs).unwrap();
    assert_eq!(got_gvs.po_token, "TOK_WEB_GVS");

    let bg_gvs = build_bgutil_get_pot_request(&req_gvs);
    assert_eq!(bg_gvs.content_binding.as_deref(), Some("VISITOR_123"));

    let mut req_player = PoTokenRequest::new(
        PoTokenContext::Player,
        json!({"client": {"clientName": "ANDROID_VR"}}),
    );
    req_player.video_id = Some("jNQXAC9IVRw".into());
    req_player.visitor_data = Some("VISITOR_123".into());

    let got_player = mgr.resolve(&req_player).unwrap();
    assert_eq!(got_player.po_token, "TOK_ANY_PLAYER");

    let bg_player = build_bgutil_get_pot_request(&req_player);
    assert_eq!(bg_player.content_binding.as_deref(), Some("jNQXAC9IVRw"));
}

#[test]
fn vendored_ejs_scripts_match_pinned_sha3_512_and_sts_extractors() {
    let lib_hash = VENDORED_EJS_HASHES
        .iter()
        .find(|(n, _)| *n == "yt.solver.lib.min.js")
        .unwrap()
        .1;
    let core_hash = VENDORED_EJS_HASHES
        .iter()
        .find(|(n, _)| *n == "yt.solver.core.min.js")
        .unwrap()
        .1;

    assert!(verify_sha3_512(VENDORED_EJS_LIB_MIN_JS.as_bytes(), lib_hash).is_ok());
    assert!(verify_sha3_512(VENDORED_EJS_CORE_MIN_JS.as_bytes(), core_hash).is_ok());

    let html = r#"<script>ytcfg.set({"STS":20415});</script>"#;
    assert_eq!(extract_sts_from_html(html), Some(20415));

    let js = r#"var cfg={signatureTimestamp:20399,foo:1};"#;
    assert_eq!(extract_sts_from_player_js(js), Some(20399));
}

#[test]
fn quickjs_ng_ejs_preprocessed_roundtrip_and_interrupt_timeout() {
    let rt = EmbeddedJsRuntime::new();
    let lib_js = "var lib = { salt: 'qjs' };";
    let core_js = r#"
        function jsc(input) {
            if (input.type === 'player') {
                return {
                    type: 'result',
                    preprocessed_player: 'PRE_' + input.player,
                    responses: input.requests.map(function(req) {
                        var data = {};
                        req.challenges.forEach(function(ch) {
                            data[ch] = ch + ':' + globalThis.salt + ':raw';
                        });
                        return { type: 'result', data: data };
                    })
                };
            }
            return {
                type: 'result',
                responses: input.requests.map(function(req) {
                    var data = {};
                    req.challenges.forEach(function(ch) {
                        data[ch] = ch + ':' + input.preprocessed_player;
                    });
                    return { type: 'result', data: data };
                })
            };
        }
    "#;
    let req = JsChallengeRequest {
        challenge_type: JsChallengeType::N,
        input: JsChallengeInput {
            player_url: "https://www.youtube.com/s/player/abc/base.js".into(),
            challenges: vec!["c1".into()],
        },
        video_id: None,
    };

    let cold = rt
        .solve_ejs_with_source(
            lib_js,
            core_js,
            PlayerSource::Raw("BASEJS"),
            std::slice::from_ref(&req),
        )
        .unwrap();
    let pp = cold.preprocessed_player.expect("preprocessed_player");
    assert_eq!(pp, "PRE_BASEJS");
    assert_eq!(
        cold.responses[0]
            .response
            .as_ref()
            .unwrap()
            .output
            .results
            .get("c1")
            .map(String::as_str),
        Some("c1:qjs:raw")
    );

    let warm = rt
        .solve_ejs_with_source(lib_js, core_js, PlayerSource::Preprocessed(&pp), &[req])
        .unwrap();
    assert_eq!(
        warm.responses[0]
            .response
            .as_ref()
            .unwrap()
            .output
            .results
            .get("c1")
            .map(String::as_str),
        Some("c1:PRE_BASEJS")
    );

    let mut short_rt = EmbeddedJsRuntime::new();
    short_rt.timeout = std::time::Duration::from_millis(120);
    let started = std::time::Instant::now();
    let err = short_rt
        .eval_expression("while (true) {}")
        .expect_err("infinite loop must interrupt");
    assert!(started.elapsed() < std::time::Duration::from_secs(2));
    assert!(!err.to_string().is_empty());
}

#[test]
fn auto_deno_fallback_defaults_when_no_js_runtimes_specified() {
    let default_dir = JsChallengeDirector::default();
    assert!(default_dir.auto_deno_fallback);
    assert!(default_dir.external.is_empty());

    let empty_specs = JsChallengeDirector::from_runtime_specs(&[]);
    assert!(empty_specs.auto_deno_fallback);
    assert!(empty_specs.external.is_empty());

    let explicit = JsChallengeDirector::from_runtime_specs(&["node".to_string()]);
    assert!(!explicit.auto_deno_fallback);
    assert_eq!(explicit.external.len(), 1);
}
