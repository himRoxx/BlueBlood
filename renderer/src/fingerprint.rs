//! Browser identities. One identity is picked per render and used for both the
//! network layer (TLS, HTTP/2, headers) and what page JavaScript can observe.

use std::io::Read;
use wreq_util::{Emulation, Platform, Profile};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Family {
    Chrome,
    Edge,
    Firefox,
    Safari,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Os {
    Windows,
    Mac,
    Linux,
}

struct Preset {
    name: &'static str,
    weight: u32,
    family: Family,
    os: Os,
}

const fn preset(name: &'static str, weight: u32, family: Family, os: Os) -> Preset {
    Preset { name, weight, family, os }
}

const PRESETS: &[Preset] = &[
    preset("chrome-windows", 40, Family::Chrome, Os::Windows),
    preset("chrome-macos", 15, Family::Chrome, Os::Mac),
    preset("chrome-linux", 5, Family::Chrome, Os::Linux),
    preset("edge-windows", 10, Family::Edge, Os::Windows),
    preset("edge-macos", 2, Family::Edge, Os::Mac),
    preset("firefox-windows", 6, Family::Firefox, Os::Windows),
    preset("firefox-macos", 2, Family::Firefox, Os::Mac),
    preset("firefox-linux", 2, Family::Firefox, Os::Linux),
    preset("safari-macos", 12, Family::Safari, Os::Mac),
];

#[derive(Clone, Debug)]
pub struct Fingerprint {
    pub name: &'static str,
    pub family: Family,
    pub os: Os,
    profile: Profile,
    pub version: &'static str,
    pub user_agent: String,
    pub sec_ch_ua: Option<&'static str>,
    pub language: String,
    pub timezone: String,
    pub screen: (u32, u32),
    pub pixel_ratio: f64,
    pub cores: u32,
    pub device_memory: Option<u32>,
    pub gpu_vendor: &'static str,
    pub gpu_renderer: &'static str,
}

struct Rng(u64);

impl Rng {
    fn new() -> Self {
        let mut seed = [0u8; 8];
        let read = std::fs::File::open("/dev/urandom").and_then(|mut f| f.read_exact(&mut seed));
        if read.is_err() {
            let nanos = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos() as u64)
                .unwrap_or(1);
            seed = (nanos ^ u64::from(std::process::id())).to_le_bytes();
        }
        Rng(u64::from_le_bytes(seed) | 1)
    }

    fn below(&mut self, n: u32) -> u32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % u64::from(n)) as u32
    }

    fn pick<T: Copy>(&mut self, items: &[T]) -> T {
        items[self.below(items.len() as u32) as usize]
    }
}

pub fn names() -> impl Iterator<Item = &'static str> {
    PRESETS.iter().map(|p| p.name)
}

/// `query` is "random", a preset name, a browser ("chrome") or an OS ("windows").
pub fn select(query: &str, language: Option<&str>, timezone: Option<&str>) -> Result<Fingerprint, String> {
    let query = query.to_ascii_lowercase();
    let matching: Vec<&Preset> = PRESETS
        .iter()
        .filter(|p| {
            query == "random"
                || p.name == query
                || p.name.split('-').any(|part| part == query)
        })
        .collect();
    if matching.is_empty() {
        let all: Vec<&str> = names().collect();
        return Err(format!("unknown fingerprint '{query}' (try random, {})", all.join(", ")));
    }

    let mut rng = Rng::new();
    let mut ticket = rng.below(matching.iter().map(|p| p.weight).sum());
    let chosen = matching
        .iter()
        .find(|p| {
            if ticket < p.weight {
                true
            } else {
                ticket -= p.weight;
                false
            }
        })
        .unwrap_or(&matching[0]);
    Ok(build(chosen, &mut rng, language, timezone))
}

