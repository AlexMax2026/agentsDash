//! Asks the providers for their price tables. No keys, model IDs or session data leave this computer.
use super::Source;
use crate::infra::http;
use anyhow::{Context, Result, anyhow, ensure};
use http_body_util::{BodyExt, Full, Limited};
use hyper::{Request, body::Bytes};
use std::time::Duration;
use tokio::{net::TcpStream, time::timeout};
use tokio_native_tls::{TlsConnector, native_tls};

const LIMIT: usize = 1024 * 1024;
const WAIT: Duration = Duration::from_secs(20);

pub(super) fn pages(sources: &[Source]) -> Result<Vec<(Source, Result<String>)>> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    Ok(runtime.block_on(async {
        let ask = |&source: &Source| (source, tokio::spawn(timeout(WAIT, page(source))));
        let asked: Vec<_> = sources.iter().map(ask).collect();
        let mut pages = Vec::new();
        for (source, answer) in asked {
            let page = match answer.await {
                Ok(Ok(page)) => page,
                Ok(Err(_)) => Err(anyhow!("No answer within {WAIT:?}")),
                Err(error) => Err(error.into()),
            };
            pages.push((source, page));
        }
        pages
    }))
}

async fn page(source: Source) -> Result<String> {
    let (host, path) = source.page();
    let request = Request::get(path)
        .header("host", host)
        .header("accept", "text/markdown, text/plain, */*")
        .header("accept-encoding", "identity")
        .header("user-agent", "price-reader/1.0")
        .header("connection", "close")
        .body(Full::<Bytes>::default())?;
    let tls = TlsConnector::from(native_tls::TlsConnector::new()?);
    let socket = TcpStream::connect((host, 443)).await?;
    let answer = http::send(tls.connect(host, socket).await?, request).await?;
    // A redirect leads somewhere else, so it is no answer either.
    ensure!(answer.status() == 200, "HTTP {}", answer.status().as_u16());
    let body = Limited::new(answer.into_body(), LIMIT).collect().await;
    let body = body.map_err(|error| anyhow!("{error}"))?.to_bytes();
    String::from_utf8(body.to_vec()).context("The page is not text")
}
