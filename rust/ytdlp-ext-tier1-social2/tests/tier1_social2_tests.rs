use std::collections::HashSet;

use serde_json::json;
use ytdlp_ext_tier1_social2::{
    BlueskyIe, ImgurAlbumIe, ImgurGalleryIe, ImgurIe, LinkedInEventsIe, LinkedInIe,
    LinkedInLearningCourseIe, LinkedInLearningIe, LoomFolderIe, LoomIe, NewgroundsIe,
    NewgroundsPlaylistIe, NewgroundsUserIe, PatreonCampaignIe, PatreonIe, PinterestCollectionIe,
    PinterestIe, TumblrIe, VidyardIe, all_extractors,
};
use ytdlp_extractors::{ExtractionContext, ExtractorError, InfoExtractor};

#[test]
fn registry_has_all_19_extractors_with_unique_keys() {
    let extractors = all_extractors();
    assert_eq!(extractors.len(), 19);
    let keys: HashSet<&'static str> = extractors.iter().map(|e| e.ie_key()).collect();
    assert_eq!(keys.len(), 19);
}

#[test]
fn patreon_url_matching() {
    let post = PatreonIe::new();
    assert!(post.suitable("https://www.patreon.com/posts/cool-episode-12345678"));
    assert!(post.suitable("https://www.patreon.com/creator/posts/99887766"));
    assert!(post.suitable("https://www.patreon.com/creation?hid=554433"));
    assert!(!post.suitable("https://www.patreon.com/dissonancepod/posts"));
    assert!(!post.suitable("https://example.com/posts/12345"));

    let campaign = PatreonCampaignIe::new();
    assert!(campaign.suitable("https://www.patreon.com/dissonancepod/"));
    assert!(campaign.suitable("https://www.patreon.com/m/4767637/posts"));
    assert!(campaign.suitable("https://www.patreon.com/api/campaigns/4243769/posts"));
    assert!(campaign.suitable("https://www.patreon.com/c/OgSog"));
    assert!(!campaign.suitable("https://www.patreon.com/posts/cool-episode-12345678"));
    assert!(!campaign.suitable("https://www.patreon.com/creation?hid=123"));
}

#[test]
fn patreon_post_and_campaign_parsing() {
    let post_payload = json!({
        "data": {
            "id": "12345678",
            "attributes": {
                "title": "  Bonus Episode 42  ",
                "content": "<p>Hello <b>Patrons</b>!</p>",
                "published_at": "2024-05-01T12:00:00Z",
                "like_count": 321,
                "comment_count": 45,
                "image": { "large_url": "https://c10.patreonusercontent.com/thumb.jpg" },
                "post_file": {
                    "name": "video",
                    "url": "https://stream.patreon.com/12345678/master.m3u8"
                }
            }
        },
        "included": [
            {
                "type": "user",
                "id": "87145",
                "attributes": { "full_name": "Creator Name", "url": "https://www.patreon.com/creator" }
            },
            {
                "type": "campaign",
                "id": "80642",
                "attributes": { "name": "Podcast Show", "url": "https://www.patreon.com/creator", "patron_count": 1500 }
            },
            {
                "type": "post_tag",
                "attributes": { "value": "bonus" }
            }
        ]
    });

    let ctx = ExtractionContext::with_webpage(post_payload.to_string());
    let info = PatreonIe::new()
        .extract("https://www.patreon.com/posts/12345678", &ctx)
        .unwrap();
    assert_eq!(info.id, "12345678");
    assert_eq!(info.title, "Bonus Episode 42");
    assert_eq!(info.description.as_deref(), Some("Hello Patrons !"));
    assert_eq!(info.uploader.as_deref(), Some("Creator Name"));
    assert_eq!(info.channel.as_deref(), Some("Podcast Show"));
    assert_eq!(info.upload_date.as_deref(), Some("20240501"));
    assert_eq!(info.like_count, Some(321));
    assert_eq!(info.tags, vec!["bonus"]);
    assert_eq!(info.formats.len(), 1);
    assert_eq!(info.formats[0].ext, "m3u8");
    assert_eq!(info.thumbnails.len(), 1);

    let campaign_payload = json!({
        "data": [
            { "id": "111", "attributes": { "patreon_url": "/posts/ep-1-111" } },
            { "id": "222", "attributes": { "patreon_url": "/posts/ep-2-222" } }
        ]
    });
    let c_ctx = ExtractionContext::with_webpage(campaign_payload.to_string());
    let c_info = PatreonCampaignIe::new()
        .extract("https://www.patreon.com/m/80642/posts", &c_ctx)
        .unwrap();
    assert_eq!(
        c_info.extra.get("_type").and_then(|v| v.as_str()),
        Some("playlist")
    );
    assert_eq!(
        c_info
            .extra
            .get("entries")
            .and_then(|v| v.as_array())
            .map(|a| a.len()),
        Some(2)
    );
}

