# datacircle

Find the best GTM APIs. We benchmark all the GTM APIs and we put the results on our website: https://datacircle.dev

A small Rust client for the open Datacircle API (https://api.datacircle.dev/v1): no key, no account. The client finds the best providers for each kind of API. Kinds of API include SERP, web search, web scraping, email finder and email verification.

```
cargo add datacircle --git https://github.com/waynehamadi/datacircle-rust --tag v0.1.0
cargo add tokio --features macros,rt-multi-thread
```

```rust
use datacircle::{Client, PlanSearch, Plans, Sort};

#[tokio::main]
async fn main() -> Result<(), datacircle::Error> {
    let datacircle = Client::new();
    let apis = datacircle.apis().await?; // the list of benchmarked APIs
    let best = datacircle.best("serp", Some(3)).await?; // the best providers for one API
    let plans = datacircle
        .plans(&PlanSearch { api: Some("email-finder".into()), sort: Some(Sort::Price), limit: Some(5), ..Default::default() })
        .await?;
    let provider = datacircle.provider("bright-data", Some(Plans::Best)).await?; // one provider's ranks
    println!("{}", best["plans"][0]["provider"]);
    Ok(())
}
```

Each method makes one API call:

- `apis()`: `GET /apis`, the list of benchmarked APIs
- `best(slug, limit)`: `GET /apis/{slug}/best`, the best providers for one API
- `plans(&PlanSearch { api, query, sort, limit, offset })`: `GET /plans`, every plan, found by API or search text, sorted by score, provider or price
- `provider(slug, plans)`: `GET /providers/{slug}`, one provider's ranks on every API

Each method returns the API's JSON as a `serde_json::Value`. The client asks for packed answers (gzip) and unpacks them. On a 429, the client waits once for the time in the `Retry-After` header. The spec: https://api.datacircle.dev/v1/openapi.json. The API takes at most 60 calls a minute from one address. Every plan also sits in one file at https://datacircle.dev/datacircle.json.

The client uses rustls for TLS by default. To use your system's TLS, set `default-features = false, features = ["native-tls"]`.

MIT license.
