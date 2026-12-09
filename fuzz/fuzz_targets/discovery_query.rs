//! A discovery query as the PC reads it from any datagram on the network (before any
//! trust): never a panic, and a query that reads is written back to one that reads the
//! same.
#![no_main]

use libfuzzer_sys::fuzz_target;
use prostir_proto::discovery::{Query, QueryRef};

fuzz_target!(|data: &[u8]| {
    if let Some(q) = QueryRef::read(data) {
        let _ = q.looks_for(&[7; 32]);
        let owned = Query::decode(data).unwrap();
        assert_eq!(Query::decode(&owned.encode()), Some(owned));
    }
});
