use sha1::{Digest, Sha1};
use snafu::{ResultExt, Snafu};
use std::{
  fs::File,
  io::{Read, Write},
  path::{Path, PathBuf},
};

use crate::jeuinfo::Media;

const REFERER: &str = "https://screenscraper.fr/membreinfos.php";

#[derive(Debug, Snafu)]
pub enum Error {
  #[snafu(display("Failed to download {}: {}", url, source))]
  Download { url: String, source: reqwest::Error },

  #[snafu(display("Failed to read the body of {}: {}", url, source))]
  Body { url: String, source: std::io::Error },

  #[snafu(display("IO error on {}: {}", path.display(), source))]
  Io {
    path: PathBuf,
    source: std::io::Error,
  },

  #[snafu(display("Checksum mismatch: expected {}, got {}", expected, got))]
  ChecksumMismatch { expected: String, got: String },
}

type Result<T, E = Error> = std::result::Result<T, E>;

pub struct MediaDownload<'a> {
  client: &'a reqwest::blocking::Client,
  media: &'a Media,
}

impl<'a> MediaDownload<'a> {
  pub fn new(client: &'a reqwest::blocking::Client, media: &'a Media) -> Self {
    MediaDownload { client, media }
  }

  pub fn fetch(&self, dest: &Path) -> Result<()> {
    self.fetch_with_progress(dest, |_, _| {})
  }

  /// Same as [`fetch`](Self::fetch), reporting how much has been written so far.
  ///
  /// `progress(read, total)` is called once before the first byte is read (so the
  /// caller learns `total` right away), then after every chunk of 64 KiB. `total`
  /// is the `Content-Length` of the response, `None` when the server does not
  /// send one. The callback runs on the calling thread.
  pub fn fetch_with_progress(
    &self,
    dest: &Path,
    mut progress: impl FnMut(u64, Option<u64>),
  ) -> Result<()> {
    let mut res = self
      .client
      .get(&self.media.url)
      .header("Referer", REFERER)
      .send()
      .and_then(|r| r.error_for_status())
      .context(DownloadSnafu {
        url: &self.media.url,
      })?;
    let total = res.content_length();
    let mut file = File::create(dest).context(IoSnafu { path: dest })?;
    let mut buffer = vec![0u8; 64 * 1024];
    let mut read = 0u64;

    progress(read, total);
    loop {
      let n = res.read(&mut buffer).context(BodySnafu {
        url: &self.media.url,
      })?;
      if n == 0 {
        break;
      }
      file
        .write_all(&buffer[..n])
        .context(IoSnafu { path: dest })?;
      read += n as u64;
      progress(read, total);
    }
    Ok(())
  }

  pub fn verify_sha1(&self, dest: &Path) -> Result<()> {
    let expected = &self.media.sha1;
    let mut file = File::open(dest).context(IoSnafu { path: dest })?;
    let mut hasher = Sha1::new();
    let mut buffer = [0u8; 8192];
    loop {
      let n = file.read(&mut buffer).context(IoSnafu { path: dest })?;
      if n == 0 {
        break;
      }
      hasher.update(&buffer[..n]);
    }
    let got = format!("{:x}", hasher.finalize());
    if got != *expected {
      return Err(Error::ChecksumMismatch {
        expected: expected.clone(),
        got,
      });
    }
    Ok(())
  }
}

#[cfg(test)]
mod tests {
  use super::*;
  use std::net::TcpListener;
  use std::sync::atomic::{AtomicU32, Ordering};
  use std::thread::JoinHandle;

  /// SHA-1 of the ASCII string `hello`.
  const HELLO_SHA1: &str = "aaf4c61ddcc5e8a2dabede0f3b482cd9aea9434d";

  /// A path in the system temp dir, removed on drop.
  struct TempPath(PathBuf);

  impl TempPath {
    fn new(label: &str) -> Self {
      static N: AtomicU32 = AtomicU32::new(0);
      let n = N.fetch_add(1, Ordering::Relaxed);
      TempPath(std::env::temp_dir().join(format!(
        "screenscraper-test-{}-{n}-{label}",
        std::process::id()
      )))
    }
  }

  impl Drop for TempPath {
    fn drop(&mut self) {
      let _ = std::fs::remove_file(&self.0);
    }
  }

  fn media(url: &str, sha1: &str) -> Media {
    Media {
      name: "video".to_string(),
      parent: "jeu".to_string(),
      url: url.to_string(),
      region: None,
      crc: String::new(),
      md5: String::new(),
      sha1: sha1.to_string(),
      size: None,
      format: "mp4".to_string(),
    }
  }

