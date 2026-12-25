use crate::omnibox::extract_host;
use crate::storage::now_unix_secs;
use adblock::engine::Engine;
use adblock::lists::{FilterSet, ParseOptions};
use adblock::request::Request;
use adblock::resources::Resource;
use std::fs;
use std::net::IpAddr;
use std::path::Path;
use std::time::Duration;
use url::Url;

const DEFAULT_FILTER_LIST_URLS: &[(&str, &str)] = &[
    ("easylist.txt", "https://easylist.to/easylist/easylist.txt"),
    (
        "easyprivacy.txt",
        "https://easylist.to/easylist/easyprivacy.txt",
    ),
    (
        "ubo-filters.txt",
        "https://raw.githubusercontent.com/uBlockOrigin/uAssets/master/filters/filters.txt",
    ),
    (
        "ubo-quick-fixes.txt",
        "https://raw.githubusercontent.com/uBlockOrigin/uAssets/master/filters/quick-fixes.txt",
    ),
    (
        "brave-specific.txt",
        "https://raw.githubusercontent.com/brave/adblock-lists/master/brave-lists/brave-specific.txt",
    ),
];

const BRAVE_RESOURCES_FILE: &str = "resources.json";
const ENGINE_SNAPSHOT_FILE: &str = "engine.dat";
const BRAVE_RESOURCES_URL: &str =
    "https://raw.githubusercontent.com/brave/adblock-resources/master/dist/resources.json";

/// Implements the same YouTube ad-metadata pruning performed by uBlock Origin / Brave's
/// `json-prune` and `set` scriptlets (`adPlacements`, `playerAds`, `adSlots`) on
/// `youtube.com` before the player reads `ytInitialPlayerResponse` or `/youtubei/v1/player`.
const YOUTUBE_JSON_PRUNE_JS: &str = r#"
  if (h === 'youtube.com' || h.endsWith('.youtube.com')) {
    if (!window.__mybrowserYtShield) {
      window.__mybrowserYtShield = true;
      const AD_KEYS = ['adPlacements', 'playerAds', 'adSlots', 'adBreakHeartbeatParams'];
      const stripAdKeys = (obj) => {
        if (!obj || typeof obj !== 'object') return obj;
        const looksLikePlayer =
          'videoDetails' in obj || 'streamingData' in obj || 'playabilityStatus' in obj;
        if (looksLikePlayer) {
          for (const k of AD_KEYS) {
            if (k in obj) {
              try { delete obj[k]; } catch (_e) { obj[k] = undefined; }
            }
          }
        }
        if (obj.playerResponse && typeof obj.playerResponse === 'object') {
          stripAdKeys(obj.playerResponse);
        }
        return obj;
      };

      // 1. Guard window.ytInitialPlayerResponse assignment.
      try {
        let ytResp = stripAdKeys(window.ytInitialPlayerResponse);
        Object.defineProperty(window, 'ytInitialPlayerResponse', {
          configurable: true,
          enumerable: true,
          get() { return ytResp; },
          set(val) { ytResp = stripAdKeys(val); },
        });
      } catch (_e) {}

      // 2. Prune ad keys in JSON.parse results for player payloads.
      try {
        const origParse = JSON.parse;
        JSON.parse = function () {
          const parsed = origParse.apply(this, arguments);
          return stripAdKeys(parsed);
        };
      } catch (_e) {}

      // 3. Prune /youtubei/v1/player fetch responses.
      try {
        const origFetch = window.fetch;
        if (typeof origFetch === 'function') {
          window.fetch = async function (...args) {
            const resp = await origFetch.apply(this, args);
            try {
              const reqUrl = typeof args[0] === 'string' ? args[0] : (args[0] && args[0].url) || '';
              if (reqUrl.includes('/youtubei/v1/player')) {
                const ct = (resp.headers.get('content-type') || '').toLowerCase();
                if (!resp.ok || !ct.includes('json')) return resp;
                const clone = resp.clone();
                const data = await clone.json();
                stripAdKeys(data);
                const headers = new Headers(resp.headers);
                headers.delete('content-length');
                headers.delete('content-encoding');
                return new Response(JSON.stringify(data), {
                  status: resp.status,
                  statusText: resp.statusText,
                  headers,
                });
              }
            } catch (_e) {}
            return resp;
          };
        }
      } catch (_e) {}

      // 4. Prune /youtubei/v1/player XHR responses.
      try {
        const origOpen = XMLHttpRequest.prototype.open;
        XMLHttpRequest.prototype.open = function (method, url) {
          this.__mbUrl = typeof url === 'string' ? url : '';
          return origOpen.apply(this, arguments);
        };
        const respDesc = Object.getOwnPropertyDescriptor(XMLHttpRequest.prototype, 'response');
        const textDesc = Object.getOwnPropertyDescriptor(XMLHttpRequest.prototype, 'responseText');
        if (textDesc && textDesc.get) {
          Object.defineProperty(XMLHttpRequest.prototype, 'responseText', {
            configurable: true,
            get() {
              const raw = textDesc.get.call(this);
              try {
                if (this.__mbUrl && this.__mbUrl.includes('/youtubei/v1/player') && raw && raw.includes('ad')) {
                  return JSON.stringify(stripAdKeys(JSON.parse(raw)));
                }
              } catch (_e) {}
              return raw;
            },
          });
        }
        if (respDesc && respDesc.get) {
          Object.defineProperty(XMLHttpRequest.prototype, 'response', {
            configurable: true,
            get() {
              const raw = respDesc.get.call(this);
              try {
                if (this.__mbUrl && this.__mbUrl.includes('/youtubei/v1/player')) {
                  if (typeof raw === 'string' && raw.includes('ad')) {
                    return JSON.stringify(stripAdKeys(JSON.parse(raw)));
                  }
                  if (raw && typeof raw === 'object') {
                    return stripAdKeys(raw);
                  }
                }
              } catch (_e) {}
              return raw;
            },
          });
        }
      } catch (_e) {}
    }
  }
