use indexmap::IndexMap;
use ytdlp_ext_bases::{
    AmpIe, AnvatoIe, BrightcoveLegacyIe, BrightcoveNewIe, JwPlatformIe, KalturaIe, MtvIe,
    StreaksBaseIe, ThePlatformFeedIe, ThePlatformIe, TurnerBaseIe, ZypeIe, all_extractors,
    anvato::{extract_anvato_from_webpage, resolve_anvato_access_key},
    brightcove::{brightcove_playback_api_url, decode_legacy_player_key, extract_brightcove_urls},
    jwplatform::extract_jwplayer_embed_urls,
    kaltura::extract_kaltura_embed_urls,
    theplatform::parse_theplatform_smil,
    turner::{parse_cvp_xml, parse_ngtv_json},
    zype::extract_zype_embed_urls,
};
use ytdlp_extractors::{ExtractionContext, ExtractorError, InfoExtractor};

#[test]
fn all_extractors_registry() {
    let ies = all_extractors();
    assert_eq!(ies.len(), 12);
    let keys: Vec<&str> = ies.iter().map(|ie| ie.ie_key()).collect();
    assert!(keys.contains(&"brightcove:new"));
    assert!(keys.contains(&"brightcove:legacy"));
    assert!(keys.contains(&"ThePlatform"));
    assert!(keys.contains(&"ThePlatformFeed"));
    assert!(keys.contains(&"Kaltura"));
    assert!(keys.contains(&"JWPlatform"));
    assert!(keys.contains(&"mtv"));
    assert!(keys.contains(&"TurnerBase"));
    assert!(keys.contains(&"Streaks"));
    assert!(keys.contains(&"AMP"));
    assert!(keys.contains(&"Anvato"));
    assert!(keys.contains(&"Zype"));
}

// ---------------------------------------------------------------------------
// 1. Brightcove
// ---------------------------------------------------------------------------

#[test]
fn brightcove_new_url_matching() {
    let ie = BrightcoveNewIe::new();
    let valid_video = "https://players.brightcove.net/929656772001/e41d32dc-ec74-459e-a845-6c69f7b724ea_default/index.html?videoId=4463358922001";
    let valid_ref =
        "http://players.brightcove.net/12345/default_default/index.html?playlistId=ref:my-list";
    assert!(ie.suitable(valid_video));
    assert!(ie.suitable(valid_ref));
    assert!(!ie.suitable("https://players.brightcove.net/929656772001/default_default/index.html"));
    assert!(!ie.suitable("https://example.com/video.mp4"));

    let (acc, player, embed, ctype, vid) = BrightcoveNewIe::match_url(valid_video).unwrap();
    assert_eq!(acc, "929656772001");
    assert_eq!(player, "e41d32dc-ec74-459e-a845-6c69f7b724ea");
    assert_eq!(embed, "default");
    assert_eq!(ctype, "video");
    assert_eq!(vid, "4463358922001");
    assert_eq!(
        brightcove_playback_api_url(&acc, &ctype, &vid, false),
        "https://edge.api.brightcove.com/playback/v1/accounts/929656772001/videos/4463358922001"
    );
}

#[test]
fn brightcove_new_fixture_extraction() {
    let ie = BrightcoveNewIe::new();
    let url = "https://players.brightcove.net/929656772001/e41d32dc-ec74-459e-a845-6c69f7b724ea_default/index.html?videoId=4463358922001";
    let json = r#"{
        "id": "4463358922001",
        "account_id": "929656772001",
        "name": "Meet the man behind <b>Popcorn Time</b>",
        "description": "<p>Short documentary</p>",
        "duration": 165768,
        "published_at": "2015-09-04T19:46:43.000Z",
        "tags": ["tech", "film"],
        "poster": "https://cf-images.us-east-1.prod.boltdns.net/v1/jit/929656772001/1280x720/image.jpg",
        "sources": [
            {
                "src": "https://manifest.prod.boltdns.net/manifest/v1/hls/v4/clear/929656772001/master.m3u8",
                "type": "application/x-mpegURL",
                "container": "M2TS"
            },
            {
                "src": "https://f1.media.brightcove.com/1/929656772001/video.mp4",
                "type": "video/mp4",
                "container": "MP4",
                "avg_bitrate": 1500000,
                "width": 1280,
                "height": 720,
                "size": 31000000
            }
        ],
        "text_tracks": [
            {
                "kind": "captions",
                "srclang": "en",
                "src": "https://subs.brightcove.com/en.vtt"
            }
        ]
    }"#;
    let info = ie
        .extract(url, &ExtractionContext::with_player_response(json))
        .unwrap();
    assert_eq!(info.id, "4463358922001");
    assert_eq!(info.title, "Meet the man behind Popcorn Time");
    assert_eq!(info.description.as_deref(), Some("Short documentary"));
    assert_eq!(info.uploader_id.as_deref(), Some("929656772001"));
    assert!((info.duration.unwrap() - 165.768).abs() < 0.001);
    assert_eq!(info.upload_date.as_deref(), Some("20150904"));
    assert_eq!(info.is_live, Some(false));
    assert_eq!(info.formats.len(), 2);
    assert_eq!(info.formats[0].protocol.as_deref(), Some("m3u8_native"));
    assert_eq!(info.formats[1].height, Some(720));
    assert_eq!(info.subtitles["en"].len(), 1);
    assert_eq!(info.thumbnails.len(), 9);
    assert_eq!(info.tags, vec!["tech", "film"]);
}