#[test]
fn newgrounds_url_matching_and_parsing() {
    let ng = NewgroundsIe::new();
    assert!(ng.suitable("https://www.newgrounds.com/portal/view/715064"));
    assert!(ng.suitable("https://www.newgrounds.com/audio/listen/549479"));
    assert!(!ng.suitable("https://www.newgrounds.com/collection/cats"));

    let ng_pl = NewgroundsPlaylistIe::new();
    assert!(ng_pl.suitable("https://www.newgrounds.com/collection/cats"));
    assert!(ng_pl.suitable("http://www.newgrounds.com/audio/search/title/cats"));
    assert!(!ng_pl.suitable("https://burn7.newgrounds.com/audio"));

    let ng_user = NewgroundsUserIe::new();
    assert!(ng_user.suitable("https://burn7.newgrounds.com/audio"));
    assert!(ng_user.suitable("https://brian-beaton.newgrounds.com/movies"));
    assert!(!ng_user.suitable("https://www.newgrounds.com/portal/view/715064"));

    let html = r#"
        <html>
        <head>
            <title>Test Flash Movie</title>
            <meta property="og:image" content="https://picon.ngfiles.com/715000/flash_715064.png" />
            <meta itemprop="datePublished" content="2018-08-14T10:00:00Z" />
        </head>
        <body>
            <h2 class="rated-t">T</h2>
            <dt>Views</dt><dd>12,345</dd>
            <script>
                embedController([{"url":"https:\/\/uploads.ungrounded.net\/715000\/715064.mp4","filesize":1048576,"duration":95,}]);
            </script>
        </body>
        </html>
    "#;
    let info = ng
        .extract(
            "https://www.newgrounds.com/portal/view/715064",
            &ExtractionContext::with_webpage(html),
        )
        .unwrap();
    assert_eq!(info.id, "715064");
    assert_eq!(info.title, "Test Flash Movie");
    assert_eq!(info.view_count, Some(12345));
    assert_eq!(info.duration, Some(95.0));
    assert_eq!(info.upload_date.as_deref(), Some("20180814"));
    assert_eq!(info.formats[0].filesize, Some(1048576));
    assert_eq!(
        info.extra.get("age_limit").and_then(|v| v.as_u64()),
        Some(13)
    );

    let pl_html = r#"
        <title>Cats</title>
        <a class="item-portalsubmission" href="/portal/view/101">Cat 1</a>
        <a class="item-audiosubmission" href="/audio/listen/102">Cat 2</a>
        <a class="other" href="/portal/view/103">Ignored</a>
    "#;
    let pl_info = ng_pl
        .extract(
            "https://www.newgrounds.com/collection/cats",
            &ExtractionContext::with_webpage(pl_html),
        )
        .unwrap();
    assert_eq!(
        pl_info
            .extra
            .get("entries")
            .and_then(|v| v.as_array())
            .map(|a| a.len()),
        Some(2)
    );
}