"#;

const MAX_FILTER_LIST_BYTES: u64 = 25 * 1024 * 1024;

const BUILTIN_RULES: &[&str] = &[
    // Common ad networks & cross-site trackers (active offline immediately).
    "||doubleclick.net^",
    "||googlesyndication.com^",
    "||googleadservices.com^",
    "||google-analytics.com^",
    "||googletagmanager.com^",
    "||googletagservices.com^",
    "||adservice.google.com^",
    "||pagead2.googlesyndication.com^",
    "||connect.facebook.net/en_US/fbevents.js",
    "||pixel.facebook.com^",
    "||analytics.tiktok.com^",
    "||ads.tiktok.com^",
    "||ads-api.twitter.com^",
    "||analytics.twitter.com^",
    "||static.ads-twitter.com^",
    "||bat.bing.com^",
    "||criteo.com^",
    "||criteo.net^",
    "||taboola.com^",
    "||outbrain.com^",
    "||scorecardresearch.com^",
    "||quantserve.com^",
    "||adnxs.com^",
    "||pubmatic.com^",
    "||rubiconproject.com^",
    "||openx.net^",
    "||casalemedia.com^",
    "||advertising.com^",
    "||amazon-adsystem.com^",
    "||moatads.com^",
    "||chartbeat.com^",
    "||hotjar.com^",
    "||fullstory.com^",
    "||clarity.ms^",
    "||branch.io^",
    "||mixpanel.com^",
    "||segment.io^",
    "||segment.com^",
    "||amplitude.com^",
    "||adroll.com^",
    "||mediavine.com^",
    "||zedo.com^",
    "||popads.net^",
    "||propellerads.com^",
    "||revcontent.com^",
    "||mgid.com^",
    "||histats.com^",
    "||statcounter.com^",
    "||2mdn.net^",
    "||innovid.com^",
    "||adsafeprotected.com^",
    "||serving-sys.com^",
    "||fwmrm.net^",
    "||spotxchange.com^",
    "||imrworldwide.com^",
    "||bluekai.com^",
    "||demdex.net^",
    "||krxd.net^",
    "||adsrvr.org^",
    "||teads.tv^",
    "||sharethrough.com^",
    "||lijit.com^",
    "||33across.com^",
    "||tpc.googlesyndication.com^",
    "||static.doubleclick.net^",
    "||jnn-pa.googleapis.com^",
    "||google.com/pagead/",
    // YouTube first-party ad/tracking endpoints (does not block video streams).
    "||youtube.com/pagead/",
    "||youtube.com/api/stats/ads",
    "||youtube.com/ptracking",
    "||youtube.com/youtubei/v1/player/ad_break",
    // Generic cosmetic hiding selectors.
    "##.adsbygoogle",
    "##ins.adsbygoogle",
    "##div[id^=\"google_ads_iframe_\"]",
    "##div[data-ad-slot]",
    "##iframe[src*=\"doubleclick.net\"]",
    // YouTube feed/banner/sidebar ad containers.
    "youtube.com##ytd-ad-slot-renderer",
    "youtube.com##ytd-in-feed-ad-layout-renderer",
    "youtube.com##ytd-banner-promo-renderer",
    "youtube.com##ytd-statement-banner-renderer",
    "youtube.com##ytd-promoted-sparkles-web-renderer",
    "youtube.com##ytd-action-companion-ad-renderer",
    "youtube.com##ytd-display-ad-renderer",
    "youtube.com###masthead-ad",
    "youtube.com###player-ads",
    "youtube.com##.ytp-ad-overlay-container",
    "youtube.com##.ytp-ad-text-overlay",
    "youtube.com##ytd-engagement-panel-section-list-renderer[target-id=\"engagement-panel-ads\"]",
    "youtube.com##ytd-mealbar-promo-renderer",
];