  /// One-shot local HTTP server. Writes `raw` verbatim as the response, closes
  /// the connection, and returns the request it received through the handle.
  fn serve_once(raw: Vec<u8>) -> (String, JoinHandle<String>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/media.mp4", listener.local_addr().unwrap());
    let handle = std::thread::spawn(move || {
      let (mut s, _) = listener.accept().unwrap();
      let mut request = Vec::new();
      let mut buf = [0u8; 1024];
      while !request.windows(4).any(|w| w == b"\r\n\r\n") {
        let n = s.read(&mut buf).unwrap();
        if n == 0 {
          break;
        }
        request.extend_from_slice(&buf[..n]);
      }
      let _ = s.write_all(&raw);
      String::from_utf8_lossy(&request).into_owned()
    });
    (url, handle)
  }

  fn ok_response(content_length: Option<usize>, body: &[u8]) -> Vec<u8> {
    let length = content_length
      .map(|n| format!("Content-Length: {n}\r\n"))
      .unwrap_or_default();
    let mut raw = format!("HTTP/1.1 200 OK\r\n{length}Connection: close\r\n\r\n").into_bytes();
    raw.extend_from_slice(body);
    raw
  }

  fn body_of(len: usize) -> Vec<u8> {
    (0..len).map(|i| (i % 251) as u8).collect()
  }

  fn sha1_hex(data: &[u8]) -> String {
    format!("{:x}", Sha1::digest(data))
  }

  fn fetch_with_log(url: &str, dest: &Path) -> (Result<()>, Vec<(u64, Option<u64>)>) {
    let client = reqwest::blocking::Client::new();
    let m = media(url, "");
    let mut calls = Vec::new();
    let res = MediaDownload::new(&client, &m).fetch_with_progress(dest, |r, t| calls.push((r, t)));
    (res, calls)
  }

  // --- verify_sha1 ---

  #[test]
  fn verify_sha1_accepts_matching_file() {
    let file = TempPath::new("match");
    std::fs::write(&file.0, b"hello").unwrap();
    let client = reqwest::blocking::Client::new();
    let m = media("http://unused.invalid/", HELLO_SHA1);
    assert!(MediaDownload::new(&client, &m).verify_sha1(&file.0).is_ok());
  }

  #[test]
  fn verify_sha1_hashes_files_larger_than_its_read_buffer() {
    let data = body_of(100_000);
    let file = TempPath::new("large");
    std::fs::write(&file.0, &data).unwrap();
    let client = reqwest::blocking::Client::new();
    let m = media("http://unused.invalid/", &sha1_hex(&data));
    assert!(MediaDownload::new(&client, &m).verify_sha1(&file.0).is_ok());
  }

  #[test]
  fn verify_sha1_reports_expected_and_got_on_mismatch() {
    let file = TempPath::new("mismatch");
    std::fs::write(&file.0, b"hello").unwrap();
    let client = reqwest::blocking::Client::new();
    let m = media("http://unused.invalid/", "deadbeef");
    match MediaDownload::new(&client, &m).verify_sha1(&file.0) {
      Err(Error::ChecksumMismatch { expected, got }) => {
        assert_eq!(expected, "deadbeef");
        assert_eq!(got, HELLO_SHA1);
      }
      other => panic!("expected ChecksumMismatch, got {other:?}"),
    }
  }

  #[test]
  fn verify_sha1_compares_case_sensitively_with_lowercase_hex() {
    // Documents current behaviour: the API sends lowercase hex, and an
    // uppercase expected value is reported as a mismatch.
    let file = TempPath::new("case");
    std::fs::write(&file.0, b"hello").unwrap();
    let client = reqwest::blocking::Client::new();
    let m = media("http://unused.invalid/", &HELLO_SHA1.to_uppercase());
    assert!(matches!(
      MediaDownload::new(&client, &m).verify_sha1(&file.0),
      Err(Error::ChecksumMismatch { .. })
    ));
  }

  #[test]
  fn verify_sha1_fails_with_io_error_on_missing_file() {
    let file = TempPath::new("missing");
    let client = reqwest::blocking::Client::new();
    let m = media("http://unused.invalid/", HELLO_SHA1);
    match MediaDownload::new(&client, &m).verify_sha1(&file.0) {
      Err(Error::Io { path, .. }) => assert_eq!(path, file.0),
      other => panic!("expected Io, got {other:?}"),
    }
  }

  // --- fetch / fetch_with_progress ---

  #[test]
  fn fetch_writes_the_body_and_sends_the_referer() {
    let (url, request) = serve_once(ok_response(Some(5), b"hello"));
    let dest = TempPath::new("fetch");
    let client = reqwest::blocking::Client::new();
    let m = media(&url, HELLO_SHA1);
    let dl = MediaDownload::new(&client, &m);
    dl.fetch(&dest.0).unwrap();
    assert_eq!(std::fs::read(&dest.0).unwrap(), b"hello");
    assert!(dl.verify_sha1(&dest.0).is_ok());
    assert!(request
      .join()
      .unwrap()
      .to_ascii_lowercase()
      .contains("referer: https://screenscraper.fr/membreinfos.php"),);
  }

