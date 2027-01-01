//! YouTube trailer helper.
//! Linux WebKitGTK serves the app from `tauri://localhost` and does not send a
//! usable HTTP Referer, so YouTube embeds fail with error 153. A loopback page
//! gives the iframe a normal `http://127.0.0.1` origin. Windows keeps the
//! direct embed URL.

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::OnceLock;
use std::thread;

static EMBED_PORT: OnceLock<u16> = OnceLock::new();

fn valid_video_id(id: &str) -> bool {
    id.len() == 11
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

fn embed_page(video_id: &str) -> String {
    format!(
        "<!DOCTYPE html><html><head><meta charset=\"utf-8\">\
         <meta name=\"referrer\" content=\"strict-origin-when-cross-origin\">\
         <style>html,body,iframe{{margin:0;width:100%;height:100%;border:0;background:#000;overflow:hidden}}</style>\
         </head><body>\
         <iframe src=\"https://www.youtube.com/embed/{video_id}?autoplay=1&rel=0\" \
         title=\"YouTube\" allow=\"accelerometer; autoplay; clipboard-write; encrypted-media; gyroscope; picture-in-picture; fullscreen\" \
         allowfullscreen referrerpolicy=\"strict-origin-when-cross-origin\"></iframe>\
         </body></html>"
    )
}

fn write_response(stream: &mut TcpStream, status: &str, content_type: &str, body: &str) {
    let response = format!(
        "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nReferrer-Policy: strict-origin-when-cross-origin\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    let _ = stream.write_all(response.as_bytes());
    let _ = stream.flush();
}

fn handle_client(mut stream: TcpStream) {
    let mut buf = [0_u8; 2048];
    let Ok(n) = stream.read(&mut buf) else {
        return;
    };
    let request = String::from_utf8_lossy(&buf[..n]);
    let path = request
        .lines()
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .unwrap_or("/");

    if let Some(video_id) = path.strip_prefix("/youtube/") {
        let video_id = video_id.split('?').next().unwrap_or("");
        if valid_video_id(video_id) {
            write_response(
                &mut stream,
                "200 OK",
                "text/html; charset=utf-8",
                &embed_page(video_id),
            );
            return;
        }
    }

    write_response(&mut stream, "404 Not Found", "text/plain; charset=utf-8", "not found");
}

#[cfg(target_os = "linux")]
pub fn start_linux_embed_server() {
    if EMBED_PORT.get().is_some() {
        return;
    }
    let listener = TcpListener::bind("127.0.0.1:0").expect("YouTube yerel sunucusu başlatılamadı");
    let port = listener
        .local_addr()
        .map(|addr| addr.port())
        .expect("YouTube yerel portu alınamadı");
    let _ = EMBED_PORT.set(port);
    thread::Builder::new()
        .name("flux-youtube-embed".into())
        .spawn(move || {
            for stream in listener.incoming().flatten() {
                thread::spawn(move || handle_client(stream));
            }
        })
        .expect("YouTube yerel sunucu iş parçacığı başlatılamadı");
}

#[tauri::command]
pub fn trailer_embed_src(video_id: String) -> Result<String, String> {
    if !valid_video_id(&video_id) {
        return Err("Geçersiz YouTube video kimliği.".into());
    }

    #[cfg(target_os = "linux")]
    {
        if let Some(port) = EMBED_PORT.get() {
            return Ok(format!("http://127.0.0.1:{port}/youtube/{video_id}"));
        }
        return Err("YouTube yerel oynatıcı hazır değil.".into());
    }

    #[cfg(not(target_os = "linux"))]
    {
        Ok(format!(
            "https://www.youtube-nocookie.com/embed/{video_id}?autoplay=1&rel=0"
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_standard_youtube_ids() {
        assert!(valid_video_id("dQw4w9WgXcQ"));
        assert!(!valid_video_id("bad id"));
        assert!(!valid_video_id("../etc/passwd"));
    }
}