const TRACKING_QUERY_PARAMS: &[&str] = &[
    "fbclid",
    "gclid",
    "gclsrc",
    "dclid",
    "msclkid",
    "mc_cid",
    "mc_eid",
    "igshid",
    "yclid",
    "twclid",
    "_hsenc",
    "_hsmi",
    "mkt_tok",
    "oly_anon_id",
    "oly_enc_id",
    "vero_id",
    "s_kwcid",
];

#[derive(Debug, PartialEq, Eq)]
pub enum NetworkDecision {
    Allow,
    Block,
    Redirect { content_type: String, body: Vec<u8> },
}

pub struct ShieldsEngine {
    engine: Engine,
    pub filter_status: String,
    pub last_filter_update: u64,
    #[cfg(test)]
    pub resources_loaded: bool,
}

impl ShieldsEngine {
    /// Ultra-fast (<1ms) startup baseline engine so the browser window opens immediately.
    pub fn new_baseline(last_filter_update: u64) -> Self {
        let mut filter_set = FilterSet::new(false);
        filter_set.add_filter_list(BUILTIN_RULES.join("\n"), ParseOptions::default());
        Self {
            engine: Engine::new_with_filter_set(filter_set),
            filter_status: "Memuat daftar filter lokal...".to_string(),
            last_filter_update,
            #[cfg(test)]
            resources_loaded: false,
        }
    }

    /// Reads cached snapshot/resources bytes off-thread without touching `!Send` `Engine`.
    pub fn read_cache_payload(cache_dir: &Path) -> (Option<Vec<u8>>, Option<String>, usize) {
        let dat_bytes = fs::read(cache_dir.join(ENGINE_SNAPSHOT_FILE)).ok();
        let res_json = fs::read_to_string(cache_dir.join(BRAVE_RESOURCES_FILE)).ok();
        let list_count = fs::read_dir(cache_dir)
            .ok()
            .map(|entries| {
                entries
                    .flatten()
                    .filter(|e| e.path().extension().and_then(|x| x.to_str()) == Some("txt"))
                    .count()
            })
            .unwrap_or(0);
        (dat_bytes, res_json, list_count)
    }

