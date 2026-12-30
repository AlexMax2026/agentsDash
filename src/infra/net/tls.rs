use anyhow::{Context, Result, ensure};
use rustls::{
    ClientConfig, DigitallySignedStruct, DistinguishedName, Error, ServerConfig, SignatureScheme,
    client::{
        AlwaysResolvesClientRawPublicKeys,
        danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier},
    },
    crypto::{aws_lc_rs, verify_tls13_signature_with_raw_key},
    pki_types::{
        CertificateDer, PrivatePkcs8KeyDer, ServerName, SubjectPublicKeyInfoDer, UnixTime,
    },
    server::{
        AlwaysResolvesServerRawPublicKeys,
        danger::{ClientCertVerified, ClientCertVerifier},
    },
    sign::CertifiedKey,
    version::TLS13,
};
use std::{fmt, sync::Arc, time::Duration};
use tokio::{net::TcpStream, time::timeout};
use tokio_rustls::{TlsAcceptor, TlsConnector, TlsStream};

pub(crate) const HANDSHAKE: Duration = Duration::from_secs(10);
pub(crate) type Stream = TlsStream<TcpStream>;
type Authorize = dyn Fn(&[u8]) -> bool + Send + Sync;

struct Pin(Box<Authorize>);

impl fmt::Debug for Pin {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Ed25519 pin")
    }
}

impl Pin {
    fn check(&self, leaf: &CertificateDer<'_>, others: &[CertificateDer<'_>]) -> Result<(), Error> {
        if others.is_empty() && valid(leaf.as_ref()) && (self.0)(leaf.as_ref()) {
            Ok(())
        } else {
            Err(Error::General("peer key mismatch".into()))
        }
    }
}

macro_rules! proof {
    () => {
        fn requires_raw_public_keys(&self) -> bool {
            true
        }
        fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
            vec![SignatureScheme::ED25519]
        }
        fn verify_tls12_signature(
            &self,
            _: &[u8],
            _: &CertificateDer<'_>,
            _: &DigitallySignedStruct,
        ) -> Result<HandshakeSignatureValid, Error> {
            Err(Error::General("TLS 1.3 required".into()))
        }
        fn verify_tls13_signature(
            &self,
            message: &[u8],
            key: &CertificateDer<'_>,
            sig: &DigitallySignedStruct,
        ) -> Result<HandshakeSignatureValid, Error> {
            verify_tls13_signature_with_raw_key(
                message,
                &SubjectPublicKeyInfoDer::from(key.as_ref()),
                sig,
                &aws_lc_rs::default_provider().signature_verification_algorithms,
            )
        }
    };
}

impl ServerCertVerifier for Pin {
    fn verify_server_cert(
        &self,
        leaf: &CertificateDer<'_>,
        others: &[CertificateDer<'_>],
        _: &ServerName<'_>,
        _: &[u8],
        _: UnixTime,
    ) -> Result<ServerCertVerified, Error> {
        self.check(leaf, others)?;
        Ok(ServerCertVerified::assertion())
    }
    proof!();
}

impl ClientCertVerifier for Pin {
    fn root_hint_subjects(&self) -> &[DistinguishedName] {
        &[]
    }
    fn verify_client_cert(
        &self,
        leaf: &CertificateDer<'_>,
        others: &[CertificateDer<'_>],
        _: UnixTime,
    ) -> Result<ClientCertVerified, Error> {
        self.check(leaf, others)?;
        Ok(ClientCertVerified::assertion())
    }
    proof!();
}

// RFC 8410 SubjectPublicKeyInfo: id-Ed25519, absent parameters, 32 key bytes.
const ED25519: &[u8; 12] = b"\x30\x2a\x30\x05\x06\x03\x2b\x65\x70\x03\x21\x00";
pub(crate) fn valid(spki: &[u8]) -> bool {
    spki.len() == 44 && spki.starts_with(ED25519)
}

pub(crate) fn public_key(owner: &[u8; 32]) -> [u8; 44] {
    let mut key = [0; 44];
    key[..12].copy_from_slice(ED25519);
    key[12..].copy_from_slice(owner);
    key
}

#[derive(Clone)]
pub(crate) struct Credentials(Arc<CertifiedKey>);

impl Credentials {
    pub(crate) fn new(der: Vec<u8>) -> Result<Self> {
        let key = aws_lc_rs::sign::any_supported_type(&PrivatePkcs8KeyDer::from(der).into())?;
        let spki = key
            .public_key()
            .context("missing public key")?
            .as_ref()
            .to_vec();
        ensure!(valid(&spki), "invalid connection key");
        Ok(Self(Arc::new(CertifiedKey::new(vec![spki.into()], key))))
    }

    pub(crate) fn public(&self) -> &[u8] {
        self.0.cert[0].as_ref()
    }

