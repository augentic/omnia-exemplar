//! Static fixture tests for the gtfs-adapter routes and topics.
//!
//! Fixtures under `data/` are captured Kafka records from a live system;
//! each test takes a record's `value` and drives the stem's component
//! through `omnia_test::host` backends seeded with the upstream answers.

mod support;

use std::sync::Arc;

use axum::http::header::{AUTHORIZATION, CACHE_CONTROL, IF_NONE_MATCH};
use axum::http::{Method, Request, StatusCode};
use bytes::Bytes;
use common::topic;
use gtfs_adapter::vehicle_info::VehicleInfoReply;
use jiff::{SignedDuration, Timestamp};
use omnia_test::host::{self, HandleError, MatchedHttp};
use omnia_wasi_keyvalue::{Bucket, Error, FutureResult, KeyValueClient};
use serde_json::{Value, json};

use self::support::{
    Adapter, BLOCK_MGT_BASE, FLEET_BASE, allocation_query, fleet_query, ok, serial_data,
    trip_instance, trip_instances, trip_query,
};

const FLEET_QUERY: &[u8] = include_bytes!("../data/fleet-query.json");
const PULSE_TO_MOTION: &[u8] = include_bytes!("../data/realtime-pulse-to-motion.v1.json");
const TRAIN_AVL: &[u8] = include_bytes!("../data/realtime-train-avl.v1.json");
const PASSENGER_COUNT: &[u8] = include_bytes!("../data/realtime-passenger-count.v1.json");

fn fixture_value(raw: &[u8], index: usize) -> Value {
    let records: Value = serde_json::from_slice(raw).expect("should parse fixture");
    records[index]["value"].clone()
}

// Block Management finds the allocation as of this timestamp.
fn message_timestamp(value: &Value) -> Timestamp {
    value["messageData"]["timestamp"]
        .as_str()
        .expect("timestamp")
        .parse()
        .expect("RFC 3339 timestamp")
}

#[tokio::test]
async fn motion_location() {
    let value = fixture_value(PULSE_TO_MOTION, 0);
    let first = message_timestamp(&value);
    let fleet = fleet_query("EMP484");
    let first_allocation = allocation_query("59144", first);
    let adapter = Adapter::new(MatchedHttp::default().on(Method::GET, &fleet, ok(FLEET_QUERY)).on(
        Method::GET,
        &first_allocation,
        ok("null"),
    ))
    .await;

    adapter.deliver(topic::PULSE_TO_MOTION, value.to_string()).await.expect("location");

    let requests = adapter.http.requests();
    let urls: Vec<_> = requests.iter().map(|request| request.uri.to_string()).collect();
    assert_eq!(urls, [fleet, first_allocation]);
    for request in &requests[1..] {
        assert_eq!(request.headers[AUTHORIZATION], "Bearer mock_access_token:test-identity");
        assert!(!request.headers.contains_key(CACHE_CONTROL));
    }

    let published = adapter.sink.sent();
    assert_eq!(published.len(), 1);
    for record in published {
        assert_eq!(record.topic, topic::GTFS_VP);
        let key = record.metadata.as_ref().and_then(|metadata| metadata.get("key"));
        assert_eq!(key.map(String::as_str), Some("59144"));
        let entity: Value = serde_json::from_slice(&record.payload).expect("should parse payload");
        assert_eq!(entity["id"], "59144");
    }
}

