use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64;
use ytdlp_ext_tier1_asia_audio::{
    AbemaTVIE, AbemaTVTitleIE, AudiomackAlbumIE, AudiomackIE, CrunchyrollBetaIE,
    CrunchyrollBetaShowIE, CrunchyrollMusicIE, IqIE, IqiyiIE, MixcloudIE, MixcloudPlaylistIE,
    MixcloudUserIE, NaverIE, NaverLiveIE, NaverNowIE, NhkForSchoolBangumiIE, NhkRadioNewsPageIE,
    NhkVodIE, NhkVodProgramIE, TVerIE, TedEmbedIE, TedPlaylistIE, TedSeriesIE, TedTalkIE, YoukuIE,
    YoukuShowIE, all_extractors, mixcloud::decrypt_xor_url,
};
use ytdlp_extractors::{ExtractionContext, InfoExtractor};

fn xor_encrypt_b64(plain: &str) -> String {
    const KEY: &[u8] = b"IFYOUWANTTHEARTISTSTOGETPAIDDONOTDOWNLOADFROMMIXCLOUD";
    let enc: Vec<u8> = plain
        .as_bytes()
        .iter()
        .enumerate()
        .map(|(i, b)| b ^ KEY[i % KEY.len()])
        .collect();
    BASE64.encode(enc)
}

#[test]
fn registry_contains_all_26_extractors() {
    let extractors = all_extractors();
    assert_eq!(extractors.len(), 26);
    let keys: Vec<&str> = extractors.iter().map(|e| e.ie_key()).collect();
    for expected in [
        "Mixcloud",
        "MixcloudUser",
        "MixcloudPlaylist",
        "Audiomack",
        "AudiomackAlbum",
        "TedTalk",
        "TedSeries",
        "TedPlaylist",
        "TedEmbed",
        "CrunchyrollBeta",
        "CrunchyrollBetaShow",
        "CrunchyrollMusic",
        "AbemaTV",
        "AbemaTVTitle",
        "TVer",
        "NhkVod",
        "NhkVodProgram",
        "NhkForSchoolBangumi",
        "NhkRadioNewsPage",
        "Iqiyi",
        "Iq",
        "Youku",
        "YoukuShow",
        "Naver",
        "NaverLive",
        "NaverNow",
    ] {
        assert!(keys.contains(&expected), "missing extractor {expected}");
    }
}

