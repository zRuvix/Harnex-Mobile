//! Fetches pages and searches the web.

use crate::{Outcome, html};
use futures_like::take_bytes;
use reqwest::{Client, header};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{net::IpAddr, time::Duration};
use url::Url;

const MOST_BYTES: usize = 6_000_000;

/// Who answers searches. The person needs an account there, or a SearXNG of their own.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Searcher {
    #[default]
    None,
    Brave,
    Tavily,
    Exa,
    Searxng,
}

/// A page as text. `closed` are ports on this machine that no page may be fetched from.
pub async fn fetch(http: &Client, address: &str, closed: &[u16]) -> Outcome<String> {
    let mut url = Url::parse(address).or_else(|_| Url::parse(&format!("https://{address}"))).map_err(|_| format!("{address} is not an address."))?;
    // Every step is looked at, also those a page sends on to.
    for _ in 0..8 {
        check(&url, closed).await?;
        let answer = http.get(url.clone()).header(header::USER_AGENT, "Mozilla/5.0 (compatible; Harnex/1)").header(header::ACCEPT, "text/markdown, text/html;q=0.9, */*;q=0.5").timeout(Duration::from_secs(30)).send().await.map_err(|why| format!("It cannot be reached: {}", why.without_url()))?;
        if answer.status().is_redirection() && let Some(to) = answer.headers().get(header::LOCATION).and_then(|to| to.to_str().ok()) {
            url = url.join(to).map_err(|_| "It sends on to something that is not an address.".to_string())?;
            continue;
        }
        let status = answer.status();
        let kind = answer.headers().get(header::CONTENT_TYPE).and_then(|kind| kind.to_str().ok()).unwrap_or("").to_string();
        if kind.starts_with("image/") || kind.starts_with("video/") || kind.starts_with("audio/") || kind.contains("zip") || kind.contains("octet-stream") || kind.contains("pdf") {
            return Err(format!("This is {kind}, not a page. Download it with a command if you need it."));
        }
        let bytes = take_bytes(answer, MOST_BYTES).await?;
        let raw = String::from_utf8_lossy(&bytes);
        let is_page = kind.contains("html") || raw.trim_start().to_ascii_lowercase().starts_with("<!doctype html");
        let body = if is_page { html::text(&raw, Some(&url)) } else { raw.into_owned() };
        let mut out = String::new();
        if !status.is_success() {
            out.push_str(&format!("[It answered with {status}]\n"));
        }
        if let Some(title) = is_page.then(|| html::title(&String::from_utf8_lossy(&bytes))).flatten() {
            out.push_str(&format!("{title}\n{url}\n\n"));
        }
        if body.trim().is_empty() {
            out.push_str("[There is no text on it. It may be made by scripts in the browser.]");
        }
        out.push_str(&crate::both_ends(&body, 60_000));
        return Ok(out);
    }
    Err("It sends on in circles.".into())
}

async fn check(url: &Url, closed: &[u16]) -> Outcome<()> {
    if !matches!(url.scheme(), "http" | "https") {
        return Err("Only http and https addresses can be fetched.".into());
    }
    let host = url.host_str().ok_or("There is no host in the address.")?.trim_matches(['[', ']']).to_string();
    let port = url.port_or_known_default().unwrap_or(80);
    let addresses: Vec<IpAddr> = match host.parse::<IpAddr>() {
        Ok(ip) => vec![ip],
        Err(_) => tokio::net::lookup_host((host.as_str(), port)).await.map_err(|_| format!("{host} cannot be found."))?.map(|address| address.ip()).collect(),
    };
    for ip in addresses {
        let ip = ip.to_canonical();
        // Cloud servers hand out their own keys at an address like this.
        let keys = match ip { IpAddr::V4(ip) => ip.is_link_local(), IpAddr::V6(ip) => ip.is_unicast_link_local() || ip.segments()[0] == 0xfd00 && ip.segments()[1] == 0xec2 };
        if keys || (ip.is_loopback() || ip.is_unspecified()) && closed.contains(&port) {
            return Err("That address is closed to agents.".into());
        }
    }
    Ok(())
}

