use std::collections::HashSet;

use ytdlp_ext_tier1_broadcast::{
    ARDBetaMediathekIE, ARDIE, ARDMediathekIE, ArteTVCategoryIE, ArteTVEmbedIE, ArteTVIE,
    ArteTVPlaylistIE, CBCGemIE, CBCGemLiveIE, CBCIE, CBCPlayerIE, FranceTVIE, FranceTVInfoIE,
    FranceTVSiteIE, NRKIE, NRKPlaylistIE, NRKTVEpisodeIE, NRKTVIE, NRKTVSeriesIE, PBSIE, PBSKidsIE,
    RTVEALaCartaIE, RTVEAudioIE, RTVEInfantilIE, RTVELiveIE, RaiNewsIE, RaiPlayIE, RaiPlayLiveIE,
    RaiPlayPlaylistIE, SVTIE, SVTPageIE, SVTPlayIE, SVTSeriesIE, ZDFChannelIE, ZDFIE,
    all_extractors, ard, arte, francetv, nrk, rtve, svt,
};
use ytdlp_extractors::{ExtractionContext, InfoExtractor};

#[test]
fn registry_has_35_unique_extractors() {
    let extractors = all_extractors();
    assert_eq!(extractors.len(), 35);
    let keys: HashSet<&'static str> = extractors.iter().map(|e| e.ie_key()).collect();
    assert_eq!(keys.len(), 35);
}

#[test]
fn arte_url_matching_and_parsing() {
    assert!(
        ArteTVIE.suitable(
            "https://www.arte.tv/en/videos/088501-000-A/mexico-stealing-petrol-to-survive/"
        )
    );
    assert!(ArteTVIE.suitable("https://api.arte.tv/api/player/v2/config/de/LIVE"));
    assert!(ArteTVIE.suitable("arte://program/109067-000-A"));
    assert!(!ArteTVIE.suitable("https://www.arte.tv/en/videos/RC-016954/earn-a-living/"));

    assert!(ArteTVEmbedIE.suitable(
        "https://www.arte.tv/player/v5/index.php?json_url=https%3A%2F%2Fapi.arte.tv%2Fapi%2Fplayer%2Fv2%2Fconfig%2Fde%2F100605-013-A"
    ));
    assert!(!ArteTVEmbedIE.suitable("https://www.arte.tv/en/videos/088501-000-A/"));

    assert!(ArteTVPlaylistIE.suitable("https://www.arte.tv/en/videos/RC-016954/earn-a-living/"));
    assert!(!ArteTVPlaylistIE.suitable("https://www.arte.tv/en/videos/politics-and-society/"));

    assert!(ArteTVCategoryIE.suitable("https://www.arte.tv/en/videos/politics-and-society/"));
    assert!(!ArteTVCategoryIE.suitable("https://www.arte.tv/en/videos/RC-016954/earn-a-living/"));
    assert!(!ArteTVCategoryIE.suitable("https://www.arte.tv/fr/videos/109067-000-A/test/"));

    let config_json = r#"{
        "data": {
            "attributes": {
                "live": false,
                "rights": { "begin": "2024-04-24T04:20:00Z" },
                "metadata": {
                    "providerId": "109067-000-A",
                    "title": "La loi de Téhéran",
                    "subtitle": "Just another law",
                    "description": "Thriller",
                    "language": "fr",
                    "duration": { "seconds": 7599 },
                    "images": [{ "url": "https://api-cdn.arte.tv/img/v2/image/1.jpg", "caption": "poster" }],
                    "link": { "url": "https://www.arte.tv/fr/videos/109067-000-A/la-loi-de-teheran/" }
                },
                "chapters": {
                    "elements": [{ "startTime": 12.5, "endTime": 120.0, "title": "Intro" }]
                },
                "streams": [{
                    "protocol": "HLS",
                    "url": "https://arte-hls.example.com/master.m3u8",
                    "versions": [{ "label": "VF", "shortLabel": "VF", "audioLanguage": "fr", "eStat": { "ml5": "VF" } }],
                    "subtitles": [{ "language": "fr", "url": "https://arte.example.com/fr.vtt", "label": "Français" }]
                }]
            }
        }
    }"#;
    let info = ArteTVIE
        .extract(
            "https://www.arte.tv/fr/videos/109067-000-A/la-loi-de-teheran/",
            &ExtractionContext::with_player_response(config_json),
        )
        .expect("ARTE parse");
    assert_eq!(info.id, "109067-000-A");
    assert_eq!(info.title, "Just another law");
    assert_eq!(info.duration, Some(7599.0));
    assert_eq!(info.formats.len(), 1);
    assert_eq!(info.formats[0].ext, "m3u8");
    assert!(info.subtitles.contains_key("fr"));
    assert_eq!(info.chapters.len(), 1);
    assert_eq!(info.thumbnails.len(), 1);

    let geo_err = arte::parse_arte_config(
        r#"{"data":{"attributes":{"restriction":{"geoblocking":{"restrictedArea":true,"code":"DE_FR"}}}}}"#,
        "000001-000-A",
    );
    assert!(geo_err.is_err());

    let cat_html = r#"<html><meta property="og:title" content="Politics"/><a href="https://www.arte.tv/en/videos/088501-000-A/a/">A</a></html>"#;
    let cat_info = ArteTVCategoryIE
        .extract(
            "https://www.arte.tv/en/videos/politics-and-society/",
            &ExtractionContext::with_webpage(cat_html),
        )
        .expect("ARTE category");
    assert_eq!(cat_info.id, "politics-and-society");
    assert_eq!(cat_info.extra["entries"].as_array().map(Vec::len), Some(1));
}

