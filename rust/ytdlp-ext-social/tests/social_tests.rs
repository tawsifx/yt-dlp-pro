use std::collections::HashSet;

use ytdlp_ext_social::{
    FacebookIe, FacebookPluginsVideoIe, FacebookReelIe, InstagramIe, InstagramStoryIe,
    InstagramUserIe, RedditIe, TikTokIe, TikTokLiveIe, TikTokSoundIe, TikTokUserIe, TikTokVmIe,
    TwitterAmplifyIe, TwitterBroadcastIe, TwitterCardIe, TwitterIe, TwitterSpacesIe,
    all_extractors,
};
use ytdlp_extractors::{ExtractionContext, InfoExtractor};

#[test]
fn all_extractors_count_and_unique_keys() {
    let extractors = all_extractors();
    assert_eq!(extractors.len(), 17);
    let keys: HashSet<&str> = extractors.iter().map(|e| e.ie_key()).collect();
    assert_eq!(keys.len(), 17);
}

#[test]
fn twitter_url_matching() {
    let tw = TwitterIe::new();
    assert!(tw.suitable("https://twitter.com/freethenipple/status/643211948184596480"));
    assert!(tw.suitable("https://x.com/i/web/status/1234567890123456789/video/1"));
    assert!(tw.suitable("https://mobile.twitter.com/statuses/657991469417025536"));
    assert!(!tw.suitable("https://twitter.com/i/spaces/1OwxWwQOPlNxQ"));
    assert!(!tw.suitable("https://example.com/status/123"));

    assert_eq!(
        TwitterIe::extract_id("https://x.com/user/status/987654321/video/2"),
        Some(("987654321".to_owned(), Some(2)))
    );

    let card = TwitterCardIe::new();
    assert!(card.suitable("https://twitter.com/i/cards/tfw/v1/560070183650213889"));
    assert!(card.suitable("https://x.com/i/videos/tweet/560070183650213889"));
    assert!(!card.suitable("https://x.com/user/status/560070183650213889"));

    let amp = TwitterAmplifyIe::new();
    assert!(amp.suitable("https://amp.twimg.com/v/0ba0c3c7-0af3-4c0a-bed5-7efd1ffa2951"));
    assert!(!amp.suitable("https://amp.twimg.com/v/not-a-uuid"));

    let bc = TwitterBroadcastIe::new();
    assert!(bc.suitable("https://x.com/i/broadcasts/1yNGaQLWpejGj"));
    assert!(!bc.suitable("https://x.com/i/spaces/1OwxWwQOPlNxQ"));

    let sp = TwitterSpacesIe::new();
    assert!(sp.suitable("https://twitter.com/i/spaces/1OwxWwQOPlNxQ"));
    assert!(!sp.suitable("https://twitter.com/i/spaces/short"));
}

#[test]
fn tiktok_url_matching() {
    let tt = TikTokIe::new();
    assert!(tt.suitable("https://www.tiktok.com/@leenabhushan/video/6748451240264420610"));
    assert!(tt.suitable("https://www.tiktokv.com/share/video/6748451240264420610"));
    assert!(tt.suitable("https://www.tiktok.com/embed/6748451240264420610"));
    assert!(!tt.suitable("https://www.tiktok.com/@leenabhushan"));

    let user = TikTokUserIe::new();
    assert!(user.suitable("https://www.tiktok.com/@leenabhushan"));
    assert!(user.suitable("tiktokuser:MS4wLjABAAAA123"));
    assert!(!user.suitable("https://www.tiktok.com/@leenabhushan/video/6748451240264420610"));

    let sound = TikTokSoundIe::new();
    assert!(
        sound.suitable("https://www.tiktok.com/music/Build-a-Btch-6956990112127585029?lang=en")
    );
    assert!(!sound.suitable("https://www.tiktok.com/music/invalid"));

    let vm = TikTokVmIe::new();
    assert!(vm.suitable("https://vm.tiktok.com/ZMe123456/"));
    assert!(vm.suitable("https://vt.tiktok.com/ZSe123456/"));
    assert!(vm.suitable("https://www.tiktok.com/t/ZTd123456/"));
    assert!(!vm.suitable("https://www.tiktok.com/@user/video/123"));

    let live = TikTokLiveIe::new();
    assert!(live.suitable("https://www.tiktok.com/@weathernewslive/live"));
    assert!(live.suitable("https://m.tiktok.com/share/live/7209423610325322522"));
    assert!(!live.suitable("https://www.tiktok.com/@weathernewslive"));
}