  #[test]
  fn progress_starts_at_zero_then_grows_by_at_most_64_kib_up_to_total() {
    let body = body_of(150_000);
    let (url, _) = serve_once(ok_response(Some(body.len()), &body));
    let dest = TempPath::new("progress");
    let (res, calls) = fetch_with_log(&url, &dest.0);
    res.unwrap();

    assert_eq!(calls[0], (0, Some(150_000)), "first call precedes any byte");
    assert!(calls.len() >= 4, "150000 bytes need at least 3 chunks");
    for pair in calls.windows(2) {
      let step = pair[1].0 - pair[0].0;
      assert!(step > 0 && step <= 64 * 1024, "bad step {step}");
    }
    assert!(calls.iter().all(|(_, total)| *total == Some(150_000)));
    assert_eq!(calls.last().unwrap().0, 150_000);
    assert_eq!(std::fs::read(&dest.0).unwrap(), body);
  }

  #[test]
  fn progress_reports_unknown_total_without_content_length() {
    // No Content-Length: the body ends when the server closes the connection.
    let (url, _) = serve_once(ok_response(None, b"hello"));
    let dest = TempPath::new("nolength");
    let (res, calls) = fetch_with_log(&url, &dest.0);
    res.unwrap();
    assert_eq!(calls.first(), Some(&(0, None)));
    assert_eq!(calls.last(), Some(&(5, None)));
    assert_eq!(std::fs::read(&dest.0).unwrap(), b"hello");
  }

  #[test]
  fn empty_body_calls_progress_once_and_creates_an_empty_file() {
    let (url, _) = serve_once(ok_response(Some(0), b""));
    let dest = TempPath::new("empty");
    let (res, calls) = fetch_with_log(&url, &dest.0);
    res.unwrap();
    assert_eq!(calls, vec![(0, Some(0))]);
    assert_eq!(std::fs::read(&dest.0).unwrap().len(), 0);
  }

  #[test]
  fn http_error_status_is_a_download_error_and_creates_no_file() {
    let raw = b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_vec();
    let (url, _) = serve_once(raw);
    let dest = TempPath::new("notfound");
    let (res, calls) = fetch_with_log(&url, &dest.0);
    match res {
      Err(Error::Download { url: u, .. }) => assert_eq!(u, url),
      other => panic!("expected Download, got {other:?}"),
    }
    assert!(calls.is_empty());
    assert!(!dest.0.exists());
  }

  #[test]
  fn unreachable_server_is_a_download_error() {
    // Bind then drop a listener to get a port nobody listens on.
    let port = TcpListener::bind("127.0.0.1:0")
      .unwrap()
      .local_addr()
      .unwrap()
      .port();
    let dest = TempPath::new("refused");
    let (res, _) = fetch_with_log(&format!("http://127.0.0.1:{port}/x"), &dest.0);
    assert!(matches!(res, Err(Error::Download { .. })), "got {res:?}");
  }

  #[test]
  fn truncated_body_is_a_body_error() {
    // Promises 1000 bytes, sends 10, closes.
    let (url, _) = serve_once(ok_response(Some(1000), b"0123456789"));
    let dest = TempPath::new("truncated");
    let (res, _) = fetch_with_log(&url, &dest.0);
    match res {
      Err(Error::Body { url: u, .. }) => assert_eq!(u, url),
      other => panic!("expected Body, got {other:?}"),
    }
  }

  #[test]
  fn unwritable_destination_is_an_io_error() {
    let (url, _) = serve_once(ok_response(Some(5), b"hello"));
    let dest = TempPath::new("nodir");
    let bad = dest.0.join("no-such-dir").join("file");
    let (res, _) = fetch_with_log(&url, &bad);
    match res {
      Err(Error::Io { path, .. }) => assert_eq!(path, bad),
      other => panic!("expected Io, got {other:?}"),
    }
  }

  #[test]
  fn downloaded_file_with_wrong_checksum_is_flagged() {
    let (url, _) = serve_once(ok_response(Some(5), b"hello"));
    let dest = TempPath::new("badsum");
    let client = reqwest::blocking::Client::new();
    let m = media(&url, "0000");
    let dl = MediaDownload::new(&client, &m);
    dl.fetch(&dest.0).unwrap();
    assert!(matches!(
      dl.verify_sha1(&dest.0),
      Err(Error::ChecksumMismatch { .. })
    ));
  }
}
