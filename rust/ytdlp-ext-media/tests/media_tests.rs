//! Integration tests for `ytdlp-ext-media`.

use std::collections::HashSet;

use ytdlp_ext_media::{
    ArchiveOrgIE, BBCCoUkArticleIE, BBCCoUkIE, BBCCoUkIPlayerGroupIE, BBCIE, BiliBiliBangumiIE,
    BiliBiliIE, BiliLiveIE, BilibiliSpaceVideoIE, CNNIE, CNNIndonesiaIE, LBRYChannelIE, LBRYIE,
    LBRYPlaylistIE, YoutubeWebArchiveIE, all_extractors,
    archiveorg::{
        extract_archiveorg_id, extract_youtube_web_archive_id, parse_archiveorg_metadata,
        parse_youtube_web_archive,
    },
    bbc::{
        extract_bbc_article_id, extract_bbc_couk_id, extract_bbc_id, extract_bbc_iplayer_group_id,
        parse_bbc_mediaselector, parse_bbc_webpage,
    },
    bilibili::{
        extract_bangumi_id, extract_bilibili_id, extract_live_id, extract_space_video_id,
        parse_bilibili_initial_state, parse_bilibili_playinfo,
    },
    cnn::{extract_cnn_display_id, extract_cnn_indonesia_id, parse_cnn_video_api},
    lbry::{extract_lbry_channel_id, extract_lbry_id, extract_lbry_playlist_id},
};
use ytdlp_extractors::{ExtractionContext, ExtractorError, InfoExtractor};

#[test]
fn all_extractors_count_and_keys() {
    let extractors = all_extractors();
    assert_eq!(extractors.len(), 15);
    let keys: HashSet<&str> = extractors.iter().map(|e| e.ie_key()).collect();
    assert_eq!(keys.len(), 15);
    for expected in [
        "BiliBili",
        "BiliBiliBangumi",
        "BilibiliSpaceVideo",
        "BiliLive",
        "BBCCoUk",
        "BBC",
        "BBCCoUkArticle",
        "BBCCoUkIPlayerGroup",
        "CNN",
        "CNNIndonesia",
        "LBRY",
        "LBRYChannel",
        "LBRYPlaylist",
        "ArchiveOrg",
        "YoutubeWebArchive",
    ] {
        assert!(keys.contains(expected), "missing extractor key {expected}");
    }
}

#[test]
fn bilibili_url_matching() {
    assert!(BiliBiliIE.suitable("https://www.bilibili.com/video/BV1xx411c7mD"));
    assert!(BiliBiliIE.suitable("https://www.bilibili.com/video/av170001?p=2"));
    assert!(BiliBiliIE.suitable("https://www.bilibili.com/festival/2021bnj?bvid=BV17K4y1T7RL"));
    assert!(!BiliBiliIE.suitable("https://www.bilibili.com/bangumi/play/ep12345"));
    assert_eq!(
        extract_bilibili_id("https://www.bilibili.com/video/BV1xx411c7mD"),
        Some(("BV".to_owned(), "1xx411c7mD".to_owned()))
    );

    assert!(BiliBiliBangumiIE.suitable("https://www.bilibili.com/bangumi/play/ep332211"));
    assert!(!BiliBiliBangumiIE.suitable("https://www.bilibili.com/bangumi/play/ss332211"));
    assert_eq!(
        extract_bangumi_id("https://www.bilibili.com/bangumi/play/ep332211"),
        Some("332211".to_owned())
    );

    assert!(BilibiliSpaceVideoIE.suitable("https://space.bilibili.com/3985676/video"));
    assert!(BilibiliSpaceVideoIE.suitable("https://space.bilibili.com/3985676"));
    assert!(!BilibiliSpaceVideoIE.suitable("https://space.bilibili.com/3985676/audio"));
    assert_eq!(
        extract_space_video_id("https://space.bilibili.com/3985676/upload/video"),
        Some("3985676".to_owned())
    );

    assert!(BiliLiveIE.suitable("https://live.bilibili.com/196"));
    assert!(BiliLiveIE.suitable("https://live.bilibili.com/blanc/196"));
    assert!(!BiliLiveIE.suitable("https://www.bilibili.com/video/BV1xx411c7mD"));
    assert_eq!(
        extract_live_id("https://live.bilibili.com/blanc/196"),
        Some("196".to_owned())
    );
}