#[test]
fn instagram_url_matching() {
    let ig = InstagramIe::new();
    assert!(ig.suitable("https://instagram.com/p/aye83DjauH/?foo=bar#abc"));
    assert!(ig.suitable("https://www.instagram.com/reel/Chunk8-jurw/"));
    assert!(ig.suitable("https://www.instagram.com/tv/C123456/"));
    assert!(!ig.suitable("https://www.instagram.com/reels/audio/12345/"));
    assert!(!ig.suitable("https://www.instagram.com/share/reel/12345/"));

    let user = InstagramUserIe::new();
    assert!(user.suitable("https://www.instagram.com/natgeo/"));
    assert!(!user.suitable("https://www.instagram.com/p/aye83DjauH/"));
    assert!(!user.suitable("https://www.instagram.com/explore/"));

    let story = InstagramStoryIe::new();
    assert!(story.suitable("https://www.instagram.com/stories/highlights/18090946048123978/"));
    assert!(story.suitable("https://www.instagram.com/stories/fruits_zipper/3570766765028588805/"));
    assert!(story.suitable("https://www.instagram.com/stories/fruits_zipper"));
    assert!(!story.suitable("https://www.instagram.com/stories/highlights/"));
}

#[test]
fn reddit_and_facebook_url_matching() {
    let rd = RedditIe::new();
    assert!(
        rd.suitable("https://www.reddit.com/r/videos/comments/6rrwyj/that_small_heart_attack/")
    );
    assert!(rd.suitable("https://old.reddit.com/r/aww/comments/90bu6w/heat_index/"));
    assert!(rd.suitable("https://www.reddit.com/comments/124pp33"));
    assert!(rd.suitable("https://www.redditmedia.com/r/serbia/comments/pu9wbx/test/"));
    assert!(!rd.suitable("https://www.reddit.com/r/videos/"));

    let fb = FacebookIe::new();
    assert!(fb.suitable("https://www.facebook.com/radiokicksfm/videos/3676516585958356/"));
    assert!(fb.suitable("https://www.facebook.com/video.php?v=637842556329505&fref=nf"));
    assert!(fb.suitable("https://www.facebook.com/watch/?v=123456789"));
    assert!(fb.suitable("facebook:637842556329505"));
    assert!(!fb.suitable("https://www.facebook.com/reel/1195289147628387"));

    let fbp = FacebookPluginsVideoIe::new();
    assert!(fbp.suitable("https://www.facebook.com/plugins/video.php?href=https%3A%2F%2Fwww.facebook.com%2Fgov.sg%2Fvideos%2F10154383743583686%2F"));
    assert!(!fbp.suitable("https://www.facebook.com/watch/?v=123"));

    let fbr = FacebookReelIe::new();
    assert!(fbr.suitable("https://www.facebook.com/reel/1195289147628387"));
    assert!(!fbr.suitable("https://www.facebook.com/videos/1195289147628387"));
}