#[test]
fn mixcloud_url_matching_and_extraction() {
    assert!(MixcloudIE.suitable("http://www.mixcloud.com/dholbach/cryptkeeper/"));
    assert!(MixcloudIE.suitable("https://beta.mixcloud.com/RedLightRadio/nosedrip-15/"));
    assert!(!MixcloudIE.suitable("https://www.mixcloud.com/dholbach/uploads/"));
    assert!(!MixcloudIE.suitable("https://www.mixcloud.com/maxvibes/playlists/jazzcat/"));
    assert_eq!(
        MixcloudIE::extract_id("http://www.mixcloud.com/dholbach/cryptkeeper/").as_deref(),
        Some("dholbach_cryptkeeper")
    );

    assert!(MixcloudUserIE.suitable("http://www.mixcloud.com/dholbach/"));
    assert!(MixcloudUserIE.suitable("http://www.mixcloud.com/dholbach/favorites/"));
    assert!(!MixcloudUserIE.suitable("https://www.mixcloud.com/discover/jazz/"));
    assert_eq!(
        MixcloudUserIE::extract_id("http://www.mixcloud.com/dholbach/").as_deref(),
        Some("dholbach_uploads")
    );

    assert!(
        MixcloudPlaylistIE
            .suitable("https://www.mixcloud.com/maxvibes/playlists/jazzcat-on-ness-radio/")
    );
    assert!(!MixcloudPlaylistIE.suitable("http://www.mixcloud.com/dholbach/cryptkeeper/"));

    let plain_hls = "https://stream1.mixcloud.com/secure/hls/12345.m3u8";
    let enc_hls = xor_encrypt_b64(plain_hls);
    assert_eq!(decrypt_xor_url(&enc_hls).unwrap(), plain_hls);

    let json = format!(
        r#"{{
            "data": {{
                "cloudcastLookup": {{
                    "name": "Cryptkeeper",
                    "description": "<p>Drum and Bass mix</p>",
                    "audioLength": 3723,
                    "plays": 1200,
                    "publishDate": "2011-11-15T12:19:38Z",
                    "owner": {{ "displayName": "dholbach", "username": "dholbach", "url": "https://www.mixcloud.com/dholbach/" }},
                    "picture": {{ "url": "https://thumbnailer.mixcloud.com/img.jpg" }},
                    "favorites": {{ "totalCount": 42 }},
                    "tags": [{{ "tag": {{ "name": "drum and bass" }} }}],
                    "streamInfo": {{ "hlsUrl": "{enc_hls}" }}
                }}
            }}
        }}"#
    );
    let info = MixcloudIE
        .extract(
            "http://www.mixcloud.com/dholbach/cryptkeeper/",
            &ExtractionContext::with_player_response(json),
        )
        .unwrap();
    assert_eq!(info.id, "dholbach_cryptkeeper");
    assert_eq!(info.title, "Cryptkeeper");
    assert_eq!(info.duration, Some(3723.0));
    assert_eq!(info.upload_date.as_deref(), Some("20111115"));
    assert_eq!(info.formats.len(), 1);
    assert_eq!(info.formats[0].url, plain_hls);

    let user_json = r#"{
        "data": {
            "userLookup": {
                "displayName": "dholbach",
                "biog": "Bio",
                "uploads": {
                    "edges": [
                        { "node": { "slug": "cryptkeeper", "name": "Cryptkeeper", "url": "https://www.mixcloud.com/dholbach/cryptkeeper/", "owner": { "username": "dholbach" } } }
                    ]
                }
            }
        }
    }"#;
    let user_info = MixcloudUserIE
        .extract(
            "http://www.mixcloud.com/dholbach/",
            &ExtractionContext::with_player_response(user_json),
        )
        .unwrap();
    assert_eq!(user_info.id, "dholbach_uploads");
    assert_eq!(user_info.title, "dholbach (uploads)");
    assert_eq!(
        user_info
            .extra
            .get("entries")
            .unwrap()
            .as_array()
            .unwrap()
            .len(),
        1
    );

    let pl_json = r#"{
        "data": {
            "playlistLookup": {
                "name": "Ness Radio sessions",
                "description": "Jazz",
                "items": {
                    "edges": [
                        { "node": { "cloudcast": { "slug": "ep1", "name": "Ep 1", "url": "https://www.mixcloud.com/maxvibes/ep1/", "owner": { "username": "maxvibes" } } } }
                    ]
                }
            }
        }
    }"#;
    let pl_info = MixcloudPlaylistIE
        .extract(
            "https://www.mixcloud.com/maxvibes/playlists/jazzcat-on-ness-radio/",
            &ExtractionContext::with_player_response(pl_json),
        )
        .unwrap();
    assert_eq!(pl_info.id, "maxvibes_jazzcat-on-ness-radio");
    assert_eq!(pl_info.title, "Ness Radio sessions");
}

#[test]
fn audiomack_url_matching_and_extraction() {
    assert!(AudiomackIE.suitable("http://www.audiomack.com/song/roosh-williams/extraordinary"));
    assert!(AudiomackIE.suitable("https://audiomack.com/roosh-williams/song/extraordinary"));
    assert!(!AudiomackIE.suitable("http://www.audiomack.com/album/flytunezcom/tha-tour"));
    assert_eq!(
        AudiomackIE::extract_id("http://www.audiomack.com/song/roosh-williams/extraordinary")
            .as_deref(),
        Some("roosh-williams/extraordinary")
    );

    assert!(AudiomackAlbumIE.suitable("http://www.audiomack.com/album/flytunezcom/tha-tour"));
    assert!(
        !AudiomackAlbumIE.suitable("http://www.audiomack.com/song/roosh-williams/extraordinary")
    );

    let song_json = r#"{
        "id": 310086,
        "artist": "Roosh Williams",
        "title": "Extraordinary",
        "url": "https://music.audiomack.com/tracks/310086.mp3"
    }"#;
    let info = AudiomackIE
        .extract(
            "http://www.audiomack.com/song/roosh-williams/extraordinary",
            &ExtractionContext::with_player_response(song_json),
        )
        .unwrap();
    assert_eq!(info.id, "310086");
    assert_eq!(info.uploader.as_deref(), Some("Roosh Williams"));
    assert_eq!(info.ext.as_deref(), Some("mp3"));

    let album_json = r#"[
        { "id": "10", "album_id": "812251", "album_title": "Tha Tour", "artist": "RHQ", "title": "Track 1", "url": "https://music.audiomack.com/t1.mp3" },
        { "id": "11", "album_id": "812251", "album_title": "Tha Tour", "artist": "RHQ", "title": "Track 2", "url": "https://music.audiomack.com/t2.mp3" }
    ]"#;
    let album_info = AudiomackAlbumIE
        .extract(
            "http://www.audiomack.com/album/flytunezcom/tha-tour",
            &ExtractionContext::with_player_response(album_json),
        )
        .unwrap();
    assert_eq!(album_info.id, "812251");
    assert_eq!(album_info.title, "Tha Tour");
    assert_eq!(
        album_info
            .extra
            .get("entries")
            .unwrap()
            .as_array()
            .unwrap()
            .len(),
        2
    );
}