#[test]
fn bluesky_url_matching_and_parsing() {
    let bsky = BlueskyIe::new();
    assert!(bsky.suitable("https://bsky.app/profile/blu3blue.bsky.social/post/3l4omssdl632g"));
    assert!(
        bsky.suitable("at://did:plc:pzdr5ylumf7vmvwasrpr5bf2/app.bsky.feed.post/3l4omssdl632g")
    );
    assert!(!bsky.suitable("https://bsky.app/profile/blu3blue.bsky.social"));

    let payload = json!({
        "thread": {
            "post": {
                "uri": "at://did:plc:abc123/app.bsky.feed.post/3l4omssdl632g",
                "author": {
                    "did": "did:plc:abc123",
                    "handle": "blu3blue.bsky.social",
                    "displayName": "Blu3Blu3"
                },
                "record": {
                    "text": "OMG WE HAVE VIDEOS NOW",
                    "video": {
                        "mimeType": "video/mp4",
                        "size": 524288,
                        "ref": { "$link": "bafyvidcid" }
                    },
                    "captions": [
                        {
                            "lang": "en",
                            "file": { "mimeType": "text/vtt", "ref": { "$link": "bafysubcid" } }
                        }
                    ]
                },
                "embed": {
                    "playlist": "https://video.bsky.app/watch/did:plc:abc123/bafyvidcid/playlist.m3u8",
                    "thumbnail": "https://video.bsky.app/watch/did:plc:abc123/bafyvidcid/thumbnail.jpg",
                    "cid": "bafyvidcid",
                    "aspectRatio": { "width": 1280, "height": 720 },
                    "alt": "Clip alt text"
                },
                "likeCount": 42,
                "repostCount": 7,
                "replyCount": 3,
                "indexedAt": "2024-09-21T16:23:25Z",
                "labels": [{ "val": "cool" }]
            }
        }
    });

    let info = bsky
        .extract(
            "https://bsky.app/profile/blu3blue.bsky.social/post/3l4omssdl632g",
            &ExtractionContext::with_webpage(payload.to_string()),
        )
        .unwrap();
    assert_eq!(info.id, "3l4omssdl632g");
    assert_eq!(info.title, "OMG WE HAVE VIDEOS NOW");
    assert_eq!(info.uploader.as_deref(), Some("Blu3Blu3"));
    assert_eq!(info.uploader_id.as_deref(), Some("blu3blue.bsky.social"));
    assert_eq!(info.channel_id.as_deref(), Some("did:plc:abc123"));
    assert_eq!(info.upload_date.as_deref(), Some("20240921"));
    assert_eq!(info.like_count, Some(42));
    assert_eq!(info.formats.len(), 2);
    assert!(info.subtitles.contains_key("en"));
    assert_eq!(info.tags, vec!["cool"]);
}

#[test]
fn tumblr_url_matching_and_parsing() {
    let tumblr = TumblrIe::new();
    assert!(tumblr.suitable("https://staff.tumblr.com/post/1234567890"));
    assert!(tumblr.suitable("https://myblog.tumblr.com/video/987654321"));
    assert!(!tumblr.suitable("https://www.tumblr.com/explore"));

    let html = r#"
        <html>
        <head>
            <title>Cool Animation | Tumblr</title>
            <meta property="og:image" content="https://64.media.tumblr.com/poster.jpg" />
        </head>
        <body>
            <video data-crt-options='{"duration":18,"hdUrl":"https://va.media.tumblr.com/tumblr_hd_720.mp4"}'>
                <source src="https://va.media.tumblr.com/tumblr_sd_480.mp4" type="video/mp4">
            </video>
        </body>
        </html>
    "#;
    let info = tumblr
        .extract(
            "https://staff.tumblr.com/post/1234567890",
            &ExtractionContext::with_webpage(html),
        )
        .unwrap();
    assert_eq!(info.id, "1234567890");
    assert_eq!(info.title, "Cool Animation");
    assert_eq!(info.duration, Some(18.0));
    assert_eq!(info.formats.len(), 2);
    assert_eq!(info.formats[0].height, Some(480));
    assert_eq!(info.formats[1].height, Some(720));
}

#[test]
fn pinterest_url_matching_and_parsing() {
    let pin = PinterestIe::new();
    assert!(pin.suitable("https://www.pinterest.com/pin/664281013778109217/"));
    assert!(pin.suitable("https://www.pinterest.ca/pin/dive-into-serenity--2885187256207927"));
    assert!(!pin.suitable("https://www.pinterest.ca/mashal0407/cool-diys/"));

    let col = PinterestCollectionIe::new();
    assert!(col.suitable("https://www.pinterest.ca/mashal0407/cool-diys/"));
    assert!(!col.suitable("https://www.pinterest.com/pin/664281013778109217/"));

    let pin_json = json!({
        "resource_response": {
            "data": {
                "id": "664281013778109217",
                "title": "Origami",
                "description": "Paper folding tutorial",
                "created_at": "2020-06-25T10:00:00Z",
                "repin_count": 50,
                "comment_count": 4,
                "hashtags": ["#origami"],
                "pin_join": { "visual_annotation": ["Crafts"] },
                "videos": {
                    "video_list": {
                        "V_720P": {
                            "url": "https://v1.pinimg.com/videos/mc/720p/origami.mp4",
                            "width": 720,
                            "height": 1280,
                            "duration": 57700
                        }
                    }
                }
            }
        }
    });
    let info = pin
        .extract(
            "https://www.pinterest.com/pin/664281013778109217/",
            &ExtractionContext::with_webpage(pin_json.to_string()),
        )
        .unwrap();
    assert_eq!(info.id, "664281013778109217");
    assert_eq!(info.title, "Origami");
    assert_eq!(info.duration, Some(57.7));
    assert_eq!(info.upload_date.as_deref(), Some("20200625"));
    assert_eq!(info.formats[0].width, Some(720));
    assert_eq!(info.tags, vec!["#origami"]);
    assert_eq!(info.categories, vec!["Crafts"]);
}