    /// Fast flatbuffer deserialization (~10-20ms) instead of reparsing 150k+ text lines on startup.
    pub fn try_from_snapshot(
        dat_bytes: &[u8],
        res_json: Option<&str>,
        list_count: usize,
        last_filter_update: u64,
    ) -> Option<Self> {
        let mut engine = Engine::default();
        engine.deserialize(dat_bytes).ok()?;
        let mut resources_loaded = false;
        if let Some(json) = res_json {
            if let Ok(resources) = serde_json::from_str::<Vec<Resource>>(json) {
                if !resources.is_empty() {
                    engine.use_resources(resources);
                    resources_loaded = true;
                }
            }
        }
        let filter_status = if list_count > 0 && resources_loaded {
            format!("Aktif: {list_count} daftar filter + scriptlet Brave")
        } else if list_count > 0 {
            format!("Aktif: ruleset bawaan + {list_count} daftar filter lokal")
        } else {
            "Aktif: ruleset bawaan (offline)".to_string()
        };
        Some(Self {
            engine,
            filter_status,
            last_filter_update,
            #[cfg(test)]
            resources_loaded,
        })
    }

    pub fn load_with_cache(cache_dir: &Path, last_filter_update: u64) -> Self {
        let mut filter_set = FilterSet::new(false);
        let baseline = BUILTIN_RULES.join("\n");
        filter_set.add_filter_list(baseline, ParseOptions::default());

        let mut loaded_files = 0usize;
        if let Ok(entries) = fs::read_dir(cache_dir) {
            for entry in entries.flatten() {
                let path = entry.path();
                if path.extension().and_then(|e| e.to_str()) != Some("txt") {
                    continue;
                }
                if let Ok(content) = fs::read_to_string(&path) {
                    if !content.trim().is_empty() {
                        filter_set.add_filter_list(content, ParseOptions::default());
                        loaded_files += 1;
                    }
                }
            }
        }

        let mut engine = Engine::new_with_filter_set(filter_set);

        // Persist compiled flatbuffer snapshot so subsequent launches deserialize in milliseconds.
        if loaded_files > 0 {
            let dat = engine.serialize();
            if !dat.is_empty() {
                let _ = write_bytes_atomic(&cache_dir.join(ENGINE_SNAPSHOT_FILE), &dat);
            }
        }

        let mut resources_loaded = false;
        let res_path = cache_dir.join(BRAVE_RESOURCES_FILE);
        if let Ok(res_json) = fs::read_to_string(&res_path) {
            if let Ok(resources) = serde_json::from_str::<Vec<Resource>>(&res_json) {
                if !resources.is_empty() {
                    engine.use_resources(resources);
                    resources_loaded = true;
                }
            }
        }

        let filter_status = if loaded_files > 0 && resources_loaded {
            format!("Aktif: {loaded_files} daftar filter + scriptlet Brave")
        } else if loaded_files > 0 {
            format!("Aktif: ruleset bawaan + {loaded_files} daftar filter lokal")
        } else {
            "Aktif: ruleset bawaan (offline)".to_string()
        };

        Self {
            engine,
            filter_status,
            last_filter_update,
            #[cfg(test)]
            resources_loaded,
        }
    }

    pub fn decide_network(
        &self,
        url: &str,
        source_url: &str,
        request_type: &str,
        method: &str,
    ) -> NetworkDecision {
        let src = if source_url.is_empty() || source_url.starts_with("http://mybrowser.localhost") {
            url
        } else {
            source_url
        };
        let Ok(req) = Request::new(url, src, request_type, method) else {
            return NetworkDecision::Allow;
        };
        let res = self.engine.check_network_request(&req);
        if let Some(redirect_uri) = res.redirect.as_deref() {
            if res.exception.is_none() {
                if let Some((content_type, body)) = decode_data_uri(redirect_uri) {
                    return NetworkDecision::Redirect { content_type, body };
                }
            }
        }
        if res.should_block() {
            NetworkDecision::Block
        } else {
            NetworkDecision::Allow
        }
    }

    #[cfg(test)]
    pub fn check_network(
        &self,
        url: &str,
        source_url: &str,
        request_type: &str,
        method: &str,
    ) -> bool {
        !matches!(
            self.decide_network(url, source_url, request_type, method),
            NetworkDecision::Allow
        )
    }

