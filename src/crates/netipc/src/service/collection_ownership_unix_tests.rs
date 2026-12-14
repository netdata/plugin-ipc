use super::*;
use crate::protocol::{
    OWNERSHIP_FLAG_COLLECTING, OWNERSHIP_INTENT_RELEASE, OWNERSHIP_INTENT_RENEW,
    OWNERSHIP_STATUS_OWNED, OWNERSHIP_STATUS_RELEASED, OwnershipBuilder, OwnershipRequestItem,
    OwnershipRequestView, OwnershipResponse, encode_ownership_response, ownership_request_size,
};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

const TEST_RUN_DIR: &str = "/tmp/nipc_ownership_rust_test";
const AUTH_TOKEN: u64 = 0xA11CE;
const PROVIDER_INSTANCE: u64 = 0xC0FFEE;
const LEASE_MS: u32 = 30000;
const RENEW_MS: u32 = 5000;
const CLIENT_REQUEST_LIMIT: u32 = 32 * 1024;
static SERVICE_COUNTER: AtomicU64 = AtomicU64::new(0);

fn ensure_run_dir() {
    let _ = std::fs::create_dir_all(TEST_RUN_DIR);
}

fn unique_service(prefix: &str) -> String {
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let service = format!(
        "{}_{}_{}_{}",
        prefix,
        std::process::id(),
        SERVICE_COUNTER.fetch_add(1, Ordering::Relaxed) + 1,
        stamp
    );
    crate::test_locks::track(TEST_RUN_DIR, &service);
    service
}

fn socket_path(service: &str) -> PathBuf {
    PathBuf::from(format!("{TEST_RUN_DIR}/{service}.sock"))
}

fn cleanup(service: &str) {
    let _ = std::fs::remove_file(socket_path(service));
}

fn server_config() -> ServerConfig {
    ServerConfig {
        supported_profiles: PROFILE_BASELINE,
        preferred_profiles: PROFILE_BASELINE,
        max_request_payload_bytes: 64 * 1024,
        max_request_batch_items: 1,
        max_response_payload_bytes: 0, // Start at the default and allow growth.
        auth_token: AUTH_TOKEN,
    }
}

fn client_config() -> ClientConfig {
    ClientConfig {
        supported_profiles: PROFILE_BASELINE,
        preferred_profiles: PROFILE_BASELINE,
        max_request_payload_bytes: CLIENT_REQUEST_LIMIT,
        max_request_batch_items: 1,
        max_response_payload_bytes: 1024,
        auth_token: AUTH_TOKEN,
    }
}

/// Answers every RENEW item OWNED and every RELEASE item RELEASED.
fn answer_owned(req: &OwnershipRequestView<'_>, builder: &mut OwnershipBuilder<'_>) -> bool {
    builder.set_header(PROVIDER_INSTANCE, LEASE_MS, RENEW_MS);
    for i in 0..req.item_count {
        let Ok(item) = req.item(i) else {
            return false;
        };
        let status = if item.intent == OWNERSHIP_INTENT_RELEASE {
            OWNERSHIP_STATUS_RELEASED
        } else {
            OWNERSHIP_STATUS_OWNED
        };
        if builder.set_status(i, status).is_err() {
            return false;
        }
    }
    true
}

type HandlerFn = fn(&OwnershipRequestView<'_>, &mut OwnershipBuilder<'_>) -> bool;

fn handler(handle: HandlerFn) -> Handler {
    Handler {
        handle: Some(Arc::new(handle)),
    }
}

/// Unit and job strings of a request with `count` items.
struct RequestStrings {
    units: Vec<Vec<u8>>,
    jobs: Vec<Vec<u8>>,
}

impl RequestStrings {
    fn new(count: usize) -> Self {
        Self {
            units: (0..count)
                .map(|i| format!("snmp:device-{i:04}").into_bytes())
                .collect(),
            jobs: (0..count)
                .map(|i| format!("job-{i:04}").into_bytes())
                .collect(),
        }
    }

    /// Even items renew a collected unit, odd items release one.
    fn items(&self) -> Vec<OwnershipRequestItem<'_>> {
        let pairs = self.units.iter().zip(&self.jobs);
        pairs
            .enumerate()
            .map(|(i, (unit, job))| OwnershipRequestItem {
                intent: if i % 2 == 0 {
                    OWNERSHIP_INTENT_RENEW
                } else {
                    OWNERSHIP_INTENT_RELEASE
                },
                flags: if i % 2 == 0 {
                    OWNERSHIP_FLAG_COLLECTING
                } else {
                    0
                },
                unit,
                module: b"snmp",
                job,
                ..OwnershipRequestItem::default()
            })
            .collect()
    }
}