#[test]
fn ted_url_matching_and_extraction() {
    assert!(
        TedTalkIE.suitable("https://www.ted.com/talks/candace_parker_how_to_break_down_barriers")
    );
    assert!(!TedTalkIE.suitable("https://www.ted.com/series/small_thing_big_idea"));
    assert!(TedSeriesIE.suitable("https://www.ted.com/series/the_way_we_work#season_2"));
    assert!(
        TedPlaylistIE.suitable("https://www.ted.com/playlists/171/the_most_popular_talks_of_all")
    );
    assert!(TedEmbedIE.suitable("https://embed.ted.com/talks/janet_stovall"));
    assert!(!TedEmbedIE.suitable("https://www.ted.com/talks/janet_stovall"));

    let html = r#"<html><head></head><body><script id="__NEXT_DATA__" type="application/json">{
        "props": { "pageProps": { "videoData": {
            "id": "86532",
            "title": "How to break down barriers",
            "presenterDisplayName": "Candace Parker",
            "description": "Talk description",
            "duration": 679,
            "viewedCount": "150000",
            "publishedAt": "2022-01-14T15:00:00Z",
            "audioDownload": "https://download.ted.com/talks/86532.mp3",
            "videoPlayerData": {
                "thumb": "https://pi.tedcdn.com/r/talk.jpg?w=1200",
                "targeting": { "tag": "sports,leadership" },
                "resources": {
                    "hls": { "stream": "https://hls.ted.com/talks/86532.m3u8" },
                    "h264": [{ "file": "https://download.ted.com/talks/86532-480p.mp4", "bitrate": 950 }]
                }
            }
        }}}
    }</script></body></html>"#;
    let talk = TedTalkIE
        .extract(
            "https://www.ted.com/talks/candace_parker_how_to_break_down_barriers",
            &ExtractionContext::with_webpage(html),
        )
        .unwrap();
    assert_eq!(talk.id, "86532");
    assert_eq!(talk.title, "How to break down barriers");
    assert_eq!(talk.duration, Some(679.0));
    assert_eq!(talk.formats.len(), 3);
    assert_eq!(talk.tags, vec!["sports", "leadership"]);

    let series_json = r#"{
        "props": { "pageProps": {
            "series": { "id": "8", "name": "The Way We Work" },
            "seasons": [
                { "seasonNumber": 1, "videos": { "nodes": [{ "canonicalUrl": "https://www.ted.com/talks/s1e1", "title": "S1E1" }] } },
                { "seasonNumber": 2, "videos": { "nodes": [{ "canonicalUrl": "https://www.ted.com/talks/s2e1", "title": "S2E1" }] } }
            ]
        }}
    }"#;
    let series = TedSeriesIE
        .extract(
            "https://www.ted.com/series/the_way_we_work#season_2",
            &ExtractionContext::with_player_response(series_json),
        )
        .unwrap();
    assert_eq!(series.id, "8_2");
    assert_eq!(series.title, "The Way We Work Season 2");
    assert_eq!(
        series
            .extra
            .get("entries")
            .unwrap()
            .as_array()
            .unwrap()
            .len(),
        1
    );

    let pl_json = r#"{
        "props": { "pageProps": { "playlist": {
            "id": "171",
            "title": "Most Popular",
            "videos": { "nodes": [{ "canonicalUrl": "https://www.ted.com/talks/t1", "title": "T1" }] }
        }}}
    }"#;
    let pl = TedPlaylistIE
        .extract(
            "https://www.ted.com/playlists/171/the_most_popular_talks_of_all",
            &ExtractionContext::with_player_response(pl_json),
        )
        .unwrap();
    assert_eq!(pl.id, "171");
    assert_eq!(pl.title, "Most Popular");

    let embed = TedEmbedIE
        .extract(
            "https://embed.ted.com/talks/candace_parker",
            &ExtractionContext::with_webpage(html),
        )
        .unwrap();
    assert_eq!(embed.extractor_key.as_deref(), Some("TedEmbed"));
}