#[tokio::test]
async fn motion_location_twice() {
    for allocation in [
        json!({
            "tripId": "TRIP-7",
            "startTime": "11:30:00",
            "serviceDate": "20251120",
            "vehicleIds": ["59144"],
            "error": false,
        }),
        Value::Null,
    ] {
        let first = fixture_value(PULSE_TO_MOTION, 0);
        let mut second = first.clone();
        second["messageData"]["timestamp"] =
            (message_timestamp(&first) + SignedDuration::from_secs(5)).to_string().into();
        let adapter = Adapter::new(
            MatchedHttp::default().on(Method::GET, fleet_query("EMP484"), ok(FLEET_QUERY)).on(
                Method::GET,
                allocation_query("59144", message_timestamp(&first)),
                ok(allocation.to_string()),
            ),
        )
        .await;
        let trip = serde_json::to_vec(&trip_instance("TRIP-7")).expect("should serialize");
        adapter.plant("motionGtfs.trip.vehicle.59144", &trip).await;

        for value in [first, second] {
            adapter
                .deliver(topic::PULSE_TO_MOTION, value.to_string())
                .await
                .expect("should succeed");
        }

        let published = adapter.sink.sent();
        assert_eq!(published.len(), 2);
        for record in &published {
            assert_eq!(record.topic, topic::GTFS_VP);
            let entity: Value =
                serde_json::from_slice(&record.payload).expect("should parse payload");
            assert_eq!(entity["id"], "59144");
            assert_eq!(entity["vehicle"]["trip"].is_null(), allocation.is_null());
        }

        let requests = adapter.http.requests();
        assert_eq!(
            requests
                .iter()
                .filter(|request| request.uri.to_string().starts_with(FLEET_BASE))
                .count(),
            1
        );
        let allocations: Vec<_> = requests
            .iter()
            .filter(|request| request.uri.to_string().starts_with(BLOCK_MGT_BASE))
            .collect();
        assert_eq!(allocations.len(), 1);
        assert!(!allocations[0].headers.contains_key(CACHE_CONTROL));
        assert!(!allocations[0].headers.contains_key(IF_NONE_MATCH));
    }
}

#[tokio::test]
async fn motion_without_gps() {
    let value = json!({
        "eventType": "location",
        "remoteData": { "externalId": "EMP484" },
        "messageData": { "timestamp": "2025-11-19T22:38:16.559Z" },
        "locationData": { "gpsAccuracy": 0.0 },
        "eventData": { "odometer": 862_094_108.0 },
    });
    // allocation matches the stored trip, so the current trip is retained
    let allocation = json!({
        "tripId": "TRIP-7",
        "startTime": "11:30:00",
        "serviceDate": "20251120",
        "vehicleIds": ["59144"],
        "error": false,
    });
    let adapter = Adapter::new(
        MatchedHttp::default().on(Method::GET, fleet_query("EMP484"), ok(FLEET_QUERY)).on(
            Method::GET,
            allocation_query("59144", message_timestamp(&value)),
            ok(allocation.to_string()),
        ),
    )
    .await;
    let trip = serde_json::to_vec(&trip_instance("TRIP-7")).expect("should serialize");
    adapter.plant("motionGtfs.trip.vehicle.59144", &trip).await;

    adapter.deliver(topic::PULSE_TO_MOTION, value.to_string()).await.expect("should succeed");

    let published = adapter.sink.sent();
    assert_eq!(published.len(), 1);

    let record = &published[0];
    assert_eq!(record.topic, topic::DEAD_RECKONING);

    let dr: Value = serde_json::from_slice(&record.payload).expect("should parse payload");
    assert_eq!(dr["trip"]["tripId"], "TRIP-7");
    assert_eq!(dr["vehicle"]["id"], "59144");
    assert_eq!(dr["position"]["odometer"], json!(862_094_108.0));
}

#[tokio::test]
async fn motion_unknown_event() {
    let adapter = Adapter::new(MatchedHttp::default()).await;
    let value = json!({
        "eventType": "somethingElse",
        "remoteData": { "externalId": "EMP484" },
        "messageData": { "timestamp": "2025-11-19T22:38:16.559Z" },
    });

    adapter.deliver(topic::PULSE_TO_MOTION, value.to_string()).await.expect("should succeed");

    assert!(adapter.sink.sent().is_empty());
    assert!(adapter.http.requests().is_empty());
}

#[tokio::test]
async fn train_avl() {
    let nova = fixture_value(TRAIN_AVL, 0);
    let motion = fixture_value(PULSE_TO_MOTION, 0);
    let mut motion_fleet: Value =
        serde_json::from_slice(FLEET_QUERY).expect("should parse fixture");
    motion_fleet[0]["tag"] = "motion".into();

    // EM633 is tagged "NOVA" and EMP484 "motion". Only EMP484's allocation is
    // scripted, so EM633 passing the filter fails on an unscripted request.
    let adapter = Adapter::new(
        MatchedHttp::default()
            .on(Method::GET, fleet_query("EM633"), ok(FLEET_QUERY))
            .on(Method::GET, fleet_query("EMP484"), ok(motion_fleet.to_string()))
            .on(Method::GET, allocation_query("59144", message_timestamp(&motion)), ok("null")),
    )
    .await;

    for value in [nova, motion] {
        adapter.deliver(topic::TRAIN_AVL, value.to_string()).await.expect("should succeed");
    }

    assert_eq!(adapter.sink.sent().len(), 1);
}

