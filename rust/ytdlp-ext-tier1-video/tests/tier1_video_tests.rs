use std::collections::HashSet;

use ytdlp_ext_tier1_video::{
    DropoutIE, DropoutSeasonIE, FloatplaneChannelIE, FloatplaneIE, NebulaClassIE, NebulaIE,
    NebulaSubscriptionsIE, NiconicoIE, NiconicoLiveIE, NiconicoPlaylistIE, NiconicoUserIE,
    OdnoklassnikiIE, PeerTubeIE, PeerTubePlaylistIE, RutubeChannelIE, RutubeEmbedIE, RutubeIE,
    RutubePlaylistIE, StreamableIE, VKIE, VKPlayIE, VKUserVideosIE, VKWallPostIE, WistiaChannelIE,
    WistiaIE, WistiaPlaylistIE, all_extractors,
};
use ytdlp_extractors::{ExtractionContext, InfoExtractor};

#[test]
fn registry_has_all_26_extractors_with_unique_keys() {
    let extractors = all_extractors();
    assert_eq!(extractors.len(), 26);
    let keys: HashSet<&'static str> = extractors.iter().map(|e| e.ie_key()).collect();
    assert_eq!(keys.len(), 26);
}

#[test]
fn niconico_url_matching() {
    assert!(NiconicoIE.suitable("https://www.nicovideo.jp/watch/sm9"));
    assert!(NiconicoIE.suitable("https://sp.nicovideo.jp/shorts/so1234567"));
    assert!(!NiconicoIE.suitable("https://www.nicovideo.jp/mylist/27411728"));

    assert!(NiconicoPlaylistIE.suitable("https://www.nicovideo.jp/mylist/27411728"));
    assert!(NiconicoPlaylistIE.suitable("https://www.nicovideo.jp/my/mylist/#/68048635"));
    assert!(!NiconicoPlaylistIE.suitable("https://www.nicovideo.jp/watch/sm9"));

    assert!(NiconicoUserIE.suitable("https://www.nicovideo.jp/user/419948"));
    assert!(NiconicoUserIE.suitable("https://www.nicovideo.jp/user/419948/video"));
    assert!(!NiconicoUserIE.suitable("https://www.nicovideo.jp/user/805442/mylist/27411728"));

    assert!(NiconicoLiveIE.suitable("https://live.nicovideo.jp/watch/lv329299587"));
    assert!(NiconicoLiveIE.suitable("https://sp.live2.nicovideo.jp/gate/lv331050399"));
    assert!(!NiconicoLiveIE.suitable("https://www.nicovideo.jp/watch/sm9"));
}

#[test]
fn niconico_fixture_parsing() {
    let watch_json = r#"{
        "meta": { "status": 200 },
        "data": {
            "video": {
                "id": "sm9",
                "title": "新・豪血寺一族 -煩悩解放 - レッツゴー！陰陽師",
                "description": "<p>Test description</p>",
                "duration": 320,
                "registeredAt": "2007-03-06T00:33:00+09:00",
                "count": { "view": 1000000, "like": 5000, "comment": 250000 },
                "thumbnail": { "ogp": "https://img.cdn.nimg.jp/s/nicovideo/thumbnails/9/ogp.jpg" }
            },
            "owner": { "id": 4, "nickname": "中の" },
            "genre": { "label": "音楽・サウンド" },
            "tag": { "items": [{ "name": "陰陽師" }, { "name": "sm9" }] },
            "media": {
                "domand": {
                    "hlsUrl": "https://delivery.domand.nicovideo.jp/hls/master.m3u8"
                }
            }
        }
    }"#;
    let info = NiconicoIE
        .extract(
            "https://www.nicovideo.jp/watch/sm9",
            &ExtractionContext::with_player_response(watch_json),
        )
        .expect("niconico watch");
    assert_eq!(info.id, "sm9");
    assert_eq!(info.duration, Some(320.0));
    assert_eq!(info.view_count, Some(1_000_000));
    assert_eq!(info.uploader.as_deref(), Some("中の"));
    assert_eq!(info.tags, vec!["陰陽師", "sm9"]);
    assert_eq!(info.formats.len(), 1);

    let mylist_json = r#"{
        "data": {
            "mylist": {
                "id": "27411728",
                "name": "Test Mylist",
                "owner": { "id": "805442", "name": "のっく" },
                "items": [{ "video": { "id": "sm123", "title": "Entry 1", "duration": 90 } }]
            }
        }
    }"#;
    let pl = NiconicoPlaylistIE
        .extract(
            "https://www.nicovideo.jp/mylist/27411728",
            &ExtractionContext::with_player_response(mylist_json),
        )
        .expect("niconico playlist");
    assert_eq!(pl.id, "27411728");
    assert_eq!(pl.title, "Test Mylist");
    assert_eq!(pl.extra["entries"].as_array().unwrap().len(), 1);

    let user_json =
        r#"{"data":{"items":[{"essential":{"id":"sm456","title":"User Vid","duration":60}}]}}"#;
    let user = NiconicoUserIE
        .extract(
            "https://www.nicovideo.jp/user/419948",
            &ExtractionContext::with_player_response(user_json),
        )
        .expect("niconico user");
    assert_eq!(user.id, "419948");
    assert_eq!(user.extra["entries"].as_array().unwrap().len(), 1);

    let live_json = r#"{
        "program": {
            "nicoliveProgramId": "lv329299587",
            "title": "Live Test",
            "beginTime": 1608803400,
            "statistics": { "watchCount": 4200 }
        },
        "socialGroup": { "id": "ch2640322", "name": "Test Ch" },
        "stream": { "uri": "https://live.nicovideo.jp/hls/master.m3u8" }
    }"#;
    let live = NiconicoLiveIE
        .extract(
            "https://live.nicovideo.jp/watch/lv329299587",
            &ExtractionContext::with_player_response(live_json),
        )
        .expect("niconico live");
    assert_eq!(live.id, "lv329299587");
    assert_eq!(live.is_live, Some(true));
    assert_eq!(live.formats.len(), 1);
}