    pub fn document_rewritten_url(&self, url: &str) -> Option<String> {
        let req = Request::new(url, url, "document", "GET").ok()?;
        let res = self.engine.check_network_request(&req);
        res.rewritten_url.filter(|u| u != url)
    }

    pub fn cosmetic_css_for_url(&self, url: &str) -> Option<String> {
        if !url.starts_with("http://") && !url.starts_with("https://") {
            return None;
        }
        let resources = self.engine.url_cosmetic_resources(url);
        format_cosmetic_css(&resources.hide_selectors)
    }

    /// Builds a host-guarded document-start script containing Brave/uBO scriptlets
    /// (`##+js(...)`) and cosmetic hiding CSS for `url`.
    pub fn document_start_script_for_url(
        &self,
        url: &str,
        cosmetic_enabled: bool,
    ) -> Option<(String, String)> {
        if !url.starts_with("http://") && !url.starts_with("https://") {
            return None;
        }
        let host = extract_host(url)?;
        let resources = self.engine.url_cosmetic_resources(url);

        let is_youtube = host == "youtube.com" || host.ends_with(".youtube.com");
        let scriptlet_js = resources.injected_script.trim();
        let css_opt = if cosmetic_enabled {
            format_cosmetic_css(&resources.hide_selectors)
        } else {
            None
        };

        if !is_youtube && scriptlet_js.is_empty() && css_opt.is_none() {
            return None;
        }

        let host_json = serde_json::to_string(&host).ok()?;
        let mut body = String::new();
        body.push_str("(() => {\n");
        body.push_str(&format!(
            "  const targetHost = {host_json};\n\
               const h = (location.hostname || '').toLowerCase();\n\
               if (h !== targetHost && !h.endsWith('.' + targetHost)) return;\n"
        ));

        if is_youtube {
            body.push_str(YOUTUBE_JSON_PRUNE_JS);
            body.push('\n');
        }

        if !scriptlet_js.is_empty() {
            body.push_str("  try {\n");
            body.push_str(scriptlet_js);
            body.push_str("\n  } catch (_e) {}\n");
        }

        if let Some(css) = css_opt {
            let css_json = serde_json::to_string(&css).ok()?;
            body.push_str(&format!(
                "  const injectCss = () => {{\n\
                     const id = '__mybrowser_cosmetic';\n\
                     if (document.getElementById(id)) return;\n\
                     const root = document.head || document.documentElement;\n\
                     if (!root) return;\n\
                     const s = document.createElement('style');\n\
                     s.id = id;\n\
                     s.textContent = {css_json};\n\
                     root.appendChild(s);\n\
                   }};\n\
                   injectCss();\n\
                   if (document.readyState === 'loading') {{\n\
                     document.addEventListener('DOMContentLoaded', injectCss, {{ once: true }});\n\
                   }}\n"
            ));
        }

        body.push_str("})();");
        Some((host, body))
    }

    pub fn needs_auto_update(cache_dir: &Path, last_filter_update: u64) -> bool {
        let has_easylist = cache_dir.join("easylist.txt").exists();
        let has_quick_fixes = cache_dir.join("ubo-quick-fixes.txt").exists();
        let has_resources = cache_dir.join(BRAVE_RESOURCES_FILE).exists();
        if !has_easylist || !has_quick_fixes || !has_resources {
            return true;
        }
        let now = now_unix_secs();
        last_filter_update == 0 || now.saturating_sub(last_filter_update) > 2 * 86_400
    }