#[test]
fn crunchyroll_url_matching_and_extraction() {
    assert!(
        CrunchyrollBetaIE.suitable("https://www.crunchyroll.com/watch/GY2P1Q98Y/to-the-future")
    );
    assert!(
        CrunchyrollBetaIE.suitable("https://beta.crunchyroll.com/pt-br/watch/G8WUN8VKP/the-ruler")
    );
    assert!(
        !CrunchyrollBetaIE.suitable("https://www.crunchyroll.com/watch/musicvideo/MV12345/song")
    );
    assert!(
        CrunchyrollMusicIE.suitable("https://www.crunchyroll.com/watch/musicvideo/MV12345/song")
    );
    assert!(
        CrunchyrollBetaShowIE
            .suitable("https://www.crunchyroll.com/series/GR751KNZY/attack-on-titan")
    );
    assert!(!CrunchyrollBetaShowIE.suitable("https://www.crunchyroll.com/watch/GY2P1Q98Y/ep"));

    let ep_json = r#"{
        "data": [{
            "id": "GY2P1Q98Y",
            "title": "To the Future",
            "description": "Episode 1",
            "series_title": "Anime Series",
            "series_id": "GR751KNZY",
            "episode_number": 1,
            "season_number": 1,
            "duration_ms": 1440000,
            "episode_air_date": "2023-04-01T00:00:00Z"
        }],
        "streams": {
            "adaptive_hls": {
                "ja-JP": { "url": "https://cdn.crunchyroll.com/hls/master.m3u8", "hardsub_locale": "en-US" }
            }
        },
        "subtitles": {
            "en-US": { "url": "https://cdn.crunchyroll.com/subs/en.ass", "format": "ass" }
        }
    }"#;
    let ep = CrunchyrollBetaIE
        .extract(
            "https://www.crunchyroll.com/watch/GY2P1Q98Y/to-the-future",
            &ExtractionContext::with_player_response(ep_json),
        )
        .unwrap();
    assert_eq!(ep.id, "GY2P1Q98Y");
    assert_eq!(ep.duration, Some(1440.0));
    assert_eq!(ep.formats.len(), 1);
    assert!(ep.subtitles.contains_key("en-US"));

    let show_json = r#"{
        "series": { "id": "GR751KNZY", "title": "Attack on Titan", "description": "Titans" },
        "episodes": [
            { "id": "E1", "title": "Episode 1" },
            { "id": "E2", "title": "Episode 2" }
        ]
    }"#;
    let show = CrunchyrollBetaShowIE
        .extract(
            "https://www.crunchyroll.com/series/GR751KNZY/attack-on-titan",
            &ExtractionContext::with_player_response(show_json),
        )
        .unwrap();
    assert_eq!(show.id, "GR751KNZY");
    assert_eq!(
        show.extra.get("entries").unwrap().as_array().unwrap().len(),
        2
    );

    let music = CrunchyrollMusicIE
        .extract(
            "https://www.crunchyroll.com/watch/musicvideo/MV12345/song",
            &ExtractionContext::with_player_response(ep_json),
        )
        .unwrap();
    assert_eq!(music.extractor_key.as_deref(), Some("CrunchyrollMusic"));
}