#[test]
fn vk_and_vkplay_matching_and_parsing() {
    assert!(VKIE.suitable("https://vk.com/video205387401_165548505"));
    assert!(VKIE.suitable("https://vk.com/video_ext.php?oid=-77521&id=162222515&hash=abc"));
    assert!(VKIE.suitable("https://vkvideo.ru/video-93049196_456239755"));
    assert!(!VKIE.suitable("https://vk.com/video/@mobidevices"));

    assert!(VKUserVideosIE.suitable("https://vk.com/video/@mobidevices"));
    assert!(VKUserVideosIE.suitable("https://vkvideo.ru/playlist/-204353299_426"));
    assert!(!VKUserVideosIE.suitable("https://vk.com/video205387401_165548505"));

    assert!(VKWallPostIE.suitable("https://vk.com/wall-23538238_35"));
    assert!(VKWallPostIE.suitable("https://m.vk.com/bs.official?w=wall-23538238_35"));
    assert!(!VKWallPostIE.suitable("https://vk.com/video205387401_165548505"));

    assert!(
        VKPlayIE
            .suitable("https://vkplay.live/zitsmann/record/f5e6e3b5-dc52-4d14-965d-0680dd2882da")
    );
    assert!(
        VKPlayIE
            .suitable("https://live.vkvideo.ru/lebwa/record/33a4e4ce-e3ef-49db-bb14-f006cc6fabc9")
    );
    assert!(!VKPlayIE.suitable("https://vkplay.live/zitsmann"));

    let vk_json = r#"{
        "params": [{
            "oid": 205387401,
            "vid": 165548505,
            "md_title": "No name",
            "md_author": "Tom Cruise",
            "duration": 9,
            "date": 1374364108,
            "url720": "https://cdn.vk.com/720.mp4",
            "hls": "https://cdn.vk.com/index.m3u8"
        }]
    }"#;
    let vk_info = VKIE
        .extract(
            "https://vk.com/video205387401_165548505",
            &ExtractionContext::with_player_response(vk_json),
        )
        .expect("vk");
    assert_eq!(vk_info.id, "205387401_165548505");
    assert_eq!(vk_info.formats.len(), 2);

    let uv_json = r#"{"list": [[-17892518, 456239001, "", "Review"]]}"#;
    let uv = VKUserVideosIE
        .extract(
            "https://vk.com/video/@mobidevices",
            &ExtractionContext::with_player_response(uv_json),
        )
        .expect("vk uservideos");
    assert_eq!(uv.extra["entries"].as_array().unwrap().len(), 1);

    let wall_html = r#"<div id="wl_post_body"><a href="/video-32370614_456239001">Video</a></div>"#;
    let wall = VKWallPostIE
        .extract(
            "https://vk.com/wall-32370614_7173954",
            &ExtractionContext::with_webpage(wall_html),
        )
        .expect("vk wallpost");
    assert_eq!(wall.extra["entries"].as_array().unwrap().len(), 1);

    let vkp_json = r#"{
        "data": {
            "record": {
                "id": "f5e6e3b5-dc52-4d14-965d-0680dd2882da",
                "title": "Atomic Heart",
                "duration": 10608,
                "startTime": 1683461378,
                "user": { "id": 13159830, "nick": "ZitsmanN" },
                "data": [{ "playerUrls": [{ "type": "high", "url": "https://cdn.vkplay.live/720.mp4" }] }]
            }
        }
    }"#;
    let vkp = VKPlayIE
        .extract(
            "https://vkplay.live/zitsmann/record/f5e6e3b5-dc52-4d14-965d-0680dd2882da",
            &ExtractionContext::with_player_response(vkp_json),
        )
        .expect("vkplay");
    assert_eq!(vkp.title, "Atomic Heart");
    assert_eq!(vkp.formats[0].height, Some(720));
}