#[test]
fn imgur_url_matching_and_parsing() {
    let imgur = ImgurIe::new();
    assert!(imgur.suitable("https://imgur.com/zV03bd5"));
    assert!(imgur.suitable("https://i.imgur.com/zV03bd5.gifv"));
    assert!(!imgur.suitable("https://imgur.com/a/iX265HX"));
    assert!(!imgur.suitable("https://imgur.com/gallery/abc123"));

    let gallery = ImgurGalleryIe::new();
    assert!(gallery.suitable("https://imgur.com/gallery/abc123"));
    assert!(gallery.suitable("https://imgur.com/t/funny/abc123"));
    assert!(!gallery.suitable("https://imgur.com/a/iX265HX"));

    let album = ImgurAlbumIe::new();
    assert!(album.suitable("https://imgur.com/a/iX265HX"));
    assert!(album.suitable("https://imgur.com/a/enen-no-shouboutai-iX265HX"));
    assert!(!album.suitable("https://imgur.com/zV03bd5"));

    let media_json = json!({
        "account_id": 999,
        "account": { "username": "imguruser" },
        "upvote_count": 100,
        "downvote_count": 2,
        "media": [{
            "type": "video",
            "url": "https://i.imgur.com/zV03bd5.mp4",
            "ext": "mp4",
            "width": 720,
            "height": 720,
            "size": 204800,
            "metadata": {
                "title": "Cool Clip",
                "duration": 12.5,
                "has_sound": true,
                "is_animated": true
            }
        }]
    });
    let info = imgur
        .extract(
            "https://imgur.com/zV03bd5",
            &ExtractionContext::with_webpage(media_json.to_string()),
        )
        .unwrap();
    assert_eq!(info.id, "zV03bd5");
    assert_eq!(info.title, "Cool Clip");
    assert_eq!(info.uploader.as_deref(), Some("imguruser"));
    assert_eq!(info.duration, Some(12.5));
    assert_eq!(info.formats[0].filesize, Some(204800));
}

#[test]
fn linkedin_url_matching_and_parsing() {
    let li = LinkedInIe::new();
    assert!(li.suitable(
        "https://www.linkedin.com/posts/mathworks_what-is-activity-7151241570371948544-4Gu7"
    ));
    assert!(
        li.suitable("https://www.linkedin.com/feed/update/urn:li:activity:7016901149999955968/")
    );
    assert!(!li.suitable("https://www.linkedin.com/learning/prog-foundations/welcome"));

    let learning = LinkedInLearningIe::new();
    assert!(learning.suitable("https://www.linkedin.com/learning/programming-foundations-fundamentals/welcome?autoplay=true"));
    assert!(
        !learning
            .suitable("https://www.linkedin.com/learning/programming-foundations-fundamentals")
    );

    let course = LinkedInLearningCourseIe::new();
    assert!(
        course.suitable("https://www.linkedin.com/learning/programming-foundations-fundamentals")
    );
    assert!(!course.suitable(
        "https://www.linkedin.com/learning/programming-foundations-fundamentals/welcome"
    ));

    let events = LinkedInEventsIe::new();
    assert!(events.suitable("https://www.linkedin.com/events/7084656651378536448/comments/"));

    let post_html = r#"
        <html>
        <head>
            <meta property="og:title" content="MathWorks on LinkedIn: Cloud Center" />
            <meta property="og:image" content="https://media.licdn.com/dms/image/thumb.jpg" />
            <script type="application/ld+json">{"@type":"SocialMediaPosting","author":{"name":"MathWorks"}}</script>
        </head>
        <body>
            <button data-num-reactions="88"></button>
            <video data-sources='[{"src":"https://dms.licdn.com/vid.mp4","type":"video/mp4","data-bitrate":1200000}]'
                   data-captions-url="https://dms.licdn.com/subs.vtt"></video>
        </body>
        </html>
    "#;
    let info = li
        .extract(
            "https://www.linkedin.com/posts/mathworks_what-is-activity-7151241570371948544-4Gu7",
            &ExtractionContext::with_webpage(post_html),
        )
        .unwrap();
    assert_eq!(info.id, "7151241570371948544");
    assert_eq!(info.uploader.as_deref(), Some("MathWorks"));
    assert_eq!(info.like_count, Some(88));
    assert_eq!(info.formats[0].tbr, Some(1200.0));
    assert!(info.subtitles.contains_key("en"));
}