#[test]
fn abema_url_matching_and_extraction() {
    assert!(AbemaTVIE.suitable("https://abema.tv/video/episode/194-25_s2_p1"));
    assert!(AbemaTVIE.suitable("https://abema.tv/channels/anime-live2/slots/E8tvAnMJ7a9a5d"));
    assert!(AbemaTVIE.suitable("https://abema.tv/now-on-air/abema-anime"));
    assert!(!AbemaTVIE.suitable("https://abema.tv/video/title/90-1887"));
    assert!(AbemaTVTitleIE.suitable("https://abema.tv/video/title/90-1887"));

    let ep_json = r#"{
        "label": { "free": true },
        "series": { "title": "異世界食堂２" },
        "season": { "sequence": 2 },
        "episode": { "title": "第1話", "content": "美味しい料理", "number": 1, "thumbImg": "https://hayabusa.io/thumb.jpg" }
    }"#;
    let ep = AbemaTVIE
        .extract(
            "https://abema.tv/video/episode/194-25_s2_p1",
            &ExtractionContext::with_player_response(ep_json),
        )
        .unwrap();
    assert_eq!(ep.id, "194-25_s2_p1");
    assert_eq!(ep.title, "第1話");
    assert_eq!(ep.is_live, Some(false));
    assert_eq!(
        ep.formats[0].url,
        "https://vod-abematv.akamaized.net/program/194-25_s2_p1/playlist.m3u8"
    );

    let title_json = r#"{
        "title": "シャッフルアイランド",
        "programs": [
            { "id": "90-1887_s1_p1", "episode": { "title": "第1話" } }
        ]
    }"#;
    let pl = AbemaTVTitleIE
        .extract(
            "https://abema.tv/video/title/90-1887",
            &ExtractionContext::with_player_response(title_json),
        )
        .unwrap();
    assert_eq!(pl.id, "90-1887");
    assert_eq!(
        pl.extra.get("entries").unwrap().as_array().unwrap().len(),
        1
    );
}

#[test]
fn tver_url_matching_and_extraction() {
    assert!(TVerIE.suitable("https://tver.jp/episodes/epc1hdugbk"));
    assert!(TVerIE.suitable("https://tver.jp/series/srtxft431v"));
    assert!(!TVerIE.suitable("https://example.com/episodes/epc1hdugbk"));

    let ep_json = r##"{
        "episode_content": {
            "title": "#2 壮烈！",
            "seriesTitle": "神回だけ見せます！",
            "productionProviderName": "日テレ",
            "version": 16
        },
        "video_info": {
            "description": "説明文",
            "no": 2,
            "seriesID": "sru35hwdd2",
            "seasonID": "ss2lcn4af6"
        },
        "streaks": {
            "duration": 1158.024,
            "sources": [{ "src": "https://playback.api.streaks.jp/master.m3u8" }]
        }
    }"##;
    let info = TVerIE
        .extract(
            "https://tver.jp/episodes/epc1hdugbk",
            &ExtractionContext::with_player_response(ep_json),
        )
        .unwrap();
    assert_eq!(info.id, "epc1hdugbk");
    assert_eq!(info.title, "神回だけ見せます！ #2 壮烈！");
    assert_eq!(info.channel.as_deref(), Some("日テレ"));
    assert_eq!(info.thumbnails.len(), 4);
    assert_eq!(info.formats.len(), 1);

    let series_json = r#"{
        "result": {
            "content": { "content": { "title": "名探偵コナン" } },
            "contents": [
                { "content": { "id": "ep1", "title": "第1話" } },
                { "content": { "id": "ep2", "title": "第2話" } }
            ]
        }
    }"#;
    let series = TVerIE
        .extract(
            "https://tver.jp/series/srtxft431v",
            &ExtractionContext::with_player_response(series_json),
        )
        .unwrap();
    assert_eq!(series.id, "srtxft431v");
    assert_eq!(series.title, "名探偵コナン");
    assert_eq!(
        series
            .extra
            .get("entries")
            .unwrap()
            .as_array()
            .unwrap()
            .len(),
        2
    );
}