#[test]
fn odnoklassniki_matching_and_parsing() {
    assert!(OdnoklassnikiIE.suitable("https://ok.ru/video/20079905452"));
    assert!(OdnoklassnikiIE.suitable("https://odnoklassniki.ru/videoembed/9178551814752"));
    assert!(!OdnoklassnikiIE.suitable("https://ok.ru/profile/12345"));

    let ok_json = r#"{
        "movie": {
            "title": "OK Test Video",
            "duration": 100,
            "poster": "https://iv.okcdn.ru/poster.jpg",
            "subtitleTracks": [{ "language": "ru", "url": "https://ok.ru/subs.vtt" }]
        },
        "author": { "id": "534380003155", "name": "Author" },
        "likeCount": 42,
        "videos": [{ "name": "hd", "url": "https://vd.okcdn.ru/720.mp4" }],
        "hlsManifestUrl": "https://vd.okcdn.ru/hls.m3u8"
    }"#;
    let info = OdnoklassnikiIE
        .extract(
            "https://ok.ru/video/20079905452",
            &ExtractionContext::with_player_response(ok_json),
        )
        .expect("odnoklassniki");
    assert_eq!(info.id, "20079905452");
    assert_eq!(info.formats.len(), 2);
    assert!(info.subtitles.contains_key("ru"));
}

#[test]
fn rutube_matching_and_parsing() {
    assert!(RutubeIE.suitable("https://rutube.ru/video/3eac3b4561676c17df9132a9a1e62e3e/"));
    assert!(RutubeIE.suitable("https://rutube.ru/play/embed/03a9cb54bac3376af4c5cb0f18444e01/"));
    assert!(!RutubeIE.suitable("https://rutube.ru/plst/308547/"));

    assert!(RutubeEmbedIE.suitable("https://rutube.ru/video/embed/6722881/"));
    assert!(!RutubeEmbedIE.suitable("https://rutube.ru/video/3eac3b4561676c17df9132a9a1e62e3e/"));

    assert!(RutubePlaylistIE.suitable("https://rutube.ru/plst/308547/"));
    assert!(RutubeChannelIE.suitable("https://rutube.ru/channel/639184/videos/"));
    assert!(RutubeChannelIE.suitable("https://rutube.ru/u/rutube/shorts"));
    assert!(!RutubeChannelIE.suitable("https://rutube.ru/channel/639184/playlists"));

    let rt_json = r#"{
        "id": "3eac3b4561676c17df9132a9a1e62e3e",
        "title": "Rutube Video",
        "duration": 81,
        "author": { "id": 29790, "name": "NTDRussian" },
        "created_ts": "2013-10-16T17:13:22",
        "hits": 500,
        "video_balancer": { "m3u8": "https://rutube.ru/hls/master.m3u8" }
    }"#;
    let info = RutubeIE
        .extract(
            "https://rutube.ru/video/3eac3b4561676c17df9132a9a1e62e3e/",
            &ExtractionContext::with_player_response(rt_json),
        )
        .expect("rutube");
    assert_eq!(info.id, "3eac3b4561676c17df9132a9a1e62e3e");
    assert_eq!(info.formats.len(), 1);

    let embed = RutubeEmbedIE
        .extract(
            "https://rutube.ru/video/embed/6722881/",
            &ExtractionContext::with_player_response(rt_json),
        )
        .expect("rutube embed");
    assert_eq!(embed.extractor.as_deref(), Some("rutube:embed"));

    let pl_json =
        r#"{"title":"My Playlist","results":[{"id":"abc","title":"Item 1","duration":30}]}"#;
    let pl = RutubePlaylistIE
        .extract(
            "https://rutube.ru/plst/308547/",
            &ExtractionContext::with_player_response(pl_json),
        )
        .expect("rutube playlist");
    assert_eq!(pl.extra["entries"].as_array().unwrap().len(), 1);

    let ch = RutubeChannelIE
        .extract(
            "https://rutube.ru/channel/639184/videos/",
            &ExtractionContext::with_player_response(pl_json),
        )
        .expect("rutube channel");
    assert_eq!(ch.id, "639184_videos");
}