#[test]
fn bilibili_fixture_parsing() {
    let html = r#"
    <html><head><script>
    window.__INITIAL_STATE__={"videoData":{"bvid":"BV1xx411c7mD","title":"Test Bili Video","desc":"Desc text","duration":125,"pubdate":1700000000,"pic":"https://i0.hdslb.com/cover.jpg","stat":{"view":1000,"like":50}},"upData":{"name":"Tester","mid":42},"tags":[{"tag_name":"rust"},{"tag_name":"media"}]};
    </script></head></html>
    "#;
    let info = BiliBiliIE
        .extract(
            "https://www.bilibili.com/video/BV1xx411c7mD",
            &ExtractionContext::with_webpage(html),
        )
        .expect("parse bilibili webpage");
    assert_eq!(info.id, "BV1xx411c7mD");
    assert_eq!(info.title, "Test Bili Video");
    assert_eq!(info.uploader.as_deref(), Some("Tester"));
    assert_eq!(info.uploader_id.as_deref(), Some("42"));
    assert_eq!(info.view_count, Some(1000));
    assert_eq!(info.like_count, Some(50));
    assert_eq!(info.tags, vec!["rust", "media"]);
    assert_eq!(info.thumbnails.len(), 1);

    let playinfo: serde_json::Value = serde_json::from_str(
        r#"{
        "support_formats": [{"quality": 80, "new_description": "1080P 高清"}],
        "dash": {
            "audio": [{"id": 30280, "baseUrl": "https://cdn.example/a-30280.m4s?x=1", "mimeType": "audio/mp4", "codecs": "mp4a.40.2", "bandwidth": 128000, "size": 1024}],
            "video": [{"id": 80, "baseUrl": "https://cdn.example/v-80.m4s?x=1", "mimeType": "video/mp4", "codecs": "avc1.640028", "width": 1920, "height": 1080, "frameRate": "30", "bandwidth": 2000000, "size": 20480}]
        }
    }"#,
    )
    .expect("valid playinfo");
    let formats = parse_bilibili_playinfo(&playinfo);
    assert_eq!(formats.len(), 2);
    assert_eq!(formats[0].vcodec.as_deref(), Some("none"));
    assert_eq!(formats[0].ext, "m4a");
    assert_eq!(formats[1].width, Some(1920));
    assert_eq!(formats[1].height, Some(1080));
    assert_eq!(formats[1].acodec.as_deref(), Some("none"));

    let err = parse_bilibili_initial_state(r#"{"error":{"trueCode":-404}}"#, None).unwrap_err();
    assert!(matches!(
        err,
        ExtractorError::Extractor { expected: true, .. }
    ));

    let bangumi_json = r#"{
        "code": 0,
        "result": {
            "video_info": {
                "timelength": 1420000,
                "durl": [{"url": "https://cdn.example/ep1.mp4", "size": 5000000}]
            }
        },
        "season": {
            "square_cover": "https://i0.hdslb.com/bangumi.jpg",
            "episodes": [{"id": 332211, "title": "1", "long_title": "Pilot", "pub_time": 1700000000}]
        }
    }"#;
    let bangumi = BiliBiliBangumiIE
        .extract(
            "https://www.bilibili.com/bangumi/play/ep332211",
            &ExtractionContext::with_player_response(bangumi_json),
        )
        .expect("parse bangumi");
    assert_eq!(bangumi.id, "332211");
    assert_eq!(bangumi.title, "1 Pilot");
    assert_eq!(bangumi.duration, Some(1420.0));
    assert_eq!(bangumi.formats.len(), 1);

    let space_json = r#"{"code":0,"data":{"list":{"vlist":[{"bvid":"BV1aa","title":"First","author":"Up"},{"bvid":"BV1bb","title":"Second","author":"Up"}]}}}"#;
    let space = BilibiliSpaceVideoIE
        .extract(
            "https://space.bilibili.com/3985676/video",
            &ExtractionContext::with_player_response(space_json),
        )
        .expect("parse space");
    assert_eq!(space.id, "3985676");
    assert_eq!(space.extra["entries"].as_array().map(Vec::len), Some(2));

    let live_json = r#"{
        "room_info": {"title": "Live Stream", "description": "Hello", "live_status": 1, "user_cover": "https://i0.hdslb.com/live.jpg"},
        "stream_info": {
            "live_time": 1700000000,
            "playurl_info": {"playurl": {"stream": [{"format": [{"format_name": "flv", "codec": [{"codec_name": "avc", "current_qn": 10000, "base_url": "/live.flv", "url_info": [{"host": "https://live.example", "extra": "?token=1"}]}]}]}]}}
        }
    }"#;
    let live = BiliLiveIE
        .extract(
            "https://live.bilibili.com/196",
            &ExtractionContext::with_player_response(live_json),
        )
        .expect("parse live");
    assert_eq!(live.is_live, Some(true));
    assert_eq!(live.formats.len(), 1);
    assert_eq!(live.formats[0].url, "https://live.example/live.flv?token=1");
}