#[test]
fn brightcove_legacy_matching_and_key_decode() {
    let ie = BrightcoveLegacyIe::new();
    // 8-byte big-endian publisher id = 1234567890 -> base64url "AAAAAEmWAtI"
    let legacy_url = "https://link.brightcove.com/services/player/bcpid111?bctid=999888&playerKey=AQ~~,AAAAAEmWAtI~,abc";
    assert!(ie.suitable(legacy_url));
    assert!(ie.suitable("brightcove:videoId=123&publisherId=456"));
    assert!(!ie.suitable("https://players.brightcove.net/1/2_3/index.html?videoId=4"));

    assert_eq!(
        decode_legacy_player_key("AQ~~,AAAAAEmWAtI~,abc"),
        Some(1234567890)
    );
    let info = ie
        .extract(legacy_url, &ExtractionContext::default())
        .unwrap();
    assert_eq!(info.id, "999888");
    assert_eq!(
        info.url.as_deref(),
        Some("https://players.brightcove.net/1234567890/default_default/index.html?videoId=999888")
    );

    let html = r#"<iframe src="https://players.brightcove.net/100/abc_default/index.html?videoId=200"></iframe>"#;
    assert_eq!(
        extract_brightcove_urls(html),
        vec!["https://players.brightcove.net/100/abc_default/index.html?videoId=200"]
    );
}

// ---------------------------------------------------------------------------
// 2. ThePlatform
// ---------------------------------------------------------------------------

#[test]
fn theplatform_url_matching_and_smil_extraction() {
    let ie = ThePlatformIe::new();
    let smil_url = "http://link.theplatform.com/s/dJ5BDC/e9I_cZgTgIPd/meta.smil?format=smil";
    let player_url =
        "https://player.theplatform.com/p/D6x-PC/pulse_preview/embed/select/media/yMBg9E8KFxZD";
    assert!(ie.suitable(smil_url));
    assert!(ie.suitable(player_url));
    assert!(ie.suitable("theplatform:abc123"));
    assert!(!ie.suitable("https://feed.theplatform.com/f/7wvmTC/msnbc?byGuid=123"));

    let smil_xml = r#"<?xml version="1.0" encoding="UTF-8"?>
    <smil xmlns="http://www.w3.org/2005/SMIL21/Language">
      <body>
        <seq>
          <par>
            <video src="https://cdn.example.com/video_720p.mp4" system-bitrate="2500000" width="1280" height="720"/>
            <video src="https://cdn.example.com/master.m3u8" system-bitrate="4000000"/>
            <textstream src="https://cdn.example.com/captions.vtt" lang="en" type="text/vtt"/>
          </par>
        </seq>
      </body>
    </smil>"#;
    let info = ie
        .extract(smil_url, &ExtractionContext::with_webpage(smil_xml))
        .unwrap();
    assert_eq!(info.id, "e9I_cZgTgIPd");
    assert_eq!(info.formats.len(), 2);
    assert_eq!(info.formats[0].width, Some(1280));
    assert_eq!(info.formats[1].protocol.as_deref(), Some("m3u8_native"));
    assert_eq!(info.subtitles["en"][0].ext, "vtt");

    let geo_smil = r#"<smil xmlns="http://www.w3.org/2005/SMIL21/Language">
      <body><ref src="http://link.theplatform.com/s/errorFiles/Geo.mp4" abstract="Not available in your region">
        <param name="exception" value="GeoLocationBlocked"/>
      </ref></body></smil>"#;
    let err = parse_theplatform_smil(geo_smil).unwrap_err();
    assert!(matches!(
        err,
        ExtractorError::Extractor { expected: true, .. }
    ));
}