#[test]
fn nhk_url_matching_and_extraction() {
    assert!(NhkVodIE.suitable("https://www3.nhk.or.jp/nhkworld/en/shows/2049165/"));
    assert!(
        NhkVodIE
            .suitable("https://www3.nhk.or.jp/nhkworld/en/shows/audio/livinginjapan-20240901-1/")
    );
    assert!(!NhkVodIE.suitable("https://www3.nhk.or.jp/nhkworld/en/shows/sumo/"));
    assert!(NhkVodProgramIE.suitable("https://www3.nhk.or.jp/nhkworld/en/shows/sumo/"));
    assert!(!NhkVodProgramIE.suitable("https://www3.nhk.or.jp/nhkworld/en/shows/2049165/"));
    assert!(
        NhkForSchoolBangumiIE
            .suitable("https://www2.nhk.or.jp/school/movie/bangumi.cgi?das_id=D0005150191_00000")
    );
    assert!(NhkRadioNewsPageIE.suitable("https://www.nhk.or.jp/radionews/"));

    let vod_json = r#"{
        "id": "2049165",
        "lang": "en",
        "title": "Choshi Electric Railway",
        "video_program": { "title": "Japan Railway Journal" },
        "description": "Train story",
        "video": { "url": "https://nhkworld.akamaihd.net/hls/2049165.m3u8", "duration": 1680, "published_at": "2025-09-28T10:38:00Z" },
        "categories": [{ "name": "Biz & Tech" }],
        "tags": [{ "name": "Trains" }]
    }"#;
    let vod = NhkVodIE
        .extract(
            "https://www3.nhk.or.jp/nhkworld/en/shows/2049165/",
            &ExtractionContext::with_player_response(vod_json),
        )
        .unwrap();
    assert_eq!(vod.id, "2049165-en");
    assert_eq!(vod.title, "Japan Railway Journal - Choshi Electric Railway");
    assert_eq!(vod.duration, Some(1680.0));

    let school_html = r#"
        <script>
        var r_version = "00003";
        var r_duration = "00:10:00";
        var r_upload = "2014-04-02T00:00:00Z";
        programObj.name = "にている かな";
        chapterTime.push('00:00:00');
        chapterTime.push('00:05:00');
        </script>
        <div class="cpTitle"><span>scene 1</span>Intro</div>
        <div class="cpTitle"><span>scene 2</span>Main</div>
    "#;
    let school = NhkForSchoolBangumiIE
        .extract(
            "https://www2.nhk.or.jp/school/movie/bangumi.cgi?das_id=D0005150191_00000",
            &ExtractionContext::with_webpage(school_html),
        )
        .unwrap();
    assert_eq!(school.id, "D0005150191_00003");
    assert_eq!(school.title, "にている かな");
    assert_eq!(school.chapters.len(), 2);
    assert_eq!(school.duration, Some(600.0));

    let news_json = r#"{
        "id": "18439M2W42_01",
        "title": "NHKラジオニュース",
        "episodes": [{ "id": "ep1", "title": "正午のニュース", "stream_url": "https://nhk.jp/news.m3u8" }]
    }"#;
    let news = NhkRadioNewsPageIE
        .extract(
            "https://www.nhk.or.jp/radionews/",
            &ExtractionContext::with_player_response(news_json),
        )
        .unwrap();
    assert_eq!(news.id, "18439M2W42_01");
    assert_eq!(
        news.extra.get("entries").unwrap().as_array().unwrap().len(),
        1
    );
}

#[test]
fn iqiyi_and_youku_url_matching_and_extraction() {
    assert!(IqiyiIE.suitable("http://www.iqiyi.com/v_19rrojlavg.html"));
    assert!(IqiyiIE.suitable("http://www.pps.tv/w_19rrbav0ph.html"));
    assert!(!IqiyiIE.suitable("https://www.iq.com/play/one-piece-episode-1000-1ma1i6ferf4"));
    assert!(IqIE.suitable("https://www.iq.com/play/one-piece-episode-1000-1ma1i6ferf4"));

    let tmts_json = r#"var tvInfoJs={"code":"A00000","data":{"vid":"9c1fb1","vn":"Test Video","duration":120,"vidl":[{"vd":4,"m3utx":"https://cache.m.iqiyi.com/720.m3u8"}]}}"#;
    let iqiyi_info = IqiyiIE
        .extract(
            "http://www.iqiyi.com/v_19rrojlavg.html",
            &ExtractionContext::with_player_response(tmts_json),
        )
        .unwrap();
    assert_eq!(iqiyi_info.id, "9c1fb1");
    assert_eq!(iqiyi_info.title, "Test Video");
    assert_eq!(iqiyi_info.formats[0].quality, Some(5.0));

    assert!(YoukuIE.suitable("https://v.youku.com/v_show/id_XNTA2NTA0MjA1Mg==.html"));
    assert!(YoukuIE.suitable("https://play.tudou.com/v_show/id_XNjAxNjI2OTU3Ng==.html?"));
    assert!(YoukuIE.suitable("youku:XOTUxMzg4NDMy"));
    assert!(YoukuShowIE.suitable("http://list.youku.com/show/id_zc7c670be07ff11e48b3f.html"));

    let ups_json = r#"{
        "data": {
            "video": { "title": "Youku Video", "seconds": 542.13, "username": "Uploader", "userid": 156688, "logo": "https://m.ykimg.com/logo.jpg", "tags": ["minecraft"] },
            "uploader": { "homepage": "https://www.youku.com/profile/index/?uid=156" },
            "stream": [
                { "stream_type": "mp4hd", "m3u8_url": "https://pl.youku.com/h3.m3u8", "size": 10000, "width": 1280, "height": 720 },
                { "stream_type": "mp4", "channel_type": "tail", "m3u8_url": "https://pl.youku.com/tail.m3u8" }
            ]
        }
    }"#;
    let youku_info = YoukuIE
        .extract(
            "https://v.youku.com/v_show/id_XNTA2NTA0MjA1Mg==.html",
            &ExtractionContext::with_player_response(ups_json),
        )
        .unwrap();
    assert_eq!(youku_info.id, "XNTA2NTA0MjA1Mg==");
    assert_eq!(youku_info.title, "Youku Video");
    assert_eq!(youku_info.formats.len(), 1);
    assert_eq!(youku_info.formats[0].format_id, "h3");
}