#[test]
fn peertube_matching_and_parsing() {
    assert!(
        PeerTubeIE
            .suitable("https://framatube.org/videos/watch/9c9de5e8-0a1e-484a-b099-e80766180a6d")
    );
    assert!(PeerTubeIE.suitable("https://peertube2.cpy.re/w/3fbif9S3WmtTP8gGsC5HBd"));
    assert!(PeerTubeIE.suitable("peertube:framatube.org:9c9de5e8-0a1e-484a-b099-e80766180a6d"));
    assert!(!PeerTubeIE.suitable("https://framatube.org/w/p/hFdJoTuyhNJVa1cDWd1d12"));

    assert!(
        PeerTubePlaylistIE.suitable("https://peertube.debian.social/w/p/hFdJoTuyhNJVa1cDWd1d12")
    );
    assert!(PeerTubePlaylistIE.suitable("https://peertube2.cpy.re/a/chocobozzz/videos"));

    let pt_json = r#"{
        "uuid": "9c9de5e8-0a1e-484a-b099-e80766180a6d",
        "name": "What is PeerTube?",
        "duration": 113,
        "publishedAt": "2018-10-01T10:52:46.000Z",
        "account": { "id": 3, "name": "framasoft", "displayName": "Framasoft" },
        "files": [{ "fileUrl": "https://framatube.org/static/1080.mp4", "resolution": { "label": "1080p" }, "fps": 30, "size": 12345 }]
    }"#;
    let info = PeerTubeIE
        .extract(
            "https://framatube.org/videos/watch/9c9de5e8-0a1e-484a-b099-e80766180a6d",
            &ExtractionContext::with_player_response(pt_json),
        )
        .expect("peertube");
    assert_eq!(info.id, "9c9de5e8-0a1e-484a-b099-e80766180a6d");
    assert_eq!(info.formats[0].height, Some(1080));

    let pl_json = r#"{"displayName":"Debian Talks","data":[{"shortUUID":"abc123","name":"Talk 1","duration":600}]}"#;
    let pl = PeerTubePlaylistIE
        .extract(
            "https://peertube.debian.social/w/p/hFdJoTuyhNJVa1cDWd1d12",
            &ExtractionContext::with_player_response(pl_json),
        )
        .expect("peertube playlist");
    assert_eq!(pl.extra["entries"].as_array().unwrap().len(), 1);
}

#[test]
fn nebula_matching_and_parsing() {
    assert!(NebulaIE.suitable("https://nebula.tv/videos/money-episode-1-the-draw"));
    assert!(NebulaIE.suitable("https://watchnebula.com/videos/money-episode-1-the-draw"));
    assert!(!NebulaIE.suitable("https://nebula.tv/myshows"));

    assert!(NebulaClassIE.suitable("https://nebula.tv/copyright-for-fun-and-profit/14"));
    assert!(!NebulaClassIE.suitable("https://nebula.tv/videos/money-episode-1-the-draw"));

    assert!(NebulaSubscriptionsIE.suitable("https://nebula.tv/myshows"));
    assert!(NebulaSubscriptionsIE.suitable("https://nebula.app/library/latest-videos"));

    let neb_json = r#"{
        "id": "video:b96c5714-9e2b-4ec3-b3f1-20f6e89cc553",
        "slug": "money-episode-1-the-draw",
        "title": "Episode 1: The Draw",
        "duration": 825,
        "published_at": "2020-03-23T17:40:00Z",
        "channel_slug": "tom-scott-presents-money",
        "channel_title": "Tom Scott Presents: Money",
        "manifest_url": "https://content.api.nebula.app/videos/b96c5714/manifest.m3u8"
    }"#;
    let info = NebulaIE
        .extract(
            "https://nebula.tv/videos/money-episode-1-the-draw",
            &ExtractionContext::with_player_response(neb_json),
        )
        .expect("nebula");
    assert_eq!(info.id, "b96c5714-9e2b-4ec3-b3f1-20f6e89cc553");
    assert_eq!(info.formats.len(), 1);

    let cls = NebulaClassIE
        .extract(
            "https://nebula.tv/copyright-for-fun-and-profit/14",
            &ExtractionContext::with_player_response(neb_json),
        )
        .expect("nebula class");
    assert_eq!(cls.extractor.as_deref(), Some("nebula:media"));

    let subs_json = r#"{"results":[{"id":"video:123","slug":"ep1","title":"Ep 1"}]}"#;
    let subs = NebulaSubscriptionsIE
        .extract(
            "https://nebula.tv/myshows",
            &ExtractionContext::with_player_response(subs_json),
        )
        .expect("nebula subs");
    assert_eq!(subs.extra["entries"].as_array().unwrap().len(), 1);
}