#[test]
fn theplatform_feed_url_and_extraction() {
    let ie = ThePlatformFeedIe::new();
    let url = "http://feed.theplatform.com/f/7wvmTC/msnbc_video-p-test?form=json&byGuid=n_hardball_5biden_140207";
    assert!(ie.suitable(url));
    assert!(!ie.suitable("http://link.theplatform.com/s/dJ5BDC/e9I_cZgTgIPd"));

    let feed_json = r#"{
        "entries": [{
            "guid": "n_hardball_5biden_140207",
            "title": "The Biden factor: will Joe run in 2016?",
            "description": "Could Vice President Joe Biden be preparing a 2016 campaign?",
            "pl1$billingCode": "NBCU-NEWS",
            "media$availableDate": 1391824260000,
            "media$categories": [{"media$name": "MSNBC/Issues/Democrats"}],
            "media$thumbnails": [{"plfile$url": "https://img.example.com/thumb.jpg", "plfile$width": 640, "plfile$height": 360}],
            "media$content": [{
                "plfile$url": "https://link.theplatform.com/s/7wvmTC/media/12345",
                "plfile$format": "MPEG4",
                "plfile$duration": 467.0,
                "plfile$bitrate": 1500000,
                "plfile$width": 1280,
                "plfile$height": 720
            }]
        }]
    }"#;
    let info = ie
        .extract(url, &ExtractionContext::with_player_response(feed_json))
        .unwrap();
    assert_eq!(info.id, "n_hardball_5biden_140207");
    assert_eq!(info.title, "The Biden factor: will Joe run in 2016?");
    assert_eq!(info.uploader.as_deref(), Some("NBCU-NEWS"));
    assert_eq!(info.duration, Some(467.0));
    assert_eq!(info.timestamp, Some(1391824260));
    assert_eq!(info.upload_date.as_deref(), Some("20140208"));
    assert_eq!(info.categories, vec!["MSNBC/Issues/Democrats"]);
    assert_eq!(info.formats[0].ext, "mp4");
}

// ---------------------------------------------------------------------------
// 3. Kaltura
// ---------------------------------------------------------------------------

#[test]
fn kaltura_url_matching_and_extraction() {
    let ie = KalturaIe::new();
    let short_url = "kaltura:269692:1_1jc2y3e4";
    let html5_url = "https://cdnapisec.kaltura.com/html5/html5lib/v2.30.2/mwEmbedFrame.php/p/1337/uiconf_id/20540612/entry_id/1_sf5ovm7u?wid=_243342";
    assert!(ie.suitable(short_url));
    assert!(ie.suitable(html5_url));
    assert!(!ie.suitable("https://www.youtube.com/watch?v=123"));

    let multirequest_json = r#"[
        "ks-token",
        {
            "id": "1_1jc2y3e4",
            "name": "Straight from the Heart",
            "description": "<p>The Allman Brothers Band</p>",
            "userId": "mlundberg@wolfgangsvault.com",
            "thumbnailUrl": "https://cdnapi.kaltura.com/p/269692/thumbnail/entry_id/1_1jc2y3e4",
            "dataUrl": "https://cdnapi.kaltura.com/p/269692/sp/26969200/playManifest/entryId/1_1jc2y3e4/format/url/protocol/https",
            "duration": 240,
            "createdAt": 1387411200,
            "plays": 4200
        },
        {
            "flavorAssets": [
                {
                    "id": "1_abc",
                    "status": 2,
                    "fileExt": "mp4",
                    "bitrate": 1200,
                    "frameRate": 30,
                    "size": 36000,
                    "containerFormat": "isom",
                    "videoCodecId": "avc1",
                    "width": 1280,
                    "height": 720
                }
            ]
        },
        {
            "objects": [
                {
                    "id": "cap_1",
                    "status": 2,
                    "languageCode": "en",
                    "format": 2
                }
            ]
        }
    ]"#;
    let info = ie
        .extract(
            short_url,
            &ExtractionContext::with_player_response(multirequest_json),
        )
        .unwrap();
    assert_eq!(info.id, "1_1jc2y3e4");
    assert_eq!(info.title, "Straight from the Heart");
    assert_eq!(
        info.uploader_id.as_deref(),
        Some("mlundberg@wolfgangsvault.com")
    );
    assert_eq!(info.view_count, Some(4200));
    assert_eq!(info.formats.len(), 2); // mp4 flavor + playManifest hls
    assert_eq!(info.formats[0].format_id, "mp4-1200");
    assert_eq!(info.formats[1].protocol.as_deref(), Some("m3u8_native"));
    assert_eq!(info.subtitles["en"][0].ext, "ttml");

    let embed_html = r#"<iframe src="https://cdnapisec.kaltura.com/index.php/extwidget/preview/partner_id/1770401/uiconf_id/37307382/entry_id/0_58u8kme7/embed/iframe"></iframe>"#;
    assert_eq!(extract_kaltura_embed_urls(embed_html).len(), 1);
}