    pub(crate) async fn accept(
        &self,
        socket: TcpStream,
        authorize: impl Fn(&[u8]) -> bool + Send + Sync + 'static,
    ) -> Result<Stream> {
        let cfg = ServerConfig::builder_with_provider(Arc::new(aws_lc_rs::default_provider()))
            .with_protocol_versions(&[&TLS13])?
            .with_client_cert_verifier(Arc::new(Pin(Box::new(authorize))))
            .with_cert_resolver(Arc::new(AlwaysResolvesServerRawPublicKeys::new(
                self.0.clone(),
            )));
        socket.set_nodelay(true)?;
        let stream = TlsAcceptor::from(Arc::new(cfg)).accept(socket).await?;
        Ok(stream.into())
    }

    pub(crate) async fn connect(
        &self,
        socket: TcpStream,
        expected: Option<Vec<u8>>,
    ) -> Result<Stream> {
        let local = self.public().to_vec();
        let pin = Pin(Box::new(move |key| {
            key != local && expected.as_ref().is_none_or(|p| p == key)
        }));
        let cfg = ClientConfig::builder_with_provider(Arc::new(aws_lc_rs::default_provider()))
            .with_protocol_versions(&[&TLS13])?
            .dangerous()
            .with_custom_certificate_verifier(Arc::new(pin))
            .with_client_cert_resolver(Arc::new(AlwaysResolvesClientRawPublicKeys::new(
                self.0.clone(),
            )));
        socket.set_nodelay(true)?;
        let name = ServerName::IpAddress(socket.peer_addr()?.ip().into());
        let stream = timeout(
            HANDSHAKE,
            TlsConnector::from(Arc::new(cfg)).connect(name, socket),
        )
        .await
        .context("TLS handshake timed out")??;
        Ok(stream.into())
    }
}

pub(crate) fn peer(stream: &Stream) -> Result<Vec<u8>> {
    let certs = stream
        .get_ref()
        .1
        .peer_certificates()
        .context("missing peer key")?;
    ensure!(
        certs.len() == 1 && valid(certs[0].as_ref()),
        "invalid peer key"
    );
    Ok(certs[0].as_ref().to_vec())
}

use std::{
    io,
    pin::Pin as Pinned,
    sync::atomic::{AtomicBool, Ordering},
    task::{Context as TaskContext, Poll, ready},
};
use tokio::{
    io::{AsyncRead, AsyncWrite, ReadBuf},
    time::{Instant, Sleep},
};

const IDLE: Duration = Duration::from_secs(40);
/// A standing connection carries nothing between two requests.
const REST: Duration = Duration::from_secs(600);

/// Keep progressing transfers alive even when the whole page takes over forty seconds.
pub(crate) struct Idle<T> {
    stream: T,
    timer: Pinned<Box<Sleep>>,
    /// A request is under way, so silence is a fault.
    busy: Arc<AtomicBool>,
    moved: Instant,
}

impl<T> Idle<T> {
    pub(crate) fn new(stream: T, busy: Arc<AtomicBool>) -> Self {
        Self {
            stream,
            timer: Box::pin(tokio::time::sleep(IDLE)),
            busy,
            moved: Instant::now(),
        }
    }

    fn wait<U>(&mut self, cx: &mut TaskContext<'_>, writing: bool) -> Poll<io::Result<U>> {
        loop {
            ready!(self.timer.as_mut().poll(cx));
            if writing || self.busy.load(Ordering::Acquire) || self.moved.elapsed() >= REST {
                return Poll::Ready(Err(io::ErrorKind::TimedOut.into()));
            }
            self.timer.as_mut().reset(Instant::now() + IDLE);
        }
    }

    fn reset(&mut self) {
        self.moved = Instant::now();
        self.timer.as_mut().reset(self.moved + IDLE);
    }
}

impl<T: AsyncRead + Unpin> AsyncRead for Idle<T> {
    fn poll_read(
        mut self: Pinned<&mut Self>,
        cx: &mut TaskContext<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        let before = buf.filled().len();
        match Pinned::new(&mut self.stream).poll_read(cx, buf) {
            Poll::Pending => self.wait(cx, false),
            ready => {
                if buf.filled().len() > before {
                    self.reset();
                }
                ready
            }
        }
    }
}

impl<T: AsyncWrite + Unpin> AsyncWrite for Idle<T> {
    fn poll_write(
        mut self: Pinned<&mut Self>,
        cx: &mut TaskContext<'_>,
        buf: &[u8],
    ) -> Poll<io::Result<usize>> {
        match Pinned::new(&mut self.stream).poll_write(cx, buf) {
            Poll::Pending => self.wait(cx, true),
            ready => {
                if matches!(ready, Poll::Ready(Ok(n)) if n > 0) {
                    self.reset();
                }
                ready
            }
        }
    }

    fn poll_flush(mut self: Pinned<&mut Self>, cx: &mut TaskContext<'_>) -> Poll<io::Result<()>> {
        match Pinned::new(&mut self.stream).poll_flush(cx) {
            Poll::Pending => self.wait(cx, true),
            ready => ready,
        }
    }

    fn poll_shutdown(
        mut self: Pinned<&mut Self>,
        cx: &mut TaskContext<'_>,
    ) -> Poll<io::Result<()>> {
        Pinned::new(&mut self.stream).poll_shutdown(cx)
    }
}
