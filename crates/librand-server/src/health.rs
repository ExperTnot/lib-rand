//! `librand-web healthcheck`: asks the running server whether it answers.

use std::io::{Read, Write};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, TcpStream, ToSocketAddrs};
use std::time::{Duration, Instant};

use anyhow::{Context, bail};

use crate::config::ANY_HOST;

const TIMEOUT: Duration = Duration::from_secs(4);

pub fn check(host: &str, port: u16) -> anyhow::Result<()> {
    let deadline = Instant::now() + TIMEOUT;
    let mut result = Err(anyhow::anyhow!("no address to ask"));
    for address in addresses(host, port)? {
        result = ask(address, deadline).with_context(|| format!("no answer from {address}"));
        if result.is_ok() {
            break;
        }
    }
    result
}

/// A server that listens everywhere is asked on this machine's own address.
fn addresses(host: &str, port: u16) -> anyhow::Result<Vec<SocketAddr>> {
    let local = |ip: IpAddr| SocketAddr::new(ip, port);
    let v4 = local(Ipv4Addr::LOCALHOST.into());
    if host == ANY_HOST {
        return Ok(vec![v4]);
    }
    let found = (host, port)
        .to_socket_addrs()
        .with_context(|| format!("unknown host {host}"))?;
    Ok(found
        .flat_map(|address| match address.ip() {
            ip if !ip.is_unspecified() => vec![address],
            IpAddr::V4(_) => vec![v4],
            IpAddr::V6(_) => vec![local(Ipv6Addr::LOCALHOST.into()), v4],
        })
        .collect())
}

fn ask(address: SocketAddr, deadline: Instant) -> anyhow::Result<()> {
    let left = || {
        let left = deadline.saturating_duration_since(Instant::now());
        (!left.is_zero()).then_some(left).context("too slow")
    };
    let mut stream = TcpStream::connect_timeout(&address, left()?)?;
    stream.set_write_timeout(Some(left()?))?;
    let request = format!("GET /api/auth HTTP/1.1\r\nHost: {address}\r\nConnection: close\r\n\r\n");
    stream.write_all(request.as_bytes())?;
    let mut answer = [0; 12];
    let mut length = 0;
    while length < answer.len() {
        stream.set_read_timeout(Some(left()?))?;
        match stream.read(&mut answer[length..])? {
            0 => bail!("the connection was closed"),
            count => length += count,
        }
    }
    if answer != *b"HTTP/1.1 200" {
        bail!("unexpected answer {:?}", String::from_utf8_lossy(&answer));
    }
    Ok(())
}
