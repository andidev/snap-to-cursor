//! The phone server, bound on demand. Binding the LAN listeners is what makes Windows ask about
//! the firewall, so nothing binds until something asks for the server, and then only once.

use std::sync::{Arc, Mutex};

use crate::i18n::t;
use crate::phone_server::{self, PhoneState};

/// What the phone server is doing now, for Settings.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[serde(tag = "state", rename_all = "lowercase")]
pub enum PhoneServiceView {
    Off,
    On,
    Failed { message: String },
}

pub struct PhoneService {
    state: PhoneState,
    port: u16,
    /// Taken on the first successful bind (the mDNS responders start there).
    on_first_start: Mutex<Option<Box<dyn FnOnce() + Send>>>,
    /// Held across the bind, so concurrent callers bind once.
    run: Mutex<PhoneServiceView>,
}

impl PhoneService {
    pub fn new(
        state: PhoneState,
        port: u16,
        on_first_start: Box<dyn FnOnce() + Send>,
    ) -> Arc<PhoneService> {
        Arc::new(PhoneService {
            state,
            port,
            on_first_start: Mutex::new(Some(on_first_start)),
            run: Mutex::new(PhoneServiceView::Off),
        })
    }

    /// The phone uploads, under way or not (there are none before the server binds).
    pub fn uploads(&self) -> Arc<crate::phone_uploads::Uploads> {
        self.state.uploads.clone()
    }

    /// Binds and serves on the first call; later calls return Ok at once. After a failure the
    /// next call tries again. Err carries the tray's "port in use" text.
    pub fn ensure_started(&self) -> Result<(), String> {
        let mut run = self.run.lock().unwrap();
        if *run == PhoneServiceView::On {
            return Ok(());
        }
        match self.bind_and_serve() {
            Ok(()) => {
                *run = PhoneServiceView::On;
                if let Some(first) = self.on_first_start.lock().unwrap().take() {
                    first();
                }
                Ok(())
            }
            Err(e) => {
                eprintln!("phone server could not bind port {}: {e}", self.port);
                let message = t(
                    "tray-port-in-use",
                    &[("port", self.port.to_string().into())],
                );
                *run = PhoneServiceView::Failed {
                    message: message.clone(),
                };
                Err(message)
            }
        }
    }

    pub fn view(&self) -> PhoneServiceView {
        self.run.lock().unwrap().clone()
    }

    /// Binds all interfaces, IPv4 and IPv6, and serves them in the background.
    fn bind_and_serve(&self) -> std::io::Result<()> {
        let listeners = phone_server::bind_phone_listeners(self.port)?;
        for l in &listeners {
            l.set_nonblocking(true)?;
        }
        for listener in listeners {
            let state = self.state.clone();
            // `from_std` needs a runtime, so the conversion happens inside the task.
            tauri::async_runtime::spawn(async move {
                match tokio::net::TcpListener::from_std(listener) {
                    Ok(l) => {
                        if let Err(e) = phone_server::serve(l, state).await {
                            eprintln!("phone server stopped: {e}");
                        }
                    }
                    Err(e) => eprintln!("phone server failed to start: {e}"),
                }
            });
        }
        Ok(())
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::delivery::{Delivery, DeliveryResult, DeliverySettings, PasteInput};
    use crate::phone_server::DeliveryDeps;
    use crate::phones::Phones;
    use crate::store::Store;
    use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};

    struct NoDelivery;
    impl Delivery for NoDelivery {
        fn paste(&self, _cap: &PasteInput) -> DeliveryResult {
            unreachable!("no paste in these tests")
        }
        fn copy(&self, _cap: &PasteInput) -> Result<(), String> {
            Ok(())
        }
    }

    fn free_port() -> u16 {
        std::net::TcpListener::bind("0.0.0.0:0")
            .unwrap()
            .local_addr()
            .unwrap()
            .port()
    }

    fn counter() -> Arc<AtomicUsize> {
        Arc::new(AtomicUsize::new(0))
    }

    pub(crate) fn service_on_free_port() -> Arc<PhoneService> {
        service(free_port(), counter())
    }

    fn service(port: u16, calls: Arc<AtomicUsize>) -> Arc<PhoneService> {
        let dir = tempfile::tempdir().unwrap().keep();
        let state = PhoneState::new(
            Arc::new(Store::new(dir.join("captures"))),
            Arc::new(Phones::load_or_create(&dir).unwrap()),
            crate::queue::Queue::new(),
            Default::default(),
            DeliveryDeps {
                delivery: DeliverySettings::load(&dir.join("delivery.json")),
                deliverer: Arc::new(NoDelivery),
                latest: Default::default(),
                media: Arc::new(crate::media::PlatformMedia),
                downloads_dir: Some(dir.join("Downloads")),
            },
        );
        PhoneService::new(
            state,
            port,
            Box::new(move || {
                calls.fetch_add(1, SeqCst);
            }),
        )
    }

    #[test]
    fn nothing_listens_until_started() {
        let port = free_port();
        let _svc = service(port, counter());
        assert!(std::net::TcpListener::bind(("0.0.0.0", port)).is_ok());
    }

    #[test]
    fn starts_once_and_runs_first_start_once() {
        let port = free_port();
        let calls = counter();
        let svc = service(port, calls.clone());
        svc.ensure_started().unwrap();
        svc.ensure_started().unwrap();
        assert_eq!(svc.view(), PhoneServiceView::On);
        assert_eq!(calls.load(SeqCst), 1);
        assert!(std::net::TcpStream::connect(("127.0.0.1", port)).is_ok());
    }

    #[test]
    fn concurrent_callers_bind_once() {
        let calls = counter();
        let svc = service(free_port(), calls.clone());
        let a = {
            let s = svc.clone();
            std::thread::spawn(move || s.ensure_started())
        };
        let b = {
            let s = svc.clone();
            std::thread::spawn(move || s.ensure_started())
        };
        assert!(a.join().unwrap().is_ok() && b.join().unwrap().is_ok());
        assert_eq!(calls.load(SeqCst), 1);
        assert_eq!(svc.view(), PhoneServiceView::On);
    }

    #[test]
    fn the_view_serializes_for_settings() {
        let json = |v: PhoneServiceView| serde_json::to_string(&v).unwrap();
        assert_eq!(json(PhoneServiceView::Off), r#"{"state":"off"}"#);
        assert_eq!(json(PhoneServiceView::On), r#"{"state":"on"}"#);
        assert_eq!(
            json(PhoneServiceView::Failed {
                message: "x".into()
            }),
            r#"{"state":"failed","message":"x"}"#
        );
    }

    #[test]
    fn a_held_port_fails_then_retries() {
        let held = std::net::TcpListener::bind("0.0.0.0:0").unwrap();
        let port = held.local_addr().unwrap().port();
        let calls = counter();
        let svc = service(port, calls.clone());
        let err = svc.ensure_started().unwrap_err();
        assert!(err.contains(&port.to_string()));
        assert!(matches!(svc.view(), PhoneServiceView::Failed { .. }));
        assert_eq!(calls.load(SeqCst), 0);
        drop(held);
        svc.ensure_started().unwrap();
        assert_eq!(svc.view(), PhoneServiceView::On);
    }
}