#[test]
fn bbc_url_matching_and_parsing() {
    assert!(BBCCoUkIE.suitable("http://www.bbc.co.uk/programmes/b039g8p7"));
    assert!(BBCCoUkIE.suitable("https://www.bbc.co.uk/iplayer/episode/b00yng5w/The_Man_in_Black"));
    assert!(
        !BBCCoUkIE.suitable("http://www.bbc.co.uk/programmes/articles/3jNQLTMrPlYGTBn0WV6M2MS")
    );
    assert!(!BBCCoUkIE.suitable("https://www.bbc.co.uk/programmes/b039g8p7/episodes"));
    assert_eq!(
        extract_bbc_couk_id("http://www.bbc.co.uk/programmes/b039g8p7"),
        Some("b039g8p7".to_owned())
    );

    assert!(BBCIE.suitable("http://www.bbc.com/news/world-europe-32668511"));
    assert_eq!(
        extract_bbc_id("http://www.bbc.com/news/world-europe-32668511"),
        Some("world-europe-32668511".to_owned())
    );

    assert!(
        BBCCoUkArticleIE
            .suitable("http://www.bbc.co.uk/programmes/articles/3jNQLTMrPlYGTBn0WV6M2MS/slug")
    );
    assert_eq!(
        extract_bbc_article_id("http://www.bbc.co.uk/programmes/articles/3jNQLTMrPlYGTBn0WV6M2MS"),
        Some("3jNQLTMrPlYGTBn0WV6M2MS".to_owned())
    );

    assert!(BBCCoUkIPlayerGroupIE.suitable("http://www.bbc.co.uk/iplayer/group/p02tcc32"));
    assert_eq!(
        extract_bbc_iplayer_group_id("http://www.bbc.co.uk/iplayer/group/p02tcc32"),
        Some("p02tcc32".to_owned())
    );

    let ms_json = r#"{
        "media": [
            {"kind": "video", "bitrate": 1500, "width": 1280, "height": 720, "encoding": "h264", "media_file_size": 123456,
             "connection": [{"href": "https://vod.bbc.co.uk/stream.m3u8", "supplier": "akamai", "transferFormat": "hls", "protocol": "https"}]},
            {"kind": "captions", "connection": [{"href": "https://vod.bbc.co.uk/subs.xml"}]}
        ]
    }"#;
    let (fmts, subs) = parse_bbc_mediaselector(ms_json).expect("parse mediaselector");
    assert_eq!(fmts.len(), 1);
    assert_eq!(fmts[0].format_id, "akamai");
    assert_eq!(fmts[0].width, Some(1280));
    assert_eq!(subs.get("en").map(Vec::len), Some(1));

    let webpage = r#"
        <meta property="og:title" content="BBC Test Show" />
        <meta property="og:description" content="A great show" />
        <script>mediator.bind({"player":{"vpid":"b039d07m","duration":1800}}, document.getElementById('p'));</script>
    "#;
    let web_info = parse_bbc_webpage(webpage, "b039g8p7", None).expect("parse bbc webpage");
    assert_eq!(web_info.id, "b039d07m");
    assert_eq!(web_info.title, "BBC Test Show");
    assert_eq!(web_info.duration, Some(1800.0));

    let article_html = r#"
        <meta property="og:title" content="Ada Lovelace" />
        <meta property="og:description" content="Article desc" />
        <div typeof="Clip" resource="https://www.bbc.co.uk/programmes/p0000001"></div>
        <div typeof="Clip" resource="https://www.bbc.co.uk/programmes/p0000002"></div>
    "#;
    let art = BBCCoUkArticleIE
        .extract(
            "http://www.bbc.co.uk/programmes/articles/3jNQLTMrPlYGTBn0WV6M2MS",
            &ExtractionContext::with_webpage(article_html),
        )
        .expect("parse bbc article");
    assert_eq!(art.extra["entries"].as_array().map(Vec::len), Some(2));

    let group_json = r#"{"data":{"programme":{"title":{"default":"Bohemian Icons"},"synopses":{"medium":"Great icons"},"entities":{"results":[{"episode":{"id":"p02tcc01","subtitle":{"default":"Ep 1"}}}]}}}}"#;
    let grp = BBCCoUkIPlayerGroupIE
        .extract(
            "http://www.bbc.co.uk/iplayer/group/p02tcc32",
            &ExtractionContext::with_player_response(group_json),
        )
        .expect("parse bbc group");
    assert_eq!(grp.title, "Bohemian Icons");
    assert_eq!(grp.extra["entries"].as_array().map(Vec::len), Some(1));
}

