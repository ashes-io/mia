//! Just enough HTTP/1.1, by hand because the server has to be able to break off at any byte.
//! Every connection carries one request.

use std::{
    collections::BTreeMap,
    io::{self, BufRead, BufReader, Read, Write},
    net::TcpStream,
};

use serde_json::Value;

use crate::HttpRequest;

pub(crate) fn read(stream: &TcpStream) -> io::Result<HttpRequest> {
    let mut reader = BufReader::new(stream);
    let request_line = line(&mut reader)?;
    let mut words = request_line.split(' ').map(str::to_owned);
    let (Some(method), Some(path)) = (words.next(), words.next()) else {
        return Err(io::ErrorKind::InvalidData.into());
    };
    let mut headers = BTreeMap::new();
    loop {
        let header = line(&mut reader)?;
        let Some((name, value)) = header.split_once(':') else {
            break;
        };
        headers.insert(name.to_lowercase(), value.trim().to_owned());
    }
    let mut body = Vec::new();
    if let Some(length) = headers
        .get("content-length")
        .and_then(|length| length.parse().ok())
    {
        reader.take(length).read_to_end(&mut body)?;
    } else if headers.contains_key("transfer-encoding") {
        while let Ok(size @ 1..) = u64::from_str_radix(&line(&mut reader)?, 16) {
            reader.by_ref().take(size).read_to_end(&mut body)?;
            line(&mut reader)?;
        }
    }
    let body = serde_json::from_slice(&body).unwrap_or(Value::Null);
    Ok(HttpRequest {
        method,
        path,
        headers,
        body,
    })
}

fn line(reader: &mut impl BufRead) -> io::Result<String> {
    let mut line = String::new();
    if reader.read_line(&mut line)? == 0 {
        return Err(io::ErrorKind::UnexpectedEof.into());
    }
    Ok(line.trim_end().to_owned())
}

/// Sends a whole response.
pub(crate) fn respond(
    mut stream: &TcpStream,
    status: u16,
    headers: &BTreeMap<String, String>,
    body: &str,
) -> io::Result<()> {
    head(
        stream,
        status,
        headers,
        "application/json",
        &format!("content-length: {}", body.len()),
    )?;
    stream.write_all(body.as_bytes())
}

/// Promises a whole response and breaks off in the middle.
pub(crate) fn respond_partly(mut stream: &TcpStream, body: &str) -> io::Result<()> {
    head(
        stream,
        200,
        &BTreeMap::new(),
        "application/json",
        &format!("content-length: {}", body.len()),
    )?;
    stream.write_all(&body.as_bytes()[..body.len() / 2])
}

/// Starts a response that is sent bit by bit. It is complete only after [`end`].
pub(crate) fn start(stream: &TcpStream) -> io::Result<()> {
    head(
        stream,
        200,
        &BTreeMap::new(),
        "text/event-stream",
        "transfer-encoding: chunked",
    )
}

pub(crate) fn chunk(mut stream: &TcpStream, data: &str) -> io::Result<()> {
    // An empty chunk would mean the end.
    if data.is_empty() {
        Ok(())
    } else {
        write!(stream, "{:x}\r\n{data}\r\n", data.len())
    }
}

pub(crate) fn end(mut stream: &TcpStream) -> io::Result<()> {
    write!(stream, "0\r\n\r\n")
}

fn head(
    mut stream: &TcpStream,
    status: u16,
    headers: &BTreeMap<String, String>,
    content_type: &str,
    length: &str,
) -> io::Result<()> {
    let headers: String = headers
        .iter()
        .map(|(name, value)| format!("{name}: {value}\r\n"))
        .collect();
    write!(
        stream,
        "HTTP/1.1 {status} \r\ncontent-type: {content_type}\r\n{length}\r\n{headers}connection: close\r\n\r\n"
    )
}