#[test]
fn parse_twitter_graphql_and_spaces_and_broadcast_and_amplify() {
    let tw = TwitterIe::new();
    let gql_json = r#"{
        "data": {
            "tweetResult": {
                "result": {
                    "views": {"count": "12345"},
                    "core": {
                        "user_results": {
                            "result": {
                                "rest_id": "549749560",
                                "legacy": {
                                    "name": "FREE THE NIPPLE",
                                    "screen_name": "freethenipple"
                                }
                            }
                        }
                    },
                    "legacy": {
                        "full_text": "FTN supporters on Hollywood Blvd today! https://t.co/c7jHH749xJ",
                        "created_at": "Sun Sep 13 23:57:33 +0000 2015",
                        "favorite_count": 42,
                        "retweet_count": 10,
                        "reply_count": 3,
                        "possibly_sensitive": true,
                        "entities": {"hashtags": [{"text": "FTN"}]},
                        "extended_entities": {
                            "media": [{
                                "id_str": "643211870443208704",
                                "media_url_https": "https://pbs.twimg.com/ext_tw_video_thumb/643211870443208704/pu/img/abc.jpg",
                                "sizes": {"large": {"w": 1280, "h": 720}},
                                "original_info": {"width": 1280, "height": 720},
                                "video_info": {
                                    "duration_millis": 12922,
                                    "variants": [
                                        {"bitrate": 2176000, "url": "https://video.twimg.com/ext_tw_video/643211870443208704/pu/vid/1280x720/clip.mp4"},
                                        {"content_type": "application/x-mpegURL", "url": "https://video.twimg.com/ext_tw_video/643211870443208704/pu/pl/clip.m3u8"}
                                    ]
                                }
                            }]
                        }
                    }
                }
            }
        }
    }"#;
    let info = tw
        .extract(
            "https://twitter.com/freethenipple/status/643211948184596480",
            &ExtractionContext::with_player_response(gql_json),
        )
        .expect("twitter graphql extract");
    assert_eq!(info.id, "643211870443208704");
    assert_eq!(info.uploader.as_deref(), Some("FREE THE NIPPLE"));
    assert_eq!(info.uploader_id.as_deref(), Some("freethenipple"));
    assert_eq!(info.upload_date.as_deref(), Some("20150913"));
    assert_eq!(info.view_count, Some(12345));
    assert_eq!(info.like_count, Some(42));
    assert_eq!(info.tags, vec!["FTN"]);
    assert_eq!(info.formats.len(), 2);
    assert_eq!(info.formats[0].width, Some(1280));
    assert_eq!(info.formats[0].height, Some(720));
    assert_eq!(info.formats[0].tbr, Some(2176.0));
    assert_eq!(info.formats[1].protocol.as_deref(), Some("m3u8_native"));

    // Broadcast
    let bc = TwitterBroadcastIe::new();
    let bc_json = r#"{
        "data": {
            "broadcast": {
                "broadcast_id": "1yNGaQLWpejGj",
                "state": "ENDED",
                "available_for_replay": true,
                "status": "Starship Flight Test",
                "start_time": 1681994486000,
                "user_results": {"result": {"legacy": {"name": "SpaceX", "screen_name": "SpaceX"}}}
            }
        },
        "stream": {"source": {"noRedirectPlaybackUrl": "https://prod.video.pscp.tv/playlist.m3u8"}}
    }"#;
    let bc_info = bc
        .extract(
            "https://x.com/i/broadcasts/1yNGaQLWpejGj",
            &ExtractionContext::with_player_response(bc_json),
        )
        .expect("broadcast extract");
    assert_eq!(bc_info.live_status.as_deref(), Some("was_live"));
    assert_eq!(bc_info.formats[0].protocol.as_deref(), Some("m3u8_native"));

    // Spaces
    let sp = TwitterSpacesIe::new();
    let sp_json = r#"{
        "data": {
            "audioSpace": {
                "metadata": {
                    "title": "EV Charging Discussion",
                    "state": "Ended",
                    "created_at": 1686254250000,
                    "creator_results": {"result": {"legacy": {"name": "Mary Barra", "screen_name": "mtbarra"}}}
                }
            }
        },
        "stream": {"source": {"location": "https://prod-fastly.pscp.tv/audio-space/playlist.m3u8"}}
    }"#;
    let sp_info = sp
        .extract(
            "https://twitter.com/i/spaces/1OwxWwQOPlNxQ",
            &ExtractionContext::with_player_response(sp_json),
        )
        .expect("spaces extract");
    assert_eq!(sp_info.ext.as_deref(), Some("m4a"));
    assert_eq!(sp_info.formats[0].vcodec.as_deref(), Some("none"));

    // Amplify VMAP
    let amp = TwitterAmplifyIe::new();
    let vmap = r#"
        <meta name="twitter:image:src" content="https://pbs.twimg.com/thumb.jpg">
        <meta name="twitter:player:width" content="640">
        <meta name="twitter:player:height" content="360">
        <VMAP xmlns:tw="http://twitter.com/schema/videoVMapV2.xsd">
            <tw:videoVariant url="https://video.twimg.com/amplify_video/1/vid/640x360/a.mp4" bit_rate="832000"/>
        </VMAP>
    "#;
    let amp_info = amp
        .extract(
            "https://amp.twimg.com/v/0ba0c3c7-0af3-4c0a-bed5-7efd1ffa2951",
            &ExtractionContext::with_webpage(vmap),
        )
        .expect("amplify extract");
    assert_eq!(amp_info.formats[0].width, Some(640));
    assert_eq!(amp_info.formats[0].tbr, Some(832.0));
}

