use super::read_shipped;
use crate::{Powers, Statuses};

/// The shipped Power catalog.
pub fn test_powers() -> &'static Powers {
    static POWERS: std::sync::OnceLock<Powers> = std::sync::OnceLock::new();
    POWERS.get_or_init(|| {
        let powers: Powers = read_shipped();
        powers.validate().expect("bundled power catalog is valid");
        powers
    })
}

/// The shipped status catalog.
pub fn test_statuses() -> &'static Statuses {
    static STATUSES: std::sync::OnceLock<Statuses> = std::sync::OnceLock::new();
    STATUSES.get_or_init(|| {
        let statuses: Statuses = read_shipped();
        statuses
            .validate(test_powers())
            .expect("bundled status catalog is valid");
        statuses
    })
}