#[test]
fn cnn_url_matching_and_parsing() {
    assert!(CNNIE.suitable("https://www.cnn.com/2024/05/31/sport/video/jadon-sancho"));
    assert!(CNNIE.suitable(
        "https://edition.cnn.com/2024/06/11/style/king-charles-portrait-vandalized/index.html"
    ));
    assert!(!CNNIE.suitable("https://www.cnn.com/audio/podcasts/test"));
    assert_eq!(
        extract_cnn_display_id(
            "https://edition.cnn.com/2024/06/11/style/king-charles-portrait-vandalized/index.html"
        ),
        Some("2024/06/11/style/king-charles-portrait-vandalized".to_owned())
    );

    assert!(CNNIndonesiaIE.suitable(
        "https://www.cnnindonesia.com/ekonomi/20220909212635-89-845885/alasan-harga-bbm"
    ));
    assert!(!CNNIndonesiaIE.suitable("https://www.cnn.com/2024/05/31/sport/video/test"));
    assert_eq!(
        extract_cnn_indonesia_id(
            "https://www.cnnindonesia.com/ekonomi/20220909212635-89-845885/alasan-harga-bbm"
        ),
        Some((
            "20220909".to_owned(),
            "845885".to_owned(),
            "alasan-harga-bbm".to_owned()
        ))
    );

    let cnn_html = r#"
        <div data-component-name="video-player" data-media-id="med0e97ad0" data-headline="Sancho Interview" data-description="Exclusive &amp; live" data-duration="373"></div>
    "#;
    let cnn_info = CNNIE
        .extract(
            "https://www.cnn.com/2024/05/31/sport/video/jadon-sancho",
            &ExtractionContext::with_webpage(cnn_html),
        )
        .expect("parse cnn webpage");
    assert_eq!(cnn_info.id, "med0e97ad0");
    assert_eq!(cnn_info.title, "Sancho Interview");
    assert_eq!(cnn_info.description.as_deref(), Some("Exclusive & live"));
    assert_eq!(cnn_info.duration, Some(373.0));

    let fave_json = r#"{
        "headline": "CNN API Title",
        "trt": 158,
        "dateCreated": {"uts": 1717148586000},
        "files": [{"fileUri": "https://cdn.cnn.com/video-1280x720_2500k.mp4"}],
        "closedCaptions": {"types": [{"track": {"url": "https://cdn.cnn.com/cc.vtt", "lang": "en", "label": "English"}}]}
    }"#;
    let (fmts, subs, api_info) = parse_cnn_video_api(fave_json, "med0e97ad0").expect("parse fave");
    assert_eq!(fmts.len(), 1);
    assert_eq!(fmts[0].width, Some(1280));
    assert_eq!(fmts[0].tbr, Some(2500.0));
    assert_eq!(subs.get("en").map(Vec::len), Some(1));
    assert_eq!(api_info.upload_date.as_deref(), Some("20240531"));

    let idn_html = r#"
        <meta name="keywords" content="bbm, subsidi" />
        <script type="application/ld+json">
        {"@type": "VideoObject", "name": "Harga BBM", "description": "Penjelasan", "embedUrl": "https://www.cnnindonesia.com/embed/845885", "thumbnailUrl": "https://akcdn.detik.net.id/thumb.jpg", "duration": "120"}
        </script>
    "#;
    let idn = CNNIndonesiaIE
        .extract(
            "https://www.cnnindonesia.com/ekonomi/20220909212635-89-845885/alasan-harga-bbm",
            &ExtractionContext::with_webpage(idn_html),
        )
        .expect("parse cnn indonesia");
    assert_eq!(idn.id, "845885");
    assert_eq!(idn.upload_date.as_deref(), Some("20220909"));
    assert_eq!(idn.tags, vec!["bbm", "subsidi"]);
}