#[tokio::test]
async fn pax_occupancy() {
    let adapter = Adapter::new(MatchedHttp::default()).await;
    let key = "motionGtfs.occupancyStatus.32161.1347-05004-41400-2-89c4020e.20251120.113000";

    let value = fixture_value(PASSENGER_COUNT, 0);

    adapter.deliver(topic::PASSENGER_COUNT, value.to_string()).await.expect("should succeed");

    let stored = adapter.backends.state(key).await.expect("occupancy status should be stored");
    assert_eq!(stored, b"\"FEW_SEATS_AVAILABLE\"");

    // the same count without an occupancy status clears what was stored
    let mut value = value;
    value.as_object_mut().expect("object").remove("occupancyStatus");

    adapter.deliver(topic::PASSENGER_COUNT, value.to_string()).await.expect("should succeed");

    assert!(adapter.backends.state(key).await.is_none(), "occupancy status should be cleared");
}

#[tokio::test]
async fn pax_occupancy_unsupported_state() {
    #[derive(Clone, Debug)]
    struct UnsupportedState;

    impl KeyValueClient for UnsupportedState {
        fn open_bucket(&self, identifier: String) -> FutureResult<Arc<dyn Bucket>> {
            assert_eq!(identifier, host::STATE_BUCKET);
            Box::pin(async {
                Err(Error::Unsupported("state unavailable on this backend".into()).into())
            })
        }
    }

    let adapter = Adapter::new(MatchedHttp::default()).await;
    let runtime = adapter.boot_with_state(UnsupportedState).await;
    let payload = fixture_value(PASSENGER_COUNT, 0).to_string();
    let error = host::deliver(&runtime, topic::PASSENGER_COUNT, payload)
        .await
        .expect_err("the state backend refuses the write");
    runtime.shutdown();

    assert!(
        matches!(&error, HandleError::Rejected(reason) if reason.contains("state unavailable on this backend")),
        "{error}"
    );
}

#[tokio::test]
async fn serial_data_sign_on() {
    // a fixed past instant after 04:00 keeps the lookup to one service date
    let signed_on: Timestamp = "2025-11-20T12:00:00Z".parse().expect("timestamp");

    // 36:05:00 is 12:05 on the next day, so TRIP-EXT ranks behind TRIP-1
    // only if an extended-hours start time rolls over to that day
    let mut instance = trip_instance("TRIP-1");
    instance["startTime"] = "12:30:00".into();
    let mut extended = trip_instance("TRIP-EXT");
    extended["startTime"] = "36:05:00".into();
    let adapter = Adapter::new(MatchedHttp::default().on_matching(
        Method::POST,
        trip_instances(),
        trip_query("TRIP-1", "20251120"),
        ok(json!([extended, instance]).to_string()),
    ))
    .await;

    // the vehicle is currently on a different trip
    let trip = serde_json::to_vec(&trip_instance("TRIP-0")).expect("serialize");
    adapter.plant("motionGtfs.trip.vehicle.EM580", &trip).await;

    // sign on
    let message = serial_data("EM580", "TRIP-1", signed_on);
    adapter.deliver(topic::PULSE_TO_MOTION, message.clone()).await.expect("should succeed");

    let trip = adapter.backends.state("motionGtfs.trip.vehicle.EM580").await.expect("trip stored");
    let trip: Value = serde_json::from_slice(&trip).expect("should parse trip");
    assert_eq!(trip["tripId"], "TRIP-1");
    assert_eq!(
        adapter.backends.state("motionGtfs.vehicle.signOn.EM580").await,
        Some(signed_on.as_second().to_string().into_bytes())
    );

    // redelivery of the same sign-on is already applied
    adapter
        .deliver(topic::PULSE_TO_MOTION, message)
        .await
        .expect("should acknowledge a repeated sign-on");

    // an older sign-on for another trip is superseded
    let older = serial_data("EM580", "TRIP-2", signed_on - SignedDuration::from_secs(60));
    adapter
        .deliver(topic::PULSE_TO_MOTION, older)
        .await
        .expect("should acknowledge a superseded sign-on");

    let trip = adapter.backends.state("motionGtfs.trip.vehicle.EM580").await.expect("trip stored");
    let trip: Value = serde_json::from_slice(&trip).expect("should parse trip");
    assert_eq!(trip["tripId"], "TRIP-1");
    assert_eq!(
        adapter.backends.state("motionGtfs.serialTimestamp.EM580").await,
        Some(signed_on.as_second().to_string().into_bytes())
    );

    // the future check is against the wall clock
    let future =
        serial_data("EM580", "TRIP-1", Timestamp::now() + SignedDuration::from_secs(3_600));
    let error = adapter
        .deliver(topic::PULSE_TO_MOTION, future)
        .await
        .expect_err("should reject future-dated message");
    assert!(
        matches!(&error, HandleError::Rejected(reason) if reason.contains("future-dated")),
        "{error}"
    );

    // the repeated, superseded, and future-dated sign-ons add no lookup
    assert_eq!(adapter.http.requests().len(), 1);
}

