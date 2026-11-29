use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::Path;

use serde_json::Value;
use ytdlp_ext_catalog::{CatalogExtractor, all_extractors, all_specs, find_matching_spec};
use ytdlp_extractors::{ExtractionContext, InfoExtractor};

fn load_catalog_json() -> Value {
    let catalog_path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../catalog_specs.json");
    serde_json::from_str(&fs::read_to_string(catalog_path).expect("read catalog_specs.json"))
        .expect("parse catalog_specs.json")
}

#[test]
fn test_all_1348_specs_present_and_no_adult_keys() {
    let specs = all_specs();
    assert_eq!(specs.len(), 1348, "Expected 1,348 catalog specs");

    let extractors = all_extractors();
    assert_eq!(extractors.len(), 1348);

    let catalog = load_catalog_json();

    let skipped_adult_keys: HashSet<String> = catalog["skipped_adult_keys"]
        .as_array()
        .expect("skipped_adult_keys array")
        .iter()
        .filter_map(|v| v.as_str().map(str::to_owned))
        .collect();

    let adult_path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../adult_exclusions.json");
    let adult_json: Value =
        serde_json::from_str(&fs::read_to_string(adult_path).expect("read adult_exclusions.json"))
            .expect("parse adult_exclusions.json");
    let adult_stems: HashSet<String> = adult_json["adult_files"]
        .as_array()
        .expect("adult_files array")
        .iter()
        .filter_map(|v| v.as_str())
        .map(|f| f.trim_end_matches(".py").to_ascii_lowercase())
        .collect();

    let mut seen_keys = HashSet::new();
    for spec in &specs {
        assert!(
            seen_keys.insert(spec.ie_key),
            "Duplicate ie_key: {}",
            spec.ie_key
        );
        assert!(
            !skipped_adult_keys.contains(spec.ie_key),
            "Adult key leaked: {}",
            spec.ie_key
        );
        assert!(
            !adult_stems.contains(&spec.ie_key.to_ascii_lowercase()),
            "Adult file stem matched ie_key: {}",
            spec.ie_key
        );
    }
}

#[test]
fn test_regex_compile_rate() {
    let specs = all_specs();
    let mut compiled = 0usize;
    let mut failures = Vec::new();

    for spec in &specs {
        match fancy_regex::Regex::new(spec.valid_url) {
            Ok(_) => compiled += 1,
            Err(e) => failures.push((spec.ie_key, spec.valid_url, e.to_string())),
        }
    }

    let rate = (compiled as f64) * 100.0 / (specs.len() as f64);
    eprintln!(
        "Regex compile rate: {compiled}/{} ({rate:.2}%), failures: {}",
        specs.len(),
        failures.len()
    );
    for (k, pat, err) in failures.iter().take(30) {
        eprintln!("  FAIL {k}: {err}\n    pattern: {pat}");
    }

    assert!(
        rate >= 99.0,
        "Regex compile rate {rate:.2}% is below 99.0% ({compiled}/{})",
        specs.len()
    );
}

#[test]
fn test_sample_test_urls_match_exact_ie_key() {
    let specs = all_specs();
    let spec_map: HashMap<&'static str, &'static ytdlp_ext_catalog::CatalogSpec> =
        specs.iter().map(|s| (s.ie_key, *s)).collect();

    let catalog = load_catalog_json();
    let entries = catalog["extractors"].as_array().expect("extractors array");

    let mut total_urls = 0usize;
    let mut matched_own = 0usize;
    let mut missed = Vec::new();

    for entry in entries {
        let ie_key = entry["ie_key"].as_str().expect("ie_key");
        let spec = spec_map.get(ie_key).expect("spec exists");
        let extractor = CatalogExtractor::new(spec);
        let test_urls = entry["test_urls"].as_array().expect("test_urls");
        for url_val in test_urls {
            if let Some(url) = url_val.as_str() {
                total_urls += 1;
                if extractor.suitable(url) {
                    matched_own += 1;
                } else {
                    missed.push((ie_key.to_owned(), url.to_owned()));
                }
            }
        }
    }

    let own_rate = (matched_own as f64) * 100.0 / (total_urls as f64);
    eprintln!(
        "test_urls suitable() rate: {matched_own}/{total_urls} ({own_rate:.2}%), missed: {}",
        missed.len()
    );
    for (k, u) in missed.iter().take(15) {
        eprintln!("  MISSED {k}: {u}");
    }

    // Verify find_matching_spec resolves representative sample URLs to their exact ie_key.
    for (expected_key, sample_url) in [
        (
            "TenPlay",
            "https://10.com.au/australian-survivor/web-extras/season-10-brains-v-brawn-ii/myless-journey/tpv250414jdmtf",
        ),
        (
            "MirrorCoUK",
            "https://www.mirror.co.uk/news/uk-news/sample-story-12345678",
        ),
    ] {
        let found = find_matching_spec(sample_url).expect("find_matching_spec should match");
        assert_eq!(found.ie_key, expected_key);
    }

    assert!(
        own_rate >= 95.0,
        "test_urls match rate {own_rate:.2}% is below 95.0%"
    );
}

