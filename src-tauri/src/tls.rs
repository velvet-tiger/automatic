//! The process-wide rustls crypto provider (VEL-730).
//!
//! Every outbound HTTPS client is a `reqwest` client on rustls. reqwest uses
//! the process-wide provider when one is installed and aws-lc-rs otherwise.
//! `tauri-plugin-updater` installs `ring` as that provider on its first update
//! check unless one is already set. `ring` has no ML-KEM, so after one check
//! every new client would fall back to classical key exchange. Installing
//! aws-lc-rs at startup keeps the hybrid `X25519MLKEM768` group first for every
//! client in the process.

use std::sync::Arc;

use rustls::crypto::CryptoProvider;

/// The provider every client in this process must use: aws-lc-rs with
/// rustls's default groups, which put `X25519MLKEM768` first.
fn provider() -> CryptoProvider {
    rustls::crypto::aws_lc_rs::default_provider()
}

/// Installs aws-lc-rs as the process-wide rustls provider.
///
/// Call it first in `main`, before any thread starts or any client is built.
/// A second call is a no-op. Returns an error when a different provider was
/// installed first, because clients would then quietly lose the post-quantum
/// key exchange.
pub fn install_crypto_provider() -> Result<(), String> {
    // `install_default` refuses when any provider is already set. That is
    // fine when it is ours, so compare before deciding it is an error.
    let _ = provider().install_default();
    match CryptoProvider::get_default() {
        Some(installed) if is_expected(installed) => Ok(()),
        Some(_) => Err("a different TLS crypto provider was installed before Automatic's; \
             outbound HTTPS would not use post-quantum key exchange"
            .to_string()),
        None => Err("no TLS crypto provider is installed".to_string()),
    }
}

/// Whether `installed` offers the same key exchange groups, in the same
/// order, as aws-lc-rs. `ring`'s default provider offers no ML-KEM group.
fn is_expected(installed: &Arc<CryptoProvider>) -> bool {
    let names = |p: &CryptoProvider| p.kx_groups.iter().map(|g| g.name()).collect::<Vec<_>>();
    names(installed) == names(&provider())
}

#[cfg(test)]
mod tests {
    use super::*;
    use rustls::pki_types::{CertificateDer, PrivateKeyDer, ServerName};
    use rustls::{ClientConfig, ClientConnection, NamedGroup, RootCertStore, ServerConfig, ServerConnection};

    #[test]
    fn provider_offers_hybrid_ml_kem_first() {
        let first = provider().kx_groups.first().map(|g| g.name());
        assert_eq!(first, Some(NamedGroup::X25519MLKEM768));
    }

    #[test]
    fn install_twice_is_ok_and_leaves_aws_lc_rs() {
        install_crypto_provider().expect("first install");
        install_crypto_provider().expect("second install is a no-op");
        assert!(is_expected(CryptoProvider::get_default().expect("installed")));
    }

    /// The provider the updater installs when none is set.
    /// rustls deprecates the ring provider because it has no post-quantum
    /// groups. This test builds it on purpose, to check that it is refused.
    #[test]
    #[allow(deprecated)]
    fn ring_provider_is_not_mistaken_for_ours() {
        let ring = Arc::new(rustls::crypto::ring::default_provider());
        assert!(!is_expected(&ring));
    }

    /// A full TLS 1.3 handshake in memory, with no network, built the way
    /// reqwest builds its config: from the process-wide provider.
    #[test]
    fn handshake_negotiates_x25519mlkem768() {
        install_crypto_provider().expect("install");
        let provider = CryptoProvider::get_default().expect("installed").clone();

        let (cert, key) = self_signed("localhost");
        let mut roots = RootCertStore::empty();
        roots.add(cert.clone()).expect("add root");

        let client_config = ClientConfig::builder_with_provider(provider.clone())
            .with_safe_default_protocol_versions()
            .expect("client versions")
            .with_root_certificates(roots)
            .with_no_client_auth();
        let server_config = ServerConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .expect("server versions")
            .with_no_client_auth()
            .with_single_cert(vec![cert], key)
            .expect("server cert");

        let name = ServerName::try_from("localhost").expect("server name");
        let mut client = ClientConnection::new(Arc::new(client_config), name).expect("client");
        let mut server = ServerConnection::new(Arc::new(server_config)).expect("server");

        for _ in 0..10 {
            if !client.is_handshaking() && !server.is_handshaking() {
                break;
            }
            pump(&mut client, &mut server);
        }

        assert!(!client.is_handshaking(), "handshake did not finish");
        let group = client.negotiated_key_exchange_group().map(|g| g.name());
        assert_eq!(group, Some(NamedGroup::X25519MLKEM768));
    }

    /// Moves pending TLS records each way once.
    fn pump(client: &mut ClientConnection, server: &mut ServerConnection) {
        let mut buf = Vec::new();
        client.write_tls(&mut buf).expect("client write");
        server.read_tls(&mut buf.as_slice()).expect("server read");
        server.process_new_packets().expect("server process");

        let mut buf = Vec::new();
        server.write_tls(&mut buf).expect("server write");
        client.read_tls(&mut buf.as_slice()).expect("client read");
        client.process_new_packets().expect("client process");
    }

    /// A throwaway self-signed ECDSA P-256 certificate for `host`.
    fn self_signed(host: &str) -> (CertificateDer<'static>, PrivateKeyDer<'static>) {
        let cert = rcgen::generate_simple_self_signed(vec![host.to_string()]).expect("rcgen");
        (cert.cert.der().clone(), PrivateKeyDer::Pkcs8(cert.signing_key.serialize_der().into()))
    }
}