#[tokio::test]
async fn serial_data_retry() {
    // a fixed past instant after 04:00 keeps the lookup to one service date
    let signed_on: Timestamp = "2025-11-20T12:00:00Z".parse().expect("timestamp");
    let adapter = Adapter::new(MatchedHttp::default()).await;

    // the vehicle is currently on a different trip, so the sign-on looks the new one up
    let trip = serde_json::to_vec(&trip_instance("TRIP-0")).expect("serialize");
    adapter.plant("motionGtfs.trip.vehicle.EM580", &trip).await;

    // no lookup is scripted, so the request fails as a transport error
    let message = serial_data("EM580", "TRIP-1", signed_on);
    let error = adapter
        .deliver(topic::PULSE_TO_MOTION, message.clone())
        .await
        .expect_err("lookup cannot reach Trip Management");
    assert!(matches!(error, HandleError::Released { .. }), "{error}");

    let stored = adapter.backends.state("motionGtfs.trip.vehicle.EM580").await.expect("trip");
    let stored: Value = serde_json::from_slice(&stored).expect("should parse trip");
    assert_eq!(stored["tripId"], "TRIP-0");

    // clones share routes, so scripting this one answers the next delivery
    let _scripted = adapter.http.clone().on_matching(
        Method::POST,
        trip_instances(),
        trip_query("TRIP-1", "20251120"),
        ok(json!([trip_instance("TRIP-1")]).to_string()),
    );

    adapter.deliver(topic::PULSE_TO_MOTION, message).await.expect("retry applies the sign-on");

    let trip = adapter.backends.state("motionGtfs.trip.vehicle.EM580").await.expect("trip stored");
    let trip: Value = serde_json::from_slice(&trip).expect("should parse trip");
    assert_eq!(trip["tripId"], "TRIP-1");
    let applied = Some(signed_on.as_second().to_string().into_bytes());
    assert_eq!(adapter.backends.state("motionGtfs.vehicle.signOn.EM580").await, applied);
    assert_eq!(adapter.backends.state("motionGtfs.serialTimestamp.EM580").await, applied);
}

#[tokio::test]
async fn vehicle_info_state() {
    let adapter = Adapter::new(MatchedHttp::default().on(
        Method::GET,
        fleet_query("EMP484"),
        ok(FLEET_QUERY),
    ))
    .await;
    let trip = serde_json::to_vec(&trip_instance("TRIP-7")).expect("serialize");
    adapter.plant("motionGtfs.trip.vehicle.EMP484", &trip).await;
    adapter.plant("motionGtfs.vehicle.signOn.EMP484", b"1763592000").await;

    let request = Request::get("/info/EMP484").body(Bytes::new()).expect("request");
    let response = adapter.send(request).await;

    assert_eq!(response.status(), StatusCode::OK);
    let reply: VehicleInfoReply = serde_json::from_slice(response.body()).expect("reply");
    assert_eq!(reply.sign_on_time.as_deref(), Some("1763592000"));
    assert_eq!(reply.trip_info.expect("trip info").trip_id, "TRIP-7");
    assert_eq!(reply.fleet_info.expect("fleet info").id, "59144");
}

// a `:` cannot sit in a state key segment, so the id never reaches a key
#[tokio::test]
async fn non_portable_vehicle_id() {
    let adapter = Adapter::new(MatchedHttp::default()).await;

    let request = Request::get("/info/EMP:484").body(Bytes::new()).expect("request");
    let response = adapter.send(request).await;

    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    let body: Value = serde_json::from_slice(response.body()).expect("error JSON");
    assert_eq!(body["error"], "bad_request");
    assert!(body["message"].as_str().is_some_and(|msg| msg.contains("EMP:484")), "{body}");
    assert!(adapter.http.requests().is_empty());
}