#[test]
fn ard_url_matching_and_parsing() {
    assert!(ARDBetaMediathekIE.suitable(
        "https://www.ardmediathek.de/video/filme-im-mdr/liebe-auf-vier-pfoten/mdr-fernsehen/Y3JpZDovL21kci5kZS9zZW5kdW5nLzI4MjA0MC80MjIwOTEtNDAyNTM0"
    ));
    assert!(!ARDBetaMediathekIE.suitable(
        "https://www.ardmediathek.de/serie/quiz/staffel-1/Y3JpZDovL3dkci5kZS9vbmUvcXVpeg/1/OV"
    ));

    assert!(ARDMediathekIE.suitable(
        "https://www.ardmediathek.de/serie/quiz/staffel-1-originalversion/Y3JpZDovL3dkci5kZS9vbmUvcXVpeg/1/OV"
    ));
    assert!(!ARDMediathekIE.suitable("https://www.ardmediathek.de/video/show/abc123"));

    assert!(ARDIE.suitable("http://www.ardmediathek.de/tv/Tagesschau/Video?documentId=123456"));
    assert!(!ARDIE.suitable("https://www.ardmediathek.de/video/show/abc123"));

    let ard_json = r#"{
        "title": "Liebe auf vier Pfoten",
        "fskRating": "FSK0",
        "tracking": { "atiCustomVars": { "contentId": 12939099 } },
        "widgets": [{
            "type": "player_ondemand",
            "blockedByFsk": false,
            "mediaCollection": {
                "embedded": {
                    "meta": {
                        "title": "Liebe auf vier Pfoten",
                        "synopsis": "Claudia Schmitt...",
                        "durationSeconds": 5222,
                        "broadcastedOnDateTime": "2023-11-30T10:10:00Z",
                        "seriesTitle": "Filme im MDR",
                        "clipSourceName": "MDR",
                        "images": [{ "url": "https://api.ardmediathek.de/image-service/images/1" }]
                    },
                    "streams": [{
                        "kind": "main",
                        "media": [{
                            "url": "https://cdn.ard.de/master.m3u8",
                            "maxHResolutionPx": 1920,
                            "maxVResolutionPx": 1080,
                            "audios": [{ "languageCode": "deu", "kind": "standard" }]
                        }]
                    }],
                    "subtitles": [{
                        "languageCode": "deu",
                        "sources": [{ "kind": "webvtt", "url": "https://cdn.ard.de/sub.vtt" }]
                    }]
                }
            }
        }]
    }"#;
    let info = ARDBetaMediathekIE
        .extract(
            "https://www.ardmediathek.de/video/filme/test/Y3JpZDovL21kci5kZS8x",
            &ExtractionContext::with_player_response(ard_json),
        )
        .expect("ARD parse");
    assert_eq!(info.id, "12939099");
    assert_eq!(info.title, "Liebe auf vier Pfoten");
    assert_eq!(info.channel.as_deref(), Some("MDR"));
    assert_eq!(info.formats.len(), 1);
    assert_eq!(info.formats[0].width, Some(1920));
    assert!(info.subtitles.contains_key("deu"));

    let legacy_json = r#"{
        "_title": "Tagesschau",
        "_duration": 900,
        "_isLive": false,
        "_previewImage": "https://www.ard.de/thumb.jpg",
        "_mediaArray": [{
            "_mediaStreamArray": [{
                "_quality": 3,
                "_stream": "https://cdn.ard.de/video_1280x720.mp4"
            }]
        }]
    }"#;
    let legacy = ard::parse_ard_legacy_media_info(legacy_json, "123456").expect("ARD legacy");
    assert_eq!(legacy.id, "123456");
    assert_eq!(legacy.formats.len(), 1);
}

