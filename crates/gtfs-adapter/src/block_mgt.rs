//! Block Management API client.

use std::time::Duration;

use omnia_sdk::keyvalue::Bucket;
use omnia_sdk::{Result, Settings, http, identity};
use serde::{Deserialize, Serialize};

use crate::state_keys;

const ALLOCATION_TTL: Duration = Duration::from_secs(20);

/// The settings the Block Management client reads.
#[derive(Debug, Settings)]
pub struct BlockMgtSettings {
    // Base URL of the Block Management API.
    block_mgt_url: String,
    // Identity used to acquire access tokens for the operator APIs.
    api_identity: String,
}

// One answer serves all timestamps for this train until its twenty-second TTL expires.
pub(crate) async fn cached_allocation(
    state: &Bucket, vehicle_id: &str, timestamp: i64,
) -> Result<Option<BlockInstance>> {
    let key = state_keys::allocation(vehicle_id);
    if let Some(allocation) = state.get_json::<Option<BlockInstance>>(&key).await? {
        return Ok(allocation);
    }

    let BlockMgtSettings {
        block_mgt_url: url,
        api_identity,
    } = BlockMgtSettings::load().await?;

    let token = identity::open(&api_identity).await?.access_token().await?;
    let endpoint = format!(
        "{url}/allocations/vehicles/{vehicle_id}?currentTrip=true&siblings=true&nowUnixTimeSeconds={timestamp}"
    );

    let allocation: Option<BlockInstance> = http::get(endpoint).bearer(token).fetch_json().await?;
    state.set_json(&key, &allocation, Some(ALLOCATION_TTL)).await?;

    Ok(allocation)
}

/// A single instance of a block with its trip and allocated vehicles.
#[derive(Debug, Clone, Deserialize, Serialize, Default)]
#[serde(rename_all = "camelCase")]
#[serde(default)]
pub struct BlockInstance {
    /// The trip the block instance belongs to.
    pub trip_id: String,
    /// The scheduled start time of the trip.
    pub start_time: String,
    /// The service date of the block instance.
    pub service_date: String,
    /// The vehicles allocated to the block instance.
    pub vehicle_ids: Vec<String>,
    /// Whether the upstream API reported an error for this instance.
    pub error: bool,
}

impl BlockInstance {
    /// Whether the upstream API reported an error for this instance.
    #[must_use]
    pub const fn has_error(&self) -> bool {
        self.error
    }
}