#[test]
fn lbry_url_matching_and_parsing() {
    assert!(LBRYIE.suitable("https://lbry.tv/@Mantega:1/First-day-LBRY:1"));
    assert!(LBRYIE.suitable("lbry://@lbry#3f/odysee#7"));
    assert_eq!(
        extract_lbry_id("https://lbry.tv/@Mantega:1/First-day-LBRY:1"),
        Some("@Mantega:1/First-day-LBRY:1".to_owned())
    );

    assert!(LBRYChannelIE.suitable("https://lbry.tv/@LBRYFoundation:0"));
    assert!(LBRYChannelIE.suitable("lbry://@lbry#3f"));
    assert!(!LBRYChannelIE.suitable("https://lbry.tv/@Mantega:1/First-day-LBRY:1"));
    assert_eq!(
        extract_lbry_channel_id("https://lbry.tv/@LBRYFoundation:0"),
        Some("@LBRYFoundation:0".to_owned())
    );

    assert!(
        LBRYPlaylistIE
            .suitable("https://odysee.com/$/playlist/ffef782f27486f0ac138bde8777f72ebdd0548c2")
    );
    assert!(
        LBRYPlaylistIE
            .suitable("https://odysee.com/$/list/9c6658b3dd21e4f2a0602d523a13150e2b48b770")
    );
    assert_eq!(
        extract_lbry_playlist_id("https://odysee.com/$/playlist/ffef782f"),
        Some("ffef782f".to_owned())
    );

    let stream_json = r#"{
        "streaming_url": "https://cdn.lbryplayer.xyz/api/v3/streams/free/first/17f9/abc.mp4",
        "result": {
            "claim_id": "17f983b61f53091fb8ea58a9c56804e4ff8cff4d",
            "timestamp": 1595694354,
            "signing_channel": {"claim_id": "ch1", "name": "@Mantega", "value": {"title": "Mantega"}},
            "value": {
                "stream_type": "video",
                "title": "First day in LBRY",
                "description": "Start here",
                "tags": ["lbry", "tutorial"],
                "thumbnail": {"url": "https://thumbs.lbry.com/thumb.jpg"},
                "video": {"width": 1920, "height": 1080, "duration": 245},
                "source": {"name": "video.mp4", "media_type": "video/mp4", "size": 999999}
            }
        }
    }"#;
    let lbry = LBRYIE
        .extract(
            "https://lbry.tv/@Mantega:1/First-day-LBRY:1",
            &ExtractionContext::with_player_response(stream_json),
        )
        .expect("parse lbry stream");
    assert_eq!(lbry.id, "17f983b61f53091fb8ea58a9c56804e4ff8cff4d");
    assert_eq!(lbry.title, "First day in LBRY");
    assert_eq!(lbry.duration, Some(245.0));
    assert_eq!(lbry.upload_date.as_deref(), Some("20200725"));
    assert_eq!(lbry.formats.len(), 1);
    assert_eq!(lbry.formats[0].width, Some(1920));

    let chan_json =
        r#"{"result":{"items":[{"name":"vid1","claim_id":"abcd","value":{"title":"Video 1"}}]}}"#;
    let chan = LBRYChannelIE
        .extract(
            "https://lbry.tv/@LBRYFoundation:0",
            &ExtractionContext::with_player_response(chan_json),
        )
        .expect("parse lbry channel");
    assert_eq!(chan.extra["entries"].as_array().map(Vec::len), Some(1));

    let pl_json = r#"{"result":{"title":"My Playlist","items":[{"name":"vid2","claim_id":"ef01","value":{"title":"Video 2"}}]}}"#;
    let pl = LBRYPlaylistIE
        .extract(
            "https://odysee.com/$/playlist/ffef782f",
            &ExtractionContext::with_player_response(pl_json),
        )
        .expect("parse lbry playlist");
    assert_eq!(pl.title, "My Playlist");
    assert_eq!(pl.extra["entries"].as_array().map(Vec::len), Some(1));
}

