use ytdlp_ext_streaming::{
    BandcampAlbumIE, BandcampIE, BandcampUserIE, BandcampWeeklyIE, DailymotionIE,
    DailymotionPlaylistIE, DailymotionUserIE, KickClipIE, KickIE, KickVODIE, RumbleChannelIE,
    RumbleEmbedIE, RumbleIE, SoundcloudIE, SoundcloudSetIE, SoundcloudTrackStationIE,
    SoundcloudUserIE, TwitchClipsIE, TwitchCollectionIE, TwitchStreamIE, TwitchVideosIE,
    TwitchVodIE, VimeoAlbumIE, VimeoChannelIE, VimeoIE, VimeoOndemandIE, VimeoUserIE,
    all_extractors,
};
use ytdlp_extractors::{ExtractionContext, InfoExtractor};

#[test]
fn registry_contains_all_27_extractors() {
    let extractors = all_extractors();
    assert_eq!(extractors.len(), 27);
}

#[test]
fn twitch_url_matching_and_exclusions() {
    assert!(TwitchVodIE.suitable("https://www.twitch.tv/videos/6528877"));
    assert!(TwitchVodIE.suitable("http://www.twitch.tv/riotgames/v/6528877?t=5m10s"));
    assert!(TwitchVodIE.suitable("https://player.twitch.tv/?video=480452374"));
    assert_eq!(
        TwitchVodIE::extract_id("https://www.twitch.tv/northernlion/video/291940395"),
        Some("291940395".to_owned())
    );
    assert!(!TwitchVodIE.suitable("https://www.twitch.tv/monstercat"));

    assert!(TwitchStreamIE.suitable("https://www.twitch.tv/monstercat"));
    assert!(TwitchStreamIE.suitable("https://player.twitch.tv/?channel=lotsofs"));
    assert!(!TwitchStreamIE.suitable("https://www.twitch.tv/videos/6528877"));
    assert!(
        !TwitchStreamIE.suitable("https://www.twitch.tv/xqc/clip/CulturedAmazingKuduDatSheffy")
    );
    assert!(!TwitchStreamIE.suitable("https://www.twitch.tv/collections/abc123"));
    assert!(!TwitchStreamIE.suitable("https://www.twitch.tv/monstercat/videos"));

    assert!(TwitchClipsIE.suitable("https://clips.twitch.tv/FaintLightGullWholeWheat"));
    assert!(
        TwitchClipsIE.suitable("https://www.twitch.tv/xqc/clip/CulturedAmazingKuduDatSheffy-TiZ")
    );
    assert!(
        TwitchClipsIE
            .suitable("https://clips.twitch.tv/embed?clip=InquisitiveBreakableYogurtJebaited")
    );
    assert!(!TwitchClipsIE.suitable("https://www.twitch.tv/monstercat"));

    assert!(TwitchCollectionIE.suitable("https://www.twitch.tv/collections/12345abc"));
    assert!(TwitchVideosIE.suitable("https://www.twitch.tv/monstercat/videos"));
    assert!(!TwitchVideosIE.suitable("https://www.twitch.tv/monstercat/videos?filter=clips"));
}

#[test]
fn twitch_fixture_extraction() {
    let vod_json = r#"{
        "data": {
            "video": {
                "id": "6528877",
                "title": "LCK Summer Split - Week 6 Day 1",
                "description": "VOD desc",
                "lengthSeconds": 17208,
                "publishedAt": "2015-06-24T07:42:14Z",
                "viewCount": 42000,
                "previewThumbnailURL": "https://static-cdn.jtvnw.net/cf_vods/thumb.jpg",
                "broadcastType": "ARCHIVE",
                "owner": { "displayName": "Riot Games", "login": "riotgames" },
                "game": { "displayName": "League of Legends" },
                "playback_url": "https://usher.ttvnw.net/vod/6528877.m3u8"
            }
        }
    }"#;
    let info = TwitchVodIE
        .extract(
            "https://www.twitch.tv/videos/6528877",
            &ExtractionContext::with_player_response(vod_json),
        )
        .expect("vod extraction");
    assert_eq!(info.id, "v6528877");
    assert_eq!(info.title, "LCK Summer Split - Week 6 Day 1");
    assert_eq!(info.uploader.as_deref(), Some("Riot Games"));
    assert_eq!(info.upload_date.as_deref(), Some("20150624"));
    assert_eq!(info.chapters.len(), 1);
    assert_eq!(info.formats.len(), 1);

    let clip_json = r#"{
        "data": {
            "clip": {
                "id": "396245304",
                "title": "EA Play 2016",
                "durationSeconds": 32,
                "viewCount": 1234,
                "createdAt": "2016-06-12T21:36:33Z",
                "playbackAccessToken": { "signature": "sig1", "value": "tok1" },
                "broadcaster": { "displayName": "EA", "id": "25163635", "isPartner": false },
                "curator": { "displayName": "stereotype_", "id": "43566419" },
                "game": { "displayName": "Just Chatting" },
                "assets": [{
                    "thumbnailURL": "https://clips-media-assets2.twitch.tv/thumb.jpg",
                    "videoQualities": [
                        { "quality": "1080", "frameRate": 60, "sourceURL": "https://clips.example/1080.mp4" }
                    ]
                }]
            }
        }
    }"#;
    let clip = TwitchClipsIE
        .extract(
            "https://clips.twitch.tv/FaintLightGullWholeWheat",
            &ExtractionContext::with_player_response(clip_json),
        )
        .expect("clip extraction");
    assert_eq!(clip.id, "396245304");
    assert_eq!(clip.formats[0].height, Some(1080));
    assert!(clip.formats[0].url.contains("sig=sig1&token=tok1"));
    assert_eq!(clip.categories, vec!["Just Chatting"]);
}

