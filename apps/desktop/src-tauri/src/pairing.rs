//! The pairing URLs shown to the user (the QR code). The secret they carry lives in
//! [`crate::phones`].

use std::net::IpAddr;

/// `.local` URL first, then the IP URL. The secret goes after `#`, which browsers never send.
pub fn pairing_urls(
    host_local: Option<&str>,
    ip: Option<IpAddr>,
    port: u16,
    secret: &str,
) -> Vec<String> {
    let mut urls = Vec::new();
    if let Some(h) = host_local {
        urls.push(format!("http://{h}.local:{port}/#p={secret}"));
    }
    if let Some(ip) = ip {
        urls.push(format!("http://{ip}:{port}/#p={secret}"));
    }
    urls
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pairing_urls_put_the_secret_after_the_hash() {
        let urls = pairing_urls(
            Some("Mac"),
            Some("192.168.1.5".parse().unwrap()),
            47800,
            "abc",
        );
        // After `#`, so the browser never sends it.
        assert_eq!(
            urls,
            vec![
                "http://Mac.local:47800/#p=abc",
                "http://192.168.1.5:47800/#p=abc"
            ]
        );
        assert!(pairing_urls(None, None, 1, "x").is_empty());
    }
}