#[test]
fn naver_url_matching_and_extraction() {
    assert!(NaverIE.suitable("https://tv.naver.com/v/67838091"));
    assert!(NaverIE.suitable("http://m.tvcast.naver.com/embed/81652"));
    assert!(!NaverIE.suitable("https://tv.naver.com/l/127062"));
    assert!(NaverLiveIE.suitable("https://tv.naver.com/l/127062"));
    assert!(NaverNowIE.suitable("https://now.naver.com/s/12345"));
    assert!(NaverNowIE.suitable("https://now.naver.com/show/abc_1"));

    let vod_json = r#"{
        "meta": { "subject": "VOD Subject", "count": 999 },
        "clip": {
            "title": "뉴스 날씨",
            "description": "오늘 날씨",
            "firstExposureDatetime": "2025-01-08T14:50:53Z",
            "playTime": 69,
            "playCount": 1200,
            "likeItCount": 50,
            "channelName": "KBS뉴스",
            "channelId": "kbsnews",
            "thumbnailImageUrl": "https://phinf.pstatic.net/thumb.jpg"
        },
        "videos": {
            "list": [{ "source": "https://cdn.naver.com/720p.mp4", "encodingOption": { "name": "720P", "width": 1280, "height": 720 }, "bitrate": { "video": 2000, "audio": 128 }, "size": 5000000 }]
        },
        "captions": {
            "list": [{ "source": "https://cdn.naver.com/ko.vtt", "locale": "ko", "label": "Korean" }]
        }
    }"#;
    let vod = NaverIE
        .extract(
            "https://tv.naver.com/v/67838091",
            &ExtractionContext::with_player_response(vod_json),
        )
        .unwrap();
    assert_eq!(vod.id, "67838091");
    assert_eq!(vod.title, "뉴스 날씨");
    assert_eq!(vod.formats.len(), 1);
    assert!(vod.subtitles.contains_key("ko"));

    let live_json = r#"{
        "result": {
            "live": {
                "liveStatus": "OPENED",
                "title": "YTN 24",
                "channelName": "뉴스는 YTN",
                "channelId": "ytnnews24",
                "likeCount": 100
            },
            "playbackBody": "{\"media\":[{\"path\":\"https://live.naver.com/ytn.m3u8\"}]}"
        }
    }"#;
    let live = NaverLiveIE
        .extract(
            "https://tv.naver.com/l/127062",
            &ExtractionContext::with_player_response(live_json),
        )
        .unwrap();
    assert_eq!(live.id, "127062");
    assert_eq!(live.is_live, Some(true));
    assert_eq!(live.formats[0].url, "https://live.naver.com/ytn.m3u8");

    let now_json = r#"{
        "result": {
            "show": {
                "title": "NOW Show",
                "channelName": "NAVER NOW",
                "hlsUrl": "https://now.naver.com/live.m3u8"
            }
        }
    }"#;
    let now = NaverNowIE
        .extract(
            "https://now.naver.com/show/abc_1",
            &ExtractionContext::with_player_response(now_json),
        )
        .unwrap();
    assert_eq!(now.id, "abc_1");
    assert_eq!(now.title, "NOW Show");
    assert_eq!(now.formats[0].url, "https://now.naver.com/live.m3u8");
}