// ---------------------------------------------------------------------------
// 4. JWPlatform
// ---------------------------------------------------------------------------

#[test]
fn jwplatform_url_matching_and_extraction() {
    let ie = JwPlatformIe::new();
    let url = "http://content.jwplatform.com/players/nPripu9l-ALJ3XQCI.js";
    assert!(ie.suitable(url));
    assert!(ie.suitable("https://cdn.jwplayer.com/v2/media/nPripu9l"));
    assert!(ie.suitable("jwplatform:nPripu9l"));
    assert!(!ie.suitable("https://cdn.jwplayer.com/players/short.js"));

    let json = r#"{
        "title": "Big Buck Bunny Trailer",
        "playlist": [{
            "mediaid": "nPripu9l",
            "title": "Big Buck Bunny Trailer",
            "description": "Big Buck Bunny is a short animated film.",
            "pubdate": 1227796140,
            "duration": 32.0,
            "image": "https://cdn.jwplayer.com/v2/media/nPripu9l/poster.jpg",
            "sources": [
                {"file": "https://cdn.jwplayer.com/manifests/nPripu9l.m3u8", "type": "application/vnd.apple.mpegurl"},
                {"file": "https://cdn.jwplayer.com/videos/nPripu9l-720.mp4", "type": "video/mp4", "label": "720p", "width": 1280, "height": 720}
            ],
            "tracks": [
                {"file": "https://cdn.jwplayer.com/tracks/en.vtt", "kind": "captions", "label": "English"}
            ]
        }]
    }"#;
    let info = ie
        .extract(url, &ExtractionContext::with_player_response(json))
        .unwrap();
    assert_eq!(info.id, "nPripu9l");
    assert_eq!(info.title, "Big Buck Bunny Trailer");
    assert_eq!(info.upload_date.as_deref(), Some("20081127"));
    assert_eq!(info.duration, Some(32.0));
    assert_eq!(info.formats.len(), 2);
    assert_eq!(info.subtitles["English"][0].ext, "vtt");

    let embed_html = r#"<div data-video-jw-id="QD3gsexj"></div>"#;
    assert_eq!(
        extract_jwplayer_embed_urls(embed_html),
        vec!["jwplatform:QD3gsexj"]
    );
}

// ---------------------------------------------------------------------------
// 5. MTVServices / MTV
// ---------------------------------------------------------------------------

