//! YouTube trailer helper.
//! Linux WebKitGTK serves the app from `tauri://localhost` and does not send a
//! usable HTTP Referer, so YouTube embeds fail with error 153. A loopback page
//! gives the iframe a normal `http://127.0.0.1` origin. Windows keeps the
//! direct embed URL.

#[cfg(target_os = "linux")]
use std::io::{Read, Write};
#[cfg(target_os = "linux")]
use std::net::{TcpListener, TcpStream};
#[cfg(target_os = "linux")]
use std::sync::OnceLock;
#[cfg(target_os = "linux")]
use std::thread;

#[cfg(target_os = "linux")]
static EMBED_PORT: OnceLock<u16> = OnceLock::new();

fn valid_video_id(id: &str) -> bool {
    id.len() == 11
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

#[cfg(target_os = "linux")]
fn embed_page(video_id: &str, port: u16, initial_vol: Option<u8>, initial_muted: bool) -> String {
    let vol_js = match initial_vol {
        Some(v) => v.min(100).to_string(),
        None => "null".to_string(),
    };
    let muted_js = if initial_muted { "true" } else { "false" };
    format!(
        "<!DOCTYPE html><html><head><meta charset=\"utf-8\">\
         <meta name=\"referrer\" content=\"strict-origin-when-cross-origin\">\
         <style>html,body,iframe{{margin:0;width:100%;height:100%;border:0;background:#000;overflow:hidden}}</style>\
         </head><body>\
         <iframe id=\"yt\" src=\"https://www.youtube.com/embed/{video_id}?autoplay=1&rel=0&enablejsapi=1&origin=http%3A%2F%2F127.0.0.1%3A{port}\" \
         title=\"YouTube\" allow=\"accelerometer; autoplay; clipboard-write; encrypted-media; gyroscope; picture-in-picture; fullscreen\" \
         allowfullscreen referrerpolicy=\"strict-origin-when-cross-origin\"></iframe>\
         <script>\
         (function(){{\
           var f=document.getElementById('yt');\
           var targetVol={vol_js};\
           var targetMuted={muted_js};\
           var ready=false,applied=false,ignoreUntil=0;\
           function send(obj){{if(f&&f.contentWindow)f.contentWindow.postMessage(JSON.stringify(obj),'https://www.youtube.com');}}\
           function cmd(fn,args){{send({{event:'command',func:fn,args:args||[],id:1,channel:'widget'}});}}\
           function applySaved(){{\
             if(applied)return;\
             applied=true;\
             ignoreUntil=Date.now()+600;\
             if(targetVol!==null){{cmd('setVolume',[targetVol]);}}\
             if(targetMuted){{cmd('mute');}}else if(targetVol!==null&&targetVol>0){{cmd('unMute');}}\
           }}\
           var poll=setInterval(function(){{\
             if(ready){{clearInterval(poll);return;}}\
             send({{event:'listening',id:1,channel:'widget'}});\
           }},200);\
           setTimeout(function(){{clearInterval(poll);}},10000);\
           window.addEventListener('message',function(e){{\
             if(!e||!e.data)return;\
             var d=e.data;\
             if(typeof d==='string'){{try{{d=JSON.parse(d);}}catch(_){{return;}}}}\
             if(!d||typeof d!=='object')return;\
             if(d.event==='onReady'||d.event==='initialDelivery'){{\
               ready=true;\
               applySaved();\
               return;\
             }}\
             if(d.event==='infoDelivery'&&d.info){{\
               ready=true;\
               if(!applied){{applySaved();return;}}\
               if(Date.now()<ignoreUntil)return;\
               var hasVol=typeof d.info.volume==='number';\
               var hasMute=typeof d.info.muted==='boolean';\
               if(hasVol||hasMute){{\
                 window.parent.postMessage({{\
                   type:'flux-yt-volume',\
                   volume:hasVol?d.info.volume:undefined,\
                   muted:hasMute?d.info.muted:undefined\
                 }},'*');\
               }}\
             }}\
           }});\
         }})();\
         </script>\
         </body></html>"
    )
}

#[cfg(any(target_os = "linux", test))]
fn parse_query_vol(query: &str) -> (Option<u8>, bool) {
    let mut vol: Option<u8> = None;
    let mut muted = false;
    for pair in query.split('&') {
        if let Some((k, v)) = pair.split_once('=') {
            match k {
                "vol" => {
                    if let Ok(n) = v.parse::<u8>() {
                        vol = Some(n.min(100));
                    }
                }
                "muted" => {
                    muted = v == "1" || v.eq_ignore_ascii_case("true");
                }
                _ => {}
            }
        }
    }
    (vol, muted)
}

#[cfg(target_os = "linux")]
fn write_response(stream: &mut TcpStream, status: &str, content_type: &str, body: &str) {
    let response = format!(
        "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nReferrer-Policy: strict-origin-when-cross-origin\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    let _ = stream.write_all(response.as_bytes());
    let _ = stream.flush();
}

#[cfg(target_os = "linux")]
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

    if let Some(rest) = path.strip_prefix("/youtube/") {
        let (video_id, query) = match rest.split_once('?') {
            Some((id, q)) => (id, q),
            None => (rest, ""),
        };
        if valid_video_id(video_id) {
            let port = EMBED_PORT.get().copied().unwrap_or(0);
            let (vol, muted) = parse_query_vol(query);
            write_response(
                &mut stream,
                "200 OK",
                "text/html; charset=utf-8",
                &embed_page(video_id, port, vol, muted),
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

    #[test]
    fn parses_trailer_volume_query() {
        assert_eq!(parse_query_vol("vol=42&muted=0"), (Some(42), false));
        assert_eq!(parse_query_vol("vol=150&muted=1"), (Some(100), true));
        assert_eq!(parse_query_vol(""), (None, false));
    }
}