#[test]
fn test_catalog_extractor_extract_fixtures() {
    let specs = all_specs();
    let tenplay_spec = specs
        .iter()
        .find(|s| s.ie_key == "TenPlay")
        .copied()
        .expect("TenPlay spec");
    let extractor = CatalogExtractor::new(tenplay_spec);
    let url = "https://10.com.au/australian-survivor/web-extras/season-10-brains-v-brawn-ii/myless-journey/tpv250414jdmtf";

    // 1. HTML with JSON-LD + OpenGraph + HLS manifest link
    let html = r#"
    <!doctype html>
    <html>
      <head>
        <title>Myles's Journey | 10play</title>
        <meta property="og:title" content="Myles's Journey" />
        <meta property="og:image" content="https://cdn.10.com.au/thumb.jpg" />
        <script type="application/ld+json">
        {
          "@context": "https://schema.org",
          "@type": "VideoObject",
          "name": "Myles's Journey",
          "description": "Bonus clip",
          "contentUrl": "https://cdn.10.com.au/hls/master.m3u8",
          "thumbnailUrl": "https://cdn.10.com.au/thumb.jpg"
        }
        </script>
      </head>
      <body>
        <video controls>
          <source src="https://cdn.10.com.au/mp4/clip.mp4" type="video/mp4" />
        </video>
      </body>
    </html>
    "#;

    let info = extractor
        .extract(url, &ExtractionContext::with_webpage(html))
        .expect("extract from HTML/JSON-LD/HLS");

    assert_eq!(info.id, "tpv250414jdmtf");
    assert_eq!(info.extractor.as_deref(), Some("TenPlay"));
    assert_eq!(info.extractor_key.as_deref(), Some("TenPlay"));
    assert!(!info.formats.is_empty(), "Expected extracted formats");
    assert!(
        info.formats.iter().any(|f| f.url.contains("master.m3u8")),
        "Expected HLS format"
    );
    assert!(
        info.formats.iter().any(|f| f.url.contains("clip.mp4")),
        "Expected MP4 format"
    );

    // 2. Embedded Brightcove / JWPlatform player discovery
    let embed_html = r#"
    <html>
      <body>
        <iframe src="https://players.brightcove.net/1234567890/default_default/index.html?videoId=998877"></iframe>
      </body>
    </html>
    "#;
    let embed_info = extractor
        .extract(url, &ExtractionContext::with_webpage(embed_html))
        .expect("extract from Brightcove embed");
    assert_eq!(embed_info.extractor.as_deref(), Some("TenPlay"));
    assert_eq!(embed_info.extractor_key.as_deref(), Some("TenPlay"));
    assert!(
        embed_info
            .formats
            .iter()
            .any(|f| f.url.contains("players.brightcove.net")),
        "Expected Brightcove embed format"
    );

    // 3. Extra JSON (player_response_json) extraction
    let jw_json = r#"{
      "title": "JW Test Clip",
      "playlist": [{
        "mediaid": "jw123456",
        "title": "JW Test Clip",
        "sources": [{"file": "https://cdn.example.com/stream.m3u8", "type": "application/vnd.apple.mpegurl"}]
      }]
    }"#;
    let json_info = extractor
        .extract(url, &ExtractionContext::with_player_response(jw_json))
        .expect("extract from JWPlayer JSON");
    assert_eq!(json_info.extractor.as_deref(), Some("TenPlay"));
    assert_eq!(json_info.extractor_key.as_deref(), Some("TenPlay"));
    assert_eq!(json_info.formats.len(), 1);
    assert_eq!(
        json_info.formats[0].url,
        "https://cdn.example.com/stream.m3u8"
    );
}