#[test]
fn dropout_matching_and_parsing() {
    assert!(DropoutIE.suitable("https://watch.dropout.tv/game-changer/season:2/videos/yes-or-no"));
    assert!(DropoutIE.suitable("https://dropout.tv/videos/misfits-magic-holiday-special"));
    assert!(!DropoutIE.suitable("https://watch.dropout.tv/dimension-20-fantasy-high/season:1"));

    assert!(
        DropoutSeasonIE.suitable("https://watch.dropout.tv/dimension-20-fantasy-high/season:1")
    );
    assert!(DropoutSeasonIE.suitable("https://watch.dropout.tv/dimension-20-shriek-week"));

    let html = r#"
        <html>
        <head>
            <meta property="og:image" content="https://vhx.imgix.net/thumb.jpg?w=600" />
            <meta name="description" content="A simple question" />
        </head>
        <body>
            <script>var embed_url: "https://embed.vhx.tv/videos/738153?autoplay=1";</script>
            <div id="watch-info">
                <h1 class="video-title">Yes or No</h1>
                <span class="series-title">Game Changer</span>
                <span class="text"><span class="site-font-secondary-color">Season 2, Episode 6</span></span>
                <div data-meta-field-name="release_dates" data-meta-field-value="2020-05-08T00:00:00Z"></div>
            </div>
        </body>
        </html>
    "#;
    let info = DropoutIE
        .extract(
            "https://watch.dropout.tv/game-changer/season:2/videos/yes-or-no",
            &ExtractionContext::with_webpage(html),
        )
        .expect("dropout");
    assert_eq!(info.id, "738153");
    assert_eq!(info.title, "Yes or No");
    assert_eq!(info.upload_date.as_deref(), Some("20200508"));
    assert_eq!(info.extra["season_number"], 2);
    assert_eq!(info.extra["episode_number"], 6);

    let season_html =
        r#"<a class="browse-item-link" href="/game-changer/season:2/videos/yes-or-no">Ep</a>"#;
    let season = DropoutSeasonIE
        .extract(
            "https://watch.dropout.tv/game-changer/season:2",
            &ExtractionContext::with_webpage(season_html),
        )
        .expect("dropout season");
    assert_eq!(season.id, "game-changer-season-2");
    assert_eq!(season.extra["entries"].as_array().unwrap().len(), 1);
}

#[test]
fn floatplane_matching_and_parsing() {
    assert!(FloatplaneIE.suitable("https://www.floatplane.com/post/2Yf3UedF7C"));
    assert!(FloatplaneIE.suitable("https://beta.floatplane.com/post/d870PEFXS1"));
    assert!(!FloatplaneIE.suitable("https://www.floatplane.com/channel/linustechtips/home"));

    assert!(
        FloatplaneChannelIE
            .suitable("https://www.floatplane.com/channel/linustechtips/home/ltxexpo")
    );
    assert!(FloatplaneChannelIE.suitable("https://beta.floatplane.com/channel/bitwit_ultra/home"));

    let fp_json = r#"{
        "id": "2Yf3UedF7C",
        "title": "8K Yule Log",
        "text": "<p>Crackling fire</p>",
        "releaseDate": "2019-12-06T19:50:00Z",
        "likes": 1200,
        "metadata": { "hasVideo": true, "hasAudio": true },
        "creator": { "id": "59f94c", "title": "LinusTechTips", "urlname": "linustechtips" },
        "channel": { "id": "63fe42", "title": "Linus Tech Tips", "urlname": "main" },
        "delivery": {
            "groups": [{
                "origins": [{ "url": "https://cdn.floatplane.com" }],
                "variants": [{
                    "name": "1080p",
                    "label": "1080p",
                    "url": "/stream/1080.m3u8",
                    "meta": { "video": { "width": 1920, "height": 1080 } }
                }]
            }]
        }
    }"#;
    let info = FloatplaneIE
        .extract(
            "https://www.floatplane.com/post/2Yf3UedF7C",
            &ExtractionContext::with_player_response(fp_json),
        )
        .expect("floatplane");
    assert_eq!(info.id, "2Yf3UedF7C");
    assert_eq!(info.formats[0].height, Some(1080));

    let ch_json =
        r#"[{"id":"2Yf3UedF7C","title":"Yule Log","releaseDate":"2019-12-06T19:50:00Z"}]"#;
    let ch = FloatplaneChannelIE
        .extract(
            "https://www.floatplane.com/channel/linustechtips/home/main",
            &ExtractionContext::with_player_response(ch_json),
        )
        .expect("floatplane channel");
    assert_eq!(ch.id, "linustechtips/main");
    assert_eq!(ch.extra["entries"].as_array().unwrap().len(), 1);
}

