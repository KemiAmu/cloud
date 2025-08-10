use axum::extract::Request;
use axum::http::HeaderMap;
use axum::http::header::{self, HeaderValue};
use axum::middleware::Next;
use axum::response::Response;
use once_cell::sync::Lazy;
use std::sync::Arc;

static TOKEN_SECRET_KEY: Lazy<Arc<[u8; 32]>> = Lazy::new(|| Arc::new(rand::random()));

#[derive(bincode::Encode, bincode::Decode)]
pub struct Token {
    pub sub: String,
    iat: i64,
    exp: i64,
    sign: [u8; 32],
}

impl TryFrom<&str> for Token {
    type Error = ();
    fn try_from(s: &str) -> Result<Self, Self::Error> {
        use base64::{Engine as _, engine::general_purpose::STANDARD};
        let s = s.strip_prefix("Bearer ").unwrap_or(s);
        let bytes = STANDARD.decode(s).map_err(|_| ())?;
        let (token, _) =
            bincode::decode_from_slice(&bytes, bincode::config::standard()).map_err(|_| ())?;
        Ok(token)
    }
}

impl TryFrom<Token> for String {
    type Error = ();
    fn try_from(token: Token) -> Result<Self, Self::Error> {
        use base64::{Engine as _, engine::general_purpose::STANDARD};
        bincode::encode_to_vec(token, bincode::config::standard())
            .map(|bytes| format!("Bearer {}", STANDARD.encode(bytes)))
            .map_err(|_| ())
    }
}

impl TryFrom<&HeaderMap> for Token {
    type Error = ();
    fn try_from(headers: &HeaderMap) -> Result<Self, Self::Error> {
        headers
            .get(header::AUTHORIZATION)
            .and_then(|v| v.to_str().ok())
            .map_or(Err(()), Self::try_from)
    }
}

impl TryFrom<Token> for HeaderValue {
    type Error = ();
    fn try_from(token: Token) -> Result<Self, Self::Error> {
        String::try_from(token).and_then(|s| HeaderValue::try_from(&s).map_err(|_| ()))
    }
}

impl Token {
    pub fn signature(secret_key: &[u8; 32], sub: &String, iat: i64, exp: i64) -> [u8; 32] {
        use sha2::{Digest, Sha256};
        let mut hasher = Sha256::new();
        hasher.update(secret_key);
        hasher.update(sub.as_bytes());
        hasher.update(iat.to_ne_bytes());
        hasher.update(exp.to_ne_bytes());
        hasher.finalize().into()
    }

    pub fn new(sub: String) -> Self {
        let iat = time::UtcDateTime::now().unix_timestamp();
        let exp = iat + 2_000_000;
        Self {
            sign: Self::signature(&TOKEN_SECRET_KEY, &sub, iat, exp),
            sub,
            iat,
            exp,
        }
    }

    pub fn is_valid(&self) -> bool {
        let now = time::UtcDateTime::now().unix_timestamp();
        self.sign == Self::signature(&TOKEN_SECRET_KEY, &self.sub, self.iat, self.exp)
            && (self.iat - now) + (self.exp - now) > 0
    }

    pub fn update(self) -> Option<Self> {
        self.is_valid().then(|| {
            let iat = time::UtcDateTime::now().unix_timestamp();
            Self {
                sign: Self::signature(&TOKEN_SECRET_KEY, &self.sub, iat, self.exp),
                sub: self.sub,
                iat,
                exp: self.exp,
            }
        })
    }
}

pub async fn token_middleware(mut request: Request, next: Next) -> Response {
    let token: Option<Token> = Token::try_from(request.headers())
        .ok()
        .and_then(|t| t.update());
    let auth: Option<String> = token.as_ref().map(|t| t.sub.clone());

    request.extensions_mut().insert(auth);
    let mut response = next.run(request).await;

    if let Some(header) = token.and_then(|t| HeaderValue::try_from(t).ok()) {
        response
            .headers_mut()
            .entry(header::AUTHORIZATION)
            .or_insert(header);
    }
    response
}
