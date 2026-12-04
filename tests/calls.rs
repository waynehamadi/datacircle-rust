//! Each call against a stub API on 127.0.0.1 that packs its answers when gzip is asked; with DATACIRCLE_LIVE=1, each
//! against the live API too.

use std::io::Write;
use std::sync::{Arc, Mutex};

use datacircle::{Client, Error, PlanSearch, Plans, Sort};
use flate2::{write::GzEncoder, Compression};
use serde_json::json;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

/// Each request's target and whether it asked gzip.
type Seen = Arc<Mutex<Vec<(String, bool)>>>;

/// A stub API: `answer` gives each target its status, extra header and body.
async fn stub(answer: fn(&str, usize) -> (u16, &'static str, String)) -> (String, Seen) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}/v1", listener.local_addr().unwrap());
    let seen: Seen = Arc::default();
    let kept = seen.clone();
    tokio::spawn(async move {
        loop {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut buffer = vec![0; 8192];
            let read = socket.read(&mut buffer).await.unwrap();
            let request = String::from_utf8_lossy(&buffer[..read]).to_string();
            let target = request.split(' ').nth(1).unwrap_or_default().to_owned();
            let gzip = request.lines().any(|line| {
                line.to_ascii_lowercase().starts_with("accept-encoding:") && line.to_ascii_lowercase().contains("gzip")
            });
            let count = {
                let mut seen = kept.lock().unwrap();
                seen.push((target.clone(), gzip));
                seen.len()
            };
            let (status, header, body) = answer(&target, count);
            let (body, encoding) = if gzip {
                let mut packer = GzEncoder::new(Vec::new(), Compression::default());
                packer.write_all(body.as_bytes()).unwrap();
                (packer.finish().unwrap(), "Content-Encoding: gzip\r\n")
            } else {
                (body.into_bytes(), "")
            };
            let head = format!(
                "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\n{encoding}{header}Content-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            socket.write_all(head.as_bytes()).await.unwrap();
            socket.write_all(&body).await.unwrap();
        }
    });
    (base, seen)
}

fn echo(target: &str, _: usize) -> (u16, &'static str, String) {
    (200, "", json!({ "target": target }).to_string())
}

#[tokio::test]
async fn each_call_asks_its_path_and_gzip() {
    let (base, seen) = stub(echo).await;
    let client = Client::with_base_url(base);
    assert_eq!(client.apis().await.unwrap()["target"], "/v1/apis");
    assert_eq!(
        client.best("serp", Some(3)).await.unwrap()["target"],
        "/v1/apis/serp/best?limit=3"
    );
    assert_eq!(
        client.best("a b/c", None).await.unwrap()["target"],
        "/v1/apis/a%20b%2Fc/best"
    );
    let search = PlanSearch {
        api: Some("email-finder".into()),
        query: Some("hunter io".into()),
        sort: Some(Sort::Price),
        limit: Some(5),
        offset: Some(10),
    };
    assert_eq!(
        client.plans(&search).await.unwrap()["target"],
        "/v1/plans?api=email-finder&query=hunter+io&sort=price&limit=5&offset=10"
    );
    assert_eq!(
        client.plans(&PlanSearch::default()).await.unwrap()["target"],
        "/v1/plans"
    );
    assert_eq!(
        client.provider("bright-data", Some(Plans::Best)).await.unwrap()["target"],
        "/v1/providers/bright-data?plans=best"
    );
    assert_eq!(
        client.provider("hunter", None).await.unwrap()["target"],
        "/v1/providers/hunter"
    );
    assert!(
        seen.lock().unwrap().iter().all(|(_, gzip)| *gzip),
        "every call asks gzip"
    );
}

#[tokio::test]
async fn a_4xx_gives_the_apis_words() {
    let (base, _) = stub(|_, _| (404, "", json!({ "error": "No API serpp" }).to_string())).await;
    match Client::with_base_url(base).best("serpp", None).await {
        Err(Error::Api { status: 404, message }) => assert_eq!(message, "No API serpp"),
        other => panic!("{other:?}"),
    }
}

#[tokio::test]
async fn a_5xx_is_a_status() {
    let (base, _) = stub(|_, _| (503, "", String::new())).await;
    assert!(matches!(
        Client::with_base_url(base).apis().await,
        Err(Error::Status(503))
    ));
}

#[tokio::test]
async fn a_429_is_waited_once() {
    let (base, seen) = stub(|target, count| {
        if count == 1 {
            (429, "Retry-After: 1\r\n", json!({ "error": "slow down" }).to_string())
        } else {
            echo(target, count)
        }
    })
    .await;
    assert_eq!(Client::with_base_url(base).apis().await.unwrap()["target"], "/v1/apis");
    assert_eq!(seen.lock().unwrap().len(), 2);
}

#[tokio::test]
async fn a_second_429_is_given_back() {
    let (base, seen) = stub(|_, _| (429, "Retry-After: 1\r\n", json!({ "error": "slow down" }).to_string())).await;
    assert!(matches!(
        Client::with_base_url(base).apis().await,
        Err(Error::Api { status: 429, .. })
    ));
    assert_eq!(seen.lock().unwrap().len(), 2);
}

fn live() -> bool {
    std::env::var("DATACIRCLE_LIVE").as_deref() == Ok("1")
}

#[tokio::test]
async fn live_calls() {
    if !live() {
        return;
    }
    let client = Client::new();
    let apis = client.apis().await.unwrap();
    println!("apis: {}", &apis.to_string()[..300.min(apis.to_string().len())]);
    let best = client.best("serp", Some(3)).await.unwrap();
    println!("best serp: {}", &best.to_string()[..300.min(best.to_string().len())]);
    let plans = client
        .plans(&PlanSearch {
            api: Some("email-finder".into()),
            sort: Some(Sort::Price),
            limit: Some(2),
            ..Default::default()
        })
        .await
        .unwrap();
    println!("plans: {}", &plans.to_string()[..300.min(plans.to_string().len())]);
    let provider = client.provider("bright-data", Some(Plans::Best)).await.unwrap();
    println!(
        "provider: {}",
        &provider.to_string()[..300.min(provider.to_string().len())]
    );
    assert!(matches!(
        client.best("no-such-api-at-all", None).await,
        Err(Error::Api { status: 404, .. })
    ));
}
