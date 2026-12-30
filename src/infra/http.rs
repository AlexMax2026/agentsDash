use anyhow::{Result, bail, ensure};
use http_body_util::Full;
use hyper::{
    Request, Response,
    body::{Bytes, Incoming},
};
use hyper_util::rt::TokioIo;
use std::{
    io::{self, Read},
    pin::Pin,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    task::{Context as Ctx, Poll},
};
use tokio::{
    io::{AsyncRead, AsyncWrite, ReadBuf},
    net::TcpStream,
};

pub(crate) const LIMIT: usize = 32 * 1024 * 1024;

#[derive(Default)]
pub(crate) struct Meter {
    pub(crate) sent: AtomicU64,
    pub(crate) received: AtomicU64,
}
pub(crate) struct Counted(pub(crate) TcpStream, pub(crate) Arc<Meter>);
impl AsyncRead for Counted {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Ctx<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        let before = buf.filled().len();
        let r = Pin::new(&mut self.0).poll_read(cx, buf);
        self.1
            .received
            .fetch_add((buf.filled().len() - before) as u64, Ordering::Relaxed);
        r
    }
}
impl AsyncWrite for Counted {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Ctx<'_>,
        buf: &[u8],
    ) -> Poll<io::Result<usize>> {
        let r = Pin::new(&mut self.0).poll_write(cx, buf);
        if let Poll::Ready(Ok(n)) = r {
            self.1.sent.fetch_add(n as u64, Ordering::Relaxed);
        }
        r
    }
    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Ctx<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.0).poll_flush(cx)
    }
    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Ctx<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.0).poll_shutdown(cx)
    }
}
pub(crate) async fn send<T: AsyncRead + AsyncWrite + Send + Unpin + 'static>(
    socket: T,
    req: Request<Full<Bytes>>,
) -> Result<Response<Incoming>> {
    let (mut sender, conn) = hyper::client::conn::http1::handshake(TokioIo::new(socket)).await?;
    tokio::spawn(conn);
    Ok(sender.send_request(req).await?)
}

pub(crate) fn decode(raw: &[u8], encoding: &str) -> Result<Vec<u8>> {
    let read: Box<dyn Read + '_> = match encoding {
        "" | "identity" => return Ok(raw.to_vec()),
        "gzip" => Box::new(flate2::read::MultiGzDecoder::new(raw)),
        "zstd" => Box::new(zstd::Decoder::new(raw)?),
        _ => bail!("Unsupported encoding"),
    };
    let mut body = Vec::new();
    read.take(LIMIT as u64 + 1).read_to_end(&mut body)?;
    ensure!(body.len() <= LIMIT, "Payload too large");
    Ok(body)
}
