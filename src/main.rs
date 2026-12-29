use std::net::{Ipv4Addr, UdpSocket};
use std::process::Stdio;
use std::sync::{Arc, RwLock};
use tokio::io::{AsyncBufReadExt, BufReader};
use word_pirates::dict::{Dictionary, WordList};
use word_pirates::room::Harbor;
use word_pirates::web::{router, App};

const HELP: &str = "\
Word Pirates: a word-stealing game for 2 to 8 players

Usage: word-pirates [options]

  --port <number>   Port to listen on (default 1717)
  --words <file>    Use another word list, one word per line
  --lan-ip <addr>   Address to show for the Wi-Fi link, if the wrong one is picked
  --tunnel          Also open a public Cloudflare link (needs cloudflared)
  --help            Show this help
";

struct Options {
    port: u16,
    words: Option<String>,
    lan_ip: Option<Ipv4Addr>,
    tunnel: bool,
}

fn options() -> Result<Options, String> {
    let mut o = Options { port: 1717, words: None, lan_ip: None, tunnel: false };
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        match a.as_str() {
            "--port" => {
                let p = args.next().ok_or("--port needs a number")?;
                o.port = p.parse().map_err(|_| format!("{p} is not a valid port"))?;
            }
            "--words" => o.words = Some(args.next().ok_or("--words needs a file")?),
            "--lan-ip" => {
                let a = args.next().ok_or("--lan-ip needs an address")?;
                o.lan_ip = Some(a.parse().map_err(|_| format!("{a} is not an IPv4 address"))?);
            }
            "--tunnel" => o.tunnel = true,
            "--help" | "-h" => {
                print!("{HELP}");
                std::process::exit(0);
            }
            other => return Err(format!("Unknown option {other}\n\n{HELP}")),
        }
    }
    Ok(o)
}

/// The address other devices on the network can reach. Opening a UDP socket sends nothing;
/// it only asks the system which interface it would use.
fn lan_ip() -> Option<Ipv4Addr> {
    let s = UdpSocket::bind("0.0.0.0:0").ok()?;
    s.connect("192.0.2.1:9").ok()?;
    match s.local_addr().ok()?.ip() {
        std::net::IpAddr::V4(ip) if !ip.is_loopback() && !ip.is_unspecified() => Some(ip),
        _ => None,
    }
}

fn print_qr(url: &str) {
    if let Ok(code) = qrcode::QrCode::new(url) {
        let art = code
            .render::<qrcode::render::unicode::Dense1x2>()
            .dark_color(qrcode::render::unicode::Dense1x2::Light)
            .light_color(qrcode::render::unicode::Dense1x2::Dark)
            .build();
        println!("{art}\n");
    }
}

#[tokio::main]
async fn main() {
    if let Err(e) = run().await {
        eprintln!("{e}");
        std::process::exit(1);
    }
}

async fn run() -> Result<(), String> {
    let o = options()?;
    let mut words = WordList::embedded();
    if let Some(path) = &o.words {
        let list = std::fs::read_to_string(path).map_err(|e| format!("Can't read {path}: {e}"))?;
        words = words.replaced_by(&list);
        if words.is_empty() {
            return Err(format!("{path} has no usable words. Put one word on each line."));
        }
    }

    let listener = tokio::net::TcpListener::bind((Ipv4Addr::UNSPECIFIED, o.port)).await.map_err(|e| match e.kind() {
        std::io::ErrorKind::AddrInUse => {
            format!("Port {} is already in use. Is the game running in another window? If not, try --port {}.", o.port, o.port as u32 + 1)
        }
        _ => format!("Can't listen on port {}: {e}", o.port),
    })?;

    let lan_url = o.lan_ip.or_else(lan_ip).map(|ip| format!("http://{ip}:{}", o.port));
    println!("\n  Word Pirates is running with {} words.\n", words.len());
    println!("  On this computer:   http://localhost:{}", o.port);
    match &lan_url {
        Some(url) => {
            println!("  On the same Wi-Fi:  {url}\n");
            print_qr(url);
        }
        None => println!("  No network found, so only this computer can play.\n"),
    }

    let app = Arc::new(App { harbor: Harbor::new(Arc::new(Dictionary::new(words))), lan_url, public_url: RwLock::new(None) });
    if o.tunnel {
        tokio::spawn(tunnel(app.clone(), o.port));
    }
    println!("  Press Ctrl+C to stop.\n");
    axum::serve(listener, router(app))
        .with_graceful_shutdown(async {
            let _ = tokio::signal::ctrl_c().await;
            // Open sockets would keep the server alive, so leave now.
            println!("\n  Goodbye.");
            std::process::exit(0);
        })
        .await
        .map_err(|e| e.to_string())
}

/// Run `cloudflared` beside the server and pick up the address it prints.
async fn tunnel(app: Arc<App>, port: u16) {
    let child = tokio::process::Command::new("cloudflared")
        .args(["tunnel", "--no-autoupdate", "--url", &format!("http://localhost:{port}")])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn();
    let mut child = match child {
        Ok(c) => c,
        Err(_) => {
            println!("  No public link: cloudflared isn't installed. On a Mac, run: brew install cloudflared\n");
            return;
        }
    };
    println!("  Opening a public link...\n");
    let mut lines = BufReader::new(child.stderr.take().expect("stderr is piped")).lines();
    let mut last = String::new();
    while let Ok(Some(line)) = lines.next_line().await {
        if let Some(url) = tunnel_url(&line) {
            println!("  Public link, for friends anywhere:  {url}\n");
            print_qr(&url);
            *app.public_url.write().unwrap() = Some(url);
        }
        last = line;
    }
    *app.public_url.write().unwrap() = None;
    println!("  The public link has closed. Players on your Wi-Fi aren't affected.\n  cloudflared said: {last}\n");
}

fn tunnel_url(line: &str) -> Option<String> {
    let rest = &line[line.find("https://")?..];
    let url: String = rest.chars().take_while(|c| !c.is_whitespace() && *c != '|').collect();
    (url.ends_with(".trycloudflare.com") && !url.starts_with("https://api.")).then_some(url)
}

#[cfg(test)]
mod tests {
    use super::tunnel_url;

    #[test]
    fn finds_the_tunnel_address() {
        let line = "2026-01-01T00:00:00Z INF |  https://brave-blue-parrot.trycloudflare.com       |";
        assert_eq!(tunnel_url(line).as_deref(), Some("https://brave-blue-parrot.trycloudflare.com"));
        assert_eq!(tunnel_url("INF Visit https://developers.cloudflare.com/docs for help"), None);
        assert_eq!(tunnel_url("ERR Post \"https://api.trycloudflare.com/tunnel\": timeout"), None);
    }
}
