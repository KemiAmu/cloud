use axum::Json;
use axum::http::StatusCode;
use bincode::{Decode, Encode};
use serde::Serialize;

#[derive(Encode, Decode, Serialize, Debug)]
pub struct FileIndex {
    pub id: String,
    pub name: String,
    pub class: String,
    pub time: i64,
}

#[derive(Encode, Decode, Debug)]
pub struct UserData {
    password: [u8; 32],
    salt: [u8; 32],
    pub files: Vec<FileIndex>,
}

#[derive(Serialize)]
pub struct UserDataResponse {
    pub id: String,
    pub files: Vec<FileIndex>,
}

impl UserData {
    fn hash_password(password: &str, salt: &[u8; 32]) -> [u8; 32] {
        use sha2::{Digest, Sha256};
        let mut hasher = Sha256::new();
        hasher.update(password.as_bytes());
        hasher.update(salt);
        hasher.finalize().into()
    }

    pub fn verify_password(self, password: &str) -> Result<Self, StatusCode> {
        match self.password == Self::hash_password(password, &self.salt) {
            true => Ok(self),
            false => Err(StatusCode::UNAUTHORIZED),
        }
    }

    pub fn new(password: &str) -> Self {
        let salt: [u8; 32] = rand::random();
        Self {
            password: Self::hash_password(password, &salt),
            salt,
            files: Vec::new(),
        }
    }

    pub fn pack(mut self, id: String) -> Json<UserDataResponse> {
        let now = time::UtcDateTime::now().unix_timestamp();
        self.files.iter_mut().for_each(|file| file.time -= now);
        Json(UserDataResponse {
            id,
            files: self.files,
        })
    }
}

impl redb::Value for UserData {
    type SelfType<'a>
        = UserData
    where
        Self: 'a;
    type AsBytes<'a>
        = Vec<u8>
    where
        Self: 'a;

    fn fixed_width() -> Option<usize> {
        None
    }

    fn from_bytes<'a>(data: &'a [u8]) -> UserData
    where
        Self: 'a,
    {
        bincode::decode_from_slice(data, bincode::config::standard())
            .unwrap()
            .0
    }

    fn as_bytes<'a, 'b: 'a>(value: &'a Self::SelfType<'b>) -> Vec<u8>
    where
        Self: 'b,
    {
        bincode::encode_to_vec(value, bincode::config::standard()).unwrap()
    }

    fn type_name() -> redb::TypeName {
        redb::TypeName::new("UserData")
    }
}