#[test]
fn zdf_url_matching_and_parsing() {
    assert!(ZDFIE.suitable(
        "https://www.zdf.de/video/dokus/ein-tag-im-juli/terra-x-history-ein-tag-im-juli-100"
    ));
    assert!(ZDFIE.suitable("https://www.zdfheute.de/politik/ausland/bericht-100.html"));
    assert!(!ZDFIE.suitable("https://www.zdf.de/sport/das-aktuelle-sportstudio-220"));

    assert!(ZDFChannelIE.suitable("https://www.zdf.de/sport/das-aktuelle-sportstudio-220"));
    assert!(!ZDFChannelIE.suitable("https://www.zdf.de/play/dokus/show/ep-100"));

    let ptmd_json = r#"{
        "basename": "260519_2015_sendung_his",
        "attributes": { "duration": { "value": 5304000 } },
        "priorityList": [{
            "formitaeten": [{
                "type": "h264_aac_mp4_http_na_na",
                "qualities": [{
                    "highestVerticalResolution": 1080,
                    "mimeCodec": "avc1.640028",
                    "audio": {
                        "tracks": [{
                            "uri": "https://nrodlzdf.de/video.mp4",
                            "filesize": 1048576,
                            "language": "deu",
                            "class": "main"
                        }]
                    }
                }]
            }]
        }],
        "captions": [{ "uri": "https://zdf.de/sub.vtt", "language": "deu" }]
    }"#;
    let info = ZDFIE
        .extract(
            "https://www.zdf.de/video/dokus/show/ep-100",
            &ExtractionContext::with_player_response(ptmd_json),
        )
        .expect("ZDF PTMD");
    assert_eq!(info.id, "ep-100");
    assert_eq!(info.duration, Some(5304.0));
    assert_eq!(info.formats.len(), 1);
    assert_eq!(info.formats[0].height, Some(1080));
    assert!(info.subtitles.contains_key("deu"));
}

#[test]
fn francetv_url_matching_and_parsing() {
    assert!(FranceTVIE.suitable("francetv:ec217ecc-0733-48cf-ac06-af1347b849d1"));
    assert!(!FranceTVIE.suitable("https://www.france.tv/france-2/direct.html"));

    assert!(FranceTVSiteIE.suitable(
        "https://www.france.tv/france-2/13h15-le-dimanche/140921-les-mysteres-de-jesus.html"
    ));
    assert!(!FranceTVSiteIE.suitable("https://www.franceinfo.fr/replay-jt/123.html"));

    assert!(FranceTVInfoIE.suitable(
        "https://www.francetvinfo.fr/replay-jt/france-3/soir-3/jt-grand-soir-3-jeudi-22-aout-2019_3561461.html"
    ));
    assert!(!FranceTVInfoIE.suitable("francetv:1234"));

    let k7_json = r#"{
        "video": {
            "format": "hls",
            "url": "https://ftven.akamaized.net/master.m3u8",
            "duration": 2580,
            "is_live": false
        },
        "meta": {
            "id": "ec217ecc-0733-48cf-ac06-af1347b849d1",
            "title": "13h15, le dimanche...",
            "broadcasted_at": "2017-08-13T11:25:00Z",
            "image_url": "https://ftven.fr/thumb.jpg"
        },
        "subtitles": [{ "language": "fr", "format": "vtt", "url": "https://ftven.fr/sub.vtt" }]
    }"#;
    let info = FranceTVIE
        .extract(
            "francetv:ec217ecc-0733-48cf-ac06-af1347b849d1",
            &ExtractionContext::with_player_response(k7_json),
        )
        .expect("FranceTV parse");
    assert_eq!(info.id, "ec217ecc-0733-48cf-ac06-af1347b849d1");
    assert_eq!(info.duration, Some(2580.0));
    assert_eq!(info.formats.len(), 1);
    assert!(info.subtitles.contains_key("fr"));

    let geo_err = francetv::parse_francetv_video_json(r#"{"code": 2009}"#, "id");
    assert!(geo_err.is_err());
}