#[test]
fn loom_and_vidyard_url_matching_and_parsing() {
    let loom = LoomIe::new();
    assert!(loom.suitable("https://www.loom.com/share/e5a8f6f2c71a4a2b8c3d4e5f6a7b8c9d"));
    assert!(loom.suitable("https://www.loom.com/embed/e5a8f6f2c71a4a2b8c3d4e5f6a7b8c9d"));
    assert!(!loom.suitable("https://www.loom.com/share/folder/997db4db046f43e5912f10dc5f817b5c"));

    let folder = LoomFolderIe::new();
    assert!(folder.suitable("https://www.loom.com/share/folder/997db4db046f43e5912f10dc5f817b5c"));

    let loom_json = json!({
        "data": {
            "getVideo": {
                "name": "Product Demo",
                "description": "Walkthrough",
                "createdAt": "2024-02-10T09:30:00Z",
                "owner": { "display_name": "Alice" },
                "video_properties": { "duration": 120, "width": 1920, "height": 1080, "microphone_enabled": true }
            },
            "fetchVideoTranscript": { "source_url": "https://cdn.loom.com/subs.vtt" },
            "fetchVideoChapters": { "content": "0:00 Intro\n1:00 Demo" }
        },
        "raw_url": "https://cdn.loom.com/raw.mp4"
    });
    let loom_info = loom
        .extract(
            "https://www.loom.com/share/e5a8f6f2c71a4a2b8c3d4e5f6a7b8c9d",
            &ExtractionContext::with_webpage(loom_json.to_string()),
        )
        .unwrap();
    assert_eq!(loom_info.title, "Product Demo");
    assert_eq!(loom_info.uploader.as_deref(), Some("Alice"));
    assert_eq!(loom_info.chapters.len(), 2);
    assert_eq!(loom_info.chapters[0].end_time, 60.0);
    assert!(loom_info.subtitles.contains_key("en"));

    let vidyard = VidyardIe::new();
    assert!(vidyard.suitable("https://vyexample03.hubs.vidyard.com/watch/oTDMPlUv--51Th455G5u7Q"));
    assert!(vidyard.suitable("https://share.vidyard.com/share/PaQzDAT1h8JqB8ivEu2j6Y"));
    assert!(vidyard.suitable("https://play.vidyard.com/wL237MtNgZUHo6e8WPiJbF"));

    let vidyard_json = json!({
        "payload": {
            "chapters": [{
                "facadeUuid": "oTDMPlUv--51Th455G5u7Q",
                "videoId": 50347,
                "name": "Homepage Video",
                "description": "Look &amp; learn.",
                "milliseconds": 99000,
                "sources": {
                    "mp4": [{ "url": "https://cdn.vidyard.com/video_720p.mp4", "profile": "720p", "mimeType": "video/mp4" }]
                },
                "captions": [{ "language": "en", "name": "English", "vttUrl": "https://cdn.vidyard.com/en.vtt" }],
                "tags": [{ "name": "demo" }]
            }]
        }
    });
    let vy_info = vidyard
        .extract(
            "https://vyexample03.hubs.vidyard.com/watch/oTDMPlUv--51Th455G5u7Q",
            &ExtractionContext::with_webpage(vidyard_json.to_string()),
        )
        .unwrap();
    assert_eq!(vy_info.title, "Homepage Video");
    assert_eq!(vy_info.description.as_deref(), Some("Look & learn."));
    assert_eq!(vy_info.duration, Some(99.0));
    assert_eq!(vy_info.formats[0].height, Some(720));
    assert_eq!(vy_info.tags, vec!["demo"]);
    assert!(vy_info.subtitles.contains_key("en"));

    let err = vidyard
        .extract(
            "https://example.com/not-vidyard",
            &ExtractionContext::default(),
        )
        .unwrap_err();
    assert!(matches!(err, ExtractorError::UnsupportedUrl(_)));
}