#[test]
fn parse_tiktok_html_and_live() {
    let tt = TikTokIe::new();
    let html = r##"<html><head></head><body>
        <script id="__UNIVERSAL_DATA_FOR_REHYDRATION__" type="application/json">{
            "__DEFAULT_SCOPE__": {
                "webapp.video-detail": {
                    "itemInfo": {
                        "itemStruct": {
                            "id": "6748451240264420610",
                            "desc": "#jassmanak #lehanga #leenabhushan",
                            "createTime": 1571246252,
                            "author": {
                                "id": "6691488002098119685",
                                "uniqueId": "leenabhushan",
                                "nickname": "Leena",
                                "secUid": "MS4wLjABAAAA_Eb4t"
                            },
                            "video": {
                                "duration": 13,
                                "width": 576,
                                "height": 1024,
                                "cover": "//p16.tiktokcdn.com/cover.jpg",
                                "bitrateInfo": [{
                                    "Bitrate": 800000,
                                    "CodecType": "h264",
                                    "PlayAddr": {
                                        "Width": 576,
                                        "Height": 1024,
                                        "DataSize": 1300000,
                                        "UrlList": ["https://v16.tiktokcdn.com/video.mp4"]
                                    }
                                }],
                                "subtitleInfos": [{
                                    "LanguageCodeName": "eng-US",
                                    "Format": "webvtt",
                                    "Url": "https://v16.tiktokcdn.com/sub.vtt"
                                }]
                            },
                            "music": {
                                "playUrl": "https://sf16.tiktokcdn.com/audio.mp3"
                            },
                            "stats": {
                                "playCount": 100000,
                                "diggCount": 5000,
                                "shareCount": 200,
                                "commentCount": 50
                            }
                        }
                    }
                }
            }
        }</script>
    </body></html>"##;

    let info = tt
        .extract(
            "https://www.tiktok.com/@leenabhushan/video/6748451240264420610",
            &ExtractionContext::with_webpage(html),
        )
        .expect("tiktok html extract");
    assert_eq!(info.id, "6748451240264420610");
    assert_eq!(info.uploader.as_deref(), Some("leenabhushan"));
    assert_eq!(info.duration, Some(13.0));
    assert_eq!(info.view_count, Some(100000));
    assert_eq!(info.formats.len(), 2);
    assert_eq!(info.formats[0].tbr, Some(800.0));
    assert_eq!(info.formats[1].vcodec.as_deref(), Some("none"));
    assert!(info.subtitles.contains_key("eng-US"));
    assert!(info.thumbnails[0].url.starts_with("https://"));

    // TikTok Live
    let live = TikTokLiveIe::new();
    let live_json = r#"{
        "LiveRoom": {
            "liveRoomUserInfo": {
                "user": {"roomId": "7210809319192726273", "uniqueId": "weathernewslive", "id": "6621496731283095554"},
                "liveRoom": {
                    "status": 2,
                    "title": "Weather Live",
                    "stream_url": {"hls_pull_url": "https://pull.tiktokcdn.com/live.m3u8"}
                }
            }
        }
    }"#;
    let live_info = live
        .extract(
            "https://www.tiktok.com/@weathernewslive/live",
            &ExtractionContext::with_player_response(live_json),
        )
        .expect("tiktok live extract");
    assert_eq!(live_info.is_live, Some(true));
    assert_eq!(live_info.live_status.as_deref(), Some("is_live"));
    assert_eq!(
        live_info.formats[0].protocol.as_deref(),
        Some("m3u8_native")
    );
}

