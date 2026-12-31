use super::Result;
use base64::{
    engine::general_purpose::{URL_SAFE, URL_SAFE_NO_PAD},
    Engine,
};
use flate2::{Decompress, FlushDecompress, Status};
use std::time::{Duration, Instant};

pub const XML_LIMIT: usize = 8 * 1024 * 1024;
const CODE_LIMIT: usize = 2796204;
const BAD: &str = "Check the export code and try again.";

pub fn raw_url(input: &str) -> Result<String> {
    let path = input
        .trim_ascii()
        .strip_prefix("https://pobb.in/")
        .ok_or("Enter a secure pobb.in build link.")?;
    let id = path.strip_prefix("pob/").unwrap_or(path);
    if !(1..=64).contains(&id.len())
        || !id
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-'))
    {
        return Err("Enter a pobb.in link without extra parameters.");
    }
    Ok(format!("https://pobb.in/pob/{id}"))
}

const ERROR: &str = "Couldn't read that public build. Try pasting its export code.";
fn public_request(input: &str) -> Result<reqwest::RequestBuilder> {
    let url = raw_url(input)?;
    let client = reqwest::Client::builder()
        .https_only(true)
        .no_proxy()
        .retry(reqwest::retry::never())
        .no_gzip()
        .no_deflate()
        .no_brotli()
        .no_zstd()
        .redirect(reqwest::redirect::Policy::none())
        .referer(false)
        .user_agent(crate::net::USER_AGENT)
        .connect_timeout(Duration::from_secs(3))
        .timeout(Duration::from_secs(10))
        .build()
        .map_err(|_| ERROR)?;
    Ok(client
        .get(url)
        .header("Accept", "text/plain")
        .header("Accept-Encoding", "identity"))
}
fn append(bytes: &mut Vec<u8>, chunk: &[u8]) -> Result<()> {
    if chunk.len() > CODE_LIMIT - bytes.len() {
        return Err(BAD);
    }
    bytes.extend_from_slice(chunk);
    Ok(())
}
pub async fn fetch(input: &str) -> Result<String> {
    let mut res = public_request(input)?.send().await.map_err(|_| ERROR)?;
    validate_headers(res.status(), res.headers())?;
    let mut bytes = Vec::new();
    while let Some(chunk) = res.chunk().await.map_err(|_| ERROR)? {
        append(&mut bytes, &chunk)?;
    }
    String::from_utf8(bytes).map_err(|_| BAD)
}
pub fn validate_headers(status: reqwest::StatusCode, h: &reqwest::header::HeaderMap) -> Result<()> {
    if status.as_u16() != 200
        || h.get_all("content-type").iter().count() != 1
        || !h
            .get("content-type")
            .and_then(|v| v.to_str().ok())
            .is_some_and(|s| {
                s.split(';')
                    .next()
                    .unwrap_or("")
                    .trim()
                    .eq_ignore_ascii_case("text/plain")
            })
        || h.get_all("content-encoding")
            .iter()
            .any(|s| !s.as_bytes().eq_ignore_ascii_case(b"identity"))
        || h.get_all("content-length").iter().any(|v| {
            v.to_str()
                .ok()
                .and_then(|s| s.parse::<usize>().ok())
                .is_none_or(|n| n > CODE_LIMIT)
        })
    {
        return Err(BAD);
    }
    Ok(())
}

pub fn decode(code: &str) -> Result<String> {
    if code.len() > CODE_LIMIT {
        return Err(BAD);
    }
    let code = code.trim_ascii();
    let input = if code.ends_with('=') {
        URL_SAFE
    } else {
        URL_SAFE_NO_PAD
    }
    .decode(code)
    .map_err(|_| BAD)?;
    if input.len() > 2097152 {
        return Err(BAD);
    }
    let mut z = Decompress::new(true);
    let mut out = Vec::new();
    let mut buf = [0; 32768];
    let start = Instant::now();
    loop {
        let (i, o) = (z.total_in() as usize, out.len());
        let n = buf.len().min(XML_LIMIT + 1 - o);
        let st = z
            .decompress(&input[i..], &mut buf[..n], FlushDecompress::None)
            .map_err(|_| BAD)?;
        let count = z.total_out() as usize - o;
        if count + o > XML_LIMIT || start.elapsed() > Duration::from_secs(5) {
            return Err("Build exceeds the import limits.");
        }
        out.extend_from_slice(&buf[..count]);
        if st == Status::StreamEnd {
            if z.total_in() as usize != input.len() {
                return Err(BAD);
            }
            return String::from_utf8(out).map_err(|_| BAD);
        }
        if count == 0 && i == z.total_in() as usize {
            return Err(BAD);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn public_get_has_no_session_and_counts_streamed_bytes() {
        let r = public_request("https://pobb.in/Ab-12_")
            .unwrap()
            .build()
            .unwrap();
        assert_eq!(r.method(), "GET");
        assert_eq!(r.url().as_str(), "https://pobb.in/pob/Ab-12_");
        assert_eq!(r.headers()["accept-encoding"], "identity");
        for key in ["cookie", "referer", "authorization", "proxy-authorization"] {
            assert!(!r.headers().contains_key(key));
        }
        let mut v = vec![0; CODE_LIMIT - 2];
        append(&mut v, b"xy").unwrap();
        assert!(append(&mut v, b"z").is_err());
        assert_eq!(v.len(), CODE_LIMIT);
    }
}
