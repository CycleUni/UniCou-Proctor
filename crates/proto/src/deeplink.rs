//! `unicou-proctor://start?token=…&api=https://…` parsing. The link comes from a web page, so it is untrusted input.
use url::Url;

#[derive(Debug, PartialEq, Eq)]
pub struct LaunchRequest {
    pub token: String,
    pub api: Url,
}

#[derive(Debug, PartialEq, Eq)]
pub enum DeepLinkError {
    Malformed,
    WrongScheme,
    UnknownAction,
    MissingToken,
    BadToken,
    MissingApi,
    BadApi,
}

const MAX_TOKEN_LEN: usize = 128;

/// `allow_http_localhost` is for development only; production links must be https.
pub fn parse(raw: &str, allow_http_localhost: bool) -> Result<LaunchRequest, DeepLinkError> {
    let url = Url::parse(raw.trim()).map_err(|_| DeepLinkError::Malformed)?;
    if url.scheme() != "unicou-proctor" {
        return Err(DeepLinkError::WrongScheme);
    }
    // `unicou-proctor://start?...` puts `start` in the host position.
    if url.host_str() != Some("start") {
        return Err(DeepLinkError::UnknownAction);
    }
    let mut token = None;
    let mut api = None;
    for (k, v) in url.query_pairs() {
        match k.as_ref() {
            "token" => token = Some(v.into_owned()),
            "api" => api = Some(v.into_owned()),
            _ => {}
        }
    }
    let token = token.filter(|t| !t.is_empty()).ok_or(DeepLinkError::MissingToken)?;
    // base64url alphabet only: anything else cannot be a server-issued token.
    if token.len() > MAX_TOKEN_LEN || !token.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_') {
        return Err(DeepLinkError::BadToken);
    }
    let api = Url::parse(&api.ok_or(DeepLinkError::MissingApi)?).map_err(|_| DeepLinkError::BadApi)?;
    let local = matches!(api.host_str(), Some("localhost" | "127.0.0.1"));
    let ok_scheme = api.scheme() == "https" || (allow_http_localhost && local && api.scheme() == "http");
    // Only an origin: no credentials, path, query or fragment to smuggle a different endpoint through.
    let origin_only = api.username().is_empty()
        && api.password().is_none()
        && (api.path() == "/" || api.path().is_empty())
        && api.query().is_none()
        && api.fragment().is_none();
    if !ok_scheme || !origin_only || api.host_str().is_none() {
        return Err(DeepLinkError::BadApi);
    }
    Ok(LaunchRequest { token, api })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_valid_link() {
        let r = parse("unicou-proctor://start?token=abc_DEF-123&api=https%3A%2F%2Funicou.example.edu", false).unwrap();
        assert_eq!(r.token, "abc_DEF-123");
        assert_eq!(r.api.as_str(), "https://unicou.example.edu/");
    }

    #[test]
    fn rejects_bad_input() {
        assert_eq!(parse("https://x", false), Err(DeepLinkError::WrongScheme));
        assert_eq!(parse("unicou-proctor://stop?token=a&api=https://x.edu", false), Err(DeepLinkError::UnknownAction));
        assert_eq!(parse("unicou-proctor://start?api=https://x.edu", false), Err(DeepLinkError::MissingToken));
        assert_eq!(parse("unicou-proctor://start?token=a%20b&api=https://x.edu", false), Err(DeepLinkError::BadToken));
        assert_eq!(parse("unicou-proctor://start?token=a", false), Err(DeepLinkError::MissingApi));
        assert_eq!(parse("unicou-proctor://start?token=a&api=http://x.edu", false), Err(DeepLinkError::BadApi));
        assert_eq!(parse("unicou-proctor://start?token=a&api=https://x.edu/evil", false), Err(DeepLinkError::BadApi));
        assert_eq!(parse("unicou-proctor://start?token=a&api=https://u:p@x.edu", false), Err(DeepLinkError::BadApi));
        assert_eq!(parse("not a url", false), Err(DeepLinkError::Malformed));
    }

    #[test]
    fn http_only_for_local_dev() {
        assert!(parse("unicou-proctor://start?token=a&api=http://localhost:8787", true).is_ok());
        assert_eq!(parse("unicou-proctor://start?token=a&api=http://localhost:8787", false), Err(DeepLinkError::BadApi));
        assert_eq!(parse("unicou-proctor://start?token=a&api=http://evil.com", true), Err(DeepLinkError::BadApi));
    }
}
