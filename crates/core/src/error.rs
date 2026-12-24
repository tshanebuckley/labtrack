/// What went wrong, in words the person at the bench can act on.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{0}")]
    Rule(String),
    #[error("the database: {0}")]
    Db(#[from] rusqlite::Error),
    #[error("{0}")]
    Io(#[from] std::io::Error),
    #[error("not readable: {0}")]
    Json(#[from] serde_json::Error),
    #[error("{0}")]
    GitHub(#[from] labdomain::github::Error),
    #[error("CSV: {0}")]
    Csv(#[from] csv::Error),
}

pub type Result<T> = std::result::Result<T, Error>;

/// `Err(Error::Rule(format!(...)))`
macro_rules! refuse {
    ($($t:tt)*) => { return Err($crate::Error::Rule(format!($($t)*))) };
}
pub(crate) use refuse;