#[test]
fn mtv_url_matching_and_extraction() {
    let ie = MtvIe::new();
    let url = "https://www.mtv.com/episodes/uzvigh";
    assert!(ie.suitable(url));
    assert!(ie.suitable("https://www.mtv.com/video-clips/syolsj"));
    assert!(!ie.suitable("https://www.mtv.com/shows/ridiculousness"));

    let page_json = r#"{
        "children": [{
            "type": "MainContainer",
            "children": [{
                "type": "FlexWrapper",
                "children": [{
                    "type": "Player",
                    "props": {
                        "videoDetail": {
                            "mgid": "mgid:arc:episode:mtv.com:364e8b9e-e415-11ef-b405-16fff45bc035",
                            "title": "CT Tamburello and Johnny Bananas",
                            "fullDescription": "Episode description",
                            "channel": {"name": "MTV"},
                            "parentEntity": {"title": "Ridiculousness"},
                            "seasonNumber": 47,
                            "episodeAiringOrder": 19,
                            "duration": {"milliseconds": 1260000},
                            "originalPublishDate": "2025-07-24T01:00:00Z",
                            "images": [{"url": "https://images.paramount.tech/uri/mgid:arc:imageassetref:1"}]
                        }
                    }
                }]
            }]
        }]
    }"#;
    let stream_json = r#"{
        "stitchedstream": {
            "manifesttype": "hls",
            "source": "https://vod.mtvnservices.com/master.m3u8"
        }
    }"#;
    let mut ctx = ExtractionContext::with_player_response(page_json);
    ctx.webpage = Some(stream_json.to_owned());
    let info = ie.extract(url, &ctx).unwrap();
    assert_eq!(info.id, "364e8b9e-e415-11ef-b405-16fff45bc035");
    assert_eq!(info.title, "CT Tamburello and Johnny Bananas");
    assert_eq!(info.channel.as_deref(), Some("MTV"));
    assert_eq!(info.duration, Some(1260.0));
    assert_eq!(info.upload_date.as_deref(), Some("20250724"));
    assert_eq!(info.formats[0].protocol.as_deref(), Some("m3u8_native"));
    assert_eq!(
        info.extra.get("series").and_then(|v| v.as_str()),
        Some("Ridiculousness")
    );
}

// ---------------------------------------------------------------------------
// 6. TurnerBase
// ---------------------------------------------------------------------------

#[test]
fn turner_cvp_xml_and_ngtv_json_extraction() {
    let ie = TurnerBaseIe::new();
    let url = "turner:cnn_123456";
    assert!(ie.suitable(url));
    assert!(ie.suitable("https://www.cnn.com/videos/politics/2025/01/01/sample-clip"));
    assert!(!ie.suitable("https://example.com/video"));

    let cvp_xml = r#"<video id="cnn_123456">
        <headline>Breaking News Clip</headline>
        <description>  Live report from the scene  </description>
        <length>02:35</length>
        <dateCreated uts="1704067200"/>
        <metas version="20240101"/>
        <showTitle>Newsroom</showTitle>
        <seasonNumber>5</seasonNumber>
        <episodeNumber>12</episodeNumber>
        <isLive>false</isLive>
        <poster>https://cdn.cnn.com/poster.jpg</poster>
        <files>
            <file bitrate="1920x1080_3000">https://pmd.cdn.turner.com/1920x1080_3000.mp4</file>
            <file bitrate="ios_audio">https://pmd.cdn.turner.com/audio.mp4</file>
            <file bitrate="hls">https://hls.cdn.turner.com/master.m3u8</file>
        </files>
        <closedCaptions>
            <source format="webvtt">
                <track url="https://cdn.cnn.com/captions.vtt" lang="en"/>
            </source>
        </closedCaptions>
    </video>"#;

    let info = ie
        .extract(url, &ExtractionContext::with_webpage(cvp_xml))
        .unwrap();
    assert_eq!(info.id, "cnn_123456");
    assert_eq!(info.title, "Breaking News Clip");
    assert_eq!(info.duration, Some(155.0));
    assert_eq!(info.timestamp, Some(1704067200));
    assert_eq!(info.upload_date.as_deref(), Some("20240101"));
    assert_eq!(info.formats.len(), 3);
    assert_eq!(info.formats[0].width, Some(1920));
    assert_eq!(info.formats[1].vcodec.as_deref(), Some("none"));
    assert_eq!(info.formats[1].ext, "m4a");
    assert_eq!(info.subtitles["en"][0].ext, "vtt");

    let ngtv_json: serde_json::Value = serde_json::from_str(
        r#"{
        "media": {"tv": {
            "unprotected": {
                "secureUrl": "https://ngtv.turner.com/master.m3u8",
                "totalRuntime": 1800.5,
                "contentSegments": [{"start": 0.0, "duration": 600.0}, {"start": 600.0, "duration": 1200.5}]
            }
        }}
    }"#,
    )
    .unwrap();
    let ngtv_info = parse_ngtv_json(&ngtv_json, "ngtv_1").unwrap();
    assert_eq!(ngtv_info.formats.len(), 1);
    assert_eq!(ngtv_info.chapters.len(), 2);
    assert_eq!(ngtv_info.duration, Some(1800.5));
    let _ = parse_cvp_xml(cvp_xml, &IndexMap::new()).unwrap();
}