#[test]
fn archiveorg_url_matching_and_parsing() {
    assert!(
        ArchiveOrgIE.suitable(
            "http://archive.org/details/XD300-23_68HighlightsAResearchCntAugHumanIntellect"
        )
    );
    assert!(ArchiveOrgIE.suitable("http://archive.org/embed/Cops1922"));
    assert!(
        !ArchiveOrgIE.suitable(
            "https://web.archive.org/web/20150415/https://youtube.com/watch?v=aYAGB11YrSs"
        )
    );
    assert_eq!(
        extract_archiveorg_id("https://archive.org/details/Cops1922"),
        Some("Cops1922".to_owned())
    );

    assert!(YoutubeWebArchiveIE.suitable(
        "https://web.archive.org/web/20150415002341/https://www.youtube.com/watch?v=aYAGB11YrSs"
    ));
    assert!(YoutubeWebArchiveIE.suitable("ytarchive:aYAGB11YrSs:20150415002341"));
    assert!(YoutubeWebArchiveIE.suitable(
        "https://web.archive.org/web/2oe/http://wayback-fakeurl.archive.org/yt/97t7Xj_iBv0"
    ));
    assert!(!YoutubeWebArchiveIE.suitable("https://archive.org/details/Cops1922"));
    assert_eq!(
        extract_youtube_web_archive_id("ytarchive:aYAGB11YrSs:20150415002341"),
        Some("aYAGB11YrSs".to_owned())
    );

    let archive_json = r#"{
        "metadata": {
            "identifier": "Cops1922",
            "title": "Buster Keaton's Cops (1922)",
            "description": "<p>Silent comedy</p>",
            "uploader": "yorkmba99@hotmail.com"
        },
        "files": [
            {"name": "Cops-v2.mp4", "format": "MPEG4", "source": "original", "width": "640", "height": "480", "size": "12345678", "length": "1091.96"},
            {"name": "secret.mp4", "format": "MPEG4", "private": true, "size": "100"},
            {"name": "Cops.thumbs/Cops-v2_000001.jpg", "format": "Thumbnail", "width": "160", "height": "120"}
        ]
    }"#;
    let arch = parse_archiveorg_metadata(archive_json, "Cops1922").expect("parse archiveorg");
    assert_eq!(arch.id, "Cops1922");
    assert_eq!(arch.description.as_deref(), Some("Silent comedy"));
    assert_eq!(arch.formats.len(), 1);
    assert_eq!(arch.formats[0].ext, "mp4");
    assert_eq!(arch.formats[0].source_preference, Some(0));
    assert_eq!(arch.thumbnails.len(), 1);
    assert_eq!(arch.duration, Some(1091.96));

    let wayback_json = r#"{
        "title": "Sandviches!",
        "dmux": true,
        "formats": {
            "video": [{"url": "https://redirector.googlevideo.com/videoplayback?itag=137", "ext": "mp4"}],
            "audio": [{"url": "https://redirector.googlevideo.com/videoplayback?itag=140", "ext": "m4a"}]
        }
    }"#;
    let wb = parse_youtube_web_archive(wayback_json, "aYAGB11YrSs").expect("parse wayback");
    assert_eq!(wb.id, "aYAGB11YrSs");
    assert_eq!(wb.formats.len(), 2);
    assert_eq!(wb.formats[0].format_id, "137");
    assert_eq!(wb.formats[0].acodec.as_deref(), Some("none"));
    assert_eq!(wb.formats[1].vcodec.as_deref(), Some("none"));
}

#[test]
fn error_paths_for_unsupported_and_missing_context() {
    let empty = ExtractionContext::default();
    for ie in all_extractors() {
        let err = ie
            .extract("https://example.invalid/unknown", &empty)
            .unwrap_err();
        assert!(
            matches!(err, ExtractorError::UnsupportedUrl(_)),
            "expected UnsupportedUrl for {}",
            ie.ie_key()
        );
    }

    let err = ArchiveOrgIE
        .extract("https://archive.org/details/Cops1922", &empty)
        .unwrap_err();
    assert!(matches!(err, ExtractorError::MissingField(_)));
}