#[test]
fn rai_url_matching_and_parsing() {
    assert!(RaiPlayIE.suitable(
        "https://www.raiplay.it/video/2014/04/Report-del-07042014-cb27157f-9dd0-4aee-b788-b1f67643a391.html"
    ));
    assert!(!RaiPlayIE.suitable("https://www.raiplay.it/dirette/rainews24"));

    assert!(RaiPlayLiveIE.suitable("http://www.raiplay.it/dirette/rainews24"));
    assert!(RaiPlayPlaylistIE.suitable("https://www.raiplay.it/programmi/nondirloalmiocapo/"));
    assert!(RaiNewsIE.suitable(
        "https://www.rainews.it/video/2024/02/test-31e8017c-845c-43f5-9c48-245b43c3a079.html"
    ));
    assert!(!RaiNewsIE.suitable(
        "https://www.rainews.it/articoli/2024/02/test-31e8017c-845c-43f5-9c48-245b43c3a079.html"
    ));

    let rai_json = r#"{
        "id": "ContentItem-cb27157f-9dd0-4aee-b788-b1f67643a391",
        "name": "Report del 07/04/2014",
        "description": "Inchiesta",
        "program_info": { "channel": "Rai 3" },
        "images": { "landscape": "/dl/img/report.jpg" },
        "video": {
            "content_url": "https://mediapolis.rai.it/relinker/relinkerServlet.htm?cont=123",
            "duration": "01:42:40",
            "subtitlesArray": [{ "language": "it", "url": "https://rai.it/sub.vtt" }]
        }
    }"#;
    let info = RaiPlayIE
        .extract(
            "https://www.raiplay.it/video/2014/04/Report-cb27157f-9dd0-4aee-b788-b1f67643a391.html",
            &ExtractionContext::with_player_response(rai_json),
        )
        .expect("RaiPlay parse");
    assert_eq!(info.id, "cb27157f-9dd0-4aee-b788-b1f67643a391");
    assert_eq!(info.duration, Some(6160.0));
    assert_eq!(info.uploader.as_deref(), Some("Rai 3"));
    assert_eq!(info.thumbnails.len(), 1);
    assert!(info.subtitles.contains_key("it"));

    let news_html = r#"<rainews-player data='{"title":"Breaking","mediapolis":"https://mediapolis.rai.it/x.mp4"}'></rainews-player>"#;
    let news = RaiNewsIE
        .extract(
            "https://www.rainews.it/video/2024/02/test-31e8017c-845c-43f5-9c48-245b43c3a079.html",
            &ExtractionContext::with_webpage(news_html),
        )
        .expect("RaiNews parse");
    assert_eq!(news.title, "Breaking");
    assert_eq!(news.formats.len(), 1);
}

#[test]
fn rtve_url_matching_and_parsing() {
    assert!(RTVEALaCartaIE.suitable(
        "http://www.rtve.es/alacarta/videos/la-aventura-del-saber/aventuraentornosilla/3088905/"
    ));
    assert!(
        !RTVEALaCartaIE.suitable("http://www.rtve.es/play/videos/directo/canales-lineales/la-1/")
    );
    assert!(
        RTVEAudioIE
            .suitable("https://www.rtve.es/alacarta/audios/a-hombros-de-gigantes/palabra/5889192/")
    );
    assert!(RTVELiveIE.suitable("http://www.rtve.es/directo/la-1/"));
    assert!(
        RTVEInfantilIE
            .suitable("https://www.rtve.es/infantil/serie/agus-lui/video/gusano/7048976/")
    );

    let rtve_json = r#"{
        "page": {
            "items": [{
                "state": "PUBL",
                "title": "En torno a la silla",
                "duration": 1216981,
                "thumbnail": "https://img2.rtve.es/v/3088905.png",
                "qualities": [{ "preset": "HD", "filePath": "https://rtve.es/video.mp4" }],
                "subtitles": [{ "lang": "es", "src": "https://rtve.es/sub.vtt" }]
            }]
        }
    }"#;
    let info = RTVEALaCartaIE
        .extract(
            "http://www.rtve.es/alacarta/videos/show/ep/3088905/",
            &ExtractionContext::with_player_response(rtve_json),
        )
        .expect("RTVE parse");
    assert_eq!(info.id, "3088905");
    assert_eq!(info.duration, Some(1216.981));
    assert_eq!(info.formats.len(), 1);
    assert!(info.subtitles.contains_key("es"));

    let expired =
        rtve::parse_rtve_metadata_json(r#"{"page":{"items":[{"state":"DESPU"}]}}"#, "1", false);
    assert!(expired.is_err());
}