#[test]
fn vimeo_url_matching_and_fixture_extraction() {
    assert!(VimeoIE.suitable("https://vimeo.com/56015672"));
    assert!(VimeoIE.suitable("https://player.vimeo.com/video/54469442"));
    assert!(VimeoIE.suitable("https://vimeo.com/channels/tributes/6213729"));
    assert!(!VimeoIE.suitable("https://vimeo.com/channels/tributes"));
    assert!(VimeoChannelIE.suitable("https://vimeo.com/channels/tributes"));
    assert!(VimeoAlbumIE.suitable("https://vimeo.com/showcase/3253534"));
    assert!(VimeoOndemandIE.suitable("https://vimeo.com/ondemand/myfilm"));
    assert!(VimeoUserIE.suitable("https://vimeo.com/businessofsoftware/videos"));
    assert!(!VimeoUserIE.suitable("https://vimeo.com/56015672"));
    assert!(!VimeoUserIE.suitable("https://vimeo.com/watchlater"));

    let config_json = r#"{
        "video": {
            "id": 54469442,
            "title": "Building the minimum Badass User",
            "duration": 3610,
            "owner": { "name": "Business of Software", "url": "https://vimeo.com/businessofsoftware" },
            "thumbs": { "640": "https://i.vimeocdn.com/video/123_640.jpg" }
        },
        "request": {
            "files": {
                "progressive": [
                    { "url": "https://vod.vimeo.com/54469442_720.mp4", "quality": "720p", "width": 1280, "height": 720, "fps": 30 }
                ],
                "hls": { "cdns": { "akfire_interconnect_quic": { "url": "https://vod.vimeo.com/master.m3u8" } } }
            },
            "text_tracks": [
                { "url": "https://vod.vimeo.com/en.vtt", "lang": "en", "label": "English" }
            ]
        }
    }"#;
    let info = VimeoIE
        .extract(
            "https://player.vimeo.com/video/54469442",
            &ExtractionContext::with_player_response(config_json),
        )
        .expect("vimeo extraction");
    assert_eq!(info.id, "54469442");
    assert_eq!(info.formats.len(), 2);
    assert!(info.subtitles.contains_key("en"));
    assert_eq!(info.thumbnails.len(), 1);
}

#[test]
fn dailymotion_url_matching_and_fixture_extraction() {
    assert!(DailymotionIE.suitable("https://www.dailymotion.com/video/x5kesuj_review"));
    assert!(DailymotionIE.suitable("https://dai.ly/x94cnnk"));
    assert!(DailymotionIE.suitable("https://geo.dailymotion.com/player.html?video=x89eyek"));
    assert!(!DailymotionIE.suitable("https://geo.dailymotion.com/player.html?playlist=x7wdsj"));
    assert!(DailymotionPlaylistIE.suitable("https://www.dailymotion.com/playlist/x7wdsj"));
    assert!(DailymotionUserIE.suitable("https://www.dailymotion.com/IGN"));
    assert!(!DailymotionUserIE.suitable("https://www.dailymotion.com/video/x5kesuj"));

    let dm_json = r#"{
        "id": "x5kesuj",
        "title": "Office Christmas Party Review",
        "duration": 187,
        "created_time": 1493651285,
        "explicit": false,
        "tags": ["movie", "review"],
        "owner": { "screenname": "Deadline", "id": "x1xm8ri" },
        "posters": { "720": "https://s1.dmcdn.net/v/poster720.jpg" },
        "qualities": {
            "720": [
                { "type": "video/mp4", "url": "https://proxy.dmcdn.net/H264-1280x720/video.mp4" }
            ],
            "auto": [
                { "type": "application/x-mpegURL", "url": "https://www.dailymotion.com/cdn/manifest/video/x5kesuj.m3u8" }
            ]
        },
        "subtitles": {
            "data": {
                "en": { "label": "English", "urls": ["https://static.dmcdn.net/sub_en.srt"] }
            }
        }
    }"#;
    let info = DailymotionIE
        .extract(
            "https://www.dailymotion.com/video/x5kesuj",
            &ExtractionContext::with_player_response(dm_json),
        )
        .expect("dailymotion extraction");
    assert_eq!(info.id, "x5kesuj");
    assert_eq!(info.formats.len(), 2);
    assert_eq!(info.upload_date.as_deref(), Some("20170501"));
    assert!(info.subtitles.contains_key("en"));
}