fn request<'a>(items: &'a [OwnershipRequestItem<'a>]) -> OwnershipRequest<'a> {
    OwnershipRequest {
        consumer_id: 77,
        consumer_name: b"rust",
        items,
    }
}

fn want_statuses(items: &[OwnershipRequestItem<'_>]) -> Vec<u16> {
    let status = |item: &OwnershipRequestItem<'_>| {
        if item.intent == OWNERSHIP_INTENT_RELEASE {
            OWNERSHIP_STATUS_RELEASED
        } else {
            OWNERSHIP_STATUS_OWNED
        }
    };
    items.iter().map(status).collect()
}

fn statuses(view: &OwnershipResponseView<'_>) -> Vec<u16> {
    (0..view.item_count)
        .map(|i| view.status(i).unwrap())
        .collect()
}

struct TestServer {
    _inner: raw::RunningTestServer,
}

impl TestServer {
    fn start(service: &str, handler: Handler) -> Self {
        ensure_run_dir();
        cleanup(service);
        let config = server_config();
        let server = ManagedServer::with_workers(TEST_RUN_DIR, service, config, handler, 2);
        Self {
            _inner: server.inner.spawn_for_test(),
        }
    }

    /// A raw server that answers every request with well-formed statuses
    /// from `answer`, below the typed server checks.
    fn start_raw(service: &str, answer: fn(u32) -> Vec<u16>) -> Self {
        ensure_run_dir();
        cleanup(service);
        let dispatch: raw::DispatchHandler = Arc::new(move |request, response_buf| {
            let Ok(req) = OwnershipRequestView::decode(request) else {
                return Err(raw::DispatchError::BadEnvelope);
            };
            let statuses = answer(req.item_count);
            let resp = OwnershipResponse {
                provider_instance: PROVIDER_INSTANCE,
                lease_ms: LEASE_MS,
                renew_ms: RENEW_MS,
                statuses: &statuses,
            };
            match encode_ownership_response(&resp, response_buf) {
                Ok(n) => Ok(n),
                Err(_) => Err(raw::DispatchError::Overflow),
            }
        });
        let server = raw::ManagedServer::new(
            TEST_RUN_DIR,
            service,
            server_config().into_transport(),
            METHOD_COLLECTION_OWNERSHIP,
            Some(dispatch),
        );
        Self {
            _inner: server.spawn_for_test(),
        }
    }
}

/// The server listens before tests connect, so one refresh must succeed.
fn connect_ready(service: &str) -> CollectionOwnershipClient {
    let mut client = CollectionOwnershipClient::new(TEST_RUN_DIR, service, client_config());
    client.refresh();
    assert!(client.ready(), "client did not reach READY state");
    client
}

#[test]
fn test_collection_ownership_round_trip_unix() {
    let service = unique_service("ownership_round_trip");
    let _server = TestServer::start(&service, handler(answer_owned));
    let mut client = connect_ready(&service);
    client.set_call_timeout(5000);
    client.abort();
    client.clear_abort();
    assert_eq!(client.status().state, ClientState::Ready);

    // 200 items answer with 1632 bytes, above the initial 1024-byte
    // response capacity.
    for count in [0, 2, 200] {
        let strings = RequestStrings::new(count);
        let items = strings.items();
        let view = client
            .call_with_timeout(&request(&items), 5000)
            .unwrap_or_else(|err| panic!("{count} items: {err}"));
        let header = (view.provider_instance, view.lease_ms, view.renew_ms);
        assert_eq!(header, (PROVIDER_INSTANCE, LEASE_MS, RENEW_MS), "{count}");
        assert_eq!(statuses(&view), want_statuses(&items), "{count} items");
        assert_eq!(client.status().reconnect_count, u32::from(count == 200));
    }
}

#[test]
fn test_collection_ownership_eighth_overflow_retry() {
    let service = unique_service("ownership_retry_limit");
    ensure_run_dir();
    let mut config = server_config();
    config.max_request_payload_bytes = 2 << 20;
    let server = ManagedServer::new(TEST_RUN_DIR, &service, config, handler(answer_owned));
    let _server = server.inner.spawn_for_test();
    let mut config = client_config();
    config.max_request_payload_bytes = 2 << 20;
    let mut client = CollectionOwnershipClient::new(TEST_RUN_DIR, &service, config);
    client.refresh();

    // A 131104-byte reply first fits after eight doublings from 1024.
    let strings = RequestStrings::new(16384);
    let items = strings.items();
    let view = client.call(&request(&items)).expect("eighth retry");
    assert_eq!(statuses(&view), want_statuses(&items));
    assert_eq!(client.status().reconnect_count, 8);
}

#[test]
fn test_collection_ownership_rejects_invalid_request_unix() {
    let service = unique_service("ownership_invalid");
    let _server = TestServer::start(&service, handler(answer_owned));
    let mut client = connect_ready(&service);

    let strings = RequestStrings::new(1);
    let items = strings.items();
    let mut req = request(&items);
    req.consumer_id = 0;
    assert_eq!(client.call(&req).unwrap_err(), NipcError::BadLayout);
    assert!(client.ready(), "client not ready after a rejected request");
}

#[test]
fn test_collection_ownership_rejects_oversized_request_unix() {
    let service = unique_service("ownership_oversized");
    let _server = TestServer::start(&service, handler(answer_owned));
    let mut client = connect_ready(&service);

    let strings = RequestStrings::new(400);
    let items = strings.items();
    let req = request(&items);
    let size = ownership_request_size(&req).unwrap();
    let limit = CLIENT_REQUEST_LIMIT as usize;
    assert!(size > limit, "request of {size} bytes");
    assert_eq!(client.call(&req).unwrap_err(), NipcError::Overflow);
    assert!(client.ready(), "client not ready after overflow");
    assert_eq!(
        client.inner.request_scratch_len(),
        0,
        "request scratch grew for a request rejected locally"
    );

    let strings = RequestStrings::new(2);
    let items = strings.items();
    let view = client.call(&request(&items)).expect("call after overflow");
    assert_eq!(statuses(&view), want_statuses(&items));
}

fn answer_released(req: &OwnershipRequestView<'_>, b: &mut OwnershipBuilder<'_>) -> bool {
    b.set_header(PROVIDER_INSTANCE, LEASE_MS, RENEW_MS);
    for i in 0..req.item_count {
        let _ = b.set_status(i, OWNERSHIP_STATUS_RELEASED);
    }
    true
}

fn leave_statuses_unset(_: &OwnershipRequestView<'_>, b: &mut OwnershipBuilder<'_>) -> bool {
    b.set_header(PROVIDER_INSTANCE, LEASE_MS, RENEW_MS);
    true
}

#[test]
fn test_collection_ownership_handler_mistakes_fail_the_call_unix() {
    let cases: [(&str, HandlerFn); 3] = [
        ("handler failure", |_, _| false),
        ("renew answered released", answer_released),
        ("status left unset", leave_statuses_unset),
    ];

    for (name, handle) in cases {
        let service = unique_service("ownership_handler_mistake");
        let _server = TestServer::start(&service, handler(handle));
        let mut client = connect_ready(&service);
        let strings = RequestStrings::new(2);
        let items = strings.items();
        // The server answers INTERNAL_ERROR, which the client reports as a
        // bad layout.
        let result = client.call_with_timeout(&request(&items), 5000);
        assert_eq!(result.map(|_| ()), Err(NipcError::BadLayout), "{name}");
    }
}

#[test]
fn test_collection_ownership_client_rejects_provider_bugs_unix() {
    let cases: [(&str, fn(u32) -> Vec<u16>, NipcError); 3] = [
        (
            "item count differs",
            |count| vec![OWNERSHIP_STATUS_OWNED; count as usize + 1],
            NipcError::BadItemCount,
        ),
        (
            "release answered owned",
            |count| vec![OWNERSHIP_STATUS_OWNED; count as usize],
            NipcError::BadLayout,
        ),
        (
            "renew answered released",
            |count| vec![OWNERSHIP_STATUS_RELEASED; count as usize],
            NipcError::BadLayout,
        ),
    ];

    for (name, answer, want) in cases {
        let service = unique_service("ownership_provider_bug");
        let _server = TestServer::start_raw(&service, answer);
        let mut client = connect_ready(&service);
        let strings = RequestStrings::new(2);
        let items = strings.items();
        let result = client.call_with_timeout(&request(&items), 5000);
        assert_eq!(result.map(|_| ()), Err(want), "{name}");
    }
}

#[test]
fn test_collection_ownership_not_ready_and_abort_unix() {
    let service = unique_service("ownership_not_ready");
    ensure_run_dir();
    cleanup(&service);

    let mut client = CollectionOwnershipClient::new(TEST_RUN_DIR, &service, client_config());
    assert!(!client.ready());
    assert!(client.refresh());
    assert_eq!(client.status().state, ClientState::NotFound);

    client.set_call_timeout(1);
    let abort = client.abort_handle();
    abort.abort();
    let result = client.call_with_timeout(&request(&[]), 1);
    assert_eq!(result.map(|_| ()), Err(NipcError::NotReady));
    client.clear_abort();
    client.close();
    assert_eq!(client.status().state, ClientState::Disconnected);
}

#[test]
fn test_collection_ownership_abort_ends_ready_session_unix() {
    let service = unique_service("ownership_abort");
    let _server = TestServer::start(&service, handler(answer_owned));
    let mut client = connect_ready(&service);

    client.abort_handle().abort();
    let strings = RequestStrings::new(2);
    let items = strings.items();
    let result = client.call_with_timeout(&request(&items), 5000);
    assert_eq!(result.map(|_| ()), Err(NipcError::Aborted));
    assert_eq!(client.status().state, ClientState::Broken);

    client.clear_abort();
    assert!(client.refresh());
    assert!(
        client.ready(),
        "client not ready after the abort was cleared"
    );
    let view = client.call(&request(&items)).expect("call after abort");
    assert_eq!(statuses(&view), want_statuses(&items));
}

#[test]
fn test_collection_ownership_managed_server_new_stopped_unix() {
    let server = ManagedServer::new(
        TEST_RUN_DIR,
        "ownership-facade-new-unix",
        ServerConfig::default(),
        Handler::default(),
    );
    let running = server.running_flag();
    assert!(!running.load(Ordering::SeqCst));
    server.stop();
    assert!(!running.load(Ordering::SeqCst));
}