mod futures_like {
    /// Reads an answer, but never more than `most`.
    pub async fn take_bytes(mut answer: reqwest::Response, most: usize) -> Result<Vec<u8>, String> {
        let mut out = vec![];
        while let Some(chunk) = answer.chunk().await.map_err(|why| format!("The line broke: {}", why.without_url()))? {
            out.extend_from_slice(&chunk);
            if out.len() > most {
                out.truncate(most);
                break;
            }
        }
        Ok(out)
    }
}

pub async fn search(http: &Client, by: &Searcher, address: &str, key: &str, words: &str) -> Outcome<String> {
    let request = match by {
        Searcher::None => return Err("No web search is set up. The person can add one in the settings.".into()),
        Searcher::Brave => http.get("https://api.search.brave.com/res/v1/web/search").query(&[("q", words), ("count", "10")]).header("x-subscription-token", key),
        Searcher::Tavily => http.post("https://api.tavily.com/search").bearer_auth(key).json(&json!({ "query": words, "max_results": 8 })),
        Searcher::Exa => http.post("https://api.exa.ai/search").header("x-api-key", key).json(&json!({ "query": words, "numResults": 8, "contents": { "text": { "maxCharacters": 600 } } })),
        Searcher::Searxng => http.get(format!("{}/search", address.trim_end_matches('/'))).query(&[("q", words), ("format", "json")]),
    };
    let answer = request.header(header::ACCEPT, "application/json").timeout(Duration::from_secs(30)).send().await.map_err(|why| format!("The search cannot be reached: {}", why.without_url()))?;
    let status = answer.status();
    if !status.is_success() {
        let why: String = answer.text().await.unwrap_or_default().chars().take(300).collect();
        return Err(format!("The search answered with {status}. {why}"));
    }
    let found: Value = answer.json().await.map_err(|_| "The search did not answer with JSON.".to_string())?;
    let list = found.pointer("/web/results").or_else(|| found.get("results")).and_then(Value::as_array).cloned().unwrap_or_default();
    if list.is_empty() {
        return Ok("Nothing found.".into());
    }
    Ok(list
        .iter()
        .take(10)
        .map(|each| {
            let about = ["description", "content", "text"].iter().find_map(|name| each[*name].as_str()).unwrap_or_default();
            format!("{}\n{}\n{}", each["title"].as_str().unwrap_or("No title"), each["url"].as_str().unwrap_or_default(), html::text(about, None).chars().take(600).collect::<String>())
        })
        .collect::<Vec<_>>()
        .join("\n\n"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    #[tokio::test]
    async fn pages_are_read_and_closed_doors_stay_closed() {
        let server = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = server.local_addr().unwrap().port();
        tokio::spawn(async move {
            loop {
                let (mut line, _) = server.accept().await.unwrap();
                let mut buffer = [0; 2000];
                let count = line.read(&mut buffer).await.unwrap();
                let answer = if String::from_utf8_lossy(&buffer[..count]).starts_with("GET /away") { "HTTP/1.1 302 x\r\nlocation: http://169.254.169.254/keys\r\ncontent-length: 0\r\n\r\n".to_string() } else { let page = "<title>T</title><p>Hi</p>"; format!("HTTP/1.1 200 OK\r\ncontent-type: text/html\r\ncontent-length: {}\r\n\r\n{page}", page.len()) };
                line.write_all(answer.as_bytes()).await.unwrap();
            }
        });
        #[allow(deprecated)]
        let _ = rustls::crypto::ring::default_provider().install_default();
        let http = Client::builder().no_proxy().redirect(reqwest::redirect::Policy::none()).build().unwrap();
        assert_eq!(fetch(&http, &format!("http://127.0.0.1:{port}/"), &[]).await.unwrap(), format!("T\nhttp://127.0.0.1:{port}/\n\nHi"));
        assert!(fetch(&http, &format!("http://127.0.0.1:{port}/away"), &[]).await.unwrap_err().contains("closed"));
        assert!(fetch(&http, &format!("http://localhost:{port}/"), &[port]).await.unwrap_err().contains("closed"));
        assert!(fetch(&http, "file:///etc/passwd", &[]).await.is_err());
    }
}