#[test]
fn streamable_and_wistia_matching_and_parsing() {
    assert!(StreamableIE.suitable("https://streamable.com/dnd1"));
    assert!(StreamableIE.suitable("https://streamable.com/e/dnd1"));
    assert!(!StreamableIE.suitable("https://example.com/dnd1"));

    let st_json = r#"{
        "status": 2,
        "title": "Goal!",
        "duration": 61.5,
        "date_added": 1454964157.35,
        "plays": 999,
        "thumbnail_url": "//cdn.streamable.com/thumb.jpg",
        "owner": { "user_name": "teabaker" },
        "files": { "mp4": { "url": "//cdn.streamable.com/video.mp4", "width": 1280, "height": 720 } }
    }"#;
    let st = StreamableIE
        .extract(
            "https://streamable.com/dnd1",
            &ExtractionContext::with_player_response(st_json),
        )
        .expect("streamable");
    assert_eq!(st.id, "dnd1");
    assert_eq!(st.formats[0].height, Some(720));

    assert!(WistiaIE.suitable("https://fast.wistia.net/embed/iframe/a1b2c3d4e5"));
    assert!(WistiaIE.suitable("wistia:a1b2c3d4e5"));
    assert!(WistiaPlaylistIE.suitable("https://fast.wistia.net/embed/playlists/aodt9etokc"));
    assert!(WistiaChannelIE.suitable("https://fast.wistia.net/embed/channel/3802iirk0l"));

    let w_json = r#"{
        "media": {
            "hashedId": "a1b2c3d4e5",
            "name": "Wistia Demo",
            "duration": 86.5,
            "createdAt": 1619790290,
            "assets": [
                { "type": "hd_mp4_video", "display_name": "720p", "url": "https://embed.wistia.com/720.mp4", "width": 1280, "height": 720, "status": 2 }
            ],
            "captions": [{ "language": "eng" }]
        }
    }"#;
    let w = WistiaIE
        .extract(
            "https://fast.wistia.net/embed/iframe/a1b2c3d4e5",
            &ExtractionContext::with_player_response(w_json),
        )
        .expect("wistia");
    assert_eq!(w.id, "a1b2c3d4e5");
    assert_eq!(w.formats[0].height, Some(720));
    assert!(w.subtitles.contains_key("eng"));

    let w_pl_json = format!(r#"[{{"medias":[{{"embed_config":{w_json}}}]}}]"#);
    let w_pl = WistiaPlaylistIE
        .extract(
            "https://fast.wistia.net/embed/playlists/aodt9etokc",
            &ExtractionContext::with_player_response(&w_pl_json),
        )
        .expect("wistia playlist");
    assert_eq!(w_pl.extra["entries"].as_array().unwrap().len(), 1);

    let w_ch_json =
        r#"{"name":"The Roof","series":[{"episodes":[{"hashedId":"sp5dqjzw3n","title":"Ep 1"}]}]}"#;
    let w_ch = WistiaChannelIE
        .extract(
            "https://fast.wistia.net/embed/channel/3802iirk0l",
            &ExtractionContext::with_player_response(w_ch_json),
        )
        .expect("wistia channel");
    assert_eq!(w_ch.title, "The Roof");
    assert_eq!(w_ch.extra["entries"].as_array().unwrap().len(), 1);
}