#[test]
fn parse_instagram_json_and_og_fallback_and_story() {
    let ig = InstagramIe::new();
    let api_json = r#"{
        "data": {
            "xdt_api__v1__media__shortcode__web_info": {
                "items": [{
                    "code": "Chunk8-jurw",
                    "taken_at": 1659000000,
                    "video_duration": 15.5,
                    "like_count": 999,
                    "comment_count": 25,
                    "caption": {"text": "Reel caption"},
                    "user": {"pk": "25025320", "username": "instagram", "full_name": "Instagram"},
                    "video_versions": [{"id": "101", "url": "https://scontent.cdninstagram.com/v/reel.mp4", "width": 720, "height": 1280}],
                    "image_versions2": {"candidates": [{"url": "https://scontent.cdninstagram.com/thumb.jpg", "width": 720, "height": 1280}]}
                }]
            }
        }
    }"#;
    let info = ig
        .extract(
            "https://www.instagram.com/reel/Chunk8-jurw/",
            &ExtractionContext::with_player_response(api_json),
        )
        .expect("instagram api extract");
    assert_eq!(info.id, "Chunk8-jurw");
    assert_eq!(info.title, "Video by instagram");
    assert_eq!(info.duration, Some(15.5));
    assert_eq!(info.formats[0].width, Some(720));

    // OG fallback
    let og_html = r#"
        <meta property="og:video" content="https://scontent.cdninstagram.com/og.mp4">
        <meta property="og:title" content="OG Video">
        <meta property="og:image" content="https://scontent.cdninstagram.com/og.jpg">
    "#;
    let og_info = ig
        .extract(
            "https://www.instagram.com/p/aye83DjauH/",
            &ExtractionContext::with_webpage(og_html),
        )
        .expect("instagram og extract");
    assert_eq!(og_info.title, "OG Video");
    assert_eq!(
        og_info.formats[0].url,
        "https://scontent.cdninstagram.com/og.mp4"
    );

    // Story
    let story = InstagramStoryIe::new();
    let story_json = r#"{
        "reels": {
            "highlight:18090946048123978": {
                "items": [{
                    "pk": "3570766765028588805",
                    "code": "DF123",
                    "user": {"username": "fruits_zipper", "pk": "999"},
                    "video_versions": [{"url": "https://scontent.cdninstagram.com/story.mp4", "width": 1080, "height": 1920}]
                }]
            }
        }
    }"#;
    let story_info = story
        .extract(
            "https://www.instagram.com/stories/highlights/18090946048123978/",
            &ExtractionContext::with_player_response(story_json),
        )
        .expect("instagram story extract");
    assert_eq!(story_info.id, "DF123");
    assert_eq!(story_info.formats[0].height, Some(1920));
}