    pub fn download_filter_lists(
        cache_dir: &Path,
        custom_url: &str,
    ) -> Result<(String, u64), String> {
        fs::create_dir_all(cache_dir).map_err(|e| format!("Gagal membuat cache dir: {e}"))?;

        let agent: ureq::Agent = ureq::Agent::config_builder()
            .tls_config(
                ureq::tls::TlsConfig::builder()
                    .provider(ureq::tls::TlsProvider::NativeTls)
                    .root_certs(ureq::tls::RootCerts::PlatformVerifier)
                    .build(),
            )
            .timeout_global(Some(Duration::from_secs(45)))
            .build()
            .into();

        let mut downloaded = 0usize;
        let mut errors = Vec::new();

        for (file_name, url) in DEFAULT_FILTER_LIST_URLS {
            match fetch_text(&agent, url) {
                Ok(text) => {
                    let target = cache_dir.join(file_name);
                    if let Err(err) = write_text_atomic(&target, &text) {
                        errors.push(format!("{file_name}: {err}"));
                    } else {
                        downloaded += 1;
                    }
                }
                Err(err) => errors.push(format!("{file_name}: {err}")),
            }
        }

        // Download Brave's scriptlet/redirect resource bundle (enables ##+js rules).
        match fetch_text(&agent, BRAVE_RESOURCES_URL) {
            Ok(json_text) => {
                if serde_json::from_str::<Vec<Resource>>(&json_text).is_ok() {
                    let target = cache_dir.join(BRAVE_RESOURCES_FILE);
                    if let Err(err) = write_text_atomic(&target, &json_text) {
                        errors.push(format!("{BRAVE_RESOURCES_FILE}: {err}"));
                    } else {
                        downloaded += 1;
                    }
                } else {
                    errors.push(format!("{BRAVE_RESOURCES_FILE}: format JSON tidak cocok"));
                }
            }
            Err(err) => errors.push(format!("{BRAVE_RESOURCES_FILE}: {err}")),
        }

        let trimmed_custom = custom_url.trim();
        if !trimmed_custom.is_empty() && trimmed_custom.starts_with("https://") {
            match fetch_text(&agent, trimmed_custom) {
                Ok(text) => {
                    let target = cache_dir.join("custom.txt");
                    if let Err(err) = write_text_atomic(&target, &text) {
                        errors.push(format!("custom.txt: {err}"));
                    } else {
                        downloaded += 1;
                    }
                }
                Err(err) => errors.push(format!("custom.txt: {err}")),
            }
        } else if !trimmed_custom.is_empty() {
            errors.push("URL filter kustom harus menggunakan https://".into());
        }

        if downloaded == 0 {
            let msg = format!(
                "Tidak ada daftar filter yang berhasil diperbarui ({})",
                errors.join("; ")
            );
            let _ = fs::write(cache_dir.join("last_status.log"), &msg);
            return Err(msg);
        }

        let now = now_unix_secs();
        // Drop old snapshot so next load rebuilds engine.dat from the freshly downloaded lists.
        let _ = fs::remove_file(cache_dir.join(ENGINE_SNAPSHOT_FILE));
        let status = if errors.is_empty() {
            format!("Diperbarui: {downloaded} paket filter & scriptlet Brave aktif")
        } else {
            format!(
                "Diperbarui sebagian ({downloaded} berhasil, {} gagal)",
                errors.len()
            )
        };
        let _ = fs::write(cache_dir.join("last_status.log"), &status);
        Ok((status, now))
    }
}

fn format_cosmetic_css(hide_selectors: &std::collections::HashSet<String>) -> Option<String> {
    if hide_selectors.is_empty() {
        return None;
    }
    let mut selectors: Vec<&str> = hide_selectors
        .iter()
        .map(String::as_str)
        .filter(|s| !s.is_empty() && !s.contains("</style") && s.len() < 300)
        .collect();
    selectors.sort_unstable();
    if selectors.is_empty() {
        return None;
    }
    selectors.truncate(800);
    Some(format!(
        "{} {{ display: none !important; }}",
        selectors.join(", ")
    ))
}

fn fetch_text(agent: &ureq::Agent, url: &str) -> Result<String, String> {
    let mut response = agent
        .get(url)
        .call()
        .map_err(|e| format!("request gagal: {e}"))?;
    let body = response
        .body_mut()
        .with_config()
        .limit(MAX_FILTER_LIST_BYTES)
        .read_to_string()
        .map_err(|e| format!("baca respons gagal: {e}"))?;
    if body.len() < 16 {
        return Err("isi filter terlalu pendek".into());
    }
    Ok(body)
}

fn write_text_atomic(path: &Path, content: &str) -> std::io::Result<()> {
    write_bytes_atomic(path, content.as_bytes())
}

