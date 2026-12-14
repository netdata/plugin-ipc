//! L2 collection-ownership service facade.
//!
//! Each call sends one logical request. It can resend on reconnect but
//! never splits the request. Callers spread their units across calls.

use super::raw;
use crate::protocol::{
    METHOD_COLLECTION_OWNERSHIP, NipcError, OwnershipRequest, OwnershipResponseView,
    PROFILE_BASELINE,
};

#[cfg(unix)]
use crate::transport::posix::{
    ClientConfig as TransportClientConfig, ServerConfig as TransportServerConfig,
};

#[cfg(windows)]
use crate::transport::windows::{
    ClientConfig as TransportClientConfig, ServerConfig as TransportServerConfig,
};

use std::sync::Arc;
use std::sync::atomic::AtomicBool;

pub use raw::{
    ClientAbortHandle, ClientState, ClientStatus, CollectionOwnershipHandler, StopHandle,
};

#[derive(Debug, Clone)]
pub struct ClientConfig {
    pub supported_profiles: u32,
    pub preferred_profiles: u32,
    pub max_request_payload_bytes: u32,
    pub max_request_batch_items: u32,
    pub max_response_payload_bytes: u32,
    pub auth_token: u64,
}

impl Default for ClientConfig {
    fn default() -> Self {
        Self {
            supported_profiles: PROFILE_BASELINE,
            preferred_profiles: 0,
            max_request_payload_bytes: 0,
            max_request_batch_items: 0,
            max_response_payload_bytes: 0,
            auth_token: 0,
        }
    }
}

impl ClientConfig {
    fn into_transport(self) -> TransportClientConfig {
        let mut transport = TransportClientConfig::default();
        transport.supported_profiles = self.supported_profiles;
        transport.preferred_profiles = self.preferred_profiles;
        transport.max_request_payload_bytes = self.max_request_payload_bytes;
        transport.max_request_batch_items = self.max_request_batch_items;
        transport.max_response_payload_bytes = self.max_response_payload_bytes;
        transport.max_response_batch_items = self.max_request_batch_items;
        transport.auth_token = self.auth_token;
        transport
    }
}

#[derive(Debug, Clone)]
pub struct ServerConfig {
    pub supported_profiles: u32,
    pub preferred_profiles: u32,
    pub max_request_payload_bytes: u32,
    pub max_request_batch_items: u32,
    pub max_response_payload_bytes: u32,
    pub auth_token: u64,
}

impl Default for ServerConfig {
    fn default() -> Self {
        Self {
            supported_profiles: PROFILE_BASELINE,
            preferred_profiles: 0,
            max_request_payload_bytes: 0,
            max_request_batch_items: 0,
            max_response_payload_bytes: 0,
            auth_token: 0,
        }
    }
}

impl ServerConfig {
    fn into_transport(self) -> TransportServerConfig {
        let mut transport = TransportServerConfig::default();
        transport.supported_profiles = self.supported_profiles;
        transport.preferred_profiles = self.preferred_profiles;
        transport.max_request_payload_bytes = self.max_request_payload_bytes;
        transport.max_request_batch_items = self.max_request_batch_items;
        transport.max_response_payload_bytes = self.max_response_payload_bytes;
        transport.max_response_batch_items = self.max_request_batch_items;
        transport.auth_token = self.auth_token;
        transport
    }
}

pub struct CollectionOwnershipClient {
    inner: raw::RawClient,
}

impl CollectionOwnershipClient {
    pub fn new(run_dir: &str, service_name: &str, config: ClientConfig) -> Self {
        let transport = config.into_transport();
        let inner = raw::RawClient::new_collection_ownership(run_dir, service_name, transport);
        Self { inner }
    }

    pub fn refresh(&mut self) -> bool {
        self.inner.refresh()
    }

    pub fn ready(&self) -> bool {
        self.inner.ready()
    }

    pub fn status(&self) -> ClientStatus {
        self.inner.status()
    }

    pub fn set_call_timeout(&mut self, timeout_ms: u32) {
        self.inner.set_call_timeout(timeout_ms);
    }

    pub fn abort_handle(&self) -> ClientAbortHandle {
        self.inner.abort_handle()
    }

    pub fn abort(&self) {
        self.inner.abort();
    }

    pub fn clear_abort(&self) {
        self.inner.clear_abort();
    }

    /// May resend the whole request on reconnect. Copy any data you need
    /// from the returned view before the next call on this client.
    pub fn call(
        &mut self,
        req: &OwnershipRequest<'_>,
    ) -> Result<OwnershipResponseView<'_>, NipcError> {
        raw::RawClient::call_collection_ownership(&mut self.inner, req)
    }

    pub fn call_with_timeout(
        &mut self,
        req: &OwnershipRequest<'_>,
        timeout_ms: u32,
    ) -> Result<OwnershipResponseView<'_>, NipcError> {
        raw::RawClient::call_collection_ownership_with_timeout(&mut self.inner, req, timeout_ms)
    }

    pub fn close(&mut self) {
        self.inner.close();
    }
}

impl Drop for CollectionOwnershipClient {
    fn drop(&mut self) {
        self.close();
    }
}

#[derive(Clone, Default)]
pub struct Handler {
    /// Sets the response header and one status per request item.
    pub handle: Option<CollectionOwnershipHandler>,
}

pub struct ManagedServer {
    inner: raw::ManagedServer,
}

impl ManagedServer {
    pub fn new(run_dir: &str, service_name: &str, config: ServerConfig, handler: Handler) -> Self {
        Self::with_workers(run_dir, service_name, config, handler, 8)
    }