#[test]
fn svt_url_matching_and_parsing() {
    assert!(SVTIE.suitable("https://www.svt.se/videoplayer-embed/jXvk42E"));
    assert!(
        SVTPlayIE.suitable("https://www.svtplay.se/video/eXYgwZb/sverige-och-kriget/1-utbrottet")
    );
    assert!(SVTPlayIE.suitable("svt:ePBvGRq"));
    assert!(SVTSeriesIE.suitable("https://www.svtplay.se/rederiet"));
    assert!(!SVTSeriesIE.suitable("https://www.svtplay.se/video/30479064"));
    assert!(SVTPageIE.suitable("https://www.svt.se/nyheter/lokalt/skane/article"));

    let svt_json = r#"{
        "svtId": "ePBvGRq",
        "title": "1. Utbrottet",
        "programTitle": "Sverige och kriget",
        "materialLength": 3585,
        "live": false,
        "rights": { "validFrom": "2025-05-11T00:00:00Z" },
        "videoReferences": [{ "playerType": "hls", "url": "https://svt.se/master.m3u8" }],
        "subtitleReferences": [
            { "language": "sv", "url": "https://svt.se/sub.vtt" },
            { "language": "sv", "url": "https://svt.se/text-open.vtt" }
        ]
    }"#;
    let info = SVTPlayIE
        .extract(
            "svt:ePBvGRq",
            &ExtractionContext::with_player_response(svt_json),
        )
        .expect("SVT parse");
    assert_eq!(info.id, "ePBvGRq");
    assert_eq!(info.duration, Some(3585.0));
    assert!(info.subtitles.contains_key("sv"));
    assert!(info.subtitles.contains_key("sv-forced"));

    let geo_err = svt::parse_svt_video_json(
        r#"{"videoReferences":[],"rights":{"geoBlockedSweden":true}}"#,
        "x",
    );
    assert!(geo_err.is_err());
}

#[test]
fn nrk_url_matching_and_parsing() {
    assert!(NRKIE.suitable("http://www.nrk.no/video/PS*150533"));
    assert!(NRKIE.suitable("nrk:ecc1b952-96dc-4a98-81b9-5296dc7a98d9"));
    assert!(NRKTVIE.suitable("https://tv.nrk.no/program/MDDP12000117"));
    assert!(NRKTVEpisodeIE.suitable("https://tv.nrk.no/serie/hellums-kro/sesong/1/episode/2"));
    assert!(NRKTVSeriesIE.suitable("https://tv.nrk.no/serie/hellums-kro"));
    assert!(!NRKTVSeriesIE.suitable("https://tv.nrk.no/serie/hellums-kro/sesong/1/episode/2"));
    assert!(NRKPlaylistIE.suitable("https://www.nrk.no/kultur/xl/test-1.12345"));
    assert!(!NRKPlaylistIE.suitable("https://www.nrk.no/video/PS*150533"));

    let manifest = r#"{
        "id": "MDDP12000117",
        "playability": "playable",
        "playable": {
            "duration": "2223.44",
            "assets": [
                { "format": "HLS", "url": "https://nrk.no/master.m3u8", "encrypted": false },
                { "format": "HLS", "url": "https://nrk.no/drm.m3u8", "encrypted": true }
            ],
            "subtitles": [{ "language": "nb", "type": "nor", "webVtt": "https://nrk.no/sub.vtt" }]
        }
    }"#;
    let meta = r#"{
        "preplay": {
            "titles": { "title": "Alarm Trolltunga" },
            "description": "Line1\rLine2",
            "poster": { "images": [{ "url": "https://gfx.nrk.no/1", "pixelWidth": 1920, "pixelHeight": 1080 }] }
        },
        "legalAge": { "body": { "rating": { "code": "6" } } }
    }"#;
    let info =
        nrk::parse_nrk_playback_json(manifest, Some(meta), "MDDP12000117").expect("NRK parse");
    assert_eq!(info.id, "MDDP12000117");
    assert_eq!(info.title, "Alarm Trolltunga");
    assert_eq!(info.formats.len(), 1);
    assert!(info.subtitles.contains_key("nb-nor"));
    assert_eq!(info.thumbnails.len(), 1);
    assert_eq!(info.extra["age_limit"], serde_json::json!(6));
}