// ---------------------------------------------------------------------------
// 7. StreaksBase
// ---------------------------------------------------------------------------

#[test]
fn streaks_url_matching_and_extraction() {
    let ie = StreaksBaseIe::new();
    let player_url = "https://players.streaks.jp/tipness/08155cd19dc14c12bebefb69b92eafcc/index.html?m=ba2c253508914d9ea061a5f26bc58b20";
    let api_url = "https://playback.api.streaks.jp/v1/projects/ktv-news/medias/714171c4c53c409bb41e1572997ebfcf";
    assert!(ie.suitable(player_url));
    assert!(ie.suitable(api_url));
    assert!(!ie.suitable("https://players.streaks.jp/tipness/index.html"));

    let json = r#"{
        "id": "dccdc079e3fd41f88b0c8435e2d453ab",
        "name": "わたしの珈琲時間_250317",
        "type": "file",
        "duration": 122.99,
        "created_at": "2025-03-10T05:50:39Z",
        "updated_at": "2025-03-10T05:58:22Z",
        "thumbnail": {"src": "https://img.streaks.jp/thumb.jpg"},
        "sources": [{"src": "https://cdn.streaks.jp/master.m3u8", "type": "application/x-mpegURL"}],
        "tracks": [{"kind": "captions", "srclang": "ja", "src": "https://cdn.streaks.jp/ja.vtt"}]
    }"#;
    let info = ie
        .extract(player_url, &ExtractionContext::with_player_response(json))
        .unwrap();
    assert_eq!(info.id, "dccdc079e3fd41f88b0c8435e2d453ab");
    assert_eq!(info.live_status.as_deref(), Some("not_live"));
    assert_eq!(info.uploader_id.as_deref(), Some("tipness"));
    assert_eq!(info.upload_date.as_deref(), Some("20250310"));
    assert_eq!(info.formats[0].protocol.as_deref(), Some("m3u8_native"));
    assert_eq!(info.subtitles["ja"].len(), 1);
}

// ---------------------------------------------------------------------------
// 8. AMP
// ---------------------------------------------------------------------------

#[test]
fn amp_url_matching_and_jsonp_extraction() {
    let ie = AmpIe::new();
    let url = "https://example.com/amp/feed.json?id=123";
    assert!(ie.suitable(url));
    assert!(ie.suitable("amp:12345"));
    assert!(!ie.suitable("https://example.com/article.html"));

    let jsonp = r#"ampCallback({
        "channel": {
            "item": {
                "guid": "amp-vid-42",
                "dc-date": "2024-06-15T12:00:00Z",
                "media-group": {
                    "media-title": "AMP Feed Video",
                    "media-description": "Akamai Adaptive Media Player test",
                    "media-thumbnail": {"@attributes": {"url": "//cdn.example.com/thumb.jpg", "width": "1280", "height": "720"}},
                    "media-subTitle": {"@attributes": {"href": "https://cdn.example.com/subs.vtt", "lang": "en", "type": "text/vtt"}},
                    "media-content": [
                        {"@attributes": {"url": "https://cdn.example.com/master.m3u8", "type": "application/x-mpegURL", "duration": "95"}},
                        {"@attributes": {"url": "https://cdn.example.com/720.mp4", "type": "video/mp4", "bitrate": "1800", "fileSize": "12345678"}}
                    ]
                }
            }
        }
    });"#;
    let info = ie
        .extract(url, &ExtractionContext::with_webpage(jsonp))
        .unwrap();
    assert_eq!(info.id, "amp-vid-42");
    assert_eq!(info.title, "AMP Feed Video");
    assert_eq!(info.duration, Some(95.0));
    assert_eq!(info.upload_date.as_deref(), Some("20240615"));
    assert_eq!(info.thumbnails[0].url, "http://cdn.example.com/thumb.jpg");
    assert_eq!(info.formats.len(), 2);
    assert_eq!(info.subtitles["en"][0].ext, "vtt");
}

// ---------------------------------------------------------------------------
// 9. Anvato
// ---------------------------------------------------------------------------

