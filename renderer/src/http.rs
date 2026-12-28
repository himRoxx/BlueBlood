use crate::fingerprint::Fingerprint;
use std::time::Duration;
use url::Url;
use wreq::header::{HeaderMap, HeaderName, HeaderValue};
use wreq::Proxy;

const MAX_BODY: usize = 16 * 1024 * 1024;

#[derive(Clone, Debug)]
pub struct FetchResult {
    pub ok: bool,
    pub status: u16,
    pub status_text: String,
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub body: String,
}

/// What a browser would be doing with this request; it changes the headers sent.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind<'a> {
    Navigate,
    Script { page: &'a str },
    Fetch { page: &'a str },
}

pub struct Http {
    client: wreq::Client,
    runtime: tokio::runtime::Runtime,
    pub fingerprint: Fingerprint,
}

impl Http {
    pub fn new(proxy: Option<&str>, timeout: Duration, fingerprint: Fingerprint) -> Result<Self, String> {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|e| e.to_string())?;
        let mut builder = wreq::Client::builder()
            .emulation(fingerprint.emulation())
            .timeout(timeout)
            .redirect(wreq::redirect::Policy::limited(20))
            .cookie_store(true);
        if let Some(proxy) = proxy {
            let proxy = Proxy::all(proxy).map_err(|e| format!("invalid proxy: {e}"))?;
            builder = builder.proxy(proxy);
        }
        let client = builder.build().map_err(|e| e.to_string())?;
        Ok(Self {
            client,
            runtime,
            fingerprint,
        })
    }

    pub fn get(&self, kind: Kind, url: &str) -> Result<FetchResult, String> {
        self.request(kind, "GET", url, &[], None)
    }

    pub fn request(
        &self,
        kind: Kind,
        method: &str,
        url: &str,
        headers: &[(String, String)],
        body: Option<&str>,
    ) -> Result<FetchResult, String> {
        let method = wreq::Method::from_bytes(method.as_bytes()).map_err(|e| e.to_string())?;
        let has_body_method = method != wreq::Method::GET && method != wreq::Method::HEAD;
        let mut req = self.client.request(method, url);
        let mut map = HeaderMap::new();
        match kind {
            Kind::Navigate => {
                if self.fingerprint.language != "en-US" {
                    put(&mut map, "accept-language", &self.fingerprint.accept_language());
                }
            }
            Kind::Script { page } => {
                req = req.default_headers(false);
                self.subresource_headers(&mut map, "script", "no-cors", page, url, false);
            }
            Kind::Fetch { page } => {
                req = req.default_headers(false);
                self.subresource_headers(&mut map, "empty", "cors", page, url, has_body_method);
            }
        }
        for (k, v) in headers {
            put(&mut map, k, v);
        }
        req = req.headers(map);
        if let Some(body) = body {
            req = req.body(body.to_string());
        }

        self.runtime.block_on(async {
            let resp = req.send().await.map_err(|e| e.to_string())?;
            let status = resp.status();
            let final_url = resp.uri().to_string();
            let mut out_headers = Vec::new();
            for (k, v) in resp.headers() {
                if let Ok(val) = v.to_str() {
                    out_headers.push((k.as_str().to_string(), val.to_string()));
                }
            }
            let bytes = resp.bytes().await.map_err(|e| e.to_string())?;
            if bytes.len() > MAX_BODY {
                return Err("response too large".to_string());
            }
            Ok(FetchResult {
                ok: status.is_success(),
                status: status.as_u16(),
                status_text: status.canonical_reason().unwrap_or("").to_string(),
                url: final_url,
                headers: out_headers,
                body: String::from_utf8_lossy(&bytes).into_owned(),
            })
        })
    }

    fn subresource_headers(
        &self,
        map: &mut HeaderMap,
        dest: &str,
        mode: &str,
        page: &str,
        url: &str,
        send_origin: bool,
    ) {
        let fp = &self.fingerprint;
        let page_url = Url::parse(page).ok();
        let origin = page_url.as_ref().map(|u| u.origin().ascii_serialization());
        let same_origin = match (&page_url, Url::parse(url)) {
            (Some(a), Ok(b)) => a.origin() == b.origin(),
            _ => false,
        };

        if let Some(hints) = fp.sec_ch_ua {
            put(map, "sec-ch-ua", hints);
            put(map, "sec-ch-ua-mobile", "?0");
            put(map, "sec-ch-ua-platform", &format!("\"{}\"", fp.os_label()));
        }
        put(map, "user-agent", &fp.user_agent);
        put(map, "accept", "*/*");
        put(map, "sec-fetch-site", if same_origin { "same-origin" } else { "cross-site" });
        put(map, "sec-fetch-mode", mode);
        put(map, "sec-fetch-dest", dest);
        if let Some(origin) = &origin {
            if same_origin {
                put(map, "referer", page);
            } else {
                put(map, "referer", &format!("{origin}/"));
            }
            if send_origin || (mode == "cors" && !same_origin) {
                put(map, "origin", origin);
            }
        }
        put(
            map,
            "accept-encoding",
            if fp.sec_ch_ua.is_none() && fp.user_agent.contains("Version/") {
                "gzip, deflate, br"
            } else {
                "gzip, deflate, br, zstd"
            },
        );
        put(map, "accept-language", &fp.accept_language());
    }
}

fn put(map: &mut HeaderMap, name: &str, value: &str) {
    if let (Ok(name), Ok(value)) = (HeaderName::from_bytes(name.as_bytes()), HeaderValue::from_str(value)) {
        map.insert(name, value);
    }
}

pub fn resolve_url(base: &str, href: &str) -> Option<String> {
    let base = Url::parse(base).ok()?;
    base.join(href).ok().map(|u| u.to_string())
}