#[test]
fn soundcloud_url_matching_and_fixture_extraction() {
    assert!(SoundcloudIE.suitable("https://soundcloud.com/ethmusic/lostin-powers-she-so-heavy"));
    assert!(
        SoundcloudIE.suitable("https://api.soundcloud.com/tracks/123998367?secret_token=s-8Pjrp")
    );
    assert!(!SoundcloudIE.suitable("https://soundcloud.com/ethmusic/sets/my-set"));
    assert!(SoundcloudSetIE.suitable("https://soundcloud.com/ethmusic/sets/my-set"));
    assert!(SoundcloudUserIE.suitable("https://soundcloud.com/ethmusic/tracks"));
    assert!(SoundcloudTrackStationIE.suitable("https://soundcloud.com/stations/track/artist/song"));

    let sc_json = r#"{
        "id": 62986583,
        "title": "Lostin Powers - She so Heavy",
        "duration": 143206,
        "created_at": "2012-10-11T02:36:38Z",
        "playback_count": 5000,
        "likes_count": 200,
        "genre": "Electronic",
        "artwork_url": "https://i1.sndcdn.com/artworks-0000319-large.jpg",
        "user": { "id": 1571244, "username": "E.T. Music", "permalink_url": "https://soundcloud.com/ethmusic" },
        "media": {
            "transcodings": [
                {
                    "url": "https://api-v2.soundcloud.com/media/1/stream/hls",
                    "preset": "mp3_0_1",
                    "format": { "protocol": "hls", "mime_type": "audio/mpeg" }
                },
                {
                    "url": "https://api-v2.soundcloud.com/media/1/stream/progressive",
                    "preset": "aac_256k",
                    "quality": "hq",
                    "format": { "protocol": "progressive", "mime_type": "audio/mp4" }
                }
            ]
        }
    }"#;
    let info = SoundcloudIE
        .extract(
            "https://soundcloud.com/ethmusic/lostin-powers-she-so-heavy",
            &ExtractionContext::with_player_response(sc_json),
        )
        .expect("soundcloud extraction");
    assert_eq!(info.id, "62986583");
    assert_eq!(info.formats.len(), 2);
    assert_eq!(info.thumbnails.len(), 10);
    assert!((info.duration.unwrap_or(0.0) - 143.206).abs() < 0.001);
}

#[test]
fn bandcamp_url_matching_and_fixture_extraction() {
    assert!(BandcampIE.suitable("https://benprunty.bandcamp.com/track/lanius-battle"));
    assert!(!BandcampIE.suitable("https://benprunty.bandcamp.com/album/ftl"));
    assert!(BandcampAlbumIE.suitable("https://benprunty.bandcamp.com/album/ftl"));
    assert!(BandcampWeeklyIE.suitable("https://bandcamp.com/radio?show=123"));
    assert!(BandcampUserIE.suitable("https://benprunty.bandcamp.com/music"));
    assert!(!BandcampUserIE.suitable("https://www.bandcamp.com/"));

    let bc_html = r#"<html><div data-tralbum='{"id":2650410135,"art_id":1721150828,"current":{"title":"FTL OST","artist":"Ben Prunty","publish_date":"2014-04-03T07:01:31Z"},"trackinfo":[{"track_id":2650410135,"title":"Lanius (Battle)","duration":260.877,"file":{"mp3-128":"https://t4.bcbits.com/stream/abc/mp3-128/1"}}]}'></div></html>"#;
    let info = BandcampIE
        .extract(
            "https://benprunty.bandcamp.com/track/lanius-battle",
            &ExtractionContext::with_webpage(bc_html),
        )
        .expect("bandcamp extraction");
    assert_eq!(info.id, "2650410135");
    assert_eq!(info.title, "Ben Prunty - Lanius (Battle)");
    assert_eq!(info.formats.len(), 1);
    assert_eq!(info.formats[0].abr, Some(128.0));
}