#[test]
fn anvato_url_matching_and_extraction() {
    let ie = AnvatoIe::new();
    let url = "anvato:lin:8032455";
    assert!(ie.suitable(url));
    assert!(ie.suitable("anvato:X8POa4zpGZMmeiq0wqiO8IP5rMqQM9VN:8032455"));
    assert!(!ie.suitable("anvato:lin:not_digits"));

    assert_eq!(
        resolve_anvato_access_key("lin"),
        "anvato_mcp_lin_web_prod_4c36fbfd4d8d8ecae6488656e21ac6d1ac972749"
    );

    let json = r#"{
        "def_title": "99-year-old woman learns to fly plane in Torrance",
        "def_description": "Bucket list dream",
        "def_tags": "video,news,5live",
        "categories": ["News"],
        "mcp_id": "LIN",
        "ts_published": 1664408881,
        "duration": 155,
        "src_image_url": "https://cdn.anvato.net/thumb.jpg",
        "published_urls": [
            {"embed_url": "https://cdn.anvato.net/master.m3u8", "format": "m3u8-variant"},
            {"embed_url": "https://cdn.anvato.net/720p.mp4", "format": "mp4", "kbps": 2000, "width": 1280, "height": 720, "cdn_name": "Akamai"}
        ],
        "captions": [
            {"url": "https://cdn.anvato.net/cc.tt", "language": "en", "format": "SMPTE-TT"}
        ]
    }"#;
    let info = ie
        .extract(url, &ExtractionContext::with_player_response(json))
        .unwrap();
    assert_eq!(info.id, "8032455");
    assert_eq!(info.uploader.as_deref(), Some("LIN"));
    assert_eq!(info.duration, Some(155.0));
    assert_eq!(info.upload_date.as_deref(), Some("20220928"));
    assert_eq!(info.tags, vec!["video", "news", "5live"]);
    assert_eq!(info.categories, vec!["News"]);
    assert_eq!(info.formats.len(), 2);
    assert_eq!(info.subtitles["en"][0].ext, "tt");

    let html = r#"<script data-anvp="{&quot;video&quot;:&quot;8032455&quot;,&quot;mcp&quot;:&quot;lin&quot;}"></script>"#;
    let extracted = extract_anvato_from_webpage(html);
    assert_eq!(
        extracted,
        vec!["anvato:anvato_mcp_lin_web_prod_4c36fbfd4d8d8ecae6488656e21ac6d1ac972749:8032455"]
    );
}

// ---------------------------------------------------------------------------
// 10. Zype
// ---------------------------------------------------------------------------

#[test]
fn zype_url_matching_and_extraction() {
    let ie = ZypeIe::new();
    let url = "https://player.zype.com/embed/5b400b834b32992a310622b9.js?api_key=jZ9GUhRmxcPvX7M3SlfejB6Hle9jyHTdk2jVxG7wOHPLODgncEKVdPYBhuz9iWXQ&autoplay=false";
    assert!(ie.suitable(url));
    assert!(!ie.suitable("https://player.zype.com/embed/5b400b834b32992a310622b9.js"));

    let json = r#"{
        "response": {
            "body": {
                "outputs": [
                    {"name": "m3u8", "url": "https://cdn.zype.com/master.m3u8"},
                    {"name": "mp4-720", "url": "https://cdn.zype.com/720.mp4", "bitrate": 2200, "width": 1280, "height": 720}
                ],
                "subtitles": [
                    {"file": "https://cdn.zype.com/en.vtt", "label": "English"}
                ]
            },
            "video": {
                "title": "Smoky Barbecue Favorites",
                "friendly_title": "smoky-barbecue-favorites",
                "description": "Learn to smoke ribs.",
                "published_at": "2017-09-09T00:00:00Z",
                "duration": 420,
                "request_count": 9001,
                "season": 2,
                "episode": 4,
                "thumbnails": [{"url": "https://cdn.zype.com/thumb.jpg", "width": 1280, "height": 720}]
            }
        }
    }"#;
    let info = ie
        .extract(url, &ExtractionContext::with_player_response(json))
        .unwrap();
    assert_eq!(info.id, "5b400b834b32992a310622b9");
    assert_eq!(info.title, "Smoky Barbecue Favorites");
    assert_eq!(info.upload_date.as_deref(), Some("20170909"));
    assert_eq!(info.duration, Some(420.0));
    assert_eq!(info.view_count, Some(9001));
    assert_eq!(info.formats.len(), 2);
    assert_eq!(info.subtitles["English"][0].ext, "vtt");

    let html = r#"<script src="https://player.zype.com/embed/5b400b834b32992a310622b9.js?api_key=abc"></script>"#;
    assert_eq!(extract_zype_embed_urls(html).len(), 1);
}