#[test]
fn pbs_url_matching_and_parsing() {
    assert!(PBSIE.suitable(
        "https://www.thirteen.org/programs/the-woodwrights-shop/carving-away-with-mary-may-tioglz/"
    ));
    assert!(PBSIE.suitable("https://player.pbs.org/widget/partnerplayer/3004803331"));
    assert!(PBSKidsIE.suitable("https://pbskids.org/video/molly-of-denali/3030407927"));
    assert!(!PBSKidsIE.suitable("https://www.pbs.org/video/123/"));

    let pbs_json = r#"{
        "id": "3004803331",
        "title": "Carving Away with Mary May",
        "duration": 1606,
        "recommended_encoding": { "eeid": "hls", "url": "https://ga.video.cdn.pbs.org/master.m3u8" },
        "cc": { "WebVTT": "https://ga.video.cdn.pbs.org/sub.vtt" },
        "chapters": [{ "start_time": 0, "duration": 60000, "title": "Part 1" }]
    }"#;
    let info = PBSIE
        .extract(
            "https://player.pbs.org/widget/partnerplayer/3004803331",
            &ExtractionContext::with_player_response(pbs_json),
        )
        .expect("PBS parse");
    assert_eq!(info.id, "3004803331");
    assert_eq!(info.formats.len(), 1);
    assert_eq!(info.chapters.len(), 1);

    let kids_html = r#"<script>window._PBS_KIDS_DEEPLINK = {"show_slug":"molly-of-denali","video_obj":{"title":"Bird in the Hand","URI":"https://pbskids.org/master.m3u8","duration":1540,"program_title":"Molly of Denali","video_type":"Episode"}};</script>"#;
    let kids = PBSKidsIE
        .extract(
            "https://pbskids.org/video/molly-of-denali/3030407927",
            &ExtractionContext::with_webpage(kids_html),
        )
        .expect("PBSKids parse");
    assert_eq!(kids.id, "3030407927");
    assert_eq!(kids.channel.as_deref(), Some("molly-of-denali"));
    assert_eq!(kids.categories, vec!["Episode".to_owned()]);
}

#[test]
fn cbc_url_matching_and_parsing() {
    assert!(CBCIE.suitable("https://www.cbc.ca/news/canada/test-story-1.12345"));
    assert!(!CBCIE.suitable("https://www.cbc.ca/player/play/2683190193"));
    assert!(CBCPlayerIE.suitable("http://www.cbc.ca/player/play/2683190193"));
    assert!(CBCPlayerIE.suitable("cbcplayer:2683190193"));
    assert!(CBCGemIE.suitable("https://gem.cbc.ca/media/schitts-creek/s06e01"));
    assert!(!CBCGemIE.suitable("https://gem.cbc.ca/live/44"));
    assert!(CBCGemLiveIE.suitable("https://gem.cbc.ca/live-event/42314"));

    let player_json = r#"{
        "title": "Gerry Runs a Sweat Shop",
        "description": "  Comedy clip  ",
        "publishedAt": 1455071400000,
        "showName": "Mr. D",
        "media": {
            "duration": 120,
            "isLive": false,
            "season": 5,
            "assets": [{ "url": "https://cbc.akamaized.net/master.m3u8" }],
            "captions": [{ "language": "en", "url": "https://cbc.ca/sub.vtt" }],
            "chapters": [{ "startTime": 0, "endTime": 30000, "name": "Cold Open" }]
        }
    }"#;
    let info = CBCPlayerIE
        .extract(
            "http://www.cbc.ca/player/play/2683190193",
            &ExtractionContext::with_player_response(player_json),
        )
        .expect("CBCPlayer parse");
    assert_eq!(info.id, "2683190193");
    assert_eq!(info.description.as_deref(), Some("Comedy clip"));
    assert_eq!(info.formats.len(), 1);
    assert_eq!(info.chapters.len(), 1);

    let gem_json = r#"{
        "title": "Smoke Signals",
        "series": "Schitt's Creek",
        "duration": 1324,
        "episodeNumber": 1,
        "url": "https://gem.cbc.ca/master.m3u8"
    }"#;
    let gem = CBCGemIE
        .extract(
            "https://gem.cbc.ca/media/schitts-creek/s06e01",
            &ExtractionContext::with_player_response(gem_json),
        )
        .expect("CBCGem parse");
    assert_eq!(gem.id, "schitts-creek/s06e01");
    assert_eq!(gem.extra["season_number"], serde_json::json!(6));
    assert_eq!(gem.extra["episode_number"], serde_json::json!(1));
}