#[test]
fn parse_reddit_video_and_errors() {
    let rd = RedditIe::new();
    let reddit_json = r#"[{
        "data": {
            "children": [{
                "data": {
                    "title": "That small heart attack.",
                    "selftext": "",
                    "author": "Antw87",
                    "subreddit": "videos",
                    "created_utc": 1501941939,
                    "ups": 1200,
                    "downs": 15,
                    "num_comments": 88,
                    "over_18": false,
                    "preview": {
                        "images": [{
                            "source": {"url": "https://preview.redd.it/thumb.jpg?auto=webp&amp;s=123", "width": 640, "height": 360}
                        }]
                    },
                    "secure_media": {
                        "reddit_video": {
                            "fallback_url": "https://v.redd.it/zv89llsvexdz/DASH_720.mp4?source=fallback",
                            "hls_url": "https://v.redd.it/zv89llsvexdz/HLSPlaylist.m3u8?a=1&amp;f=sd",
                            "dash_url": "https://v.redd.it/zv89llsvexdz/DASHPlaylist.mpd",
                            "height": 720,
                            "width": 1280,
                            "bitrate_kbps": 2400,
                            "duration": 12
                        }
                    }
                }
            }]
        }
    }]"#;

    let info = rd
        .extract(
            "https://www.reddit.com/r/videos/comments/6rrwyj/that_small_heart_attack/",
            &ExtractionContext::with_player_response(reddit_json),
        )
        .expect("reddit extract");
    assert_eq!(info.id, "zv89llsvexdz");
    assert_eq!(info.uploader.as_deref(), Some("Antw87"));
    assert_eq!(info.channel_id.as_deref(), Some("videos"));
    assert_eq!(info.duration, Some(12.0));
    assert_eq!(info.formats.len(), 3);
    assert_eq!(info.formats[0].format_id, "fallback");
    assert!(info.formats[1].url.contains("subsAll"));
    assert!(info.thumbnails[0].url.contains("&s=123"));
    assert!(info.subtitles.contains_key("en"));

    let err = rd
        .extract(
            "https://www.reddit.com/r/private/comments/abc123/",
            &ExtractionContext::with_player_response(r#"{"error": 403, "reason": "private"}"#),
        )
        .expect_err("expected 403 error");
    assert!(err.to_string().contains("403"));
}

#[test]
fn parse_facebook_sjs_and_reel() {
    let fb = FacebookIe::new();
    let html = r#"<html><body>
        <meta property="og:title" content="RADIO KICKS FM">
        <script type="application/json" data-sjs>{"__bbox":{"require":[["ScheduledServerJS","handle",null,[{"__typename":"Video","id":"3676516585958356","name":"dr Adam Przygoda","publish_time":1692346159,"playable_duration_in_ms":3133583,"owner":{"id":"100063551323670"},"thumbnailImage":{"uri":"https://scontent.fbcdn.net/thumb.jpg"},"videoDeliveryResponseFragment":{"videoDeliveryResponseResult":{"progressive_urls":[{"progressive_url":"https://video.fbcdn.net/hd.mp4","metadata":{"quality":"HD"}}],"hls_playlist_urls":[{"hls_playlist_url":"https://video.fbcdn.net/live.m3u8"}]}},"video_available_captions_locales":[{"locale":"en_US","localized_language":"English","captions_url":"https://video.fbcdn.net/sub.srt"}]}]]]}}</script>
    </body></html>"#;

    let info = fb
        .extract(
            "https://www.facebook.com/radiokicksfm/videos/3676516585958356/",
            &ExtractionContext::with_webpage(html),
        )
        .expect("facebook sjs extract");
    assert_eq!(info.id, "3676516585958356");
    assert_eq!(info.title, "dr Adam Przygoda");
    assert_eq!(info.uploader.as_deref(), Some("RADIO KICKS FM"));
    assert_eq!(info.duration, Some(3133.583));
    assert_eq!(info.formats.len(), 2);
    assert!(info.subtitles.contains_key("en_US"));

    let reel = FacebookReelIe::new();
    let reel_info = reel
        .extract(
            "https://www.facebook.com/reel/1195289147628387",
            &ExtractionContext::with_player_response(
                r#"{"id":"1195289147628387","browser_native_hd_url":"https://video.fbcdn.net/reel_hd.mp4"}"#,
            ),
        )
        .expect("facebook reel extract");
    assert_eq!(reel_info.id, "1195289147628387");
    assert_eq!(reel_info.formats[0].format_id, "hd");
}