#[test]
fn rumble_url_matching_and_fixture_extraction() {
    assert!(RumbleEmbedIE.suitable("https://rumble.com/embed/v5pv5f"));
    assert!(RumbleEmbedIE.suitable("https://rumble.com/embed/ufe9n.v5pv5f"));
    assert!(RumbleIE.suitable("https://rumble.com/vdmum1-moose-the-dog.html"));
    assert!(!RumbleIE.suitable("https://rumble.com/videos?page=2"));
    assert!(RumbleChannelIE.suitable("https://rumble.com/c/WMAR"));
    assert!(RumbleChannelIE.suitable("https://rumble.com/user/BLCKBX"));

    let rumble_json = r#"{
        "title": "WMAR 2 News",
        "duration": 234,
        "fps": 30,
        "live": 0,
        "pubDate": "2019-10-20T22:52:48+00:00",
        "author": { "name": "WMAR", "url": "https://rumble.com/c/WMAR" },
        "i": "https://sp.rmbl.ws/thumb.jpg",
        "ua": {
            "mp4": {
                "720": { "url": "https://1a-1791.com/video/720.mp4", "meta": { "w": 1280, "h": 720, "bitrate": 1500 } }
            }
        },
        "cc": {
            "en": { "path": "https://1a-1791.com/sub.vtt", "language": "English" }
        }
    }"#;
    let info = RumbleEmbedIE
        .extract(
            "https://rumble.com/embed/v5pv5f",
            &ExtractionContext::with_player_response(rumble_json),
        )
        .expect("rumble extraction");
    assert_eq!(info.id, "v5pv5f");
    assert_eq!(info.formats.len(), 1);
    assert_eq!(info.formats[0].height, Some(720));
    assert!(info.subtitles.contains_key("en"));
}

#[test]
fn kick_url_matching_and_fixture_extraction() {
    assert!(KickIE.suitable("https://kick.com/coringa"));
    assert!(!KickIE.suitable("https://kick.com/categories"));
    assert!(!KickIE.suitable("https://kick.com/xqc/videos/01a0251f-ef48-702d-9289-d66922da0e84"));
    assert!(KickVODIE.suitable("https://kick.com/xqc/videos/01a0251f-ef48-702d-9289-d66922da0e84"));
    assert!(KickClipIE.suitable("https://kick.com/mxddy?clip=clip_01GYXVB5Y8PWAPWCWMSBCFB05X"));
    assert!(KickClipIE.suitable("https://kick.com/spreen/clips/clip_01J8RGZRKHXHXXKJEHGRM932A5"));

    let kick_live_json = r#"{
        "id": 4124791,
        "verified": true,
        "playback_url": "https://fa723fc1b171.us-west-2.playback.live-video.net/api/video/v1/live.m3u8",
        "user": { "username": "Coringa", "bio": "Streamer" },
        "livestream": {
            "id": 123735729,
            "session_title": "Live Stream!",
            "created_at": "2024-05-01T18:00:00Z",
            "viewer_count": 15000,
            "categories": [{ "name": "Just Chatting" }],
            "tags": ["PT-BR"],
            "thumbnail": { "url": "https://images.kick.com/thumb.jpg" }
        }
    }"#;
    let live = KickIE
        .extract(
            "https://kick.com/coringa",
            &ExtractionContext::with_player_response(kick_live_json),
        )
        .expect("kick live extraction");
    assert_eq!(live.id, "123735729");
    assert_eq!(live.is_live, Some(true));
    assert_eq!(live.categories, vec!["Just Chatting"]);

    let kick_clip_json = r#"{
        "clip": {
            "title": "Maddy detains Abd D:",
            "duration": 35,
            "created_at": "2023-04-26T03:57:33Z",
            "views_count": 900,
            "likes_count": 42,
            "playback_url": "https://clips.kick.com/clip_01GYXVB5Y8PWAPWCWMSBCFB05X/playlist.m3u8",
            "thumbnail_url": "https://clips.kick.com/thumb.jpg",
            "category": { "name": "VALORANT" },
            "channel": { "id": 133789, "username": "Mxddy", "slug": "mxddy" }
        }
    }"#;
    let clip = KickClipIE
        .extract(
            "https://kick.com/mxddy?clip=clip_01GYXVB5Y8PWAPWCWMSBCFB05X",
            &ExtractionContext::with_player_response(kick_clip_json),
        )
        .expect("kick clip extraction");
    assert_eq!(clip.id, "clip_01GYXVB5Y8PWAPWCWMSBCFB05X");
    assert_eq!(clip.formats[0].protocol.as_deref(), Some("m3u8_native"));
    assert_eq!(clip.like_count, Some(42));
}