    pub fn with_workers(
        run_dir: &str,
        service_name: &str,
        config: ServerConfig,
        handler: Handler,
        worker_count: usize,
    ) -> Self {
        let raw_handler = handler.handle.map(raw::collection_ownership_dispatch);
        Self {
            inner: raw::ManagedServer::with_workers(
                run_dir,
                service_name,
                config.into_transport(),
                METHOD_COLLECTION_OWNERSHIP,
                raw_handler,
                worker_count,
            ),
        }
    }

    pub fn run(&mut self) -> Result<(), NipcError> {
        self.inner.run()
    }

    /// Obtain before moving the server to the thread that calls run().
    pub fn stop_handle(&self) -> StopHandle {
        self.inner.stop_handle()
    }

    pub fn stop(&self) {
        self.inner.stop();
    }

    /// Returns a signal that is set once `run()` accepts connections.
    pub fn listening_signal(&self) -> raw::ListeningSignal {
        self.inner.listening_signal()
    }

    /// For diagnostics. Use stop_handle() to wake a blocked listener.
    pub fn running_flag(&self) -> Arc<AtomicBool> {
        self.inner.running_flag()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::PROFILE_SHM_FUTEX;
    use std::sync::Arc;
    use std::sync::atomic::Ordering;

    #[test]
    fn stop_running_ownership_server() {
        #[cfg(windows)]
        let dir = std::env::temp_dir();
        let name = format!("ownership_stop_{}", std::process::id());
        #[cfg(unix)]
        let dir = std::path::PathBuf::from("/tmp");
        let dir = dir.to_str().unwrap();
        #[cfg(unix)]
        crate::test_locks::track(dir, &name);
        let mut server =
            ManagedServer::new(dir, &name, ServerConfig::default(), Handler::default());
        let stop = server.stop_handle();
        let listening = server.listening_signal();
        let thread = std::thread::spawn(move || server.run());
        let started = listening.wait(std::time::Duration::from_secs(10));
        stop.stop();
        assert_eq!(thread.join().unwrap(), Ok(()));
        assert!(started);
    }

    #[test]
    fn client_config_maps_to_transport() {
        let cfg = ClientConfig {
            supported_profiles: PROFILE_BASELINE | PROFILE_SHM_FUTEX,
            preferred_profiles: PROFILE_SHM_FUTEX,
            max_request_payload_bytes: 4096,
            max_request_batch_items: 17,
            max_response_payload_bytes: 8192,
            auth_token: 99,
        };

        let transport = cfg.into_transport();
        assert_eq!(
            transport.supported_profiles,
            PROFILE_BASELINE | PROFILE_SHM_FUTEX
        );
        assert_eq!(transport.preferred_profiles, PROFILE_SHM_FUTEX);
        assert_eq!(transport.max_request_payload_bytes, 4096);
        assert_eq!(transport.max_request_batch_items, 17);
        assert_eq!(transport.max_response_batch_items, 17);
        assert_eq!(transport.max_response_payload_bytes, 8192);
        assert_eq!(transport.auth_token, 99);
    }

    #[test]
    fn server_config_maps_to_transport() {
        let cfg = ServerConfig {
            supported_profiles: PROFILE_BASELINE | PROFILE_SHM_FUTEX,
            preferred_profiles: PROFILE_SHM_FUTEX,
            max_request_payload_bytes: 4096,
            max_request_batch_items: 23,
            max_response_payload_bytes: 16384,
            auth_token: 123,
        };

        let transport = cfg.into_transport();
        assert_eq!(
            transport.supported_profiles,
            PROFILE_BASELINE | PROFILE_SHM_FUTEX
        );
        assert_eq!(transport.preferred_profiles, PROFILE_SHM_FUTEX);
        assert_eq!(transport.max_request_payload_bytes, 4096);
        assert_eq!(transport.max_request_batch_items, 23);
        assert_eq!(transport.max_response_batch_items, 23);
        assert_eq!(transport.max_response_payload_bytes, 16384);
        assert_eq!(transport.auth_token, 123);
    }

    #[test]
    fn managed_server_initializes_stopped_with_handler() {
        let handler = Handler {
            handle: Some(Arc::new(|_, _| true)),
        };
        let server = ManagedServer::with_workers(
            "/tmp/netipc-ownership-test",
            "ownership-facade-test",
            ServerConfig::default(),
            handler,
            0,
        );
        let running = server.running_flag();

        assert!(!running.load(Ordering::SeqCst));
        server.stop();
        assert!(!running.load(Ordering::SeqCst));
    }

    #[cfg(windows)]
    #[test]
    fn client_lifecycle_without_server_windows() {
        let mut client = CollectionOwnershipClient::new(
            r"C:\Temp\nipc-ownership-facade",
            "ownership-facade-no-server",
            ClientConfig::default(),
        );
        assert!(!client.ready());
        assert!(client.refresh());
        assert_eq!(client.status().state, ClientState::NotFound);

        let req = OwnershipRequest {
            consumer_id: 1,
            consumer_name: b"test",
            items: &[],
        };
        assert_eq!(client.call(&req).unwrap_err(), NipcError::NotReady);
        assert_eq!(client.status().error_count, 1);

        client.close();
        assert_eq!(client.status().state, ClientState::Disconnected);
    }

    #[cfg(windows)]
    #[test]
    fn managed_server_new_initializes_stopped_windows() {
        let server = ManagedServer::new(
            r"C:\Temp\nipc-ownership-facade",
            "ownership-facade-new",
            ServerConfig::default(),
            Handler::default(),
        );
        let running = server.running_flag();
        assert!(!running.load(Ordering::SeqCst));
        server.stop();
        assert!(!running.load(Ordering::SeqCst));
    }
}

#[cfg(all(test, unix))]
#[path = "collection_ownership_unix_tests.rs"]
mod unix_tests;