fn write_bytes_atomic(path: &Path, content: &[u8]) -> std::io::Result<()> {
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("list.bin");
    let tmp = path.with_file_name(format!(".{name}.tmp.{}", std::process::id()));
    fs::write(&tmp, content)?;
    fs::rename(&tmp, path)?;
    Ok(())
}

pub fn decode_data_uri(uri: &str) -> Option<(String, Vec<u8>)> {
    let rest = uri.strip_prefix("data:")?;
    let (meta, payload) = rest.split_once(',')?;
    if let Some(mime_raw) = meta.strip_suffix(";base64") {
        let mime = if mime_raw.trim().is_empty() {
            "application/octet-stream".to_string()
        } else {
            mime_raw.trim().to_string()
        };
        let bytes = base64_decode(payload)?;
        Some((mime, bytes))
    } else {
        let mime = if meta.trim().is_empty() {
            "text/plain; charset=utf-8".to_string()
        } else {
            meta.trim().to_string()
        };
        Some((mime, payload.as_bytes().to_vec()))
    }
}

fn base64_decode(input: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(input.len() * 3 / 4);
    let mut buf = 0u32;
    let mut bits = 0u32;
    for b in input.bytes() {
        let val = match b {
            b'A'..=b'Z' => (b - b'A') as u32,
            b'a'..=b'z' => (b - b'a' + 26) as u32,
            b'0'..=b'9' => (b - b'0' + 52) as u32,
            b'+' => 62,
            b'/' => 63,
            b'=' => break,
            b' ' | b'\n' | b'\r' | b'\t' => continue,
            _ => return None,
        };
        buf = (buf << 6) | val;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push(((buf >> bits) & 0xFF) as u8);
        }
    }
    Some(out)
}

pub fn strip_tracking_params(raw_url: &str) -> Option<String> {
    let mut parsed = Url::parse(raw_url).ok()?;
    if parsed.scheme() != "http" && parsed.scheme() != "https" {
        return None;
    }
    if parsed.query().is_none() {
        return None;
    }

    let original_pairs: Vec<(String, String)> = parsed
        .query_pairs()
        .map(|(k, v)| (k.into_owned(), v.into_owned()))
        .collect();
    let kept: Vec<(String, String)> = original_pairs
        .iter()
        .filter(|(k, _)| !is_tracking_param(k))
        .cloned()
        .collect();

    if kept.len() == original_pairs.len() {
        return None;
    }

    if kept.is_empty() {
        parsed.set_query(None);
    } else {
        let mut ser = parsed.query_pairs_mut();
        ser.clear();
        for (k, v) in kept {
            ser.append_pair(&k, &v);
        }
    }
    Some(parsed.into())
}

fn is_tracking_param(key: &str) -> bool {
    let lower = key.to_ascii_lowercase();
    lower.starts_with("utm_") || TRACKING_QUERY_PARAMS.contains(&lower.as_str())
}

pub fn maybe_upgrade_https(raw_url: &str) -> Option<String> {
    let mut parsed = Url::parse(raw_url).ok()?;
    if parsed.scheme() != "http" {
        return None;
    }
    let host = parsed.host_str()?;
    if is_local_or_private_host(host) {
        return None;
    }
    parsed.set_scheme("https").ok()?;
    Some(parsed.into())
}

