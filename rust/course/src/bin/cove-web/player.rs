//! Serve four verified release payloads to this capture process. Neither ZIP
//! members nor browser requests are resolved as arbitrary filesystem paths.
use dimple_course::Result;
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs,
    io::{BufRead, BufReader, Read, Write},
    net::{TcpListener, TcpStream},
    path::{Component, Path},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    thread::{self, JoinHandle},
    time::Duration,
};
const ZIP: &str = "c4f79759781a6bdbc4d23c9f5a788001f2dee179c937a663b241e201782eb937";
const MANIFEST: &str = "9926f6d1dca92d2328f2d2024132f975b344c82bf94900c26b1e6026e7f68b36";
const REQUIRED: [&str; 4] = [
    "range.loader.js",
    "range.data",
    "range.framework.js",
    "range.wasm",
];
type Assets = BTreeMap<String, Vec<u8>>;
fn verify(mut read: impl FnMut(&str) -> Result<Vec<u8>>) -> Result<Assets> {
    let bytes = read("SHA256SUMS.txt")?;
    if format!("{:x}", Sha256::digest(&bytes)) != MANIFEST {
        return Err("expected Dimple arc-replay-v6 release checksums".into());
    }
    let mut assets = Assets::new();
    for row in std::str::from_utf8(&bytes)?.lines() {
        let (digest, name) = row
            .split_once(char::is_whitespace)
            .ok_or("invalid checksum entry")?;
        let name = name.trim_start();
        if Path::new(name)
            .components()
            .any(|p| !matches!(p, Component::Normal(_)))
        {
            return Err("unsafe release location".into());
        }
        let data = read(name)?;
        if format!("{:x}", Sha256::digest(&data)) != digest {
            return Err(format!("checksum mismatch for {name}").into());
        }
        if let Some(file) = name.strip_prefix("Build/").filter(|f| REQUIRED.contains(f)) {
            assets.insert(format!("/{file}"), data);
        }
    }
    if assets.len() != REQUIRED.len() {
        return Err("incomplete player".into());
    }
    Ok(assets)
}
pub(super) fn release(path: &Path) -> Result<Assets> {
    if path.is_dir() {
        let root = path.canonicalize()?;
        verify(|name| {
            let file = root.join(name).canonicalize()?;
            if !file.starts_with(&root) || !file.is_file() || file.metadata()?.len() > 64 << 20 {
                return Err("untrusted player location".into());
            }
            Ok(fs::read(file)?)
        })
    } else {
        let mut file = fs::File::open(path)?;
        if file.metadata()?.len() != 43_232_252 {
            return Err("unexpected WebGL archive length".into());
        }
        let mut hash = Sha256::new();
        std::io::copy(&mut file, &mut hash)?;
        if format!("{:x}", hash.finalize()) != ZIP {
            return Err("unexpected WebGL archive checksum".into());
        }
        let mut archive = zip::ZipArchive::new(file)?;
        verify(|name| {
            let mut file = archive.by_name(&format!("arc-replay-v6/{name}"))?;
            if !file.is_file() || file.is_symlink() || file.size() > 64 << 20 {
                return Err("invalid player member".into());
            }
            let mut data = Vec::with_capacity(file.size() as usize);
            file.read_to_end(&mut data)?;
            Ok(data)
        })
    }
}
fn dispatch<'a>(line: &str, assets: &'a Assets) -> (u16, &'static str, &'a [u8]) {
    let parts: Vec<_> = line.split_whitespace().collect();
    if let ["GET", url, "HTTP/1.1" | "HTTP/1.0"] = parts.as_slice() {
        if *url == "/" {
            return (
                200,
                "text/html; charset=utf-8",
                include_bytes!("player.html"),
            );
        }
        if let Some(data) = assets.get(*url) {
            let kind = match *url {
                "/range.wasm" => "application/wasm",
                "/range.loader.js" | "/range.framework.js" => "application/javascript",
                "/range.data" => "application/octet-stream",
                _ => return (404, "text/plain", b"Not found"),
            };
            return (200, kind, data);
        }
    }
    (404, "text/plain", b"Not found")
}
fn respond(mut stream: TcpStream, assets: &Assets) -> Result<()> {
    // On macOS accepted sockets inherit the listener's O_NONBLOCK flag.
    // Both Unity payloads exceed the kernel's send buffer.
    stream.set_nonblocking(false)?;
    stream.set_read_timeout(Some(Duration::from_secs(5)))?;
    stream.set_write_timeout(Some(Duration::from_secs(30)))?;
    let mut lines = BufReader::new((&stream).take(16384)).lines();
    let line = lines.next().ok_or("empty request")??;
    let (status, mime, body) = dispatch(&line, assets);
    for header in lines {
        if header?.is_empty() {
            break;
        }
    }
    let code = if status == 200 {
        "200 OK"
    } else {
        "404 Not Found"
    };
    write!(stream,"HTTP/1.1 {code}\r\nContent-Type: {mime}\r\nContent-Length: {}\r\nConnection: close\r\nCache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\n\r\n",body.len())?;
    stream.write_all(body)?;
    Ok(())
}
pub(super) struct Server {
    pub url: String,
    stop: Arc<AtomicBool>,
    worker: Option<JoinHandle<()>>,
}
impl Server {
    pub fn start(assets: Assets) -> Result<Self> {
        let listener = TcpListener::bind(("127.0.0.1", 0))?;
        let url = format!("http://{}/", listener.local_addr()?);
        listener.set_nonblocking(true)?;
        let stop = Arc::new(AtomicBool::new(false));
        let done = Arc::clone(&stop);
        let assets = Arc::new(assets);
        let worker = thread::spawn(move || {
            let mut threads = Vec::<JoinHandle<()>>::new();
            while !done.load(Ordering::Relaxed) {
                threads.retain(|t| !t.is_finished());
                match listener.accept() {
                    Ok((stream, _)) if threads.len() < 12 => {
                        let data = Arc::clone(&assets);
                        threads.push(thread::spawn(move || {
                            if let Err(e) = respond(stream, &data) {
                                eprintln!("player request ended: {e}");
                            }
                        }));
                    }
                    Ok(_) => (),
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(15))
                    }
                    Err(_) => break,
                }
            }
            for handle in threads {
                let _ = handle.join();
            }
        });
        Ok(Self {
            url,
            stop,
            worker: Some(worker),
        })
    }
}
impl Drop for Server {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(w) = self.worker.take() {
            let _ = w.join();
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn loopback_transfers_more_than_a_socket_buffer() -> Result<()> {
        let data = vec![0xa7; 2 << 20];
        let server = Server::start(Assets::from([("/range.data".into(), data.clone())]))?;
        let address = server
            .url
            .strip_prefix("http://")
            .unwrap()
            .trim_end_matches('/');
        let mut stream = TcpStream::connect(address)?;
        stream.set_read_timeout(Some(Duration::from_secs(5)))?;
        stream.write_all(b"GET /range.data HTTP/1.1\r\nHost: localhost\r\n\r\n")?;
        let mut bytes = vec![];
        stream.read_to_end(&mut bytes)?;
        let start = bytes
            .windows(4)
            .position(|w| w == b"\r\n\r\n")
            .ok_or("missing response headers")?
            + 4;
        assert!(bytes.starts_with(b"HTTP/1.1 200 OK"));
        assert!(bytes[start..] == data);
        Ok(())
    }
    #[test]
    fn release_only_and_no_directory_traversal() -> Result<()> {
        let root = tempfile::tempdir()?;
        fs::write(root.path().join("SHA256SUMS.txt"), b"changed\n")?;
        assert!(release(root.path()).is_err());
        let mut assets = Assets::new();
        assets.insert("/range.wasm".into(), b"fixture".to_vec());
        assert_eq!(
            dispatch("GET /range.wasm HTTP/1.1", &assets),
            (200, "application/wasm", b"fixture".as_slice())
        );
        for url in [
            "/../range.wasm",
            "/range.wasm?key=x",
            "/Build/range.wasm",
            "/SHA256SUMS.txt",
            "//range.wasm",
        ] {
            assert_eq!(dispatch(&format!("GET {url} HTTP/1.1"), &assets).0, 404)
        }
        assert_eq!(dispatch("POST / HTTP/1.1", &assets).0, 404);
        assert_eq!(dispatch("GET / HTTP/1.1", &assets).0, 200);
        if let Some(source) = std::env::var_os("COVE_WEB_RELEASE") {
            let entries = release(Path::new(&source))?;
            assert_eq!(entries["/range.wasm"].len(), 29_897_417);
        }
        Ok(())
    }
}
