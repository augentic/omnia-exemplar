//! The stem's handlers as one component, for the suites under `tests/`.

use omnia_sdk::{Router, http, messaging};

fn router() -> Router {
    gtfs_adapter::handlers().into_router()
}

http::export!(router);
messaging::export!(router);