pub fn is_local_or_private_host(host: &str) -> bool {
    let lower = host.to_ascii_lowercase();
    if lower == "localhost"
        || lower.ends_with(".localhost")
        || lower.ends_with(".local")
    {
        return true;
    }
    let clean = lower.trim_matches(['[', ']']);
    if let Ok(ip) = clean.parse::<IpAddr>() {
        return match ip {
            IpAddr::V4(v4) => v4.is_loopback() || v4.is_private() || v4.is_link_local(),
            IpAddr::V6(v6) => v6.is_loopback(),
        };
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blocks_known_trackers_and_allows_normal_sites() {
        let tmp = std::env::temp_dir().join(format!("mybrowser_shields_empty_{}", std::process::id()));
        let shields = ShieldsEngine::load_with_cache(&tmp, 0);

        assert!(shields.check_network(
            "https://www.google-analytics.com/analytics.js",
            "https://news.example.com/",
            "script",
            "GET"
        ));
        assert!(shields.check_network(
            "https://securepubads.g.doubleclick.net/tag/js/gpt.js",
            "https://news.example.com/",
            "script",
            "GET"
        ));
        assert!(!shields.check_network(
            "https://www.rust-lang.org/static/images/rust-logo.svg",
            "https://www.rust-lang.org/",
            "image",
            "GET"
        ));
        assert!(shields.check_network(
            "https://www.youtube.com/pagead/viewthroughconversion/123/",
            "https://www.youtube.com/watch?v=abc",
            "xmlhttprequest",
            "GET"
        ));
        assert!(shields.check_network(
            "https://www.youtube.com/api/stats/ads?ns=yt",
            "https://www.youtube.com/watch?v=abc",
            "xmlhttprequest",
            "GET"
        ));
        assert!(!shields.check_network(
            "https://www.youtube.com/watch?v=dQw4w9WgXcQ",
            "https://www.youtube.com/",
            "document",
            "GET"
        ));
    }

    #[test]
    fn strips_tracking_query_params_without_breaking_real_params() {
        assert_eq!(
            strip_tracking_params(
                "https://example.com/article?id=7&utm_source=x&utm_medium=social&fbclid=abc"
            )
            .as_deref(),
            Some("https://example.com/article?id=7")
        );
        assert_eq!(
            strip_tracking_params("https://example.com/?gclid=123").as_deref(),
            Some("https://example.com/")
        );
        assert_eq!(
            strip_tracking_params("https://example.com/search?q=rust&page=2"),
            None
        );
    }

    #[test]
    fn upgrades_public_http_but_skips_local_and_private() {
        assert_eq!(
            maybe_upgrade_https("http://example.com/path").as_deref(),
            Some("https://example.com/path")
        );
        assert_eq!(maybe_upgrade_https("http://localhost:3000/"), None);
        assert_eq!(maybe_upgrade_https("http://127.0.0.1:8080/"), None);
        assert_eq!(maybe_upgrade_https("http://192.168.1.1/"), None);
        assert_eq!(maybe_upgrade_https("http://mybrowser.localhost/newtab"), None);
    }

    #[test]
    fn returns_cosmetic_css_for_http_pages() {
        let tmp = std::env::temp_dir().join(format!("mybrowser_shields_cos_{}", std::process::id()));
        let shields = ShieldsEngine::load_with_cache(&tmp, 0);
        let css = shields
            .cosmetic_css_for_url("https://example.com/")
            .expect("expected baseline cosmetic rules");
        assert!(css.contains(".adsbygoogle"));
        assert!(css.contains("display: none !important"));

        let yt_css = shields
            .cosmetic_css_for_url("https://www.youtube.com/watch?v=abc")
            .expect("expected youtube cosmetic rules");
        assert!(yt_css.contains("ytd-ad-slot-renderer"));
    }

    #[test]
    fn decodes_data_uri_base64() {
        let (mime, bytes) =
            decode_data_uri("data:application/javascript;base64,KCk9Pnt9").unwrap();
        assert_eq!(mime, "application/javascript");
        assert_eq!(bytes, b"()=>{}");
    }

    #[test]
    #[ignore]
    fn downloads_and_loads_brave_scriptlets_for_youtube() {
        let dir = crate::storage::AppPaths::discover_for_profile("default").shields_cache_dir;
        let (status, ts) = ShieldsEngine::download_filter_lists(&dir, "")
            .expect("live Brave/uBO download failed");
        println!("DOWNLOAD OK: {status} ts={ts}");
        let shields = ShieldsEngine::load_with_cache(&dir, ts);
        println!(
            "LOAD OK: {} resources_loaded={}",
            shields.filter_status, shields.resources_loaded
        );
        let yt = shields
            .document_start_script_for_url("https://www.youtube.com/watch?v=dQw4w9WgXcQ", true)
            .expect("expected youtube document-start script");
        println!("YT script host={} len={} bytes", yt.0, yt.1.len());
        assert!(shields.resources_loaded);
        assert!(yt.1.len() > 200);
    }
}
