mod dom;
mod fingerprint;
mod http;
mod js;
mod select;

use http::Http;
use js::Renderer;
use std::env;
use std::process;
use std::time::Duration;

fn usage() -> ! {
    eprintln!("usage: render [--proxy URL] [--quiet] fetch URL [--dump html] [--wait-until networkidle0] [--timeout 30]");
    eprintln!("              [--fingerprint random|NAME] [--lang en-US] [--timezone Area/City]");
    eprintln!("       render fingerprints");
    process::exit(2);
}

fn env_value(name: &str) -> Option<String> {
    env::var(name).ok().filter(|v| !v.is_empty())
}

fn main() {
    let mut args = env::args().skip(1);
    let mut proxy = None;
    let mut quiet = false;
    let mut command = false;
    let mut url = None;
    let mut dump = "html".to_string();
    let mut wait_until = "load".to_string();
    let mut timeout_secs = 30u64;
    let mut identity = env_value("BB_FINGERPRINT").unwrap_or_else(|| "random".into());
    let mut language = env_value("BB_LANG");
    let mut timezone = env_value("BB_TZ");

    while let Some(arg) = args.next() {
        let mut value = || args.next().unwrap_or_else(|| usage());
        match arg.as_str() {
            "--proxy" => proxy = Some(value()),
            "--dump" => dump = value(),
            "--wait-until" => wait_until = value(),
            "--timeout" => timeout_secs = value().parse().unwrap_or(30),
            "--fingerprint" => identity = value(),
            "--lang" => language = Some(value()),
            "--timezone" => timezone = Some(value()),
            "--quiet" | "-q" => quiet = true,
            "--verbose" | "-v" => quiet = false,
            "-V" | "--version" => {
                println!("render 0.1.0");
                return;
            }
            "fetch" if !command => command = true,
            "fingerprints" if !command => {
                for name in fingerprint::names() {
                    println!("{name}");
                }
                return;
            }
            other if command && url.is_none() && !other.starts_with('-') => url = Some(other.to_string()),
            _ => usage(),
        }
    }

    let Some(url) = url else { usage() };
    if dump != "html" && dump != "text" {
        eprintln!("render: only --dump html and --dump text are supported");
        process::exit(2);
    }

    let fp = match fingerprint::select(&identity, language.as_deref(), timezone.as_deref()) {
        Ok(fp) => fp,
        Err(err) => {
            eprintln!("render: {err}");
            process::exit(2);
        }
    };
    // JavaScript `Date` follows TZ. Set before any thread exists.
    env::set_var("TZ", &fp.timezone);
    if !quiet {
        eprintln!(
            "render: fingerprint {} {} {}x{} {}",
            fp.name, fp.version, fp.screen.0, fp.screen.1, fp.timezone
        );
    }

    let timeout = Duration::from_secs(timeout_secs.max(1));
    let http = match Http::new(proxy.as_deref(), timeout, fp) {
        Ok(http) => http,
        Err(err) => {
            eprintln!("render: {err}");
            process::exit(1);
        }
    };
    let renderer = Renderer::new(timeout, wait_until, quiet);
    match renderer.fetch_html(http, &url) {
        Ok(html) => {
            if dump == "text" {
                print!("{}", html_to_text(&html));
            } else {
                print!("{html}");
            }
        }
        Err(err) => {
            if !quiet {
                eprintln!("render: {err}");
            }
            process::exit(1);
        }
    }
}

fn html_to_text(html: &str) -> String {
    let mut out = String::new();
    let mut in_tag = false;
    for c in html.chars() {
        match c {
            '<' => in_tag = true,
            '>' => in_tag = false,
            _ if !in_tag => out.push(c),
            _ => {}
        }
    }
    out
}
