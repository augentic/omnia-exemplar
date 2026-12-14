//! State store key conventions.
//!
//! All gtfs-adapter state lives under the `motionGtfs.` prefix, namespaced by
//! purpose and then by identifier:
//!
//! | Key | Value |
//! | --- | --- |
//! | `motionGtfs.allocation.{vehicle_id}` | the train's decoded [`BlockInstance`](crate::block_mgt::BlockInstance), or `null` when unallocated |
//! | `motionGtfs.trip.vehicle.{vehicle_id}` | the vehicle's current [`TripInstance`](crate::trip::TripInstance) |
//! | `motionGtfs.vehicle.signOn.{vehicle_id}` | the Unix timestamp of the vehicle's sign-on |
//! | `motionGtfs.serialTimestamp.{vehicle_id}` | the newest sign-on time applied for the vehicle |
//! | `motionGtfs.occupancyStatus.{vehicle_id}.{trip_id}.{start_date}.{start_time}` | the GTFS-realtime occupancy status, keyed on the start time without its colons |
//!
//! A vehicle id from a request becomes a segment only when [`is_portable`]
//! accepts it. God-mode overrides live under a separate `god_mode.` prefix
//! (see `god_mode`) so operational overrides are never confused with
//! pipeline state.

#[must_use]
pub fn allocation(vehicle_id: &str) -> String {
    format!("motionGtfs.allocation.{vehicle_id}")
}

#[must_use]
pub fn trip(vehicle_id: &str) -> String {
    format!("motionGtfs.trip.vehicle.{vehicle_id}")
}

#[must_use]
pub fn sign_on(vehicle_id: &str) -> String {
    format!("motionGtfs.vehicle.signOn.{vehicle_id}")
}

#[must_use]
pub fn serial_timestamp(vehicle_id: &str) -> String {
    format!("motionGtfs.serialTimestamp.{vehicle_id}")
}

#[must_use]
pub fn occupancy_status(
    vehicle_id: &str, trip_id: &str, start_date: &str, start_time: &str,
) -> String {
    let start_time = start_time.replace(':', "");
    format!("motionGtfs.occupancyStatus.{vehicle_id}.{trip_id}.{start_date}.{start_time}")
}

// A segment sits between `.` separators, so it never holds one.
#[must_use]
pub fn is_portable(segment: &str) -> bool {
    !segment.is_empty()
        && segment.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-')
}