fn build(p: &Preset, rng: &mut Rng, language: Option<&str>, timezone: Option<&str>) -> Fingerprint {
    // Versions and client hints must match what wreq-util sends for the profile.
    let (profile, version, sec_ch_ua) = match p.family {
        Family::Chrome => rng.pick(&[
            (
                Profile::Chrome149,
                "149",
                Some(r#""Google Chrome";v="149", "Chromium";v="149", "Not)A;Brand";v="24""#),
            ),
            (
                Profile::Chrome148,
                "148",
                Some(r#""Chromium";v="148", "Google Chrome";v="148", "Not/A)Brand";v="99""#),
            ),
        ]),
        Family::Edge => (
            Profile::Edge148,
            "148",
            Some(r#""Chromium";v="148", "Microsoft Edge";v="148", "Not/A)Brand";v="99""#),
        ),
        Family::Firefox => rng.pick(&[
            (Profile::Firefox151, "151", None),
            (Profile::Firefox150, "150", None),
        ]),
        Family::Safari => rng.pick(&[
            (Profile::Safari26_4, "26.4", None),
            (Profile::Safari26_3, "26.3", None),
        ]),
    };

    let user_agent = match p.family {
        Family::Chrome | Family::Edge => {
            let system = match p.os {
                Os::Windows => "Windows NT 10.0; Win64; x64",
                Os::Mac => "Macintosh; Intel Mac OS X 10_15_7",
                Os::Linux => "X11; Linux x86_64",
            };
            let edge = if p.family == Family::Edge {
                format!(" Edg/{version}.0.0.0")
            } else {
                String::new()
            };
            format!("Mozilla/5.0 ({system}) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/{version}.0.0.0 Safari/537.36{edge}")
        }
        Family::Firefox => {
            let system = match p.os {
                Os::Windows => "Windows NT 10.0; Win64; x64",
                Os::Mac => "Macintosh; Intel Mac OS X 10.15",
                Os::Linux => "X11; Ubuntu; Linux x86_64",
            };
            format!("Mozilla/5.0 ({system}; rv:{version}.0) Gecko/20100101 Firefox/{version}.0")
        }
        Family::Safari => format!(
            "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/{version} Safari/605.1.15"
        ),
    };

    let (screen, pixel_ratio) = match p.os {
        Os::Windows => rng.pick(&[((1920, 1080), 1.0), ((1536, 864), 1.25), ((1366, 768), 1.0), ((2560, 1440), 1.0)]),
        Os::Mac => rng.pick(&[((1440, 900), 2.0), ((1512, 982), 2.0), ((1728, 1117), 2.0), ((1920, 1080), 1.0)]),
        Os::Linux => rng.pick(&[((1920, 1080), 1.0), ((2560, 1440), 1.0), ((1366, 768), 1.0)]),
    };
    let cores = match p.os {
        Os::Mac => rng.pick(&[8, 10, 12]),
        _ => rng.pick(&[4, 8, 12, 16]),
    };
    let device_memory = matches!(p.family, Family::Chrome | Family::Edge).then_some(8);
    let (gpu_vendor, gpu_renderer) = match (p.family, p.os) {
        (Family::Safari, _) => ("Apple Inc.", "Apple GPU"),
        (Family::Firefox, Os::Mac) => ("Apple", "Apple M1, or similar"),
        (Family::Firefox, Os::Windows) => (
            "Google Inc. (Intel)",
            "ANGLE (Intel, Intel(R) HD Graphics Direct3D11 vs_5_0 ps_5_0), or similar",
        ),
        (Family::Firefox, Os::Linux) => ("Intel", "Intel(R) HD Graphics, or similar"),
        (_, Os::Windows) => rng.pick(&[
            ("Google Inc. (Intel)", "ANGLE (Intel, Intel(R) UHD Graphics 630 (0x00003E92) Direct3D11 vs_5_0 ps_5_0, D3D11)"),
            ("Google Inc. (NVIDIA)", "ANGLE (NVIDIA, NVIDIA GeForce RTX 3060 (0x00002504) Direct3D11 vs_5_0 ps_5_0, D3D11)"),
            ("Google Inc. (AMD)", "ANGLE (AMD, AMD Radeon RX 6600 (0x000073FF) Direct3D11 vs_5_0 ps_5_0, D3D11)"),
        ]),
        (_, Os::Mac) => rng.pick(&[
            ("Google Inc. (Apple)", "ANGLE (Apple, ANGLE Metal Renderer: Apple M1, Unspecified Version)"),
            ("Google Inc. (Apple)", "ANGLE (Apple, ANGLE Metal Renderer: Apple M2, Unspecified Version)"),
        ]),
        (_, Os::Linux) => (
            "Google Inc. (Intel)",
            "ANGLE (Intel, Mesa Intel(R) UHD Graphics 620 (KBL GT2), OpenGL 4.6)",
        ),
    };

    // Proxies are not geolocated here, so the zone is a guess unless the caller sets it.
    let timezone = timezone.map(str::to_string).unwrap_or_else(|| {
        rng.pick(&["America/New_York", "America/Chicago", "America/Denver", "America/Los_Angeles"])
            .to_string()
    });

    Fingerprint {
        name: p.name,
        family: p.family,
        os: p.os,
        profile,
        version,
        user_agent,
        sec_ch_ua,
        language: language.unwrap_or("en-US").to_string(),
        timezone,
        screen,
        pixel_ratio,
        cores,
        device_memory,
        gpu_vendor,
        gpu_renderer,
    }
}

impl Fingerprint {
    pub fn emulation(&self) -> Emulation {
        let platform = match self.os {
            Os::Windows => Platform::Windows,
            Os::Mac => Platform::MacOS,
            Os::Linux => Platform::Linux,
        };
        Emulation::builder()
            .profile(self.profile)
            .platform(platform)
            .build()
    }

    pub fn is_chromium(&self) -> bool {
        matches!(self.family, Family::Chrome | Family::Edge)
    }

    pub fn languages(&self) -> Vec<String> {
        match self.language.split_once('-') {
            Some((base, _)) => vec![self.language.clone(), base.to_string()],
            None => vec![self.language.clone()],
        }
    }

    pub fn accept_language(&self) -> String {
        let q = if self.family == Family::Firefox { "0.5" } else { "0.9" };
        match self.language.split_once('-') {
            Some((base, _)) => format!("{},{base};q={q}", self.language),
            None => self.language.clone(),
        }
    }

    pub fn os_label(&self) -> &'static str {
        match self.os {
            Os::Windows => "Windows",
            Os::Mac => "macOS",
            Os::Linux => "Linux",
        }
    }
}
