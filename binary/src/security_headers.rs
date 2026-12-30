//! Scope: The security headers of every answer of the API port (the page, its files,
//! `/graphql`): the Content-Security-Policy with the hashes of the page's inline scripts, and
//! no framing, no sniffing, no referrer to other sites; nothing else.
//!
//! The page's inline scripts (the import map of the label printer's SDK, trunk's start of the
//! wasm) change with every build, so their hashes are taken from the embedded `index.html` at
//! the start. The wasm needs `'wasm-unsafe-eval'`, Yew's `style` attributes `'unsafe-inline'`
//! for styles; the issuer is the one other origin the page fetches from (discovery, token), and
//! swisstopo's tiles the one other it shows images of (the map of the sites). The label
//! printer's SDK also fetches from analytics services of its own (Brady's, `ipify`): the policy
//! keeps them out, the SDK only logs that.
use actix_web::middleware::DefaultHeaders;
use base64::{Engine, engine::general_purpose::STANDARD};
use sha2::{Digest, Sha256};

/// Where the map of the sites (`components::geo_map`) loads its backgrounds from: swisstopo's
/// tiles, as the cable-editor does.
const SWISSTOPO_TILES: &str = "https://wmts.geo.admin.ch";

/// The CSP source of each inline `<script>` of `html` (one without `src`), as
/// `'sha256-…'` of its text.
pub fn inline_script_hashes(html: &str) -> Vec<String> {
    let mut hashes = Vec::new();
    let mut rest = html;
    while let Some(start) = rest.find("<script") {
        let tag = &rest[start..];
        let Some(open_end) = tag.find('>') else {
            break;
        };
        let body = &tag[open_end + 1..];
        let Some(close) = body.find("</script>") else {
            break;
        };
        if !tag[..open_end].contains(" src=") {
            let digest = Sha256::digest(&body.as_bytes()[..close]);
            hashes.push(format!("'sha256-{}'", STANDARD.encode(digest)));
        }
        rest = &body[close..];
    }
    hashes
}

/// The policy for a page with the inline scripts `scripts` ([`inline_script_hashes`]) logging
/// in at `issuer`.
pub fn content_security_policy(scripts: &[String], issuer: &str) -> String {
    let issuer = reqwest::Url::parse(issuer)
        .ok()
        .map(|url| url.origin().ascii_serialization())
        .filter(|origin| origin != "null");
    let connect = std::iter::once("'self'".to_string())
        .chain(issuer)
        .collect::<Vec<_>>()
        .join(" ");
    let scripts = std::iter::once("'self' 'wasm-unsafe-eval'")
        .chain(scripts.iter().map(String::as_str))
        .collect::<Vec<_>>()
        .join(" ");
    [
        "default-src 'self'".to_string(),
        format!("script-src {scripts}"),
        "style-src 'self' 'unsafe-inline'".into(),
        format!("img-src 'self' data: blob: {SWISSTOPO_TILES}"),
        "font-src 'self' data:".into(),
        format!("connect-src {connect}"),
        "worker-src 'self' blob:".into(),
        "object-src 'none'".into(),
        "base-uri 'self'".into(),
        "form-action 'self'".into(),
        "frame-ancestors 'none'".into(),
    ]
    .join("; ")
}

/// The headers every answer gets (one the handler set itself stays).
pub fn headers(policy: &str) -> DefaultHeaders {
    DefaultHeaders::new()
        .add(("Content-Security-Policy", policy))
        .add(("X-Frame-Options", "DENY"))
        .add(("X-Content-Type-Options", "nosniff"))
        .add(("Referrer-Policy", "same-origin"))
}

#[cfg(test)]
mod test {
    use super::*;

    #[test]
    fn only_inline_scripts_are_hashed_as_browsers_do() {
        let html = r#"<head><script type="importmap">{"a": 1}</script>
<link rel="modulepreload" href="/x.js"><script src="/y.js"></script></head>
<body><script type="module">
init();
</script></body>"#;
        let hashes = inline_script_hashes(html);
        assert_eq!(hashes.len(), 2);
        // `printf '{"a": 1}' | openssl dgst -sha256 -binary | base64`
        assert_eq!(
            hashes[0],
            format!(
                "'sha256-{}'",
                STANDARD.encode(Sha256::digest(br#"{"a": 1}"#))
            )
        );
        assert_eq!(
            hashes[1],
            format!(
                "'sha256-{}'",
                STANDARD.encode(Sha256::digest(b"\ninit();\n"))
            )
        );
    }

    #[test]
    fn the_policy_lets_in_the_issuer_and_the_inline_scripts_only() {
        let policy =
            content_security_policy(&["'sha256-abc'".into()], "https://id.example/realms/net/");
        assert!(policy.contains("connect-src 'self' https://id.example;"));
        assert!(policy.contains("script-src 'self' 'wasm-unsafe-eval' 'sha256-abc';"));
        assert!(policy.ends_with("frame-ancestors 'none'"));
        assert!(policy.contains("img-src 'self' data: blob: https://wmts.geo.admin.ch;"));
        assert!(!policy.contains(" 'unsafe-eval'"));
        let without = content_security_policy(&[], "not a url");
        assert!(without.contains("connect-src 'self';"));
    }
}
