//! Innertube client definitions matching `yt_dlp/extractor/youtube/_base.py`.

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

/// Supported YouTube Innertube client variants.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum InnertubeClient {
    Web,
    Android,
    AndroidVr,
    Ios,
    IosProducer,
    Tv,
    Mweb,
}

/// Configuration for a YouTube Innertube client.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InnertubeClientConfig {
    pub kind: InnertubeClient,
    pub key: &'static str,
    pub client_name: &'static str,
    pub client_version: &'static str,
    pub client_id: u32,
    pub innertube_host: &'static str,
    pub user_agent: Option<&'static str>,
    pub os_name: Option<&'static str>,
    pub os_version: Option<&'static str>,
    pub device_make: Option<&'static str>,
    pub device_model: Option<&'static str>,
    pub android_sdk_version: Option<u32>,
    pub require_js_player: bool,
    pub supports_cookies: bool,
}

impl InnertubeClient {
    /// Return the static configuration for this Innertube client.
    pub const fn config(self) -> InnertubeClientConfig {
        match self {
            Self::Web => InnertubeClientConfig {
                kind: Self::Web,
                key: "web",
                client_name: "WEB",
                client_version: "2.20260708.00.00",
                client_id: 1,
                innertube_host: "www.youtube.com",
                user_agent: None,
                os_name: None,
                os_version: None,
                device_make: None,
                device_model: None,
                android_sdk_version: None,
                require_js_player: true,
                supports_cookies: true,
            },
            Self::Android => InnertubeClientConfig {
                kind: Self::Android,
                key: "android",
                client_name: "ANDROID",
                client_version: "21.26.364",
                client_id: 3,
                innertube_host: "www.youtube.com",
                user_agent: Some(
                    "com.google.android.youtube/21.26.364 (Linux; U; Android 11) gzip",
                ),
                os_name: Some("Android"),
                os_version: Some("11"),
                device_make: None,
                device_model: None,
                android_sdk_version: Some(30),
                require_js_player: false,
                supports_cookies: false,
            },
            Self::AndroidVr => InnertubeClientConfig {
                kind: Self::AndroidVr,
                key: "android_vr",
                client_name: "ANDROID_VR",
                client_version: "1.65.10",
                client_id: 28,
                innertube_host: "www.youtube.com",
                user_agent: Some(
                    "com.google.android.apps.youtube.vr.oculus/1.65.10 (Linux; U; Android 12L; eureka-user Build/SQ3A.220605.009.A1) gzip",
                ),
                os_name: Some("Android"),
                os_version: Some("12L"),
                device_make: Some("Oculus"),
                device_model: Some("Quest 3"),
                android_sdk_version: Some(32),
                require_js_player: false,
                supports_cookies: false,
            },
            Self::Ios => InnertubeClientConfig {
                kind: Self::Ios,
                key: "ios",
                client_name: "IOS",
                client_version: "21.26.4",
                client_id: 5,
                innertube_host: "www.youtube.com",
                user_agent: Some(
                    "com.google.ios.youtube/21.26.4 (iPhone16,2; U; CPU iOS 18_3_2 like Mac OS X;)",
                ),
                os_name: Some("iPhone"),
                os_version: Some("18.3.2.22D82"),
                device_make: Some("Apple"),
                device_model: Some("iPhone16,2"),
                android_sdk_version: None,
                require_js_player: false,
                supports_cookies: false,
            },
            Self::IosProducer => InnertubeClientConfig {
                kind: Self::IosProducer,
                key: "ios_producer",
                client_name: "IOS_PRODUCER",
                client_version: "0.147.945",
                client_id: 92,
                innertube_host: "www.youtube.com",
                user_agent: Some(
                    "com.google.ios.youtubeproducer/0.147.945 (iPhone16,2; U; CPU iOS 18_3_2 like Mac OS X;)",
                ),
                os_name: Some("iPhone"),
                os_version: Some("18.3.2.22D82"),
                device_make: Some("Apple"),
                device_model: Some("iPhone16,2"),
                android_sdk_version: None,
                require_js_player: false,
                supports_cookies: false,
            },
            Self::Tv => InnertubeClientConfig {
                kind: Self::Tv,
                key: "tv",
                client_name: "TVHTML5",
                client_version: "7.20260707.07.00",
                client_id: 7,
                innertube_host: "www.youtube.com",
                user_agent: Some(
                    "Mozilla/5.0 (ChromiumStylePlatform) Cobalt/25.lts.30.1034943-gold (unlike Gecko), Unknown_TV_Unknown_0/Unknown (Unknown, Unknown)",
                ),
                os_name: None,
                os_version: None,
                device_make: None,
                device_model: None,
                android_sdk_version: None,
                require_js_player: true,
                supports_cookies: true,
            },
            Self::Mweb => InnertubeClientConfig {
                kind: Self::Mweb,
                key: "mweb",
                client_name: "MWEB",
                client_version: "2.20260708.05.00",
                client_id: 2,
                innertube_host: "www.youtube.com",
                user_agent: Some(
                    "Mozilla/5.0 (iPad; CPU OS 16_7_10 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/16.6 Mobile/15E148 Safari/604.1,gzip(gfe)",
                ),
                os_name: None,
                os_version: None,
                device_make: None,
                device_model: None,
                android_sdk_version: None,
                require_js_player: true,
                supports_cookies: true,
            },
        }
    }

    /// Look up a client by its `yt-dlp` key (`"web"`, `"android"`, `"android_vr"`, `"ios"`, `"ios_producer"`, `"tv"`, `"mweb"`).
    pub fn from_key(key: &str) -> Option<Self> {
        match key.to_ascii_lowercase().as_str() {
            "web" => Some(Self::Web),
            "android" => Some(Self::Android),
            "android_vr" => Some(Self::AndroidVr),
            "ios" => Some(Self::Ios),
            "ios_producer" => Some(Self::IosProducer),
            "tv" => Some(Self::Tv),
            "mweb" => Some(Self::Mweb),
            _ => None,
        }
    }

    /// All primary Innertube clients.
    pub const fn all() -> &'static [Self] {
        &[
            Self::Web,
            Self::Android,
            Self::AndroidVr,
            Self::Ios,
            Self::IosProducer,
            Self::Tv,
            Self::Mweb,
        ]
    }
}

impl InnertubeClientConfig {
    /// Build the Innertube `context` JSON object sent in `/youtubei/v1/player` requests.
    pub fn to_context_json(&self) -> Value {
        let mut client = serde_json::Map::new();
        client.insert("clientName".to_owned(), json!(self.client_name));
        client.insert("clientVersion".to_owned(), json!(self.client_version));
        if let Some(ua) = self.user_agent {
            client.insert("userAgent".to_owned(), json!(ua));
        }
        if let Some(os) = self.os_name {
            client.insert("osName".to_owned(), json!(os));
        }
        if let Some(osv) = self.os_version {
            client.insert("osVersion".to_owned(), json!(osv));
        }
        if let Some(make) = self.device_make {
            client.insert("deviceMake".to_owned(), json!(make));
        }
        if let Some(model) = self.device_model {
            client.insert("deviceModel".to_owned(), json!(model));
        }
        if let Some(sdk) = self.android_sdk_version {
            client.insert("androidSdkVersion".to_owned(), json!(sdk));
        }
        json!({ "client": Value::Object(client) })
    }
}
