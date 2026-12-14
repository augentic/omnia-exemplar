# GTFS Adapter

The largest domain crate. Handles multiple message types for realtime train
position and passenger count data:

- **Motion messages** (`realtime-pulse-to-motion.v1`) — vehicle position
  and arrival/departure updates, published onward as GTFS-realtime vehicle
  positions (`realtime-gtfs-vp.v1`) or dead-reckoning estimates
  (`realtime-dead-reckoning.v1`).
- **Train AVL** (`realtime-train-avl.v1`) — Motion AVL events filtered
  to Motion-tagged train vehicles before standard processing.
- **Passenger count** (`realtime-passenger-count.v1`) — onboard
  passenger count events, stored as occupancy status.

Also provides an HTTP vehicle info lookup, and — behind the off-by-default
`god-mode` cargo feature — an operational override that forces a vehicle onto
a trip via the state store.

State lives under the `motionGtfs.` prefix; see `src/state_keys.rs` for the
key catalog. A vehicle id that is not a portable key segment is refused with
`400` before any key is built from it.

Each train's decoded Block Management allocation, including an empty answer,
is cached for twenty seconds. A miss fetches the allocation at the message's
timestamp. That answer serves all messages for the train until it expires,
even if their timestamps differ. Fleet lookups retain the HTTP cache.

## Tests

- `tests/static.rs` — captured Kafka fixtures (`data/`) delivered to the
  stem's component (`guest.rs`, compiled by `build.rs`) over
  `omnia_test::host` backends. `tests/support/` seeds the configuration and
  state, and declares the exact upstream URLs each test seeds on
  `MatchedHttp`. The scenarios cover vehicle positions, dead reckoning,
  allocation caching, repeated, superseded and retried sign-ons, tag
  filtering, occupancy status, and vehicle info.
- `tests/god_mode.rs` — the feature-gated override: refused when disabled,
  and, when enabled, applied to the next sign-on (run with
  `--features god-mode`).
